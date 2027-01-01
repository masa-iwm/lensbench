//! GUI の計算は serve と同じ口（[`lensbench_engine`] の `Session`）だけを通る、の確かめ。
//!
//! 画面のソース（試験を除く）が計算のクレートから使う物を 1 つずつ下の表で分ける。表に無い物を使うと落ちる
//! （計算を呼ぶなら serve の method にして下書きか本体の Worker で頼む。型・決まりだけなら表に足して分けを書く）。
//! 使わなくなった行も落ちる（表を今の使い方に保つ）。
//!
//! 分け:
//! - 口: serve と同じ口（`lensbench_engine` の `Session`）と、口に渡す型・返る型
//! - 型: 結果・設定・文書の値の型と、その読み書き（計算しない）
//! - 決まり: 入力の読み・名前・単位・合う合わないの判定・結果の書き出し。CLI・serve と同じ関数で、系を読まず光線を追わない
//! - 結果を並べる: 別々の文書（別の Session）の結果を合わせる。1 つの口の中ではできないので画面の側で行う
//! - 場の設定: 同じプロセスの計算の場の設定（キャッシュの場所・共有の置き場）。起動時と設定を変えたとき
//! - 枠: 下回りのもの（ファイルの置き場・言葉と訳・数の書き方・中断の印・拡張・メモリ）
//! - Web 版の置き場: 画面が共有の置き場から取った STEP をキャッシュに入れる（取るのは画面、測るのは `cad_step`）
//!
//! 文書の層（`lensbench_project`・`lensbench_docedit`）、描き手（`lensbench_draw`）、言葉（`lensbench_lang`）、
//! 部品（`lensbench_gui_base`・`lensbench_gui_kit`）、画面の中身（`lensbench_gui_model`）と計算の回し方
//! （`lensbench_gui_run`）は丸ごと使ってよい。この 2 つのクレートのソースも、画面と同じ表で確かめる。口のクレート
//! （`lensbench_engine`）は中に計算も持つので、丸ごとは通さない。

use scan::{paths, strip_tests, under};
use std::path::Path;

#[path = "compute_calls_scan_tests.rs"]
mod scan;

/// 解析の定義の型のソース（回す関数の名前を読む）
const REGISTRY: &str = include_str!("../../lensbench-analysis/src/registry.rs");

/// 丸ごと使ってよいクレート
const LAYERS: &[&str] = &[
    "project",
    "docedit",
    "draw",
    "lang",
    "gui_base",
    "gui_model",
    "gui_run",
    "gui_kit",
    "gui",
    "browser",
];

