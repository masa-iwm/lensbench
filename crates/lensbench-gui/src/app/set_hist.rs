//! 実行の設定（最適化・差し替え・ズーム・公差・熱の構成の表と欄）の元に戻す・やり直す。設定は文書（系）に入らず、変えても
//! 系を組み直さないので、文書の段（[`super::ComboHist`]・serve の段）とは別に持つ。Ctrl+Z と履歴の一覧では、文書の段と
//! 積んだ時刻の順に合わせて 1 本に見せる（[`Core::undo_list`]・[`Core::undo`]）

use super::*;
use lensbench_docedit::steps::Step;
use lensbench_gui_model::run_set::{opt::OptSet, swap::SwapSet, thermal::ThermalSet, tol::TolSet};
use lensbench_project::ZoomSaved;
use web_time::{Duration, Instant};

/// 別の窓から続けて届く変更を 1 段にまとめる間（窓は打つたびに送る）
const JOIN: Duration = Duration::from_secs(2);

/// 1 つの種類の設定
#[derive(Clone, PartialEq)]
enum One {
    Opt(OptSet),
    Swap(SwapSet),
    Zoom(ZoomSaved),
    Tol(TolSet),
    Thermal(ThermalSet),
}

/// 全部の種類の設定
#[derive(Clone)]
pub(super) struct Sets {
    opt: OptSet,
    swap: SwapSet,
    zoom: ZoomSaved,
    tol: TolSet,
    thermal: ThermalSet,
}

impl Sets {
    pub(super) fn of(p: &DocPanels) -> Sets {
        Sets {
            opt: p.opt.clone(),
            swap: p.swap.clone(),
            zoom: p.zoom.clone(),
            tol: p.tol.clone(),
            thermal: p.thermal.clone(),
        }
    }

    /// 画面の設定にする（表の選択は残す）
    pub(super) fn put(self, p: &mut DocPanels) {
        p.opt = self.opt;
        p.swap = self.swap;
        p.zoom = self.zoom;
        p.tol = self.tol;
        p.thermal = self.thermal;
    }

