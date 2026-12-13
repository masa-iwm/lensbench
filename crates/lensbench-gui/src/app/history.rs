//! 元に戻す・やり直す。1 本の履歴で、今の文書の中の段（組合せの段）の先に、文書を替えた段（新規・開く）が続く。
//! 文書を替えた段を戻すと前の文書（とその中の段）に戻る。組合せの文書の中の段は serve の段 1 本: GUI で変えて組み直すと
//! その名前で serve の段に積み、元に戻す・やり直すは serve の undo・redo（[`ServeHist`]。serve の外から戻しても同じ段）。
//! GUI の組合せの段（[`ComboHist`]）は、変更を落ち着いたところで 1 段にまとめて名前を付ける役。段は文書の操作
//! （戻す・やり直す）と前後の見え方で持ち（[`Undo`]）、戻すときは操作を文書に当てて組合せを合わせる

use super::*;
#[cfg(test)]
use lensbench_combo::sys_parts::SysParts;
use lensbench_core::history::History;
use lensbench_project::doc_ops::DocOp;

#[path = "hist_names.rs"]
pub(super) mod hist_names;
#[path = "history_ui.rs"]
mod history_ui;
pub(crate) use hist_names::Step;

/// 組合せの元に戻す・やり直す段（組合せの系の変更は GUI の組合せのデータなので、ここで積む）。段ごとに変更の名前
#[derive(Default)]
pub(super) struct ComboHist {
    /// まだ serve に積んでいない段（組み直す前の変更。組み直して serve に積んだら消す、[`Self::sent_to_serve`]）
    hist: History<Undo, Step>,
    /// serve の段より前の段（serve に初めて読む前の変更。serve の段が尽きたらここで戻す）
    base: History<Undo, Step>,
    /// 次に積む段の操作の種類（[`App::update`] が操作の前に決める。積んだら・変わらなければ消す）
    pub(super) kind: Option<&'static str>,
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
}

/// 段の一方の側（落ち着いた文書）: 文書の正と見え方、段の名前に使う行。正が無ければ（組合せがプロジェクトとして
/// 書けない）組合せの写し
#[derive(Clone)]
pub(super) struct Side {
    doc: Option<lensbench_project::Project>,
    view: crate::gui_view::GuiView,
    rows: std::rc::Rc<crate::doc_view::DocView>,
    /// 正が無いときだけ: 組合せ
    snap: Option<Box<Combo>>,
    /// 試験だけ: 組合せ（戻した組合せが同じかを見る）
    #[cfg(test)]
    combo: Box<Combo>,
}

impl Side {
    /// 文書の今の側（組合せの変更を当ててから）
    fn of(d: &mut crate::combo_doc::ComboDoc) -> Side {
        let doc = d.truth();
        // 名前の行は基本の文書から（今の状態を替えただけで要素の変更に見えない）
        let rows = std::rc::Rc::new(match &doc {
            Some(p) => crate::doc_view::DocView::build(p, None, d.gui_view()),
            None => crate::doc_view::DocView::default(),
        });
        Side {
            snap: doc.is_none().then(|| Box::new(d.combo().clone())),
            doc,
            rows,
            view: d.gui_view().clone(),
            #[cfg(test)]
            combo: Box::new(d.combo().clone()),
        }
    }

    /// 文書 d の今の側と同じ（正と見え方。正が無ければ組合せ）
    fn is(&self, d: &crate::combo_doc::ComboDoc) -> bool {
        match (&self.doc, d.truth_ref()) {
            (Some(a), Some(b)) => a == b && self.view == *d.gui_view(),
            (None, None) => self.snap.as_deref() == Some(d.combo()),
            _ => false,
        }
    }

    /// 文書 d をこの側にする（work は相対パスの元）
    fn put(self, d: &mut crate::combo_doc::ComboDoc, work: &Path) -> Result<(), String> {
        match (self.doc, self.snap) {
            (Some(q), _) => d.put_doc(q, &self.view, work),
            (None, Some(c)) => {
                d.replace(*c);
                Ok(())
            }
            (None, None) => Err("no document".into()),
        }
    }
}

