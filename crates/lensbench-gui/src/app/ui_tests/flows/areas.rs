//! 区画の枠: たたむ・帯で開く・たたんだ区画にパネルを足すと印・境をドラッグ・ダブルクリックで既定・設定に覚える

use super::*;
use crate::layout::Area;
use lensbench_gui_base::frame::{Shown, STRIP};

impl Drive {
    /// 部品をダブルクリック
    pub(super) fn double_click(&mut self, label: &str) {
        let p = self.find(label, None).center();
        self.double_click_at(p);
    }

    /// 位置 p をダブルクリック
    pub(super) fn double_click_at(&mut self, p: egui::Pos2) {
        self.h.hover_at(p);
        // 前の押しから間を空ける（近いと 3 回目の押しに数えられてダブルクリックにならない）
        self.h.run_steps(40);
        // 試験の 1 フレームは 0.25 秒で、押しと離しは別のフレームになる。ダブルクリックの間を広げる
        self.h
            .ctx
            .options_mut(|o| o.input_options.max_double_click_delay = 2.0);
        for pressed in [true, false, true, false] {
            self.h.event(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            });
        }
        self.settle();
    }

    fn placed(&self, a: Area) -> Shown {
        self.app().areas_ui.placed.as_ref().expect("placed").get(a)
    }
}

/// 結果の区画をたたむ → 帯になる → 解析を足しても開かず帯に印 → 帯を押すと開いて印が消える。
/// 構造の区画の境を右へ引きずると広がり、ダブルクリックで既定に戻る。大きさとたたみは好みの設定に入る
#[test]
fn flow_areas_fold_and_resize() {
    let mut d = Drive::quiet("areas", open("tests/refs/A0/system.zmx"));
    assert!(d.placed(Area::Results).is_open());
    d.press("Collapse Results");
    assert!(d.app().c.s.frame.is_folded(Area::Results));
    assert_eq!(d.placed(Area::Results), Shown::Strip { auto: false });
    d.expect("Open Results", "the folded area shows its strip");
    // たたんだ区画に解析を足す: 開かずに帯に印
    d.add_analysis("Spot");
    assert!(d.app().c.s.frame.is_folded(Area::Results));
    assert!(d.app().areas_ui.marks.contains(&Area::Results));
    d.press("Open Results");
    assert!(d.placed(Area::Results).is_open());
    assert!(d.app().areas_ui.marks.is_empty());
    // 境を引きずる: 構造の区画が広がる
    let Shown::Open(w0) = d.placed(Area::Structure) else {
        panic!("structure is open")
    };
    let g = d.find("Resize Structure", None).center();
    d.drag(g, g + egui::vec2(120.0, 0.0));
    let Shown::Open(w1) = d.placed(Area::Structure) else {
        panic!("structure is open")
    };
    assert!((w1 - w0 - 120.0).abs() < 2.0, "{w0} → {w1}");
    assert!(d.app().c.s.frame.size.contains_key(&Area::Structure));
    // ダブルクリックで既定
    d.double_click("Resize Structure");
    assert!(d.app().c.s.frame.size.is_empty(), "{:?}", d.app().c.s.frame);
    // 好みの設定に入る（保存して読み直しても残る）
    d.press("Collapse Tables");
    let s = ron::to_string(&d.app().c.s).expect("settings");
    let back: crate::app::Settings = ron::from_str(&s).expect("settings");
    assert!(back.frame.is_folded(Area::Table));
}

