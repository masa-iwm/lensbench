//! 実行の設定（最適化・差し替え・ズーム・フォーカスカーブ・公差・熱の構成の表と欄）の元に戻す・やり直す。設定は文書（系）に入らず、変えても
//! 系を組み直さないので、文書の段（[`super::ComboHist`]・serve の段）とは別に持つ。元に戻すと履歴の一覧では、文書の段と
//! 積んだ時刻の順に合わせて 1 本に見せる（[`SetHist::merged`]）

use std::sync::Arc;

use lensbench_docedit::runs::RunKind;
use lensbench_docedit::steps::Step;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::{FocusSaved, Project, ZoomSaved};
use web_time::{Duration, Instant};

use super::{set_lines, Field};
use crate::run_set::follow::{has_refs, Followed, NameTrack};
use crate::run_set::sets::{SetMuts, Sets, SetsRef};
use crate::run_set::{opt::OptSet, swap::SwapSet, thermal::ThermalSet, tol::TolSet};

/// 別の窓から続けて届く変更を 1 段にまとめる間（窓は打つたびに送る）
const JOIN: Duration = Duration::from_secs(2);

/// 1 つの種類の設定
#[derive(Clone, PartialEq)]
enum One {
    Opt(OptSet),
    Swap(SwapSet),
    Zoom(ZoomSaved),
    Focus(FocusSaved),
    Tol(TolSet),
    Thermal(ThermalSet),
}

impl Sets {
    /// 今の設定 p と違うか（足す前の名前を書く欄だけの違いは数えない）
    pub(crate) fn changed(&self, p: SetsRef<'_>) -> bool {
        !self.changes(p).is_empty()
    }

