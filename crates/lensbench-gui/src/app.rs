//! 窓の骨格: 上の帯（ファイル・探す・計算）、パネル（ドッキング・タブ・フロート・別の OS の窓）、
//! 下の状態の行（焦点距離・F 値など）。
//!
//! 計算はすべて serve と同じ method（load・analyze・get・set・write・trace・glasses・lenses）を [`Worker`] に頼む。
//! 系のブロック編集とレイアウト図は、系の編集・保存形式の上にパネルとして足す。

mod ask;
use export_menu::{copy_menu, layout_export_menu, result_export_menu, ResOut};
mod doc;
mod doc_file;
pub(crate) use doc_file::project_file;
mod doc_loc;
mod doc_tabs;
mod edit;
mod export_menu;
mod folders;
mod help;
mod history;
mod ld_combo;
use history::{ComboHist, DocHist};
pub(crate) mod frame;
mod menus;
mod msg;
mod narrow;
mod panel_msgs;
use msg::Msg;
mod open_doc;
mod panels;
mod record;
mod result;
mod save_as;
mod status;
mod sys_copy;
mod thermal_ui;
mod tick;
mod timing;
mod view_plane;
use doc::Doc;
use doc_loc::DocLoc;
use panels::{DocPanels, Panels};
use result::AnaRes;
use sys_copy::SysCopy;
pub(crate) use view_plane::ViewPlane;
mod ana_menu;
mod analysis_ui;
mod calc_panel;
mod compare;
mod copy_panel;
mod follow;
mod glass_ask;
mod lens_data_ui;
mod perf_probe;
mod script_results_ui;
mod scripts_ui;
#[cfg(not(target_arch = "wasm32"))]
mod serve_gui;
mod take;
#[cfg(any(target_arch = "wasm32", test))]
mod test_state;
mod tool_copy;
mod tool_ui;
mod tour_steps;
#[cfg(test)]
mod ui_tests;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use egui::{Color32, Key, Modifiers, RichText, Stroke, Ui};
use egui_dock::{DockArea, NodeIndex, SurfaceIndex, TabViewer};
use lensbench_engine::session::views;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

#[path = "app_combo_ops.rs"]
mod combo_ops;

use crate::argform;
use crate::catalog::{self, Browser, Combo};
use crate::catsave::CatSave;
use crate::combo;
use crate::combo_doc::Snap;
use crate::figures;
use crate::i18n::{self, n_, tr, trf, Lang};
use crate::json_view::{self, fmt_num};
use crate::layout::{self, AnaCfg, Kind, Layout, OsWin, Pane, Preset, View};
use crate::lens_data;
use crate::missing_glass::{missing_glass_of, model_glass_zmx};
use crate::palette::{Item, Palette};
use crate::plots::{self, SpotRays, SysInfo};
use crate::split;
use crate::theme::{self, Look, Mode};
use crate::tour::{Args, Step, Tour};
use crate::worker::{
    get_param, into_params, load_file, AnalyzeReq, Call, CatOp, Done, Engine, GetReq, LayoutReq,
    Tag, TraceReq, Worker,
};

/// 覚えておく好み（次に開いたときも使う）。開いていた文書と画面の様子は [`Session`] に分ける
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub glass_dirs: Vec<String>,
    pub lens_dirs: Vec<String>,
    pub recent: Vec<String>,
    pub look: Look,
    pub lang: Lang,
    /// 名前を付けて保存した並び
    pub layouts: Vec<(String, Layout)>,
    /// 組合せを変えたらすぐ系を作り直す
    pub auto_build: bool,
    /// レイアウト図・書き出しの光線と書き出しの設定
    pub rays: crate::layout_rays::RaySet,
    /// カタログレンズの一覧で隠す列（[`catalog::LensCol::key`]）
    pub lens_hide: Vec<String>,
    /// アプリ版で OS のタイトルバーを使う（false は上の帯をタイトルバーにする）
    pub os_titlebar: bool,
    /// 品の STEP の共有の置き場（アプリ版。空なら環境変数 LENSBENCH_CAD_STORE、なければ配布元だけ）
    pub cad_store: crate::cad_store::CadStore,
    /// 名前を付けて保存した解析の窓の設定
    pub ana_presets: Vec<layout::AnaPreset>,
    /// 解析が使ってよいメモリ（[`lensbench_core::mem::parse`] の形。空なら環境変数 LENSBENCH_MAX_MEMORY、無ければ実メモリの半分）
    pub max_memory: String,
    /// 計測を表示する（下の行に 1 フレームの時間、解析のパネルに計算と変更から結果までの時間）
    pub show_timing: bool,
    pub scripts: crate::scripts::ScriptSet,
}

impl Settings {
    /// 設定の中のパス（硝材・レンズのフォルダ、最近のファイル、組合せの .zmx）をそれぞれ f で変える
    pub(crate) fn map_paths(&mut self, f: impl Fn(&str) -> String) {
        for p in self
            .glass_dirs
            .iter_mut()
            .chain(self.lens_dirs.iter_mut())
            .chain(self.recent.iter_mut())
        {
            *p = f(p);
        }
    }

    fn paths(&self) -> Settings {
        Settings {
            glass_dirs: self.glass_dirs.clone(),
            lens_dirs: self.lens_dirs.clone(),
            recent: self.recent.clone(),
            ..Default::default()
        }
    }

    fn set_paths(&mut self, k: Settings) {
        self.glass_dirs = k.glass_dirs;
        self.lens_dirs = k.lens_dirs;
        self.recent = k.recent;
    }

    /// 読んだ設定の相対パスを、設定のフォルダから戻す（ポータブル・--settings のとき）
    fn resolve_paths(&mut self) {
        if let Some(b) = crate::portable::base() {
            self.map_paths(|p| crate::portable::from_stored(p, b));
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            glass_dirs: Vec::new(),
            lens_dirs: Vec::new(),
            recent: Vec::new(),
            look: Look::default(),
            lang: Lang::Auto,
            layouts: Vec::new(),
            auto_build: true,
            rays: Default::default(),
            lens_hide: Vec::new(),
            os_titlebar: false,
            cad_store: Default::default(),
            ana_presets: Vec::new(),
            max_memory: String::new(),
            show_timing: false,
            scripts: Default::default(),
        }
    }
}

/// 次に開いたときに戻す、開いていた文書と画面の様子（好みの [`Settings`] と分ける）。
/// 保存するときだけ今の文書と画面から作る（毎フレーム写さない）
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Session {
    pub combo: Combo,
    /// 今の並び
    pub layout: Option<Layout>,
    /// 系のパネルで見るパラメータ（3.t、G1.shift など）
    pub params: Vec<String>,
    /// レイアウト図の見る面
    pub view_plane: ViewPlane,
    /// レンズデータの表をブロックごとに折りたたむ表示（false はブロックに入って中を見る表示）
    pub ld_tree: bool,
    /// レンズデータの表の下に詳細設定（開口・傾き偏心・形のデータ・ブロックの設定）を出す
    pub ld_detail: bool,
    /// レンズデータの表を面単位で選ぶ（ブロックを自動で選ばない）
    pub ld_by_surface: bool,
    /// 最適化・公差・差し替え・ズームのパネルの設定（serve と同じ形。次に開いたときも残す）
    pub panels: Value,
    /// ほかのタブの文書の様子（タブの並び。前の版の設定には無い）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Session>,
    /// 今のタブの位置（ほかのタブの間の。0 は先頭）
    #[serde(skip_serializing_if = "is_zero")]
    pub at: usize,
    /// 文書の保存先（Ctrl+S の書き先。タブの名前）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_path: Option<String>,
    /// 保存先の無い組合せを作った元のファイル（.zmx。タブの名前）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_from: Option<String>,
    /// 最後に保存した・開いた組合せ（戻した文書の変更の印。今の組合せと同じなら印なし）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<Combo>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Default for Session {
    fn default() -> Self {
        Session {
            combo: Combo::default(),
            layout: None,
            params: Vec::new(),
            view_plane: ViewPlane::Yz,
            // 既定は折りたたみ表示で全部開く（曲率半径・硝材がすぐ見える）
            ld_tree: true,
            ld_detail: false,
            ld_by_surface: false,
            panels: Value::Null,
            others: Vec::new(),
            at: 0,
            doc_path: None,
            doc_from: None,
            saved: None,
        }
    }
}

impl Session {
    /// 読んだ組合せの相対パスを、設定のフォルダから戻す（ポータブル・--settings のとき）
    fn resolve_paths(&mut self) {
        if let Some(b) = crate::portable::base() {
            self.map_combo_paths(&|p: &str| crate::portable::from_stored(p, b));
        }
    }

    /// 組合せのパスを書き換える（ほかのタブの文書も）
    fn map_combo_paths(&mut self, f: &dyn Fn(&str) -> String) {
        self.combo.map_paths(&|p: &str| f(p));
        if let Some(c) = &mut self.saved {
            c.map_paths(&|p: &str| f(p));
        }
        for p in [&mut self.doc_path, &mut self.doc_from]
            .into_iter()
            .flatten()
        {
            *p = f(p);
        }
        for o in &mut self.others {
            o.map_combo_paths(f);
        }
    }
}

/// 保存先での [`Session`] の鍵（好みは eframe::APP_KEY）
const SESSION_KEY: &str = "lensbench_session";

#[derive(Default)]
struct Status {
    text: String,
    error: bool,
}

impl Core {
    /// 注意を下の行の履歴（直近 20 件）に足す（系を読んだときの注意。下の行には出さない）
    fn note_history(&mut self, notes: Vec<String>) {
        self.status_log
            .extend(notes.into_iter().map(|t| (t, false, None)));
        let n = self.status_log.len();
        if n > 20 {
            self.status_log.drain(..n - 20);
        }
    }

    /// 下の行に知らせを出す（利用者の操作の結果）
    fn info(&mut self, text: impl Into<String>) {
        self.d.status = Status {
            text: text.into(),
            error: false,
        };
    }

    /// 下の行に誤りを出す
    fn fail(&mut self, text: impl Into<String>) {
        self.fails += 1;
        self.d.status = Status {
            text: lensbench_core::i18n::tr(&text.into()), // 計算側の英語の文を訳す
            error: true,
        };
    }
}

/// 結果の JSON の表示で見せる長さ（字数。これより長い分は切る）
const JSON_VIEW_MAX: usize = 200_000;

/// serve の要求の名前を画面の言葉に（状態の行）
fn method_label(m: &str) -> String {
    let ja = match m {
        "load" => "Load",
        "reload" => "Reload",
        "edit" => "Edit",
        "set" => "Value change",
        "analyze" => "Analysis",
        "save" => "Save",
        "write" => "Export",
        "layout" | "layout_export" => "Layout",
        "optimize" => "Optimize",
        "tolerance" => "Tolerance",
        "swap" => "Swap",
        "zoom" => "Zoom",
        "surface" => "Lens Data",
        "history" => "Revert",
        _ => return m.to_string(),
    };
    tr(ja).to_string()
}

/// カタログに無いガラスで開けなかった系
#[derive(Default, Clone)]
struct MissingGlass {
    /// 開こうとしたファイル
    file: PathBuf,
    /// 見つからなかったガラスの名前
    names: Vec<String>,
    /// モデルガラスで代用した写し（読み直しで次の無いガラスも代用する）
    model: Option<PathBuf>,
    /// 代用を続けた回数（止まらないときの上限）
    tries: usize,
}