/// ノート（論理 1366×768）でも、図の区画は最小の幅を残し、ほかの区画は開くか帯になる。半分の窓（1097 幅）では
/// 構造の区画をその場だけ帯にし（たたんだことにはしない）、帯を押すと図の上に重ねて開く（中のメニューを押しても閉じない）
#[test]
fn flow_areas_fit_small_windows() {
    let mut d = Drive::quiet("areas small", open("tests/refs/A0/system.zmx"));
    for (w, h) in [(1366.0, 768.0), (1097.0, 1234.0)] {
        d.h.set_size(egui::vec2(w, h));
        d.settle();
        let p = d.app().areas_ui.placed.clone().expect("placed");
        let sides = p.structure.extent() + p.settings.extent() + p.results.extent();
        assert!(
            sides + lensbench_gui_base::frame::FIGURE_MIN_W <= w,
            "{w}×{h}: {p:?}"
        );
    }
    assert_eq!(d.placed(Area::Structure), Shown::Strip { auto: true });
    assert!(!d.app().c.s.frame.is_folded(Area::Structure));
    d.press("Open Structure");
    assert_eq!(d.app().areas_ui.drawer, Some(Area::Structure));
    d.expect("Catalog", "the drawer shows the catalog");
    // 重ねた区画の中から開いたメニュー（区画の幅からはみ出す）を押しても閉じず、選んだ操作が効く: タブの右クリックの
    // メニューで別のウィンドウに出す
    let tab = d.find("Catalog", Some(egui::accesskit::Role::Tab)).center();
    d.h.hover_at(tab);
    for pressed in [true, false] {
        d.h.event(egui::Event::PointerButton {
            pos: tab,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
        d.h.run();
    }
    d.settle();
    let item = d.find("Move to separate window (another monitor)", None);
    // 区画の外にはみ出した所を押す
    let at = egui::pos2(item.right() - 4.0, item.center().y);
    assert!(at.x > STRIP + Area::Structure.min(), "{item:?}");
    d.click_at(at);
    assert!(
        d.app()
            .c
            .d
            .lay
            .windows
            .iter()
            .any(|w| matches!(w.pane.kind, crate::layout::Kind::Catalog)),
        "the catalog went to its own window"
    );
}

/// 結果の区画を別の窓に出す → 本体の枠で場所を取らず、窓（試験では本体の中の窓）にパネルが出る → 解析を足すと
/// その窓に入る → 「メインウィンドウに戻す」で戻る。図を出すと表が中央を埋める。出した区画と窓の大きさは設定に入る
#[test]
fn flow_areas_to_separate_window() {
    let mut d = Drive::quiet("areas window", open("tests/refs/A0/system.zmx"));
    d.press("Open Results in a separate window");
    assert!(d.app().c.s.frame.is_away(Area::Results));
    assert_eq!(d.placed(Area::Results), Shown::Away);
    d.expect("Back to main window", "the separate window has a way back");
    let n = |d: &Drive| d.app().c.d.lay.areas.cards.len();
    let before = n(&d);
    d.add_analysis("Spot");
    assert_eq!(
        n(&d),
        before + 1,
        "the new analysis goes to the results area"
    );
    let s = ron::to_string(&d.app().c.s).expect("settings");
    let back: crate::app::Settings = ron::from_str(&s).expect("settings");
    assert!(back.frame.is_away(Area::Results));
    assert!(back.frame.windows.contains_key(&Area::Results));
    d.press("Back to main window");
    assert!(!d.app().c.s.frame.is_away(Area::Results));
    assert!(d.placed(Area::Results).is_open());
    // 表をたたんでから図を出すと、表が中央に（たたんだ印は残すが見えている）
    d.press("Collapse Tables");
    d.press("Open Figure in a separate window");
    let p = d.app().areas_ui.placed.clone().expect("placed");
    assert_eq!(p.center, Some(Area::Table));
    assert_eq!(p.table, Shown::Away);
    // 中央を埋めている表はたたまない（たたむボタンが無い）。表のパネルを選んでも帯の印は付けない
    assert!(d.h.query_by_label("Collapse Tables").is_none());
    d.menu(&["Panels", "Lens Data"]);
    assert!(!d.app().areas_ui.marks.contains(&Area::Table));
    d.press("Back to main window");
    let p = d.app().areas_ui.placed.clone().expect("placed");
    assert_eq!(p.center, Some(Area::Figure));
    assert_eq!(p.table, Shown::Strip { auto: false });
    assert!(!d.app().areas_ui.marks.contains(&Area::Table));
}

/// 区画の見出しの印（別の窓へ・たたむ）は egui に同梱のフォントだけで出る（日本語のフォントに無い字だと、その PC では
/// 四角になる）
#[test]
fn area_icons_are_in_the_bundled_fonts() {
    use crate::app::frame_ui::{fold_icon, TO_WINDOW};
    let ctx = egui::Context::default();
    let _ = ctx.run_ui(Default::default(), |ui| {
        let id = egui::FontId::proportional(12.0);
        for s in Area::ALL.map(fold_icon).into_iter().chain([TO_WINDOW]) {
            assert!(ui.fonts_mut(|f| f.has_glyphs(&id, s)), "{s}");
        }
    });
}

/// 図の区画の「別の窓へ」は、同じ行の右端にあるタブの閉じるボタンにかぶらない
#[test]
fn flow_figure_window_button_clears_the_close_button() {
    let mut d = Drive::quiet("areas figure button", open("tests/refs/A0/system.zmx"));
    let b = d.find("Open Figure in a separate window", None);
    let right =
        super::SIZE.x - d.placed(Area::Results).extent() - d.placed(Area::Settings).extent();
    assert!(
        b.right() <= right - crate::app::frame_ui::DOCK_CLOSE,
        "{b:?} / {right}"
    );
    assert!(b.left() > right - 80.0, "{b:?} / {right}");
}