/// 計算のクレートと口のクレートから使う物（道の頭。[`under`]）と分け
const USES: &[(&str, &str)] = &[
    // lensbench_engine: serve と同じ口（`Session` と、頼む型・答えの型・文書の番号・外のプロセスの口）
    ("lensbench_engine::Session", "口"),
    ("lensbench_engine::CallError", "口"),
    ("lensbench_engine::Request", "口"),
    ("lensbench_engine::Answer", "口"),
    ("lensbench_engine::Arrays", "口"),
    ("lensbench_engine::Layout3d", "口"),
    ("lensbench_engine::AnalyzeReq", "口"),
    ("lensbench_engine::BrowseReq", "口"),
    ("lensbench_engine::CatalogFillReq", "口"),
    ("lensbench_engine::DrawingReq", "口"),
    ("lensbench_engine::GetReq", "口"),
    ("lensbench_engine::LayoutReq", "口"),
    ("lensbench_engine::LayoutExportReq", "口"),
    ("lensbench_engine::LoadReq", "口"),
    ("lensbench_engine::LoadStep", "口"),
    ("lensbench_engine::LoadHistory", "口"),
    ("lensbench_engine::ReportReq", "口"),
    ("lensbench_engine::GuiErr", "口"),
    ("lensbench_engine::layout::Movie", "口"),
    ("lensbench_engine::layout::MOVIE_FPS", "口"),
    ("lensbench_engine::layout::MOVIE_FPS_RANGE", "口"),
    ("lensbench_engine::layout::MOVIE_FRAMES", "口"),
    ("lensbench_engine::layout::MOVIE_FRAME_RANGE", "口"),
    ("lensbench_engine::layout::NoteSel", "口"),
    ("lensbench_engine::layout::Pick", "口"),
    ("lensbench_engine::layout::View", "口"),
    ("lensbench_engine::global", "口"),
    ("lensbench_engine::session::global", "口"),
    ("lensbench_engine::serve::docs::DEFAULT_DOC", "口"),
    ("lensbench_engine::serve::docs::table", "口"),
    ("lensbench_engine::serve::gui::SCRIPT_PIPE", "口"),
    ("lensbench_engine::serve::gui::exit", "口"),
    ("lensbench_engine::serve::gui::host", "口"),
    ("lensbench_engine::serve::gui::host_scripts", "口"),
    ("lensbench_engine::serve::gui::on_exit", "口"),
    ("lensbench_engine::serve::gui::script_pipe", "口"),
    // 解析・引数の表、レポートの欄と注記の決まり（計算しない。解析の定義を回す呼び出しは [`scan::running_methods`] で止める）
    ("lensbench_engine::analyses", "決まり"),
    ("lensbench_engine::params::analysis_args", "決まり"),
    ("lensbench_engine::params::plugin_params", "決まり"),
    ("lensbench_engine::session::views", "決まり"),
    ("lensbench_engine::layout::default_note_digits", "決まり"),
    ("lensbench_engine::layout::MOVIE_FRAMES", "決まり"),
    ("lensbench_engine::layout::MOVIE_FRAME_RANGE", "決まり"),
    ("lensbench_engine::layout::MOVIE_FPS", "決まり"),
    ("lensbench_engine::layout::MOVIE_FPS_RANGE", "決まり"),
    ("lensbench_engine::report::check_analysis", "決まり"),
    ("lensbench_engine::report::plot::plot_svg", "決まり"),
    ("lensbench_engine::Extensions", "枠"),
    ("lensbench_engine::note_panic", "枠"),
    ("lensbench_engine::set_lens_list_cache_dir", "場の設定"),
    // lensbench_analysis
    ("lensbench_analysis::Typed", "型"),
    ("lensbench_analysis::defs::SpotOut", "型"),
    ("lensbench_analysis::defs::SpotPoints", "型"),
    // 図の記述（ツールキットに依らない）と、それを作る型つきの結果の読み方
    ("lensbench_analysis::figure::", "型"),
    ("lensbench_analysis::compare::align_params", "結果を並べる"),
    ("lensbench_analysis::compare::merge", "結果を並べる"),
    ("lensbench_analysis::compare::split_key", "結果を並べる"),
    ("lensbench_analysis::compare::distinct_name", "結果を並べる"),
    // lensbench_cad
    ("lensbench_cad::set_cad_cache_dir", "場の設定"),
    ("lensbench_cad::set_store", "場の設定"),
    ("lensbench_cad::Store", "場の設定"),
    ("lensbench_cad::store", "場の設定"),
    ("lensbench_cad::has_default_store", "場の設定"),
    ("lensbench_cad::coat_remote::install", "場の設定"),
    ("lensbench_cad::cad_cache_dir", "Web 版の置き場"),
    ("lensbench_cad::cad_cache_find", "Web 版の置き場"),
    ("lensbench_cad::cad_cache_path", "Web 版の置き場"),
    ("lensbench_cad::detail::gzip", "Web 版の置き場"),
    ("lensbench_cad::detail::gunzip", "Web 版の置き場"),
    // lensbench_catalog
    ("lensbench_catalog::step::StepSize", "型"),
    // 絞り込み（serve の catalog_search の specs・fits と同じ判定を、読んだ一覧の上で）
    ("lensbench_catalog::spec::fits_row", "決まり"),
    ("lensbench_catalog::spec::fits_range", "決まり"),
    ("lensbench_catalog::spec::FIT_TOL", "決まり"),
    ("lensbench_catalog::spec::SpecFilter", "決まり"),
    ("lensbench_catalog::spec::row_category", "決まり"),
    ("lensbench_catalog::spec::spec_unit", "決まり"),
    ("lensbench_catalog::spec::REST_KEYS", "決まり"),
    // 品ページの文字から仕様の値を読む・測った値と突き合わせる（未完の品を補う窓）
    ("lensbench_catalog::fill::PageRead", "型"),
    ("lensbench_catalog::fill::FillFrom", "型"),
    ("lensbench_catalog::fill::SpecValues", "型"),
    ("lensbench_catalog::fill::SpecCmp", "型"),
    ("lensbench_catalog::fill::read_page", "決まり"),
    ("lensbench_catalog::fill::page_frame", "決まり"),
    ("lensbench_catalog::fill::spec_check", "決まり"),
    ("lensbench_catalog::fill::spec_glass_diameter", "決まり"),
    // lensbench_design
    ("lensbench_design::dls_spec::OptimizeParams", "型"),
    ("lensbench_design::dls_spec::read", "決まり"),
    ("lensbench_design::montecarlo::Dist", "型"),
    ("lensbench_design::tol_spec::TolSpec", "型"),
    ("lensbench_design::tol_report::ConfigStats", "型"),
    ("lensbench_design::tol_report::InverseInfo", "型"),
    ("lensbench_design::tol_report::StatsInfo", "型"),
    ("lensbench_design::tolerance::ToleranceReport", "型"),
    ("lensbench_design::montecarlo::LensTol", "型"),
    ("lensbench_design::tol_spec::Face", "型"),
    ("lensbench_design::tolerance::LensGeom", "型"),
    // 書いていない公差の値（組・メーカーの公差から決まる。設定とレンズの形の値だけで決まり、系は読まない）
    ("lensbench_design::tol_spec::preset", "決まり"),
    ("lensbench_design::tolerance::ALL", "決まり"),
    ("lensbench_design::tolerance::LensDefaults", "決まり"),
    ("lensbench_design::tolerance::read_spec", "決まり"),
    ("lensbench_design::views::", "型"),
    ("lensbench_design::swap::SwapSpec", "型"),
    ("lensbench_design::swap::SwapReply", "型"),
    ("lensbench_design::swap::SwapResult", "型"),
    ("lensbench_design::swap::SwapCand", "型"),
    ("lensbench_design::swap::SwapPart", "型"),
    // ガラスの近さの式（ガラスの置き換えと同じ。候補の nd・νd だけで決まり、系は読まない）
    ("lensbench_design::glass_sub::Closeness", "決まり"),
    // 近い実在のガラスの答え（解析 glass-near の出力の形）
    ("lensbench_design::glass_near::NearGlass", "型"),
    ("lensbench_design::glass_near::NearOut", "型"),
    ("lensbench_design::glass_sub::RESIST_NAMES", "決まり"),
    ("lensbench_design::glass_sub::STATUS_NAMES", "決まり"),
    // 補正の CSV（CLI の tolerance --comp-csv と同じ書き出し）
    ("lensbench_design::tolerance::compensators_csv", "決まり"),
    // 差し替え探索の結果の行を文書の操作にする（swap --write と同じ置き方。系は読まない）
    ("lensbench_design::swap::is_ideal_lens", "決まり"),
    ("lensbench_design::swap::pair_gap_var", "決まり"),
    ("lensbench_design::swap::placed_blocks", "決まり"),
    // 間隔・物体距離を基本と状態のどこに書くか（swap --write と同じ。文書だけを読む）
    ("lensbench_design::swap_write::Written", "決まり"),
    ("lensbench_design::swap_write::holds", "決まり"),
    ("lensbench_design::swap_write::follows_base", "決まり"),
    ("lensbench_design::swap_write::object_length", "決まり"),
    ("lensbench_design::swap_write::object_writes", "決まり"),
    // lensbench_core
    // 画像を HTML の文字列に入れる
    ("lensbench_core::b64::encode", "決まり"),
    ("lensbench_core::projection::Projection", "型"),
    ("lensbench_core::projection::ProjectionTable", "型"),
    ("lensbench_core::pupil::Apodization", "型"),
    // 頼んだ F 値を開放とみなすか（開放の F 値と頼んだ値の 2 つの数だけで決まり、系は読まない）
    ("lensbench_core::iris::Stopped", "決まり"),
    ("lensbench_core::system::AfocalUnit", "型"),
    ("lensbench_core::system::Aiming", "型"),
    ("lensbench_core::system::ApertureKind", "型"),
    ("lensbench_core::system::FieldKind", "型"),
    ("lensbench_core::system::FieldNorm", "型"),
    ("lensbench_core::system::InputPolarization", "型"),
    ("lensbench_core::system::FieldValues", "型"),
    ("lensbench_core::system::GlassTemplate", "型"),
    ("lensbench_core::system::ImageAt", "型"),
    ("lensbench_core::system::ImageOffset", "型"),
    ("lensbench_core::system::NEARLY_COLLIMATED", "決まり"),
    ("lensbench_core::system::SurfSel", "型"),
    ("lensbench_core::system::VigInterp", "型"),
    // 視野の角度の値と光の向きの読み替え（系は読まない）
    ("lensbench_core::system::angle_dir", "決まり"),
    ("lensbench_core::system::dir_angles", "決まり"),
    ("lensbench_core::system::tidy_fields", "決まり"),
    ("lensbench_core::surface::SurfType", "型"),
    ("lensbench_core::scatter::Scatter", "型"),
    ("lensbench_core::scatter::ScatterModel", "型"),
    ("lensbench_core::scatter::ScatterSide", "型"),
    ("lensbench_core::zpl_solve::Macro", "型"),
    ("lensbench_core::history::History", "型"),
    ("lensbench_core::thermal::ThermalSpec", "型"),
    ("lensbench_core::error::code", "型"),
    ("lensbench_core::glass::DIRS_HINT", "決まり"),
    ("lensbench_core::catalog::DIRS_HINT", "決まり"),
    ("lensbench_core::Error", "型"),
    ("lensbench_core::Result", "型"),
    ("lensbench_core::edit::surf_type_parse", "決まり"),
    ("lensbench_core::solves::solve_kind_parse", "決まり"),
    ("lensbench_core::solves::SOLVE_KINDS", "決まり"),
    ("lensbench_core::freeform::ZernSag", "型"),
    // 面の誤差の欄: 大きさの決め方・単位を替えたときの換算と、測ったデータのファイルの読み込み
    ("lensbench_core::figure::FigureError", "型"),
    ("lensbench_core::figure::Measure", "型"),
    ("lensbench_core::figure::SizeUnit", "型"),
    ("lensbench_core::freeform::GridSag", "型"),
    ("lensbench_core::biconic::XyPoly", "型"),
    ("lensbench_core::biconic::MAX_TERMS", "決まり"),
    ("lensbench_core::biconic::term_index", "決まり"),
    ("lensbench_core::biconic::term_powers", "決まり"),
    ("lensbench_core::freeform::is_freeform", "決まり"),
    ("lensbench_core::freeform::zern_nm", "決まり"),
    // マクロの文の誤りを編集中に示す（読むだけで走らせない）
    ("lensbench_core::zpl::Program::parse", "決まり"),
    // ガラスのファイルの文字の読み方（モデルガラスに置き換えた写しを作る）
    ("lensbench_core::glass::decode_text", "決まり"),
    // 同梱のガラスの名前（同梱のカタログから取ったガラスを知らせる）
    ("lensbench_core::glass::builtin::FILES", "決まり"),
    // 材料の字の読み書き（種類と直接指定の数）
    ("lensbench_core::material::Material", "型"),
    // 文書のガラスカタログに無いガラスの名前（名前@カタログ）
    ("lensbench_core::glass::qualified", "決まり"),
    ("lensbench_core::glass::base_name", "決まり"),
    ("lensbench_core::vfs", "枠"),
    ("lensbench_core::i18n::", "枠"),
    ("lensbench_core::text::", "枠"),
    ("lensbench_core::par::", "枠"),
    ("lensbench_core::ext::", "枠"),
    ("lensbench_core::mem", "枠"),
    ("lensbench_core::LockExt", "枠"),
    ("lensbench_core::sync::LockExt", "枠"),
    ("lensbench_core::VERSION", "枠"),
    ("lensbench_core::init_from_env", "枠"),
];

