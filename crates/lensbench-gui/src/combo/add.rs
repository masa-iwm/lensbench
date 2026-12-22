//! 並びに足す物の一覧（構造の木の「＋」。木の無い狭い画面ではカタログのパネルの上）

use egui::Ui;
use lensbench_docedit::elem::ElemKind;
use lensbench_gui_base::i18n::{tr, trf};

/// 足す物
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Add {
    /// 初めの値の要素
    Element(ElemKind),
    /// .zmx・系の .json を選んで取り込む（1 枚か、面の範囲）
    File(ElemKind),
    Beam,
    Source,
    /// 表面の仕上げ
    Finish,
}

impl Add {
    /// 一覧の並びと、前に区切りを置くか
    pub(crate) const ALL: [(Add, bool); 13] = [
        (Add::Element(ElemKind::Lens), false),
        (Add::Element(ElemKind::Plate), false),
        (Add::Element(ElemKind::Mirror), false),
        (Add::Element(ElemKind::Stop), false),
        (Add::Element(ElemKind::Aperture), false),
        (Add::Element(ElemKind::Splitter), false),
        (Add::Element(ElemKind::Prism), false),
        (Add::Element(ElemKind::Surfaces), false),
        (Add::File(ElemKind::Zmx), true),
        (Add::File(ElemKind::ZmxRange), false),
        (Add::Beam, true),
        (Add::Source, false),
        (Add::Finish, false),
    ];

    pub(crate) fn label(self) -> String {
        match self {
            Add::Element(k) => k.label().to_string(),
            Add::File(k) => trf("{}…", &[&k.label()]),
            Add::Beam => tr("Beam").to_string(),
            Add::Source => tr("Light source").to_string(),
            Add::Finish => tr("Surface finish").to_string(),
        }
    }

    /// 説明（無ければ空）
    pub(crate) fn tip(self) -> &'static str {
        match self {
            Add::File(ElemKind::Zmx) => tr("The k-th lens of a .zmx"),
            Add::File(_) => tr("Insert a range of .zmx surfaces as is (default: surface 1 to the one before the image), e.g. a lens under test inside a measurement setup"),
            Add::Beam => tr(super::beams::BEAM_HINT),
            Add::Finish => tr(
                "Scatter, or the reflectance of an opaque surface, on the selected surface, element or mechanical part. Only the non-sequential trace and the stray light PST use it",
            ),
            Add::Element(_) | Add::Source => "",
        }
    }
}

/// 一覧。選んだら欄を閉じて返す
pub(crate) fn menu(ui: &mut Ui) -> Option<Add> {
    let mut out = None;
    for (a, group) in Add::ALL {
        if group {
            ui.separator();
        }
        let b = ui.button(a.label());
        let b = match a.tip() {
            "" => b,
            t => b.on_hover_text(t),
        };
        if b.clicked() {
            out = Some(a);
        }
    }
    if out.is_some() {
        ui.close();
    }
    out
}
