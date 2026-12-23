//! 上の帯のメニュー: 1 つ開いている間は、← → かポインタで隣のメニューに移る

use super::*;
use egui::accesskit::Role;
use egui::Key;

const P5: &str = "examples/projects/P5_triplet_blocks.json";

const FILE: &str = "New (Ctrl+N)";
const EDIT: &str = "Reverse";
const HELP: &str = "Keyboard shortcuts (F1)";

impl Drive {
    fn hit_key(&mut self, k: Key) {
        self.h.key_press(k);
        self.settle();
    }

    fn at(&mut self, menu: &str) -> egui::Pos2 {
        self.find(menu, Some(Role::Button)).center()
    }

    fn point(&mut self, p: egui::Pos2) {
        self.h.hover_at(p);
        self.settle();
    }

    /// 見えているメニュー（項目 1 つずつで見る）
    fn open_menus(&self) -> [bool; 3] {
        [FILE, EDIT, HELP].map(|t| self.shown(t))
    }
}

const ON_FILE: [bool; 3] = [true, false, false];
const ON_EDIT: [bool; 3] = [false, true, false];
const ON_HELP: [bool; 3] = [false, false, true];
const NONE: [bool; 3] = [false; 3];

/// ファイルを押して開く → → で編集 → ← 2 回でヘルプ（端は反対の端へ）→ ポインタを載せるとそのメニュー。どれも押し直さない
#[test]
fn flow_menu_bar_moves_to_the_next_menu() {
    let mut d = Drive::quiet("menu bar", open(P5));
    d.wide();
    d.press_role("File", Role::Button);
    assert_eq!(d.open_menus(), ON_FILE);
    d.hit_key(Key::ArrowRight);
    assert_eq!(d.open_menus(), ON_EDIT, "the pointer still rests on File");
    d.hit_key(Key::ArrowLeft);
    assert_eq!(d.open_menus(), ON_FILE);
    d.hit_key(Key::ArrowLeft);
    assert_eq!(d.open_menus(), ON_HELP);
    let edit = d.at("Edit");
    d.point(edit);
    assert_eq!(d.open_menus(), ON_EDIT);
    let file = d.at("File");
    d.point(file);
    assert_eq!(d.open_menus(), ON_FILE);
    // 開いた名前を押すと閉じ、載せるだけでは開かない。閉じた後のキーでも開かない
    d.click_at(file);
    assert_eq!(d.open_menus(), NONE);
    d.point(edit);
    d.hit_key(Key::Space);
    d.hit_key(Key::ArrowDown);
    assert_eq!(d.open_menus(), NONE);
}

/// 帯の上を続けて動かしても（コマごとに違う名前の上）、止めた所のメニューになる。メニューが替わったコマの移動も落とさない
#[test]
fn flow_menu_bar_follows_a_moving_pointer() {
    let mut d = Drive::quiet("menu bar sweep", open(P5));
    d.wide();
    d.press_role("File", Role::Button);
    let [file, edit, view, help] = ["File", "Edit", "View", "Help"].map(|m| d.at(m));
    let sweeps: [(&[egui::Pos2], [bool; 3]); 4] = [
        (&[edit, view, help], ON_HELP),
        (&[view, edit, file], ON_FILE),
        (&[view, help], ON_HELP),
        (&[edit, file], ON_FILE),
    ];
    for (way, want) in sweeps {
        for &p in way {
            d.h.hover_at(p);
            d.h.step();
        }
        d.settle();
        assert_eq!(d.open_menus(), want, "{way:?}");
    }
}

/// 項目の上の ← → も隣のメニューへ。子のメニューのある項目の → は子へ、子の中の ← は戻る、子の中の → は隣のメニューへ。
/// Esc は 1 段ずつ閉じ、Enter は項目を選ぶ
#[test]
fn flow_menu_bar_keys_reach_submenus() {
    let mut d = Drive::quiet("menu bar keys", open(P5));
    d.wide();
    d.press_role("View", Role::Button);
    let p = d.at("View") + egui::vec2(0.0, 600.0);
    d.point(p);
    let sub = "Workspace";
    let child = "Evaluate (Ctrl+2)";
    d.walk_to(sub);
    d.hit_key(Key::ArrowRight);
    assert!(d.shown(child));
    d.hit_key(Key::ArrowDown);
    d.hit_key(Key::ArrowLeft);
    assert!(d.shown(sub) && !d.shown(child), "back to the parent");
    d.hit_key(Key::ArrowRight);
    d.hit_key(Key::Escape);
    assert!(d.shown(sub) && !d.shown(child), "Esc closes one level");
    d.walk_to(sub);
    d.hit_key(Key::ArrowRight);
    d.hit_key(Key::ArrowRight);
    assert_eq!(d.open_menus(), ON_HELP, "from the submenu to the next menu");
    assert!(!d.shown(child));
    d.hit_key(Key::ArrowLeft);
    d.walk_to(sub);
    d.hit_key(Key::ArrowRight);
    d.hit_key(Key::ArrowDown);
    d.hit_key(Key::Enter);
    assert_eq!(d.app().c.s.space, Space::Evaluate);
    d.hit_key(Key::Escape);
    d.hit_key(Key::Escape);
    assert!(!d.shown(sub));
}

/// 「☰」にまとめた形でも、キーだけで子のメニューの項目へ行ける
#[test]
fn flow_small_menu_works_by_keys() {
    let mut d = Drive::quiet("small menu", open(P5));
    d.h.set_size(egui::vec2(900.0, 700.0));
    d.settle();
    d.press_role("Menu", Role::Button);
    let p = egui::pos2(850.0, 650.0);
    d.point(p);
    d.walk_to("Edit");
    d.hit_key(Key::ArrowRight);
    assert!(d.shown(EDIT));
    d.hit_key(Key::ArrowLeft);
    assert!(!d.shown(EDIT) && d.shown("Edit"));
    d.walk_to("File");
    d.hit_key(Key::ArrowRight);
    assert!(d.focused(FILE));
    let docs = d.app().c.d.doc.rev;
    d.hit_key(Key::Enter);
    assert_ne!(d.app().c.d.doc.rev, docs);
}

impl Drive {
    fn focused(&self, label: &str) -> bool {
        let want = label.to_owned();
        let f = by().predicate(move |n| n.is_focused() && n.label().is_some_and(|l| l == want));
        self.h.query_all(f).next().is_some()
    }

    /// ↓ で項目 label まで行く
    fn walk_to(&mut self, label: &str) {
        for _ in 0..60 {
            if self.focused(label) {
                return;
            }
            self.hit_key(Key::ArrowDown);
        }
        panic!("[{}] ↓ never reaches {label:?}", self.flow);
    }
}
