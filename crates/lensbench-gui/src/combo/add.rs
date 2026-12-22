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

/// 一覧。選んだら欄を閉じて返す
pub(crate) fn menu(ui: &mut Ui) -> Option<Add> {
    let mut out = None;
    for k in [
        ElemKind::Lens,
        ElemKind::Plate,
        ElemKind::Mirror,
        ElemKind::Stop,
        ElemKind::Aperture,
        ElemKind::Splitter,
        ElemKind::Prism,
        ElemKind::Surfaces,
    ] {
        if ui.button(k.label()).clicked() {
            out = Some(Add::Element(k));
        }
    }
    ui.separator();
    for (k, hint) in [
        (ElemKind::Zmx, tr("The k-th lens of a .zmx")),
        (
            ElemKind::ZmxRange,
            tr("Insert a range of .zmx surfaces as is (default: surface 1 to the one before the image), e.g. a lens under test inside a measurement setup"),
        ),
    ] {
        let b = ui.button(trf("{}…", &[&k.label()]));
        if b.on_hover_text(hint).clicked() {
            out = Some(Add::File(k));
        }
    }
    ui.separator();
    if ui
        .button(tr("Beam"))
        .on_hover_text(tr(super::beams::BEAM_HINT))
        .clicked()
    {
        out = Some(Add::Beam);
    }
    if ui.button(tr("Light source")).clicked() {
        out = Some(Add::Source);
    }
    if ui
        .button(tr("Surface finish"))
        .on_hover_text(tr(
            "Scatter, or the reflectance of an opaque surface, on the selected surface, element or mechanical part. Only the non-sequential trace and the stray light PST use it",
        ))
        .clicked()
    {
        out = Some(Add::Finish);
    }
    if out.is_some() {
        ui.close();
    }
    out
}
