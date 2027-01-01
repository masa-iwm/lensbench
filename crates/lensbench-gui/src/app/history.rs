//! 元に戻す・やり直す。1 本の履歴で、今の文書の中の段（組合せの段）の先に、文書を替えた段（新規・開く）が続く。
//! 文書を替えた段を戻すと前の文書（とその中の段）に戻る。組合せの文書の中の段は serve の段 1 本: GUI で変えて組み直すと
//! その名前で serve の段に積み、元に戻す・やり直すは serve の undo・redo（serve の外から戻しても同じ段）。
//! 組合せの段の中身は [`lensbench_gui_model::undo`]。ここは画面の文書・serve とつなぐ所

use super::params::PutOff;
use super::*;
use lensbench_core::history::History;
use lensbench_gui_model::doc_core::{nothing_text, undone_text, Left, Moved, Next, Say};
use lensbench_gui_model::overlay::Overlay;
use lensbench_gui_model::run_set::sets::Sets;
use lensbench_gui_model::run_set::unread::Unread;
use lensbench_gui_model::undo::sets::SetHist;
use lensbench_project::report_layout::ReportLayout;

#[path = "hist_names.rs"]
pub(super) mod hist_names;
#[path = "history_ui.rs"]
mod history_ui;
pub(super) use history_ui::UNDO_W;
pub(crate) use lensbench_docedit::steps::Step;

/// 文書の写し（新規・開くの前の状態。戻すときに当てる）
pub(super) struct NewSnap {
    /// 文書とその段・所在（保存先・組んだ文書・保存した文書など）
    core: Left,
    summary: Option<Value>,
    /// 解析の設定とレポートの並び
    anas: (super::run_ana::RunAna, Option<ReportLayout>),
    /// 実行の履歴（回っている実行は今の画面に残す）
    runs: crate::run_data::Runs,
    /// 比べる相手と控え・見るパラメータ、控えの変更をまだ保存していないか
    board: (lensbench_docedit::board::Board, bool),
    /// 実行の設定と、その段
    sets: (Sets, SetHist),
    /// ファイルの読めなかった設定と、その知らせ
    unread: (Unread, Vec<String>),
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
    pub(super) at_start: bool,
    /// 読めたら、開くの前に積んだ段を消す（前の文書に失うものが無い。[`Core::push_opening`]）
    forget: bool,
}

impl Core {
    /// 開いた・保存したファイルが無く、新しい文書のまま（保存する物が無い）。ファイルのある文書は、既定の値に戻しただけでも保存できる
    pub(super) fn untouched(&self) -> bool {
        self.d.core.untouched() && !self.d.sets_changed()
    }

    /// 新しい文書のまま（組合せ・変えた設定・開いた系が無い）
    pub(super) fn doc_empty(&self) -> bool {
        self.d.sys.summary.is_none() && !self.d.sys.emptied && self.untouched()
    }

    /// 要素を全部消した文書は組めないので、画面の表・図・解析を空の文書と同じにし、前の操作の誤りも消す。要素が戻ったら
    /// 組み直す
    pub(super) fn show_emptied(&mut self) {
        if self.busy_core() {
            return;
        }
        if self.d.lost_all() && self.d.sys.summary.is_some() {
            self.clear_doc_views();
            self.d.sys.summary = None;
            self.d.sys.gaps = None;
            self.d.sys.emptied = true;
            if self.d.status.error {
                self.d.status = Said::default();
            }
        } else if self.d.sys.emptied && !self.d.doc.view().is_empty() {
            self.d.sys.emptied = false;
            self.build_doc();
        }
    }