/// パネルの外の状態（パネルの中から触る）
struct Core {
    /// パネルの状態
    p: Panels,
    s: Settings,
    /// ファイルメニューの「見本」（Web 版の同梱の系）
    samples: Vec<String>,
    /// カタログのフォルダの様子（AGF の名前・見つからないフォルダ）
    folders: folders::Folders,
    /// カタログの玉の断面を頼んだ行
    preview_req: Option<usize>,
    browser: Browser,
    folders_open: bool,
    help_open: bool,
    save_layout_open: bool,
    /// Web 版: 今描いている別の窓のパネル（確かめをその窓に出す）
    drawing_in: Option<u64>,
    layout_name: String,
    /// レイアウトの光線・書き出しの設定の欄を次の描画で開く（通し確認）
    rays_open: bool,
    font: Option<String>,
    next_id: u64,
    /// パネルの中から頼まれた操作（パネルを描いた後に当てる）
    msgs: Vec<msg::Msg>,
    /// 操作の記録（記録中だけ）
    rec: Option<record::Recording>,
    /// 流し直している記録（[`record::Replaying`]）
    replay: Option<record::Replaying>,
    /// 誤りを出した数（流し直しで当たらなかった操作を見つける）
    fails: u64,
    /// まだ当てていない外への作用（計算の要求など）
    fx: msg::Fx,
    /// レンズデータの硝材の候補（ガラスカタログを読んだときに作る）
    ld_glasses: std::sync::Arc<Vec<lens_data::GlassChoice>>,
    /// 閉じる前に「保存しますか」を聞いている
    close_ask: bool,
    /// 図を画像にする（パネル、写すか、解析の名前）。画面の写しが届いたら切り出す
    shot: Option<(u64, bool, String)>,
    /// 印刷する図（パネル、解析の名前、見出し）。画面の写しが届いたら切り出して印刷のページを開く
    print_shot: Option<(u64, String, crate::print::PrintDoc)>,
    /// 名前を付けて保存する解析の窓の設定と、打っている名前（☰ の「設定に名前を付けて保存…」の窓）
    preset_save: Option<(AnaCfg, String)>,
    /// 解析パネルの図の矩形
    fig_rects: HashMap<u64, egui::Rect>,
    /// 状態の行の履歴（文、誤りか、誤りの案内）と、その窓を開いているか
    status_log: Vec<(String, bool, Option<String>)>,
    status_log_open: bool,
    /// 未保存の確認の後に閉じる（もう聞かない）
    close_ok: bool,
    /// 保存が終わったら閉じる
    close_pending: bool,
    /// 未完のカタログ品を、行を選んだら裏で補う
    auto_fill: crate::fill::AutoFill,
    saves: save_as::Saves,
    /// 今の文書（開いている系とその結果・組合せ・元に戻す段・パネルの状態）。パネルはこれを描く
    d: Doc,
    /// 今でない文書（今の文書と入れ替えて切り替える。並びは順不同、タブの並びは `order`）
    others: Vec<Doc>,
    /// タブの並び（文書の番号）
    order: Vec<u64>,
    /// 比べる相手の文書から届いた、ほかの文書のパネルの結果（持ち主の文書・パネル・返事）
    cmp_box: Vec<(u64, u64, Done)>,
    /// 次に作る文書の番号（作業フォルダの名前）
    next_doc: u64,
    /// 計算が終わったときに画面を描き直す口（文書を足すときの順番待ちに渡す）
    repaint: egui::Context,
    /// 次のフレームの始めに当てるタブの操作（[`App::doc_frame_start`]）
    doc_req: Option<doc::DocAct>,
    /// 次に選ぶ系のファイルは今のタブに開く（今の文書を置き換える）
    open_here: bool,
    /// 閉じる前に「保存しますか」を聞いている文書と、保存してから閉じるのを待っている文書
    closing_doc: Option<u64>,
    closing_pending: Option<u64>,
    /// 作業フォルダの根（プロセスごと。閉じるときに消す）
    _work: doc_loc::WorkDir,
}

pub(crate) struct App {
    c: Core,
    palette: Palette,
    /// 別の窓を開いたときの大きさ・位置（毎フレーム同じ値を渡す。今の値を渡し直すと、DPI の違うモニターへ
    /// 移したときに大きさの変換が往復して窓が暴れる）
    win_init: HashMap<u64, ([f32; 2], Option<[f32; 2]>)>,
    /// 引きずっているタブと、最後のポインターの位置（本体の窓の座標）
    dragging_tab: Option<(u64, egui::Pos2)>,
    /// 画面の通し確認（--tour）
    tour: Option<Tour>,
    /// 速さの計測（--perf）
    perf: Option<perf_probe::Probe>,
    /// 窓に送った OS のタイトルバーの有無（設定と違えば送り直す）
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    decorations: Option<bool>,
    /// Web 版: 別の窓に出したパネル（元のタブ）
    #[cfg(target_arch = "wasm32")]
    tabs: Option<crate::web_tabs::Tabs>,
    /// serve --gui の窓: serve の文書の表を追う
    #[cfg(not(target_arch = "wasm32"))]
    served: Option<serve_gui::Served>,
    /// Web 版: このタブが別の窓に出したパネルなら、元のタブから写しを受けて自分で描く口
    #[cfg(target_arch = "wasm32")]
    calc: Option<crate::web_tabs::Calc>,
    /// Web 版（解析のパネルの別の窓）: 今の系は平たい系ファイルで受けた（読めなくても送り直しを頼まない）
    #[cfg(target_arch = "wasm32")]
    calc_flat: bool,
}

/// 窓のアイコン（assets/icon.png、元は icon.svg: 両凸レンズで平行光が 1 点に集まる）
pub(crate) fn icon() -> std::sync::Arc<egui::IconData> {
    // 別の窓は毎フレーム作るので、PNG の復号は 1 回だけ
    static ICON: std::sync::OnceLock<std::sync::Arc<egui::IconData>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        // ブラウザ（wasm）ではタブのアイコンは index.html が決める
        #[cfg(target_arch = "wasm32")]
        let d = egui::IconData::default();
        #[cfg(not(target_arch = "wasm32"))]
        let d = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
            .unwrap_or_default();
        std::sync::Arc::new(d)
    })
    .clone()
}

/// 上の帯のロゴ（アイコンと同じ図柄を線で描く）
fn logo(ui: &mut Ui, size: f32, accent: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = ui.painter();
    // アイコンの 256 の座標を size に
    let at = |x: f32, y: f32| r.min + egui::vec2(x, y) * (size / 256.0);
    let w = (size / 256.0 * 14.0).max(1.4);
    let ray = Stroke::new(w, Color32::from_rgb(0xFF, 0xB5, 0x47));
    p.line_segment(
        [at(20.0, 128.0), at(226.0, 128.0)],
        Stroke::new(w, Color32::from_rgb(0xFF, 0xE0, 0x8A)),
    );
    for y in [70.0, 186.0] {
        p.line(vec![at(20.0, y), at(104.0, y), at(226.0, 128.0)], ray);
    }
    // レンズ: 2 本の円弧の近似
    let lens: Vec<egui::Pos2> = (0..=24)
        .map(|i| {
            let t = i as f32 / 24.0;
            let y = 36.0 + 184.0 * t;
            let b = 1.0 - (2.0 * t - 1.0).powi(2);
            at(104.0 + 40.0 * b, y)
        })
        .chain((0..=24).map(|i| {
            let t = 1.0 - i as f32 / 24.0;
            let y = 36.0 + 184.0 * t;
            let b = 1.0 - (2.0 * t - 1.0).powi(2);
            at(104.0 - 40.0 * b, y)
        }))
        .collect();
    p.add(egui::Shape::convex_polygon(
        lens,
        accent.gamma_multiply(0.85),
        Stroke::new(w * 0.5, accent),
    ));
    p.circle_filled(at(226.0, 128.0), size / 256.0 * 20.0, Color32::WHITE);
}

fn dirs(v: &[String]) -> Value {
    json!(v)
}

impl Core {
    /// 最適化・公差・差し替えのパネルの設定（変数・項・公差の表。serve の optimize・tolerance・swap と同じ形）。
    /// 空のパネルは入れない
    fn panels_value(&self) -> Value {
        let mut v = serde_json::Map::new();
        if self.d.p.opt.vars.iter().any(|x| !x.name.trim().is_empty())
            || !self.d.p.opt.terms.is_empty()
        {
            if let Ok(p) = self.d.p.opt.params() {
                v.insert("optimize".into(), p);
            }
        }
        if let Ok(p) = self.d.p.tol.spec() {
            if p != crate::tol_panel::TolPanel::default()
                .spec()
                .unwrap_or(Value::Null)
            {
                v.insert("tolerance".into(), p);
            }
        }
        if let Ok(p) = self.d.p.swap.spec() {
            if p != crate::swap_panel::SwapPanel::default()
                .spec()
                .unwrap_or(Value::Null)
            {
                v.insert("swap".into(), p);
            }
        }
        if let Some(p) = self.d.p.zoom.saved() {
            v.insert("zoom".into(), p);
        }
        if v.is_empty() {
            Value::Null
        } else {
            Value::Object(v)
        }
    }

    /// [`Core::panels_value`] をパネルに戻す（読めない項目は飛ばす）
    fn set_panels(&mut self, v: &Value) {
        if let Some(p) = v.get("optimize") {
            let _ = self.d.p.opt.set_params(p);
        }
        if let Some(p) = v.get("tolerance") {
            let _ = self.d.p.tol.set_spec(p);
        }
        if let Some(p) = v.get("swap") {
            let _ = self.d.p.swap.set_spec(p);
        }
        if let Some(p) = v.get("zoom") {
            self.d.p.zoom.restore(p);
        }
    }

    /// 保存していない変更がある（組合せが最後に保存・開いたものと違う）
    fn dirty(&self) -> bool {
        self.d.dirty()
    }

