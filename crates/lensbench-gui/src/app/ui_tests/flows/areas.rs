//! 区画の枠: たたむ・帯で開く・たたんだ区画にパネルを足すと印・境をドラッグ・ダブルクリックで既定・設定に覚える

use super::*;
use crate::layout::Area;
use lensbench_gui_base::frame::Shown;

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
    d.wide();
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
    let g = d.find("Resize Tree", None).center();
    d.drag(g, g + egui::vec2(120.0, 0.0));
    let Shown::Open(w1) = d.placed(Area::Structure) else {
        panic!("structure is open")
    };
    assert!((w1 - w0 - 120.0).abs() < 2.0, "{w0} → {w1}");
    assert!(d.app().c.s.frame.size.contains_key(&Area::Structure));
    // ダブルクリックで既定
    d.double_click("Resize Tree");
    assert!(d.app().c.s.frame.size.is_empty(), "{:?}", d.app().c.s.frame);
    // 好みの設定に入る（保存して読み直しても残る）
    d.press("Collapse Tables");
    let s = ron::to_string(&d.app().c.s).expect("settings");
    let back: crate::app::Settings = ron::from_str(&s).expect("settings");
    assert!(back.frame.is_folded(Area::Table));
}

/// ノート（論理 1366×768）でも、図の区画は最小の幅を残し、ほかの区画は開くか帯になる。幅 1280 より狭ければ
/// 構造の区画をその場だけ帯にし（たたんだことにはしない）、帯を押すと図の上に重ねて開く（中のメニューを押しても閉じない）
#[test]
fn flow_areas_fit_small_windows() {
    let mut d = Drive::quiet("areas small", open("tests/refs/A0/system.zmx"));
    for (w, h) in [(1366.0, 768.0), (1200.0, 800.0)] {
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
    d.press("Open Tree");
    assert_eq!(d.app().areas_ui.drawer, Some(Area::Structure));
    d.expect(
        "Open Parts in a separate window",
        "the drawer shows the parts",
    );
    // 重ねた区画の中から開いた一覧（区画の外へはみ出しうる）を押しても閉じない
    d.press("Open Parts in a separate window");
    assert!(
        (d.app().c.d.lay.away()).any(|p| matches!(p.kind, crate::layout::Kind::Catalog)),
        "the parts went to their own window"
    );
    assert_eq!(d.app().areas_ui.drawer, Some(Area::Structure));
    d.expect("Show the window", "the area says where the panel is");
    d.press("Close window");
    assert!(d.app().c.d.lay.wins.is_empty());
    assert!(d.app().c.d.lay.areas.structure.is_some());
}

/// 結果の区画を別の窓に出す → 本体の枠で場所を取らず、窓（試験では本体の中の窓）にパネルが出る → 解析を足すと
/// その窓に入る → 窓の × で戻る。図を出すと表が中央を埋める。出した区画と窓の大きさは設定に入る
#[test]
fn flow_areas_to_separate_window() {
    let mut d = Drive::quiet("areas window", open("tests/refs/A0/system.zmx"));
    d.side_by_side();
    d.press("Open Results in a separate window");
    assert!(d.app().c.s.frame.is_away(Area::Results));
    assert_eq!(d.placed(Area::Results), Shown::Away);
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
    d.press("Close window");
    assert!(!d.app().c.s.frame.is_away(Area::Results));
    assert!(d.placed(Area::Results).is_open());
    // 表をたたんでから図を出すと、表が中央に（たたんだ印は残すが見えている）
    d.press("Collapse Tables");
    d.press("Open Layout in a separate window");
    let p = d.app().areas_ui.placed.clone().expect("placed");
    assert_eq!(p.center, Some(Area::Table));
    assert_eq!(p.table, Shown::Away);
    // 中央を埋めている表はたたまない（たたむボタンが無い）。表のパネルを選んでも帯の印は付けない
    assert!(d.h.query_by_label("Collapse Tables").is_none());
    d.menu(&["View", "Tables", "Lens Data"]);
    assert!(!d.app().areas_ui.marks.contains(&Area::Table));
    d.press("Close window");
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

/// 区画の見出しは 1 行: 図・設定・構造・結果の区画にタブの行が無く、タブは表の区画だけ。固定のパネルに閉じる・足すの印が無い
#[test]
fn flow_only_the_table_area_has_tabs() {
    let mut d = Drive::quiet("areas heads", open("tests/refs/A0/system.zmx"));
    d.side_by_side();
    let tabs: Vec<_> = (d.h)
        .query_all_by_role(egui::accesskit::Role::Tab)
        .filter_map(|n| n.accesskit_node().label())
        .collect();
    assert_eq!(tabs, ["Lens Data", "States", "Notices"]);
    // 見出しは区画の上の縁から 1 行（図の右端の印が図の区画の上の 24 px に入る）
    let head = crate::app::frame_ui::HEAD;
    let top = d.find("Collapse Properties", None).center().y;
    for n in [
        "Open Layout in a separate window",
        "Open Properties in a separate window",
        "Collapse Tree",
        "Collapse Results",
    ] {
        assert!((d.find(n, None).center().y - top).abs() < head / 2.0, "{n}");
    }
}

/// 見出しのダブルクリックでその区画だけを枠いっぱいに広げ、もう一度・Esc・ほかの区画のパネルを選ぶと戻る。設定には
/// 残らない。表はタブのダブルクリックで
#[test]
fn flow_double_click_on_the_head_enlarges_the_area() {
    let mut d = Drive::quiet("areas enlarge", open("tests/refs/A0/system.zmx"));
    d.side_by_side();
    let frame = d.app().c.s.frame.clone();
    let head = d
        .find("Open Layout in a separate window", None)
        .left_center()
        - egui::vec2(120.0, 0.0);
    d.double_click_at(head);
    assert_eq!(d.app().areas_ui.zoomed, Some(Area::Figure));
    let p = d.app().areas_ui.placed.clone().expect("placed");
    assert_eq!(p.center, Some(Area::Figure));
    assert_eq!(p.results, Shown::Away);
    assert!(d.h.query_by_label("Collapse Results").is_none());
    d.key(egui::Key::Escape);
    assert_eq!(d.app().areas_ui.zoomed, None);
    assert!(d.placed(Area::Results).is_open());
    // 表: タブのダブルクリック、戻すのは印
    let tab = d
        .find("Lens Data", Some(egui::accesskit::Role::Tab))
        .center();
    d.double_click_at(tab);
    assert_eq!(d.app().areas_ui.zoomed, Some(Area::Table));
    d.press("Restore Tables");
    assert_eq!(d.app().areas_ui.zoomed, None);
    // 広げている間にほかの区画のパネルを選ぶと戻る
    let ctx = d.h.ctx.clone();
    d.h.state_mut().dispatch(&ctx, Msg::TogglePalette);
    d.settle();
    d.type_enter("Enlarge area: Results");
    assert_eq!(d.app().areas_ui.zoomed, Some(Area::Results));
    d.menu(&["View", "Tables", "Lens Data"]);
    assert_eq!(d.app().areas_ui.zoomed, None);
    assert_eq!(d.app().c.s.frame, frame, "nothing is remembered");
}

/// 表の区画を割ってレンズデータとマルチコンフィグを並べる（広い窓では左右）→ 片方で選んだ要素の行がもう片方でも
/// 選ばれる → 割り方は作業の保存に残る → 1 つに戻す
#[test]
fn flow_split_tables_follow_one_selection() {
    let mut d = Drive::quiet(
        "areas split",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    d.wide();
    d.press("Split the tables in two");
    assert!(d.app().c.d.lay.areas.table_split());
    let tab = |d: &mut Drive, n: &str| d.find(n, Some(egui::accesskit::Role::Tab));
    let (l, m) = (tab(&mut d, "Lens Data"), tab(&mut d, "States"));
    assert!((l.top() - m.top()).abs() < 1.0 && m.left() > l.right());
    // 状態の表で群 G3 の移動の行を選ぶ → レンズデータでも G3 のブロック
    d.press("Row 2 wide");
    assert_eq!(d.app().c.d.p.sel.group(), Some("G3"));
    assert_eq!(d.app().c.d.p.ld.sel.as_deref(), Some("G3"));
    // ほかで別の群を選んだ後は、同じ行を押し直しても・同じ行の別の列でも戻る
    for cell in ["Row 2 wide", "Row 2 mid"] {
        let g2 = lensbench_docedit::selection::Pick::Group("G2".into());
        d.h.state_mut().c.d.p.sel.choose(g2);
        d.settle();
        assert_eq!(d.app().c.d.p.sel.group(), Some("G2"));
        // 右の列は表の幅で切れているので、見えている左の端を押す
        let r = d.find(cell, None);
        d.click_at(r.left_center() + egui::vec2(12.0, 0.0));
        assert_eq!(d.app().c.d.p.sel.group(), Some("G3"), "{cell}");
    }
    // 行を動かしても選んだ物はそのまま。その後の矢印は移った先の行を選ぶ
    let m = Modifiers::COMMAND | Modifiers::SHIFT;
    d.h.key_press_modifiers(m, egui::Key::ArrowUp);
    d.settle();
    assert_eq!(d.app().c.d.p.states_sheet.cur().map(|c| c.0), Some(0));
    assert_eq!(
        d.app().c.d.p.sel.group(),
        Some("G3"),
        "after moving the row"
    );
    d.h.key_press(egui::Key::ArrowDown);
    d.settle();
    assert_eq!(d.app().c.d.p.sel.group(), Some("G2"), "after the arrow key");
    let s = ron::to_string(&d.app().c.d.lay).expect("layout");
    let back: crate::layout::Layout = ron::from_str(&s).expect("layout");
    assert!(back.areas.table_split());
    d.press("Put the tables back in one row of tabs");
    assert!(!d.app().c.d.lay.areas.table_split());
}

/// 表のタブを区画の右端へ引くと割れ、見出しの印の一覧から 1 枚だけを別の窓に出せる（× で元の並びに戻る）
#[test]
fn flow_drag_a_tab_to_split_and_open_one_table_in_a_window() {
    let mut d = Drive::quiet("areas tabs", open("tests/refs/A0/system.zmx"));
    d.wide();
    let from = d.find("States", Some(egui::accesskit::Role::Tab)).center();
    let right =
        super::SIZE.x - d.placed(Area::Results).extent() - d.placed(Area::Settings).extent();
    d.drag(from, egui::pos2(right - 30.0, from.y + 150.0));
    assert!(d.app().c.d.lay.areas.table_split());
    d.press("Open Tables in a separate window");
    d.press_role("States", egui::accesskit::Role::Button);
    assert_eq!(d.app().c.d.lay.wins.len(), 1);
    assert!(!d.app().c.d.lay.areas.table_split());
    d.expect("+ State", "the states table is in the window");
    d.press("Close window");
    assert!(d.app().c.d.lay.wins.is_empty());
    assert!(d.app().c.d.lay.areas.table_split(), "back where it was");
}

/// 区画の境の線は、境に重ねて出した窓の下に描く（窓の上に透けない）
#[test]
fn flow_dividers_stay_under_the_windows() {
    fn walk(s: &egui::Shape, f: &mut dyn FnMut(&egui::Shape)) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, f)),
            s => f(s),
        }
    }
    let mut d = Drive::quiet("dividers", open("tests/refs/A0/system.zmx"));
    d.wide();
    d.press("Open Parts in a separate window");
    let x = d.find("Resize Tree", None).center().x;
    // 描く順の番号: 境の線の最後と、窓の中の一覧の見出し
    let head = lensbench_gui_model::catalog::LensCol::Efl.label();
    let (mut line, mut text) = (None, None);
    for (i, c) in d.h.output().shapes.iter().enumerate() {
        walk(&c.shape, &mut |s| match s {
            egui::Shape::LineSegment { points: [a, b], .. }
                if (a.x - x).abs() < 0.6 && (b.x - x).abs() < 0.6 && (a.y - b.y).abs() > 200.0 =>
            {
                line = Some(i)
            }
            egui::Shape::Text(t) if t.galley.text().starts_with(head) => text = Some(i),
            _ => {}
        });
    }
    assert!(line.is_some() && line < text, "{line:?} {text:?}");
}

