//! 開いている 1 つの文書（系の写し・結果・組合せ・元に戻す段・パネルの状態と、その文書の計算の場の順番待ち）。
//! アプリ全体の物（設定・フォルダ・カタログ・記録・確かめの窓）は [`Core`] が持つ

use super::*;
use lensbench_gui_model::run_set::extras::ExtrasRef;

/// 1 つの文書。計算の場は順番待ち（[`Worker`]）が持ち、入口が作って渡す
pub(super) struct Doc {
    /// 文書の番号（プロセスの中で一意。1 つ目は 0）
    pub(super) id: u64,
    /// 文書・所在・組んだ系の写し（[`Deref`](std::ops::Deref) で `d.doc`・`d.loc`・`d.sys` と読める）
    pub(super) core: DocCore,
    /// 控えを比べるために裏で計算する文書か（タブに出さず、保存しない。[`super::kept`]）
    pub(super) kept: Option<super::kept::KeptOf>,
    /// パネルの並び（ドックと別の窓。文書ごとにパネル一式を持つ）
    pub(super) lay: Layout,
    /// パネルの状態のうち文書に付く物（面の表・最適化など）
    pub(super) p: DocPanels,
    /// 答えを待っている「はい・いいえ」の確かめ（[`Core::ask`]）
    pub(super) ask: Option<ask::Ask>,
    /// 開けなかった系の、カタログに無いガラス（案内の窓）
    pub(super) missing_glass: Option<MissingGlass>,
    /// 参照しているファイルが無くて、場所を聞いているプロジェクト
    pub(super) missing_files: Option<super::file_ask::Asking>,
    /// 開いていた文書と画面の様子のうち、画面で使い続けるもの（見るパラメータ・図の面・ロック）。組合せ・並び・
    /// パネルの設定・表の見せ方は開いたときに取り出し、保存するときだけ今のものを入れる
    pub(super) ses: Session,
    pub(super) worker: Worker,
    /// 組合せのレイアウト図だけを先に作る（解析の順番を待たない）
    pub(super) preview: Worker,
    /// 系の読み込みを待っている間に組合せが変わった（読み込みが空いたら最新を読む）
    pub(super) load_stale: bool,
    /// serve の場の版を見た値と、場の組合せを頼んでいる間（serve の外から組合せが変わったら追う、[`Core::follow_serve`]）
    pub(super) follow_rev: u64,
    pub(super) following: bool,
    /// 場の組合せを頼んだときに、最後に組んでいた文書（待つ間に別の文書を組んだら、返事は古い。[`Core::followed`]）
    pub(super) follow_from: Option<doc_core::DocKey>,
    /// serve の元に戻す段（組合せの文書の段は serve の 1 本。返事の history の写し）
    pub(super) serve_hist: lensbench_gui_model::undo::ServeHist,
    /// 次に文書が変わるのは、元に戻す・やり直す（[`Core::follow_names`]）
    pub(super) name_undone: bool,
    /// 文書を読み終えたときに出す知らせ（設定の指す物が無くなった・前回の続きを戻した）
    pub(super) load_note: Option<String>,
    /// 読み終えて出した [`Doc::load_note`]（下の行に出ている間は、続いて届く同梱のガラスの知らせで上書きしない）
    pub(super) load_said: Option<String>,
    /// 実行の設定の名前を付いて行かせた文書の版
    pub(super) name_rev: Option<u64>,
    /// 頼んだ元に戻す・やり直す（back, 段の数）。前の組み直しを読み終えてから serve に送る（[`Core::send_undo`]）
    pub(super) pending_undo: Option<(bool, usize)>,
    pub(super) status: Said,
    /// 下の行の誤りを出した要求とその文（同じ要求がうまくいったら消す）
    pub(super) status_err: Option<(Tag, String)>,
    /// この文書の作業フォルダ（組合せの系を書く。文書ごとに別、メモリの置き場の下）
    pub(super) work: PathBuf,
    pub(super) results: HashMap<u64, AnaRes>,
    pub(super) new_param: String,
    /// まだ送っていない値の変更（計算中に動かした分はまとめて送る）
    pub(super) pending_set: std::collections::BTreeMap<String, f64>,
    /// 見るパラメータの値を serve の write_back に頼んでいる
    pub(super) param_back: bool,
    /// 書き終えていない値を待っている保存の書き先（[`Core::save_to`]）
    pub(super) save_later: Option<super::save_as::SaveTo>,
    /// 書き終えていない値を待っている操作（頼んだ順。[`Core::put_off`]）
    pub(super) put_off: Vec<super::params::PutOff>,
    /// 開いている解析を計算し直す
    pub(super) rerun: Option<super::timing::Rerun>,
    /// 動き・絞りのスライダー（[`super::pos_bar`]）
    pub(super) pos: super::pos_bar::PosBar,
    /// 「更新」を押した: 次に読んだ系で [`super::timing::Rerun::Update`] にする
    pub(super) renew: bool,
    /// 変えた値を組み終える前に計算を頼んだ解析のパネル（[`Core::run_asked`]）
    pub(super) run_after: std::collections::BTreeSet<u64>,
    /// 試験だけ: 組み直しを始めない（組み直しを待つ間の操作を試す）
    #[cfg(test)]
    pub(super) hold_build: bool,
    /// 組合せのレイアウト図（serve の layout）
    pub(super) layout_data: Option<combo::LayoutAnswer>,
    /// 図（`layout_data`）が届いた回数（速さの計測で、図が動きに追うまでを測る）
    pub(super) layouts: u64,
    /// `layout_data` は替える前の文書の図（開けなければ戻すので、新しい図が届くまで持つだけで描かない）
    pub(super) layout_old: bool,
    /// 中身を見ている開くファイル（返事が来たら [`Core::open_doc_peeked`]）
    pub(super) reading: Option<PathBuf>,
    /// 利用者が選んだファイルを開いている・開いたタブ（[`Core::settle_opened`]）
    pub(super) opened_tab: Option<super::open_doc::OpenedTab>,
    /// レイアウト図に重ねる構成
    pub(super) overlay: lensbench_gui_model::overlay::Overlay,
    /// 次の [`Core::open_doc_unlisted`] は、開いている段（元のファイルを開いたとき）を使う（モデルガラスの写し）
    pub(super) reopen_same: bool,
    /// 最後に組合せを変えて系を作り直した時刻（動かしている間は解析を待たせる）
    pub(super) combo_edit: Option<web_time::Instant>,
    /// 組合せの元に戻す・やり直す
    pub(super) combo_hist: ComboHist,
    /// 実行の設定の元に戻す・やり直す
    pub(super) set_hist: lensbench_gui_model::undo::sets::SetHist,
    /// 最後に直そうとした、変数の面の番号の名前（文書の版・組んだ版・残った名前）
    pub(super) numbered: Option<(u64, Option<u64>, Vec<String>)>,
    /// カードの、直せずに残っている面の番号（[`Core::settle_cards`]）
    pub(super) card_numbers: Option<(u64, Option<u64>, Vec<String>)>,
    /// カードの名前の付け替えの段
    pub(super) card_names: lensbench_gui_model::run_set::follow::NameTrack,
    /// 文書を替えた段（新規・開く）の元に戻す・やり直す
    pub(super) docs: DocHist,
    /// 前の画面の組合せの要素・状態・面の上書きの数
    pub(super) combo_census: Option<[usize; 3]>,
    /// 結果・系の概要を受け取った回数（Web 版の別のタブに送り直す目安）
    pub(super) rev: u64,
    /// [`Core::param_sys`] の写し（rev が変わったときだけ作り直す）
    pub(super) param_sys_cache:
        std::cell::RefCell<Option<(u64, std::rc::Rc<lensbench_gui_model::run_set::names::Sys>)>>,
    /// [`Core::field_labels`] の写し
    pub(super) field_labels_cache: std::cell::RefCell<analysis_ui::FieldLabels>,
    /// 系を変える要求（読込・値の変更・編集・元に戻す）の返事を受け取った回数（最適化の結果を当ててよいか）
    pub(super) sys_gen: u64,
    /// Web 版: 写しを持つ別の窓に写す系・組合せ（元のタブ）と、受けた写し（別の窓）
    pub(super) popup_doc: super::calc_panel::PopupDoc,
    /// serve --gui: この文書が出している serve の文書の id（"default"・"d1" など。serve の外から開いた文書は None）
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(super) serve_id: Option<String>,
    /// 計測と、操作中に先に回した軽い解析
    pub(super) tm: super::timing::DocTiming,
}

