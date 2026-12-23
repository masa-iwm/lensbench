//! 欄に書いている途中のキーの操作: パネル・文書・作業の場を替えても、保存・計算・閉じるでも、書いた値で決まってから当たる

use super::*;
use crate::app::windows::WinKey;
use crate::layout::Area;
use egui::{Key, Modifiers, ViewportCommand};

const A0: &str = "tests/refs/A0/system.zmx";
const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;

/// 書きかけの欄（表のセル・プロパティの視野の表）
const CELLS: [&str; 2] = ["Surface 2 Thickness", "Row 2 y [°]"];

impl Drive {
    /// 欄を開いて text を打ち、決めずに止める
    fn half_type(&mut self, cell: &str, text: &str) {
        if cell.starts_with("Row") {
            self.press("Go to Fields");
        }
        self.press(cell);
        self.h.event(egui::Event::Text(text.into()));
        self.h.run_steps(2);
        assert!(self.h.ctx.text_edit_focused(), "{cell}");
        assert!(!self.doc_text().contains(text), "{cell}");
    }

    /// 窓の × を押した後の数フレームに、閉じることについて窓へ頼んだこと
    fn close_asks(&mut self) -> Vec<ViewportCommand> {
        let v = &mut self.h.input_mut().viewports;
        let root = v.get_mut(&egui::ViewportId::ROOT).unwrap();
        root.events.push(egui::ViewportEvent::Close);
        let mut out = Vec::new();
        for _ in 0..5 {
            self.h.step();
            let root = &self.h.output().viewport_output[&egui::ViewportId::ROOT];
            let asks = root
                .commands
                .iter()
                .filter(|c| matches!(c, ViewportCommand::Close | ViewportCommand::CancelClose));
            out.extend(asks.cloned());
        }
        out
    }

    /// 文書 id の中身
    fn text_of(&mut self, id: u64) -> String {
        let c = &mut self.h.state_mut().c;
        let v = c.with_doc(id, |c| c.d.doc.project_now().to_string());
        v.expect("the document is open")
    }
}

/// パネル・実行・作業の場・文書を替えるキー、計算・パレット・ヘルプのどれでも値が残り、操作も効く
#[test]
fn flow_half_typed_value_is_kept_by_every_shortcut() {
    let shift = CTRL | Modifiers::SHIFT;
    let keys = [
        (CTRL, Key::Tab),
        (shift, Key::Tab),
        (NONE, Key::F9),
        (NONE, Key::F5),
        (NONE, Key::F6),
        (NONE, Key::F1),
        (CTRL, Key::K),
        (CTRL, Key::T),
        (CTRL, Key::Num2),
        (CTRL, Key::Num3),
        (CTRL, Key::Num4),
        (CTRL, Key::Num5),
        (CTRL, Key::Num6),
    ];
    for cell in CELLS {
        for (m, k) in keys {
            let mut d = Drive::new("typing keys", open(A0));
            let id = d.app().c.d.id;
            d.half_type(cell, "6.25");
            d.h.key_press_modifiers(m, k);
            d.settle();
            assert!(d.text_of(id).contains("6.25"), "{cell}: {m:?} {k:?}");
            let app = d.app();
            match k {
                Key::T => assert_eq!(app.c.doc_count(), 2),
                Key::K => assert!(app.palette.open),
                Key::F1 => assert!(app.c.help_open),
                Key::Num3 => assert_eq!(app.c.s.space, crate::app::Space::ALL[2]),
                _ => {}
            }
        }
    }
}

/// 打ってすぐ（同じ続きのフレームで）押しても、受けた字は残る。打つ前の値と打った値のほかにはならない
#[test]
fn flow_shortcut_right_after_typing_keeps_the_text() {
    for cell in CELLS {
        for steps in 0..4 {
            let mut d = Drive::new("typing keys at once", open(A0));
            let id = d.app().c.d.id;
            let before = d.doc_text();
            if cell.starts_with("Row") {
                d.press("Go to Fields");
            }
            d.press(cell);
            for c in ["6", ".", "25"] {
                d.h.input_mut().events.push(egui::Event::Text(c.into()));
            }
            for _ in 0..steps {
                d.h.step();
            }
            d.h.key_press_modifiers(CTRL, Key::T);
            d.settle();
            let now = d.text_of(id);
            let kept = now.contains("6.25");
            assert!(kept || (steps < 2 && now == before), "{cell} {steps}");
        }
    }
}