    /// 最近のファイルの先頭に足す。Web 版の保存先（`/downloads/`、ダウンロードにして置き場から消える）は
    /// 開き直せないので足さない
    fn push_recent(&mut self, file: &str) {
        if file.starts_with("/downloads/") {
            return;
        }
        self.s.recent.retain(|x| x != file);
        self.s.recent.insert(0, file.to_string());
        self.s.recent.truncate(10);
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// 読み直す（組合せから作り直す）
    fn reload(&mut self) {
        if let Some(f) = self.d.loc.file.clone() {
            self.open(&f);
        }
    }

    fn refresh_catalog(&mut self) {
        self.folders.stale();
        // 系の解析の順番を待たない（下書きの worker で読む）
        let paths = |v: &[String]| v.iter().map(std::path::PathBuf::from).collect::<Vec<_>>();
        let glass_dirs = paths(&self.s.glass_dirs);
        self.draft_call(
            Tag::Glasses,
            Call::Glasses(lensbench_engine::BrowseReq {
                glass_dirs: glass_dirs.clone(),
                lens_catalogs: Vec::new(),
            }),
        );
        self.draft_call(
            Tag::Lenses,
            Call::Lenses(lensbench_engine::BrowseReq {
                glass_dirs,
                lens_catalogs: paths(&self.s.lens_catalogs()),
            }),
        );
        self.browser.loaded = true;
        self.browser.glasses_pending = true;
        self.browser.lenses_pending = true;
    }

    /// serve の layout の params（重ねる構成・見る面と光線の設定）
    fn layout_params(&self) -> LayoutReq {
        let mut r = self.d.overlay.req_in(self.d.ses.view_plane);
        self.s
            .rays
            .apply(&mut r, self.n_fields(), self.waves_um().len());
        r
    }

    fn n_fields(&self) -> usize {
        self.d
            .sys
            .summary
            .as_ref()
            .and_then(|s| s["fields"].as_array().map(Vec::len))
            .unwrap_or(0)
    }

    /// パラメータの名前の欄の補完・階層選択の候補（面・玉・群・波長の数）
    /// 変数名の補完の候補を作る系の面・玉・群（6 つのパネルが毎フレーム呼ぶので rev ごとに 1 回だけ作る）
    fn param_sys(&self) -> std::rc::Rc<crate::param_pick::Sys> {
        if let Some((r, s)) = &*self.d.param_sys_cache.borrow() {
            if *r == self.d.rev {
                return s.clone();
            }
        }
        let s = std::rc::Rc::new(self.build_param_sys());
        *self.d.param_sys_cache.borrow_mut() = Some((self.d.rev, s.clone()));
        s
    }

    fn build_param_sys(&self) -> crate::param_pick::Sys {
        crate::param_pick::Sys {
            surfs: self
                .d
                .sys
                .ld_rows
                .iter()
                .map(|r| {
                    (
                        r.typ.clone(),
                        r.comment.clone(),
                        r.material.eq_ignore_ascii_case("MIRROR"),
                    )
                })
                .collect(),
            units: self.d.sys.ld_units.iter().map(|u| u.name.clone()).collect(),
            waves: self.waves_um().len(),
        }
    }

    fn waves_um(&self) -> Vec<f64> {
        // 配列を複製せずに読む
        self.d
            .sys
            .summary
            .as_ref()
            .and_then(|s| s["wavelengths_um"].as_array())
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default()
    }

    fn primary(&self) -> usize {
        self.d
            .sys
            .summary
            .as_ref()
            .and_then(|s| s["primary"].as_u64())
            .unwrap_or(1) as usize
    }

    /// 主波長の回折の遮断周波数 [cycles/mm]（作動 F 値から）
    fn cutoff(&self) -> Option<f64> {
        let f = self.info_num("wfno")?;
        let um = *self.waves_um().get(self.primary().saturating_sub(1))?;
        (f > 0.0 && um > 0.0).then(|| 1.0 / (um * 1e-3 * f))
    }

    /// 解析の params（cmd・視野・波長と、追加の引数の JSON。図に要る引数も足す）
    fn analysis_params(cfg: &AnaCfg, cutoff: Option<f64>) -> Result<Value, String> {
        let mut m = Map::new();
        m.insert("cmd".into(), json!(cfg.cmd));
        if layout::takes_sel(&cfg.cmd) {
            if cfg.field > 0 {
                m.insert("field".into(), json!(cfg.field));
            }
            if cfg.wave > 0 {
                m.insert("wave".into(), json!(cfg.wave));
            }
        }
        // 引数の欄（視野・波長は上の選択）と、拡張の解析の設定のオブジェクトの欄
        let specs = argform::analysis_specs(&cfg.cmd);
        let mut args = cfg.args.clone();
        if layout::takes_sel(&cfg.cmd) {
            args.remove("field");
            args.remove("wave");
        }
        // 周波数を書いたら上限・分割数は使わない（CLI では一緒に使えない）
        if args.contains_key("freqs") {
            args.remove("max_freq");
            args.remove("freq_steps");
        }
        m.extend(argform::to_map(&specs, &args)?);
        if let Some(o) = crate::ext::get(&cfg.cmd).and_then(|a| a.object) {
            if !cfg.sensor.is_empty() {
                let specs =
                    argform::object_specs(&o, o.chosen_plugin(&cfg.cmd, &cfg.args).as_deref());
                let sm = argform::to_map(&specs, &cfg.sensor)?;
                if !sm.is_empty() {
                    m.remove(o.arg);
                    m.insert(o.arg.into(), argform::nest(&sm));
                }
            }
        }
        let t = cfg.extra.trim();
        if !t.is_empty() {
            if !t.starts_with('{') {
                return Err(tr(
                    "Extra arguments must be a JSON object (e.g. {\"freqs\": [10, 20]})",
                )
                .into());
            }
            let v: Value =
                serde_json::from_str(t).map_err(|e| trf("Extra arguments: {}", &[&e]))?;
            if let Value::Object(o) = v {
                m.extend(o);
            }
        }
        figures::figure_params(&cfg.cmd, &mut m, cutoff, cfg.view == View::Figure);
        // 比べる相手のあるスポット図は図の記述で重ねる（点が要る）
        if cfg.cmd == "spot" && cfg.view == View::Figure && cfg.compare.is_some() {
            m.entry("points").or_insert(Value::Bool(true));
        }
        Ok(Value::Object(m))
    }

    /// 解析パネルを計算する（スポットの図なら光線も追跡する）
    fn run(&mut self, id: u64, cfg: &AnaCfg) {
        self.run_with(id, cfg, false);
    }

    /// 解析パネルを計算する。coarse なら操作中の下書きとして格子を粗くする（[`timing::coarse_args`]）
    fn run_with(&mut self, id: u64, cfg: &AnaCfg, coarse: bool) {
        if self.d.sys.summary.is_none() {
            return;
        }
        match Self::analysis_params(cfg, self.cutoff()) {
            Ok(mut p) => {
                let mut args = p.as_object_mut().map(std::mem::take).unwrap_or_default();
                let coarse = coarse
                    && timing::coarse_args(&cfg.cmd, &args, self.full_result(id)).is_some_and(
                        |a| {
                            args = a;
                            true
                        },
                    );
                let mut r = AnalyzeReq::new(cfg.cmd.clone(), args);
                r.args.remove("cmd");
                self.call(Tag::Analyze(id), Call::Analyze(Box::new(r)));
                // 下の行は操作の結果だけ。計算中は要求の数を横に出す
                self.ana_sent(id, coarse);
            }
            Err(e) => {
                self.d.results.entry(id).or_default().error = Some(e.clone());
                self.fail(e);
                return;
            }
        }
        if cfg.cmd == "spot" && cfg.view == View::Figure {
            let (px, py) = plots::pupil_grid(8);
            let fields: Vec<usize> = if cfg.field > 0 {
                vec![cfg.field]
            } else {
                (1..=self.n_fields()).collect()
            };
            let nw = self.waves_um().len();
            let waves: Vec<usize> = if cfg.wave > 0 {
                vec![cfg.wave]
            } else {
                (1..=nw).collect()
            };
            let mut calls = Vec::new();
            for &f in &fields {
                for &w in &waves {
                    calls.push(Call::Trace(Box::new(TraceReq {
                        px: Some(px.clone()),
                        py: Some(py.clone()),
                        field: Some(f),
                        wave: Some(w),
                        ..Default::default()
                    })));
                }
            }
            self.call_each(Tag::Rays(id), calls);
        }
    }

    /// 見るパラメータの値を 1 つの要求でまとめて読む（途中の誤りで止まれば残りは take が 1 つずつ頼み直す）
    fn read_params(&mut self) {
        let calls = self
            .d
            .ses
            .params
            .iter()
            .map(|p| Call::Get(GetReq::One(p.clone())))
            .collect();
        self.call_each(Tag::Gets, calls);
    }

    /// 組合せのプロジェクトを一時フォルダに書いて開く
    fn build_combo(&mut self, project: Value) {
        let dir = self.d.work.clone();
        let name: String = self
            .d
            .doc
            .combo
            .name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let path = dir.join(format!(
            "{}.json",
            if name.is_empty() {
                "combo".into()
            } else {
                name
            }
        ));
        // 失敗しても同じ組合せを毎フレーム書き直さない
        self.d.loc.built_combo = Snap::new(Some(self.d.doc.combo.clone()));
        // 作業フォルダはメモリ（work_fs）: 書きかけを読まれることも、読み中で置き換えられないことも無い
        let res = crate::work_fs::with(|| {
            lensbench_core::vfs::create_dir_all(&dir).and_then(|_| {
                lensbench_core::vfs::write(
                    &path,
                    serde_json::to_string_pretty(&project).unwrap_or_default(),
                )
            })
        });
        match res {
            Ok(()) => {
                self.d.loc.remember(&project, &self.d.doc.combo);
                self.d.loc.built = Some(project);
                self.d.loc.combo_path = Some(path.clone());
                // 図は下書きで先に。系の読み込みは、前の読み込みが終わってから最新のファイルを読む
                self.draft_call(
                    Tag::Preview,
                    Call::Preview {
                        load: Box::new(self.load_req(&path)),
                        layout: Box::new(self.layout_params()),
                    },
                );
                if self.busy_core() {
                    self.d.load_stale = true;
                } else {
                    self.drop_queued();
                    self.open(&path);
                }
            }
            Err(e) => self.fail(format!("{}: {e}", path.display())),
        }
    }

    /// 保存（Ctrl+S）・名前を付けて保存（Ctrl+Shift+S）。組合せをプロジェクトの .json に書く。書き先は開いた・
    /// 前に保存した .json（.zmx から開いた組合せ・as_new は書き先を選ぶ。Web 版は Drive・OneDrive のファイルだけ書き戻す）
    fn save(&mut self, as_new: bool) {
        if self.d.loc.file.is_none() && self.d.doc.view().is_empty() {
            return;
        }
        let keep = (!as_new)
            .then(|| self.d.loc.doc_path.clone())
            .flatten()
            .filter(|p| crate::files::writes_back(p));
        let path = match keep {
            Some(p) => p,
            None => {
                let name = (self.d.loc.doc_path.as_ref())
                    .or(self.d.loc.shown())
                    .and_then(|f| f.file_stem())
                    .map(|x| x.to_string_lossy().into_owned())
                    .filter(|x| !x.is_empty())
                    .or_else(|| {
                        let n = self.d.doc.combo.name.trim();
                        (!n.is_empty()).then(|| n.to_string())
                    })
                    .unwrap_or_else(|| "project".into());
                let d = crate::files::FileDialog::new()
                    .add_filter(tr("Project"), &["json"])
                    .set_file_name(format!("{name}.json"));
                self.save_as(d, move |c, p| c.save_to(p));
                return;
            }
        };
        self.save_to(path);
    }

    /// レイアウトを書き出す（形式は拡張子 `ext`。None なら見る面から）。今の見る面・重ねた構成で。2D は断面、3D は立体
    fn export_layout(&mut self, ext: Option<&str>) {
        let base = self
            .d
            .loc
            .file
            .as_ref()
            .and_then(|f| f.file_stem())
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_else(|| "layout".into());
        let ext = ext.unwrap_or(if self.d.ses.view_plane == ViewPlane::D3 {
            "step"
        } else {
            "svg"
        });
        let d = crate::files::FileDialog::new()
            .add_filter(tr("2D drawing"), &["svg", "png", "dxf"])
            .add_filter(
                tr("3D solids"),
                &["step", "stp", "glb", "gltf", "obj", "stl"],
            )
            .set_file_name(format!("{base}.{ext}"));
        self.save_as(d, |c, p| {
            let mut layout = c.d.overlay.req_in(c.d.ses.view_plane);
            c.s.rays
                .apply(&mut layout, c.n_fields(), c.waves_um().len());
            let r = c.s.rays.export_req(layout, p.display().to_string());
            c.call(Tag::LayoutExport, Call::LayoutExport(Box::new(r)));
        });
    }

    /// 値の変更を送る（計算中なら終わってからまとめて）
    /// 値の変更を送る。解析でない要求（読み込み・前の値の変更）を待っている間だけ待つ。解析が回っている間は
    /// 送れば中断する（Set は系を変える）が、動かし続けると解析が 1 つも出ないので 250 ms に 1 回まで
    fn flush_set(&mut self) {
        if self.d.pending_set.is_empty() || self.busy_core() {
            return;
        }
        if self.busy_short()
            && self
                .d
                .last_set
                .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(250))
        {
            return;
        }
        let values = std::mem::take(&mut self.d.pending_set)
            .into_iter()
            .collect();
        self.call_refreshing(Tag::Set, Some(Call::Set { values }));
        self.d.last_set = Some(web_time::Instant::now());
    }