impl std::ops::Deref for Doc {
    type Target = DocCore;

    fn deref(&self) -> &DocCore {
        &self.core
    }
}

impl std::ops::DerefMut for Doc {
    fn deref_mut(&mut self) -> &mut DocCore {
        &mut self.core
    }
}

impl Doc {
    /// 開いていた文書の様子と計算の場から作る。場は入口が決めて渡す（文書ごとに別の場を置ける）。`work` は作業
    /// フォルダ、`open` は系のファイルを指定して開くとき（前の組合せを作り直さない）、`repaint` は計算が終わったときに
    /// 画面を描き直す口
    pub(super) fn new(
        (engine, id): (&Engine, u64),
        repaint: &egui::Context,
        work: PathBuf,
        mut ses: Session,
        open: bool,
        status: Said,
    ) -> Doc {
        let (worker, preview) = make_workers(repaint, engine, id);
        let doc = crate::combo_doc::ComboDoc::of_mark(std::mem::take(&mut ses.combo));
        let mut lay = ses.area_tabs.take().unwrap_or_else(layout::start);
        lay.tidy();
        translate_areas(&mut lay.areas);
        // 系のファイルを指定して開いたときは、前の組合せを作り直さない（指定が無ければ前の組合せで系を作る）
        let built_combo = if open {
            Snap::of(&doc)
        } else {
            Snap::default()
        };
        // 戻した文書の保存先・元のファイルと保存した形（タブの名前と変更の印）
        let doc_path = ses.doc_path.take().map(PathBuf::from);
        let doc_from = ses.doc_from.take().map(PathBuf::from);
        let doc_mark = ses.doc_mark.take();
        let saved = ses.saved.take();
        let mut core = DocCore {
            doc,
            ..Default::default()
        };
        core.loc.built_combo = built_combo;
        core.loc.saved_combo = saved.map_or_else(Snap::default, Snap::of_mark);
        core.loc.doc_path = doc_path;
        core.loc.doc_mark = doc_mark;
        core.loc.doc_from = doc_from;
        Doc {
            id,
            core,
            kept: None,
            lay,
            p: Default::default(),
            ask: None,
            missing_glass: None,
            missing_files: None,
            ses,
            #[cfg(not(target_arch = "wasm32"))]
            follow_rev: worker.engine().rev(),
            #[cfg(target_arch = "wasm32")]
            follow_rev: 0,
            worker,
            preview,
            load_stale: false,
            following: false,
            follow_from: None,
            serve_hist: Default::default(),
            name_undone: false,
            load_note: None,
            load_said: None,
            name_rev: None,
            pending_undo: None,
            status,
            status_err: None,
            work,
            results: HashMap::new(),
            new_param: String::new(),
            pending_set: Default::default(),
            param_back: false,
            save_later: None,
            put_off: Vec::new(),
            rerun: None,
            renew: false,
            run_after: Default::default(),
            #[cfg(test)]
            hold_build: false,
            layout_data: None,
            layouts: 0,
            layout_old: false,
            reading: None,
            opened_tab: None,
            overlay: Default::default(),
            reopen_same: false,
            combo_edit: None,
            pos: Default::default(),
            combo_hist: Default::default(),
            set_hist: Default::default(),
            numbered: None,
            card_numbers: None,
            card_names: Default::default(),
            docs: Default::default(),
            combo_census: None,
            rev: 0,
            param_sys_cache: Default::default(),
            field_labels_cache: Default::default(),
            sys_gen: 0,
            popup_doc: Default::default(),
            serve_id: None,
            tm: Default::default(),
        }
    }
}

