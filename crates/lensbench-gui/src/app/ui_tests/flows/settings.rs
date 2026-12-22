//! 右の設定（設定の区画）は選んだ物に従う: 何も選ばなければシステムの設定、図で要素を選ぶと要素の欄、表で面を選ぶと
//! 面の詳細。戻るボタンで選択を外してシステムの設定に戻る

use super::*;
use crate::app::settings_ui::Shown;

const P5: &str = "examples/projects/P5_triplet_blocks.json";

#[test]
fn flow_settings_follow_the_selection() {
    let mut d = Drive::new("settings", open(P5));
    assert_eq!(d.app().c.settings_shown(), Shown::System);
    // 何も選ばないと系の要約。切り替えでシステムの設定（片方だけ描く）
    assert!(
        !d.shown("ZPL macros"),
        "the summary and the system settings are both drawn"
    );
    d.press("Show the system settings");
    d.expect(
        "ZPL macros",
        "the settings show the system settings with nothing selected",
    );
    // 図で要素を選ぶ: 右に要素の欄（図の下には出さない）
    let id = d.app().c.d.doc.view().ids()[0].clone();
    d.select_element(&id);
    assert_eq!(d.app().c.settings_shown(), Shown::Element);
    d.expect("Element no.", "the settings show the element settings");
    d.expect(
        "Back to the system settings",
        "the element settings have a way back",
    );
    assert!(
        !d.shown("ZPL macros"),
        "the system settings are still shown"
    );
    // 表で面を押す: 右に面の詳細
    d.press_where("the thickness of surface 2", |l| l == "Surface 2 Thickness");
    assert_eq!(d.app().c.settings_shown(), Shown::Surface(2));
    d.expect(
        "Tilt/decenter before the surface",
        "the settings show the surface details",
    );
    // 図で、面の入っている同じ要素を押し直しても要素の欄に戻る
    let same = d.app().c.d.p.sel.elem().expect("an element").to_string();
    d.select_element(&same);
    assert_eq!(d.app().c.settings_shown(), Shown::Element);
    d.press_where("the thickness of surface 2", |l| l == "Surface 2 Thickness");
    assert_eq!(d.app().c.settings_shown(), Shown::Surface(2));
    // 図で別の要素を選ぶと要素の欄
    let other = d.app().c.d.doc.view().ids()[1].clone();
    d.select_element(&other);
    assert_eq!(d.app().c.settings_shown(), Shown::Element);
    // 戻る: 選択を外してシステムの設定
    d.press("Back to the system settings");
    assert!(d.app().c.d.p.sel.is_empty());
    assert_eq!(d.app().c.settings_shown(), Shown::System);
    d.expect("ZPL macros", "the settings are back to the system settings");
    // 図で 1 つ目の要素を選んだまま、表で別の要素の面を直に押す: 選んだ要素は変わるが、右は押した面
    d.select_element(&id);
    let (last, row) = {
        let c = &d.app().c;
        let view = c.d.doc.view();
        let ids = view.ids();
        let spans = crate::lens_data::elem_spans(
            &view.span_ids(),
            &c.d.sys.elem_blocks,
            view.lead_stop,
            &c.d.sys.ld_rows,
        );
        let k = ids.len() - 1;
        (
            ids[k].clone(),
            spans[k].expect("the last element has surfaces")[0],
        )
    };
    let label = format!("Surface {row} Thickness");
    d.press_where("a surface of the last element", move |l| l == label);
    assert_eq!(d.app().c.d.p.sel.elem(), Some(last.as_str()));
    assert_eq!(d.app().c.settings_shown(), Shown::Surface(row));
    // その要素のブロックをたたむと、右は面でなく要素の欄
    d.press_where("the block view", |l| l == "Blocks");
    d.h.state_mut().c.d.p.ld.open.remove(&last);
    d.settle();
    assert!(d.app().c.d.p.ld.cur_folded);
    assert_eq!(d.app().c.settings_shown(), Shown::Element);
}