    fn info_num(&self, k: &str) -> Option<f64> {
        self.d.sys.info.as_ref().and_then(|i| i[k].as_f64())
    }

    // ---- パネル ----
    fn pane_ui(&mut self, ui: &mut Ui, pane: &mut Pane) {
        let id = pane.id;
        match &mut pane.kind {
            Kind::System => self.system_ui(ui),
            Kind::Catalog => self.catalog_ui(ui),
            Kind::Layout => self.layout_ui(ui, id),
            Kind::LensData => self.lens_data_ui(ui),
            Kind::MultiConfig => self.config_ui(ui),
            Kind::Optimize => self.optimize_ui(ui),
            Kind::Swap => self.swap_ui(ui),
            Kind::Tolerance => self.tolerance_ui(ui),
            Kind::Zoom => self.zoom_ui(ui),
            Kind::History => self.history_ui(ui),
            Kind::Scripts => self.scripts_ui(ui, id),
            Kind::SysSettings => self.sysset_ui(ui),
            Kind::Analysis(cfg) => self.analysis_ui(ui, id, cfg),
        }
    }

    /// レイアウト図を描き直す（重ねる構成を変えたとき）。組合せの系は下書きで
    fn request_layout(&mut self) {
        match &self.d.loc.combo_path {
            Some(path) => {
                let load = Box::new(self.load_req(path));
                let layout = Box::new(self.layout_params());
                self.draft_call(Tag::Preview, Call::Preview { load, layout });
            }
            _ => self.call(Tag::Layout, Call::Layout(Box::new(self.layout_params()))),
        }
    }

    /// 系を読んだ（開いた・読み直した・それを戻した）後: ファイル名・概要を置き、面の表・解析を読み直す
    fn on_loaded(&mut self, v: Value) {
        let new_file = v["file"].as_str().map(PathBuf::from);
        if new_file != self.d.loc.file {
            // 別の系: 前との差は出さない
            for r in self.d.results.values_mut() {
                r.value = None;
                r.prev = None;
                r.typed = None;
                r.prev_typed = None;
            }
        }
        // 別の系なら階層・選択も戻す（組合せの作り直しは同じ系）
        if new_file != self.d.loc.file {
            self.d.p.ld.reset();
        }
        self.d.loc.file = new_file;
        self.d.sys.elem_blocks = crate::combo::block_spans(&v);
        self.d.sys.elem_back = crate::combo::block_back_spans(&v);
        self.d.sys.summary = Some(v);
        self.d.sys.info = None;
        self.refresh();
        self.read_params();
        // 組合せの図は下書きで作る（ここで作ると、動かしている途中の古い図に戻ることがある）。組合せの無い系（Web 版の
        // 解析のパネルの別の窓が受けた写し）だけここで
        if self.d.loc.combo_path.is_none() {
            self.call(Tag::Layout, Call::Layout(Box::new(self.layout_params())));
        }
        self.call(Tag::Configs, Call::Configs);
        self.d.rerun = Some(false);
    }

    /// 組合せのレイアウト図と要素の操作（id はパネル。図を画像でコピーするときの切り出しに使う）
    fn layout_ui(&mut self, ui: &mut Ui, id: u64) {
        let accent = theme::accent(&self.s.look);
        if self.d.loc.file.is_some() {
            let mut changed = false;
            // 狭いパネル（スマートフォンの縦）では折り返す（パネルより広い行があると図もはみ出す）
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("View plane"));
                for p in ViewPlane::ALL {
                    let r = ui.selectable_value(&mut self.d.ses.view_plane, p, p.label());
                    let r = match p {
                        ViewPlane::Unfold => r.on_hover_text(tr(
                            "Sections after mirror/BS folds laid out along the original axis (moves along the axis only)",
                        )),
                        ViewPlane::D3 => r.on_hover_text(tr(
                            "Drag to rotate, Shift- or middle-drag to pan, wheel or pinch to zoom, double-click to reset, right-click for more",
                        )),
                        _ => r,
                    };
                    changed |= r.changed();
                }
                ui.separator();
                if let Some(ext) = layout_export_menu(ui) {
                    self.export_layout(ext);
                }
                // 解析のグラフと同じコピーメニュー（図の画像と、図の元の数値）
                if let Some(d) = &self.d.layout_data {
                    if copy_menu(ui, &d.json, true) {
                        self.shot = Some((id, true, "layout".into()));
                        crate::image_util::request_screenshot(ui.ctx());
                    }
                }
            });
            changed |= self.d.overlay.ui(ui, self.d.ses.view_plane.vert());
            let (nf, nw) = (self.n_fields(), self.waves_um().len());
            let open = std::mem::take(&mut self.rays_open);
            changed |= self.s.rays.header_ui(ui, open, nf, nw);
            if changed {
                self.request_layout();
            }
        }
        let data = self.d.layout_data.as_ref();
        let paths: Vec<String> = self
            .d
            .overlay
            .items
            .iter()
            .filter(|x| x.0 == "paths")
            .map(|x| x.1.clone())
            .collect();
        // 面の表で選んだ面を図で目立たせる
        self.d.p.combo_view.hl_surf = self.d.p.ld.cur.map(|x| x.0);
        let busy = self.busy_short();
        let act = edit::stage(&mut self.d.doc.combo, &mut self.msgs, |c| {
            combo::ui(
                ui,
                c,
                data,
                &mut self.d.p.combo_view,
                &mut self.s.auto_build,
                busy,
                accent,
                &paths,
                &self.d.doc.views,
            )
        });
        if let Some(r) = self.d.p.combo_view.fig_rect {
            self.fig_rects.insert(id, r);
        }
        if let Some(a) = act {
            self.msgs.push(Msg::Combo(a));
        }
    }

    /// 組合せが変わっていて系の読み込みが空いていれば、系を作り直す。待っている解析は捨てる
    /// （作り直した後にまとめて回す）
    pub(super) fn auto_build(&mut self) {
        if self.d.load_stale && !self.busy_core() {
            self.d.load_stale = false;
            if let Some(p) = self.d.loc.combo_path.clone() {
                self.drop_queued();
                self.open(&p);
            }
        }
        if !self.s.auto_build
            || self.preview_busy()
            || self.d.doc.view().is_empty()
            || self.d.loc.built_combo.same(&self.d.doc)
            || !self.d.doc.combo.settings_problems().is_empty()
        {
            return;
        }
        self.d.combo_edit = Some(web_time::Instant::now());
        self.build_combo(self.d.doc.combo.project());
    }

    /// 像面の前の面まで、軸上の細い光線を追う
    fn request_focus(&mut self) {
        let Some(img) = self.d.layout_data.as_ref().and_then(|d| d.image_surface()) else {
            return;
        };
        if img < 2 {
            return;
        }
        // 近軸の焦点（厚さのソルブ「周辺光線の高さ 0」と同じ近軸の系）: 像面の前の面からの後側焦点距離
        let mut args = Map::new();
        args.insert("last".into(), json!(img - 1));
        self.call(
            Tag::Focus,
            Call::Analyze(Box::new(lensbench_engine::AnalyzeReq::new(
                "cardinal", args,
            ))),
        );
    }

    /// 像面の前の面から近軸の焦点までを、最後の空気にする（cardinal の結果 v）
    fn focus_from(&mut self, v: &Value) {
        match combo::paraxial_focus(v) {
            Some(t) => {
                if let Some(mut g) = self.d.doc.combo.image_gap() {
                    *g = t;
                }
                self.info(trf(
                    "Image at paraxial focus (last air {} mm)",
                    &[&fmt_num((t * 1e4).round() / 1e4)],
                ));
                if !self.s.auto_build {
                    self.build_combo(self.d.doc.combo.project());
                }
            }
            None => self.fail(tr("No paraxial focus (the system is afocal)")),
        }
    }

    fn catalog_ui(&mut self, ui: &mut Ui) {
        if !self.browser.loaded {
            self.refresh_catalog();
        }
        // ダブルクリックで足す玉は、組合せで選んでいる要素の直後へ
        self.d.doc.insert_after = self
            .d
            .p
            .combo_view
            .sel()
            .filter(|&k| k < self.d.doc.combo.len());
        self.browser.lens_hide.clone_from(&self.s.lens_hide);
        // カタログから足した玉も欄の書き換えとして当てる（足した番号・像面合わせの印は文書の外の印なのでそのまま）
        let before = self.d.doc.combo.clone();
        let act = self.browser.ui(
            ui,
            &mut self.d.doc,
            self.s.glass_dirs.len(),
            self.s.lens_dirs.len(),
        );
        edit::unstage(before, &mut self.d.doc.combo, &mut self.msgs);
        self.s.lens_hide.clone_from(&self.browser.lens_hide);
        if let Some(k) = self.d.doc.added.take() {
            self.d.p.combo_view.select(k);
        }
        self.lens_preview();
        if let Some(a) = act {
            self.msgs.push(Msg::Catalog(a));
        }
    }

    /// カタログで選んだ玉の断面を下書きで作る（選び直したら作り直す）
    fn lens_preview(&mut self) {
        let b = &self.browser;
        let Some(i) = b.lens_sel.filter(|&i| i < b.lenses.len()) else {
            return;
        };
        if b.preview.as_ref().is_some_and(|p| p.0 == i) || self.preview_req == Some(i) {
            return;
        }
        if self.preview_busy() {
            return;
        }
        let r = &b.lenses[i];
        if !r.placeable() {
            self.browser.preview = Some((i, combo::LayoutData::default()));
            return;
        }
        let project = catalog::preview_project(r);
        let path = doc_loc::work_dir().join("catalog-preview.json");
        let ok = crate::work_fs::with(|| {
            lensbench_core::vfs::create_dir_all(path.parent().unwrap_or(&path))
                .and_then(|_| lensbench_core::vfs::write(&path, project.to_string()))
        });
        if ok.is_err() {
            return;
        }
        self.preview_req = Some(i);
        let layout = LayoutReq {
            rays: Some(5),
            ..Default::default()
        };
        self.draft_call(
            Tag::LensPreview(i),
            Call::Preview {
                load: Box::new(self.load_req(&path)),
                layout: Box::new(layout),
            },
        );
    }

    fn folders_window(&mut self, ctx: &egui::Context) {
        self.ask_folders();
        let mut open = self.folders_open;
        let mut changed = false;
        egui::Window::new(tr("Catalog folders"))
            .open(&mut open)
            .default_width(520.0)
            .show(ctx, |ui| {
                changed |= dir_list(
                    ui,
                    tr("Glass catalogs (folders of .AGF files)"),
                    &mut self.s.glass_dirs,
                    &self.folders.missing,
                );
                ui.separator();
                changed |= dir_list(
                    ui,
                    tr("Lens catalogs (folders of .zmx files; the folder name is the vendor, the file name the part number)"),
                    &mut self.s.lens_dirs,
                    &self.folders.missing,
                );
                ui.separator();
                ui.label(
                    RichText::new(tr("Used when opening systems and reading catalogs. Changing them reloads the system.")).small().weak(),
                );
                ui.separator();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    crate::cad_store::cad_store_ui(ui, &mut self.s.cad_store);
                    ui.separator();
                }
                // 設定の保存先
                let at = crate::portable::location()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| tr("(not saved)").to_string());
                let kind = if crate::portable::base().is_some() {
                    tr("Settings file (portable; paths inside its folder are saved as relative)")
                } else {
                    tr("Settings file (OS location; put lensbench.portable next to the exe to make it portable)")
                };
                ui.label(RichText::new(format!("{kind}: {at}")).small().weak());
            });
        self.folders_open = open;
        if changed {
            self.refresh_catalog();
            self.reload();
        }
    }

    /// ユーザーカタログに保存する窓。保存は読み込んだ組合せの系から（解析と同じ worker）、一覧・変更は下書きの worker
    fn cat_save_window(&mut self, ctx: &egui::Context) {
        let ready = self.d.loc.file.is_some() && self.d.loc.built_combo.same(&self.d.doc);
        let req = self
            .p
            .cat_save
            .window(ctx, &self.d.doc, &self.browser.lenses, ready);
        if let Some((op, p)) = req {
            if op == CatOp::Add {
                self.call(Tag::UserCatalog(op), p);
            } else {
                self.draft_call(Tag::UserCatalog(op), p);
            }
        }
    }

    /// 未完のカタログ品を補う窓（品を足そうとしたら開く）。保存は下書きの worker
    fn fill_window(&mut self, ctx: &egui::Context) {
        if let Some(r) = self.browser.fill_req.take() {
            self.auto_fill.forget(&r.part);
            self.p.fill.start(r);
        }
        if let Some(e) = self.auto_fill.take_timing_error() {
            self.fail(e);
        }
        // 補う窓が開いている間は裏で読まない
        if !self.p.fill.open {
            let sel = self
                .browser
                .lens_sel
                .and_then(|i| self.browser.lenses.get(i))
                .cloned();
            match self.auto_fill.tick(ctx, sel.as_ref()) {
                Some(crate::fill::AutoOut::Save(p)) => {
                    self.draft_call(Tag::CatalogFill, Call::CatalogFill(p));
                }
                #[cfg(all(windows, feature = "webview"))]
                Some(crate::fill::AutoOut::Show(b)) => {
                    let (r, child, text) = *b;
                    self.p.fill.adopt(r, child, text);
                }
                None => {}
            }
        }
        if !self.p.fill.open {
            return;
        }
        if let Some(p) = self.p.fill.window(ctx) {
            self.draft_call(Tag::CatalogFill, Call::CatalogFill(Box::new(p)));
        }
    }
}

