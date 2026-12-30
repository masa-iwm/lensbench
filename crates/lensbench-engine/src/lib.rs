//! lensbench の実行の層: 解析の登録簿（同梱の解析と拡張の解析）・系の読み方・serve の場（[`Session`]）。
//!
//! CLI（`lensbench-cli`）・GUI・Web 版・Python はここを使う（CLI の引数の解釈・要求を運ぶ道は CLI が持つ）。

pub mod analyze;
pub mod browse;
pub mod defs;
pub mod ext;
pub mod focus_curve;
pub mod layout;
pub mod load;
pub mod motion;
pub mod params;
pub mod provenance;
pub mod registry;
pub mod report;
pub mod retype;
/// serve の待ち受け（TCP・パイプ・--http。ネイティブだけ）
#[cfg(not(target_arch = "wasm32"))]
pub mod serve;
pub mod session;
pub mod source;
pub mod zoom;

pub use browse::{
    set_cache_dir as set_lens_list_cache_dir, set_prepared as set_prepared_lens_list, split_rows,
};
pub use ext::Extensions;
pub use load::{builtin_plugins, SysSpec};
pub use registry::{analyses, builtin_analyses, register};
pub use session::{
    global, init_global, note_panic, range_system, AnalyzeReq, Answer, Arrays, Bin, BrowseReq,
    CadStepReq, CallError, CatalogAddReq, CatalogEditReq, CatalogFillReq, Data, DrawingReq, Files,
    GetReq, GuiErr, GuiOpen, Layout3d, LayoutExportReq, LayoutReq, LoadHistory, LoadReq, LoadStep,
    Mesh3d, PluginInput, PluginReq, PluginValue, ReportReq, Request, Scope, SearchReq, Session,
    StepReq, TraceReq,
};
