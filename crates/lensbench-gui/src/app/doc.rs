//! 開いている 1 つの文書（系の写し・結果・組合せ・元に戻す段・パネルの状態と、その文書の計算の場の順番待ち）。
//! アプリ全体の物（設定・フォルダ・カタログ・記録・確かめの窓）は [`Core`] が持つ

use super::*;

/// 1 つの文書。計算の場は順番待ち（[`Worker`]）が持ち、入口が作って渡す
pub(super) struct Doc {
    /// パネルの状態のうち文書に付く物（面の表・最適化など）
    pub(super) p: DocPanels,
    /// 系を変える要求の返事に付けた読み直しを受け取っている間（[`Core::refresh`] で頼み直さない）
    pub(super) bundled_refresh: bool,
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
    /// serve の元に戻す段（組合せの文書の段は serve の 1 本。返事の history の写し）
    pub(super) serve_hist: history::ServeHist,
    /// 頼んだ元に戻す・やり直す（back, 段の数）。前の組み直しを読み終えてから serve に送る（[`Core::send_undo`]）
    pub(super) pending_undo: Option<(bool, usize)>,
    pub(super) status: Status,
    /// 下の行の誤りを出した要求とその文（同じ要求がうまくいったら消す）
    pub(super) status_err: Option<(Tag, String)>,
    /// 文書の所在（開いた系のファイル・保存先・最後に作った組合せ）
    pub(super) loc: DocLoc,
    /// この文書の作業フォルダ（組合せの系を書く。文書ごとに別、メモリの置き場の下）
    pub(super) work: PathBuf,
    /// serve の系の写し（概要・面の表・元に戻す段など）
    pub(super) sys: SysCopy,
    pub(super) results: HashMap<u64, AnaRes>,
    pub(super) new_param: String,
    /// まだ送っていない値の変更（計算中に動かした分はまとめて送る）
    pub(super) pending_set: std::collections::BTreeMap<String, f64>,
    /// 開いている解析をすべて計算し直す（true は live の解析だけ）
    pub(super) rerun: Option<bool>,
    /// 組合せ（GUI が持つ文書）と、カタログから足す位置
    pub(super) doc: crate::combo_doc::ComboDoc,
    /// 組合せのレイアウト図（serve の layout）
    pub(super) layout_data: Option<combo::LayoutData>,
    /// レイアウト図に重ねる構成
    pub(super) overlay: Overlay,
    /// 次の [`Core::open_doc_unlisted`] は、開いている段（元のファイルを開いたとき）を使う（モデルガラスの写し）
    pub(super) reopen_same: bool,
    /// 最後に組合せを変えて系を作り直した時刻（動かしている間は解析を待たせる）
    pub(super) combo_edit: Option<web_time::Instant>,
    /// 組合せの元に戻す・やり直す
    pub(super) combo_hist: ComboHist,
    /// 文書を替えた段（新規・開く）の元に戻す・やり直す
    pub(super) docs: DocHist,
    /// 前の画面の組合せの要素・状態・面の上書きの数
    pub(super) combo_census: Option<[usize; 3]>,
    /// 最後に値の変更を送った時刻（解析を中断して送る間隔）
    pub(super) last_set: Option<web_time::Instant>,
    /// 今の誤りの文への案内（誤りの文、案内と符号）。文が変われば出さない
    pub(super) status_hint: Option<(String, String)>,
    pub(super) swap_ids: Vec<String>,
    /// 結果・系の概要を受け取った回数（Web 版の別のタブに送り直す目安）
    pub(super) rev: u64,
    /// [`Core::param_sys`] の写し（rev が変わったときだけ作り直す）
    pub(super) param_sys_cache:
        std::cell::RefCell<Option<(u64, std::rc::Rc<crate::param_pick::Sys>)>>,
    /// [`Core::field_labels`] の写し
    pub(super) field_labels_cache: std::cell::RefCell<analysis_ui::FieldLabels>,
    /// 系を変える要求（読込・値の変更・編集・元に戻す）の返事を受け取った回数（最適化の結果を当ててよいか）
    pub(super) sys_gen: u64,
}

impl Doc {
    /// 開いていた文書の様子と計算の場から作る。場は入口が決めて渡す（文書ごとに別の場を置ける）。`work` は作業
    /// フォルダ、`open` は系のファイルを指定して開くとき（前の組合せを作り直さない）、`repaint` は計算が終わったときに
    /// 画面を描き直す口
    pub(super) fn new(
        engine: &Engine,
        repaint: &egui::Context,
        work: PathBuf,
        mut ses: Session,
        open: bool,
        status: Status,
    ) -> Doc {
        let (worker, preview) = make_workers(repaint, engine);
        let doc = crate::combo_doc::ComboDoc::new(std::mem::take(&mut ses.combo));
        // 系のファイルを指定して開いたときは、前の組合せを作り直さない（指定が無ければ前の組合せで系を作る）
        let built_combo = open.then(|| doc.combo.clone());
        Doc {
            p: Default::default(),
            ses,
            bundled_refresh: false,
            #[cfg(not(target_arch = "wasm32"))]
            follow_rev: worker.engine().rev(),
            #[cfg(target_arch = "wasm32")]
            follow_rev: 0,
            worker,
            preview,
            load_stale: false,
            following: false,
            serve_hist: Default::default(),
            pending_undo: None,
            status,
            status_err: None,
            status_hint: None,
            loc: DocLoc {
                built_combo: Snap::new(built_combo),
                ..Default::default()
            },
            work,
            sys: Default::default(),
            results: HashMap::new(),
            new_param: String::new(),
            pending_set: Default::default(),
            rerun: None,
            doc,
            layout_data: None,
            overlay: Overlay::default(),
            reopen_same: false,
            combo_edit: None,
            combo_hist: Default::default(),
            docs: Default::default(),
            combo_census: None,
            last_set: None,
            swap_ids: Vec::new(),
            rev: 0,
            param_sys_cache: Default::default(),
            field_labels_cache: Default::default(),
            sys_gen: 0,
        }
    }
}

/// 計算の順番待ち（本体と下書き）。計算の場 e は入口が決めて渡す
fn make_workers(ctx: &egui::Context, e: &Engine) -> (Worker, Worker) {
    let (ctx, ctx2) = (ctx.clone(), ctx.clone());
    (
        Worker::new(e.clone(), None, move || ctx.request_repaint()),
        Worker::preview(e.clone(), move || ctx2.request_repaint()),
    )
}

impl Core {
    /// 空の文書を計算の場 engine で作り、今でない文書に足して番号を返す（文書ごとに作業フォルダを分ける）。
    /// 画面から足すのは次の段（文書のタブ）
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn add_doc(&mut self, engine: &Engine, repaint: &egui::Context) -> usize {
        let work = doc_loc::work_dir().join(format!("doc{}", self.next_doc));
        self.next_doc += 1;
        let d = Doc::new(
            engine,
            repaint,
            work,
            Session::default(),
            false,
            Status::default(),
        );
        self.others.push(d);
        self.others.len() - 1
    }

    /// 今の文書と今でない文書 i を入れ替える（切り替え。パネルは次の描画から新しい今の文書を描く）
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn swap_doc(&mut self, i: usize) {
        std::mem::swap(&mut self.d, &mut self.others[i]);
    }
}
