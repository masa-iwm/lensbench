//! 画面の通し確認（`--tour DIR`）: GUI を自分で操作し、各画面を PNG に撮って閉じる。
//!
//! CI（Linux の仮想ディスプレイ）と手元で、起動 → 系を開く → 解析 → カタログ → 組合せ → 系を作る →
//! 面の表 → スポット → 最適化・差し替え探索・公差 → 値を動かす → ガラス → 別の窓 → パレット → 英語・明るい配色 → 系の設定 → 干渉計（BS の分岐）→ 簡易 POP → 状態 → 膜の定義 → ズーム軌跡 → フォーカスカーブ → 玉・群・機構部品、を通して画面を残す。途中でエラーが出れば `report.json` の errors に書き、終了コード 1 で終える。
//!
//! ```text
//! lensbench-gui --tour shots --glass-dir tests/glass --lens-catalog examples/lenses/LB examples/projects/P8_catalog_two.json
//! ```

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use web_time::Instant;

/// 通し確認・速さの計測が失敗したか（main が終了コードにする）
pub(crate) static FAILED: AtomicBool = AtomicBool::new(false);

/// プロセスが動き出した時刻（main が最初に置く。速さの計測 `--perf` が起動からの時間に使う）
pub(crate) static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// 通し確認の間だけ設定・データのフォルダの代わりに使う一時フォルダ（プロセスごと。終われば main が消す）
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn scratch_dir(pid: u32) -> PathBuf {
    std::env::temp_dir().join(format!("lensbench-tour-{pid}"))
}

/// 全体の時間の上限の既定（`--tour-timeout` で変えられる。ソフト描画では足りないことがある）
const TIMEOUT: Duration = Duration::from_secs(240);
/// 計算が終わってから撮るまでに待つフレーム数（配置が落ち着くまで）
const SETTLE: u32 = 6;

/// コマンドライン
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Args {
    pub open: Option<PathBuf>,
    /// `open` の後に、それぞれのタブに開くファイル
    pub also: Vec<PathBuf>,
    pub tour: Option<PathBuf>,
    /// 速さの計測（`--perf OUT`）: 結果の JSON の書き先
    pub perf: Option<PathBuf>,
    pub glass_dirs: Vec<String>,
    pub lens_dirs: Vec<String>,
    /// ファイルメニューの「見本」に出す系のファイル（Web 版の同梱の系）
    pub samples: Vec<String>,
    /// 設定のファイル（省略で exe の隣のポータブルか OS の場所）
    pub settings: Option<PathBuf>,
    /// 通し確認の時間の上限（省略で 240 秒）
    pub tour_timeout: Option<Duration>,
    /// 起動時に出す知らせ（設定の取り込みなど）
    pub notice: Option<crate::portable::Notice>,
    /// --help・-h: 使い方を出して終わる
    pub help: bool,
    /// serve --gui の窓（同じプロセスの serve の `gui_open` を受ける。引数からは読まない）
    pub serve: bool,
}

/// `--help` の使い方（Web 版は引数を取らない）
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const USAGE: &str =
    "usage: lensbench-gui [FILE]... [--glass-dir DIR]... [--lens-catalog DIR]... [--settings FILE]
                     [--tour DIR [--tour-timeout SECONDS]] [--perf OUT]
       lensbench-gui --serve-json SETTINGS   (started by lensbench serve --gui)

  FILE              system file to open (.json project, .zmx; each in its own tab)
  --glass-dir DIR   glass catalog (.AGF) folder (repeatable)
  --lens-catalog D  lens catalog folder (folders of .zmx files; repeatable)
  --settings FILE   settings file (default: portable file next to the exe, else the OS location)
  --tour DIR        run the screen tour and write screenshots to DIR (development)
  --tour-timeout S  time limit of the tour in seconds (default 240)
  --perf OUT        measure the startup and frame times of the system in FILE, write them to OUT (JSON) and close (development)
  -h, --help        show this help";