    /// 今の設定 p と違う種類の、(種類, 前, 今)。足す前の名前を書く欄だけの違いは変更に数えない
    fn changes(&self, p: &DocPanels) -> Vec<Change> {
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
        let opt = (RunKind::Optimize, &self.opt, &p.opt);
        let swap = (RunKind::Swap, &self.swap, &p.swap);
        let zoom = (RunKind::Zoom, &self.zoom, &p.zoom);
        let tol = (RunKind::Tolerance, &self.tol, &p.tol);
        let thermal = (RunKind::Thermal, &self.thermal, &p.thermal);
        [
            differ(opt, OptSet::keep_drafts, One::Opt),
            differ(swap, SwapSet::keep_drafts, One::Swap),
            differ(zoom, |_, _| {}, One::Zoom),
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

impl One {
    /// 画面の設定にする（足す前の名前を書く欄は今のまま）
    fn put(&self, p: &mut DocPanels) {
        match self.clone() {
            One::Opt(mut x) => {
                x.keep_drafts(&p.opt);
                p.opt = x;
            }
            One::Swap(mut x) => {
                x.keep_drafts(&p.swap);
                p.swap = x;
            }
            One::Zoom(x) => p.zoom = x,
            One::Tol(mut x) => {
                x.opt.keep_drafts(&p.tol.opt);
                p.tol = x;
            }
            One::Thermal(x) => p.thermal = x,
        }
    }
}

/// 設定の 1 段。前後の両方を持つ: 戻している間に文書の側で変数の名前が付け替わっても（[`Core::follow_names`]）、
/// やり直すと段を積んだときの名前に戻る
struct SetStep(Vec<Change>);

/// 設定の段
#[derive(Default)]
pub(super) struct SetHist {
    hist: lensbench_core::history::History<SetStep, Step>,
    /// 最後に段に積んだ（落ち着いた）設定
    last: Option<Sets>,
    /// 前の画面で入力を受けていた欄
    focus: Option<egui::Id>,
    /// まだ段に積んでいない変更がある（書いている途中の欄など。[`Self::track`] が画面ごとに 1 度だけ比べる）
    typing: bool,
    /// 使わない文書のやり直す段（設定を変える前に戻したもの）の時刻
    dead: Vec<Instant>,
    /// 最後に見た文書の段の時刻。新しい段が積まれたら、設定のやり直す段を捨てる
    doc: Option<Instant>,
    /// 次に積む変更は別の窓から届いた
    pub(super) remote: bool,
    /// 最後の段が別の窓から届いた変更なら、最後に届いた時刻
    joined: Option<Instant>,
    /// serve に送って返事を待っている元に戻す・やり直すの向きと段の数
    pub(super) sent: Option<(bool, usize)>,
}

impl SetHist {
    /// 今の設定 p を、変更として残さずに受け入れる（開いた・変数の名前を付け替えた）
    pub(super) fn settle(&mut self, p: &DocPanels) {
        self.last = Some(Sets::of(p));
    }

    /// まだ段に積んでいない変更がある
    pub(super) fn changed(&self, p: &DocPanels) -> bool {
        (self.last.as_ref()).is_some_and(|l| !l.changes(p).is_empty())
    }

    /// 画面ごとに呼ぶ。区切り方は文書の段（[`super::ComboHist::track`]）と同じ
    pub(super) fn track(&mut self, p: &DocPanels, busy: bool, focus: Option<egui::Id>) -> bool {
        let moved = std::mem::replace(&mut self.focus, focus) != focus;
        if !busy || moved || self.last.is_none() {
            return self.commit(p);
        }
        self.typing = self.changed(p);
        false
    }

    /// 前の落ち着いた設定からの変更を 1 段に積む。積んだか（変わっていなければ何もしない）
    pub(super) fn commit(&mut self, p: &DocPanels) -> bool {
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
                .is_some_and(|(s, _)| kinds(&s.0) == kinds(&now));
        if join {
            if let Some((old, _)) = self.hist.pop(true) {
                for (n, o) in now.iter_mut().zip(old.0) {
                    n.before = o.before;
                }
            }
        }
        let names: Vec<&str> = now.iter().map(|c| tr(c.kind.label())).collect();
        let what = Step::new(trf("Settings: {}", &[&names.join(", ")]), Vec::new());
        self.joined = remote.then_some(what.at);
        self.hist.record(SetStep(now), what);
        self.settle(p);
        true
    }

    /// 1 段戻す（back）・やり直す
    fn step(&mut self, p: &mut DocPanels, back: bool) {
        let Some((s, what)) = self.hist.pop(back) else {
            return;
        };
        for c in &s.0 {
            if back { &c.before } else { &c.after }.put(p);
        }
        self.hist.pass(back, (s, what));
        self.joined = None;
        self.settle(p);
    }

    /// 段の名前（元に戻す段は新しい順、やり直す段は次の順）
    fn list(&self, back: bool) -> impl Iterator<Item = &Step> {
        self.hist.labels(back)
    }
}

/// a の先頭の n 段（次に動かす順）を、反対の段 b の先頭へ移す
fn shift(a: &mut Vec<Step>, b: &mut Vec<Step>, n: usize) {
    for s in a.drain(..n.min(a.len())) {
        b.insert(0, s);
    }
}

impl Core {
    /// 今までの変更をそれぞれの段に積む（操作の区切り）
    pub(super) fn commit_steps(&mut self) {
        self.d.combo_hist.commit(&mut self.d.doc);
        self.commit_sets();
    }

    /// 実行の設定の変更を段に積む
    pub(super) fn commit_sets(&mut self) {
        self.record_sets(|h, p| h.commit(p));
    }

    /// 画面ごと: 実行の設定の変更が落ち着いていれば段に積む
    pub(super) fn track_sets(&mut self, busy: bool, focus: Option<egui::Id>) {
        if !self.busy_core() {
            self.d.set_hist.sent = None;
        }
        self.record_sets(|h, p| h.track(p, busy, focus));
    }

    /// record（積んだら true）で設定の変更を段に積む。文書か設定を新しく変えたら、もう一方のやり直す段も使わない
    fn record_sets(&mut self, record: impl FnOnce(&mut SetHist, &DocPanels) -> bool) {
        // Web 版の別の窓の設定は元のタブの写し（段は元のタブが持つ）
        if self.d.popup_doc.copies.follower {
            return;
        }
        let doc = self.d.combo_hist.sent.last().map(|s| s.at);
        if std::mem::replace(&mut self.d.set_hist.doc, doc) != doc {
            self.d.set_hist.hist.clear_redo();
            // 間に文書の段が入った: 別の窓の続きの変更も、前の段にまとめない
            self.d.set_hist.joined = None;
        }
        if record(&mut self.d.set_hist, &self.d.p) {
            let [_, redo] = self.doc_steps();
            self.d.set_hist.dead = redo.iter().map(|s| s.at).collect();
        }
    }

    /// 実行の設定を、利用者の変更としてでなく書き換える（段に積まない。その前の変更は積む）
    pub(super) fn quiet_sets<T>(&mut self, f: impl FnOnce(&mut Core) -> T) -> T {
        self.commit_sets();
        let r = f(self);
        self.d.set_hist.settle(&self.d.p);
        r
    }

    /// serve に送って返事を待っている元に戻す（true）・やり直すと、その段の数
    pub(super) fn undo_sent(&self) -> Option<(bool, usize)> {
        self.d.set_hist.sent.filter(|_| self.busy_core())
    }

    /// 文書の段の [元に戻す段, やり直す段]。頼んで返事を待っている分は、済んだものとして数える
    fn doc_steps(&self) -> [Vec<Step>; 2] {
        let mut undo = self.doc_undo_list(true);
        let mut redo = self.doc_undo_list(false);
        let sent = self.undo_sent();
        let waiting = [sent, self.d.pending_undo];
        // 頼んだ後の編集（いちばん新しい段）は、待っている分に入らない
        let later = match waiting {
            [Some(_), _] => self.d.combo_hist.local_len(),
            [None, Some(_)] => self.d.combo_hist.later_len(),
            [None, None] => 0,
        };
        let edits: Vec<Step> = undo.drain(..later.min(undo.len())).collect();
        for (back, n) in waiting.into_iter().flatten() {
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

    /// 次に動かす順の段（設定の段か、名前）
    fn merged(&self, back: bool) -> Vec<(bool, Step)> {
        let [undo, mut redo] = self.doc_steps();
        redo.retain(|s| !self.d.set_hist.dead.contains(&s.at));
        let doc = if back { undo } else { redo };
        let sets = self.d.set_hist.list(back);
        let (mut doc, mut sets) = (doc.into_iter().peekable(), sets.cloned().peekable());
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

    /// 元に戻す・やり直す段の名前（元に戻す段は新しい順、やり直す段は次の順）。文書の段と実行の設定の段を、
    /// 積んだ順に合わせた 1 本
    pub(super) fn undo_list(&self, back: bool) -> Vec<Step> {
        self.merged(back).into_iter().map(|x| x.1).collect()
    }

    /// 元に戻す（back）・やり直すことができるか
    pub(super) fn can_undo(&self, back: bool) -> bool {
        let c = &self.d;
        // まだ段に積んでいない変更（書いている途中の欄など）も戻せる
        let typing = back && (c.combo_hist.can(&c.doc, true) || c.set_hist.typing);
        typing || !self.merged(back).is_empty()
    }

    /// n 段のうち、文書の段の数
    pub(super) fn doc_part(&self, back: bool, n: usize) -> usize {
        let n = n.max(1);
        (self.merged(back).iter().take(n)).filter(|x| !x.0).count()
    }

    /// n 段元に戻す（back）・やり直す（Ctrl+Z・Ctrl+Y、編集メニューの一覧）。設定の段はその場で、文書の段は
    /// [`Core::undo_doc`] で戻す（1 回で動かせるのは文書の 1 つの層の中まで）
    pub(super) fn undo(&mut self, back: bool, n: usize) {
        self.commit_steps();
        let all = self.merged(back);
        if all.is_empty() {
            return;
        }
        let most = self.doc_reach(back);
        let (mut sets, mut docs) = (0, 0);
        let mut what = None;
        for (set, s) in all.into_iter().take(n.max(1)) {
            if set {
                sets += 1;
                what = Some(s.title);
            } else if docs < most {
                docs += 1;
            } else {
                break;
            }
        }
        for _ in 0..sets {
            self.d.set_hist.step(&mut self.d.p, back);
        }
        if sets > 0 {
            self.fix_stray_names();
        }
        if docs > 0 || sets == 0 {
            self.undo_doc(back, docs.max(1));
        } else if let Some(t) = what {
            // どの設定が戻ったか、表を出していなくても分かるように
            self.info(match back {
                true => trf("Undone: {}", &[&t]),
                false => trf("Redone: {}", &[&t]),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 区切ったところで 1 段になり、前後の設定に戻る・進む。続けて変えたらやり直す段は無くなる
    #[test]
    fn settings_step_back_and_forward() {
        let mut p = DocPanels::default();
        let mut h = SetHist::default();
        h.track(&p, false, None);
        assert_eq!(h.list(true).count(), 0);
        let id = egui::Id::unique("field");
        p.tol.set.insert("trials".into(), "3".into());
        h.track(&p, true, Some(id));
        p.zoom.steps = 7;
        h.track(&p, true, Some(id));
        // 欄を離れるまでは積まない（最初の画面は欄に入ったところで区切る）
        let n = h.list(true).count();
        h.track(&p, false, None);
        assert_eq!(h.list(true).count(), n + 1);
        while !h.hist.is_empty(true) {
            h.step(&mut p, true);
        }
        assert!(Sets::of(&DocPanels::default()).changes(&p).is_empty());
        while !h.hist.is_empty(false) {
            h.step(&mut p, false);
        }
        assert_eq!(p.zoom.steps, 7);
        h.step(&mut p, true);
        p.zoom.steps = 9;
        h.commit(&p);
        assert_eq!(h.list(false).count(), 0);
    }

    /// 別の窓から続けて届いた変更は 1 段
    #[test]
    fn changes_from_a_window_join() {
        let mut p = DocPanels::default();
        let mut h = SetHist::default();
        h.settle(&p);
        for n in 1..5 {
            p.zoom.steps = n;
            h.remote = true;
            h.commit(&p);
        }
        assert_eq!(h.list(true).count(), 1);
        h.step(&mut p, true);
        assert_eq!(p.zoom.steps, DocPanels::default().zoom.steps);
        // この窓で変えた分は別の段
        p.zoom.steps = 8;
        h.commit(&p);
        p.zoom.steps = 9;
        h.commit(&p);
        assert_eq!(h.list(true).count(), 2);
    }
}
