//! Ctrl+Z・Ctrl+Y: どこを押した後でも系の変更を元に戻す・やり直す。文字を書いている間は欄の文字の取り消しで、系は変えない

use super::*;
use crate::combo::FigAct;
use lensbench_docedit::fig_edit::FigEdit;

const P5: &str = "examples/projects/P5_triplet_blocks.json";

impl Drive {
    fn command(&mut self, k: egui::Key) {
        self.h.key_press_modifiers(egui::Modifiers::COMMAND, k);
        self.settle();
    }

    fn ids(&self) -> Vec<String> {
        self.app().c.d.doc.view().ids()
    }

    /// 要素を 1 つ消し、press で画面のどこかを押した後に、キーで戻してやり直し、また戻す
    fn undo_after(&mut self, place: &str, press: impl FnOnce(&mut Drive)) {
        let before = self.ids();
        let k = before.len() - 1;
        self.h
            .state_mut()
            .c
            .apply_fig(FigAct::Edit(FigEdit::Remove(k)));
        self.settle();
        let removed = self.ids();
        assert_ne!(removed, before);
        press(self);
        assert_eq!(self.ids(), removed, "{place}: the press edited the system");
        self.command(egui::Key::Z);
        assert_eq!(self.ids(), before, "Ctrl+Z after {place}");
        self.command(egui::Key::Y);
        assert_eq!(self.ids(), removed, "Ctrl+Y after {place}");
        self.command(egui::Key::Z);
        assert_eq!(self.ids(), before, "the second Ctrl+Z after {place}");
    }
}

#[test]
fn flow_undo_keys_work_after_any_press() {
    let mut d = Drive::new("undo keys", open(P5));
    let first = d.ids()[0].clone();
    d.undo_after("the figure", |d| {
        d.select_element(&first);
        assert!(d.h.ctx.memory(|m| m.focused()).is_some());
    });
    d.undo_after("the tree", |d| d.press_row(&first));
    d.undo_after("a table cell", |d| {
        d.press_where("the thickness of surface 1", |l| l == "Surface 1 Thickness")
    });
    d.undo_after("the conditions bar", |d| {
        let label = format!("Field 1 {}", d.app().c.field_labels()[0]);
        d.choose("Field", 0, &label);
    });
    d.undo_after("a card", |d| {
        let head = d.app().c.d.lay.areas.cards[0].title();
        d.press(&head);
    });
    d.undo_after("the settings", |d| {
        d.press_row("System");
        d.press("Show the system settings");
    });
    // 別の窓に出した区画（試験では本体の中の窓）
    d.press("Open Structure in a separate window");
    d.undo_after("the tree in a separate window", |d| d.press_row(&first));
}

/// 文字の欄・表のセル・数の欄を書いている間は、系を元に戻さない。書き終えれば戻す
#[test]
fn flow_undo_keys_leave_text_being_typed() {
    let mut d = Drive::new("undo typing", open(P5));
    let before = d.ids();
    let k = before.len() - 1;
    d.h.state_mut()
        .c
        .apply_fig(FigAct::Edit(FigEdit::Remove(k)));
    d.settle();
    let removed = d.ids();
    // 文字の欄: 打った字だけが戻る
    d.press("Part, vendor, glass");
    d.h.event(egui::Event::Text("abc".into()));
    d.settle();
    d.expect_text("abc");
    d.command(egui::Key::Z);
    assert_eq!(d.ids(), removed, "Ctrl+Z in a text field");
    assert!(!d.has_text("abc"), "the text field did not undo its text");
    // 表のセルを書き換えている間
    d.press_where("the thickness of surface 1", |l| l == "Surface 1 Thickness");
    d.h.event(egui::Event::Text("7".into()));
    d.settle();
    d.command(egui::Key::Z);
    assert_eq!(d.ids(), removed, "Ctrl+Z while typing in a cell");
    // やめると系の元に戻す
    d.h.key_press(egui::Key::Escape);
    d.settle();
    d.command(egui::Key::Z);
    assert_eq!(d.ids(), before, "Ctrl+Z after leaving the cell");
}

impl Drive {
    fn has_text(&self, t: &str) -> bool {
        let t = t.to_owned();
        let f = by().predicate(move |n| n.value().is_some_and(|v| v == t));
        self.h.query_all(f).next().is_some()
    }

    fn expect_text(&self, t: &str) {
        assert!(self.has_text(t), "[{}] no field holds {t:?}", self.flow);
    }
}

/// OS の別の窓: 入力もフォーカスも窓ごとに分かれるので、窓に来た Ctrl+Z を窓の中で取る（本体のフレームからは見えない）
#[test]
fn flow_undo_keys_in_an_os_window() {
    use std::cell::Cell;
    use std::rc::Rc;
    let mut d = Drive::quiet("undo window", open(P5));
    let before = d.ids();
    d.press("Open Structure in a separate window");
    d.h.state_mut()
        .c
        .apply_fig(FigAct::Edit(FigEdit::Remove(0)));
    d.settle();
    assert_ne!(d.ids(), before);
    // 窓を描く側（eframe に当たる）: 窓のフレームの入力に、頼まれたときだけ Ctrl+Z を入れる
    let send = Rc::new(Cell::new(false));
    let drawn = Rc::new(Cell::new(false));
    let (s, w) = (send.clone(), drawn.clone());
    egui::Context::set_immediate_viewport_renderer(move |ctx, mut v| {
        let mut raw = egui::RawInput {
            viewport_id: v.ids.this,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500.0, 800.0),
            )),
            ..Default::default()
        };
        raw.viewports.insert(v.ids.this, Default::default());
        if s.take() {
            raw.events.push(egui::Event::Key {
                key: egui::Key::Z,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            });
        }
        let _ = ctx.run_ui(raw, |ui| (v.viewport_ui_cb)(ui));
        w.set(true);
    });
    d.h.ctx.set_embed_viewports(false);
    d.settle();
    assert!(drawn.get(), "the window was not drawn");
    assert_ne!(d.ids(), before);
    send.set(true);
    d.settle();
    assert_eq!(d.ids(), before, "Ctrl+Z in the window");
}

/// Ctrl+A（次の状態）も、図を押した後に効く
#[test]
fn flow_next_state_key_after_the_figure() {
    let mut d = Drive::quiet(
        "state key",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    d.select_element("G1");
    d.command(egui::Key::A);
    // 基本は最初の状態と同じ扱いで、次は 2 番目
    assert_eq!(d.app().c.d.doc.gui_view().state.as_deref(), Some("mid"));
}
