//! 元に戻す・やり直すの段。組合せの文書の中の段は serve の段 1 本: 画面で変えて組み直すと、その名前で serve の段に積み、
//! 元に戻す・やり直すは serve の undo・redo（[`ServeHist`] が写し）。[`ComboHist`] は、変更を落ち着いたところで 1 段に
//! まとめて名前を付け、serve に積むまで持つ。段は文書の操作（戻す・やり直す）と前後の見え方で持ち（[`Undo`]）、戻すときは操作を
//! 文書に当てる。実行の設定の段は [`sets`]。文書を替えた段（新規・開く）と、serve に頼む所は使う側が持つ

use std::path::{Path, PathBuf};

use lensbench_core::history::History;
use lensbench_docedit::steps::Step;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::DocOp;
use serde_json::Value;

use crate::combo_doc::{ComboDoc, Snap};

pub(crate) mod set_lines;
pub mod sets;

/// 入力を受けている欄の印（使う側のツールキットの番号。同じ欄かだけを見る）
pub type Field = u64;

/// 組合せの元に戻す・やり直す段（組合せの系の変更は画面が持つ文書の変更なので、ここで積む）。段ごとに変更の名前
#[derive(Default)]
pub struct ComboHist {
    /// まだ serve に積んでいない段（組み直す前の変更と、読み込みが誤りになった変更。[`Self::sent_to_serve`]）
    hist: History<Undo, Step>,
    /// 読みに出して返事を待っている段（[`Self::land`] で serve の段か [`Self::hist`] になる）
    flight: Option<Flight>,
    /// 最後に組んだ文書より新しい段の数（組んだ後に積んだ段は、その読み込みには入らない）。組んだ文書より前に戻って
    /// いれば None（組んだファイルはもう今の段の途中に無い）
    newer: Option<usize>,
    /// 元に戻す・やり直すを待たせてから（[`crate::doc_core::DocCore::pending_undo`]）積んだ段の数。待たせた分は、これより前の段に当てる
    pub later: usize,
    /// serve の段より前の段（serve に初めて読む前の変更。serve の段が尽きたらここで戻す）
    base: History<Undo, Step>,
    /// 次に積む段の操作の種類（使う側が操作の前に決める。積んだら・変わらなければ消す）
    pub kind: Option<&'static str>,
    /// 今の系での面の値の符号（段の説明の面の値を、面の表の符号で言う。面の表の行が届くたびに替える）
    pub signs: crate::state_table::FaceSigns,
    /// 前の画面で、像面合わせを待って段を区切らなかった
    pub waited: bool,
    /// 最後に段に積んだ（落ち着いた）文書と見え方
    last: Option<Side>,
    /// last が今の文書と同じと確かめた版（版が同じ間は比べない）
    last_at: std::cell::Cell<Option<u64>>,
    /// 前の画面で入力を受けていた欄（欄を移ったら、前の欄の入力を 1 段にする）
    focus: Option<Field>,
    /// 次に組んで読むときに serve の段に積む名前（画面で変えた・戻した。serve の history にも 画面の変更を残す。
    /// 読みに出したら消す）
    pub serve_step: Option<String>,
    /// 次に積む段は serve から追った変更（serve の段には積まない）
    pub from_serve: bool,
    /// この組合せを serve に読んだ後（次の読み込みで serve の段を空にしない。開いた・作った・文書の段で戻した組合せは
    /// false で、最初の読み込みで serve の段を空から）
    pub serve_keep: bool,
    /// serve の段に積んだ 画面の段（名前と変わった所。serve の一覧の `{"gui": 名前}` に当てる。新しい方が後ろ）
    pub sent: Vec<Step>,
    /// [`Self::sent`] の段の前と後の文書（見え方は serve の文書に入らない）
    ends: Vec<[lensbench_docedit::doc::Doc; 2]>,
    /// 最後に組んだ文書が、まだ段にしていない変更の途中（ドラッグ・入力の途中）なら、その文書。serve には下書きとして
    /// 読ませる（[`lensbench_engine::LoadHistory::Draft`]）
    draft: Option<std::rc::Rc<Snap>>,
    /// serve の場にある下書き
    scene: Option<Drafted>,
}

