//! 画面が言うこと: 絞っているときのカードの印・保存で残らない位置・書き出した先・どちらの絞りの径が効くか

use super::*;
use crate::layout::Area;

const A0: &str = "tests/refs/A0/system.zmx";
const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P6: &str = "examples/projects/P6_states_focus_group.json";

/// 絞るとカードの題の行に F 値が出て、保存するとその位置が残らないことを言う。開放に戻すとどちらも出ない
#[test]
fn flow_a_stopped_down_card_says_its_f_number() {
    let mut d = Drive::new("stopped card", open(A0));
    d.add_analysis("Spot");
    d.settle_rest();
    let file = std::env::temp_dir().join(format!("lb-gui-stopped-{}.json", std::process::id()));
    let marks = |d: &Drive| d.texts().iter().filter(|t| *t == "F/16").count();
    d.press("Iris");
    assert_eq!(marks(&d), 0);
    d.type_into("F-number", 0, "16");
    d.settle_rest();
    assert!(marks(&d) > 0, "{:?}", d.texts());
    d.h.state_mut().c.save_to(file.clone(), true);
    d.settle();
    let said = d.app().c.d.status.text.clone();
    assert!(said.starts_with("Saved to"), "{said}");
    assert!(
        said.contains("(Iris F/16) is not saved") && said.contains("Add as a state"),
        "{said}"
    );
    d.press_role("Iris", egui::accesskit::Role::Button);
    d.settle_rest();
    assert_eq!(marks(&d), 0);
    d.h.state_mut().c.save_to(file.clone(), true);
    d.settle();
    let said = &d.app().c.d.status.text;
    assert!(!said.contains("is not saved"), "{said}");
    std::fs::remove_file(&file).unwrap();
}

/// .zmx に書いた後は、書いた先が下の行に出る（書けなかった物の断りがあれば、その後ろに）
#[test]
fn flow_exporting_says_where_it_went() {
    let mut d = Drive::quiet("export path", open(P6));
    let file = std::env::temp_dir().join(format!("lb-gui-export-{}.zmx", std::process::id()));
    let call = Call::Write {
        path: file.clone(),
        thermal: None,
        current_state: false,
    };
    d.h.state_mut().c.call(Tag::Write, call);
    d.settle_rest();
    let said = d.app().c.d.status.text.clone();
    let first = said.lines().next().unwrap_or_default();
    assert_eq!(first, format!("Exported to {}", file.display()), "{said}");
    std::fs::remove_file(&file).unwrap();
}

/// プロパティをたたんでいても、カードの「⚙ Settings」でその解析の設定が出る
#[test]
fn flow_card_settings_open_the_folded_properties() {
    let mut d = Drive::new("folded settings", open(P6));
    d.expect_result("spot");
    d.h.state_mut().fold_area(Area::Settings, true);
    d.settle();
    d.press_near("More actions", "Spot");
    d.press("⚙ Settings");
    d.settle();
    assert!(!d.app().c.s.frame.is_folded(Area::Settings));
    assert!(d.app().c.d.p.sel.card().is_some());
}

/// 絞りを要素にした系は、光束の太さが開口の値と絞りの径のどちらで決まるかを言う
#[test]
fn flow_the_settings_say_which_radius_sets_the_beam() {
    let mut d = Drive::quiet("which aperture", open(P5));
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    let says = |d: &Drive, t: &str| d.texts().iter().any(|x| x.contains(t));
    assert!(
        says(&d, "The stop element's radius is not used"),
        "{:?}",
        d.texts()
    );
    d.choose("Aperture type", 0, "Float by stop size");
    d.settle_rest();
    assert!(says(&d, "set by the stop element's radius"));
    assert!(!says(&d, "radius is not used"));
}

/// 面の並びの面を絞りにした系（.zmx から）は、その面の半直径でも切れうるので、使わないとは言わない
#[test]
fn flow_a_stop_surface_is_not_called_unused() {
    let mut d = Drive::quiet("stop surface", open(A0));
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    assert!(d.shown("Aperture type"));
    let t = d.texts();
    assert!(!t.iter().any(|x| x.contains("radius is not used")), "{t:?}");
}