/// フォルダの並びを編集する。変えたら true
/// 組合せの系で、面の表から変えられない値の理由（開いた系は None）
/// missing は見つからないフォルダ（下書きの Worker が調べた分、[`Core::ask_folders`]）
fn dir_list(ui: &mut Ui, title: &str, dirs: &mut Vec<String>, missing: &[String]) -> bool {
    let mut changed = false;
    ui.label(RichText::new(title).strong());
    let mut remove = None;
    for (i, d) in dirs.iter().enumerate() {
        ui.horizontal(|ui| {
            if ui.button("✖").on_hover_text(tr("Remove")).clicked() {
                remove = Some(i);
            }
            ui.label(if !missing.contains(d) {
                RichText::new(d)
            } else {
                RichText::new(trf("{} (not found)", &[d])).color(theme::error(ui.visuals()))
            });
        });
    }
    if let Some(i) = remove {
        dirs.remove(i);
        changed = true;
    }
    let mut start = false;
    ui.horizontal(|ui| {
        start = ui.button(tr("➕ Add folder…")).clicked();
        // パスを打つ・貼る
        let id = egui::Id::unique(("dir-typed", title));
        let mut t: String = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
        let r = ui.add(
            egui::TextEdit::singleline(&mut t)
                .hint_text(tr("Or paste a path and press Enter"))
                .desired_width(260.0),
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if enter && !t.trim().is_empty() {
            let p = t.trim().trim_matches('"').to_string();
            if !dirs.contains(&p) {
                dirs.push(p);
                changed = true;
            }
            t.clear();
        }
        ui.data_mut(|d| d.insert_temp(id, t));
    });
    {
        if let Some(p) = crate::files::open_folder(&format!("folder-{title}"), start, || {
            crate::files::FileDialog::new()
        }) {
            let p = p.display().to_string();
            if !dirs.contains(&p) {
                dirs.push(p);
                changed = true;
            }
        }
    }
    changed
}

/// egui_dock にパネルの中身を描かせる
struct Viewer<'a> {
    c: &'a mut Core,
    to_window: Vec<u64>,
    added: Vec<(SurfaceIndex, NodeIndex, Kind)>,
    /// このフレームでタブを引きずり始めたパネル
    dragging: Option<u64>,
}

impl TabViewer for Viewer<'_> {
    type Tab = Pane;

    fn on_tab_button(&mut self, tab: &mut Pane, response: &egui::Response) {
        // 引きずり始めると egui_dock が別の応答に差し替えるので、押した所で覚える
        if response.is_pointer_button_down_on() {
            self.dragging = Some(tab.id);
        }
    }

    fn title(&mut self, tab: &mut Pane) -> egui::WidgetText {
        tab.title().into()
    }

    fn id(&mut self, tab: &mut Pane) -> egui::Id {
        egui::Id::unique(("pane", tab.id))
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Pane) {
        self.c.pane_ui(ui, tab);
    }

    fn context_menu(&mut self, ui: &mut Ui, tab: &mut Pane, path: egui_dock::NodePath) {
        let label = menus::detach_label(cfg!(target_arch = "wasm32"));
        if ui.button(label).clicked() {
            self.to_window.push(tab.id);
            ui.close();
        }
        // 解析の窓は同じ設定の窓をもう 1 つ（同じ所のタブに）
        if let Kind::Analysis(a) = &tab.kind {
            if ui.button(tr("Clone window")).clicked() {
                self.added
                    .push((path.surface, path.node, Kind::Analysis(a.clone())));
                ui.close();
            }
        }
    }

    fn on_close(&mut self, tab: &mut Pane) -> egui_dock::tab_viewer::OnCloseResponse {
        self.c.d.results.remove(&tab.id);
        egui_dock::tab_viewer::OnCloseResponse::Close
    }

    fn add_popup(&mut self, ui: &mut Ui, path: egui_dock::NodePath) {
        ui.set_min_width(160.0);
        if let Some(k) = menus::add_list(ui) {
            self.added.push((path.surface, path.node, k));
        }
    }

    /// どのパネルも窓に入らなければ縦に送る（残りの高さを使う図・表は入る間は送りが出ない）
    fn scroll_bars(&self, _tab: &Pane) -> [bool; 2] {
        [false, true]
    }
}

/// 版（git のハッシュ付き。+ は手元で変えた所あり）
fn version() -> String {
    let h = env!("LENSBENCH_GIT_HASH");
    if h.is_empty() {
        format!("lensbench {}", lensbench_core::VERSION)
    } else {
        format!("lensbench {} ({h})", lensbench_core::VERSION)
    }
}

/// 足せるパネル
fn add_kinds() -> Vec<Kind> {
    let mut v: Vec<Kind> = layout::TOOLS.iter().map(|t| t.kind.clone()).collect();
    v.extend(
        layout::analyses()
            .iter()
            .map(|a| Kind::Analysis(AnaCfg::new(a.0))),
    );
    v
}

