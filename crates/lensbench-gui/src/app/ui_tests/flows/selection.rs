//! 選択を 1 つに: 図・面の表のどこで選んでも同じ物を選び、表を閉じていても・並べ替えて元に戻しても同じ物を指す

use super::*;
use crate::combo::FigAct;
use lensbench_docedit::fig_edit::FigEdit;

const P5: &str = "examples/projects/P5_triplet_blocks.json";

/// 図で要素を選ぶ → 面の表の札を開くと、その要素のブロックを選んでいる。表で別の要素の面を押す → 図でもその要素と面を
/// 選んでいる
#[test]
fn flow_selection_figure_and_table() {
    let mut d = Drive::new("selection", open(P5));
    let ids = d.app().c.d.doc.view().ids();
    assert!(ids.len() >= 2, "{ids:?}");
    let id = ids[0].clone();
    d.select_element(&id);
    assert_eq!(d.app().c.d.p.sel.elem(), Some(id.as_str()));
    d.press_role("Lens Data", egui::accesskit::Role::Tab);
    assert_eq!(d.app().c.d.p.ld.sel.as_deref(), Some(id.as_str()));
    // 表で面 4 の厚さを押す: 選んだ面は 4、要素はその面のブロック
    d.press_where("the thickness of surface 4", |l| l == "Surface 4 Thickness");
    let c = &d.app().c;
    let view = c.d.doc.view();
    let spans = crate::lens_data::elem_spans(
        &view.span_ids(),
        &c.d.sys.elem_blocks,
        view.lead_stop,
        &c.d.sys.ld_rows,
    );
    let owner = spans
        .iter()
        .position(|s| s.is_some_and(|s| s[0] <= 4 && 4 <= s[1]))
        .expect("surface 4 is in an element");
    assert_eq!(c.d.p.sel.elem(), Some(ids[owner].as_str()));
    assert_eq!(c.d.p.sel.face_row(&ids, &spans), Some(4));
    assert_eq!(c.d.p.combo_view.sel(), Some(owner));
    assert_eq!(c.d.p.combo_view.hl_surf, Some(4));
}

/// 要素を選んで並びを入れ替え、元に戻す → 選択は同じ要素（番号でなく id で持つ）
#[test]
fn flow_selection_follows_reorder_and_undo() {
    let mut d = Drive::new("selection reorder", open(P5));
    let ids = d.app().c.d.doc.view().ids();
    let id = ids[0].clone();
    d.select_element(&id);
    d.h.state_mut()
        .c
        .apply_fig(FigAct::Edit(FigEdit::Swap { k: 0, dir: 1 }));
    d.settle();
    let after = d.app().c.d.doc.view().ids();
    assert_ne!(after, ids, "the order did not change");
    assert_eq!(d.app().c.d.p.sel.elem(), Some(id.as_str()));
    let k = after.iter().position(|x| *x == id);
    assert_eq!(d.app().c.d.p.combo_view.sel(), k);
    let _ = d.h.state_mut().update(Msg::Undo(true, 1));
    d.settle();
    assert_eq!(d.app().c.d.doc.view().ids(), ids);
    assert_eq!(d.app().c.d.p.sel.elem(), Some(id.as_str()));
    assert_eq!(d.app().c.d.p.combo_view.sel(), Some(0));
    // 消すと外れる（ほかの要素を指さない）
    d.h.state_mut()
        .c
        .apply_fig(FigAct::Edit(FigEdit::Remove(0)));
    d.settle();
    assert!(!d.app().c.d.doc.view().ids().contains(&id));
    assert_eq!(d.app().c.d.p.sel.elem(), None);
    assert_eq!(d.app().c.d.p.combo_view.sel(), None);
}