impl Doc {
    /// この文書の画面で頼んだ計算を止める（順番待ちを捨てるだけでは、回っている分が終わりまで続く）
    fn stop_calcs(&self) {
        self.worker.drop_queued();
        self.preview.drop_queued();
        for r in self.p.runs.list().iter().filter(|r| r.running()) {
            self.worker.stop_run(r.kind);
        }
    }

    /// 実行（最適化・差し替えなど）を計算している（待っているものも。閉じると結果が残らない）
    pub(super) fn running(&self) -> bool {
        self.p.runs.list().iter().any(|r| r.running())
    }

    /// 系に入らない設定（実行の設定・見るパラメータなど）が、保存した・開いたときと違う
    pub(super) fn sets_changed(&self) -> bool {
        self.with_extras(|now| (self.loc.saved_sets).changed(now, &crate::argform::analysis_specs))
    }

    /// 解析のカードか比べる相手が、保存した・開いたときから変わっている
    pub(super) fn cards_changed(&self) -> bool {
        self.loc.saved_sets.cards != self.kept_cards()
    }

    /// 今の、系に入らない設定
    pub(super) fn with_extras<R>(&self, f: impl FnOnce(ExtrasRef<'_>) -> R) -> R {
        let anas = self.p.ana.saved();
        let cards = self.kept_cards();
        f(ExtrasRef {
            sets: self.p.sets(),
            anas: anas.as_ref(),
            report: self.p.report.as_ref(),
            params: &self.ses.params,
            cards: &cards,
        })
    }

    /// 今の設定を、保存した・開いたときの物として覚える
    pub(super) fn accept_sets(&mut self) {
        self.loc.saved_sets = self.with_extras(|now| now.to_extras());
    }

    /// `f` は利用者の変更でない書き換え（面の番号の名前をブロックの名前に直す）。変えていなかった設定に変更の印を付けない
    pub(super) fn renaming<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let was = self.with_extras(|now| now.to_extras());
        let got = f(self);
        let now = self.with_extras(|now| now.to_extras());
        self.loc.saved_sets.renamed(&was, now);
        got
    }

