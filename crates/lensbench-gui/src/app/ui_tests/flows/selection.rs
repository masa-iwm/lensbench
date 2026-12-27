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

/// 面をまとめて選んで最適化の変数にする: 選んだ面の厚さが全部入り、表の画面のまま続けて選べる。もう一度押しても増えない
#[test]
fn flow_selected_rows_become_variables() {
    let mut d = Drive::quiet("rows to variables", open("tests/refs/A0/system.zmx"));
    d.press_where("a thickness cell", |l| l == "Surface 1 Thickness");
    for _ in 0..2 {
        d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowDown);
        d.h.run_steps(1);
    }
    for _ in 0..2 {
        d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
        d.h.run_steps(2);
        d.press("Make optimization variables (1.t, 2.t, 3.t)");
        d.settle();
        let sys = d.app().c.param_sys();
        let vars = d.app().c.d.p.opt.vars.iter();
        let faces: Vec<_> = vars
            .map(|v| lensbench_gui_model::run_set::var_names::to_system(&sys, &v.name))
            .collect();
        let want = ["1.t", "2.t", "3.t"].map(|n| Some(n.to_string()));
        assert_eq!(faces, want);
        assert!(d.labels().iter().any(|l| l == "Surface 1 Thickness"));
    }
}

/// 群を選ぶと、移動の欄の下に、どの状態の値かが出る
#[test]
fn flow_group_shift_says_whose_state_it_is() {
    let mut d = Drive::quiet(
        "group state",
        open("examples/projects/P6_states_focus_group.json"),
    );
    // 基本を見ている間は出ない
    d.press_row("front");
    d.go_to(crate::layout::Area::Settings);
    let note = "This is the shift in state";
    assert!(!d.texts().iter().any(|t| t.starts_with(note)));
    d.h.state_mut().c.msgs.push(Msg::CycleConfig(false));
    d.settle();
    let state = (d.app().c.d.doc.gui_view().state.clone()).expect("a state is shown");
    let want = format!("This is the shift in state “{state}”; the other states keep theirs");
    assert!(d.texts().contains(&want), "{:?}", d.texts());
}