impl Args {
    /// `[--tour DIR] [--tour-timeout 秒] [--glass-dir D]... [--lens-catalog D]... [--settings FILE] [系のファイル]...`
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
        let mut a = Args::default();
        let mut it = args.into_iter();
        while let Some(x) = it.next() {
            let mut val = |k: &str| it.next().ok_or(format!("{k} needs a value"));
            match x.as_str() {
                "--help" | "-h" => a.help = true,
                "--tour" => a.tour = Some(PathBuf::from(val("--tour")?)),
                "--perf" => a.perf = Some(PathBuf::from(val("--perf")?)),
                "--glass-dir" => a.glass_dirs.push(val("--glass-dir")?),
                "--lens-catalog" => a.lens_dirs.push(val("--lens-catalog")?),
                "--settings" => a.settings = Some(PathBuf::from(val("--settings")?)),
                "--tour-timeout" => {
                    let v = val("--tour-timeout")?;
                    let sec: u64 = v.parse().map_err(|_| {
                        format!("--tour-timeout {v} is not a whole number of seconds")
                    })?;
                    a.tour_timeout = Some(Duration::from_secs(sec));
                }
                s if s.starts_with("--") => return Err(format!("unknown argument {s}")),
                _ if a.open.is_none() => a.open = Some(PathBuf::from(x)),
                _ => a.also.push(PathBuf::from(x)),
            }
        }
        Ok(a)
    }
}

impl Args {
    /// 人の答えを待たない運転（通し確認・速さの計測）か。利用者の設定・データのフォルダを読まず、書き換えない
    pub(crate) fn unattended(&self) -> bool {
        self.tour.is_some() || self.perf.is_some()
    }
}

/// 通し確認の設定: 日本語、確かめる窓で止まらない（答えは「いいえ」）、引数でフォルダを渡さなければ通常の起動と
/// 同じく exe の隣の catalogs/ を使う（配る版の確認）
pub(crate) fn prepare(args: &Args, s: &mut crate::app::Settings) {
    s.lang = lensbench_gui_base::i18n::Lang::Ja;
    crate::files::set_unattended(true);
    if args.glass_dirs.is_empty() && args.lens_dirs.is_empty() {
        if let Some(d) = crate::portable::exe_dir() {
            (s.glass_dirs, s.lens_dirs) = crate::portable::default_catalogs(&d);
        }
    }
}

/// ズームの段の例の系（P17）。例のフォルダの無い配る版でも回るように、exe に埋めた系を出力先に書く
pub(crate) fn zoom_sample(dir: &Path) -> PathBuf {
    let p = dir.join("P17_zoom_three_groups.json");
    let _ = lensbench_core::vfs::write(
        &p,
        include_str!("../../../examples/projects/P17_zoom_three_groups.json"),
    );
    p
}

/// 1 段: 操作して、計算が終わったら撮る
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Open,
    Analysis,
    /// MTF マップ（視野の格子の上の MTF）
    MtfMap,
    Pop,
    States,
    Coatings,
    /// 膜の特性（coating-curve）のパネル: 前の段で定義したフィルタの膜の反射・透過を入射角に対して
    CoatingCurve,
    Zoom,
    FocusCurve,
    /// ズームの例（3 状態）のマルチコンフィグの表
    MultiConfig,
    UndoOpen,
    /// 2 つ目の文書をタブに開く（ズームの例。前の段の組合せは 1 つ目のタブに残る）
    TwoDocs,
    Catalog,
    Combo,
    Build,
    Layout,
    Layout3d,
    LensData,
    LensDataTree,
    ComboSpot,
    Optimize,
    OptApply,
    Swap,
    SwapInsert,
    Tolerance,
    Param,
    Glasses,
    Window,
    Palette,
    English,
    Settings,
    FreeEdit,
    Interferometer,
    /// 干渉計の非順次の追跡（検出器の図・経路の表と、レイアウト図に重ねた枝）
    Nsc,
    /// 非順次の枝を重ねたレイアウト図
    NscLayout,
    /// 迷光の PST のパネル
    Pst,
    /// 包囲エネルギーのパネル（開いた例の系、回折限界つき）
    Encircled,
    /// 線像・縁像のパネル
    LineSpread,
    /// 図の「…」から開く「光束」の窓（行のある表）
    ComboBeams,
    /// 図の「…」から開く「仕上げ」の窓（行のある表）
    ComboFinishes,
    /// Zernike 係数と視野のパネル
    ZernikeField,
    /// 基点の表のパネル
    Cardinal,
    /// 処方のまとめのパネル
    Prescription,
    /// Universal Plot のパネル（既定: 像面の手前の厚さに対する RMS スポット）
    UniversalPlot,
    Done,
}