    /// 保存していない変更（控えと、系に入らない設定も）がある（タブの印。保存先の無い文書は、新しい文書のままでなければ）
    pub(super) fn dirty(&self) -> bool {
        // まだ文書に書いていない値も、閉じると失う
        let queued = |o: &super::params::PutOff| matches!(o, super::params::PutOff::Set(..));
        if !self.pending_set.is_empty() || self.param_back || self.put_off.iter().any(queued) {
            return true;
        }
        self.core.dirty(self.p.keeps_unsaved || self.sets_changed())
    }

    /// 窓を閉じると失う変更がある（[`doc_save::quit_loses`]）。タブを閉じるときは [`Doc::dirty`] で聞く
    pub(super) fn close_loses(&self) -> bool {
        doc_save::quit_loses(self.dirty(), !self.loc.saved_combo.is_none())
    }
}

/// 計算の順番待ち（本体と下書き）。計算の場 e は入口が決めて渡す
fn make_workers(ctx: &egui::Context, e: &Engine, doc: u64) -> (Worker, Worker) {
    let (ctx, ctx2) = (ctx.clone(), ctx.clone());
    (
        Worker::new((e.clone(), doc), None, move || repaint(&ctx)),
        Worker::preview((e.clone(), doc), move || repaint(&ctx2)),
    )
}

/// カタログの要求の順番待ち（アプリに 1 つ）
pub(super) fn catalog_worker(ctx: &egui::Context, e: Engine) -> Worker {
    let ctx = ctx.clone();
    Worker::catalog(e, move || repaint(&ctx))
}

/// 新しい計算の場: e と同じパスの扱い・計算の既定（Web 版は計算の Web Worker が持つので共通の場）
pub(super) fn fresh_engine(e: &Engine) -> Engine {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::sync::Arc::new(lensbench_engine::Session::with_scope(
            e.files().clone(),
            e.scope().clone(),
        ))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = e;
        lensbench_engine::global().clone()
    }
}

