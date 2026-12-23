//! カタログの品の見せ方

use lensbench_gui_base::i18n::{n_, tr};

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
