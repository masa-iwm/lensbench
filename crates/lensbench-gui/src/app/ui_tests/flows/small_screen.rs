//! 小さい画面: ノート（論理 1366×768）では図と結果を切り替えるか半分ずつ、半分の窓（1097×1234）と携帯（400×800）では
//! 1 区画ずつ。どちらでも、足す・選ぶ・値を変える・結果を見る、が一通りできる

use super::*;
use crate::layout::Area;
use lensbench_gui_base::frame::{Shown, Tier, View};

const NOTE: egui::Vec2 = egui::vec2(1366.0, 768.0);
const HALF: egui::Vec2 = egui::vec2(1097.0, 1234.0);
const PHONE: egui::Vec2 = egui::vec2(400.0, 800.0);

impl Drive {
    fn sized(flow: &'static str, args: Args, size: egui::Vec2) -> Drive {
        let mut d = Drive::quiet(flow, args);
        d.h.set_size(size);
        d.settle();
        d
    }

    fn center(&self) -> Option<Area> {
        self.app().areas_ui.placed.as_ref().expect("placed").center
    }

    fn results(&self) -> Shown {
        self.app().areas_ui.placed.as_ref().expect("placed").results
    }

    /// ボードの最後のカードの結果
    fn card_value(&self) -> Option<Value> {
        let c = &self.app().c.d;
        let id = c.lay.areas.cards.last()?.id;
        c.results.get(&id)?.value.clone()
    }

    /// 部品の全部が窓の中にあるか
    fn inside(&self, label: &str, size: egui::Vec2) {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let v = self.rects(&named(label, None));
        assert!(!v.is_empty(), "[{}] no {label}", self.flow);
        for r in v {
            assert!(
                screen.expand(0.5).contains_rect(r),
                "[{}] {label}: {r:?}",
                self.flow
            );
        }
    }
}

/// ノート: 図と結果が半分ずつ並ぶ → F8 で結果だけ → 図だけ（結果は帯）→ 解析を足すと帯に印 → 帯を押すと並ぶ。見出しの
/// 切り替えでも同じ。境を引きずると分ける割合だけが変わる。広い窓に戻すと全部並び、たたんだことになっていない
#[test]
fn flow_notebook_swaps_figure_and_results() {
    let mut d = Drive::sized("notebook", open("tests/refs/A0/system.zmx"), NOTE);
    assert_eq!(d.app().areas_ui.tier, Tier::Mid);
    assert_eq!(d.center(), Some(Area::Figure));
    let Shown::Open(w0) = d.results() else {
        panic!("{:?}", d.results())
    };
    let grip = d.find("Resize Results", None).center();
    d.drag(grip, grip - egui::vec2(56.0, 0.0));
    let Shown::Open(w1) = d.results() else {
        panic!("{:?}", d.results())
    };
    assert!((w1 - w0 - 56.0).abs() < 2.0, "{w0} → {w1}");
    assert!(d.app().c.s.frame.size.is_empty());
    d.double_click("Resize Results");
    assert_eq!(d.results(), Shown::Open(w0));
    // F8 で巡る
    d.hit(egui::Key::F8);
    assert_eq!(d.center(), Some(Area::Results));
    d.hit(egui::Key::F8);
    assert_eq!(d.center(), Some(Area::Figure));
    assert_eq!(d.results(), Shown::Strip { auto: true });
    d.add_analysis("Spot");
    assert!(d.app().areas_ui.marks.contains(&Area::Results));
    d.press("Open Results");
    assert!(d.results().is_open());
    assert!(d.app().areas_ui.marks.is_empty());
    // 見出しの切り替え。結果だけのときは結果の見出しに出る
    d.press("Results only");
    assert_eq!(d.center(), Some(Area::Results));
    d.press("Layout and results");
    assert!(d.results().is_open());
    d.press("Collapse Results");
    assert_eq!(d.app().c.s.frame.mid_view(), View::Figure);
    // 広い窓では見せ方に依らず全部並ぶ
    d.h.set_size(super::SIZE);
    d.settle();
    assert_eq!(d.app().areas_ui.tier, Tier::Wide);
    assert!(d.results().is_open());
    assert!(d.app().c.s.frame.folded.is_empty());
}

