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

    pub(super) fn last_status(&self) -> (String, bool) {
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

/// たたんだブロックの行の変えられない升に打つと、開けば変えられることを下の行に出す
#[test]
fn flow_typing_in_a_folded_row_tells_to_open_the_block() {
    let mut d = Drive::quiet("folded", open(P5));
    let last = d.app().c.d.sys.ld_blocks[0].surfs.clone();
    let last = last[last.len() - 1];
    d.press_role("Blocks", Role::Button);
    let was = d.doc_text();
    // たたんだ行で変えられるのは後の間隔だけ。左の曲率半径の升へ
    d.press(&format!("Surface {last} Thickness"));
    d.h.key_press(Key::ArrowLeft);
    d.settle();
    assert!(d.app().c.d.p.ld.cur_folded);
    d.type_cell("5");
    assert_eq!(
        d.last_status(),
        ("Open the block to change its surfaces".to_string(), true)
    );
    assert_eq!(d.doc_text(), was);
}

/// 無いガラス・ありえない値・無いパラメータの断りは画面の言葉で、内部の言葉や一時ファイルの場所を出さない
#[test]
fn flow_refusals_are_in_the_words_of_the_screen() {
    let mut d = start(true);
    for (name, text) in [
        ("Decenter x", "1e30"),
        ("Tilt x", "400"),
        ("Tilt x", "nan"),
        ("Gap after", "1e999"),
    ] {
        let was = d.doc_text();
        d.retype(Role::SpinButton, name, text);
        d.press_row("System");
        let (why, error) = d.last_status();
        assert!(error && why.contains(text), "{name} {text}: {why}");
        assert_eq!(d.doc_text(), was, "{name} {text}");
        let ids = d.view_ids();
        d.select_element(&ids[0]);
    }
    for text in ["abc", "5"] {
        d.h.state_mut().c.add_param(text.into());
        d.settle();
        let (why, error) = d.last_status();
        let want = format!("{text} is not a parameter of this system");
        assert!(error && why.starts_with(&want), "{why}");
    }
    // 画面は 1 つずつ（錠を持つ）
    drop(d);
    let mut d = Drive::quiet("no system", Args::default());
    d.h.state_mut().c.add_param("abc".into());
    d.settle();
    assert_eq!(
        d.last_status().0,
        "Open or build a system first, then add the parameter"
    );
}

impl Drive {
    /// 欄を押して、text を 1 字ずつ打つ（決めずに止める）
    fn type_slowly(&mut self, name: &str, text: &str) {
        let r = self.find(name, Some(Role::TextInput));
        self.click_at(r.center());
        for c in text.chars() {
            self.h.event(Event::Text(c.into()));
            self.settle();
            assert!(self.h.ctx.text_edit_focused(), "{name}: {text}: {c}");
        }
    }
}

/// 空の欄に 1 字ずつ打っても、決めた字がそのまま値になる（途中の「0」は断られる値、「1」は上に行が増える値）
#[test]
fn flow_an_empty_field_takes_the_whole_text() {
    // 検出器の露光時間
    for (text, want) in [("0.001", 0.001), ("1000", 1000.0)] {
        let mut d = Drive::new("exposure", open(P5));
        d.menu(&["System", "Aperture and stop"]);
        d.press("Detector");
        d.press("Camera");
        d.press("Exposure");
        let was = d.doc_text();
        d.type_slowly("Exposure time", text);
        assert_eq!(d.doc_text(), was, "written while typing {text}");
        d.h.key_press(Key::Escape);
        d.settle();
        assert_eq!(d.doc_text(), was, "{text}");
        d.type_slowly("Exposure time", text);
        d.h.key_press(Key::Enter);
        d.settle();
        let v: Value = serde_json::from_str(&d.doc_text()).unwrap();
        let cam = v["blocks"].as_array().unwrap().last().unwrap();
        assert_eq!(cam["exposure_s"], json!(want), "{cam}");
    }
    // 実行の設定。決めた後も次の欄のフォーカスは残り、打ちかけのまま回しても打った値で回る
    let trials = |d: &Drive| d.app().c.d.p.tol.set.get("trials").cloned();
    for way in ["Tab", "F9", "button"] {
        let mut d = Drive::new("trials", open(P5));
        d.menu(&["Run", "Tolerance"]);
        d.type_slowly("Trials", "12");
        assert_eq!(trials(&d), None, "{way}");
        match way {
            "Tab" => {
                d.h.key_press(Key::Tab);
                d.settle();
                assert!(d.h.ctx.text_edit_focused(), "{way}");
            }
            "F9" => {
                d.h.key_press(Key::F9);
                d.settle();
            }
            _ => d.press("▶ Tolerance (F9)"),
        }
        assert_eq!(trials(&d).as_deref(), Some("12"), "{way}");
        if way != "Tab" {
            let runs = &d.app().c.d.p.runs;
            let run = runs.shown(crate::app::RunKind::Tolerance).expect("no run");
            assert_eq!(run.params["trials"], json!(12), "{way}");
        }
    }
}