/// serve に読ませた下書き
struct Drafted {
    doc: std::rc::Rc<Snap>,
    /// 下書きの文書のまま変更が終わって段になったなら、その段より新しい段の数
    held: Option<usize>,
}

impl Drafted {
    /// 文書 doc で変更が終わった
    fn settle(&mut self, doc: &ComboDoc) {
        if self.doc.same(doc) {
            self.held = Some(0);
        }
    }

    /// 手元の段を n 段戻した（back）・積んだ
    fn shifted(&mut self, back: bool, n: usize) {
        self.held = self
            .held
            .and_then(|k| if back { k.checked_sub(n) } else { Some(k + n) });
    }
}

/// serve に読みに出した組み直しの段
struct Flight {
    steps: History<Undo, Step>,
    /// 頼んだときの [`ComboHist::serve_step`]
    step: Option<String>,
    /// serve の段を残す読み方（段に積む・段をそのまま）
    push: bool,
    /// 読むファイル（返事が来るまで書き直さない）
    file: PathBuf,
    /// 下書きとして読ませた
    draft: Option<Drafted>,
}

/// 続けた変更の途中の 1 段（[`ComboHist::passed`]）
pub struct Passed {
    pub name: String,
    pub mark: lensbench_docedit::doc::Doc,
}

impl Passed {
    fn of(s: &Step, doc: &ComboDoc) -> Passed {
        Passed {
            name: s.title.clone(),
            mark: doc.mark_ref(),
        }
    }
}

/// 元に戻す・やり直すを待つ間にした編集の 1 段（[`ComboHist::peel`]・[`ComboHist::replay`]）
pub struct Later {
    before: Side,
    after: Side,
    what: Step,
}

/// from の元に戻す段を、to の元に戻す段の後ろに移す（どちらのやり直す段もそのまま）
fn pour(from: &mut History<Undo, Step>, to: &mut History<Undo, Step>) {
    let mut v: Vec<_> = std::iter::from_fn(|| from.pop(true)).collect();
    while let Some(x) = v.pop() {
        to.pass(false, x);
    }
}

/// 段の一方の側（落ち着いた文書）: 文書の正と見え方、段の名前に使う行
#[derive(Clone)]
pub struct Side {
    mark: lensbench_docedit::doc::Doc,
    rows: std::rc::Rc<lensbench_docedit::doc_view::DocView>,
}

impl Side {
    /// 文書の今の側（組合せの変更を当ててから）
    fn of(d: &mut ComboDoc) -> Side {
        let mark = d.mark();
        let rows = std::rc::Rc::new(mark.base_rows());
        Side { mark, rows }
    }

    /// 文書 d の今の側と同じ（正と見え方）
    fn is(&self, d: &ComboDoc) -> bool {
        d.is_at(&self.mark)
    }

    /// 文書 d をこの側にする
    fn put(self, d: &mut ComboDoc) -> Result<(), String> {
        d.put_mark(self.mark)
    }
}

/// 組合せの元に戻すの 1 段
enum Undo {
    /// 文書の操作: ops は今いる側の文書を段の向こう側の文書にする（元に戻す段なら前の文書へ、やり直す段なら後へ）。
    /// to・from は向こう側・今いる側の見え方（[`lensbench_docedit::gui_view::GuiView`]）。当てたら逆向きの操作を作って反対の段に移す
    /// （[`Undo::apply`]。積むときに作る操作は片向きだけ）
    Ops {
        ops: Vec<DocOp>,
        to: Box<lensbench_docedit::gui_view::GuiView>,
        from: Box<lensbench_docedit::gui_view::GuiView>,
        /// 試験だけ: 向こう側・今いる側の正（戻した正が同じかを見る）
        #[cfg(feature = "testing")]
        truths: Box<[std::sync::Arc<lensbench_project::Project>; 2]>,
    },
    /// 前後の片方が差の操作にできない段（向こう側の写し。当てると今の側と入れ替える）
    Snap(Box<Side>),
}