impl App {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>, args: Args) -> App {
        let font = crate::fonts::install(&cc.egui_ctx);
        crate::files::set_ctx(&cc.egui_ctx);
        #[cfg(not(target_arch = "wasm32"))]
        crate::files::set_owner(cc);
        let (s, ses) = load_settings(cc, &args);
        i18n::set(s.lang);
        crate::fonts::follow_lang(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, &s.look);
        crate::widgets::a11y::install(&cc.egui_ctx);
        s.cad_store.apply();
        // 計算の場は入口で決める（1 つ目の文書は serve --gui と同じプロセスで共通の場）
        let c = Core::new(
            &args,
            s,
            ses,
            (lensbench_engine::global(), &cc.egui_ctx),
            font,
        );
        let mut app = App {
            c,
            #[cfg(not(target_arch = "wasm32"))]
            served: None,
            palette: Palette::default(),
            win_init: HashMap::new(),
            dragging_tab: None,
            tour: None,
            perf: args.perf.clone().map(|f| perf_probe::Probe::new(f, cc)),
            decorations: None,
            #[cfg(target_arch = "wasm32")]
            tabs: None,
            #[cfg(target_arch = "wasm32")]
            #[cfg(target_arch = "wasm32")]
            #[cfg(target_arch = "wasm32")]
            calc: None,
            #[cfg(target_arch = "wasm32")]
            calc_flat: false,
        };
        app.start(cc, &args);
        app
    }

    /// 作った後: 前に閉じたときのパネルの設定を戻し、通し確認・Web 版の別の窓を始め、指定のファイルを開く
    #[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
    fn start(&mut self, cc: &eframe::CreationContext<'_>, args: &Args) {
        let app = self;
        #[cfg(target_arch = "wasm32")]
        let panel = crate::web_tabs::panel_of_location();
        // 前に閉じたときの最適化・公差・差し替えの設定
        let panels = std::mem::take(&mut app.c.d.ses.panels);
        app.c.set_panels(&panels);
        // レンズデータの見せ方は表の状態が持ち、保存するときだけ写す
        app.c.d.p.ld.tree = app.c.d.ses.ld_tree;
        app.c.d.p.ld.detail = app.c.d.ses.ld_detail;
        app.c.d.p.ld.by_surface = app.c.d.ses.ld_by_surface;
        app.apply_dock_translations();
        // Web 版: 別の窓のパネルなら、元のタブから写しを受けて自分で描く
        #[cfg(target_arch = "wasm32")]
        if let Some((id, sid)) = panel {
            app.start_calc(&cc.egui_ctx, id, sid);
            return;
        }
        // Web 版: 別のタブ・窓に出していたパネルはドックに戻す（タブ・窓はクリックしないと開けない）
        #[cfg(target_arch = "wasm32")]
        if args.tour.is_none() {
            app.tabs = Some(crate::web_tabs::Tabs::new(&cc.egui_ctx));
            for w in std::mem::take(&mut app.c.d.lay.windows) {
                crate::layout::redock(&mut app.c.d.lay.dock, w.pane, w.home.as_ref());
            }
        }
        // ほかのタブの文書を開き直す（作業の保存。組合せから系を作る）
        let others = std::mem::take(&mut app.c.d.ses.others);
        let at = app.c.d.ses.at;
        app.c.restore_docs(others, at);
        #[cfg(target_arch = "wasm32")]
        if args.tour.is_none() {
            for d in &mut app.c.others {
                for w in std::mem::take(&mut d.lay.windows) {
                    crate::layout::redock(&mut d.lay.dock, w.pane, w.home.as_ref());
                }
            }
        }
        // 通し確認で系のファイルを渡さなければ、exe に埋めた例の系（ズームの例）を開く（配る版の確認）
        let tour_open = args.tour.as_ref().map(|d| {
            let _ = lensbench_core::vfs::create_dir_all(d);
            app.tour = Some(Tour::new(d.clone(), args.tour_timeout));
            crate::tour::zoom_sample(d)
        });
        let tour_open = tour_open.filter(|_| args.open.is_none());
        // Web 版: 前に開いていた、ブラウザに残したファイルがあればそれを開く（見本より先に）
        #[cfg(target_arch = "wasm32")]
        let reopen = app
            .tour
            .is_none()
            .then(|| app.c.s.recent.first().cloned())
            .flatten()
            .filter(|r| {
                crate::web_store::KEEP.iter().any(|k| r.starts_with(k))
                    && lensbench_core::vfs::is_file(r)
            })
            .map(PathBuf::from);
        #[cfg(not(target_arch = "wasm32"))]
        let reopen: Option<PathBuf> = None;
        // serve --gui の窓: 同じプロセスの serve の gui_open を受ける
        #[cfg(not(target_arch = "wasm32"))]
        if args.serve {
            App::accept_gui_open(&cc.egui_ctx, app.c.d.worker.engine());
            app.served = Some(Default::default());
            app.c.d.serve_id = Some(lensbench_engine::serve::docs::DEFAULT_DOC.into());
        }
        if let Some(p) = reopen
            .as_ref()
            .or(args.open.as_ref())
            .or(tour_open.as_ref())
        {
            // 起動で開くファイルは今のタブに（前の組合せは元に戻す段に残る。今までと同じ）
            app.c.open_here = true;
            app.c.open_doc(p);
        }
    }

    /// ドックの文言を今の言語に（すべての文書のドック）
    fn apply_dock_translations(&mut self) {
        translate_dock(&mut self.c.d.lay.dock);
        for d in &mut self.c.others {
            translate_dock(&mut d.lay.dock);
        }
    }

    fn set_layout(&mut self, mut l: Layout) {
        self.c.d.results.clear();
        self.c.unique_ids(&mut l);
        self.c.next_id = self.c.next_id.max(l.max_id());
        self.c.d.lay.dock = l.dock;
        self.c.d.lay.windows = l.windows;
        self.apply_dock_translations();
        self.c.d.rerun = Some(false);
    }

    fn layout(&self) -> Layout {
        Layout {
            dock: self.c.d.lay.dock.clone(),
            windows: self.c.d.lay.windows.clone(),
        }
    }

    /// 解析のパネル（id と設定）
    fn analyses(&self) -> Vec<(u64, AnaCfg)> {
        self.c
            .d
            .lay
            .dock
            .iter_all_tabs()
            .map(|(_, p)| p)
            .chain(
                self.c
                    .d
                    .lay
                    .windows
                    .iter()
                    .map(|w| &w.pane)
                    .filter(|p| !self.calc_window(p.id)),
            )
            .filter_map(|p| match &p.kind {
                Kind::Analysis(a) => Some((p.id, a.clone())),
                _ => None,
            })
            .collect()
    }

    fn run_all(&mut self, live_only: bool) {
        for (id, cfg) in self.analyses() {
            if !live_only || cfg.live {
                self.c.run(id, &cfg);
            }
        }
    }

    fn add_pane(&mut self, kind: Kind) -> u64 {
        let id = self.c.new_id();
        // いちばん広い葉にタブで足す（フォーカスのある小さな所に入って図が潰れない）
        let big = self
            .c
            .d
            .lay
            .dock
            .main_surface()
            .iter()
            .enumerate()
            .filter(|(_, n)| n.is_leaf())
            .filter_map(|(i, n)| n.rect().map(|r| (i, r.area())))
            .filter(|(_, a)| a.is_finite() && *a > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| NodeIndex(i));
        if let Some(n) = big {
            self.c
                .d
                .lay
                .dock
                .set_focused_node_and_surface(egui_dock::NodePath {
                    surface: SurfaceIndex::main(),
                    node: n,
                });
        }
        self.c.d.lay.dock.push_to_focused_leaf(Pane { id, kind });
        id
    }

    /// パネルを表に出して選ぶ
    fn focus(&mut self, id: u64) {
        let probe = Pane {
            id,
            kind: Kind::System,
        };
        if let Some(path) = self.c.d.lay.dock.find_tab(&probe) {
            // 見つけたばかりの所なので失敗しない
            let _ = self.c.d.lay.dock.set_active_tab(path);
            self.c
                .d
                .lay
                .dock
                .set_focused_node_and_surface(path.node_path());
        }
    }

    /// 次（前）のパネルへ
    fn cycle(&mut self, back: bool) {
        let ids: Vec<u64> = self
            .c
            .d
            .lay
            .dock
            .iter_all_tabs()
            .map(|(_, p)| p.id)
            .collect();
        if ids.is_empty() {
            return;
        }
        let cur = self
            .c
            .d
            .lay
            .dock
            .find_active_focused()
            .map(|(_, p)| p.id)
            .and_then(|id| ids.iter().position(|&x| x == id))
            .unwrap_or(0);
        let k = if back {
            (cur + ids.len() - 1) % ids.len()
        } else {
            (cur + 1) % ids.len()
        };
        self.focus(ids[k]);
    }

    /// タブを本体の窓の外まで引きずって離したら、別の窓に出す（離した所に）
    fn drag_out(&mut self, ctx: &egui::Context, started: Option<u64>) {
        let (pos, screen, inner, down) = ctx.input(|i| {
            (
                i.pointer.latest_pos(),
                i.content_rect(),
                i.viewport().inner_rect,
                i.pointer.any_down(),
            )
        });
        if let Some(id) = started {
            if self.dragging_tab.map(|t| t.0) != Some(id) {
                self.dragging_tab = pos.map(|p| (id, p));
            }
        }
        if down {
            if let (Some(t), Some(p)) = (self.dragging_tab.as_mut(), pos) {
                t.1 = p;
                if !screen.shrink(4.0).contains(p) {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                }
            }
            return;
        }
        // 引きずり終えた: 最後の位置が本体の外なら
        let Some((id, p)) = self.dragging_tab.take() else {
            return;
        };
        // 外へ出たときの位置が届かない環境もあるので、縁まで来ていれば外とみなす
        if screen.shrink(4.0).contains(p) {
            return;
        }
        let base = inner.map(|o| o.min).unwrap_or(egui::Pos2::ZERO);
        self.detach_at(id, Some([base.x + p.x - 40.0, base.y + p.y - 12.0]));
    }

    fn detach(&mut self, id: u64) {
        self.detach_at(id, None);
    }

    fn detach_at(&mut self, id: u64, pos: Option<[f32; 2]>) {
        let probe = Pane {
            id,
            kind: Kind::System,
        };
        if let Some(path) = self.c.d.lay.dock.find_tab(&probe) {
            let home = crate::layout::home_of(&self.c.d.lay.dock, path);
            if let Some(p) = self.c.d.lay.dock.remove_tab(path) {
                self.c.d.lay.windows.push(OsWin {
                    pane: p,
                    pos,
                    size: [720.0, 520.0],
                    home,
                });
            }
        }
    }

    fn save_layout_window(&mut self, ctx: &egui::Context) {
        if !self.c.save_layout_open {
            return;
        }
        let mut open = true;
        let mut done = false;
        egui::Window::new(tr("Save current workspace"))
            .open(&mut open)
            .collapsible(false)
            .show(ctx, |ui| {
                let lbl = ui.label(tr("Name (an existing name is overwritten)"));
                let r = ui
                    .text_edit_singleline(&mut self.c.layout_name)
                    .labelled_by(lbl.id);
                r.request_focus();
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                if (ui.button(tr("Save")).clicked() || enter)
                    && !self.c.layout_name.trim().is_empty()
                {
                    let name = self.c.layout_name.trim().to_string();
                    let l = self.layout();
                    if let Some(x) = self.c.s.layouts.iter_mut().find(|(n, _)| *n == name) {
                        x.1 = l;
                    } else {
                        self.c.s.layouts.push((name.clone(), l));
                    }
                    self.c.info(trf("Saved workspace \"{}\"", &[&name]));
                    done = true;
                }
            });
        if done || !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.c.save_layout_open = false;
        }
    }

    /// 本体の窓の外へ引きずって離したフロートのパネルを、その場所の別の OS の窓にする
    fn float_out(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        let outer = ctx.input(|i| i.viewport().inner_rect);
        let dragging = ctx.input(|i| i.pointer.any_down());
        let mut out = Vec::new();
        for k in 1..self.c.d.lay.dock.surfaces_count() {
            let si = egui_dock::SurfaceIndex(k);
            let Some(ws) = self.c.d.lay.dock.get_window_state(si) else {
                continue;
            };
            let r = ws.rect();
            if dragging || ws.dragged() || !r.is_finite() || screen.contains(r.center()) {
                continue;
            }
            out.push((si, r));
        }
        for (si, r) in out.into_iter().rev() {
            let Some(surface) = self.c.d.lay.dock.remove_surface(si) else {
                continue;
            };
            let egui_dock::Surface::Window(tree, _) = surface else {
                continue;
            };
            // 本体の窓の中の座標を画面の座標に
            let base = outer.map(|o| o.min).unwrap_or(egui::Pos2::ZERO);
            for (i, p) in tree.tabs().cloned().enumerate() {
                let off = 24.0 * i as f32;
                self.c.d.lay.windows.push(OsWin {
                    pane: p,
                    pos: Some([base.x + r.min.x + off, base.y + r.min.y + off]),
                    size: [r.width().max(360.0), r.height().max(280.0)],
                    home: None,
                });
            }
        }
    }

    /// 別の OS の窓に出したパネル。閉じると本体に戻す
    pub(super) fn os_windows(&mut self, ctx: &egui::Context) {
        let mut wins = std::mem::take(&mut self.c.d.lay.windows);
        let mut back = Vec::new();
        // 文書が 2 つ以上なら、窓の題に出した文書の名前
        let doc = (self.c.doc_count() > 1)
            .then(|| self.c.doc_label(self.c.d.id).map(|l| l.0))
            .flatten();
        for (k, w) in wins.iter_mut().enumerate() {
            // Web 版: 別のタブに出したパネルは描かない
            #[cfg(target_arch = "wasm32")]
            if self.tabs.as_ref().is_some_and(|t| t.is_open(w.pane.id)) {
                continue;
            }
            let vid = egui::ViewportId::from_hash_of(("lensbench-pane", w.pane.id));
            let (isize, ipos) = *self.win_init.entry(w.pane.id).or_insert((w.size, w.pos));
            let mut b = egui::ViewportBuilder::default()
                .with_title(match &doc {
                    Some(d) => format!("lensbench — {} — {d}", w.pane.title()),
                    None => format!("lensbench — {}", w.pane.title()),
                })
                .with_icon(icon())
                .with_inner_size(isize);
            if let Some(p) = ipos {
                b = b.with_position(p);
            }
            let c = &mut self.c;
            let mut ret = false;
            let title = match &doc {
                Some(d) => format!("{} — {d}", w.pane.title()),
                None => w.pane.title(),
            };
            let (pane, pos, wsize) = (&mut w.pane, &mut w.pos, &mut w.size);
            ctx.show_viewport_immediate(vid, b, |ui, class| {
                let ctx = &ui.ctx().clone();
                let mut body = |ui: &mut Ui, c: &mut Core, ret: &mut bool| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&title).strong());
                        if ui.small_button(tr("Back to main window")).clicked() {
                            *ret = true;
                        }
                    });
                    ui.separator();
                    c.pane_ui(ui, pane);
                };
                if class == egui::ViewportClass::EmbeddedWindow {
                    // 別の窓を作れない環境では、egui が本体の中の窓（egui::Window）に入れて呼ぶ
                    body(ui, c, &mut ret);
                } else {
                    egui::CentralPanel::default().show(ui, |ui| body(ui, c, &mut ret));
                    let (close, rect) =
                        ctx.input(|i| (i.viewport().close_requested(), i.viewport().outer_rect));
                    if close {
                        ret = true;
                    }
                    if let Some(r) = rect {
                        *pos = Some([r.min.x, r.min.y]);
                    }
                    if let Some(r) = ctx.input(|i| i.viewport().inner_rect) {
                        *wsize = [r.width(), r.height()];
                    }
                }
            });
            if ret {
                back.push(k);
            }
        }
        for k in back.into_iter().rev() {
            let w = wins.remove(k);
            #[cfg(target_arch = "wasm32")]
            if let Some(t) = &mut self.tabs {
                t.blocked.remove(&w.pane.id);
            }
            self.win_init.remove(&w.pane.id);
            crate::layout::redock(&mut self.c.d.lay.dock, w.pane, w.home.as_ref());
        }
        // 窓を出している間に足された窓（パネルの右クリックなど）
        wins.append(&mut self.c.d.lay.windows);
        self.c.d.lay.windows = wins;
    }

    fn pane_of(&self, f: impl Fn(&Kind) -> bool) -> Option<u64> {
        self.c
            .d
            .lay
            .dock
            .iter_all_tabs()
            .find(|(_, p)| f(&p.kind))
            .map(|(_, p)| p.id)
    }
}