impl Step {
    const ORDER: [Step; 45] = [
        Step::Open,
        Step::Analysis,
        Step::ZernikeField,
        Step::Cardinal,
        Step::Prescription,
        Step::UniversalPlot,
        Step::Encircled,
        Step::LineSpread,
        Step::MtfMap,
        Step::Catalog,
        Step::Combo,
        Step::Build,
        Step::Layout,
        Step::Layout3d,
        Step::LensData,
        Step::LensDataTree,
        Step::ComboSpot,
        Step::Optimize,
        Step::OptApply,
        Step::Swap,
        Step::SwapInsert,
        Step::Tolerance,
        Step::Param,
        Step::Glasses,
        Step::Window,
        Step::Palette,
        Step::English,
        Step::Settings,
        Step::FreeEdit,
        Step::Interferometer,
        Step::Nsc,
        Step::NscLayout,
        Step::Pst,
        Step::ComboBeams,
        Step::ComboFinishes,
        Step::Pop,
        Step::States,
        Step::Coatings,
        Step::CoatingCurve,
        Step::Zoom,
        Step::FocusCurve,
        Step::MultiConfig,
        Step::UndoOpen,
        Step::TwoDocs,
        Step::Done,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Step::Open => "01_open",
            Step::Analysis => "02_analysis",
            Step::ZernikeField => "02b_zernike_field",
            Step::Cardinal => "02c_cardinal",
            Step::Prescription => "02d_prescription",
            Step::UniversalPlot => "02h_universal_plot",
            Step::Encircled => "02e_encircled",
            Step::LineSpread => "02f_line_spread",
            Step::MtfMap => "02g_mtf_map",
            Step::Catalog => "03_catalog",
            Step::Combo => "04_combo",
            Step::Build => "05_build",
            Step::Layout => "06_layout",
            Step::Layout3d => "06a_layout_3d",
            Step::LensData => "06b_lens_data",
            Step::LensDataTree => "06c_lens_data_tree",
            Step::ComboSpot => "07_combo_spot",
            Step::Optimize => "07b_optimize",
            Step::OptApply => "07c_optimize_apply",
            Step::Swap => "07d_swap",
            Step::SwapInsert => "07e_swap_insert",
            Step::Tolerance => "07f_tolerance",
            Step::Param => "08_param_live",
            Step::Glasses => "09_glasses",
            Step::Window => "10_window",
            Step::Palette => "11_palette",
            Step::English => "12_english_light",
            Step::Settings => "13_settings",
            Step::Interferometer => "14_interferometer",
            Step::Nsc => "14b_nsc",
            Step::NscLayout => "14c_nsc_layout",
            Step::Pst => "14d_pst",
            Step::ComboBeams => "14e_combo_beams",
            Step::ComboFinishes => "14f_combo_finishes",
            Step::FreeEdit => "13b_free_edit",
            Step::Pop => "15_pop",
            Step::States => "16_states",
            Step::Coatings => "17_coatings",
            Step::CoatingCurve => "17b_coating_curve",
            Step::Zoom => "18_zoom",
            Step::FocusCurve => "18b_focus_curve",
            Step::MultiConfig => "19_multiconfig",
            Step::UndoOpen => "20_undo_open",
            Step::TwoDocs => "21_two_docs",
            Step::Done => "done",
        }
    }
    fn next(self) -> Step {
        let i = Self::ORDER.iter().position(|&s| s == self).unwrap_or(0);
        Self::ORDER.get(i + 1).copied().unwrap_or(Step::Done)
    }
}

pub(crate) struct Tour {
    pub dir: PathBuf,
    pub step: Step,
    /// この段の操作をしたか
    pub acted: bool,
    /// 撮影を頼んだか
    shooting: bool,
    idle: u32,
    start: Instant,
    timeout: Duration,
    pub errors: Vec<String>,
    pub shots: Vec<String>,
    /// 各段を撮り終えた時刻（始めからの秒）
    pub times: Vec<f64>,
}

/// 通し確認の窓の大きさ [点]（LENSBENCH_TOUR_SIZE が無いとき）。利用者の窓の既定（1280×820）より広くして、
/// 設定の欄を開いたままのレイアウト図なども見えるようにする（画面より大きければ画面の大きさになる）
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const WINDOW: [f32; 2] = [1600.0, 1000.0];

/// 通し確認の窓の大きさ: 環境変数 LENSBENCH_TOUR_SIZE（"幅x高さ"。狭い窓での崩れを撮る）か [`WINDOW`]
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn window_size() -> [f32; 2] {
    size_from_env().unwrap_or(WINDOW)
}

/// 環境変数 LENSBENCH_TOUR_SIZE（"幅x高さ"）の窓の大きさ
#[cfg(not(target_arch = "wasm32"))]
fn size_from_env() -> Option<[f32; 2]> {
    let v = std::env::var("LENSBENCH_TOUR_SIZE").ok()?;
    let (w, h) = v.split_once('x')?;
    Some([w.trim().parse().ok()?, h.trim().parse().ok()?])
}

