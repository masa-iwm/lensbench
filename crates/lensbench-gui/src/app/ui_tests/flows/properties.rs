//! プロパティの欄の型: 節の開け閉めは物を選び直しても残る。見出しの「…」は木の右クリックと同じ操作

use super::*;
use lensbench_docedit::selection::Pick;

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const MORE: &str = "More for the selected item";

/// 節「置き方」をたたむと、別の要素を選んでもたたんだまま。もう一度押すと開く
#[test]
fn flow_property_sections_stay_folded() {
    let mut d = Drive::quiet("property sections", open(P5));
    let ids = d.view_ids();
    d.select_element(&ids[0]);
    assert!(d.shown("Gap after"));
    d.press("Placement");
    d.h.run_steps(8);
    assert!(!d.shown("Gap after"), "[property sections] not folded");
    d.select_element(&ids[1]);
    d.h.run_steps(8);
    assert!(!d.shown("Gap after"), "[property sections] opened again");
    d.press("Placement");
    d.h.run_steps(8);
    assert!(d.shown("Gap after"), "[property sections] not opened");
}

/// 見出しの「…」: 要素の複製・保存・差し替え・削除（1 段の編集で元に戻る）。何も選んでいなければ出ない
#[test]
fn flow_property_more_menu() {
    let mut d = Drive::quiet("property menu", open(P5));
    assert!(!d.shown(MORE));
    let ids = d.view_ids();
    d.select_element(&ids[1]);
    d.press(MORE);
    d.press("Duplicate");
    assert_eq!(d.view_ids().len(), ids.len() + 1);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(d.view_ids(), ids);
    d.select_element(&ids[1]);
    d.press(MORE);
    d.press("Replace from the catalog…");
    assert!(d.app().c.d.p.sel.elem() == Some(ids[1].as_str()));
    assert!(
        d.app().c.d.lay.areas.single_of(&Kind::Catalog).is_some(),
        "[property menu] no Parts panel"
    );
    d.press(MORE);
    d.press("Remove");
    assert_eq!(d.view_ids().len(), ids.len() - 1);
    assert!(!matches!(d.app().c.d.p.sel.pick(), Pick::Element(id) if *id == ids[1]));
    assert_eq!(d.app().test_state()["status_error"], false);
}