impl Undo {
    /// a から b に変えた後の、a に戻す段
    fn between(a: &Side, b: &Side) -> Undo {
        let ops = lensbench_project::doc_ops::diff(&b.mark.project, &a.mark.project).ok();
        match ops {
            Some(ops) => Undo::Ops {
                ops,
                to: Box::new(a.mark.view.clone()),
                from: Box::new(b.mark.view.clone()),
                #[cfg(feature = "testing")]
                truths: Box::new([a.mark.project.clone(), b.mark.project.clone()]),
            },
            None => Undo::Snap(Box::new(a.clone())),
        }
    }

    /// 文書 doc を段の向こう側にする（段はそのまま。逆向きの操作を作らない分、[`Undo::apply`] より軽い）
    fn peek(&self, doc: &mut ComboDoc) -> Result<(), String> {
        match self {
            Undo::Ops { ops, to, .. } => doc.apply_ops(ops, Some(to)).map(|_| ()),
            Undo::Snap(x) => (**x).clone().put(doc),
        }
    }

    /// 文書 doc に当てて段の向こう側へ移る（当てられなければ誤り、文書は変えない）。当てた段は逆向きになり、
    /// そのまま反対の段に積める
    fn apply(&mut self, doc: &mut ComboDoc) -> Result<(), String> {
        let Undo::Ops {
            ops,
            to,
            from,
            #[cfg(feature = "testing")]
            truths,
        } = self
        else {
            let Undo::Snap(x) = self else { unreachable!() };
            let now = Side::of(doc);
            std::mem::replace(&mut **x, now).put(doc)?;
            return Ok(());
        };
        let prev = Side::of(doc);
        let t = prev.mark.project.clone();
        doc.apply_ops(ops, Some(to))?;
        // 試験だけ: 戻した正は段を積んだときの正と同じ
        #[cfg(feature = "testing")]
        assert!(
            *doc.truth_ref() == *truths[0],
            "undo doesn't restore the document: {ops:?}"
        );
        let back = lensbench_project::doc_ops::diff(doc.truth_ref(), &t).ok();
        match back {
            Some(back) => {
                *ops = back;
                std::mem::swap(to, from);
                #[cfg(feature = "testing")]
                truths.swap(0, 1);
            }
            None => *self = Undo::Snap(Box::new(prev)),
        }
        Ok(())
    }
}

/// [`ComboHist::sent`] に覚えておく段の数（serve の段の上限と同じ）
const SENT_KEEP: usize = 100;

/// serve の元に戻す段の写し（serve の返事の `undo_list`・`redo_list` から。段の名前と、画面が初めて見た時刻）
#[derive(Default)]
pub struct ServeHist {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// redo の後ろの使えない段の数（[`Self::cut_redo`]）
    dead: usize,
}

impl ServeHist {
    /// 返事 v に段の一覧があれば写す。moved は元に戻す・やり直すの返事か。前からある段は時刻を引き継ぎ、新しい段は 画面が
    /// 積んだ段（sent）の時刻・変わった所を当てる（実行の設定の段と、時刻で順を合わせるため。[`sets::SetHist::merged`]）
    pub fn absorb(&mut self, v: &Value, sent: &[Step], moved: bool) {
        let (Some(u), Some(r)) = (v["undo_list"].as_array(), v["redo_list"].as_array()) else {
            return;
        };
        // 元に戻す段とやり直す段を古い順に並べると 1 本の列で、元に戻す・やり直すは列を変えずに境だけを動かす
        let line = |u: &[Step], r: &[Step]| -> Vec<Step> {
            u.iter().rev().chain(r).cloned().collect::<Vec<_>>()
        };
        let old = if moved || !r.is_empty() {
            line(&self.undo, &self.redo)
        } else {
            // 新しい段を積むと、やり直す段は無くなる
            line(&self.undo, &[])
        };
        let new: Vec<(String, &Value)> = u
            .iter()
            .rev()
            .chain(r)
            .map(|l| (serve_step_title(l), l))
            .collect();
        // 段の数の上限で古い段が落ちたら、その分ずらす
        let fits = |k: usize| old[k..].iter().zip(&new).all(|(o, n)| o.title == n.0);
        let old = &old[(0..old.len()).find(|k| fits(*k)).unwrap_or(0)..];
        let kept = (old.iter().zip(&new))
            .take_while(|(o, n)| o.title == n.0)
            .count();
        let mut out = old[..kept].to_vec();
        // 新しい段は、同じ名前の段があっても取り違えないよう、新しい方から順に当てる
        let mut sent = sent.iter().rev().filter(|s| !out.contains(s));
        let mut added: Vec<Step> = (new[kept..].iter().rev())
            .map(|(t, l)| {
                let gui = (l["gui"].as_str()).and_then(|g| {
                    let mut rest = sent.clone();
                    let s = rest.find(|s| s.title == g)?;
                    sent = rest;
                    Some(s.clone())
                });
                gui.unwrap_or_else(|| Step::new(t.clone(), Vec::new()))
            })
            .collect();
        added.reverse();
        out.extend(added);
        self.redo = out.split_off(u.len());
        out.reverse();
        self.undo = out;
        self.dead = self.dead.min(self.redo.len());
    }