impl App {
    /// 画面の写しが届いたら、頼んだ図の所を切り出して写す・PNG で保存する
    fn take_shot(&mut self, ctx: &egui::Context) {
        if self.take_print_shot(ctx) {
            return;
        }
        let app = self.c.shot.clone();
        let app = app.map(|(id, c, n)| (self.c.fig_rects.get(&id).copied(), c, n));
        let Some((r, copy, cmd, fig)) = crate::widgets::fig_nav::shot_or(ctx, app) else {
            return;
        };
        let Some(img) = crate::image_util::take_screenshot(ctx) else {
            return;
        };
        self.c.shot = None;
        crate::widgets::fig_nav::clear_shot(ctx, fig);
        let ppp = ctx.pixels_per_point();
        let Some(part) = r.and_then(|r| crate::image_util::crop_image(&img, r, ppp)) else {
            return;
        };
        if copy {
            ctx.copy_image(part);
            self.c.info(tr("Copied the figure as an image"));
            return;
        }
        let d = crate::files::FileDialog::new()
            .add_filter("PNG", &["png"])
            .set_file_name(format!("{cmd}.png"));
        self.c.save_as(d, move |c, p| {
            match crate::image_util::png_bytes(&part)
                .and_then(|b| lensbench_core::vfs::write(&p, b).map_err(|e| e.to_string()))
            {
                Ok(()) => c.info(trf("Saved to {}", &[&p.display()])),
                Err(e) => c.fail(format!("{}: {e}", p.display())),
            }
        });
    }

    /// 印刷の図の写しが届いたら切り出して印刷のページを開く。写しを使ったら true
    fn take_print_shot(&mut self, ctx: &egui::Context) -> bool {
        if self.c.print_shot.is_none() {
            return false;
        }
        let Some(img) = crate::image_util::take_screenshot(ctx) else {
            return true;
        };
        let Some((id, cmd, mut doc)) = self.c.print_shot.take() else {
            return true;
        };
        let ppp = ctx.pixels_per_point();
        match self
            .c
            .fig_rects
            .get(&id)
            .and_then(|r| crate::image_util::crop_image(&img, *r, ppp))
            .ok_or_else(|| tr("The figure is not on the screen").to_string())
            .and_then(|part| crate::image_util::png_bytes(&part))
        {
            Ok(b) => {
                doc.png = Some(b);
                self.c.finish_print(ctx, &cmd, doc);
            }
            Err(e) => self.c.fail(e),
        }
        // 同じ写しを待っていたほかの頼み（図の画像のコピーなど）は写しを頼み直す
        if self.c.shot.is_some() || crate::widgets::fig_nav::pending_shot(ctx).is_some() {
            crate::image_util::request_screenshot(ctx);
        }
        true
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let (ctx, t0) = (&ui.ctx().clone(), web_time::Instant::now());
        #[cfg(target_arch = "wasm32")]
        if self.calc.is_some() {
            self.calc_frame(ui);
            return self.flush_fx(ctx);
        }
        self.doc_frame_start(ctx);
        self.logic(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.serve_asks(ctx);
        self.c.share_glasses(ctx);
        self.handle_input(ctx);
        self.sync_window_chrome(ctx);
        self.show_panels(ui);
        self.background_docs(ctx);
        self.handle_late_input(ctx);
        self.show_dialogs(ctx);
        self.tour_frame(ctx);
        self.flush_fx(ctx);
        crate::widgets::soft_kbd::end_frame(ctx);
        timing::frame_done(ctx, t0);
        self.perf_frame(ctx, t0);
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(p) = &mut self.perf {
            p.input(raw);
        }
    }

    /// Web 版は設定（最近のファイル・並びなど）をこまめに残す。eframe の Web 版は（0.37 でも）ページを閉じるときに
    /// 保存しない（"onbeforeunload" で待つので呼ばれない）
    #[cfg(target_arch = "wasm32")]
    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(2)
    }

    #[cfg(target_arch = "wasm32")]
    fn persist_egui_memory(&self) -> bool {
        self.calc.is_none()
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.unattended() {
            return;
        }
        // 別のタブのパネルは元のタブの設定を上書きしない
        #[cfg(target_arch = "wasm32")]
        if self.calc.is_some() {
            return;
        }
        // 好み（設定）と、開いていた文書と画面の様子（Session。ほかのタブの文書も）を別の鍵に書く
        let mut ses = self.c.all_sessions();
        // ポータブル: 設定のフォルダの中のパスは相対で書く
        if let Some(b) = crate::portable::base() {
            let keep = self.c.s.paths();
            self.c.s.map_paths(|p| crate::portable::to_stored(p, b));
            eframe::set_value(storage, eframe::APP_KEY, &self.c.s);
            self.c.s.set_paths(keep);
            ses.map_combo_paths(&|p: &str| crate::portable::to_stored(p, b));
        } else {
            eframe::set_value(storage, eframe::APP_KEY, &self.c.s);
        }
        eframe::set_value(storage, SESSION_KEY, &ses);
    }
}
/// レイアウト図に重ねる構成（.zmx の多重構成・プロジェクトの状態・光束・BS の経路）
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Overlay {
    /// 選べる構成（serve の layout の鍵 cfgs・states・beams・paths と名前）と、重ねるか
    pub items: Vec<(&'static str, String, bool)>,
    /// 構成 k を k 倍ずらす量 [dz, dy] mm
    pub offset: [f64; 2],
}

impl Overlay {
    /// serve の configs の結果から。前に選んでいた名前は選んだまま
    /// 選べる構成を読み直す。選んでいたものが無くなったら true（レイアウトを頼み直す）
    pub(crate) fn update(&mut self, v: &Value) -> bool {
        let was: Vec<(&str, String)> = self
            .items
            .iter()
            .filter(|x| x.2)
            .map(|x| (x.0, x.1.clone()))
            .collect();
        let mut items = Vec::new();
        let n = v["cfgs"].as_u64().unwrap_or(1);
        if n > 1 {
            items.extend((1..=n).map(|k| ("cfgs", k.to_string())));
        }
        for key in ["states", "beams", "paths"] {
            let names: Vec<String> = v[key]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            // 状態・経路は 2 つ以上で選べる（1 つなら今の系そのもの）。光束は 1 本でも今の系と違う
            if names.len() > usize::from(key != "beams") {
                items.extend(names.into_iter().map(|x| (key, x)));
            }
        }
        self.items = items
            .into_iter()
            .map(|(k, x)| {
                let on = was.iter().any(|w| w.0 == k && w.1 == x);
                (k, x, on)
            })
            .collect();
        self.items.iter().filter(|x| x.2).count() != was.len()
    }

    /// [`Self::req`] に見る面を足したもの。ずらす量の縦は見る面の縦（xz 面なら x）
    pub(crate) fn req_in(&self, plane: ViewPlane) -> LayoutReq {
        let mut r = self.req();
        if plane == ViewPlane::Xz && !r.offset.is_empty() {
            r.offset = vec![self.offset[1], 0.0, self.offset[0]];
        }
        r.plane = plane.view();
        r.unfold = plane == ViewPlane::Unfold;
        r
    }

    /// serve の layout の要求（何も選ばなければ今の構成だけ、見る面は yz）
    pub(crate) fn req(&self) -> LayoutReq {
        let on = |key: &str| -> Option<String> {
            let v: Vec<String> = self
                .items
                .iter()
                .filter(|x| x.0 == key && x.2)
                .map(|x| {
                    if key == "cfgs" {
                        x.1.parse::<u64>().unwrap_or(1).to_string()
                    } else {
                        x.1.clone()
                    }
                })
                .collect();
            (!v.is_empty()).then(|| v.join(","))
        };
        let mut r = LayoutReq {
            cfgs: on("cfgs"),
            states: on("states"),
            beam_paths: on("paths"),
            beams: on("beams"),
            ..Default::default()
        };
        let any =
            r.cfgs.is_some() || r.states.is_some() || r.beam_paths.is_some() || r.beams.is_some();
        if any && self.offset != [0.0; 2] {
            r.offset = vec![0.0, self.offset[1], self.offset[0]];
        }
        r
    }

    /// 選ぶ欄（選べる構成が無ければ出さない）。変えたら true。vert は図の縦の軸の名前
    pub(crate) fn ui(&mut self, ui: &mut Ui, vert: &str) -> bool {
        if self.items.is_empty() {
            return false;
        }
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Overlay"));
            let mut last = "";
            for (key, name, on) in &mut self.items {
                if *key != last {
                    last = key;
                    ui.weak(match *key {
                        "cfgs" => tr("Config"),
                        "states" => tr("State"),
                        "beams" => tr("Beam"),
                        _ => tr("BS path"),
                    });
                }
                changed |= ui.checkbox(on, name.as_str()).changed();
            }
            if self.items.iter().any(|x| x.2) {
                ui.separator();
                ui.label(tr("Offset by"));
                for (i, l) in ["z", vert].into_iter().enumerate() {
                    let lbl = ui.weak(l);
                    changed |= ui
                        .add(crate::widgets::Num::new(&mut self.offset[i]).suffix(" mm"))
                        .labelled_by(lbl.id)
                        .changed();
                }
            }
        });
        changed
    }
}