/// 計算の結果が出た。画面を描き直す（Web 版は、元のタブが裏に回っていても別の窓のパネルを描き直す）
fn repaint(ctx: &egui::Context) {
    ctx.request_repaint();
    #[cfg(target_arch = "wasm32")]
    crate::web_bg::kick();
}

/// 文書のタブの操作
#[derive(Debug, Clone, PartialEq)]
pub(super) enum DocAct {
    /// 空の文書を新しいタブに作る
    New,
    /// 系のファイルを今のタブに開く（今の文書を置き換える。元に戻せる）
    OpenHere,
    /// 系のファイル（2 つ以上）を開く。それぞれのタブか、1 つの文書の状態かを聞く
    OpenAll(Vec<PathBuf>),
    /// ほかのファイルを、今の文書の状態として足す（ファイルを選ぶ窓を出す）
    AddStates,
    /// 処方の表から新しい文書を作る窓を出す
    FromTable,
    /// その番号の文書に切り替える
    Switch(u64),
    /// その番号の文書を閉じる（保存していない変更があれば確かめる）
    Close(u64),
    /// 全部の文書を閉じる（保存していない変更があれば 1 回だけ確かめる）
    CloseAll,
    /// その番号のほかの文書を閉じる（同じく）
    CloseOthers(u64),
    /// 次（false）・前（true）のタブへ
    Cycle(bool),
}

impl Core {
    /// 開いている文書（タブ）の数。控えを計算する裏の文書は数えない
    pub(super) fn doc_count(&self) -> usize {
        1 + self.others.iter().filter(|d| d.kept.is_none()).count()
    }

    /// 今でない文書の番号 id の位置
    pub(super) fn other_index(&self, id: u64) -> Option<usize> {
        self.others.iter().position(|d| d.id == id)
    }

    /// 番号 id の文書（今の文書も）
    pub(super) fn doc_by_id(&self, id: u64) -> Option<&Doc> {
        if self.d.id == id {
            return Some(&self.d);
        }
        self.others.iter().find(|d| d.id == id)
    }

    /// 今の文書と今でない文書 i を入れ替える（切り替え。パネルは次の描画から新しい今の文書を描く）
    pub(super) fn swap_doc(&mut self, i: usize) {
        std::mem::swap(&mut self.d, &mut self.others[i]);
    }

    /// 番号 id の文書を今の文書にして f を呼び、元に戻す（裏の文書の返事・保存の続きなど）。閉じた文書なら呼ばない
    pub(super) fn with_doc<R>(&mut self, id: u64, f: impl FnOnce(&mut Core) -> R) -> Option<R> {
        if self.d.id == id {
            return Some(f(self));
        }
        let i = self.other_index(id)?;
        self.swap_doc(i);
        let r = f(self);
        self.swap_doc(i);
        Some(r)
    }

    /// 番号 id の文書を今の文書にする（タブの切り替え）
    pub(super) fn switch_doc(&mut self, id: u64) {
        if let Some(i) = self.other_index(id) {
            self.swap_doc(i);
            // 裏にいた間に動かなかった画面の値（レイアウト図の選択など）は、切り替えた文書のもの
            self.d.rev += 1;
        }
    }

    /// 次・前のタブの文書の番号
    pub(super) fn cycle_doc(&self, back: bool) -> Option<u64> {
        docs::beside(&self.order, self.d.id, back)
    }

    /// 新しい文書の計算の場（[`fresh_engine`]）
    pub(super) fn new_engine(&self) -> Engine {
        #[cfg(not(target_arch = "wasm32"))]
        return fresh_engine(self.d.worker.engine());
        #[cfg(target_arch = "wasm32")]
        fresh_engine(lensbench_engine::global())
    }

    /// 開いていた様子 ses から文書を作り、タブの並びの今の文書の後ろに足して今の文書にする（番号を返す）
    pub(super) fn add_doc(&mut self, ses: Session) -> u64 {
        self.add_doc_on(ses, None)
    }

