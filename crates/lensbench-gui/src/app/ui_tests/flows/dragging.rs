//! 引いて動かす量と、表のセルの Tab

use super::*;
use egui::{Event, Key, Modifiers, PointerButton};

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P19: &str = "examples/projects/P19_tube_cage.json";
const P6: &str = "examples/projects/P6_states_focus_group.json";

impl Drive {
    /// 押したままにする
    fn hold_at(&mut self, at: egui::Pos2) {
        self.h.hover_at(at);
        self.h.run_steps(1);
        self.left_button(at, true);
        self.h.run_steps(1);
    }

    fn left_button(&mut self, pos: egui::Pos2, pressed: bool) {
        self.h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        });
    }

    /// 数の欄 label を、修飾キー m のまま横に dx 点引く
    fn pull_field(&mut self, label: &str, m: Modifiers, dx: f32) {
        let at = self
            .find(label, Some(egui::accesskit::Role::SpinButton))
            .center();
        self.h.event(Event::ModifiersChanged(m));
        self.drag(at, at + egui::vec2(dx, 0.0));
        self.h.event(Event::ModifiersChanged(Modifiers::NONE));
        self.settle();
    }

    /// 表のセル label を押す。同じ名前のセル（視野と波長の表の重み）があれば下の表の方
    fn press_cell(&mut self, label: &str) {
        let r = self.target(label, named(label, None), |v| v.len().checked_sub(1));
        self.click_at(r.center());
    }

    /// 表のセル label に見えている字（同じ名前のセルは [`Drive::press_cell`] と同じ方）
    pub(super) fn cell_value(&self, label: &str) -> String {
        let l = label.to_string();
        let n = self
            .h
            .query_all(by().predicate(move |n| n.label().is_some_and(|x| x == l)))
            .last()
            .expect("the cell");
        n.accesskit_node().value().unwrap_or_default()
    }

    fn air(&self, k: usize) -> f64 {
        self.app().c.d.doc.view().air(k).expect("a gap")
    }

    /// 要素 id の偏心 y
    fn decenter_y(&self, id: &str) -> f64 {
        let v = serde_json::to_value(self.app().c.d.doc.truth_ref()).unwrap();
        let of = |b: &Value| (b["id"] == id).then(|| b["decenter"][1].as_f64());
        let b = v["blocks"].as_array().unwrap();
        b.iter().find_map(of).expect(id).unwrap_or(0.0)
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// 後ろの間隔は、値の桁が違う要素でも同じ量だけ動く。Shift で 10 倍、Ctrl で 1/10
#[test]
fn flow_gaps_drag_by_the_same_amount() {
    let mut d = Drive::quiet("gap drag", open(P5));
    let ids = d.view_ids();
    for (k, x) in [(0, 16.25), (1, 4.7)] {
        d.select_element(&ids[k]);
        d.type_into("Gap after", 0, &x.to_string());
        for (m, by) in [
            (Modifiers::NONE, 0.8),
            (Modifiers::SHIFT, 8.0),
            (Modifiers::COMMAND, 0.08),
        ] {
            let was = d.air(k);
            d.pull_field("Gap after", m, 80.0);
            assert!(close(d.air(k) - was, by), "{x} {m:?}: {was} {}", d.air(k));
        }
    }
}

/// 自作レンズの厚みも、間隔と同じ量
#[test]
fn flow_thickness_drags_by_the_same_amount() {
    for t in [4.0, 14.0] {
        let mut d = Drive::quiet("thickness drag", open(P19));
        d.select_element("L1");
        d.type_into("Thickness", 0, &t.to_string());
        d.pull_field("Thickness", Modifiers::NONE, 80.0);
        let want = format!("{}", t + 0.8);
        let doc = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
        let blocks = doc["blocks"].as_array().unwrap();
        let l1 = blocks.iter().find(|b| b["id"] == "L1").unwrap().to_string();
        assert!(l1.contains(&want), "{want}: {l1}");
    }
}

/// 偏心は 0 から引いても、桁が変わっても同じ速さ
#[test]
fn flow_decenter_drags_from_zero() {
    let mut d = Drive::quiet("decenter drag", open(P5));
    let id = d.view_ids()[0].clone();
    d.select_element(&id);
    assert_eq!(d.decenter_y(&id), 0.0);
    for want in [0.6, 1.2] {
        d.pull_field("Decenter y", Modifiers::NONE, 60.0);
        assert!(close(d.decenter_y(&id), want), "{}", d.decenter_y(&id));
    }
}

/// 面の欄（開口・チルト/偏心）の数を引く: 組み直しの間も欄は消えず、値は引いた量どおりに増え、元に戻すは 1 段で引く前に戻る
#[test]
fn flow_surface_fields_drag_smoothly() {
    let mut d = Drive::quiet("surface field drag", open("tests/refs/A0/system.zmx"));
    d.press("Surface 2 Radius");
    d.choose("Aperture", 0, "Circular aperture");
    d.type_into("Min radius", 0, "1.5");
    d.press("Tilt/decenter before the surface");
    d.settle();
    for (label, from, name) in [
        ("Min radius", 1.5, "aperture Min radius"),
        ("Tilt/decenter before dy", 0.0, "Tilt/decenter before dy"),
    ] {
        let doc = |d: &Drive| serde_json::from_str::<Value>(&d.doc_text()).unwrap();
        let was = doc(&d);
        let steps = d.app().c.undo_list(true).len();
        let field = |d: &Drive| {
            let hit = by().predicate(move |n| {
                n.role() == egui::accesskit::Role::SpinButton
                    && n.label().is_some_and(|x| x == label)
            });
            let n = d.h.query_all(hit).next();
            let n = n.unwrap_or_else(|| panic!("{label} is gone"));
            let v = n.accesskit_node().numeric_value().expect("a number");
            (n.rect().center(), v)
        };
        let (at, x) = field(&d);
        assert!(close(x, from), "{label}: {x}");
        d.hold_at(at);
        let mut last = x;
        for k in 1..=60 {
            d.h.hover_at(at + egui::vec2(2.0 * k as f32, 0.0));
            // 途中で計算が追いつく場合と追いつかない場合を混ぜる
            if k % 7 == 0 {
                d.settle();
            } else {
                d.h.run_steps(1);
            }
            let (_, x) = field(&d);
            assert!(x >= last, "{label} {k}: {last} → {x}");
            last = x;
        }
        d.left_button(at + egui::vec2(120.0, 0.0), false);
        d.settle();
        // 1 点 0.01。egui は約 6 点動くまでドラッグと見なさない
        let (_, x) = field(&d);
        assert!((x - from - 1.2).abs() < 0.08, "{label}: {x}");
        let list = d.app().c.undo_list(true);
        assert_eq!(list.len(), steps + 1, "{label}: {list:?}");
        let title = &list[0].title;
        assert!(title.ends_with(&format!("{name}: {from} → {x}")), "{title}");
        d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        d.settle();
        assert_eq!(doc(&d), was, "{label}");
        assert!(close(field(&d).1, from), "{label}");
    }
}

/// 図の要素を Shift を押して引くと、偏心は引いた向きにだけ変わり、最後の値は押したときの縮尺で測った距離になる。動かした
/// 要素で図の範囲が広がっても、引いている間は縮尺が変わらない
#[test]
fn flow_decenter_in_the_figure_follows_the_pointer() {
    let mut d = Drive::new("figure decenter drag", open(P5));
    let id = d.view_ids()[0].clone();
    let from = d.app().c.d.p.combo_view.mid(0).expect("drawn");
    // 光軸の上のつかみ所を避けて、玉の少し下
    let from = from + egui::vec2(0.0, 6.0);
    let s = d.app().c.d.p.combo_view.scale();
    d.h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    d.hold_at(from);
    let mut last = 0.0;
    for k in 1..=20 {
        d.h.hover_at(from - egui::vec2(0.0, 12.0 * k as f32));
        // 途中で計算が追いつく場合と追いつかない場合を混ぜる
        if k % 3 == 0 {
            d.settle();
        } else {
            d.h.run_steps(1);
        }
        let y = d.decenter_y(&id);
        assert!(y >= last, "{k}: {last} → {y}");
        assert!(close(d.app().c.d.p.combo_view.scale(), s), "{k}");
        last = y;
    }
    let want = 240.0 / s;
    assert!((last - want).abs() < 0.011, "{last} {want}");
    let to = from - egui::vec2(0.0, 240.0);
    d.left_button(to, false);
    d.h.event(Event::ModifiersChanged(Modifiers::NONE));
    d.settle();
    assert_eq!(d.decenter_y(&id), last);
    // 離すと、図の全体が収まるように取り直す
    assert!(d.app().c.d.p.combo_view.scale() < s);
}

/// 結果の区画が見えていない窓でも、引いている間・矢印キーで動かしている間に結果が届いて、図の上の RMS に変更前との差が
/// 出ても、ドラッグとキーが切れない
#[test]
fn flow_results_do_not_end_a_drag_in_the_figure() {
    let mut d = Drive::new("figure drag with key values", open(P5));
    d.h.set_size(egui::vec2(1097.0, 1234.0));
    d.settle_rest();
    d.go_to(crate::layout::Area::Figure);
    let has_change = |d: &Drive| {
        let t = d.texts();
        let at = t.iter().position(|t| t == "RMS, field 2");
        t[at.expect("the RMS above the figure") + 2].starts_with(['+', '-'])
    };
    assert!(!has_change(&d));
    let id = d.view_ids()[0].clone();
    let from = d.app().c.d.p.combo_view.mid(0).expect("drawn") + egui::vec2(0.0, 6.0);
    d.h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    d.hold_at(from);
    let mut last = 0.0;
    for k in 1..=3 {
        d.h.hover_at(from - egui::vec2(0.0, 20.0 * k as f32));
        d.settle_rest();
        let y = d.decenter_y(&id);
        assert!(y > last, "{k}: {last} → {y}");
        last = y;
    }
    assert!(has_change(&d));
    d.left_button(from - egui::vec2(0.0, 60.0), false);
    d.h.event(Event::ModifiersChanged(Modifiers::NONE));
    d.settle_rest();
    d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    d.settle_rest();
    // キーも、差が出た後の 2 回目から効く
    let p = d.app().c.d.p.combo_view.mid(0).expect("drawn");
    d.click_at(p + egui::vec2(0.0, 6.0));
    d.go_to(crate::layout::Area::Figure);
    last = d.decenter_y(&id);
    for k in 1..=3 {
        d.h.key_press(Key::ArrowUp);
        d.settle_rest();
        let y = d.decenter_y(&id);
        assert!(y > last, "key {k}: {last} → {y}");
        last = y;
    }
}

/// 選んだだけのセルの Tab・Shift+Tab は、表の外の部品へフォーカスを移さず、隣のセルへ移る。続けて押しても、書き換えを Tab で
/// 決めた後でも同じ
#[test]
fn flow_tab_moves_between_cells() {
    let a0 = "tests/refs/A0/system.zmx";
    // 文書・押すタブ・押すセル・右隣のセル
    let cases = [
        (a0, None, "Surface 2 Radius", "Surface 2 Thickness"),
        (a0, None, "Row 2 x [°]", "Row 2 y [°]"),
        (a0, None, "Row 1 Wavelengths [µm]", "Row 1 Weight"),
        (P6, Some("States"), "Row 1 far", "Row 1 near"),
    ];
    for (file, tab, left, right) in cases {
        let mut d = Drive::quiet("tab in a table", open(file));
        if let Some(t) = tab {
            d.press_role(t, egui::accesskit::Role::Tab);
        }
        let tab = |d: &mut Drive, m: Modifiers| {
            d.h.key_press_modifiers(m, Key::Tab);
            d.settle();
            let f = d.h.ctx.memory(|m| m.focused());
            assert_eq!(f, None, "{left}: focus left the table");
        };
        let write = |d: &mut Drive, cell: &str, x: &str| {
            assert!(!d.doc_text().contains(x), "{cell}");
            d.type_cell(x);
            assert!(d.doc_text().contains(x), "{cell}: {}", d.doc_text());
        };
        let value = |d: &Drive, l: &str| d.cell_value(l);
        d.press_cell(left);
        tab(&mut d, Modifiers::NONE);
        write(&mut d, right, "0.7531");
        assert!(
            value(&d, right).contains("0.753"),
            "{right}: {}",
            value(&d, right)
        );
        d.press_cell(right);
        tab(&mut d, Modifiers::SHIFT);
        write(&mut d, left, "0.6431");
        assert!(value(&d, left).contains("0.643"), "{left}");
        // 書き換えて Tab で決め、続けて Shift+Tab で戻る
        d.press_cell(left);
        d.h.event(Event::Text("0.5231".into()));
        d.h.run_steps(2);
        tab(&mut d, Modifiers::NONE);
        tab(&mut d, Modifiers::SHIFT);
        write(&mut d, left, "0.4231");
        assert!(value(&d, left).contains("0.423"), "{left}");
    }
}

/// レンズデータの行の端の Tab は次の行の頭へ、Shift+Tab は前の行の端へ。Esc で選びをやめると、Tab は表の外へ
#[test]
fn flow_tab_wraps_rows_and_escape_leaves() {
    let mut d = Drive::quiet("tab wraps", open("tests/refs/A0/system.zmx"));
    d.press("Surface 2 Radius");
    let cur = |d: &Drive| d.app().c.d.p.ld.cur_cell().expect("a cell");
    let start = cur(&d);
    let mut n = 0;
    while cur(&d).0 == start.0 {
        d.h.key_press(Key::Tab);
        d.h.run_steps(2);
        n += 1;
        assert!(n < 40, "no next row");
    }
    assert_eq!(cur(&d).0, start.0 + 1);
    for _ in 0..n {
        d.h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
        d.h.run_steps(2);
    }
    assert_eq!(cur(&d), start);
    d.h.key_press(Key::Escape);
    d.h.run_steps(2);
    d.h.key_press(Key::Tab);
    d.h.run_steps(2);
    assert!(d.h.ctx.memory(|m| m.focused()).is_some());
}

/// セルを選んだまま確かめの窓を開くと、Tab は窓のボタンへ移り、下の表は動かない。窓を閉じると表のキーに戻る。
/// 右クリックの欄が開いている間も表は動かない
#[test]
fn flow_tab_leaves_the_table_under_a_window() {
    let mut d = Drive::quiet("tab under a window", open("tests/refs/A0/system.zmx"));
    let cur = |d: &Drive| d.app().c.d.p.ld.cur_cell().expect("a cell");
    d.right_click("Surface 2 Radius");
    let at = cur(&d);
    for k in 0..3 {
        d.h.key_press(Key::Tab);
        d.h.run_steps(3);
        assert_eq!(cur(&d), at, "menu {k}");
    }
    d.h.key_press(Key::Escape);
    d.h.run_steps(3);
    d.press("Surface 3 Radius");
    d.type_cell("77.25");
    d.press("Surface 2 Radius");
    let at = cur(&d);
    d.h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    d.settle();
    assert!(d.shown("Save and close"));
    for k in 0..3 {
        d.h.key_press(Key::Tab);
        d.h.run_steps(3);
        assert!(d.h.ctx.memory(|m| m.focused()).is_some(), "{k}");
        assert_eq!(cur(&d), at, "{k}");
    }
    // 窓を閉じると、また表のキーになる
    d.h.key_press(Key::Escape);
    d.h.run_steps(3);
    assert!(!d.shown("Save and close"));
    while d.h.ctx.memory(|m| m.focused()).is_some() {
        d.h.key_press(Key::Escape);
        d.h.run_steps(2);
    }
    d.h.key_press(Key::Tab);
    d.h.run_steps(3);
    assert_ne!(cur(&d), at);
}

/// 面の欄を出したまま元に戻す・やり直すと、欄の値は解析より先に頼む（直す前は面の表の返事の後に頼み、先に頼んだ解析が全部
/// 終わるまで前の値のままだった）。同じ面を 2 度は頼まない
#[test]
fn flow_undo_reads_the_surface_fields_before_the_analyses() {
    let mut d = Drive::quiet("undo surface field", open("tests/refs/A0/system.zmx"));
    d.add_analysis("Spot");
    d.press("Surface 2 Radius");
    d.choose("Aperture", 0, "Circular aperture");
    d.type_into("Min radius", 0, "1.5");
    d.type_into("Min radius", 0, "2.5");
    d.settle();
    let min = |d: &Drive| {
        let v = d.app().c.d.p.ld.insp.data.clone().expect("the fields");
        (v.0, v.1["data"]["ap"].to_string())
    };
    let late = min(&d);
    for back in [true, false] {
        let was = min(&d);
        d.h.state_mut().c.d.sent.clear();
        d.h.state_mut().c.msgs.push(Msg::Undo(back, 1));
        d.settle();
        assert_ne!(min(&d), was, "back {back}");
        let sent = d.app().c.d.sent.clone();
        let at = |f: &dyn Fn(&Tag) -> bool| sent.iter().position(f);
        let read = at(&|t| matches!(t, Tag::SurfData(_))).expect("the fields are read again");
        let ana = at(&|t| matches!(t, Tag::Analyze(_))).expect("the spot is computed again");
        assert!(read < ana, "back {back}: {sent:?}");
        let n = sent
            .iter()
            .filter(|t| matches!(t, Tag::SurfData(_)))
            .count();
        assert_eq!(n, 1, "back {back}: {sent:?}");
    }
    assert_eq!(min(&d), late);
}