    /// 今の文書を写しに移す（文書の欄は空になる）
    fn take_snap(&mut self) -> NewSnap {
        // 書き終えていない値はこの文書のもの（利用者の操作は書き終えてから文書を替える。[`Core::put_off`]）
        self.d.pending_set.clear();
        self.drop_waiting();
        // 戻すときは serve の段を空から読むので、返事を待っている段も手元に
        self.d.settle_steps();
        self.commit_sets();
        self.d.layout_old = self.d.layout_data.is_some();
        self.drop_kept(self.d.id);
        self.d.p.board.params = std::mem::take(&mut self.d.ses.params);
        self.d.p.board.overlay = self.d.overlay.filed();
        NewSnap {
            core: self.d.leave(),
            summary: self.d.sys.summary.take(),
            anas: (self.d.p.ana.clone(), self.d.p.report.clone()),
            runs: self.d.p.runs.leave(),
            board: (
                std::mem::take(&mut self.d.p.board),
                std::mem::take(&mut self.d.p.keeps_unsaved),
            ),
            sets: (
                self.d.p.sets().to_sets(),
                std::mem::take(&mut self.d.set_hist),
            ),
            unread: (
                std::mem::take(&mut self.d.p.unread),
                std::mem::take(&mut self.d.p.unread_texts),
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
        self.d.drop_waiting_load();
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
            r.forget_values();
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
        self.tab_opened(true);
        let forget = std::mem::take(&mut self.d.docs.forget);
        if std::mem::take(&mut self.d.docs.opening) && forget {
            self.d.docs.hist.pop(true);
        }
    }

    /// 開こうとしたファイルが読めなかった: 開く前に積んだ文書に戻す（serve の系は前のまま）
    pub(super) fn revert_open(&mut self) {
        self.d.docs.forget = false;
        if !std::mem::take(&mut self.d.docs.opening) {
            return self.tab_opened(false);
        }
        // 画面の表・図・解析は開く前のまま（写しを取っただけ）なので、欄を戻すだけ（読み直さず、誤りの表示も残す）
        if let Some((snap, _)) = self.d.docs.hist.pop(true) {
            let (sum, file) = self.apply_snap(snap);
            (self.d.sys.summary, self.d.loc.file) = (sum, file);
            self.d.layout_old = false;
            // 要素の数が変わっても消したのではない（「消した」の文で開けなかった理由を隠さない）
            self.d.forget_census();
        }
        self.tab_opened(false);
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
        if self.doc_empty() || self.put_off(PutOff::New) {
            return;
        }
        self.push_doc(tr("New").into());
        self.clear_doc_views();
        // 実行の設定は前の文書から引き継ぐ。ここからの変更を数える
        self.d.accept_sets();
        // 新規は serve の系を変えない（新規を戻すと、その系の表・解析を読み直さずに出す）
        self.info(tr("New (Ctrl+Z to undo)"));
    }

    /// 写しの文書の欄（系の要約・ファイルを除く）を戻す
    fn apply_snap(&mut self, n: NewSnap) -> (Option<Value>, Option<PathBuf>) {
        let (file, done) = self.d.rejoin(n.core);
        if let Err(e) = done {
            self.fail(e);
        }
        (self.d.p.ana, self.d.p.report) = n.anas;
        self.d.p.runs.rejoin(n.runs);
        (self.d.p.board, self.d.p.keeps_unsaved) = n.board;
        // 同じ選びなら、選べる物の一覧も持つ今のものを残す（開けずに戻したとき、一覧は届き直さない）
        if self.d.overlay.filed() != self.d.p.board.overlay {
            self.d.overlay = Overlay::of_file(&self.d.p.board.overlay);
        }
        (self.d.p.unread, self.d.p.unread_texts) = n.unread;
        let (sets, hist) = n.sets;
        self.d.p.sets_mut().put(sets);
        self.d.set_hist = hist;
        self.d.set_hist.settle(self.d.p.sets());
        // 見るパラメータは戻した文書の物: 残るカードの名前だけを先に付いて行かせる
        self.d.ses.params.clear();
        self.follow_names();
        self.d.ses.params = std::mem::take(&mut self.d.p.board.params);
        (n.summary, file)
    }

    /// 写しの文書に戻る。was_empty は替える前の文書が空だったか（新規を戻す: serve に前の系が残っている）
    fn restore_doc(&mut self, n: NewSnap, was_empty: bool) {
        if n.core.is_combo() {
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
        if self.put_off(PutOff::Undo(back, 1)) {
            return false;
        }
        let top = if back || self.doc_redo_ok() {
            self.d.docs.hist.pop(back)
        } else {
            None
        };
        let Some((snap, label)) = top else {
            return false;
        };
        let was_empty = self.doc_empty();
        // 今の文書を反対の段に（空の文書も: 新規をやり直せる）
        let cur = self.take_snap();
        self.d.docs.hist.pass(back, (cur, label));
        self.restore_doc(snap, was_empty);
        self.d.docs.at = Some(crate::combo_doc::Snap::of(&self.d.doc));
        self.info(undone_text(back));
        true
    }

    /// 文書を替えた段をやり直せるか（戻した後に組合せを変えていない）
    fn doc_redo_ok(&self) -> bool {
        !self.d.docs.hist.is_empty(false)
            && self.d.docs.at.as_ref().is_none_or(|c| c.same(&self.d.doc))
    }

    /// 文書の段の名前（元に戻す段は新しい順、やり直す段は次の順）。文書の中の段の後に、文書を替えた段
    pub(super) fn doc_undo_list(&self, back: bool) -> Vec<Step> {
        let mut out = self.d.steps(back);
        let doc = if back || self.doc_redo_ok() {
            self.d.docs.hist.top(back)
        } else {
            None
        };
        out.extend(doc.map(|d| d.1.clone()));
        out
    }

    /// 文書の段を n 段元に戻す（back）・やり直す（[`Core::undo`] の文書の分）。文書の中の段より先を選ぶと、文書を替えた段
    pub(super) fn undo_doc(&mut self, back: bool, n: usize) {
        // 戻す変更に続く像面合わせはやめる
        self.d.doc.stop_refocus();
        self.drop_paste();
        let busy = self.busy_core();
        let moved = self.d.undo_steps(back, n, busy);
        self.follow_undo(moved);
    }

    /// 段を動かした後: 知らせて、次にすることをする
    fn follow_undo(&mut self, m: Moved) {
        if m.stayed {
            self.d.set_hist.take_back(self.d.p.sets_mut());
        }
        self.say(m.said);
        match m.next {
            None => {}
            Some(Next::Doc { back, rest }) => {
                if !self.step_doc(back) {
                    self.info(nothing_text(back));
                } else if rest > 0 {
                    self.d.pending_undo = Some((back, rest));
                    self.send_undo();
                }
            }
            Some(Next::Serve { back, steps }) => {
                let m = if back { "undo" } else { "redo" };
                self.call(Tag::Undo, Call::json(m, json!({ "steps": steps })));
            }
            Some(Next::Resume) => self.send_undo(),
            Some(Next::Build) => {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
        }
    }

    /// 芯の知らせを下の行に出す
    pub(super) fn say(&mut self, said: Vec<Say>) {
        for s in said {
            match s {
                Say::Info(t) => self.info(t),
                Say::Fail(e) => self.fail(e),
            }
        }
    }

    /// 待たせた元に戻す・やり直すを、前の組み直しを読み終えてから当てる（画面ごと）
    pub(super) fn send_undo(&mut self) {
        let busy = self.busy_core();
        let moved = self.d.send_undo(busy);
        if !moved.stayed {
            self.undo_waits();
        }
        self.follow_undo(moved);
    }

    /// serve の undo・redo の返事: 戻した文書を今の文書にして、表・図・解析を読み直す
    pub(super) fn undone(&mut self, v: &Value, back: bool) {
        let d = &mut self.d;
        let moved = d.core.undone(&v["project"], &d.work, back);
        if !moved.stayed {
            self.undo_waits();
        }
        self.follow_undo(moved);
    }

    /// まだ済んでいない文書の段の数を、実行の設定の段に知らせる（済んだ分に続く設定の段は、もう返さない）
    pub(super) fn undo_waits(&mut self) -> usize {
        // 送る印を付けた後、要求を出すまでの間にも呼ぶので、返事待ちかは見ない
        let (asked, _) = self.d.waiting_steps(true);
        let n = asked.iter().map(|x| x.1).sum();
        self.d.set_hist.waits(n);
        n
    }

    /// serve の undo・redo が誤りで返った: 一緒に動かした実行の設定の段も返し、続けて押した残りはやめる
    pub(super) fn undo_failed(&mut self) {
        self.d.pending_undo = None;
        self.d.undo_landed();
        self.d.set_hist.take_back(self.d.p.sets_mut());
    }
}