    /// 今の設定 p と違う種類の、(種類, 前, 今)。足す前の名前を書く欄だけの違いは変更に数えない
    fn changes(&self, p: SetsRef<'_>) -> Vec<Change> {
        // 前の設定を、書きかけの欄だけ今の値にして比べる（ふだんは写しを作らずに済む）
        fn differ<T: Clone + PartialEq>(
            (kind, old, now): (RunKind, &T, &T),
            drafts: impl Fn(&mut T, &T),
            one: impl Fn(T) -> One,
        ) -> Option<Change> {
            if old == now {
                return None;
            }
            let mut before = old.clone();
            drafts(&mut before, now);
            (before != *now).then(|| Change {
                kind,
                before: one(before),
                after: one(now.clone()),
            })
        }
        let opt = (RunKind::Optimize, &self.opt, p.opt);
        let swap = (RunKind::Swap, &self.swap, p.swap);
        let zoom = (RunKind::Zoom, &self.zoom, p.zoom);
        let focus = (RunKind::FocusCurve, &self.focus, p.focus);
        let tol = (RunKind::Tolerance, &self.tol, p.tol);
        let thermal = (RunKind::Thermal, &self.thermal, p.thermal);
        [
            differ(opt, OptSet::keep_drafts, One::Opt),
            differ(swap, SwapSet::keep_drafts, One::Swap),
            differ(zoom, |_, _| {}, One::Zoom),
            differ(focus, |_, _| {}, One::Focus),
            differ(tol, |a, b| a.opt.keep_drafts(&b.opt), One::Tol),
            differ(thermal, |_, _| {}, One::Thermal),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// 1 つの種類の変更
struct Change {
    kind: RunKind,
    before: One,
    after: One,
}

impl Change {
    /// 何がどの値からどの値へ変わったか
    fn lines(&self) -> Vec<String> {
        let desc = crate::run_set::desc_of(self.kind);
        set_lines::lines(desc, &self.before.json(), &self.after.json())
    }
}

impl One {
    fn json(&self) -> serde_json::Value {
        match self {
            One::Opt(x) => serde_json::to_value(x),
            One::Swap(x) => serde_json::to_value(x),
            One::Zoom(x) => serde_json::to_value(x),
            One::Focus(x) => serde_json::to_value(x),
            One::Tol(x) => serde_json::to_value(x),
            One::Thermal(x) => serde_json::to_value(x),
        }
        .unwrap_or_default()
    }

    /// 画面の設定にする（足す前の名前を書く欄は今のまま）
    fn put(&self, p: &mut SetMuts<'_>) {
        match self.clone() {
            One::Opt(mut x) => {
                x.keep_drafts(p.opt);
                *p.opt = x;
            }
            One::Swap(mut x) => {
                x.keep_drafts(p.swap);
                *p.swap = x;
            }
            One::Zoom(x) => *p.zoom = x,
            One::Focus(x) => *p.focus = x,
            One::Tol(mut x) => {
                x.opt.keep_drafts(&p.tol.opt);
                *p.tol = x;
            }
            One::Thermal(x) => *p.thermal = x,
        }
    }
}

/// 設定の 1 段。前後の両方を持つ: 戻している間に文書の側で変数の名前が付け替わっても、
/// やり直すと段を積んだときの名前に戻る
struct SetStep {
    changes: Vec<Change>,
    /// 積んだときの、名前の付け替えの段の位置（[`NameTrack::at`]）
    at: usize,
}

/// 設定の段
#[derive(Default)]
pub struct SetHist {
    hist: lensbench_core::history::History<SetStep, Step>,
    /// 最後に段に積んだ（落ち着いた）設定
    last: Option<Sets>,
    /// 前の画面で入力を受けていた欄
    focus: Option<Field>,
    /// まだ段に積んでいない変更がある（書いている途中の欄など。[`Self::track`] が画面ごとに 1 度だけ比べる）
    typing: bool,
    /// 使わない文書のやり直す段（設定を変える前に戻したもの）の時刻
    dead: Vec<Instant>,
    /// 最後に見た文書の段の時刻。新しい段が積まれたら、設定のやり直す段を捨てる
    doc: Option<Instant>,
    /// 次に積む変更は別の窓から届いた
    pub remote: bool,
    /// 最後の段が別の窓から届いた変更なら、最後に届いた時刻
    joined: Option<Instant>,
    /// 文書の変更に名前を付いて行かせた段
    names: NameTrack,
    /// 動かした段のうち、まだ済んでいない文書の段に続く（か一緒に頼まれた）物。動かした順
    tied: Vec<Tied>,
    /// まだ済んでいない文書の段の数（[`Self::waits`]）
    waiting: usize,
    /// その始めの段を頼んだ時刻（この後に積んだ設定の段は、文書の側ができなくても返さない）
    since: Option<Instant>,
}

/// 文書の段が済むのを待っている、設定の 1 段
struct Tied {
    back: bool,
    /// 済むのを待つ文書の段の数
    docs: usize,
}

impl SetHist {
    /// 文書が truth になった: 設定 p の名前を付いて行かせる（[`NameTrack::follow`]）。前までの変更は積んでから呼ぶ
    pub fn follow(
        &mut self,
        ops: &[DocOp],
        undone: bool,
        truth: &Arc<Project>,
        mut p: SetMuts<'_>,
    ) -> Followed {
        if self.hist.is_empty(true) && self.hist.is_empty(false) && !has_refs(&mut p) {
            self.names.reset(truth);
            return Followed::default();
        }
        let got = self.names.follow(ops, undone, truth, &mut p);
        if got.changed {
            self.settle(p.view());
        }
        got
    }

    /// 今の設定 p を、変更として残さずに受け入れる（開いた・変数の名前を付け替えた）
    pub fn settle(&mut self, p: SetsRef<'_>) {
        self.last = Some(p.to_sets());
    }

    /// 今の設定 p は、最後に積んだ設定の変数の面の番号の名前を、ブロックの名前に直しただけの物。新しい段にせず、今の設定に
    /// つながる段（最後の段の後・次にやり直す段の前）の中身も直す。段に番号の名前が残ると、文書の段と一緒に動かした
    /// ときに別の並びの系で読まれ、ほかの面を指す
    pub fn renamed(&mut self, p: SetsRef<'_>) {
        for c in self.last.iter().flat_map(|l| l.changes(p)) {
            for back in [true, false] {
                let mut steps = self.hist.iter_mut(back).flat_map(|s| &mut s.changes);
                if let Some(x) = steps.find(|x| x.kind == c.kind) {
                    *(if back { &mut x.after } else { &mut x.before }) = c.after.clone();
                }
            }
        }
        self.settle(p);
    }

    /// まだ段に積んでいない変更がある
    pub fn changed(&self, p: SetsRef<'_>) -> bool {
        (self.last.as_ref()).is_some_and(|l| l.changed(p))
    }

    /// 画面ごとに呼ぶ。区切り方は文書の段（[`super::ComboHist::track`]）と同じ
    pub fn track(&mut self, p: SetsRef<'_>, busy: bool, focus: Option<Field>) -> bool {
        let moved = std::mem::replace(&mut self.focus, focus) != focus;
        if !busy || moved || self.last.is_none() {
            return self.commit(p);
        }
        self.typing = self.changed(p);
        false
    }

    /// 前の落ち着いた設定からの変更を 1 段に積む。積んだか（変わっていなければ何もしない）
    pub fn commit(&mut self, p: SetsRef<'_>) -> bool {
        let remote = std::mem::take(&mut self.remote);
        self.typing = false;
        let Some(last) = &self.last else {
            self.settle(p);
            return false;
        };
        let mut now = last.changes(p);
        if now.is_empty() {
            return false;
        }
        let kinds = |v: &[Change]| v.iter().map(|c| c.kind).collect::<Vec<_>>();
        let join = remote
            && self.joined.is_some_and(|t| t.elapsed() < JOIN)
            && self.hist.is_empty(false)
            && self
                .hist
                .top(true)
                .is_some_and(|(s, _)| kinds(&s.changes) == kinds(&now));
        if join {
            if let Some((old, _)) = self.hist.pop(true) {
                for (n, o) in now.iter_mut().zip(old.changes) {
                    n.before = o.before;
                }
            }
        }
        let names: Vec<&str> = now.iter().map(|c| tr(c.kind.label())).collect();
        let title = trf("Settings: {}", &[&names.join(", ")]);
        let lines = now.iter().flat_map(Change::lines).collect();
        let what = Step::with_details(title, lines);
        self.joined = remote.then_some(what.at);
        let at = self.names.at();
        self.tied.clear();
        self.hist.record(SetStep { changes: now, at }, what);
        self.settle(p);
        true
    }

    /// 1 段戻す（back）・やり直す。docs は、先に頼んだ物と一緒に頼む物のうち、まだ済んでいない文書の段の数。文書の側が
    /// できなければ [`Self::take_back`] で返す
    pub fn step(&mut self, mut p: SetMuts<'_>, back: bool, docs: usize) {
        let at = self.hist.labels(back).next().map(|s| s.at);
        self.step_in(&mut p, back);
        self.expects(self.waiting.max(docs));
        if docs > 0 && at.is_some_and(|t| self.since.is_some_and(|s| t <= s)) {
            self.tied.push(Tied { back, docs });
        }
    }

    fn step_in(&mut self, p: &mut SetMuts<'_>, back: bool) {
        let Some((s, what)) = self.hist.pop(back) else {
            return;
        };
        // 段を積んだときの文書の名前にそろえて入れてから、今の文書の名前にする
        self.names.go(s.at, p);
        for c in &s.changes {
            if back { &c.before } else { &c.after }.put(p);
        }
        self.names.settle(p);
        self.hist.pass(back, (s, what));
        self.joined = None;
        self.settle(p.view());
    }

    /// まだ済んでいない文書の段は docs 段になった（頼んだ順に済む）。減った分だけ待っていた設定の段は、もう返さない
    pub fn waits(&mut self, docs: usize) {
        let done = self.waiting.saturating_sub(docs);
        self.expects(docs);
        self.tied.retain_mut(|t| {
            t.docs = t.docs.saturating_sub(done);
            docs > 0 && t.docs > 0
        });
    }

    fn expects(&mut self, docs: usize) {
        self.waiting = docs;
        self.since = (docs > 0).then(|| self.since.unwrap_or_else(Instant::now));
    }

    /// 文書の段が動かなかった: それに続く設定の段も、動かす前に返す（設定だけが戻った、どの時点にも無い組み合わせにしない）
    pub fn take_back(&mut self, mut p: SetMuts<'_>) {
        self.expects(0);
        for t in std::mem::take(&mut self.tied).into_iter().rev() {
            self.step_in(&mut p, !t.back);
        }
    }

    /// 段の名前（元に戻す段は新しい順、やり直す段は次の順）
    pub fn list(&self, back: bool) -> impl Iterator<Item = &Step> {
        self.hist.labels(back)
    }

    /// まだ段に積んでいない変更がある（最後に [`Self::track`] で比べたとき）
    pub fn typing(&self) -> bool {
        self.typing
    }

    /// 文書の一番新しい段は時刻 doc に積まれた。前に見たときから増えていれば、設定のやり直す段は使わない
    pub fn doc_changed(&mut self, doc: Option<Instant>) {
        if std::mem::replace(&mut self.doc, doc) != doc {
            self.hist.clear_redo();
            // 間に文書の段が入った: 別の窓の続きの変更も、前の段にまとめない
            self.joined = None;
        }
    }

    /// 設定を新しく変えた: 今ある文書のやり直す段 redo は使わない
    pub fn drop_doc_redo(&mut self, redo: &[Step]) {
        self.dead = redo.iter().map(|s| s.at).collect();
    }

    /// 次に動かす順の段（設定の段か、名前）。文書の段 doc（[元に戻す段, やり直す段]）と設定の段を、積んだ順に合わせる
    pub fn merged(&self, back: bool, doc: [Vec<Step>; 2]) -> Vec<(bool, Step)> {
        let [undo, mut redo] = doc;
        redo.retain(|s| !self.dead.contains(&s.at));
        let doc = if back { undo } else { redo };
        let (mut doc, mut sets) = (
            doc.into_iter().peekable(),
            self.list(back).cloned().peekable(),
        );
        std::iter::from_fn(|| {
            let set_first = match (doc.peek(), sets.peek()) {
                (Some(d), Some(s)) => (s.at > d.at) == back,
                (d, _) => d.is_none(),
            };
            if set_first {
                sets.next().map(|s| (true, s))
            } else {
                doc.next().map(|s| (false, s))
            }
        })
        .collect()
    }
}

/// a の先頭の n 段（次に動かす順）を、反対の段 b の先頭へ移す
fn shift(a: &mut Vec<Step>, b: &mut Vec<Step>, n: usize) {
    for s in a.drain(..n.min(a.len())) {
        b.insert(0, s);
    }
}

/// 文書の段 [元に戻す段, やり直す段] で、頼んで返事を待っている分 waiting（向きと数、頼んだ順）を済んだものとして数える。
/// later は頼んだ後に積んだ編集の数（いちばん新しい段。待っている分に入らない）
pub fn after_waiting(
    [mut undo, mut redo]: [Vec<Step>; 2],
    waiting: impl IntoIterator<Item = (bool, usize)>,
    later: usize,
) -> [Vec<Step>; 2] {
    let edits: Vec<Step> = undo.drain(..later.min(undo.len())).collect();
    for (back, n) in waiting {
        if back {
            shift(&mut undo, &mut redo, n);
        } else {
            shift(&mut redo, &mut undo, n);
        }
    }
    if !edits.is_empty() {
        redo.clear();
    }
    undo.splice(0..0, edits);
    [undo, redo]
}