/// 数にならない字は決まらず、パネルを替えて戻ると理由と一緒に欄に残る
#[test]
fn flow_wrong_text_stays_after_a_shortcut() {
    let mut d = Drive::new("typing keys wrong", open(A0));
    let before = d.doc_text();
    d.half_type(CELLS[0], "6.2x");
    d.h.key_press_modifiers(CTRL, Key::Tab);
    d.settle();
    d.press("Lens Data");
    assert_eq!(d.doc_text(), before);
    let typed = by().predicate(|n| n.value().is_some_and(|v| v == "6.2x"));
    assert!(d.h.query_all(typed).next().is_some(), "the text is gone");
    let t = d.texts();
    assert!(t.iter().any(|t| t.contains("Esc to cancel")), "{t:?}");
}

/// Ctrl+S は書いた値を決めてから保存する
#[test]
fn flow_save_while_typing_writes_the_value() {
    let dir = std::env::temp_dir().join(format!("lb-typing-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p5.json");
    let p5 = "examples/projects/P5_triplet_blocks.json";
    std::fs::copy(root().join(p5), &file).unwrap();
    let mut args = open(p5);
    args.open = Some(file.clone());
    let mut d = Drive::new("typing save", args);
    d.half_type(CELLS[1], "6.25");
    d.h.key_press_modifiers(CTRL, Key::S);
    d.settle();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains("6.25"), "{saved}");
    assert!(!d.app().c.dirty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 書いた値のほかに変更が無くても、文書・窓を閉じるときに保存するかを聞く
#[test]
fn flow_closing_while_typing_asks_to_save() {
    for quit in [false, true] {
        let mut d = Drive::new(
            "typing close",
            open("examples/projects/P5_triplet_blocks.json"),
        );
        assert!(!d.app().c.dirty());
        d.half_type(CELLS[1], "6.25");
        if quit {
            // 閉じるのを止め、値が決まってから閉じ直す（頼みを窓の側として見て、もう一度伝える）
            let asks = d.close_asks();
            assert_eq!(asks, [ViewportCommand::CancelClose, ViewportCommand::Close]);
            d.close_window();
        } else {
            d.h.key_press_modifiers(CTRL, Key::W);
            d.settle();
        }
        assert!(d.asked(), "quit {quit}: {:?}", d.texts());
        assert!(d.doc_text().contains("6.25"), "quit {quit}");
    }
}

/// OS の別の窓でも同じ。Ctrl+W で窓を閉じても、Ctrl+T で文書を足しても値が残る
#[test]
fn flow_os_window_shortcut_keeps_the_typed_value() {
    for key in [Key::W, Key::T, Key::Num3] {
        let mut d = Drive::new("typing os window", open(A0));
        let id = d.app().c.d.id;
        d.press("Open Tables in a separate window");
        d.press("All tables");
        let w = os_window::Win::host(&mut d);
        w.press(&mut d, CELLS[0]);
        w.text(&mut d, "6.25");
        assert!(!d.text_of(id).contains("6.25"));
        w.key(&mut d, CTRL, key);
        assert!(d.text_of(id).contains("6.25"), "{key:?}");
        let open = d.app().c.s.frame.is_away(Area::Table);
        assert_eq!(open, key != Key::W, "{key:?}");
        assert_eq!(d.app().wins.palette, None::<WinKey>);
    }
}

/// 数にならない字が残っていても、窓は閉じる（止めて閉じ直すのを繰り返さない）
#[test]
fn flow_wrong_text_does_not_stop_closing() {
    for cell in CELLS {
        let mut d = Drive::new("typing close wrong", open(A0));
        d.half_type(cell, "6.2x");
        let asks = d.close_asks();
        assert_eq!(asks, [ViewportCommand::CancelClose, ViewportCommand::Close]);
        let again = d.close_asks();
        assert_eq!(again, [], "{cell}");
    }
}