    /// 今あるやり直す段を使えなくする: 変えた後の段なので、画面で新しく変えたら使わない。serve はその変更を積むときに
    /// 捨てるが、積む前に戻した変更（読み込みが誤りになったものなど）は serve に届かず、serve には残る
    pub fn cut_redo(&mut self) {
        self.dead = self.redo.len();
    }

    /// 段（元に戻す段は新しい順、やり直す段は次の順）
    pub fn list(&self, back: bool) -> &[Step] {
        if back {
            &self.undo
        } else {
            &self.redo[..self.redo.len() - self.dead]
        }
    }

    /// 段を空に（別の文書を開いた）
    pub fn clear(&mut self) {
        *self = ServeHist::default();
    }
}

/// serve の段の名前（`undo_list` の 1 つ）を一覧の 1 行に
pub fn serve_step_title(l: &Value) -> String {
    let names = |v: &Value| -> String {
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    };
    if let Some(s) = l["gui"].as_str() {
        return s.to_string();
    }
    if l.get("set").is_some() {
        return trf("Set {}", &[&names(&l["set"])]);
    }
    if l.get("edit").is_some() {
        return tr("Edit surfaces (serve)").into();
    }
    if l.get("doc").is_some() {
        return tr("From serve").into();
    }
    if let Some(f) = l["open"].as_str() {
        return trf("Open {}", &[&f]);
    }
    if let Some(f) = l["reload"].as_str() {
        return trf("Reload {}", &[&f]);
    }
    l.to_string()
}

impl ComboHist {
    /// 画面ごとに呼ぶ。組合せが変わって操作が終わったら（ポインタを離し入力欄を離れたか、別の欄へ移ったら）前を
    /// 積む。時間では区切らない。使う側は操作の前後でも区切る（[`Self::commit`]）。busy はポインタを押しているか
    /// 欄が入力を受けている、focus はその欄
    pub fn track(&mut self, doc: &mut ComboDoc, (busy, wait, focus): (bool, bool, Option<Field>)) {
        let moved = std::mem::replace(&mut self.focus, focus) != focus;
        let rev = doc.rev;
        if self.last.is_none() {
            self.settle(doc);
            return;
        }
        if self.last_at.get() == Some(rev) {
            return;
        }
        doc.sync();
        if self.last.as_ref().is_some_and(|l| l.is(doc)) {
            self.last_at.set(Some(rev));
            return;
        }
        // 続きを待っている間（wait）は、フォーカスが移っても区切らない
        if !wait && (!busy || moved) {
            self.commit(doc);
            self.last_at.set(Some(doc.rev));
        }
    }

