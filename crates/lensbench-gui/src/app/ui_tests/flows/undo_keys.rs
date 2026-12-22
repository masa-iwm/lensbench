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

    pub(super) fn ids(&self) -> Vec<String> {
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

impl Drive {
    /// 要素 id と同じ要素をその後ろに差し込む（見本の M1・V1 では光が次の口に届かなくなり、系の読み込みが誤りになる）
    fn double(&mut self, id: &str) {
        let d = &self.app().c.d.doc;
        let (t, state) = (d.truth_ref().clone(), d.gui_view().state.clone());
        let pick = lensbench_docedit::elem_doc::ElemDoc::read(&t, state.as_deref(), id);
        let at = self.ids().iter().position(|x| x == id).unwrap() + 1;
        self.h
            .state_mut()
            .c
            .apply_fig(FigAct::Edit(FigEdit::Insert {
                at,
                pick: Box::new(pick.unwrap().pick),
                air: 20.0,
                split: true,
                lock: false,
            }));
    }

    /// 要素 id の x の偏心を変えて組み直す（読める変更）
    fn shift(&mut self, id: &str, x: f64) {
        let fields = serde_json::from_value(json!({ "decenter": [x, 0.0] })).unwrap();
        let op = lensbench_project::doc_ops::DocOp::SetBlock {
            block: id.into(),
            fields,
        };
        self.h.state_mut().c.apply_doc_ops(&[op]).unwrap();
        self.settle();
        assert!(!self.failed(), "{}", self.app().test_state());
    }

    fn failed(&self) -> bool {
        self.app().test_state()["status_error"] == true
    }

    fn doc(&self) -> lensbench_project::Project {
        self.app().c.d.doc.truth_ref().clone()
    }
}

/// 系の読み込みが誤りになる編集も、1 回で戻り、やり直せる。戻した後は系が読める
#[test]
fn flow_undo_keys_after_a_failed_load() {
    for (file, id) in [
        ("examples/projects/P20_mach_zehnder.json", "M1"),
        ("examples/projects/P21_dispersion_balance.json", "M1"),
        ("examples/projects/P25_delay_line.json", "V1"),
    ] {
        let mut d = Drive::quiet("undo a failed load", open(file));
        let first = d.doc();
        d.double(id);
        d.settle();
        let bad = d.doc();
        assert!(d.failed() && bad != first, "{file}: the edit loads");
        for _ in 0..2 {
            d.command(egui::Key::Z);
            assert_eq!(d.doc(), first, "{file}: Ctrl+Z");
            assert!(!d.failed(), "{file}: {}", d.app().test_state());
            d.command(egui::Key::Y);
            assert_eq!(d.doc(), bad, "{file}: Ctrl+Y");
            assert!(d.failed(), "{file}: Ctrl+Y loads");
        }
        // 返事を待たずに戻しても同じ段
        d.command(egui::Key::Z);
        d.double(id);
        d.h.step();
        assert_ne!(d.doc(), first);
        d.command(egui::Key::Z);
        assert_eq!(d.doc(), first, "{file}: Ctrl+Z before the reply");
        assert!(!d.app().c.can_undo(true), "{file}: a step is left");
        // やり直して戻すのを続けて押しても、順に当たる
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
        d.h.step();
        d.command(egui::Key::Z);
        assert_eq!(d.doc(), first, "{file}: Ctrl+Y and Ctrl+Z in a row");
    }
}

/// 読める編集と誤りになる編集が混ざっても、した順に戻り、やり直す。戻した後に変えたら、前のやり直す段は使わない
#[test]
fn flow_undo_keys_mix_failed_and_loaded_edits() {
    let mut d = Drive::quiet(
        "undo mixed edits",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    let mut docs = vec![d.doc()];
    // 戻した変更（serve のやり直す段）は、次の変更の後では使わない
    d.shift("M1", 0.5);
    d.command(egui::Key::Z);
    assert_eq!(d.doc(), docs[0]);
    d.shift("M1", 0.1);
    docs.push(d.doc());
    d.shift("M2", 0.7);
    d.command(egui::Key::Z);
    assert_eq!(d.doc(), docs[1]);
    d.double("M1");
    d.settle();
    docs.push(d.doc());
    d.double("M1");
    d.settle();
    docs.push(d.doc());
    assert!(d.failed());
    for _ in 0..2 {
        for k in (0..3).rev() {
            d.command(egui::Key::Z);
            assert!(d.doc() == docs[k], "back to {k}");
        }
        assert!(!d.app().c.can_undo(true));
        for (k, x) in docs.iter().enumerate().skip(1) {
            d.command(egui::Key::Y);
            assert!(d.doc() == *x, "forward to {k}");
        }
        assert!(!d.app().c.can_undo(false));
    }
    // serve の段を戻す返事を待たずにやり直しても、手元のやり直す段を先に当てない
    d.command(egui::Key::Z);
    d.command(egui::Key::Z);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.h.step();
    d.command(egui::Key::Y);
    assert_eq!(d.doc(), docs[1], "Ctrl+Z and Ctrl+Y in a row");
    d.command(egui::Key::Y);
    d.command(egui::Key::Y);
    assert_eq!(d.doc(), docs[3]);
    // 返事を待つ間に続けて押した分は、層を越えて（手元・serve）全部当たり、逆向きは差し引く
    let press = |d: &mut Drive, keys: &[egui::Key]| {
        for k in keys {
            d.h.key_press_modifiers(egui::Modifiers::COMMAND, *k);
            d.h.step();
        }
        d.settle();
    };
    use egui::Key::{Y, Z};
    d.h.state_mut().c.reload();
    press(&mut d, &[Z, Z, Z]);
    assert!(d.doc() == docs[0], "three Ctrl+Z in a row");
    press(&mut d, &[Y, Y, Y]);
    assert!(d.doc() == docs[3], "three Ctrl+Y in a row");
    d.h.state_mut().c.reload();
    press(&mut d, &[Z, Z, Y]);
    assert!(d.doc() == docs[2], "Ctrl+Z twice and Ctrl+Y in a row");
    press(&mut d, &[Y]);
    assert!(d.doc() == docs[3]);
    // 新規を戻す（serve の段を空から読み直して、また誤りになる）と、その中の誤りになった段も戻せる
    d.command(egui::Key::N);
    assert!(d.ids().is_empty());
    d.command(egui::Key::Z);
    assert_eq!(d.doc(), docs[3]);
    d.command(egui::Key::Z);
    assert_eq!(d.doc(), docs[2]);
    d.command(egui::Key::Z);
    assert_eq!(d.doc(), docs[1]);
    assert!(!d.failed(), "{}", d.app().test_state());
    d.command(egui::Key::Y);
    assert_eq!(d.doc(), docs[2]);
}