/// 半分の窓: 下のタブで 1 区画ずつ。レンズデータの値を変えると結果が変わり、構造は左から重ねて出て、外を押すと閉じる。
/// メニューは「☰」の 1 つ。解析を足すと結果に移る。Ctrl+Z で値が戻る
#[test]
fn flow_half_window_works_one_area_at_a_time() {
    let mut d = Drive::sized("half window", open("tests/refs/A0/system.zmx"), HALF);
    assert_eq!(d.app().areas_ui.tier, Tier::One);
    assert_eq!(d.center(), Some(Area::Figure));
    for a in Area::ALL {
        d.inside(&format!("Show {}", a.name()), HALF);
    }
    // メニューから解析を足すと、結果の区画に替わる
    d.menu(&["Analyses"]);
    d.expect("Aberrations", "the menu did not open");
    d.hit(egui::Key::Escape);
    d.add_analysis("Spot");
    assert_eq!(d.center(), Some(Area::Results));
    d.settle_rest();
    d.expect_result("spot");
    let before = d.card_value();
    assert!(before.is_some());
    // 表で厚みを変える
    d.press("Show Tables");
    assert_eq!(d.center(), Some(Area::Table));
    let doc = d.app().c.d.doc.project_now();
    d.press("Surface 2 Thickness");
    d.type_cell("3.21");
    d.settle_rest();
    assert_ne!(d.app().c.d.doc.project_now(), doc);
    d.press("Show Results");
    assert_ne!(d.card_value(), before);
    // 構造は重ねて出る。もう一度押すと閉じ、外を押しても閉じる
    d.press("Show Structure");
    assert_eq!(d.app().areas_ui.drawer, Some(Area::Structure));
    assert_eq!(d.center(), Some(Area::Results));
    d.press("Show Structure");
    assert_eq!(d.app().areas_ui.drawer, None);
    d.press("Show Structure");
    d.click_at(egui::pos2(HALF.x - 60.0, HALF.y - 200.0));
    assert_eq!(d.app().areas_ui.drawer, None);
    d.press("Show Settings");
    assert_eq!(d.center(), Some(Area::Settings));
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle_rest();
    assert_eq!(d.app().c.d.doc.project_now(), doc);
    // 書きかけの値は、キーで区画を替えても・下のタブを押しても入る
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    for (k, x) in [12.5, 13.5].into_iter().enumerate() {
        d.press("Go to Fields");
        d.press("Row 2 y [°]");
        d.h.event(egui::Event::Text(x.to_string()));
        d.h.run_steps(2);
        if k == 0 {
            d.hit(egui::Key::F8);
        } else {
            d.press("Show Results");
        }
        assert_eq!(d.center(), Some(Area::Results));
        let v = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
        assert_eq!(v["fields"]["points"][1][1], x, "{k}");
        d.press("Show Settings");
    }
    // キーで区画を回る・図と結果を行き来する
    d.hit(egui::Key::F6);
    assert_eq!(d.center(), Some(Area::Results));
    d.hit(egui::Key::F8);
    assert_eq!(d.center(), Some(Area::Figure));
    // 別の窓に出した区画のタブは、その窓を前に出すだけ
    d.press("Show Settings");
    d.press("Open Settings in a separate window");
    assert_eq!(d.center(), Some(Area::Figure));
    d.press("Show Settings");
    assert_eq!(d.center(), Some(Area::Figure));
    d.press("Close window");
    d.press("Show Settings");
    assert_eq!(d.center(), Some(Area::Settings));
}

/// 半分の窓で実行を始めると、進みと結果の出る区画に替わる。広い窓で結果をたたんでいれば帯に印
#[test]
fn flow_half_window_shows_the_run() {
    let args = || open("examples/projects/P6_states_focus_group.json");
    let mut d = Drive::sized("half window run", args(), HALF);
    // 変数が無くて回せなければ、設定が出る
    d.hit(egui::Key::F9);
    assert_eq!(d.center(), Some(Area::Settings));
    d.optimize_panel();
    assert_eq!(d.center(), Some(Area::Settings));
    d.hit(egui::Key::F9);
    assert_eq!(d.center(), Some(Area::Results));
    d.expect("Optimize #1", "no result");
    d.h.set_size(super::SIZE);
    d.settle();
    d.press("Collapse Results");
    d.hit(egui::Key::F9);
    assert!(d.app().areas_ui.marks.contains(&Area::Results));
}

/// 携帯の幅: 下のタブが幅に収まり、最後に触った区画から始まる。広げると枠に戻る
#[test]
fn flow_phone_shows_one_area() {
    let mut d = Drive::quiet("phone", open("tests/refs/A0/system.zmx"));
    d.press("Surface 2 Thickness");
    d.h.set_size(PHONE);
    d.settle();
    assert_eq!(d.center(), Some(Area::Table));
    let st = d.app().test_state();
    assert_eq!(st["narrow"], true, "{st}");
    for a in Area::ALL {
        d.inside(&format!("Show {}", a.name()), PHONE);
    }
    for a in [Area::Table, Area::Results, Area::Settings, Area::Figure] {
        d.press(&format!("Show {}", a.name()));
        assert_eq!(d.center(), Some(a));
    }
    d.h.set_size(super::SIZE);
    d.settle();
    let st = d.app().test_state();
    assert_eq!(st["narrow"], false, "{st}");
    assert!(st["tabs"].as_array().unwrap().is_empty(), "{st}");
}