    /// 前の落ち着いた組合せからの変更を積む（変わっていなければ何もしない）
    pub fn commit(&mut self, doc: &mut ComboDoc) {
        let kind = self.kind.take();
        doc.sync();
        if self.last.as_ref().is_some_and(|l| l.is(doc)) {
            return;
        }
        let last = self.last.take();
        self.settle(doc);
        self.last_at.set(None);
        let looked = |l: &Side, c: &Side| l.mark.differs_only_in_shown(&c.mark);
        if (last.as_ref().zip(self.last.as_ref())).is_some_and(|(l, c)| looked(l, c)) {
            // 状態・光束を選んで見ただけ: 段にせず、やり直す段も残す。serve には段をそのままで読ませる（下書きで読ませた
            // 後なら、serve は下書きの前の系から戻すので、そのままでよい）
            self.finish_draft(doc);
            self.from_serve = false;
            return;
        }
        let (Some(last), Some(cur)) = (last, self.last.as_ref()) else {
            return;
        };
        // 状態の表の行の並び・コメント行は見え方で、文書の値には差が無い
        let (v, w) = (&last.mark.view, &cur.mark.view);
        let rows = kind.is_none()
            && last.mark.project == cur.mark.project
            && (&v.mc_order, &v.mc_comments) != (&w.mc_order, &w.mc_comments);
        let mut what = lensbench_docedit::steps::describe_docs(
            [Some(&last.mark.project), Some(&cur.mark.project)],
            [&last.rows, &cur.rows],
            kind,
            &|id, i, key| self.signs.of(id, i, key),
        );
        if rows {
            what.title = tr("Rows of the state table").into();
        }
        if !std::mem::take(&mut self.from_serve) {
            self.serve_step = Some(what.title.clone());
        }
        // 新しく変えたら、どの層のやり直す段も捨てる（serve のやり直す段は次に積んだときに serve が捨てる）
        self.base.clear_redo();
        self.sent.push(what.clone());
        self.ends.push([last.mark.clone(), cur.mark.clone()]);
        let over = self.sent.len().saturating_sub(SENT_KEEP);
        self.sent.drain(..over);
        self.ends.drain(..over);
        let undo = Undo::between(&last, cur);
        self.hist.record(undo, what);
        self.later += 1;
        self.shifted(false, 1);
        self.finish_draft(doc);
        for d in self.drafts() {
            d.settle(doc);
        }
    }

    /// serve に積んだ段 s を元に戻した（back）・やり直した先の文書（段を積んだときの見え方つき）
    pub fn end_of(&self, s: &Step, back: bool) -> Option<&lensbench_docedit::doc::Doc> {
        let k = self.sent.iter().rposition(|x| x == s)?;
        Some(&self.ends[k][usize::from(!back)])
    }

    /// 変更が文書 doc で終わった: 最後に組んだ下書きのままなら、組んだ文書はここまで
    fn finish_draft(&mut self, doc: &ComboDoc) {
        if self.draft.as_ref().is_some_and(|d| d.same(doc)) {
            self.draft = None;
            self.newer = Some(0);
        }
    }

    /// serve の場にある・読みに出した下書き
    fn drafts(&mut self) -> impl Iterator<Item = &mut Drafted> {
        let flying = self.flight.as_mut().and_then(|f| f.draft.as_mut());
        self.scene.iter_mut().chain(flying)
    }

    /// 手元の段を n 段戻した（back）・積んだ: [`Self::newer`]・[`Drafted::held`] を合わせる
    fn shifted(&mut self, back: bool, n: usize) {
        if n == 0 {
            return;
        }
        self.newer = match self.newer {
            // 下書きを組んだ文書は、その次の段の途中
            Some(k) if back => k.checked_sub(n).filter(|k| *k > 0 || self.draft.is_none()),
            Some(k) => Some(k + n),
            None => None,
        };
        for d in self.drafts() {
            d.shifted(back, n);
        }
    }

    /// 今の文書 doc を組んだ
    pub fn built(&mut self, doc: &ComboDoc) {
        self.newer = Some(0);
        self.draft = self.pending(doc).then(|| Snap::of(doc).into());
    }

    /// 最後に組んだのは、変更の途中の文書（下書き）
    pub fn drafting(&self) -> bool {
        self.draft.is_some()
    }

    /// 変更の途中の文書 doc を組むのを待つ: 組んだ段をまだ読みに出していなければ、下書きで上書きしない（上書き
    /// すると、その段が次の変更と 1 段になる）
    pub fn holds_draft(&self, doc: &ComboDoc) -> bool {
        !self.drafting() && self.pending(doc)
    }

    /// 最後に組んだファイルを読んでよいか（組んだ後に、その文書より前へ戻っていない）
    pub fn can_read_built(&self) -> bool {
        self.newer.is_some()
    }

    /// 今の文書を落ち着いた文書にする（段にしない）
    fn settle(&mut self, doc: &mut ComboDoc) {
        self.last = Some(Side::of(doc));
        self.last_at.set(Some(doc.rev));
    }

