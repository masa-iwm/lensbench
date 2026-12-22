//! 鏡の要素の欄（半径・コーニック・軸外の距離・半直径・膜・往路を戻る）

use super::*;

pub(super) fn mirror_fields(ui: &mut Ui, p: &mut Block, coats: &[String]) {
    let row = p.mirror_shaped().is_some();
    let mut m = p.mirror();
    if row {
        ui.label(tr("Shape, semi-diameter and coating as a system file row"));
    } else if p.mirror_source().is_none() {
        num(ui, "R", &mut m.radius, " mm");
        num(ui, tr("Conic"), &mut m.conic, "");
    }
    // 軸外の鏡（軸外放物面鏡など）: 親の面の頂点から切り出しの中心まで。光軸の向きは面から決まる。往路を戻る鏡とは一緒に
    // 書けないので、往路を戻る鏡には出さない（軸外の値が残っていれば消せるように出す）
    if !m.back || m.off_axis != [0.0; 2] {
        off_axis_fields(ui, &mut m.off_axis);
    }
    if !row {
        raw::semi_field(ui, tr("Semi-diameter"), p);
        let mut coat = p.mirror_coat().to_string();
        crate::coat_defs::coat_edit(ui, &mut coat, coats);
        if coat != p.mirror_coat() {
            p.set_mirror_coat(&coat);
        }
    }
    fields::check(ui, &mut m.back, tr("Return along the path")).on_hover_text(tr(
        "Light reflected by the mirror returns along its path (double pass, end of an interferometer arm). Inside a BS branch, the returning light splits again at the BS",
    ));
    if m != p.mirror() {
        p.set_mirror(m);
    }
}

/// 軸外 x・y の欄
fn off_axis_fields(ui: &mut Ui, off: &mut [f64; 2]) {
    let hint = tr("Off-axis mirror (such as an off-axis parabola): from the vertex of the parent surface to the center of the cut-out. The light leaves along the ray reflected at that center; the tilts are then mounting errors about it");
    for (i, l) in [n_("Off-axis x"), n_("Off-axis y")].into_iter().enumerate() {
        fields::row_marked(
            ui,
            tr(l),
            hint,
            |_| (),
            |ui, lbl| {
                value_num(ui, lbl, &mut off[i], " mm", f64::NEG_INFINITY);
            },
        );
    }
}
