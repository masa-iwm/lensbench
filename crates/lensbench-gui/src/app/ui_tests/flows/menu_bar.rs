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

/// マウスなしで: Alt（か F10）で上の帯へ移り、↓ で開いて「開く」を選ぶとファイルの窓が出る。← → で隣の名前、Esc で
/// 1 段ずつ戻り、帯に移る前の表のセルにキーが戻る
#[test]
fn flow_menu_bar_is_reached_by_alt_or_f10() {
    let z = root().join("examples/lenses/LB/PCX-100.zmx");
    for (key, small) in [(Key::AltLeft, false), (Key::F10, false), (Key::F10, true)] {
        let mut d = Drive::quiet("menu bar alt", open(P5));
        d.wide();
        let first = if small { "Menu" } else { "File" };
        if small {
            d.h.set_size(egui::vec2(900.0, 700.0));
            d.settle();
        }
        d.hit_key(key);
        assert!(d.focused(first), "{key:?}");
        if small {
            d.hit_key(Key::ArrowRight);
            assert!(d.focused(first), "there is only one name");
            d.hit_key(Key::ArrowDown);
            d.walk_to("File");
            d.hit_key(Key::ArrowRight);
        } else {
            d.hit_key(Key::ArrowLeft);
            assert!(d.focused("Help"));
            d.hit_key(Key::ArrowRight);
            d.hit_key(Key::ArrowRight);
            assert!(d.focused("Edit") && d.open_menus() == NONE);
            // 開いた後は隣のメニューへ。Esc で名前に、もう一度の Esc で元へ
            d.hit_key(Key::ArrowDown);
            assert_eq!(d.open_menus(), ON_EDIT);
            d.hit_key(Key::ArrowLeft);
            assert_eq!(d.open_menus(), ON_FILE);
            d.hit_key(Key::Escape);
            assert!(d.focused("File") && d.open_menus() == NONE);
            d.hit_key(Key::Escape);
            assert!(!d.focused("File"));
            d.hit_key(key);
            assert!(d.focused("File"));
            // もう一度のキーでも元へ
            d.hit_key(key);
            assert!(!d.focused("File"));
            d.hit_key(key);
            d.hit_key(Key::ArrowDown);
        }
        crate::files::answer_next(Some(z.clone()));
        d.walk_to("Open… (Ctrl+O)");
        d.hit_key(Key::Enter);
        d.settle_rest();
        let from = d.app().c.d.loc.doc_from.clone();
        assert_eq!(from.as_deref(), Some(&*z), "{key:?}");
        assert!(!d.focused(first), "the focus is back");
    }
}

/// 帯に移る前に表を使っていれば、Esc の後は表のキーが効く。帯にいる間の矢印では表のセルが動かない。ほかのキーと一緒の
/// Alt・押したまま引いた Alt・字を打っている間の Alt・窓を替えた Alt では移らない
#[test]
fn flow_alt_alone_goes_back_to_the_table() {
    let mut d = Drive::quiet("menu bar table", open(P5));
    d.wide();
    d.press("Surface 2 Thickness");
    let cur = |d: &Drive| d.app().c.d.p.ld.cur;
    let at = cur(&d);
    assert!(at.is_some());
    d.hit_key(Key::AltLeft);
    assert!(d.focused("File"));
    d.hit_key(Key::ArrowRight);
    assert_eq!(cur(&d), at);
    d.hit_key(Key::Escape);
    d.hit_key(Key::ArrowDown);
    assert_ne!(cur(&d), at, "the table has the keys again");
    // Alt+↑ は数の増減
    d.h.key_down(Key::AltLeft);
    d.h.key_press_modifiers(egui::Modifiers::ALT, Key::ArrowUp);
    d.h.key_up(Key::AltLeft);
    d.settle();
    assert!(!d.focused("File"));
    // 窓を替えた
    d.h.key_down(Key::AltLeft);
    d.h.event(egui::Event::WindowFocused(false));
    d.h.key_up(Key::AltLeft);
    d.settle();
    assert!(!d.focused("File"));
    // 字を打っている間（IME の切り替え）
    d.h.event(egui::Event::WindowFocused(true));
    d.press("Surface 2 Thickness");
    d.h.event(egui::Event::Text("5".into()));
    d.settle();
    assert!(d.h.ctx.text_edit_focused());
    d.hit_key(Key::AltLeft);
    assert!(d.h.ctx.text_edit_focused() && !d.focused("File"));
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

/// 帯に移っている間・そこからメニューを開いている間に、ほかのキーで開いた物はフォーカスを受け取る。パレットは打った字を
/// 受け、Esc で閉じて、帯に移る前の表に戻る
#[test]
fn flow_menu_bar_lets_other_keys_go() {
    let mut d = Drive::quiet("menu bar lets go", open(P5));
    d.wide();
    for down in [0, 1, 3] {
        let bar = |d: &mut Drive| {
            d.press("Surface 2 Thickness");
            d.hit_key(Key::F10);
            for _ in 0..down {
                d.hit_key(Key::ArrowDown);
            }
            assert_eq!(d.shown(FILE), down > 0);
        };
        bar(&mut d);
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::K);
        d.settle();
        let popup = egui::Popup::is_any_open(&d.h.ctx);
        assert!(d.app().palette.open && !popup, "{down}");
        assert!(d.h.ctx.text_edit_focused(), "{down}");
        d.h.event(egui::Event::Text("spot".into()));
        d.settle();
        assert!(d.h.ctx.text_edit_focused() && !d.focused("File"), "{down}");
        let typed = by().predicate(|n| n.is_focused() && n.value().is_some_and(|v| v == "spot"));
        assert!(d.h.query_all(typed).next().is_some(), "{down}: typed");
        d.hit_key(Key::Escape);
        assert!(!d.app().palette.open && !d.focused("File"), "{down}: Esc");
        let cur = d.app().c.d.p.ld.cur;
        d.hit_key(Key::ArrowDown);
        assert_ne!(d.app().c.d.p.ld.cur, cur, "{down}: the table has the keys");

        // 次のエリア・プロパティへ。続けた Esc で帯に戻らない
        for (m, k, props) in [
            (egui::Modifiers::NONE, Key::F6, false),
            (egui::Modifiers::ALT, Key::Enter, true),
        ] {
            bar(&mut d);
            d.h.state_mut().areas_ui.keyed = None;
            d.h.key_press_modifiers(m, k);
            d.settle();
            assert!(!d.focused("File") && !d.shown(FILE), "{down} {k:?}");
            let to = d.app().areas_ui.keyed;
            assert!(to.is_some(), "{down} {k:?}");
            assert!(!props || to == Some(crate::layout::Area::Settings));
            d.hit_key(Key::Escape);
            assert!(!d.focused("File"), "{down} {k:?}");
        }
    }
}