/// どのワークスペースでも、ライト・ダークとも、何も塗っていない所にテーマの地の色が見える（ウィンドウを消す色が黒だと、
/// ライトのテーマの暗い字が読めなくなる）。区画の地は塗らずに消した色を見せる（塗ると GPU の無い所の描画が重い）
#[test]
fn flow_bare_ground_shows_the_theme_color() {
    fn solid(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<egui::Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| solid(s, clip, out)),
            egui::Shape::Rect(r) if r.fill.is_opaque() => {
                out.push(r.rect.intersect(clip).expand(1.0))
            }
            _ => {}
        }
    }
    /// 送る欄の端の、透明へ変わる四角
    fn fades(s: &egui::Shape) -> bool {
        match s {
            egui::Shape::Vec(v) => v.iter().any(fades),
            egui::Shape::Mesh(m) => {
                let clear = |v: &&egui::epaint::Vertex| v.color == egui::Color32::TRANSPARENT;
                m.vertices.len() == 4 && m.vertices.iter().filter(clear).count() == 2
            }
            _ => false,
        }
    }
    let mut d = Drive::quiet(
        "ground",
        open("examples/projects/P6_states_focus_group.json"),
    );
    d.wide();
    for mode in [Mode::Light, Mode::Dark] {
        for space in [Space::Build, Space::Evaluate] {
            let msgs = &mut d.h.state_mut().c.msgs;
            msgs.push(Msg::Theme(mode));
            msgs.push(Msg::Space(space));
            d.settle();
            let mut v = vec![];
            for c in &d.h.output().shapes {
                solid(&c.shape, c.clip_rect, &mut v);
            }
            let screen = d.h.ctx.content_rect();
            let (nx, ny) = (screen.width() as usize / 4, screen.height() as usize / 2);
            let at = |i: usize, k: usize| {
                screen.min + egui::vec2(i as f32 * 4.0 + 1.5, k as f32 * 2.0 + 0.75)
            };
            let bare = (0..nx * ny)
                .map(|n| at(n % nx, n / nx))
                .find(|&p| !v.iter().any(|r| r.contains(p)));
            assert!(bare.is_some(), "[ground] {mode:?} {space:?}: painted twice");
            // 送る欄の端は、塗っていなくても地の色へ薄れる
            assert!(
                d.h.output().shapes.iter().any(|c| fades(&c.shape)),
                "[ground] {mode:?} {space:?}: no fade"
            );
            let vis = &d.h.ctx.global_style().visuals;
            assert_eq!(vis.dark_mode, mode == Mode::Dark);
            let clear = eframe::App::clear_color(d.app(), vis);
            let ground = vis.window_fill();
            assert!(ground.is_opaque(), "[ground] {mode:?}");
            assert_eq!(clear, ground.to_normalized_gamma_f32(), "[ground] {mode:?}");
        }
    }
}
