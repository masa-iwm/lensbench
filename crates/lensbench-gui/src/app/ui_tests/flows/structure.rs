//! 構造の木: 木で選ぶと図・表・右の設定が従い、図で選ぶと木が従う。群・状態・光束・機構部品・経路の外の要素、キーだけの操作

use super::*;
use crate::app::settings_ui::Shown;
use lensbench_docedit::selection::Pick;

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P16: &str = "examples/projects/P16_twyman_green.json";
const P17: &str = "examples/projects/P17_zoom_three_groups.json";
const P19: &str = "examples/projects/P19_tube_cage.json";
const P20: &str = "examples/projects/P20_mach_zehnder.json";

/// 木の行 name（読み上げの名前の全部か、説明の前まで）
fn row(name: &str) -> Match {
    let (name, head) = (name.to_owned(), format!("{name} — "));
    std::rc::Rc::new(move |l: &str, r| {
        r == egui::accesskit::Role::TreeItem && (l == name || l.starts_with(&head))
    })
}

impl Drive {
    fn tree_row(&mut self, name: &str) -> egui::Rect {
        self.target(&format!("tree row {name:?}"), row(name), |v| {
            (!v.is_empty()).then_some(0)
        })
    }

    pub(super) fn press_row(&mut self, name: &str) {
        let r = self.tree_row(name);
        self.click_at(r.center());
        // 次に押す行がダブルクリックに数えられないよう間を空ける
        self.h.run_steps(8);
    }

    fn open_row(&mut self, name: &str) {
        let p = self.tree_row(name).center();
        self.double_click_at(p);
    }

    fn row_shown(&self, name: &str) -> bool {
        !self.rects(&row(name)).is_empty()
    }

    fn elem(&self) -> Option<&str> {
        self.app().c.d.p.sel.elem()
    }

    /// 木の今の行の名前
    fn cursor(&self) -> Option<String> {
        let t = &self.app().c.d.p.tree;
        t.cursor().map(|k| t.tree().nodes[k].name.clone())
    }

    fn key(&mut self, k: egui::Key) {
        self.h.key_press(k);
        self.settle();
    }
}

/// 木で要素を選ぶ → 図・表・右の設定がその要素に。図で選ぶ → 木の行が従う。ダブルクリックで表の面、システムの行で選択を外す
#[test]
fn flow_structure_selects_everywhere() {
    let mut d = Drive::quiet("structure", open(P5));
    let ids = d.app().c.d.doc.view().ids();
    let (a, b) = (ids[0].clone(), ids[1].clone());
    d.press_row(&b);
    assert_eq!(d.elem(), Some(b.as_str()));
    assert_eq!(d.app().c.d.p.combo_view.sel(), Some(1));
    assert_eq!(d.app().c.settings_shown(), Shown::Element);
    assert_eq!(d.app().c.d.p.ld.sel.as_deref(), Some(b.as_str()));
    d.select_element(&a);
    assert_eq!(d.cursor().as_deref(), Some(a.as_str()));
    // キーだけで: 木の中の行を押した後は矢印で次の要素、Enter で表の面、Esc で外す
    d.press_row(&a);
    d.key(egui::Key::ArrowDown);
    assert_eq!(d.elem(), Some(b.as_str()));
    d.key(egui::Key::Escape);
    assert!(d.app().c.d.p.sel.is_empty());
    assert_eq!(d.cursor().as_deref(), Some(b.as_str()));
    // 見出しを閉じると要素の行が隠れ、図で選ぶと開く
    d.press("Collapse Elements");
    assert!(!d.row_shown(&a));
    d.select_element(&a);
    assert!(d.row_shown(&a));
    d.press_row("System");
    assert!(d.app().c.d.p.sel.is_empty());
    assert_eq!(d.app().c.settings_shown(), Shown::System);
    // Delete で消すと木からも消える
    d.press_row(&b);
    d.key(egui::Key::Delete);
    assert!(!d.app().c.d.doc.view().ids().contains(&b));
    assert!(!d.row_shown(&b));
    // 消した後も近くの行から続けられる
    assert_eq!(d.cursor().as_deref(), Some(ids[2].as_str()));
}

/// Shift+F10 で開いた欄からロックし、Esc では欄だけ閉じて選択は残る。欄の「面を見る」で表がその要素の面に来る
#[test]
fn flow_structure_keyboard_menu() {
    let mut d = Drive::quiet("structure menu", open(P5));
    let id = d.app().c.d.doc.view().ids()[1].clone();
    d.press_row(&id);
    let menu = |d: &mut Drive| {
        d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
        d.settle();
    };
    menu(&mut d);
    d.expect(
        "Show the surfaces in the lens data",
        "Shift+F10 opens the menu",
    );
    d.key(egui::Key::Escape);
    assert!(!d.shown("Show the surfaces in the lens data"));
    assert_eq!(d.elem(), Some(id.as_str()));
    let was = d.app().c.d.doc.gui_view().is_locked(&id);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
    d.settle();
    assert_ne!(d.app().c.d.doc.gui_view().is_locked(&id), was);
    menu(&mut d);
    d.press("Show the surfaces in the lens data");
    assert!(!d.shown("Show the surfaces in the lens data"));
    // 表はその要素のブロックの中
    assert_eq!(d.app().c.d.p.ld.scope, std::slice::from_ref(&id));
    assert_eq!(d.elem(), Some(id.as_str()));
}

/// 群を選ぶ → 右は群の欄、図は群の要素を目立たせる。機構部品を選ぶと要素の選択は外れる
#[test]
fn flow_structure_groups_and_parts() {
    let mut d = Drive::quiet("structure group", open(P17));
    d.press_row("G2");
    assert_eq!(d.app().c.d.p.sel.group(), Some("G2"));
    assert_eq!(d.app().c.settings_shown(), Shown::Group);
    assert!(!d.app().c.d.p.combo_view.group.is_empty());
    let head = by().predicate(|n| n.value().is_some_and(|v| v == "Group G2"));
    assert!(
        d.h.query_all(head).next().is_some(),
        "the settings are not headed by the group"
    );
    // 状態の行を押すと計算する状態が変わる
    d.press_row("State tele");
    assert_eq!(d.app().c.d.doc.gui_view().state.as_deref(), Some("tele"));
    drop(d);
    let mut d = Drive::quiet("structure part", open(P19));
    d.press_row("L1");
    d.press_row("tube");
    assert_eq!(d.app().c.d.p.sel.mech(), Some("tube"));
    assert_eq!(d.elem(), None);
}

/// 今の経路の外の要素: 押しただけでは何も変わらず、ダブルクリックで通る状態に替えて選ぶ
#[test]
fn flow_structure_reaches_other_arm() {
    let mut d = Drive::quiet("structure arm", open(P16));
    d.press_row("State test arm");
    d.press_row("M_REF");
    assert_eq!(d.elem(), None);
    assert_eq!(
        d.app().c.d.doc.gui_view().state.as_deref(),
        Some("test arm")
    );
    d.open_row("M_REF");
    assert_eq!(
        d.app().c.d.doc.gui_view().state.as_deref(),
        Some("reference arm")
    );
    assert_eq!(d.elem(), Some("M_REF"));
    drop(d);
    // 光束: 押すと選び、ダブルクリックで計算する光束に
    let mut d = Drive::quiet("structure beam", open(P20));
    d.press_row("Beam arm R");
    assert_eq!(d.app().c.d.p.sel.pick(), &Pick::Beam("arm R".into()));
    d.open_row("Beam arm R");
    assert_eq!(d.app().c.d.doc.gui_view().beam.as_deref(), Some("arm R"));
}
