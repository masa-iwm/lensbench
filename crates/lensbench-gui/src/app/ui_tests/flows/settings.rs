//! 右の設定（設定の区画）は選んだ物に従う: 何も選ばなければシステムの設定、図で要素を選ぶと要素の欄、表で面を選ぶと
//! 面の詳細。戻るボタンで選択を外してシステムの設定に戻る

use super::*;
use crate::app::settings_ui::Shown;

const P5: &str = "examples/projects/P5_triplet_blocks.json";

/// 部品が 1 つも無くても、波長を先に決められる。足した部品の系はその波長で組む
#[test]
fn flow_set_the_wavelength_before_any_part() {
    let mut d = Drive::new("empty settings", Args::default());
    assert!(d.app().c.d.doc.view().is_empty());
    d.press("Go to Wavelengths");
    d.press("Row 1 Wavelengths [µm]");
    d.type_cell("0.6328");
    d.settle_rest();
    let first = |d: &Drive| d.app().c.d.doc.truth_ref().wavelengths.clone();
    let set = serde_json::to_value(first(&d)).unwrap();
    assert!(set.to_string().contains("0.6328"), "{set}");
    let (why, error) = d.last_status();
    assert!(!error, "{why}");
    d.press("+ Add a surface");
    d.settle_rest();
    assert_eq!(serde_json::to_value(first(&d)).unwrap(), set);
    let info = d.app().c.d.sys.info.clone().unwrap_or_default();
    assert!(
        info["wavelengths_um"].to_string().contains("0.6328"),
        "{info}"
    );
}

#[test]
fn flow_settings_follow_the_selection() {
    let mut d = Drive::new("settings", open(P5));
    assert_eq!(d.app().c.settings_shown(), Shown::System);
    // 何も選ばないとシステムの設定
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
        "Back to the system properties",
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
    d.press("Back to the system properties");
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

/// システムのプロパティの目次: 押した節が目次の下まで来て、たたんだ節は開く。目次は送っても残り、視野の表は
/// エリアの幅いっぱいに広がる
#[test]
fn flow_system_sections() {
    let mut d = Drive::new("system sections", open(P5));
    // 欄が区画に収まりきると視野の見出しまで送れないので、低い窓で
    d.h.set_size(egui::vec2(super::SIZE.x, 800.0));
    d.settle();
    assert_eq!(d.app().c.settings_shown(), Shown::System);
    let find = |d: &Drive, l: &str| d.rects(&named(l, None));
    let first = find(&d, "Go to Aperture and stop")[0];
    let toc = find(&d, "Go to Parameters")[0];
    // 節の見出し: 目次の下で、左の端がそろうもの
    let head = |d: &Drive, l: &str| {
        let mut v = find(d, l);
        v.retain(|r| r.top() >= toc.bottom() && (r.left() - first.left()).abs() < 30.0);
        *v.first().unwrap_or_else(|| panic!("no heading {l}"))
    };
    // 終わりのほうの節へ送ると頭の節は隠れ、視野へ戻すと見出しが目次のすぐ下に来る。目次は動かない
    d.press("Go to Catalogs and coatings");
    head(&d, "Catalogs and coatings");
    assert_eq!(find(&d, "Go to Parameters")[0], toc);
    d.press("Go to Fields");
    let r = head(&d, "Fields");
    // 送る所の端の薄れる帯にも掛からない
    let fade = d.h.ctx.global_style().spacing.scroll.fade.size;
    assert!(
        fade > 0.0 && r.top() >= toc.bottom() + fade,
        "{r:?} {toc:?}"
    );
    assert!(r.top() < toc.bottom() + 60.0, "{r:?} is far from {toc:?}");
    assert_eq!(find(&d, "Go to Parameters")[0], toc);
    d.expect("Field type", "the section is open");
    let at = head(&d, "Fields");
    d.click_at(egui::pos2(at.left() + 20.0, at.center().y));
    assert!(!d.shown("Field type"), "the section is still open");
    d.press("Go to Fields");
    d.expect("Field type", "the section did not open");
}

/// 欄が縦に収まらず縦のスクロールバーが出ていても、表の行の右端の「✖」は右の端まで押せる（バーが上に重ならない）
#[test]
fn flow_delete_button_is_clear_of_the_scroll_bar() {
    let mut d = Drive::quiet("delete at the edge", open(P5));
    // システムの設定が縦に収まらない大きさ
    d.h.set_size(egui::vec2(1280.0, 820.0));
    d.settle();
    let count = |d: &mut Drive| {
        let v = serde_json::to_value(d.h.state_mut().c.d.doc.truth()).unwrap();
        let n = |v: &Value| v.as_array().map_or(0, Vec::len);
        n(&v["wavelengths"]) + n(&v["fields"]["points"])
    };
    let n = count(&mut d);
    assert!(n > 2, "{n}");
    let r = d.target("the first ✖", named("✖", None), |v| {
        (0..v.len()).min_by(|&a, &b| v[a].top().total_cmp(&v[b].top()))
    });
    d.click_at(egui::pos2(r.right() - 1.0, r.center().y));
    assert_eq!(count(&mut d), n - 1, "{r:?}");
}