    /// 文書を足す（[`Core::add_doc`]）。計算の場 engine を与えればその場で（serve --gui の serve の文書）、無ければ新しい場で
    pub(super) fn add_doc_on(&mut self, ses: Session, engine: Option<Engine>) -> u64 {
        let id = self.next_doc;
        self.next_doc += 1;
        let work = doc_loc::work_dir().join(format!("doc{id}"));
        let engine = engine.unwrap_or_else(|| self.new_engine());
        let mut d = Doc::new(
            (&engine, id),
            &self.repaint,
            work,
            ses,
            false,
            Said::default(),
        );
        // ほかの文書のパネルと id を分ける
        let mut used: Vec<u64> = self.others.iter().flat_map(|d| d.lay.ids()).collect();
        used.extend(self.d.lay.ids());
        let top = used.into_iter().max().unwrap_or(0).max(self.next_id);
        d.lay.shift_ids(top);
        self.next_id = self.next_id.max(d.lay.max_id());
        // 足した文書の設定（最適化・公差などのパネル）とレンズデータの見せ方
        let at = docs::place(&self.order, self.d.id);
        self.order.insert(at, id);
        self.others.push(d);
        let i = self.others.len() - 1;
        self.swap_doc(i);
        let panels = std::mem::take(&mut self.d.ses.panels);
        self.set_panels(&panels);
        let board = std::mem::take(&mut self.d.ses.board);
        self.restore_board(&board);
        self.restore_saved_sets();
        self.d.rerun = Some(super::timing::Rerun::All);
        id
    }

    /// 文書を閉じる（確かめた後）。今の文書なら隣のタブに切り替え、最後の 1 つなら空の文書にする。場と作業のファイルを消す
    pub(super) fn close_doc_now(&mut self, id: u64) {
        self.drop_kept(id);
        if self.doc_count() == 1 {
            // 最後の文書: 空の文書を作ってから閉じる
            self.add_doc(Session::default());
        }
        if self.d.id == id {
            if let Some(n) = self.cycle_doc(true) {
                self.switch_doc(n);
            }
        }
        let Some(i) = self.other_index(id) else {
            return;
        };
        self.remove_doc(i);
        for o in std::iter::once(&mut self.d).chain(&mut self.others) {
            o.p.board.doc_closed(id);
        }
        self.order.retain(|&k| k != id);
        self.saves.forget_doc(id);
    }

    /// 今でない文書 i を捨てる: 回している計算を止め、作業のファイルを消す
    pub(super) fn remove_doc(&mut self, i: usize) {
        let d = self.others.swap_remove(i);
        d.stop_calcs();
        // 比べる相手の文書に頼んだ解析も
        for o in std::iter::once(&self.d).chain(&self.others) {
            (o.worker).withdraw(|t| matches!(t, Tag::Compare(_, owner) if *owner == d.id));
        }
        // 回している計算を止め、作業のファイル（場の作業のファイルは場を捨てたときに消える）を消す
        let work = d.work.clone();
        drop(d);
        if work != doc_loc::work_dir() {
            crate::work_fs::with(|| {
                for f in lensbench_core::vfs::read_dir(&work).unwrap_or_default() {
                    let _ = lensbench_core::vfs::remove_file(f);
                }
            });
        }
    }

    /// タブに出す文書の名前（保存先・開いた元のファイルの名前、無ければ「無題」）と変更の印
    pub(super) fn doc_label(&self, id: u64) -> Option<(String, bool)> {
        let d = self.doc_by_id(id)?;
        if let Some(k) = &d.kept {
            return Some((k.name.clone(), false));
        }
        let dirty = d.dirty();
        // 同じファイル名のほかの文書があれば親のフォルダの名前も（`A0/system.zmx`）
        let others = std::iter::once(&self.d)
            .chain(&self.others)
            .filter(|o| o.id != id && o.kept.is_none())
            .filter_map(|o| o.loc.shown().map(|p| p.as_path()));
        let name = d
            .loc
            .shown()
            .filter(|f| f.file_name().is_some())
            .map(|f| lensbench_analysis::compare::distinct_name(f, others))
            .unwrap_or_else(|| tr("Untitled").into());
        Some((name, dirty))
    }
}