    /// まだ段にしていない変更がある（最後に落ち着いた文書と今の文書が違う）
    fn pending(&self, cur: &ComboDoc) -> bool {
        self.last.as_ref().is_some_and(|l| !l.is(cur))
    }

    /// serve の段を戻した・進めた後の組合せ（doc の今の組合せ）を、段にせずに今の組合せにする
    pub fn adopt(&mut self, doc: &mut ComboDoc) {
        self.settle(doc);
        self.serve_step = None;
        self.scene = None;
    }

    pub fn can(&self, cur: &ComboDoc, back: bool) -> bool {
        if back {
            if !self.hist.is_empty(true) || self.flying() {
                return true;
            }
            let rev = cur.rev;
            if self.last_at.get() == Some(rev) {
                return false;
            }
            let differs = self.pending(cur);
            if !differs && self.last.is_some() {
                self.last_at.set(Some(rev));
            }
            differs
        } else {
            !self.hist.is_empty(false)
        }
    }

    /// 段の名前（元に戻す段は新しい順、やり直す段は次の順）
    pub fn list(&self, back: bool) -> Vec<Step> {
        let out = self.hist.labels(back);
        // 読みに出した段は、読めたらそのままの数で serve の段（段を空から読むなら serve の段より前の段）になる
        let sent = self.flight.as_ref().filter(|_| back);
        let sent = sent.map(|f| f.steps.labels(true));
        out.chain(sent.into_iter().flatten()).cloned().collect()
    }

    /// まだ serve に積んでいない元に戻す（back）・やり直す段の数
    pub fn local_len(&self, back: bool) -> usize {
        self.hist.len(back)
    }

    /// まだ serve に積んでいないやり直す段を捨てる
    pub fn clear_local_redo(&mut self) {
        self.hist.clear_redo();
    }

    /// 試験だけ: まだ serve に積んでいない一番新しい段を、文書の操作で持っている（写しでない）
    #[cfg(feature = "testing")]
    pub fn top_is_ops(&self) -> bool {
        matches!(self.hist.top(true), Some((Undo::Ops { .. }, _)))
    }