#[test]
fn gui_computes_only_through_the_serve_api() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let dirs = [
        src.clone(),
        src.join("../../lensbench-gui-model/src"),
        src.join("../../lensbench-gui-run/src"),
    ];
    scan::check(&dirs, USES, LAYERS, REGISTRY);
}

/// 解析の定義は読めるが、画面から回すと落ちる（試験の試験）
#[test]
fn running_an_analysis_from_the_gui_is_caught() {
    let running = scan::running_methods(REGISTRY);
    let find = |s: &str| scan::uses(s, LAYERS, &running);
    let read = "let axes = lensbench_engine::analyses().get(cmd)?.axes();";
    assert_eq!(
        find(read),
        (vec!["lensbench_engine::analyses".to_string()], vec![])
    );
    let run = "let def = lensbench_engine::analyses().get(cmd)?;\nlet v = def.run_json(&cx, &p)?;";
    assert_eq!(find(run).1, ["run_json"]);
    assert_eq!(
        find("DynAnalysis::run_typed(&*def, &cx, &p)").1,
        ["run_typed"]
    );
    assert_eq!(find("// def.run_json(&cx, &p)").1, [""; 0]);
}

/// 口のクレートの中の計算を直に呼ぶ道は表に無い
#[test]
fn engine_internals_are_not_the_api() {
    let listed = |p: &str| USES.iter().any(|(h, _)| under(p, h));
    assert!(listed("lensbench_engine::Session::with_scope"));
    for p in [
        "lensbench_engine::browse::step_size",
        "lensbench_engine::session::snapshot",
        "lensbench_engine::SessionInner",
    ] {
        assert!(!listed(p), "{p}");
    }
}

#[test]
fn paths_are_read_from_use_lists_and_calls() {
    let s = "use lensbench_design::swap::{pair_gap_var, placed_blocks as pb};\n\
             let x = lensbench_cad::detail::gzip(&b); my_lensbench_x::y();";
    assert_eq!(
        paths(s),
        [
            "lensbench_design::swap::pair_gap_var",
            "lensbench_design::swap::placed_blocks",
            "lensbench_cad::detail::gzip",
        ]
    );
    let t = "a\n#[cfg(test)]\nmod tests { fn f() { lensbench_x::y(); } }\nb\n#[cfg(test)]\nuse lensbench_z;\nc";
    assert_eq!(strip_tests(t), "a\n\nb\n\nc");
}
