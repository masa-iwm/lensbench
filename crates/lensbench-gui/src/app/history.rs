//! 元に戻す・やり直す。1 本の履歴で、今の文書の中の段（組合せの段）の先に、文書を替えた段（新規・開く）が続く。
//! 文書を替えた段を戻すと前の文書（とその中の段）に戻る。組合せの文書の中の段は serve の段 1 本: GUI で変えて組み直すと
//! その名前で serve の段に積み、元に戻す・やり直すは serve の undo・redo（[`ServeHist`]。serve の外から戻しても同じ段）。
//! GUI の組合せの段（[`ComboHist`]）は、変更を落ち着いたところで 1 段にまとめて名前を付ける役。段は文書の操作
//! （戻す・やり直す）と前後の見え方で持ち（[`Undo`]）、戻すときは操作を文書に当てて組合せを合わせる

use super::*;
use lensbench_core::history::History;
use lensbench_project::doc_ops::DocOp;

#[path = "hist_names.rs"]
pub(super) mod hist_names;
#[path = "history_ui.rs"]
mod history_ui;
pub(super) use history_ui::UNDO_W;
pub(crate) use lensbench_docedit::steps::Step;

/// 組合せの元に戻す・やり直す段（組合せの系の変更は GUI の組合せのデータなので、ここで積む）。段ごとに変更の名前
#[derive(Default)]
pub(super) struct ComboHist {
    /// まだ serve に積んでいない段（組み直す前の変更と、読み込みが誤りになった変更。[`Self::sent_to_serve`]）
    hist: History<Undo, Step>,
    /// 読みに出して返事を待っている段（[`Self::land`] で serve の段か [`Self::hist`] になる）
    flight: Option<Flight>,
    /// 最後に組んだ文書より新しい段の数（組んだ後に積んだ段は、その読み込みには入らない）。組んだ文書より前に戻って
    /// いれば None（組んだファイルはもう今の段の途中に無い）
    newer: Option<usize>,
    /// 元に戻す・やり直すを待たせてから（[`Doc::pending_undo`]）積んだ段の数。待たせた分は、これより前の段に当てる
    later: usize,
    /// serve の段より前の段（serve に初めて読む前の変更。serve の段が尽きたらここで戻す）
    base: History<Undo, Step>,
    /// 次に積む段の操作の種類（[`App::update`] が操作の前に決める。積んだら・変わらなければ消す）
    pub(super) kind: Option<&'static str>,
    /// 今の系での面の値の符号（段の説明の面の値を、面の表の符号で言う。面の表の行が届くたびに替える）
    pub(super) signs: lensbench_gui_model::state_table::FaceSigns,
    /// 像面を近軸の焦点へ動かす計算を頼んだ（足した・複製した変更に続く、[`Core::refocusing`]）
    pub(super) focusing: bool,
    /// 前の画面で、像面合わせを待って段を区切らなかった
    pub(super) waited: bool,
    /// 最後に段に積んだ（落ち着いた）文書と見え方
    last: Option<Side>,
    /// last が今の文書と同じと確かめた版（版が同じ間は比べない）
    last_at: std::cell::Cell<Option<u64>>,
    /// 前の画面で入力を受けていた欄（欄を移ったら、前の欄の入力を 1 段にする）
    focus: Option<egui::Id>,
    /// 次に組んで読むときに serve の段に積む名前（GUI で変えた・戻した。serve の history にも GUI の変更を残す。
    /// 読みに出したら消す、[`Core::load_req`]）
    pub(super) serve_step: Option<String>,
    /// 次に積む段は serve から追った変更（serve の段には積まない、[`Core::followed`]）
    pub(super) from_serve: bool,
    /// この組合せを serve に読んだ後（次の読み込みで serve の段を空にしない。開いた・作った・文書の段で戻した組合せは
    /// false で、最初の読み込みで serve の段を空から）
    pub(super) serve_keep: bool,
    /// serve の段に積んだ GUI の段（名前と変わった所。serve の一覧の `{"gui": 名前}` に当てる。新しい方が後ろ）
    pub(super) sent: Vec<Step>,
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
    fn settle(&mut self, doc: &crate::combo_doc::ComboDoc) {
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
    /// 読むファイル（返事が来るまで書き直さない、[`Core::build_combo_with`]）
    file: PathBuf,
    /// 下書きとして読ませた
    draft: Option<Drafted>,
}

/// 続けた変更の途中の 1 段（[`ComboHist::passed`]）
pub(super) struct Passed {
    pub(super) name: String,
    pub(super) mark: lensbench_docedit::doc::Doc,
}

impl Passed {
    fn of(s: &Step, doc: &crate::combo_doc::ComboDoc) -> Passed {
        Passed {
            name: s.title.clone(),
            mark: doc.mark_ref(),
        }
    }
}

/// 元に戻す・やり直すを待つ間にした編集の 1 段（[`ComboHist::peel`]・[`ComboHist::replay`]）
struct Later {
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
pub(super) struct Side {
    mark: lensbench_docedit::doc::Doc,
    rows: std::rc::Rc<lensbench_docedit::doc_view::DocView>,
}

impl Side {
    /// 文書の今の側（組合せの変更を当ててから）
    fn of(d: &mut crate::combo_doc::ComboDoc) -> Side {
        let mark = d.mark();
        let rows = std::rc::Rc::new(mark.base_rows());
        Side { mark, rows }
    }

    /// 文書 d の今の側と同じ（正と見え方）
    fn is(&self, d: &crate::combo_doc::ComboDoc) -> bool {
        d.is_at(&self.mark)
    }

