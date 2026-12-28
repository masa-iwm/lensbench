//! 元に戻す・やり直す。1 本の履歴で、今の文書の中の段（組合せの段）の先に、文書を替えた段（新規・開く）が続く。
//! 文書を替えた段を戻すと前の文書（とその中の段）に戻る。組合せの文書の中の段は serve の段 1 本: GUI で変えて組み直すと
//! その名前で serve の段に積み、元に戻す・やり直すは serve の undo・redo（serve の外から戻しても同じ段）。
//! 組合せの段の中身は [`lensbench_gui_model::undo`]。ここは画面の文書・serve とつなぐ所

use super::params::PutOff;
use super::*;
use lensbench_core::history::History;
use lensbench_gui_model::overlay::Overlay;
use lensbench_gui_model::run_set::extras::Extras;
use lensbench_gui_model::run_set::sets::Sets;
use lensbench_gui_model::run_set::unread::Unread;
use lensbench_gui_model::undo::sets::SetHist;
use lensbench_gui_model::undo::{ComboHist, Later};
use lensbench_project::report_layout::ReportLayout;

#[path = "hist_names.rs"]
pub(super) mod hist_names;
#[path = "history_ui.rs"]
mod history_ui;
pub(super) use history_ui::UNDO_W;
pub(crate) use lensbench_docedit::steps::Step;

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
    doc_mark: Option<String>,
    doc_from: Option<PathBuf>,
    saved_combo: crate::combo_doc::Snap,
    /// 最後に保存した・開いたときの、系に入らない設定
    saved_sets: Extras,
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
        let l = &self.d.loc;
        l.file.is_none() && l.doc_path.is_none() && self.d.doc.is_new() && !self.d.sets_changed()
    }

    /// 新しい文書のまま（組合せ・変えた設定・開いた系が無い）
    pub(super) fn doc_empty(&self) -> bool {
        self.d.sys.summary.is_none() && !self.d.sys.emptied && self.untouched()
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
        // 書き終えていない値はこの文書のもの（利用者の操作は書き終えてから文書を替える。[`Core::put_off`]）
        self.d.pending_set.clear();
        self.d.sys.held_rows.clear();
        self.drop_waiting();
        // 戻すときは serve の段を空から読むので、返事を待っている段も手元に。待たせた元に戻すはこの文書のもの
        self.d.combo_hist.land(false);
        self.d.pending_undo = None;
        self.commit_sets();
        // 待っている読み込みはこの文書のもの
        self.d.sys.loading = Default::default();
        self.d.sys.loaded = Default::default();
        self.d.sys.emptied = false;
        self.d.layout_old = self.d.layout_data.is_some();
        self.drop_kept(self.d.id);
        self.d.p.board.params = std::mem::take(&mut self.d.ses.params);
        self.d.p.board.overlay = self.d.overlay.filed();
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
            doc_mark: self.d.loc.doc_mark.take(),
            doc_from: self.d.loc.doc_from.take(),
            saved_combo: std::mem::take(&mut self.d.loc.saved_combo),
            saved_sets: std::mem::take(&mut self.d.loc.saved_sets),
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
            self.d.combo_census = None;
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
        self.d.loc.doc_mark = n.doc_mark;
        self.d.loc.doc_from = n.doc_from;
        self.d.loc.saved_combo = n.saved_combo;
        self.d.loc.saved_sets = n.saved_sets;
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
        self.info(tr(if back { "Undone" } else { "Redone" }));
        true
    }

    /// 文書を替えた段をやり直せるか（戻した後に組合せを変えていない）
    fn doc_redo_ok(&self) -> bool {
        !self.d.docs.hist.is_empty(false)
            && self.d.docs.at.as_ref().is_none_or(|c| c.same(&self.d.doc))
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

    /// 文書の段の名前（元に戻す段は新しい順、やり直す段は次の順）。文書の中の段の後に、文書を替えた段。
    /// 文書の中の段は、元に戻す順に、まだ serve に積んでいない段・serve の段・serve の段より前の段
    pub(super) fn doc_undo_list(&self, back: bool) -> Vec<Step> {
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

    /// 今 1 回で動かせる文書の段の数（待たせるなら、続きは [`Core::send_undo`] が動かすので上限なし）
    pub(super) fn doc_reach(&self, back: bool) -> usize {
        let h = &self.d.combo_hist;
        let local = h.local_len(back);
        let waits = self.d.pending_undo.is_some()
            || if back {
                local == 0 && (h.flying() || self.undo_sent().is_some())
            } else {
                self.busy_core()
            };
        if waits {
            return usize::MAX;
        }
        let (serve, base) = (self.serve_list(back).len(), h.base_list(back).len());
        let order = if back {
            [local, serve, base]
        } else {
            [base, serve, local]
        };
        order.into_iter().find(|n| *n > 0).unwrap_or(1)
    }

    /// 文書の段を n 段元に戻す（back）・やり直す（[`Core::undo`] の文書の分）。文書の中の段より先を選ぶと、文書を替えた段。
    /// 1 回で動かすのは 1 つの層の中だけ（まだ serve に積んでいない段・serve の段・serve の段より前の段。層を越える分は
    /// もう一度選ぶ）。まだ積んでいない段と serve より前の段はその場で戻し、serve の段は serve の undo・redo を送る
    pub(super) fn undo_doc(&mut self, back: bool, n: usize) {
        // 戻す変更に続く像面合わせはやめる
        self.d.doc.stop_refocus();
        self.drop_paste();
        let n = n.max(1);
        if let Some((b, m)) = self.d.pending_undo {
            self.d.combo_hist.commit(&mut self.d.doc);
            let later = self.d.combo_hist.later;
            if later > 0 {
                // 待たせた後に編集した: 戻すのはその編集から。変えた後なので、やり直す段は無い（serve に送った後の編集は
                // ここを通らず、送ったやり直しの返事に当て直す: 送ったものは取り消せない）
                if back {
                    self.d.name_undone = true;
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
        self.d.name_undone = true;
        self.step_layer(back, n);
    }

    /// [`Core::undo_doc`] の 1 つの層の分。その場で動かした段の数を返す（待たせたら [`Core::send_undo`] が続ける）
    fn step_layer(&mut self, back: bool, n: usize) -> usize {
        // 戻して要素が減っても「外しました」は出さない
        self.d.combo_census = None;
        self.d.combo_hist.commit(&mut self.d.doc);
        let (local, serve, base) = (
            self.d.combo_hist.local_len(back),
            self.serve_list(back).len(),
            self.d.combo_hist.base_list(back).len(),
        );
        // 一番上の段が読み込みか、送った元に戻す・やり直すの返事待ちなら、どの層になるかが決まってから戻す。やり直すは、待っている読み込み・元に戻すで
        // 次の段が変わるので、済んでから（[`Core::send_undo`]）
        let wait = if back {
            local == 0 && (self.d.combo_hist.flying() || self.undo_sent().is_some())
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
                self.d.combo_hist.clear_local_redo();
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
        debug_assert!(later <= self.d.combo_hist.local_len(true));
        let local = back && self.d.combo_hist.local_len(true) > later;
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
            let moved =
                if edits.is_empty() || h.local_len(true) > 0 || !h.base_list(true).is_empty() {
                    self.step_layer(back, n)
                } else {
                    // 残りは文書を替えた段だけ: 編集した文書のまま
                    0
                };
            if !edits.is_empty() {
                self.replay_later(edits);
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
        self.d.set_hist.sent = Some((back, k));
        self.call(Tag::Undo, Call::json(m, json!({ "steps": k })));
    }

    /// serve の undo・redo の返事: 戻した組合せを今の組合せにして（段にしない）、表・図・解析を読み直す（serve の段は
    /// そのまま）
    pub(super) fn undone(&mut self, v: &Value, back: bool) {
        self.d.set_hist.sent = None;
        // 返事を待つ間の編集（頼んだときは、手元の段は待たせた後の編集だけ）は、戻した文書に当て直す
        self.d.combo_hist.commit(&mut self.d.doc);
        let n = self.d.combo_hist.local_len(true);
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
            return;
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
        self.d.name_undone = true;
        true
    }
}