/// 「はい・いいえ」の確かめが出ている間は帯に移らない（Enter を「はい」と読むので、メニューを開くつもりの Enter が
/// 答えになる）。帯に移っている間に確かめが出たら、帯を離れる
#[test]
fn flow_menu_bar_waits_for_the_question() {
    use std::{cell::Cell, rc::Rc};
    let mut d = Drive::quiet("menu bar question", open(P5));
    d.wide();
    let ask = |d: &mut Drive| {
        let got = Rc::new(Cell::new(None));
        let g = got.clone();
        let c = &mut d.h.state_mut().c;
        c.ask("Question", "Sure?", move |_, yes| g.set(Some(yes)));
        d.settle();
        got
    };
    for key in [Key::F10, Key::AltLeft] {
        let got = ask(&mut d);
        d.hit_key(key);
        assert!(!d.focused("File") && d.app().c.d.ask.is_some(), "{key:?}");
        d.hit_key(Key::ArrowDown);
        assert!(d.open_menus() == NONE && got.get().is_none(), "{key:?}");
        d.hit_key(Key::Escape);
        assert_eq!(got.get(), Some(false), "{key:?}");
        // 答えた後は移れる
        d.hit_key(key);
        assert!(d.focused("File"), "{key:?}");
        d.hit_key(Key::ArrowDown);
        let got = ask(&mut d);
        assert!(!d.focused("File") && d.open_menus() == NONE, "{key:?}");
        d.hit_key(Key::Escape);
        assert_eq!(got.get(), Some(false), "{key:?}");
        assert!(!d.focused("File"), "{key:?}");
    }
}

/// チェックの付く項目を選んでもメニューは開いたまま（区画の表示などを続けて切り替えられる）。印の無い項目と、1 つを選ぶ項目
/// （丸の印）は選ぶと閉じる
#[test]
fn flow_menu_bar_marked_items_keep_the_menu_open() {
    let mut d = Drive::quiet("menu marked items", open(P5));
    d.wide();
    d.press_role("View", Role::Button);
    assert!(d.shown("Show timings"));
    d.press("Show timings");
    assert!(d.shown("Show timings"), "a marked item closed the menu");
    d.press("Show timings");
    assert!(d.shown("Show timings"), "a second press closed the menu");
    // 1 つを選ぶ項目は、親のメニューまで閉じる（テーマ。次のクリックが、メニューを閉じるのに使われない）
    d.press("Theme");
    d.press("Light");
    assert!(!d.shown("Show timings"), "the theme left the menu open");
    // 印の無い項目は閉じる（ファイルの「新規」）
    d.press_role("File", Role::Button);
    d.press(FILE);
    assert!(!d.shown(FILE), "an unmarked item left the menu open");
}

/// アクセントカラーの自由な色は、メニューの中で横に開き、触ってもメニューが閉じない
#[test]
fn flow_menu_bar_custom_accent_color_opens_in_the_menu() {
    let mut d = Drive::quiet("menu accent color", open(P5));
    d.wide();
    d.press_role("View", Role::Button);
    d.press("Theme");
    d.press("Custom color");
    assert!(d.shown("Show timings"), "the menu closed");
    d.press_role("R", Role::SpinButton);
    assert!(
        d.shown("Show timings"),
        "a press in the picker closed the menu"
    );
}