    /// 段を読みに出して、返事を待っている
    pub fn flying(&self) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|f| !f.steps.is_empty(true))
    }

    /// まだ serve に積んでいない段を n 段戻す（back）・やり直す（doc に当てる）。動かした段の数と
    /// 当てられなかった誤り（組み直すと、残った変更を一番上の段の名前で serve に積む）
    pub fn step(&mut self, doc: &mut ComboDoc, back: bool, n: usize) -> (usize, Option<String>) {
        self.commit(doc);
        let r = walk(&mut self.hist, doc, back, n);
        if r.0 > 0 {
            self.shifted(back, r.0);
            self.serve_step = self.hist.top(true).map(|t| t.1.title.clone());
            self.settle(doc);
            self.last_at.set(None);
        }
        r
    }

    /// serve の段より前の段を n 段戻す・やり直す（戻した組合せは serve の段を空から読む）。[`Self::step`] と同じ
    pub fn step_base(
        &mut self,
        doc: &mut ComboDoc,
        back: bool,
        n: usize,
    ) -> (usize, Option<String>) {
        let r = walk(&mut self.base, doc, back, n);
        if r.0 > 0 {
            self.serve_keep = false;
            self.serve_step = None;
            self.newer = None;
            self.settle(doc);
            self.last_at.set(None);
        }
        r
    }

    /// 組合せを serve に読みに出した: まだ積んでいない段の行き先は返事で決まる（[`Self::land`]）。push は serve の
    /// 段を残す読み方（段に積む・段をそのまま）。変更の途中の文書（下書き）なら、場の下書きで
    /// 終わった段までを出し、ほかは手元に残す
    pub fn sent_to_serve(&mut self, push: bool, file: &Path) {
        let settled = self.settled();
        let step = match self.draft {
            None => self.sent_step(),
            Some(_) => settled.and_then(|k| self.hist.labels(true).nth(k).map(|s| s.title.clone())),
        };
        let mut steps = History::default();
        pour(&mut self.hist, &mut steps);
        // 読むファイルより新しい段は手元に残す。下書きなら、場の下書きで終わった段より新しい段（無ければ全部）
        let keep = match (&self.draft, settled) {
            (None, _) => self.newer.unwrap_or(0),
            (_, Some(k)) => k,
            (_, None) => steps.len(true),
        };
        let newer: Vec<_> = (0..keep).map_while(|_| steps.pop(true)).collect();
        for x in newer.into_iter().rev() {
            self.hist.pass(false, x);
        }
        self.flight = Some(Flight {
            steps,
            step,
            push,
            file: file.to_path_buf(),
            draft: self.draft.clone().map(|doc| Drafted { doc, held: None }),
        });
        // 残した段は次に組んだときに積む
        self.serve_step = self.hist.top(true).map(|t| t.1.title.clone());
    }

    /// 最後に組んだ文書を読むときに serve の段に積む名前（組んだ後に積んだ段は除く。無ければ段をそのまま）
    pub fn sent_step(&self) -> Option<String> {
        match self.newer {
            Some(k) if k > 0 => {
                let x = self.hist.labels(true).nth(k);
                x.map(|s| s.title.clone())
            }
            _ => self.serve_step.clone(),
        }
    }

    /// 場の下書きの文書のまま終わった変更の段で、最後に組んだ文書より前のもの（新しい方から数えた番号）。serve には
    /// 下書きとしか読ませていないので、次に読ませるときに積む（段を空から読むなら積まない）
    fn settled(&self) -> Option<usize> {
        let held = self.scene.as_ref()?.held?;
        let before = self.drafting() || held > self.newer.unwrap_or(0);
        (self.serve_keep && before).then_some(held)
    }

    /// 読みに出した段を 1 つずつ serve に積むための、段の名前とその変更の後の文書（古い順）。built は読ませる文書。
    /// 下書きでなければ、一番上の段は読ませる文書そのものなので除く。serve の段を空から読むなら無い
    pub fn passed(&mut self, built: &lensbench_docedit::doc::Doc) -> Vec<Passed> {
        let Some(f) = self.flight.as_mut().filter(|f| f.push) else {
            return Vec::new();
        };
        let n = f.steps.len(true);
        let mut out = Vec::new();
        // 下書きの前の文書は、終わった下書き（場の文書）
        let top = match (&f.draft, &self.scene) {
            (None, _) => built,
            (Some(_), Some(s)) if n > 0 => match s.doc.get() {
                Some(m) => m,
                None => return out,
            },
            _ => return out,
        };
        if f.draft.is_none() && n < 2 {
            return out;
        }
        let mut doc = ComboDoc::of_mark(top.clone());
        if f.draft.is_some() {
            out.extend(f.steps.top(true).map(|(_, s)| Passed::of(s, &doc)));
        }
        // 1 段ずつ戻しながら写す（当てられない段があれば、それより前は 1 段にまとまる）
        let steps: Vec<_> = std::iter::from_fn(|| f.steps.pop(true)).collect();
        for w in steps.windows(2) {
            if w[0].0.peek(&mut doc).is_err() {
                break;
            }
            out.push(Passed::of(&w[1].1, &doc));
        }
        for x in steps.into_iter().rev() {
            f.steps.pass(false, x);
        }
        out.reverse();
        out
    }

    /// 読みに出して返事を待っているファイル
    pub fn reading(&self) -> Option<&Path> {
        self.flight.as_ref().map(|f| f.file.as_path())
    }

    /// 新しい方の n 段の編集を文書 doc から外す（古い順に返す）。[`Self::replay`] と組で使う
    pub fn peel(&mut self, doc: &mut ComboDoc, n: usize) -> Vec<Later> {
        let mut out = Vec::new();
        for _ in 0..n {
            let Some((mut x, what)) = self.hist.pop(true) else {
                break;
            };
            let after = Side::of(doc);
            if x.apply(doc).is_err() {
                self.hist.pass(false, (x, what));
                break;
            }
            out.push(Later {
                before: Side::of(doc),
                after,
                what,
            });
        }
        out.reverse();
        self.shifted(true, out.len());
        if !out.is_empty() {
            self.settle(doc);
            self.serve_step = self.hist.top(true).map(|t| t.1.title.clone());
        }
        out
    }

    /// 外した編集を、元に戻した・やり直した文書 doc に当て直して積む。編集が変えた値だけを当てる（同じ項目の別の所に、
    /// 戻した値が復活しないように。[`lensbench_docedit::undo_part::redo_part`]）。当たらない編集があれば（戻して無くなった要素を
    /// 変えたなど）、編集の後の文書をそのまま残す 1 段にして false（元に戻すは当たらなかったことになる）
    pub fn replay(&mut self, doc: &mut ComboDoc, edits: Vec<Later>) -> bool {
        self.later = 0;
        let mut fits = true;
        let last = edits.last().map(|e| (e.after.clone(), e.what.clone()));
        for e in edits {
            let prev = Side::of(doc);
            let (a, b) = (&e.before.mark, &e.after.mark);
            let view =
                lensbench_docedit::gui_view::GuiView::redo_part(&a.view, &b.view, &prev.mark.view);
            let now = &prev.mark.project;
            let done = lensbench_docedit::undo_part::redo_part(&a.project, &b.project, now)
                .and_then(|p| lensbench_project::doc_ops::diff(now, &p).ok())
                .is_some_and(|ops| doc.apply_ops(&ops, Some(&view)).is_ok());
            let mut what = e.what;
            if !done {
                fits = false;
                if let Some((side, w)) = last.clone() {
                    what = w;
                    // 開いていた文書の写しなので当たる
                    let _ = side.put(doc);
                }
            }
            if !prev.is(doc) {
                let undo = Undo::between(&prev, &Side::of(doc));
                self.serve_step = Some(what.title.clone());
                self.hist.record(undo, what);
                self.later += 1;
                self.shifted(false, 1);
            }
            if !fits {
                break;
            }
        }
        self.settle(doc);
        fits
    }

    /// 読みに出した組合せの返事が来た。読めた（ok）なら、段は serve の 1 段になったので消す（段を空から読んだなら、
    /// serve の段より前の段に移す）。誤りなら serve には積まれていないので、まだ積んでいない段に戻す
    pub fn land(&mut self, ok: bool) {
        let Some(mut f) = self.flight.take() else {
            return;
        };
        if ok {
            self.scene = f.draft;
            if !f.push {
                pour(&mut f.steps, &mut self.base);
            }
            return;
        }
        // 待っている間に積んだ段は、その後ろに（場は前のまま。[`Self::scene`] もそのまま）
        pour(&mut self.hist, &mut f.steps);
        pour(&mut f.steps, &mut self.hist);
        self.serve_step = self.serve_step.take().or(f.step);
        if !f.push {
            // serve の場は前の文書のまま: 次も段を空から
            self.serve_keep = false;
        }
    }

    /// serve の段より前の段・まだ積んでいない段の名前（元に戻す段は新しい順、やり直す段は次の順）
    pub fn base_list(&self, back: bool) -> Vec<Step> {
        self.base.labels(back).cloned().collect()
    }

    /// まだ serve に積んでいない変更がある（段・段にしていない変更）
    /// 画面ごとに何度も読むので、組合せの版 rev で段の後に変わっていないと分かれば丸ごと比べない
    pub fn unsent(&self, cur: &ComboDoc) -> bool {
        !self.hist.is_empty(true)
            || self.flying()
            || (self.last_at.get() != Some(cur.rev) && self.pending(cur))
    }
}

/// 段 h を n 段戻す（back）・やり直す: 段を文書 doc に当て、反対の段に積む。動かした段の数と、当てられなかった
/// 誤り（その段で止め、段はそのまま残す）
fn walk(
    h: &mut History<Undo, Step>,
    doc: &mut ComboDoc,
    back: bool,
    n: usize,
) -> (usize, Option<String>) {
    let mut moved = 0;
    for _ in 0..n.max(1) {
        let Some((mut x, what)) = h.pop(back) else {
            break;
        };
        if let Err(e) = x.apply(doc) {
            h.pass(!back, (x, what));
            return (moved, Some(e));
        }
        h.pass(back, (x, what));
        moved += 1;
    }
    (moved, None)
}