    /// 文書 d をこの側にする
    fn put(self, d: &mut crate::combo_doc::ComboDoc) -> Result<(), String> {
        d.put_mark(self.mark)
    }
}

/// 組合せの元に戻すの 1 段
pub(super) enum Undo {
    /// 文書の操作: ops は今いる側の文書を段の向こう側の文書にする（元に戻す段なら前の文書へ、やり直す段なら後へ）。
    /// to・from は向こう側・今いる側の見え方（[`lensbench_docedit::gui_view::GuiView`]）。当てたら逆向きの操作を作って反対の段に移す
    /// （[`Undo::apply`]。積むときに作る操作は片向きだけ）
    Ops {
        ops: Vec<DocOp>,
        to: Box<lensbench_docedit::gui_view::GuiView>,
        from: Box<lensbench_docedit::gui_view::GuiView>,
        /// 試験だけ: 向こう側・今いる側の正（戻した正が同じかを見る）
        #[cfg(test)]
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
                #[cfg(test)]
                truths: Box::new([a.mark.project.clone(), b.mark.project.clone()]),
            },
            None => Undo::Snap(Box::new(a.clone())),
        }
    }

    /// 文書 doc を段の向こう側にする（段はそのまま。逆向きの操作を作らない分、[`Undo::apply`] より軽い）
    fn peek(&self, doc: &mut crate::combo_doc::ComboDoc) -> Result<(), String> {
        match self {
            Undo::Ops { ops, to, .. } => doc.apply_ops(ops, Some(to)).map(|_| ()),
            Undo::Snap(x) => (**x).clone().put(doc),
        }
    }

    /// 文書 doc に当てて段の向こう側へ移る（当てられなければ誤り、文書は変えない）。当てた段は逆向きになり、
    /// そのまま反対の段に積める
    fn apply(&mut self, doc: &mut crate::combo_doc::ComboDoc) -> Result<(), String> {
        let Undo::Ops {
            ops,
            to,
            from,
            #[cfg(test)]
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
        #[cfg(test)]
        assert!(
            *doc.truth_ref() == *truths[0],
            "undo doesn't restore the document: {ops:?}"
        );
        let back = lensbench_project::doc_ops::diff(doc.truth_ref(), &t).ok();
        match back {
            Some(back) => {
                *ops = back;
                std::mem::swap(to, from);
                #[cfg(test)]
                truths.swap(0, 1);
            }
            None => *self = Undo::Snap(Box::new(prev)),
        }
        Ok(())
    }
}

/// [`ComboHist::sent`] に覚えておく段の数（serve の段の上限と同じ）
const SENT_KEEP: usize = 100;

/// serve の元に戻す段の写し（serve の返事の `undo_list`・`redo_list` から。段の名前と、GUI が初めて見た時刻）
#[derive(Default)]
pub(super) struct ServeHist {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// redo の後ろの使えない段の数（[`Self::cut_redo`]）
    dead: usize,
}

impl ServeHist {
    /// 返事 v に段の一覧があれば写す（古い方から名前が同じ段は時刻を引き継ぐ。GUI が積んだ段は sent の名前・変わった所）
    pub(super) fn absorb(&mut self, v: &Value, sent: &[Step]) {
        let (Some(u), Some(r)) = (v["undo_list"].as_array(), v["redo_list"].as_array()) else {
            return;
        };
        let carry = |old: &[Step], new: &[Value]| -> Vec<Step> {
            let pool: Vec<&Step> = old
                .iter()
                .rev()
                .chain(self.undo.iter().chain(&self.redo))
                .collect();
            let mut out: Vec<Step> = new
                .iter()
                .rev()
                .enumerate()
                .map(|(i, l)| {
                    let t = serve_step_title(l);
                    let gui = l["gui"]
                        .as_str()
                        .and_then(|g| sent.iter().rev().find(|s| s.title == g));
                    let mut s = gui
                        .cloned()
                        .unwrap_or_else(|| Step::new(t.clone(), Vec::new()));
                    if let Some(o) = pool.get(i).filter(|o| o.title == t) {
                        s.at = o.at;
                    }
                    s
                })
                .collect();
            out.reverse();
            out
        };
        let undo = carry(&self.undo, u);
        let redo = carry(&self.redo, r);
        (self.undo, self.redo) = (undo, redo);
        self.dead = self.dead.min(self.redo.len());
    }

    /// 今あるやり直す段を使えなくする: 変えた後の段なので、GUI で新しく変えたら使わない。serve はその変更を積むときに
    /// 捨てるが、積む前に戻した変更（読み込みが誤りになったものなど）は serve に届かず、serve には残る
    fn cut_redo(&mut self) {
        self.dead = self.redo.len();
    }

    /// 段（元に戻す段は新しい順、やり直す段は次の順）
    pub(super) fn list(&self, back: bool) -> &[Step] {
        if back {
            &self.undo
        } else {
            &self.redo[..self.redo.len() - self.dead]
        }
    }