/// 組合せの元に戻すの 1 段
pub(super) enum Undo {
    /// 文書の操作: ops は今いる側の文書を段の向こう側の文書にする（元に戻す段なら前の文書へ、やり直す段なら後へ）。
    /// to・from は向こう側・今いる側の見え方（[`crate::gui_view::GuiView`]）。当てたら逆向きの操作を作って反対の段に移す
    /// （[`Undo::apply`]。積むときに作る操作は片向きだけ）
    Ops {
        ops: Vec<DocOp>,
        to: Box<crate::gui_view::GuiView>,
        from: Box<crate::gui_view::GuiView>,
        /// 試験だけ: 向こう側・今いる側の組合せ（戻した組合せが同じかを見る）
        #[cfg(test)]
        combos: Box<[Combo; 2]>,
    },
    /// 前後の片方が差の操作にできない段（向こう側の写し。当てると今の側と入れ替える）
    Snap(Box<Side>),
}

impl Undo {
    /// a から b に変えた後の、a に戻す段
    fn between(a: &Side, b: &Side) -> Undo {
        let ops = a
            .doc
            .as_ref()
            .zip(b.doc.as_ref())
            .and_then(|(da, db)| lensbench_project::doc_ops::diff(db, da).ok());
        match ops {
            Some(ops) => Undo::Ops {
                ops,
                to: Box::new(a.view.clone()),
                from: Box::new(b.view.clone()),
                #[cfg(test)]
                combos: Box::new([(*a.combo).clone(), (*b.combo).clone()]),
            },
            None => Undo::Snap(Box::new(a.clone())),
        }
    }

    /// 文書 doc に当てて段の向こう側へ移る（当てられなければ誤り、文書は変えない）。当てた段は逆向きになり、
    /// そのまま反対の段に積める
    fn apply(&mut self, doc: &mut crate::combo_doc::ComboDoc, work: &Path) -> Result<(), String> {
        let Undo::Ops {
            ops,
            to,
            from,
            #[cfg(test)]
            combos,
        } = self
        else {
            let Undo::Snap(x) = self else { unreachable!() };
            let now = Side::of(doc);
            std::mem::replace(&mut **x, now).put(doc, work)?;
            return Ok(());
        };
        let prev = Side::of(doc);
        let t = prev.doc.clone();
        doc.apply_ops(ops, None, work, |c| to.apply_to(c))?;
        // 試験だけ: 戻した組合せは段を積んだときの組合せと同じ
        #[cfg(test)]
        if crate::combo_doc::checking() {
            same_combo(doc.combo(), &combos[0], ops);
        }
        let back = t
            .zip(doc.truth())
            .and_then(|(t, q)| lensbench_project::doc_ops::diff(&q, &t).ok());
        match back {
            Some(back) => {
                *ops = back;
                std::mem::swap(to, from);
                #[cfg(test)]
                combos.swap(0, 1);
            }
            None => *self = Undo::Snap(Box::new(prev)),
        }
        Ok(())
    }
}

/// 試験だけ: 元に戻した組合せ x が段を積んだときの組合せ y と同じ。面の上書きの印と、基本と同じ状態の BS の経路
/// （書いたままの値。文書には出ない）、見えていない前の絞り・先頭の空気（[`Combo::drop_hidden_lead`]）は比べない
#[cfg(test)]
fn same_combo(x: &Combo, y: &Combo, ops: &[DocOp]) {
    let strip = |c: &Combo| {
        let mut c = c.clone();
        c.drop_hidden_lead();
        for l in c.all() {
            if let Some(p) = c.get_mut(&l) {
                p.edits_for_mut().clear();
            }
        }
        let names: Vec<String> = c.state_names().map(str::to_string).collect();
        for n in names {
            if !c.state_project(&n).contains_key("path") {
                c.set_state_path(&n, None);
            }
        }
        c
    };
    let (x, y) = (strip(x), strip(y));
    if x != y {
        let (x, y) = (format!("{x:#?}"), format!("{y:#?}"));
        let d: Vec<_> = x
            .lines()
            .zip(y.lines())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .take(6)
            .collect();
        panic!("undo doesn't restore the combination: {ops:?}\n{d:#?}");
    }
}

