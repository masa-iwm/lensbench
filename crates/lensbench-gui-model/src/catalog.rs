//! カタログの部品とガラス: 一覧の行（[`LensRow`]・[`GlassRow`]）、絞り込み・並べ替え・選んだ行（[`List`]）、列とマスの字、選んだ品の
//! 説明と断面の文書、文書に足す・差し替える編集（[`Target`]）、検出器のセンサと光源の欄が選ぶ品（[`Devices`]）

use lensbench_gui_base::i18n::{n_, tr};

pub mod auto_fill;
pub mod cad;
mod cols;
mod detail;
mod devices;
mod dirs;
mod edit;
pub mod fill;
mod filter;
mod held;
mod list;
mod near;
mod pick;
mod preview;
mod refs;
mod rows;
pub mod save;
mod spec_names;

pub use cols::{list_num, show_col, shown_cols, LensCell, LensCol, Tone};
pub use detail::{incomplete_text, notes, row_detail};
pub use devices::{Device, Devices};
pub use dirs::{add_dir, tidy_dirs};
pub use edit::{add_button, not_placed_text, AddAct, CatEdit, CatOps, Replaced, Target};
pub use filter::{
    filter_glasses, filter_lenses, fit_hint, kind_name, mech_for, parse_spec_filters, GlassFilter,
    KindChip, KindChoices, ASPHERIC_TIP,
};
pub use held::{candidates, element_diameter, held_diameter, stale_id, Candidate};
pub use list::List;
pub use near::{
    field_surface, merit_params, model_count, near_heads, near_merit_hint, Near, Swap, Swaps,
};
pub use pick::{off_axis_of, pick_from, prism_from, same_file};
pub use preview::{negative_preview_focus, preview_project};
pub use refs::{
    channel_name, not_listed_text, sensor_ref_text, sensor_text, unknown_text, CHANNELS,
};
pub use rows::{parse_glasses, parse_lenses, spec_text, GlassRow, LensRow, Rest, RowKind};
pub use spec_names::spec_name;

/// 品の種類の選択肢（serve の `category`、表示名）
pub const CATEGORIES: &[(&str, &str)] = &[
    ("lens", n_("Lenses")),
    ("mirror", n_("Mirror")),
    ("splitter", "BS"),
    ("polarizer", n_("Polarizer")),
    ("waveplate", n_("Waveplate")),
    ("window", n_("Window")),
    ("filter", n_("Filter")),
    ("prism", n_("Prism")),
    ("camera", n_("Camera")),
    ("source", n_("Light source")),
    ("stage", n_("Stage")),
    ("tube", n_("Tube")),
    ("cage_plate", n_("Cage plate")),
    ("mount", n_("Mount")),
    ("rod", n_("Rod")),
    ("spacer", n_("Spacer")),
    ("retaining_ring", n_("Retaining ring")),
    ("adapter", n_("Adapter")),
    ("other", n_("Other")),
];

/// 品の種類の表示名（知らない種類は None）
pub fn category_label(kind: &str) -> Option<&'static str> {
    CATEGORIES
        .iter()
        .find(|(c, _)| *c == kind)
        .map(|(_, n)| tr(n))
}
