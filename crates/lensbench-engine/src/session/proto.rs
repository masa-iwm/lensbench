//! serve の method の名前・書式の版と、method ごとの鍵の取り方

/// serve の method の名前（`describe` が返す。`handle` の match と試験で突き合わせる）
pub const METHODS: &[&str] = &[
    "ping",
    "progress",
    "cancel",
    "stop",
    "gui_open",
    "doc_open",
    "doc_close",
    "doc_list",
    "describe",
    "shutdown",
    "echo",
    "load",
    "reload",
    "system",
    "motion_at",
    "undo",
    "redo",
    "history",
    "get",
    "set",
    "write",
    "edit",
    "surface",
    "surface_data",
    "system_data",
    "config_table",
    "config_diff",
    "save",
    "save_project",
    "write_back",
    "save_range",
    "analyze",
    "glasses",
    "lenses",
    "catalog_search",
    "trace",
    "plugins",
    "catalog_add",
    "catalog_items",
    "catalog_edit",
    "catalog_fill",
    "cad_step",
    "catalog_step",
    "analysis_args",
    "plugin",
    "layout",
    "layout_export",
    "report",
    "drawing",
    "configs",
    "optimize",
    "swap",
    "tolerance",
    "zoom",
    "zoom_from_states",
    "motion_from_states",
    "focus_curve",
    "thermal",
    "doc_get",
    "doc_set",
    "doc_edit",
    "waves_from_source",
    "aperture_from_source",
    "fit_camera",
    "fit_check",
    "change_type",
    "notices",
];

/// 書式の版（枠組み・method の約束を壊す変更で上げる）
pub const PROTOCOL: u32 = 1;

/// 要求の鍵の取り方
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Access {
    /// 系を読むだけ（並行に回す）
    Read,
    /// 系や場の外のファイルを変える（1 つずつ）
    Write,
    /// 長い計算（始めたときの系で回し、他の要求を止めない。長い要求どうしは 1 つずつ）
    Long,
}

impl Access {
    /// method の鍵の取り方（知らない method は Write）
    pub fn of(method: &str) -> Access {
        match method {
            "ping" | "describe" | "echo" | "system" | "history" | "get" | "surface"
            | "surface_data" | "system_data" | "config_table" | "configs" | "analyze" | "trace"
            | "plugin" | "plugins" | "analysis_args" | "layout" | "glasses" | "lenses"
            | "catalog_search" | "preview" | "doc_get" | "doc_list" | "waves_from_source"
            | "fit_check" | "change_type" | "notices" | "thermal" | "zoom_from_states" => {
                Access::Read
            }
            "optimize" | "tolerance" | "swap" | "zoom" | "motion_from_states" | "focus_curve" => {
                Access::Long
            }
            _ => Access::Write,
        }
    }
}
