//! 右の設定の数と字の欄: 決めたときだけ文書に書く。Esc でやめると元の値のまま（元に戻すの段も増えない）、読めない字と
//! 範囲の外は、別の数に直さずに理由を出して断る（面の表の升と同じ）

use super::*;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};

const P5: &str = "examples/projects/P5_triplet_blocks.json";

/// 欄: 要素の欄か（でなければシステム）・役割・名前
const FIELDS: [(bool, Role, &str); 6] = [
    (true, Role::SpinButton, "Decenter x"),
    (true, Role::SpinButton, "Gap after"),
    (true, Role::TextInput, "Air"),
    (false, Role::TextInput, "Name"),
    (false, Role::SpinButton, "Entrance pupil diameter [mm]"),
    (false, Role::SpinButton, "Temperature"),
];

impl Drive {
    /// 欄を押して中身を text に打ち替え、決めずに止める
    fn retype(&mut self, role: Role, name: &str, text: &str) {
        let r = self.find(name, Some(role));
        self.click_at(r.center());
        self.h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        self.h.event(Event::Text(text.into()));
        self.h.run_steps(3);
        assert!(self.h.ctx.text_edit_focused(), "{name}");
    }

    fn last_status(&self) -> (String, bool) {
        let s = &self.app().c.d.status;
        (s.text.clone(), s.error)
    }
}

fn start(elem: bool) -> Drive {
    let mut d = Drive::quiet("settings text", open(P5));
    if elem {
        let ids = d.view_ids();
        d.select_element(&ids[0]);
    }
    d
}

#[test]
fn flow_escape_in_the_settings_keeps_the_value() {
    for (elem, role, name) in FIELDS {
        let mut d = start(elem);
        let was = d.doc_text();
        for text in ["7.5", "1,5", "x"] {
            d.retype(role, name, text);
            assert_eq!(d.doc_text(), was, "{name}: written while typing {text}");
            d.h.key_press(Key::Escape);
            d.settle();
            assert!(!d.h.ctx.text_edit_focused(), "{name}");
            assert_eq!(d.doc_text(), was, "{name}: {text}");
            assert!(!d.app().c.can_undo(true), "{name}: {text}");
            assert!(!d.last_status().1, "{name}: {:?}", d.last_status());
        }
    }
}

/// 数でない字・範囲の外は、Enter なら欄に残って理由が出て、欄を離れると元の値に戻って下の行に理由が出る
#[test]
fn flow_unreadable_numbers_in_the_settings_are_refused() {
    let nums = FIELDS.iter().filter(|f| f.1 == Role::SpinButton);
    for &(elem, role, name) in nums {
        let mut d = start(elem);
        let was = d.doc_text();
        let mut texts = vec!["1,5", "2*3", "nan", "inf", "1e999"];
        if name.starts_with("Entrance") {
            texts.extend(["20000", "0", "-7.5"]);
        }
        for text in texts {
            d.retype(role, name, text);
            d.h.key_press(Key::Enter);
            d.settle();
            assert!(d.h.ctx.text_edit_focused(), "{name}: {text}");
            let t = d.texts();
            let why = |t: &String| t.contains(text) && t.contains("Esc to cancel");
            assert!(t.iter().any(why), "{name}: {text}: {t:?}");
            d.h.key_press(Key::Tab);
            d.settle();
            assert_eq!(d.doc_text(), was, "{name}: {text}");
            assert!(!d.app().c.can_undo(true), "{name}: {text}");
            let (why, error) = d.last_status();
            assert!(error && why.contains(text), "{name}: {text}: {why}");
        }
        // 直した数は 1 段で入る
        d.retype(role, name, "7.5");
        d.h.key_press(Key::Enter);
        d.settle();
        assert!(d.doc_text().contains("7.5"), "{name}");
        d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        d.settle();
        assert_eq!(d.doc_text(), was, "{name}");
    }
}

/// 打ちかけのまま、ほかを押す・保存などのキーを押すと、打った値で決まる
#[test]
fn flow_half_typed_settings_are_written_when_left() {
    for (elem, role, name) in FIELDS.iter().filter(|f| f.2 != "Air") {
        for key in [
            None,
            Some((Modifiers::NONE, Key::F5)),
            Some((Modifiers::COMMAND, Key::T)),
        ] {
            let mut d = start(*elem);
            let id = d.app().c.d.id;
            d.retype(*role, name, "7.25");
            match key {
                Some((m, k)) => d.h.key_press_modifiers(m, k),
                None => d.press("Workspace: Design"),
            }
            d.settle();
            assert!(d.text_of(id).contains("7.25"), "{name}: {key:?}");
        }
    }
}

/// 要素の後ろの媒質: カタログに無い名前と、屈折率でない数は入らない
#[test]
fn flow_unknown_glass_in_the_settings_is_refused() {
    let mut d = start(true);
    let was = d.doc_text();
    for text in ["abc", "0"] {
        d.retype(Role::TextInput, "Air", text);
        d.h.key_press(Key::Enter);
        d.settle();
        assert!(d.h.ctx.text_edit_focused(), "{text}");
        d.h.key_press(Key::Escape);
        d.settle();
        assert_eq!(d.doc_text(), was, "{text}");
    }
    d.retype(Role::TextInput, "Air", "1.33");
    d.h.key_press(Key::Enter);
    d.settle();
    assert!(d.doc_text().contains("1.33"));
    assert!(!d.last_status().1, "{:?}", d.last_status());
}