    /// 段を空に（別の文書を開いた）
    pub(super) fn clear(&mut self) {
        *self = ServeHist::default();
    }
}

/// serve の段の名前（`undo_list` の 1 つ）を一覧の 1 行に
pub(super) fn serve_step_title(l: &Value) -> String {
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

/// 文書の写し（新規・開くの前の状態。戻すときに当てる）
pub(super) struct NewSnap {
    combo: lensbench_docedit::doc::Doc,
    combo_hist: ComboHist,
    file: Option<PathBuf>,
    summary: Option<Value>,
    built: Option<Value>,
    built_key: Option<super::follow::DocKey>,
    built_combo: crate::combo_doc::Snap,
    combo_path: Option<PathBuf>,
    doc_path: Option<PathBuf>,
    doc_from: Option<PathBuf>,
    saved_combo: crate::combo_doc::Snap,
    /// 実行の履歴（回っている実行は今の画面に残す）
    runs: crate::run_data::Runs,
    /// 比べる相手と控え、控えの変更をまだ保存していないか
    board: (lensbench_docedit::board::Board, bool),
}

impl ComboHist {
    /// 画面ごとに呼ぶ。組合せが変わって操作が終わったら（ポインタを離し入力欄を離れたか、別の欄へ移ったら）前を
    /// 積む。時間では区切らない。操作（[`Msg`]）の前後でも区切る（[`App::update`]）。busy はポインタを押しているか
    /// 欄が入力を受けている、focus はその欄
    pub(super) fn track(
        &mut self,
        doc: &mut crate::combo_doc::ComboDoc,
        (busy, wait, focus): (bool, bool, Option<egui::Id>),
    ) {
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
    pub(super) fn commit(&mut self, doc: &mut crate::combo_doc::ComboDoc) {
        let kind = self.kind.take();
        doc.sync();
        if self.last.as_ref().is_some_and(|l| l.is(doc)) {
            return;
        }
        let last = self.last.take();
        self.settle(doc);
        self.last_at.set(None);
        let (Some(last), Some(cur)) = (last, self.last.as_ref()) else {
            return;
        };
        let what = lensbench_docedit::steps::describe_docs(
            [Some(&last.mark.project), Some(&cur.mark.project)],
            [&last.rows, &cur.rows],
            kind,
            &|id, i, key| self.signs.of(id, i, key),
        );
        if !std::mem::take(&mut self.from_serve) {
            self.serve_step = Some(what.title.clone());
        }
        // 新しく変えたら、どの層のやり直す段も捨てる（serve のやり直す段は次に積んだときに serve が捨てる）
        self.base.clear_redo();
        self.sent.push(what.clone());
        let over = self.sent.len().saturating_sub(SENT_KEEP);
        self.sent.drain(..over);
        let undo = Undo::between(&last, cur);
        self.hist.record(undo, what);
        self.later += 1;
        self.shifted(false, 1);
        if self.draft.as_ref().is_some_and(|d| d.same(doc)) {
            // 最後に組んだ下書きのまま終わった: 組んだ文書はこの段まで
            self.draft = None;
            self.newer = Some(0);
        }
        for d in self.drafts() {
            d.settle(doc);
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
    pub(super) fn built(&mut self, doc: &crate::combo_doc::ComboDoc) {
        self.newer = Some(0);
        self.draft = self.pending(doc).then(|| Snap::of(doc).into());
    }

    /// 最後に組んだのは、変更の途中の文書（下書き）
    pub(super) fn drafting(&self) -> bool {
        self.draft.is_some()
    }

    /// 変更の途中の文書 doc を組むのを待つ: 組んだ段をまだ読みに出していなければ、下書きで上書きしない（上書き
    /// すると、その段が次の変更と 1 段になる）
    pub(super) fn holds_draft(&self, doc: &crate::combo_doc::ComboDoc) -> bool {
        !self.drafting() && self.pending(doc)
    }

    /// 最後に組んだファイルを読んでよいか（組んだ後に、その文書より前へ戻っていない）
    pub(super) fn can_read_built(&self) -> bool {
        self.newer.is_some()
    }

    /// 今の文書を落ち着いた文書にする（段にしない）
    fn settle(&mut self, doc: &mut crate::combo_doc::ComboDoc) {
        self.last = Some(Side::of(doc));
        self.last_at.set(Some(doc.rev));
    }

    /// まだ段にしていない変更がある（最後に落ち着いた文書と今の文書が違う）
    fn pending(&self, cur: &crate::combo_doc::ComboDoc) -> bool {
        self.last.as_ref().is_some_and(|l| !l.is(cur))
    }

    /// serve の段を戻した・進めた後の組合せ（doc の今の組合せ）を、段にせずに今の組合せにする
    pub(super) fn adopt(&mut self, doc: &mut crate::combo_doc::ComboDoc) {
        self.settle(doc);
        self.serve_step = None;
        self.scene = None;
    }

    pub(super) fn can(&self, cur: &crate::combo_doc::ComboDoc, back: bool) -> bool {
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
    pub(super) fn list(&self, back: bool) -> Vec<Step> {
        let out = self.hist.labels(back);
        // 読みに出した段は、読めたらそのままの数で serve の段（段を空から読むなら serve の段より前の段）になる
        let sent = self.flight.as_ref().filter(|_| back);
        let sent = sent.map(|f| f.steps.labels(true));
        out.chain(sent.into_iter().flatten()).cloned().collect()
    }

    /// 段を読みに出して、返事を待っている
    fn flying(&self) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|f| !f.steps.is_empty(true))
    }

    /// まだ serve に積んでいない段を n 段戻す（back）・やり直す（doc に当てる）。動かした段の数と
    /// 当てられなかった誤り（組み直すと、残った変更を一番上の段の名前で serve に積む）
    pub(super) fn step(
        &mut self,
        doc: &mut crate::combo_doc::ComboDoc,
        back: bool,
        n: usize,
    ) -> (usize, Option<String>) {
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
    pub(super) fn step_base(
        &mut self,
        doc: &mut crate::combo_doc::ComboDoc,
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
    pub(super) fn sent_to_serve(&mut self, push: bool, file: &Path) {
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
    pub(super) fn sent_step(&self) -> Option<String> {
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
    pub(super) fn passed(&mut self, built: &lensbench_docedit::doc::Doc) -> Vec<Passed> {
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
        let mut doc = crate::combo_doc::ComboDoc::of_mark(top.clone());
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
    pub(super) fn reading(&self) -> Option<&Path> {
        self.flight.as_ref().map(|f| f.file.as_path())
    }

    /// 新しい方の n 段の編集を文書 doc から外す（古い順に返す）。[`Self::replay`] と組で使う
    fn peel(&mut self, doc: &mut crate::combo_doc::ComboDoc, n: usize) -> Vec<Later> {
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
    fn replay(&mut self, doc: &mut crate::combo_doc::ComboDoc, edits: Vec<Later>) -> bool {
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
    pub(super) fn land(&mut self, ok: bool) {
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
    pub(super) fn base_list(&self, back: bool) -> Vec<Step> {
        self.base.labels(back).cloned().collect()
    }

    /// まだ serve に積んでいない変更がある（段・段にしていない変更）
    /// 画面ごとに何度も読むので、組合せの版 rev で段の後に変わっていないと分かれば丸ごと比べない
    pub(super) fn unsent(&self, cur: &crate::combo_doc::ComboDoc) -> bool {
        !self.hist.is_empty(true)
            || self.flying()
            || (self.last_at.get() != Some(cur.rev) && self.pending(cur))
    }
}

/// 段 h を n 段戻す（back）・やり直す: 段を文書 doc に当て、反対の段に積む。動かした段の数と、当てられなかった
/// 誤り（その段で止め、段はそのまま残す）
fn walk(
    h: &mut History<Undo, Step>,
    doc: &mut crate::combo_doc::ComboDoc,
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

/// 文書を替えた段の履歴
#[derive(Default)]
pub(super) struct DocHist {
    /// 前の文書の写し。段の名前は新規・開くなど
    hist: History<NewSnap, Step>,
    /// 文書の段を戻した・やり直した直後の文書（文書を変えたら、やり直す段は使わない）
    at: Option<crate::combo_doc::Snap>,
    /// 開くの前に段を積み、まだ読めていない（読めなければ前の文書に戻す）
    pub(super) opening: bool,
    /// 次に開くのは起動で渡されたファイル（[`Core::open_at_start`]）
    at_start: bool,
    /// 読めたら、開くの前に積んだ段を消す（前の文書に失うものが無い。[`Core::push_opening`]）
    forget: bool,
}

impl DocHist {
    /// 文書の中の編集をした（やり直す段は捨てる）
    pub(super) fn edited(&mut self) {
        self.hist.clear_redo();
    }
}

impl Core {
    /// 文書が空（組合せも開いた系も無い）
    pub(super) fn doc_empty(&self) -> bool {
        self.d.sys.summary.is_none() && !self.d.sys.emptied && self.d.doc.view().is_empty()
    }

    /// 組んだ文書から要素を全部消した（組合せでない系を開いているときの空の文書は違う）
    pub(super) fn lost_all(&self) -> bool {
        let built = self.d.loc.built_combo.get();
        built.is_some_and(|m| !m.project.blocks.is_empty()) && self.d.doc.view().is_empty()
    }

    /// 要素を全部消した文書は組めないので、画面の表・図・解析を空の文書と同じにし、前の操作の誤りも消す。要素が戻ったら
    /// 組み直す
    pub(super) fn show_emptied(&mut self) {
        if self.busy_core() {
            return;
        }
        if self.lost_all() && self.d.sys.summary.is_some() {
            self.clear_doc_views();
            self.d.sys.summary = None;
            self.d.sys.gaps = None;
            self.d.sys.emptied = true;
            if self.d.status.error {
                self.d.status = Status::default();
            }
        } else if self.d.sys.emptied && !self.d.doc.view().is_empty() {
            self.d.sys.emptied = false;
            self.build_doc();
        }
    }

    /// 今の文書を写しに移す（文書の欄は空になる）
    fn take_snap(&mut self) -> NewSnap {
        // 戻すときは serve の段を空から読むので、返事を待っている段も手元に。待たせた元に戻すはこの文書のもの
        self.d.combo_hist.land(false);
        self.d.pending_undo = None;
        // 待っている読み込みはこの文書のもの
        self.d.sys.loading = Default::default();
        self.d.sys.loaded = Default::default();
        self.d.sys.emptied = false;
        self.d.layout_old = self.d.layout_data.is_some();
        self.drop_kept(self.d.id);
        NewSnap {
            combo: {
                let m = self.d.doc.mark();
                self.d.doc.clear();
                m
            },
            combo_hist: std::mem::take(&mut self.d.combo_hist),
            file: self.d.loc.file.take(),
            summary: self.d.sys.summary.take(),
            built: self.d.loc.built.take(),
            built_key: self.d.loc.built_key.take(),
            built_combo: std::mem::take(&mut self.d.loc.built_combo),
            combo_path: self.d.loc.combo_path.take(),
            doc_path: self.d.loc.doc_path.take(),
            doc_from: self.d.loc.doc_from.take(),
            saved_combo: std::mem::take(&mut self.d.loc.saved_combo),
            runs: self.d.p.runs.leave(),
            board: (
                std::mem::take(&mut self.d.p.board),
                std::mem::take(&mut self.d.p.keeps_unsaved),
            ),
        }
    }

    /// 画面の表・図・解析を空の文書に合わせる
    fn clear_doc_views(&mut self) {
        self.d.p.combo_view = combo::View::default();
        self.d.p.sel = Default::default();
        self.d.sys.info = None;
        self.d.rev += 1;
        self.d.layout_data = None;
        self.d.layout_old = false;
        self.d.overlay = Default::default();
        self.d.load_stale = false;
        self.d.p.ld.reset();
        self.d.sys.ld_rows.clear();
        self.d.sys.ld_units.clear();
        self.d.sys.ld_blocks.clear();
        self.d.sys.param_vals.clear();
        // 注意と、その行の元（元に戻すと集め直す）
        self.d.sys.notices = Default::default();
        self.d.sys.builtin_glass.clear();
        self.d.sys.mech_check = None;
        self.d.pending_set.clear();
        for r in self.d.results.values_mut() {
            r.value = None;
            r.prev = None;
            r.typed = None;
            r.prev_typed = None;
            r.error = None;
            r.cmp = None;
        }
    }

    /// 文書を替える前に、今の文書を「元に戻す」の段に積む（空なら積まない）。label は段の名前。積んだか
    pub(super) fn push_doc(&mut self, label: String) -> bool {
        (self.d.docs.opening, self.d.docs.forget) = (false, false);
        if self.doc_empty() && self.d.p.board.keeps.is_empty() {
            return false;
        }
        let snap = self.take_snap();
        // 段の時刻は積んだとき（一覧を開くたびに作ると、いつも「0 秒前」になる）
        self.d.docs.hist.record(snap, Step::doc(&label));
        self.d.docs.at = None;
        true
    }

    /// 起動で開くファイル。前に閉じたときの文書に保存していない変更があれば、それを残して新しいタブに開く。無ければ
    /// 今のタブに開き、前の文書は元に戻す段に残さない（開いただけで「元に戻す」が押せて、別の文書に替わらない）。
    /// serve の文書（served）はタブを替えられないので、いつも今のタブに
    pub(super) fn open_at_start(&mut self, p: &Path, served: bool) {
        self.d.doc.sync();
        let loses = self.d.dirty();
        self.open_here = served || !loses;
        // 新しいタブに開くなら、このタブの次の「開く」は起動のものでない
        self.d.docs.at_start = self.open_here;
        self.open_doc(p);
    }

    /// 開く前に、今の文書を段に積む。起動で渡されたファイルなら、失う変更が無いときだけ、読めた後にその段を消す
    /// （答えを待つ間も前の文書は変えられるので、起動のときでなくここで見る）
    pub(super) fn push_opening(&mut self, label: String) {
        self.d.doc.sync();
        let forget = std::mem::take(&mut self.d.docs.at_start) && !self.d.dirty();
        self.d.docs.opening = self.push_doc(label);
        self.d.docs.forget = forget;
    }

    /// 開いたファイルが読めた
    pub(super) fn opened(&mut self) {
        let forget = std::mem::take(&mut self.d.docs.forget);
        if std::mem::take(&mut self.d.docs.opening) && forget {
            self.d.docs.hist.pop(true);
        }
    }

    /// 開こうとしたファイルが読めなかった: 開く前に積んだ文書に戻す（serve の系は前のまま）
    pub(super) fn revert_open(&mut self) {
        self.d.docs.forget = false;
        if !std::mem::take(&mut self.d.docs.opening) {
            return;
        }
        // 画面の表・図・解析は開く前のまま（写しを取っただけ）なので、欄を戻すだけ（読み直さず、誤りの表示も残す）
        if let Some((snap, _)) = self.d.docs.hist.pop(true) {
            let (sum, file) = self.apply_snap(snap);
            (self.d.sys.summary, self.d.loc.file) = (sum, file);
            self.d.layout_old = false;
            // 要素の数が変わっても消したのではない（「消した」の文で開けなかった理由を隠さない）
            self.d.combo_census = None;
        }
    }

    /// 戻した組合せを組み直す（組合せの段は写しのまま）
    fn rebuild_kept(&mut self) {
        self.d.loc.file = self.d.loc.combo_path.clone();
        if self.d.doc.view().is_empty() {
            return self.clear_doc_views();
        }
        {
            let p = self.d.doc.project();
            self.build_combo(p);
        }
    }

    /// 新規: 組合せと開いている系を空にする（前の文書は元に戻す段に。確かめずに空にし、元に戻せる）
    pub(super) fn new_system(&mut self) {
        if self.doc_empty() {
            return;
        }
        self.push_doc(tr("New").into());
        self.clear_doc_views();
        // 新規は serve の系を変えない（新規を戻すと、その系の表・解析を読み直さずに出す）
        self.info(tr("New (Ctrl+Z to undo)"));
    }

    /// 写しの文書の欄（系の要約・ファイルを除く）を戻す
    fn apply_snap(&mut self, n: NewSnap) -> (Option<Value>, Option<PathBuf>) {
        if let Err(e) = self.d.doc.put_mark(n.combo) {
            self.fail(e);
        }
        self.d.sys.emptied = self.d.doc.view().is_empty();
        self.d.combo_hist = n.combo_hist;
        // serve の段は今の文書のもの: 戻した文書は serve の段を空から
        self.d.combo_hist.serve_keep = false;
        self.d.serve_hist.clear();
        self.d.loc.built = n.built;
        self.d.loc.built_key = n.built_key;
        self.d.loc.built_combo = n.built_combo;
        self.d.loc.combo_path = n.combo_path;
        self.d.loc.doc_path = n.doc_path;
        self.d.loc.doc_from = n.doc_from;
        self.d.loc.saved_combo = n.saved_combo;
        self.d.p.runs.rejoin(n.runs);
        (self.d.p.board, self.d.p.keeps_unsaved) = n.board;
        (n.summary, n.file)
    }

    /// 写しの文書に戻る。was_empty は替える前の文書が空だったか（新規を戻す: serve に前の系が残っている）
    fn restore_doc(&mut self, n: NewSnap, was_empty: bool) {
        if n.combo_path.is_some() && n.combo_path == n.file {
            // 組合せは段を変えずに組み直す
            self.apply_snap(n);
            self.rebuild_kept();
            return;
        }
        let (sum, file) = self.apply_snap(n);
        match (sum, file) {
            // 新規を戻した: 読み直さずに表・解析を出し直す
            (Some(sum), file) if was_empty => {
                self.on_loaded(sum);
                self.d.loc.file = file;
            }
            // 開いていた系はファイルを読み直す
            (Some(_), Some(f)) => self.open(&f),
            // 何も開いていない文書
            _ => self.clear_doc_views(),
        }
    }

    /// 文書を替えた段を戻す（back）・やり直す
    fn step_doc(&mut self, back: bool) -> bool {
        let top = if back || self.doc_redo_ok() {
            self.d.docs.hist.pop(back)
        } else {
            None
        };
        let Some((snap, label)) = top else {
            return false;
        };
        self.flush_set();
        let was_empty = self.doc_empty();
        // 今の文書を反対の段に（空の文書も: 新規をやり直せる）
        let cur = self.take_snap();
        self.d.docs.hist.pass(back, (cur, label));
        self.restore_doc(snap, was_empty);
        self.d.docs.at = Some(crate::combo_doc::Snap::of(&self.d.doc));
        self.info(tr(if back { "Undone" } else { "Redone" }));
        true
    }

    /// 文書を替えた段をやり直せるか（戻した後に組合せを変えていない）
    fn doc_redo_ok(&self) -> bool {
        !self.d.docs.hist.is_empty(false)
            && self.d.docs.at.as_ref().is_none_or(|c| c.same(&self.d.doc))
    }

    /// 元に戻す（back）・やり直すことができるか
    pub(super) fn can_undo(&self, back: bool) -> bool {
        let inner = self.d.combo_hist.can(&self.d.doc, back)
            || !self.serve_list(back).is_empty()
            || !self.d.combo_hist.base_list(back).is_empty();
        inner
            || if back {
                !self.d.docs.hist.is_empty(true)
            } else {
                self.doc_redo_ok()
            }
    }

    /// 文書の中の元に戻せる段の数（まだ serve に積んでいない段・serve の段・serve の段より前の段）
    pub(super) fn combo_depth(&self) -> usize {
        self.d.combo_hist.list(true).len()
            + self.serve_list(true).len()
            + self.d.combo_hist.base_list(true).len()
    }

    /// 今の文書の組み直しを待たなくてよい（組んだ文書のまま。要素の無い文書は組まない）
    fn build_done(&self) -> bool {
        self.d.loc.built_combo.same(&self.d.doc) || self.lost_all()
    }

    /// 今使える serve の段（serve の場の組合せのとき。やり直すは、まだ serve に積んでいない変更が無いときだけ）
    fn serve_list(&self, back: bool) -> &[Step] {
        let ok = self.serve_doc()
            && (back || !self.d.combo_hist.unsent(&self.d.doc) && self.build_done());
        if ok {
            self.d.serve_hist.list(back)
        } else {
            &[]
        }
    }

    /// 元に戻す・やり直す段の名前（元に戻す段は新しい順、やり直す段は次の順）。文書の中の段の後に、文書を替えた段。
    /// 文書の中の段は、元に戻す順に、まだ serve に積んでいない段・serve の段・serve の段より前の段
    pub(super) fn undo_list(&self, back: bool) -> Vec<Step> {
        let serve = self.serve_list(back).to_vec();
        let (local, base) = (
            self.d.combo_hist.list(back),
            self.d.combo_hist.base_list(back),
        );
        let mut out: Vec<Step> = if back {
            [local, serve, base].concat()
        } else {
            [base, serve, local].concat()
        };
        let doc = if back || self.doc_redo_ok() {
            self.d.docs.hist.top(back)
        } else {
            None
        };
        out.extend(doc.map(|d| d.1.clone()));
        out
    }

    /// n 段元に戻す（back）・やり直す（Ctrl+Z・Ctrl+Y、編集メニューの一覧）。文書の中の段より先を選ぶと、文書を替えた段。
    /// 1 回で動かすのは 1 つの層の中だけ（まだ serve に積んでいない段・serve の段・serve の段より前の段。層を越える分は
    /// もう一度選ぶ）。まだ積んでいない段と serve より前の段はその場で戻し、serve の段は serve の undo・redo を送る
    pub(super) fn undo(&mut self, back: bool, n: usize) {
        // 戻す変更に続く像面合わせはやめる
        self.d.doc.refocus = false;
        self.d.combo_hist.focusing = false;
        self.drop_paste();
        let n = n.max(1);
        if let Some((b, m)) = self.d.pending_undo {
            self.d.combo_hist.commit(&mut self.d.doc);
            let later = self.d.combo_hist.later;
            if later > 0 {
                // 待たせた後に編集した: 戻すのはその編集から。変えた後なので、やり直す段は無い（serve に送った後の編集は
                // ここを通らず、送ったやり直しの返事に当て直す: 送ったものは取り消せない）
                if back {
                    self.step_local(true, n.min(later));
                    self.d.combo_hist.later = later.saturating_sub(n);
                } else {
                    self.info(tr("Nothing to redo"));
                }
                return;
            }
            // 前に押した分がまだ当たっていない: 同じ向きなら足し、逆向きなら差し引く
            self.d.pending_undo = match (b == back, m.cmp(&n)) {
                (true, _) => Some((back, m + n)),
                (false, std::cmp::Ordering::Greater) => Some((b, m - n)),
                (false, std::cmp::Ordering::Equal) => None,
                (false, std::cmp::Ordering::Less) => Some((back, n - m)),
            };
            return;
        }
        self.step_layer(back, n);
    }

    /// [`Core::undo`] の 1 つの層の分。その場で動かした段の数を返す（待たせたら [`Core::send_undo`] が続ける）
    fn step_layer(&mut self, back: bool, n: usize) -> usize {
        // 戻して要素が減っても「外しました」は出さない
        self.d.combo_census = None;
        self.d.combo_hist.commit(&mut self.d.doc);
        let (local, serve, base) = (
            self.d.combo_hist.hist.len(back),
            self.serve_list(back).len(),
            self.d.combo_hist.base_list(back).len(),
        );
        // 一番上の段が読み込みの返事待ちなら、どの層になるかが決まってから戻す。やり直すは、待っている読み込み・元に戻すで
        // 次の段が変わるので、済んでから（[`Core::send_undo`]）
        let wait = if back {
            local == 0 && self.d.combo_hist.flying()
        } else {
            self.busy_core()
        };
        if wait {
            self.d.combo_hist.later = 0;
            self.d.pending_undo = Some((back, n));
            return 0;
        }
        // 元に戻すは まだ積んでいない段 → serve → それより前、やり直すはその逆
        let order: [u8; 3] = if back { [0, 1, 2] } else { [2, 1, 0] };
        let Some(layer) = order
            .into_iter()
            .find(|l| [local, serve, base][usize::from(*l)] > 0)
        else {
            let moved = self.step_doc(back);
            if !moved {
                self.info(tr(if back {
                    "Nothing to undo"
                } else {
                    "Nothing to redo"
                }));
            }
            return usize::from(moved);
        };
        let k = [local, serve, base][usize::from(layer)];
        if layer == 1 {
            // 組み直しを読み終えてから送る（[`Core::send_undo`]）
            self.d.combo_hist.later = 0;
            self.d.pending_undo = Some((back, n.min(k)));
            return 0;
        }
        if layer == 0 {
            return self.step_local(back, n.min(k));
        }
        let r = {
            if back && !self.d.serve_hist.list(false).is_empty() {
                // serve のやり直す段はここで無くなるので、その先の段もやり直せない
                self.d.combo_hist.hist.clear_redo();
            }
            self.d.serve_hist.clear();
            self.d.combo_hist.step_base(&mut self.d.doc, back, n.min(k))
        };
        self.stepped(back, r)
    }

    /// まだ serve に積んでいない段を n 段戻す（back）・やり直す
    fn step_local(&mut self, back: bool, n: usize) -> usize {
        if back {
            self.d.serve_hist.cut_redo();
        }
        let r = self.d.combo_hist.step(&mut self.d.doc, back, n);
        self.stepped(back, r)
    }

    /// その場で動かした後: 組み直して知らせる。動かした段の数を返す
    fn stepped(&mut self, back: bool, (moved, err): (usize, Option<String>)) -> usize {
        if let Some(e) = err {
            self.info(trf("Can't undo or redo this step: {}", &[&e]));
        }
        if moved > 0 {
            if !self.s.auto_build {
                {
                    let p = self.d.doc.project();
                    self.build_combo(p);
                }
            }
            self.info(tr(if back { "Undone" } else { "Redone" }));
        }
        moved
    }

    /// 今の文書が serve の場の組合せ（読み込んだ系が組合せのファイル）。中の段は serve の段
    pub(super) fn serve_doc(&self) -> bool {
        self.d.loc.combo_path.is_some() && self.d.loc.file == self.d.loc.combo_path
    }

    /// 待たせた元に戻す・やり直すを、前の組み直しを読み終えてから当てる（画面ごと。serve の段なら serve に送る）
    pub(super) fn send_undo(&mut self) {
        let Some((back, n)) = self.d.pending_undo else {
            return;
        };
        if self.busy_core() {
            return;
        }
        self.d.combo_hist.commit(&mut self.d.doc);
        // 待たせた後の編集は残し、その前の段を動かす
        let later = self.d.combo_hist.later;
        debug_assert!(later <= self.d.combo_hist.hist.len(true));
        let local = back && self.d.combo_hist.hist.len(true) > later;
        if local || self.serve_list(back).is_empty() {
            // 読み込みが誤りになって手元に戻った段・serve の段より前になった段・手元のやり直す段
            self.d.pending_undo = None;
            if later > 0 && !back {
                // 変えた後なので、やり直す段は無い
                self.info(tr("Nothing to redo"));
                return;
            }
            let edits = self.d.combo_hist.peel(&mut self.d.doc, later);
            let h = &self.d.combo_hist;
            let moved = if edits.is_empty() || !h.hist.is_empty(true) || !h.base.is_empty(true) {
                self.step_layer(back, n)
            } else {
                // 残りは文書を替えた段だけ: 編集した文書のまま
                0
            };
            if !edits.is_empty() {
                self.replay_later(edits);
                if !self.s.auto_build {
                    self.build_doc();
                }
            }
            // 続けて押した分が層を越えるなら、残りも（動かせなければやめる）。組む前に続ける: 組むと、当て直した編集が
            // serve の段になり、残りがそれを戻す
            if moved > 0 && moved < n {
                self.d.pending_undo = Some((back, n - moved));
                self.send_undo();
            }
            return;
        }
        // 待たせた後の編集があれば、serve の場はその前の文書のまま: 組み直す前に送り、編集は返事の後に当て直す
        if later == 0 && (self.d.load_stale || !self.build_done()) {
            return;
        }
        let k = n.min(self.serve_list(back).len());
        self.d.pending_undo = (n > k).then_some((back, n - k));
        let m = if back { "undo" } else { "redo" };
        self.call(Tag::Undo, Call::json(m, json!({ "steps": k })));
    }

    /// serve の undo・redo の返事: 戻した組合せを今の組合せにして（段にしない）、表・図・解析を読み直す（serve の段は
    /// そのまま）
    pub(super) fn undone(&mut self, v: &Value, back: bool) {
        // 返事を待つ間の編集（頼んだときは、手元の段は待たせた後の編集だけ）は、戻した文書に当て直す
        self.d.combo_hist.commit(&mut self.d.doc);
        let n = self.d.combo_hist.hist.len(true);
        let edits = self.d.combo_hist.peel(&mut self.d.doc, n);
        let moved = self.adopt_undone(v);
        if !moved && edits.is_empty() {
            return;
        }
        // 続けて押したやり直しが serve の段なら、戻した文書を組み終えてから（組む前は serve のやり直す段を数えず、その先の
        // 手元の段を先に当ててしまう）
        let redo = matches!(self.d.pending_undo, Some((false, _)));
        let build_first = redo && edits.is_empty() && !self.d.serve_hist.list(false).is_empty();
        let fits = edits.is_empty() || self.replay_later(edits);
        if fits && moved {
            self.info(tr(if back { "Undone" } else { "Redone" }));
        }
        if self.d.pending_undo.is_some() && !build_first {
            // 続けて押した残りを先に（組むと、当て直した編集が serve の段になり、残りがそれを戻す）
            self.send_undo();
            if self.s.auto_build || self.d.pending_undo.is_some() {
                return;
            }
        }
        let p = self.d.doc.project();
        self.build_combo(p);
    }

    /// 外した編集を当て直す（当たらず、元に戻すをやめたら知らせて false）
    fn replay_later(&mut self, edits: Vec<Later>) -> bool {
        let fits = self.d.combo_hist.replay(&mut self.d.doc, edits);
        if !fits {
            self.info(tr(
                "The edits made while waiting don't fit the undone system, so they were kept as they are",
            ));
        }
        fits
    }

    /// serve の undo・redo の返事の文書を今の文書にする（段にしない）。追えない文書なら変えずに false
    fn adopt_undone(&mut self, v: &Value) -> bool {
        let Some(m) = self.doc_mark(&v["project"], false) else {
            // 組合せでない段（serve の外から開いたシステムなど）まで戻した: 窓の組合せは追えない
            self.info(tr(
                "Undone through serve to a system that is not built from these elements; the window keeps the system built from elements",
            ));
            return false;
        };
        // 戻した段の文書をそのまま正と組合せにする（段は文書の写しなので、差の操作にしない。組合せは前に作った
        // ものなので、作り直すと文書に出ない値（空気の id の残りなど）が変わる）
        if let Err(e) = self.d.doc.put_mark(m) {
            self.fail(e);
            return false;
        }
        self.d.combo_hist.adopt(&mut self.d.doc);
        true
    }
}

#[cfg(test)]
#[path = "history_undo_tests.rs"]
mod undo_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// 組合せの段: 入力・ドラッグの途中は積まず、落ち着いたら 1 段。戻す・やり直す、戻した後に変えるとやり直す段は消える
    #[test]
    fn combo_history_steps() {
        use crate::combo_doc::ComboDoc;
        let mut h = ComboHist::default();
        // 版は文書が画面ごとに進める（ここでは変えるたびに sync）
        let mut d = ComboDoc::default();
        let set = |d: &mut ComboDoc, name: &str| {
            d.edit_truth(|p| p.name = name.into());
        };
        let step =
            |h: &mut ComboHist, d: &mut ComboDoc, back: bool, n: usize| h.step(d, back, n).0 > 0;
        d.sync();
        let name0 = d.name().to_string();
        h.track(&mut d, (false, false, None));
        assert!(!h.can(&d, true));
        set(&mut d, "a");
        h.track(&mut d, (true, false, None));
        set(&mut d, "ab");
        h.track(&mut d, (true, false, None));
        assert!(h.hist.is_empty(true) && h.can(&d, true));
        h.track(&mut d, (false, false, None));
        assert_eq!(h.hist.len(true), 1);
        // 同じ版のままなら比べ直さず、元に戻す段も増えない
        h.track(&mut d, (false, false, None));
        assert_eq!(h.hist.len(true), 1);
        // 段は文書の操作で持つ
        assert!(matches!(h.hist.top(true), Some((Undo::Ops { .. }, _))));
        set(&mut d, "x");
        h.track(&mut d, (false, false, None));
        assert_eq!(h.list(true).len(), 2);
        assert!(
            h.list(true)[0].title.contains("name"),
            "{:?}",
            h.list(true)[0]
        );
        assert!(step(&mut h, &mut d, true, 1));
        assert_eq!(d.name(), "ab");
        assert!(step(&mut h, &mut d, true, 1));
        assert_eq!(d.name(), name0);
        assert!(!step(&mut h, &mut d, true, 1));
        assert!(step(&mut h, &mut d, false, 1));
        assert_eq!(d.name(), "ab");
        h.track(&mut d, (false, false, None));
        assert!(h.can(&d, true));
        set(&mut d, "y");
        h.track(&mut d, (false, false, None));
        assert!(!h.can(&d, false));
        assert!(step(&mut h, &mut d, true, 1));
        assert_eq!(d.name(), "ab");
        // まとめて 2 段戻す
        assert!(step(&mut h, &mut d, true, 2));
        assert_eq!(d.name(), name0);
        assert!(step(&mut h, &mut d, false, 2));
        assert_eq!(d.name(), "y");
    }

    /// 段は時間では区切らない: 欄に入力している間は 1 段のまま、別の欄へ移るか欄を離れたら区切る。
    /// 操作の前後の commit も区切り（変わっていなければ段を足さない）
    #[test]
    fn steps_split_by_focus_not_time() {
        use crate::combo_doc::ComboDoc;
        let mut h = ComboHist::default();
        let mut d = ComboDoc::default();
        let set = |d: &mut ComboDoc, name: &str| {
            d.edit_truth(|p| p.name = name.into());
        };
        let (fa, fb) = (Some(egui::Id::unique("a")), Some(egui::Id::unique("b")));
        d.sync();
        h.track(&mut d, (false, false, None));
        // 欄に入った（まだ変えていない）
        h.track(&mut d, (true, false, fa));
        set(&mut d, "a");
        h.track(&mut d, (true, false, fa));
        std::thread::sleep(std::time::Duration::from_millis(900));
        set(&mut d, "ab");
        h.track(&mut d, (true, false, fa));
        assert!(h.hist.is_empty(true));
        // 別の欄へ移った: 前の欄の入力が 1 段
        set(&mut d, "abc");
        h.track(&mut d, (true, false, fb));
        assert_eq!(h.hist.len(true), 1);
        h.track(&mut d, (false, false, None));
        assert_eq!(h.hist.len(true), 1);
        h.commit(&mut d);
        assert_eq!(h.hist.len(true), 1);
        d.edit_truth(|p| p.name = "x".into());
        h.commit(&mut d);
        assert_eq!(h.hist.len(true), 2);
    }

    /// 段は文書の正と見え方で比べる: 見え方（ロック）だけ変えても 1 段、戻すと見え方も戻る
    #[test]
    fn view_only_change_is_a_step() {
        use crate::combo_doc::ComboDoc;
        let mut d = ComboDoc::default();
        d.put_doc(
            crate::combo::lens_doc(2.5, 2.0, &[5.0]),
            &Default::default(),
        )
        .unwrap();
        let mut h = ComboHist::default();
        h.track(&mut d, (false, false, None));
        let id = d.view().ids()[0].clone();
        let mut v = d.gui_view().clone();
        v.set_lock(&id, true, false);
        d.apply_ops(&[], Some(&v)).unwrap();
        assert!(d.gui_view().is_locked(&id));
        h.track(&mut d, (false, false, None));
        assert_eq!(h.hist.len(true), 1);
        assert!(h.step(&mut d, true, 1).0 > 0);
        assert!(!d.gui_view().is_locked(&id));
        assert!(h.step(&mut d, false, 1).0 > 0);
        assert!(d.gui_view().is_locked(&id));
    }

    /// 写しが今の組合せと同じかは、版が同じ間は比べ直さず、組合せが変わって版が進めば比べ直す
    #[test]
    fn gpn13_snap_follows_rev() {
        use crate::combo_doc::{ComboDoc, Snap};
        let mut d = ComboDoc::default();
        d.sync();
        let s = Snap::of(&d);
        assert!(s.same(&d));
        let name0 = d.name().to_string();
        d.edit_truth(|p| p.name = "changed".into());
        assert!(!s.same(&d));
        d.edit_truth(|p| p.name = name0);
        assert!(s.same(&d));
        assert!(!Snap::default().same(&d));
    }
}