/// [`ComboHist::sent`] に覚えておく段の数（serve の段の上限と同じ）
const SENT_KEEP: usize = 100;

/// serve の元に戻す段の写し（serve の返事の `undo_list`・`redo_list` から。段の名前と、GUI が初めて見た時刻）
#[derive(Default)]
pub(super) struct ServeHist {
    undo: Vec<Step>,
    redo: Vec<Step>,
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
    }

    /// 段（元に戻す段は新しい順、やり直す段は次の順）
    pub(super) fn list(&self, back: bool) -> &[Step] {
        if back {
            &self.undo
        } else {
            &self.redo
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
    combo: Combo,
    combo_hist: ComboHist,
    file: Option<PathBuf>,
    summary: Option<Value>,
    built: Option<Value>,
    built_combo: crate::combo_doc::Snap,
    combo_path: Option<PathBuf>,
    doc_path: Option<PathBuf>,
    doc_from: Option<PathBuf>,
    saved_combo: crate::combo_doc::Snap,
}

/// 変更の名前（要素の追加・削除・どの要素か・系の設定）。a・b は前後の文書の行
pub(super) fn combo_change(a: &crate::doc_view::DocView, b: &crate::doc_view::DocView) -> String {
    use std::cmp::Ordering;
    let first_diff = |n: usize| (0..n).find(|&k| a.rows[k].id != b.rows[k].id).unwrap_or(n);
    match b.len().cmp(&a.len()) {
        Ordering::Greater => {
            let k = first_diff(a.len());
            return trf("Add element ({})", &[&b.label(k)]);
        }
        Ordering::Less => {
            let k = first_diff(b.len());
            return trf("Remove element ({})", &[&a.label(k)]);
        }
        Ordering::Equal => {}
    }
    let same = |x: &lensbench_project::rows::Row, y: &lensbench_project::rows::Row| {
        x.id == y.id
            && x.block == y.block
            && x.air == y.air
            && x.lead == y.lead
            && x.groups == y.groups
            && x.port == y.port
    };
    let diff: Vec<usize> = (0..a.len())
        .filter(|&k| {
            !same(&a.rows[k], &b.rows[k]) || a.locked(k) != b.locked(k) || a.fixed(k) != b.fixed(k)
        })
        .collect();
    match diff.as_slice() {
        [] => tr("Combination settings").into(),
        [k] => trf("Change element {} ({})", &[&(k + 1), &b.label(*k)]),
        _ => trf("Change {} elements", &[&diff.len()]),
    }
}

impl ComboHist {
    /// 画面ごとに呼ぶ。組合せが変わって操作が終わったら（ポインタを離し入力欄を離れたか、別の欄へ移ったら）前を
    /// 積む。時間では区切らない。操作（[`Msg`]）の前後でも区切る（[`App::update`]）。busy はポインタを押しているか
    /// 欄が入力を受けている、focus はその欄
    pub(super) fn track(
        &mut self,
        doc: &mut crate::combo_doc::ComboDoc,
        (busy, focus): (bool, Option<egui::Id>),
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
        if !busy || moved {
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
        let what = hist_names::describe_docs(
            [last.doc.as_ref(), cur.doc.as_ref()],
            [&last.rows, &cur.rows],
            kind,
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
    }

    pub(super) fn can(&self, cur: &crate::combo_doc::ComboDoc, back: bool) -> bool {
        if back {
            if !self.hist.is_empty(true) {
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
        self.hist.labels(back).cloned().collect()
    }

    /// まだ serve に積んでいない段を n 段戻す（back）・やり直す（doc に当てる、work は相対パスの元）。動かした段の数と
    /// 当てられなかった誤り（組み直すと、残った変更を一番上の段の名前で serve に積む）
    pub(super) fn step(
        &mut self,
        doc: &mut crate::combo_doc::ComboDoc,
        work: &Path,
        back: bool,
        n: usize,
    ) -> (usize, Option<String>) {
        self.commit(doc);
        let r = walk(&mut self.hist, doc, work, back, n);
        if r.0 > 0 {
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
        work: &Path,
        back: bool,
        n: usize,
    ) -> (usize, Option<String>) {
        let r = walk(&mut self.base, doc, work, back, n);
        if r.0 > 0 {
            self.serve_keep = false;
            self.serve_step = None;
            self.settle(doc);
            self.last_at.set(None);
        }
        r
    }

    /// 組合せを serve に読みに出した: push（段に積む・段をそのまま）なら、まだ積んでいない段は serve の 1 段に
    /// なったので消す。push でない（serve の段を空から）なら、serve の段より前の段に移す
    pub(super) fn sent_to_serve(&mut self, push: bool) {
        let mut h = std::mem::take(&mut self.hist);
        if !push {
            let mut v = Vec::new();
            while let Some(x) = h.pop(true) {
                v.push(x);
            }
            for x in v.into_iter().rev() {
                self.base.pass(false, x);
            }
        }
    }

    /// serve の段より前の段・まだ積んでいない段の名前（元に戻す段は新しい順、やり直す段は次の順）
    pub(super) fn base_list(&self, back: bool) -> Vec<Step> {
        self.base.labels(back).cloned().collect()
    }

    /// まだ serve に積んでいない変更がある（段・段にしていない変更）
    /// 画面ごとに何度も読むので、組合せの版 rev で段の後に変わっていないと分かれば丸ごと比べない
    pub(super) fn unsent(&self, cur: &crate::combo_doc::ComboDoc) -> bool {
        !self.hist.is_empty(true) || (self.last_at.get() != Some(cur.rev) && self.pending(cur))
    }
}

/// 段 h を n 段戻す（back）・やり直す: 段を文書 doc に当て、反対の段に積む。動かした段の数と、当てられなかった
/// 誤り（その段で止め、段はそのまま残す）
fn walk(
    h: &mut History<Undo, Step>,
    doc: &mut crate::combo_doc::ComboDoc,
    work: &Path,
    back: bool,
    n: usize,
) -> (usize, Option<String>) {
    let mut moved = 0;
    for _ in 0..n.max(1) {
        let Some((mut x, what)) = h.pop(back) else {
            break;
        };
        if let Err(e) = x.apply(doc, work) {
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
    /// 文書の段を戻した・やり直した直後の組合せ（組合せを変えたら、やり直す段は使わない）
    at: Option<Combo>,
    /// 開くの前に段を積み、まだ読めていない（読めなければ前の文書に戻す）
    pub(super) opening: bool,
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
        self.d.sys.summary.is_none() && self.d.doc.view().is_empty()
    }

    /// 今の文書を写しに移す（文書の欄は空になる）
    fn take_snap(&mut self) -> NewSnap {
        NewSnap {
            combo: {
                let c = self.d.doc.combo().clone();
                self.d.doc.replace(Combo::default());
                c
            },
            combo_hist: std::mem::take(&mut self.d.combo_hist),
            file: self.d.loc.file.take(),
            summary: self.d.sys.summary.take(),
            built: self.d.loc.built.take(),
            built_combo: std::mem::take(&mut self.d.loc.built_combo),
            combo_path: self.d.loc.combo_path.take(),
            doc_path: self.d.loc.doc_path.take(),
            doc_from: self.d.loc.doc_from.take(),
            saved_combo: std::mem::take(&mut self.d.loc.saved_combo),
        }
    }

    /// 画面の表・図・解析を空の文書に合わせる
    fn clear_doc_views(&mut self) {
        self.d.p.combo_view = combo::View::default();
        self.d.sys.info = None;
        self.d.rev += 1;
        self.d.layout_data = None;
        self.d.overlay = Overlay::default();
        self.d.load_stale = false;
        self.d.p.ld.reset();
        self.d.sys.ld_rows.clear();
        self.d.sys.ld_units.clear();
        self.d.sys.ld_blocks.clear();
        self.d.sys.param_vals.clear();
        self.d.pending_set.clear();
        for r in self.d.results.values_mut() {
            r.value = None;
            r.prev = None;
            r.typed = None;
            r.prev_typed = None;
            r.error = None;
        }
    }

    /// 文書を替える前に、今の文書を「元に戻す」の段に積む（空なら積まない）。label は段の名前。積んだか
    pub(super) fn push_doc(&mut self, label: String) -> bool {
        self.d.docs.opening = false;
        if self.doc_empty() {
            return false;
        }
        let snap = self.take_snap();
        // 段の時刻は積んだとき（一覧を開くたびに作ると、いつも「0 秒前」になる）
        self.d.docs.hist.record(snap, Step::doc(&label));
        self.d.docs.at = None;
        true
    }

    /// 開こうとしたファイルが読めなかった: 開く前に積んだ文書に戻す（serve の系は前のまま）
    pub(super) fn revert_open(&mut self) {
        if !std::mem::take(&mut self.d.docs.opening) {
            return;
        }
        // 画面の表・図・解析は開く前のまま（写しを取っただけ）なので、欄を戻すだけ（読み直さず、誤りの表示も残す）
        if let Some((snap, _)) = self.d.docs.hist.pop(true) {
            let (sum, file) = self.apply_snap(snap);
            (self.d.sys.summary, self.d.loc.file) = (sum, file);
        }
    }

    /// 戻した組合せを組み直す（組合せの段は写しのまま）
    fn rebuild_kept(&mut self) {
        self.d.loc.file = self.d.loc.combo_path.clone();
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
        self.d.doc.replace(n.combo);
        self.d.combo_hist = n.combo_hist;
        // serve の段は今の文書のもの: 戻した文書は serve の段を空から
        self.d.combo_hist.serve_keep = false;
        self.d.serve_hist.clear();
        self.d.loc.built = n.built;
        self.d.loc.built_combo = n.built_combo;
        self.d.loc.combo_path = n.combo_path;
        self.d.loc.doc_path = n.doc_path;
        self.d.loc.doc_from = n.doc_from;
        self.d.loc.saved_combo = n.saved_combo;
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
        self.d.docs.at = Some(self.d.doc.combo().clone());
        self.info(tr(if back { "Undone" } else { "Redone" }));
        true
    }

    /// 文書を替えた段をやり直せるか（戻した後に組合せを変えていない）
    fn doc_redo_ok(&self) -> bool {
        !self.d.docs.hist.is_empty(false)
            && self
                .d
                .docs
                .at
                .as_ref()
                .is_none_or(|c| *c == *self.d.doc.combo())
    }

    /// 元に戻す（back）・やり直すことができるか
    pub(super) fn can_undo(&self, back: bool) -> bool {
        // Web 版の別の窓: 元のタブの段の写し
        if let Some((h, _)) = &self.d.popup_doc.copies.recv.hist {
            return h.can[usize::from(!back)];
        }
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

    /// 今使える serve の段（serve の場の組合せのとき。やり直すは、まだ serve に積んでいない変更が無いときだけ）
    fn serve_list(&self, back: bool) -> &[Step] {
        let ok = self.serve_doc()
            && (back
                || !self.d.combo_hist.unsent(&self.d.doc)
                    && self.d.loc.built_combo.same(&self.d.doc));
        if ok {
            self.d.serve_hist.list(back)
        } else {
            &[]
        }
    }

    /// 元に戻す・やり直す段の名前（元に戻す段は新しい順、やり直す段は次の順）。文書の中の段の後に、文書を替えた段。
    /// 文書の中の段は、元に戻す順に、まだ serve に積んでいない段・serve の段・serve の段より前の段
    pub(super) fn undo_list(&self, back: bool) -> Vec<Step> {
        if let Some((h, got)) = &self.d.popup_doc.copies.recv.hist {
            return h.steps(back, *got);
        }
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
        // 戻して要素が減っても「外しました」は出さない
        self.d.combo_census = None;
        self.d.combo_hist.commit(&mut self.d.doc);
        let n = n.max(1);
        let (local, serve, base) = (
            self.d.combo_hist.list(back).len(),
            self.serve_list(back).len(),
            self.d.combo_hist.base_list(back).len(),
        );
        // 元に戻すは まだ積んでいない段 → serve → それより前、やり直すはその逆
        let order: [u8; 3] = if back { [0, 1, 2] } else { [2, 1, 0] };
        let Some(layer) = order
            .into_iter()
            .find(|l| [local, serve, base][usize::from(*l)] > 0)
        else {
            if !self.step_doc(back) {
                self.info(tr(if back {
                    "Nothing to undo"
                } else {
                    "Nothing to redo"
                }));
            }
            return;
        };
        let k = [local, serve, base][usize::from(layer)];
        if layer == 1 {
            // 組み直しを読み終えてから送る（[`Core::send_undo`]）
            self.d.pending_undo = Some((back, n.min(k)));
            return;
        }
        let (moved, err) = if layer == 0 {
            self.d
                .combo_hist
                .step(&mut self.d.doc, &self.d.work, back, n.min(k))
        } else {
            self.d.serve_hist.clear();
            self.d
                .combo_hist
                .step_base(&mut self.d.doc, &self.d.work, back, n.min(k))
        };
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
    }

    /// 今の文書が serve の場の組合せ（読み込んだ系が組合せのファイル）。中の段は serve の段
    pub(super) fn serve_doc(&self) -> bool {
        self.d.loc.combo_path.is_some() && self.d.loc.file == self.d.loc.combo_path
    }

    /// 頼んだ元に戻す・やり直すを、前の組み直しを読み終えてから serve に送る（画面ごと）
    pub(super) fn send_undo(&mut self) {
        let Some((back, n)) = self.d.pending_undo else {
            return;
        };
        if !self.serve_doc() {
            self.d.pending_undo = None;
            return;
        }
        if self.busy_core()
            || self.d.load_stale
            || self.d.loc.built_combo.get() != Some(self.d.doc.combo())
        {
            return;
        }
        self.d.pending_undo = None;
        let m = if back { "undo" } else { "redo" };
        self.call(Tag::Undo, Call::json(m, json!({ "steps": n })));
    }

    /// serve の undo・redo の返事: 戻した組合せを今の組合せにして（段にしない）、表・図・解析を読み直す（serve の段は
    /// そのまま）
    pub(super) fn undone(&mut self, v: &Value, back: bool) {
        let Some(c) = self.doc_combo(&v["project"], false) else {
            // 組合せでない段（serve の外から開いたシステムなど）まで戻した: 窓の組合せは追えない
            self.info(tr(
                "Undone through serve to a system that is not this combination; the window keeps the combination",
            ));
            return;
        };
        // 戻した段の文書をそのまま正と組合せにする（段は文書の写しなので、差の操作にしない。組合せは前に作った
        // ものなので、作り直すと文書に出ない値（空気の id の残りなど）が変わる）
        self.d.doc.replace(c);
        self.d.combo_hist.adopt(&mut self.d.doc);
        {
            let p = self.d.doc.project();
            self.build_combo(p);
        }
        self.info(tr(if back { "Undone" } else { "Redone" }));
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
            d.combo_mut().name = name.into();
            d.sync();
        };
        let w = Path::new("");
        let step =
            |h: &mut ComboHist, d: &mut ComboDoc, back: bool, n: usize| h.step(d, w, back, n).0 > 0;
        d.sync();
        let name0 = d.combo().name.clone();
        h.track(&mut d, (false, None));
        assert!(!h.can(&d, true));
        set(&mut d, "a");
        h.track(&mut d, (true, None));
        set(&mut d, "ab");
        h.track(&mut d, (true, None));
        assert!(h.hist.is_empty(true) && h.can(&d, true));
        h.track(&mut d, (false, None));
        assert_eq!(h.hist.len(true), 1);
        // 同じ版のままなら比べ直さず、元に戻す段も増えない
        h.track(&mut d, (false, None));
        assert_eq!(h.hist.len(true), 1);
        // 段は文書の操作で持つ
        assert!(matches!(h.hist.top(true), Some((Undo::Ops { .. }, _))));
        set(&mut d, "x");
        h.track(&mut d, (false, None));
        assert_eq!(h.list(true).len(), 2);
        assert!(
            h.list(true)[0].title.contains("name"),
            "{:?}",
            h.list(true)[0]
        );
        assert!(step(&mut h, &mut d, true, 1));
        assert_eq!(d.combo().name, "ab");
        assert!(step(&mut h, &mut d, true, 1));
        assert_eq!(d.combo().name, name0);
        assert!(!step(&mut h, &mut d, true, 1));
        assert!(step(&mut h, &mut d, false, 1));
        assert_eq!(d.combo().name, "ab");
        h.track(&mut d, (false, None));
        assert!(h.can(&d, true));
        set(&mut d, "y");
        h.track(&mut d, (false, None));
        assert!(!h.can(&d, false));
        assert!(step(&mut h, &mut d, true, 1));
        assert_eq!(d.combo().name, "ab");
        // まとめて 2 段戻す
        assert!(step(&mut h, &mut d, true, 2));
        assert_eq!(d.combo().name, name0);
        assert!(step(&mut h, &mut d, false, 2));
        assert_eq!(d.combo().name, "y");
    }

    /// 段は時間では区切らない: 欄に入力している間は 1 段のまま、別の欄へ移るか欄を離れたら区切る。
    /// 操作の前後の commit も区切り（変わっていなければ段を足さない）
    #[test]
    fn steps_split_by_focus_not_time() {
        use crate::combo_doc::ComboDoc;
        let mut h = ComboHist::default();
        let mut d = ComboDoc::default();
        let set = |d: &mut ComboDoc, name: &str| {
            d.combo_mut().name = name.into();
            d.sync();
        };
        let (fa, fb) = (Some(egui::Id::unique("a")), Some(egui::Id::unique("b")));
        d.sync();
        h.track(&mut d, (false, None));
        // 欄に入った（まだ変えていない）
        h.track(&mut d, (true, fa));
        set(&mut d, "a");
        h.track(&mut d, (true, fa));
        std::thread::sleep(std::time::Duration::from_millis(900));
        set(&mut d, "ab");
        h.track(&mut d, (true, fa));
        assert!(h.hist.is_empty(true));
        // 別の欄へ移った: 前の欄の入力が 1 段
        set(&mut d, "abc");
        h.track(&mut d, (true, fb));
        assert_eq!(h.hist.len(true), 1);
        h.track(&mut d, (false, None));
        assert_eq!(h.hist.len(true), 1);
        h.commit(&mut d);
        assert_eq!(h.hist.len(true), 1);
        d.combo_mut().name = "x".into();
        h.commit(&mut d);
        assert_eq!(h.hist.len(true), 2);
    }

    /// 段は文書の正と見え方で比べる: 見え方（ロック）だけ変えても 1 段、戻すと見え方も戻る
    #[test]
    fn view_only_change_is_a_step() {
        use crate::combo_doc::ComboDoc;
        let mut c = Combo::default();
        c.insert_plane(0);
        let mut d = ComboDoc::new(c);
        let mut h = ComboHist::default();
        h.track(&mut d, (false, None));
        let id = d.view().ids()[0].clone();
        let mut v = d.gui_view().clone();
        v.set_lock(&id, true, false);
        let w = Path::new("");
        d.apply_ops(&[], None, w, |c| v.apply_to(c)).unwrap();
        assert!(d.gui_view().is_locked(&id));
        h.track(&mut d, (false, None));
        assert_eq!(h.hist.len(true), 1);
        assert!(h.step(&mut d, w, true, 1).0 > 0);
        assert!(!d.gui_view().is_locked(&id));
        assert!(h.step(&mut d, w, false, 1).0 > 0);
        assert!(d.gui_view().is_locked(&id));
    }

    /// 写しが今の組合せと同じかは、版が同じ間は比べ直さず、組合せが変わって版が進めば比べ直す
    #[test]
    fn gpn13_snap_follows_rev() {
        use crate::combo_doc::{ComboDoc, Snap};
        let mut d = ComboDoc::default();
        d.sync();
        let s = Snap::new(Some(d.combo().clone()));
        assert!(s.same(&d));
        let name0 = d.combo().name.clone();
        d.combo_mut().name = "changed".into();
        d.sync();
        assert!(!s.same(&d));
        d.combo_mut().name = name0;
        d.sync();
        assert!(s.same(&d));
        assert!(!Snap::default().same(&d));
    }
}