#[cfg(test)]
mod overlay_tests;

/// マニュアル（ドキュメントのサイト）の場所。非公開の版などは LENSBENCH_DOCS_URL で差し替える
const DOCS_URL: &str = match option_env!("LENSBENCH_DOCS_URL") {
    Some(u) => u,
    None => "https://masa-iwm.github.io/lensbench/",
};

/// マニュアルのページの URL
fn docs_url(page: &str) -> String {
    let base = DOCS_URL.trim_end_matches('/');
    if page.is_empty() {
        format!("{base}/")
    } else {
        format!("{base}/{page}")
    }
}

#[test]
fn docs_urls() {
    assert!(docs_url("").ends_with('/'));
    assert!(docs_url("gui.html").ends_with("/gui.html"));
    assert!(!docs_url("gui.html").contains("//gui"));
}

/// 見本の組合せ（examples/combos。Web 版の「見本」に出る）
#[cfg(test)]
fn sample_combos() -> Vec<(&'static str, Combo)> {
    use crate::sysset::{ApertureKind, FieldKind, FieldPt};
    use combo::{ElemKind, Pick};
    let cat = |part: &str, air: f64, reversed: bool| {
        let mut p = Pick::new_catalog("LB", part);
        p.set_locked(true);
        p.set_reversed(reversed);
        (p, air)
    };
    let mut c1 = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.name = "C1 二枚のカタログレンズ".into();
        c0.set_lead_dia(8.0);
        c0.stop_gap = 5.0;
        c0.fields = [0.0, 2.0, 4.0].map(FieldPt::y).to_vec();
        c0
    };
    c1.set_elems_air(vec![cat("PCX-100", 3.0, false), cat("ACH-45", 30.0, true)]);
    let mut c2 = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.name = "C2 折り曲げ鏡の後の玉".into();
        c0.set_lead_dia(8.0);
        c0.stop_gap = 10.0;
        c0.fields = [0.0, 2.0, 3.0].map(FieldPt::y).to_vec();
        c0
    };
    let mut m = Pick::new(ElemKind::Mirror);
    m.set_semi(10.0);
    c2.set_elems_air(vec![(m, 20.0), cat("BCX-50", 45.0, false)]);
    let mut c3 = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.name = "C3 絞りを挟む 3 枚（有限物体）".into();
        c0.set_aperture_kind(ApertureKind::Na);
        c0.aperture.value = 0.04;
        c0.field_kind = FieldKind::ObjectHeight;
        c0.fields = [0.0, 3.0, 6.0].map(FieldPt::y).to_vec();
        c0.object_distance = Some(100.0);
        c0
    };
    let mut st = Pick::new(ElemKind::Stop);
    st.set_semi(5.0);
    c3.set_elems_air(vec![
        cat("BCX-50", 6.0, false),
        cat("BCC-32", 4.0, true),
        (st, 4.0),
        cat("MEN-75", 60.0, false),
    ]);
    vec![
        ("C1_catalog_two", c1),
        ("C2_fold_mirror", c2),
        ("C3_stop_inside", c3),
    ]
}

/// examples/combos の見本は sample_combos から作ったもの（作り直すには LENSBENCH_UPDATE_SAMPLES=1 で cargo test）
#[test]
fn sample_combos_are_up_to_date() {
    let dir = std::path::PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/combos"
    ));
    let update = std::env::var_os("LENSBENCH_UPDATE_SAMPLES").is_some();
    for (name, c) in sample_combos() {
        assert!(c.settings_problems().is_empty(), "{name}");
        let want =
            lensbench_project::schema::pretty_with_schema(&doc_file::project_file(&c), "project")
                + "\n";
        let p = dir.join(format!("{name}.json"));
        if update {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&p, &want).unwrap();
        }
        let got = std::fs::read_to_string(&p)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert_eq!(
            got, want,
            "{name}: examples/combos が古い。LENSBENCH_UPDATE_SAMPLES=1 cargo test -p lensbench-gui sample_combos で作り直す"
        );
        lensbench_project::Project::from_json(&got).unwrap();
        // 開くとブロックから同じ組合せ（ロックも）に戻る
        let v: Value = serde_json::from_str(&got).unwrap();
        let mut back = Combo::from_project(&v, &dir).unwrap();
        doc_file::apply_view(&mut back, v.get("gui"));
        for i in 0..back.elems().len() {
            back.elem_mut(i).id_mut().clear();
            back.set_air_id_at(&[i], "");
        }
        assert_eq!(back, c, "{name}");
    }
}

impl Core {
    /// 設定・開いていた文書と計算の順番待ちから作る（パネルの設定は [`App::start`] が戻す）
    fn new(
        args: &Args,
        s: Settings,
        ses: Session,
        (engine, repaint): (&Engine, &egui::Context),
        font: Option<String>,
    ) -> Core {
        let d = Doc::new(
            (engine, 0),
            repaint,
            doc_loc::work_dir(),
            ses,
            args.open.is_some(),
            Status {
                text: args.notice.as_ref().map(|n| n.text()).unwrap_or_default(),
                error: false,
            },
        );
        let next_id = d.lay.max_id();
        Core {
            _work: doc_loc::WorkDir::new(),
            d,
            others: Vec::new(),
            order: vec![0],
            cmp_box: Vec::new(),
            next_doc: 1,
            repaint: repaint.clone(),
            doc_req: None,
            open_here: false,
            closing_doc: None,
            closing_pending: None,
            s,
            samples: menus::samples(args),
            preview_req: None,
            p: Panels::default(),
            ld_glasses: Default::default(),
            close_ask: false,
            status_log: Vec::new(),
            shot: None,
            print_shot: None,
            preset_save: None,
            fig_rects: HashMap::new(),
            status_log_open: false,
            close_ok: false,
            close_pending: false,
            auto_fill: Default::default(),
            saves: Default::default(),
            browser: Browser::default(),
            folders_open: false,
            help_open: false,
            save_layout_open: false,
            drawing_in: None,
            layout_name: String::new(),
            rays_open: false,
            folders: Default::default(),
            font,
            next_id,
            msgs: Vec::new(),
            rec: None,
            replay: None,
            fails: 0,
            fx: Default::default(),
        }
    }
}

/// ドックの文言（閉じる・フロートなど）を今の言語に
fn translate_dock(d: &mut egui_dock::DockState<Pane>) {
    let mut t = egui_dock::Translations::english();
    t.tab_context_menu.close_button = tr("Close").into();
    t.tab_context_menu.eject_button = tr("Float").into();
    t.leaf.close_all_button = tr("Close window").into();
    t.leaf.minimize_button = tr("Collapse").into();
    d.translations = t;
}

/// 保存した好みと開いていた文書（通し確認では使わない）に、引数のカタログのフォルダを足す
/// eframe の保存から読む（[`eframe::get_value`] と同じ）。読めなければ、egui_dock 0.16（lensbench 0.9 まで）の
/// 並び（今の並び・名前を付けた並び）を今の形に書き換えて読み直す（並びが読めないと設定がまるごと既定に戻る）
fn get_value<T: serde::de::DeserializeOwned>(st: &dyn eframe::Storage, key: &str) -> Option<T> {
    let s = st.get_string(key)?;
    ron::from_str(&s)
        .ok()
        .or_else(|| ron::from_str(&crate::layout::migrate_dock_016(&s)?).ok())
}

fn load_settings(cc: &eframe::CreationContext<'_>, args: &Args) -> (Settings, Session) {
    // 通し確認では保存した設定を使わない（引数のフォルダだけ）
    let mut s: Settings = if args.unattended() {
        Settings::default()
    } else {
        cc.storage
            .and_then(|st| get_value(st, eframe::APP_KEY))
            .unwrap_or_default()
    };
    // 開いていた文書と画面の様子。前の版は好みと同じ値に入れていたので、鍵が無ければそこから一度だけ読む
    // （同じ欄の名前。次に保存すると分かれる。この読み替えはほかの移行と一緒に消す）
    let mut ses: Session = if args.unattended() {
        Session::default()
    } else {
        cc.storage
            .and_then(|st| get_value(st, SESSION_KEY).or_else(|| get_value(st, eframe::APP_KEY)))
            .unwrap_or_default()
    };
    // Web 版: 解析のパネルを出した別の窓は、開いていた文書・並びを使わない（元のタブから受ける）
    #[cfg(target_arch = "wasm32")]
    if crate::web_tabs::calc_panel() {
        ses = Session::default();
    }
    if args.unattended() {
        crate::tour::prepare(args, &mut s);
    } else {
        s.resolve_paths();
        ses.resolve_paths();
        // 硝材・レンズのフォルダが無ければ、exe の隣の catalogs/ を既定に（リリースを展開してすぐ見える）
        if s.glass_dirs.is_empty() && s.lens_dirs.is_empty() {
            if let Some(d) = crate::portable::exe_dir() {
                let (g, l) = crate::portable::default_catalogs(&d);
                s.glass_dirs = g;
                s.lens_dirs = l;
            }
        }
    }
    crate::mem_setting::apply(&s.max_memory);
    // Web 版: ブラウザに残したフォルダのうち、消えたもの（残したファイルを消した後など）は外す
    #[cfg(target_arch = "wasm32")]
    crate::web_store::prune_dirs(&mut s.glass_dirs, &mut s.lens_dirs);
    for d in &args.glass_dirs {
        if !s.glass_dirs.contains(d) {
            s.glass_dirs.push(d.clone());
        }
    }
    for d in &args.lens_dirs {
        if !s.lens_dirs.contains(d) {
            s.lens_dirs.push(d.clone());
        }
    }
    (s, ses)
}

#[cfg(test)]
mod session_tests {
    use super::*;

    /// 好みと開いていた様子は別の値: 好みに組合せ・並びが入らず、Session は読み直して同じ
    #[test]
    fn gar17_settings_and_session_are_separate() {
        let mut ses = Session {
            params: vec!["1.t".into()],
            view_plane: ViewPlane::Xz,
            ..Session::default()
        };
        ses.combo.insert_plane(0);
        let t = ron::to_string(&ses).unwrap();
        let back: Session = ron::from_str(&t).unwrap();
        assert_eq!(back.combo, ses.combo);
        assert_eq!(back.params, ses.params);
        assert_eq!(back.view_plane, ViewPlane::Xz);
        let st = ron::to_string(&Settings::default()).unwrap();
        for k in ["combo", "layout:", "params", "panels", "locked", "ld_tree"] {
            assert!(!st.contains(k), "{k} in {st}");
        }
    }

    /// 前の版の設定（好みと様子が 1 つの値）を Session として読める（一度だけの読み替え）
    #[test]
    fn gar17_old_settings_read_as_session() {
        let ses = Session {
            params: vec!["G1.shift".into()],
            ld_tree: false,
            ..Session::default()
        };
        // 前の版の形: 好みの欄と様子の欄が同じ構造体に並ぶ（eframe は RON の構造体で書く）
        let a = ron::to_string(&Settings::default()).unwrap();
        let b = ron::to_string(&ses).unwrap();
        let old = format!("({},{})", &a[1..a.len() - 1], &b[1..b.len() - 1]);
        let back: Session = ron::from_str(&old).unwrap();
        assert_eq!(back.params, ses.params);
        assert!(!back.ld_tree);
    }
}