impl Tour {
    pub(crate) fn new(dir: PathBuf, timeout: Option<Duration>) -> Tour {
        Tour {
            dir,
            timeout: timeout.unwrap_or(TIMEOUT),
            step: Step::Open,
            acted: false,
            shooting: false,
            idle: 0,
            start: Instant::now(),
            errors: Vec::new(),
            shots: Vec::new(),
            times: Vec::new(),
        }
    }

    /// 計算中かどうかを渡し、撮る時か（操作の後、計算が終わって落ち着いた）を返す
    pub(crate) fn ready(&mut self, busy: bool) -> bool {
        if busy {
            self.idle = 0;
            return false;
        }
        self.idle += 1;
        // 開いたばかりのウィンドウは半透明から出るので、出きるまで待つ
        let settle = match self.step {
            Step::ComboFinishes => 5 * SETTLE,
            // 右の欄を節の頭へ送る動きが終わるまで
            Step::Settings => 5 * SETTLE,
            _ => SETTLE,
        };
        self.idle >= settle
    }

    pub(crate) fn timed_out(&self) -> bool {
        self.start.elapsed() > self.timeout
    }

    /// 撮影を頼む（一度だけ）
    pub(crate) fn request_shot(&mut self, ctx: &egui::Context) {
        if !self.shooting {
            lensbench_gui_kit::image_util::request_screenshot(ctx);
            self.shooting = true;
        }
    }

    /// 届いた画像を保存して次の段へ。まだ届いていなければ false
    pub(crate) fn take_shot(&mut self, ctx: &egui::Context) -> bool {
        let img = lensbench_gui_kit::image_util::take_screenshot(ctx);
        let Some(img) = img else {
            return false;
        };
        let name = format!("{}.png", self.step.name());
        if let Err(e) = save_png(&self.dir.join(&name), img.image()) {
            self.errors.push(format!("{name}: {e}"));
        } else {
            self.shots.push(name);
        }
        self.times.push(self.start.elapsed().as_secs_f64());
        self.shooting = false;
        self.acted = false;
        self.idle = 0;
        self.step = self.step.next();
        true
    }

    /// report.json を書き、失敗なら FAILED を立てる
    pub(crate) fn finish(&self) {
        let ok = self.errors.is_empty() && self.step == Step::Done;
        let v = serde_json::json!({
            "ok": ok,
            "reached": self.step.name(),
            "shots": self.shots,
            "times_s": self.times.iter().map(|t| (t * 10.0).round() / 10.0).collect::<Vec<_>>(),
            "errors": self.errors,
            "elapsed_s": self.start.elapsed().as_secs_f64(),
        });
        let _ = lensbench_core::vfs::write(
            self.dir.join("report.json"),
            serde_json::to_string_pretty(&v).unwrap_or_default(),
        );
        println!("{v}");
        if !ok {
            FAILED.store(true, Ordering::SeqCst);
        }
    }
}

fn save_png(path: &Path, img: &egui::ColorImage) -> Result<(), String> {
    let [w, h] = img.resolution();
    let mut buf = Vec::with_capacity(w * h * 4);
    for p in img.pixels() {
        buf.extend_from_slice(&p.to_srgba_unmultiplied());
    }
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(&buf).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args() {
        let v = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        let a = Args::parse(v(
            "--tour out --glass-dir g --lens-catalog l1 --lens-catalog l2 sys.zmx",
        ))
        .unwrap();
        assert_eq!(a.tour, Some(PathBuf::from("out")));
        assert_eq!(a.glass_dirs, vec!["g"]);
        assert_eq!(a.lens_dirs, vec!["l1", "l2"]);
        assert_eq!(a.open, Some(PathBuf::from("sys.zmx")));
        assert_eq!(
            Args::parse(v("a.zmx")).unwrap().open,
            Some(PathBuf::from("a.zmx"))
        );
        let a = Args::parse(v("a.zmx b.json --glass-dir g c.zmx")).unwrap();
        assert_eq!(a.open, Some(PathBuf::from("a.zmx")));
        assert_eq!(a.also, ["b.json", "c.zmx"].map(PathBuf::from));
        assert!(Args::parse(v("--tour")).is_err());
        assert!(Args::parse(v("--what")).is_err());
        let a = Args::parse(v("--perf r.json sys.zmx")).unwrap();
        assert_eq!(a.perf, Some(PathBuf::from("r.json")));
        assert!(a.unattended() && a.tour.is_none());
        assert!(!Args::parse(v("sys.zmx")).unwrap().unattended());
        assert!(Args::parse(v("--perf")).is_err());
    }

    #[test]
    fn steps_end() {
        let mut s = Step::Open;
        let mut n = 0;
        while s != Step::Done {
            s = s.next();
            n += 1;
        }
        assert_eq!(n, 44);
    }
}
