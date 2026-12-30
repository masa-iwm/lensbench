//! Ctrl+Z・Ctrl+Y: どこを押した後でも系の変更を元に戻す・やり直す。文字を書いている間は欄の文字の取り消しで、系は変えない

use super::*;
use crate::combo::FigAct;
use lensbench_docedit::fig_edit::FigEdit;

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P6: &str = "examples/projects/P6_states_focus_group.json";
const A0: &str = "tests/refs/A0/system.zmx";

/// 前に閉じたときに残した設定と作業
#[derive(Default)]
pub(super) struct Kept(std::collections::HashMap<String, String>);

impl eframe::Storage for Kept {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.into(), value);
    }

    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }

    fn flush(&mut self) {}
}

impl Drive {
    /// 前に閉じたときの作業 kept を戻して起動する
    pub(super) fn restored(flow: &'static str, kept: Kept, args: Args) -> Drive {
        Drive::restored_then(flow, kept, args, |_| {})
    }

    /// 同じく。then は、起動で渡したファイルを読み終わる前にする操作
    fn restored_then(
        flow: &'static str,
        kept: Kept,
        args: Args,
        then: impl FnOnce(&mut App) + 'static,
    ) -> Drive {
        let g = crate::serve_lock();
        let h = Harness::builder()
            .allow_missing_glyphs()
            .with_size(start_size())
            .with_max_steps(1000)
            .build_eframe(move |cc| {
                // 起動の間だけ渡す（App は持ち続けない）
                let mut cc = eframe::CreationContext::_new_kittest(cc.egui_ctx.clone());
                cc.storage = Some(&kept);
                let mut app = App::new(&cc, args);
                then(&mut app);
                app
            });
        i18n::set(i18n::Lang::En);
        let mut d = Drive { h, flow, _g: g };
        d.settle();
        d
    }

    fn expect_no_steps(&self, what: &str) {
        let c = &self.app().c;
        assert!(!c.d.doc.view().is_empty(), "{what}");
        for back in [true, false] {
            assert!(!c.can_undo(back), "{what}: {:?}", c.undo_list(back).len());
        }
    }

    pub(super) fn command(&mut self, k: egui::Key) {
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
    });
    // 別の窓に出した区画（試験では本体の中の窓）
    d.press("Open Tree in a separate window");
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
        self.shift_now(id, x);
        self.settle();
        assert!(!self.failed(), "{}", self.app().test_state());
    }

    /// 要素 id の x の偏心を変える（画面は進めない）
    fn shift_now(&mut self, id: &str, x: f64) {
        let fields = serde_json::from_value(json!({ "decenter": [x, 0.0] })).unwrap();
        let op = lensbench_project::doc_ops::DocOp::SetBlock {
            block: id.into(),
            fields,
        };
        self.h.state_mut().c.apply_doc_ops(&[op]).unwrap();
    }

    /// 要素 id の x の偏心
    fn x_of(&self, id: &str) -> f64 {
        fn find(v: &serde_json::Value, id: &str) -> Option<f64> {
            if v["id"] == id {
                return Some(v["decenter"][0].as_f64().unwrap_or(0.0));
            }
            match v {
                serde_json::Value::Array(a) => a.iter().find_map(|x| find(x, id)),
                serde_json::Value::Object(o) => o.values().find_map(|x| find(x, id)),
                _ => None,
            }
        }
        find(&serde_json::to_value(self.doc().blocks).unwrap(), id).unwrap()
    }

    /// 元に戻すを頼む。sent なら serve に送った所まで進める（返事はまだ受け取らない）
    fn ask_undo(&mut self, sent: bool) {
        let c = &mut self.h.state_mut().c;
        c.undo(true, 1);
        assert!(c.d.pending_undo.is_some());
        if sent {
            c.send_undo();
            assert!(c.d.pending_undo.is_none() && c.busy_core());
        }
    }

    fn failed(&self) -> bool {
        self.app().test_state()["status_error"] == true
    }

    pub(super) fn doc(&self) -> lensbench_project::Project {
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

/// 元に戻す返事を待つ間（送る前・送った後）の編集は消えず、戻した文書に当たる。その後も 1 回ずつ戻る
#[test]
fn flow_edits_made_while_undoing_are_kept() {
    let mut d = Drive::quiet(
        "edit while undoing",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    let first = d.doc();
    for sent in [false, true] {
        d.shift("M1", 0.1);
        d.ask_undo(sent);
        d.shift_now("M2", 0.2);
        d.settle();
        assert_eq!((d.x_of("M1"), d.x_of("M2")), (0.0, 0.2), "sent {sent}");
        d.command(egui::Key::Z);
        assert!(d.doc() == first, "sent {sent}");
        d.command(egui::Key::Y);
        assert_eq!((d.x_of("M1"), d.x_of("M2")), (0.0, 0.2), "sent {sent}");
        d.command(egui::Key::Z);
        // 待たせた後の編集を先に戻す
        d.shift("M1", 0.1);
        d.ask_undo(sent);
        d.shift_now("M2", 0.2);
        d.h.state_mut().c.undo(true, 1);
        assert_eq!(d.x_of("M2"), 0.0);
        d.settle();
        assert!(d.doc() == first, "sent {sent}");
        assert!(!d.app().c.can_undo(true), "sent {sent}");
    }
    // 読み込みが誤りになって手元に戻る段でも
    d.double("M1");
    d.h.step();
    d.h.state_mut().c.undo(true, 1);
    d.shift_now("M2", 0.2);
    d.settle();
    d.shift_now("M2", 0.0);
    d.settle();
    assert!(d.doc() == first && !d.failed());
}

/// 待つ間の編集が、戻す変更と同じ項目の別の所（偏心の x と y、別の波長の重み）でも、戻した値は復活しない
#[test]
fn flow_edits_beside_an_undone_value_do_not_bring_it_back() {
    use lensbench_project::doc_ops::DocOp;
    // k 番目の値だけを変える（操作は項目を丸ごと置く）
    let offset = |d: &mut Drive, k: usize, x: f64| {
        let mut v = json!([d.x_of("M1"), 0.0]);
        v[k] = json!(x);
        let fields = serde_json::from_value(json!({ "decenter": v })).unwrap();
        let block = "M1".into();
        let op = DocOp::SetBlock { block, fields };
        d.h.state_mut().c.apply_doc_ops(&[op]).unwrap();
    };
    let weight = |d: &mut Drive, k: usize, x: f64| {
        let mut v = serde_json::to_value(d.doc()).unwrap()["wavelengths"].take();
        v[2 * k]["weight"] = json!(x);
        let fields = serde_json::from_value(json!({ "wavelengths": v })).unwrap();
        let op = DocOp::SetProject { fields, rows: None };
        d.h.state_mut().c.apply_doc_ops(&[op]).unwrap();
    };
    type Edit<'a> = &'a dyn Fn(&mut Drive, usize, f64);
    let cases: [(&str, Edit); 2] = [
        ("examples/projects/P20_mach_zehnder.json", &offset),
        (P5, &weight),
    ];
    for (file, edit) in cases {
        let mut d = Drive::quiet("edit beside an undone value", open(file));
        let first = d.doc();
        edit(&mut d, 1, 0.2);
        d.settle();
        let want = d.doc();
        d.command(egui::Key::Z);
        assert!(d.doc() == first && want != first);
        for sent in [false, true] {
            edit(&mut d, 0, 0.1);
            d.settle();
            d.ask_undo(sent);
            edit(&mut d, 1, 0.2);
            d.settle();
            assert!(d.doc() == want, "{file}, sent {sent}: the value is back");
            assert!(!d.failed(), "{}", d.app().test_state());
            d.command(egui::Key::Z);
            assert!(d.doc() == first, "{file}, sent {sent}");
        }
    }
}

/// 待つ間の編集が、戻すと無くなる要素のものなら、元に戻さずに編集を残す
#[test]
fn flow_edits_of_an_undone_element_are_kept() {
    let mut d = Drive::quiet("edit of an undone element", open(P5));
    let first = d.doc();
    let id = d.ids()[0].clone();
    d.double(&id);
    d.settle();
    assert!(!d.failed(), "{}", d.app().test_state());
    let new = d.ids()[1].clone();
    d.ask_undo(true);
    d.shift_now(&new, 0.2);
    let edited = d.doc();
    d.settle();
    assert!(d.doc() == edited, "the edit is lost");
    d.command(egui::Key::Z);
    assert!(d.doc() == first);
    d.command(egui::Key::Y);
    assert!(d.doc() == edited);
}

/// 読み込みを頼んだ後、読まれる前に次の編集をしても、1 回ずつ戻る（前の段に後の編集が入らない）
#[test]
fn flow_quick_edits_undo_one_by_one() {
    let mut d = Drive::quiet(
        "quick edits",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    let first = d.doc();
    let build = |d: &mut Drive| {
        let c = &mut d.h.state_mut().c;
        c.d.combo_hist.commit(&mut c.d.core.doc);
        c.build_doc();
        assert!(c.busy_core());
    };
    // 書くファイルが替わっても、選択・開いた系は同じ
    d.select_element("M1");
    let sel = format!("{:?}", d.app().c.d.p.sel);
    d.shift_now("M1", 0.1);
    build(&mut d);
    d.shift_now("M2", 0.2);
    build(&mut d);
    let both = d.doc();
    d.settle();
    assert_eq!(format!("{:?}", d.app().c.d.p.sel), sel);
    for _ in 0..2 {
        assert!(d.doc() == both);
        d.command(egui::Key::Z);
        assert_eq!((d.x_of("M1"), d.x_of("M2")), (0.1, 0.0));
        d.command(egui::Key::Z);
        assert!(d.doc() == first);
        d.command(egui::Key::Y);
        d.command(egui::Key::Y);
    }
}

/// 読み込みを待つ間に続けた編集は、次の読み込みでまとめて読んでも 1 つずつ戻り、やり直せる
#[test]
fn flow_edits_made_during_a_load_undo_one_by_one() {
    let mut d = Drive::quiet(
        "edits during a load",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    let mut docs = vec![d.doc()];
    for (k, (id, x)) in [("M1", 0.1), ("M2", 0.2), ("BS1", 0.3), ("M1", 0.4)]
        .into_iter()
        .enumerate()
    {
        d.shift_now(id, x);
        let c = &mut d.h.state_mut().c;
        c.d.combo_hist.commit(&mut c.d.core.doc);
        // 1 つ目の読み込みの返事が来る前に、残りを続ける
        if k == 0 {
            c.build_doc();
            assert!(c.busy_core());
        }
        docs.push(d.doc());
    }
    d.settle();
    let n = docs.len() - 1;
    for _ in 0..2 {
        assert!(d.doc() == docs[n]);
        assert_eq!(d.app().c.combo_depth(), n);
        for k in (0..n).rev() {
            d.command(egui::Key::Z);
            assert!(d.doc() == docs[k], "back to {k}");
        }
        for (k, x) in docs.iter().enumerate().skip(1) {
            d.command(egui::Key::Y);
            assert!(d.doc() == *x, "forward to {k}");
        }
    }
    // 何段もまとめて戻す
    d.h.state_mut().c.undo(true, 3);
    d.settle();
    assert!(d.doc() == docs[1]);
}

/// GUI の外のスレッド（スクリプト・serve の接続。作業フォルダの口が無い）からの undo・redo も、続けた編集を
/// 1 つずつ動かす
#[test]
fn flow_undo_from_a_script_goes_one_by_one() {
    let mut d = Drive::quiet(
        "undo from a script",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    for (k, (id, x)) in [("M1", 0.1), ("M2", 0.2), ("BS1", 0.3), ("M1", 0.4)]
        .into_iter()
        .enumerate()
    {
        d.shift_now(id, x);
        let c = &mut d.h.state_mut().c;
        c.d.combo_hist.commit(&mut c.d.core.doc);
        if k == 0 {
            c.build_doc();
        }
    }
    d.settle();
    for (m, undo) in [("undo", 3), ("undo", 2), ("redo", 3), ("undo", 2)] {
        let v = lensbench_engine::global()
            .call(m, &json!({}), None)
            .unwrap();
        assert_eq!((&v["undo"], &v["redo"]), (&json!(undo), &json!(4 - undo)));
    }
    d.settle();
    assert_eq!((d.x_of("M2"), d.x_of("BS1"), d.x_of("M1")), (0.2, 0.0, 0.1));
}

/// 組んで読み込みを待たせた後に積んだ段は、その読み込みの段に入らない（読んだ文書と段が食い違うと、やり直す段が
/// 別の文書に当たる）
#[test]
fn flow_steps_newer_than_the_build_stay() {
    let mut d = Drive::quiet(
        "steps after the build",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    let mut docs = vec![d.doc()];
    for (k, x) in [0.1, 0.2, 0.3].into_iter().enumerate() {
        d.shift_now(["M1", "M2", "M1"][k], x);
        let c = &mut d.h.state_mut().c;
        c.d.combo_hist.commit(&mut c.d.core.doc);
        // 3 つ目は組まない
        if k < 2 {
            c.build_doc();
        }
        docs.push(d.doc());
    }
    // 1 つ目の返事が来て、2 つ目のファイルを読み終えるまで、今の文書は組まない（自動で更新を切る）
    assert!(d.app().c.d.load_stale);
    d.h.state_mut().c.d.hold_build = true;
    d.settle();
    d.h.state_mut().c.d.hold_build = false;
    d.settle();
    for _ in 0..2 {
        assert!(d.doc() == docs[3]);
        for k in (0..3).rev() {
            d.command(egui::Key::Z);
            assert!(d.doc() == docs[k], "back to {k}");
        }
        for x in &docs[1..] {
            d.command(egui::Key::Y);
            assert!(d.doc() == *x);
        }
    }
}

/// serve の段を戻す返事を待つ間に押したやり直しは、その段だけをやり直す（先にある手元の段へ進まない）
#[test]
fn flow_redo_while_the_undo_is_answered_redoes_the_same_step() {
    let mut d = Drive::quiet(
        "redo during undo",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    // serve の段が 1 つ、その先に手元のやり直す段（読み込みが誤りになる編集）が 2 つ
    d.shift("M1", 0.1);
    let one = d.doc();
    for _ in 0..2 {
        d.double("M1");
        d.settle();
    }
    d.command(egui::Key::Z);
    d.command(egui::Key::Z);
    assert!(d.doc() == one);
    for _ in 0..5 {
        d.ask_undo(true);
        d.h.state_mut().c.undo(false, 1);
        assert_eq!(d.app().c.d.pending_undo, Some((false, 1)));
        d.settle();
        assert!(d.doc() == one, "the redo went past the undone step");
    }
}

/// 待つ間に続けて押した Ctrl+Z が層を越えても、その後の編集は残り、その前の段だけが戻る
#[test]
fn flow_edit_after_undos_across_layers_is_kept() {
    let mut d = Drive::quiet(
        "undo across layers",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    let first = d.doc();
    for sent in [false, true] {
        // 組む前に新規にして戻すと、その段は serve の段より前になる
        d.shift_now("M1", 0.1);
        {
            let c = &mut d.h.state_mut().c;
            c.d.combo_hist.commit(&mut c.d.core.doc);
            c.new_system();
        }
        d.settle();
        d.command(egui::Key::Z);
        assert_eq!(d.x_of("M1"), 0.1);
        d.shift("M1", 0.2);
        d.ask_undo(false);
        d.h.state_mut().c.undo(true, 1);
        if sent {
            let c = &mut d.h.state_mut().c;
            c.send_undo();
            assert!(c.busy_core() && c.d.pending_undo.is_some());
        }
        d.shift_now("M2", 0.3);
        d.settle();
        assert_eq!((d.x_of("M1"), d.x_of("M2")), (0.0, 0.3), "sent {sent}");
        d.command(egui::Key::Z);
        assert!(d.doc() == first, "sent {sent}");
    }
}

impl Drive {
    /// 何も無い所でポインタを押す（pressed）・離す。押している間の変更は、ドラッグの途中と同じく段にならない
    fn hold(&mut self, pressed: bool) {
        self.h.event(egui::Event::PointerButton {
            pos: egui::pos2(3.0, 700.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        self.h.step();
    }

    /// 要素 id の x の偏心を、押したまま順に変えて離す。値ごとに組み直しを待つ（最後の値は wait_last のときだけ）
    fn drag_value(&mut self, id: &str, xs: &[f64], wait_last: bool) {
        self.hold(true);
        for (k, x) in xs.iter().enumerate() {
            self.shift_now(id, *x);
            if k + 1 < xs.len() || wait_last {
                self.settle();
            }
        }
        self.hold(false);
    }

    /// docs の順に、今の文書から 1 段ずつ戻って最後までやり直せる
    fn walk_steps(&mut self, docs: &[lensbench_project::Project], what: &str) {
        self.settle();
        let last = docs.len() - 1;
        for _ in 0..2 {
            assert!(self.doc() == docs[last], "{what}: the last document");
            for k in (0..last).rev() {
                self.command(egui::Key::Z);
                assert!(self.doc() == docs[k], "{what}: back to {k}");
            }
            assert!(!self.app().c.can_undo(true), "{what}: a step is left");
            for (k, x) in docs.iter().enumerate().skip(1) {
                self.command(egui::Key::Y);
                assert!(self.doc() == *x, "{what}: forward to {k}");
            }
        }
    }
}

/// ドラッグの途中の値を組んでも、戻すのはドラッグの前。途中で組んだ値のまま離した後に別の変更をしても、1 回ずつ戻る
#[test]
fn flow_undo_after_a_drag_skips_the_values_on_the_way() {
    for wait_last in [false, true] {
        let what = format!("wait_last {wait_last}");
        let mut d = Drive::quiet("drag", open("examples/projects/P20_mach_zehnder.json"));
        let mut docs = vec![d.doc()];
        d.drag_value("M1", &[0.1, 0.2, 0.3], wait_last);
        docs.push(d.doc());
        d.walk_steps(&docs, &what);
        // 続けて別の要素のドラッグと、落ち着いた変更
        d.drag_value("M2", &[0.1, 0.2], wait_last);
        docs.push(d.doc());
        d.drag_value("M1", &[0.4, 0.5], wait_last);
        docs.push(d.doc());
        d.shift("M2", 0.6);
        docs.push(d.doc());
        d.walk_steps(&docs, &what);
        // 元の値に戻して離したら段は増えない
        d.drag_value("M1", &[0.7, 0.5], wait_last);
        d.walk_steps(&docs, &what);
        // 途中の値が読めなくても（同じ要素を差し込んだ文書は読み込みが誤りになる）
        d.hold(true);
        d.shift_now("M2", 0.8);
        d.settle();
        d.double("M1");
        d.settle();
        assert!(d.failed());
        d.hold(false);
        docs.push(d.doc());
        d.walk_steps(&docs, &what);
        // serve の段を空から読む文書（新規を戻した直後）のドラッグ
        d.command(egui::Key::Z);
        docs.pop();
        d.command(egui::Key::N);
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.drag_value("M1", &[0.1, 0.9], wait_last);
        docs.push(d.doc());
        d.shift("M2", 0.1);
        docs.push(d.doc());
        d.settle();
        for k in (docs.len() - 3..docs.len() - 1).rev() {
            d.command(egui::Key::Z);
            assert!(d.doc() == docs[k], "{what}: after New, back to {k}");
        }
    }
}

/// ポインタを押している間の Ctrl+Z・Ctrl+Y は受けない: ドラッグは 1 段のままで、離した後の 1 回で始めに戻る
#[test]
fn flow_undo_keys_wait_for_the_pointer() {
    let mut d = Drive::quiet(
        "keys in a drag",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    let mut docs = vec![d.doc()];
    d.shift("M2", 0.5);
    docs.push(d.doc());
    d.hold(true);
    d.shift_now("M1", 0.1);
    d.settle();
    let half = d.doc();
    d.command(egui::Key::Z);
    d.command(egui::Key::Y);
    assert!(d.doc() == half, "undone in the middle of a drag");
    d.shift_now("M1", 0.2);
    d.hold(false);
    d.settle();
    docs.push(d.doc());
    d.walk_steps(&docs, "keys in a drag");
}

/// 文書が持てない値（BS の面のコメント・曲率半径）を面の表の行に当てても、表に出したままにしない
#[test]
fn flow_values_a_splitter_cannot_hold_are_not_shown() {
    for (file, j, key, v) in [
        ("P20_mach_zehnder", 15, "comment", json!("abc")),
        ("P16_twyman_green", 12, "r", json!(123.0)),
    ] {
        let mut d = Drive::quiet("splitter", open(&format!("examples/projects/{file}.json")));
        let row = |d: &mut Drive| {
            d.h.state_mut().c.with_ld_ctx(|_, _, ctx| {
                let r = &ctx.rows[j];
                (r.comment.clone(), r.r)
            })
        };
        let (was, doc) = (row(&mut d), d.doc());
        d.set_cell(j, key, v);
        assert!(d.doc() == doc, "{file}: the document took the value");
        assert_eq!(row(&mut d), was, "{file}");
    }
}

/// 前の変更の組み直しを待っている間に次のドラッグを始めても、別の段のまま
#[test]
fn flow_a_drag_right_after_an_edit_is_its_own_step() {
    let mut d = Drive::quiet(
        "quick drags",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    let mut docs = vec![d.doc()];
    // 1 つ目のドラッグ: 途中の値を読んでいる間に離し、組み直しは待たせる
    d.hold(true);
    d.shift_now("M1", 0.1);
    let c = &mut d.h.state_mut().c;
    c.build_doc();
    assert!(c.busy_core());
    d.shift_now("M1", 0.2);
    let c = &mut d.h.state_mut().c;
    c.d.combo_hist.commit(&mut c.d.core.doc);
    c.build_doc();
    assert!(c.d.load_stale);
    docs.push(d.doc());
    // すぐ次のドラッグ
    d.shift_now("M2", 0.1);
    d.settle();
    d.shift_now("M2", 0.2);
    d.hold(false);
    docs.push(d.doc());
    d.walk_steps(&docs, "quick drags");
}

/// 上の帯のボタンで戻す・やり直し、「▼」の引き出しと「編集」の一覧で何段もまとめて動く。引き出しは段を押しても開いたままで、
/// Esc で閉じる。題の帯にファイルの名前は出ない（文書のタブに出る）
#[test]
fn flow_undo_buttons_and_history_drawer() {
    let mut d = Drive::quiet("history drawer", open(P5));
    let all = d.ids();
    let last = |d: &Drive| d.ids().len() - 1;
    for _ in 0..2 {
        let k = last(&d);
        let act = FigAct::Edit(FigEdit::Remove(k));
        d.h.state_mut().c.apply_fig(act);
        d.settle();
        // 続けた操作を 1 段にまとめさせない
        d.h.run_steps(4);
    }
    let two = d.ids();
    assert_eq!(two.len(), all.len() - 2);
    d.press("Undo");
    assert_eq!(d.ids().len(), all.len() - 1);
    d.press("Redo");
    assert_eq!(d.ids(), two);
    let title = |d: &Drive, back: bool, k: usize| {
        let s = d.app().c.undo_list(back)[k].title.clone();
        move |l: &str| l.starts_with(&format!("{s}   "))
    };
    d.press("History");
    assert!(d.app().history_open);
    // ボタンを押し直すと閉じ、もう一度で開く
    d.press("History");
    assert!(!d.app().history_open, "the button closes the drawer");
    d.press("History");
    assert!(d.app().history_open);
    // 2 番目の段の行を押すと、その段の直後に戻る
    let t = title(&d, true, 1);
    d.press_where("the older step", t);
    let back = all.len() - d.ids().len();
    assert_eq!(back, 1);
    assert!(d.app().history_open, "the drawer stays open");
    d.h.key_press(egui::Key::Escape);
    d.settle();
    assert!(!d.app().history_open);
    while d.app().c.can_undo(false) {
        d.press("Redo");
    }
    assert_eq!(d.ids(), two);
    // 編集のメニューの同じ一覧
    d.menu(&["Edit", "History"]);
    let t = title(&d, true, 1);
    d.press_where("the older step in the menu", t);
    assert_eq!(d.ids().len(), two.len() + 1);
    // 題の帯（文書のタブの行より上）にファイルの名前は無い
    let top = d.find("Undo", None).bottom();
    let names = d.h.query_all_by_label_contains("P5_triplet_blocks");
    for r in names.filter_map(|n| rect_of(&n)) {
        assert!(r.top() >= top, "{r:?}");
    }
}

/// 段が多くても、引き出しは「▼」に重ならず、押し直すと閉じて 1 段も戻さない
#[test]
fn flow_a_long_history_leaves_its_button_free() {
    let mut d = Drive::quiet("long history", open(P5));
    d.h.set_size(egui::vec2(1280.0, 800.0));
    d.settle();
    for i in 0..40 {
        let v = 5.0 + 0.05 * f64::from(i);
        let act = FigAct::Edit(FigEdit::Gap { k: Some(0), t: v });
        d.h.state_mut().c.apply_fig(act);
        d.settle();
        d.h.run_steps(4);
    }
    let steps = d.app().c.undo_list(true).len();
    assert!(steps >= 35, "{steps}");
    d.press("History");
    assert!(d.app().history_open);
    let button = d.find("History", None);
    let first = d.app().c.undo_list(true)[0].title.clone();
    let row = format!("{first}   ");
    let rows = d.h.query_all_by_label_contains(&row);
    let top = rows
        .filter_map(|n| rect_of(&n))
        .map(|r| r.top())
        .fold(f32::INFINITY, f32::min);
    assert!(top >= button.bottom(), "{top} {button:?}");
    d.press("History");
    assert!(!d.app().history_open, "the button closes the drawer");
    assert_eq!(d.app().c.undo_list(true).len(), steps);
}

impl Drive {
    /// 面の表の行 j の列 key を value にする（画面は進めない）
    fn set_cell(&mut self, j: usize, key: &str, value: serde_json::Value) {
        let c = &mut self.h.state_mut().c;
        let v = c.d.doc.view();
        let s = &c.d.sys;
        let spans =
            crate::lens_data::elem_spans(&v.span_ids(), &s.elem_blocks, v.lead_stop, &s.ld_rows);
        c.surface_fields(&spans, j, [(key.to_string(), value)].into_iter().collect());
        c.d.combo_hist.commit(&mut c.d.core.doc);
    }

    /// 面の表に出ている、面 1〜5 のコメント・曲率半径・厚さ
    fn cells(&mut self) -> Vec<(String, f64, f64)> {
        self.h.state_mut().c.with_ld_ctx(|_, _, ctx| {
            let rows = &ctx.rows[1..=5];
            rows.iter().map(|r| (r.comment.clone(), r.r, r.t)).collect()
        })
    }
}

/// 面の表で続けて打った値は、組み直す前から表に出る。すぐ元に戻しても、ほかの値は消えない
#[test]
fn flow_typed_cells_show_before_the_rebuild() {
    let mut d = Drive::quiet("typed cells", open(P5));
    let mut shown = vec![d.cells()];
    let first = shown[0].clone();
    let mut edits = vec![(1, "r", json!(20.0))];
    edits.extend([1, 2, 4, 5].map(|j| (j, "comment", json!(format!("abc{j}")))));
    // 要素の中の厚さと要素の後の空気、前の値に戻す、最後の 2 つの曲率半径
    edits.extend([(1, "t", json!(4.5)), (2, "t", json!(5.5))]);
    edits.push((1, "r", json!(first[0].1)));
    edits.extend([(1, "r", json!(21.0)), (2, "r", json!(-200.0))]);
    for (j, key, v) in edits {
        d.set_cell(j, key, v.clone());
        let mut want = shown.last().unwrap().clone();
        match key {
            "comment" => want[j - 1].0 = v.as_str().unwrap().into(),
            "r" => want[j - 1].1 = v.as_f64().unwrap(),
            _ => want[j - 1].2 = v.as_f64().unwrap(),
        }
        assert_eq!(d.cells(), want, "surface {j} {key}");
        shown.push(want);
    }
    let last = shown.len() - 1;
    for k in [last - 1, last - 2] {
        d.h.state_mut().c.undo(true, 1);
        assert_eq!(d.cells(), shown[k]);
    }
    // 途中の画面でも、組み直した後でも同じ
    while d.app().c.busy_core() || d.app().c.d.load_stale {
        d.h.step();
        assert_eq!(d.cells(), shown[last - 2]);
    }
    d.settle();
    assert_eq!(d.cells(), shown[last - 2]);
    // まとめて組み直した後も、1 つずつ戻る
    for k in (0..last - 2).rev() {
        d.command(egui::Key::Z);
        assert_eq!(d.cells(), shown[k], "back to {k}");
    }
}

/// まとめて貼り付けた値は、数が多くても全部、組み直す前から表に出る。前の値に戻しても同じ
#[test]
fn flow_pasted_cells_all_show_before_the_rebuild() {
    use crate::lens_data::{Act, Col};
    let mut blocks = vec![
        json!({ "type": "stop", "semi": 2 }),
        json!({ "type": "air", "t": 5 }),
    ];
    for i in 0..60 {
        blocks.push(json!({ "type": "lens", "id": format!("L{i}"), "source": { "surfaces": [
            { "radius": 4000, "t": 4, "medium": "N-BK7", "semi": 8 }, { "radius": -6000, "semi": 8 }] } }));
        blocks.push(json!({ "type": "air", "t": 1 }));
    }
    let doc = json!({ "wavelengths": [{ "um": 0.5875618 }], "blocks": blocks,
        "aperture": { "type": "epd", "value": 1 } });
    let file = std::env::temp_dir().join(format!("lensbench-paste-{}.json", std::process::id()));
    std::fs::write(&file, doc.to_string()).unwrap();
    let mut d = Drive::quiet("pasted cells", open(file.to_str().unwrap()));
    let radii = |d: &mut Drive| -> Vec<f64> {
        d.h.state_mut()
            .c
            .with_ld_ctx(|_, _, ctx| ctx.rows[2..122].iter().map(|r| r.r).collect())
    };
    let mut shown = vec![radii(&mut d)];
    assert_eq!(shown[0][..2], [4000.0, -6000.0]);
    for add in [1000.0, 2000.0] {
        let want: Vec<f64> = (0..120).map(|j| add + f64::from(j)).collect();
        let edit = |(j, r): (usize, &f64)| Act::Edit {
            j: j + 2,
            col: Col::R,
            value: json!(r),
        };
        let acts = want.iter().enumerate().map(edit).collect();
        let c = &mut d.h.state_mut().c;
        c.on_ld(Act::Batch(acts));
        c.d.combo_hist.commit(&mut c.d.core.doc);
        assert_eq!(radii(&mut d), want);
        shown.push(want);
    }
    for k in [1, 0] {
        d.h.state_mut().c.undo(true, 1);
        assert_eq!(radii(&mut d), shown[k]);
    }
    d.settle();
    assert_eq!(radii(&mut d), shown[0]);
    let _ = std::fs::remove_file(&file);
}

/// ファイルを開いた直後は、元に戻す・やり直す段が無い（.zmx も .json も。起動で開いても、画面から開いても）
#[test]
fn flow_opening_a_file_leaves_nothing_to_undo() {
    // 同じ .json をまた開くとそのタブへ移るだけなので、画面からは別のを開く
    for (file, next) in [(A0, A0), (P5, P6)] {
        let mut d = Drive::quiet("undo after open", open(file));
        d.expect_no_steps(file);
        d.h.state_mut().c.open_doc(&root().join(next));
        d.settle();
        assert_eq!(d.app().c.doc_count(), 2);
        d.expect_no_steps(next);
    }
}

/// P5 を開いて（edit なら状態を 1 つ足して）閉じたときに残す作業
fn stored(edit: bool) -> Kept {
    let mut d = Drive::quiet("undo at start, before", open(P5));
    if edit {
        d.add_state();
    }
    let mut kept = Kept::default();
    eframe::App::save(d.h.state_mut(), &mut kept);
    kept
}

/// 前に閉じたときの文書が戻る所へ、起動でファイルを渡して開く。前の文書に失う変更が無ければ替えて段を残さず、
/// 保存していない変更があればそのタブを残す。読めないファイルなら前の文書のまま
#[test]
fn flow_opening_at_the_start_keeps_only_unsaved_work() {
    for (edit, docs) in [(false, 1), (true, 2)] {
        let mut d = Drive::restored("undo at start", stored(edit), open(A0));
        let c = &d.app().c;
        assert_eq!(c.doc_count(), docs, "edited: {edit}");
        assert!(c.d.loc.shown().is_some_and(|p| p.ends_with(A0)));
        d.expect_no_steps("A0 at the start");
        if edit {
            let other = d.app().c.order[0];
            d.h.state_mut().c.switch_doc(other);
            d.settle();
            assert!(d.app().c.d.dirty(), "the edit of the last time is lost");
            // 残したタブを保存した形にしてから同じタブに開く: 起動のときではないので、段に残る
            let before = d.ids();
            let c = &mut d.h.state_mut().c;
            c.d.loc.saved_combo = crate::combo_doc::Snap::of(&c.d.doc);
            c.open_here = true;
            c.open_doc(&root().join(A0));
            d.settle();
            assert_ne!(d.ids(), before);
            d.command(egui::Key::Z);
            assert_eq!(d.ids(), before);
        }
    }
    let d = Drive::restored(
        "undo at start, missing",
        stored(false),
        open("no-such-file.json"),
    );
    assert!(d.app().c.d.loc.shown().is_some_and(|p| p.ends_with(P5)));
}

/// ファイルに保存していない前回の文書を戻したら、下の行で知らせる（系を読み終えても残る）。変えていない文書だけなら言わない
#[test]
fn flow_the_start_says_the_last_work_came_back() {
    let said = |d: &Drive| d.app().c.d.status.text.clone();
    let d = Drive::restored("came back", stored(true), Args::default());
    let t = said(&d);
    assert!(
        t.starts_with("Brought back the work of the last session"),
        "{t}"
    );
    assert!(t.contains("P5_triplet_blocks.json"), "{t}");
    drop(d);
    let d = Drive::restored("came back, unchanged", stored(false), Args::default());
    assert!(!said(&d).contains("last session"), "{}", said(&d));
    drop(d);
    // 一度もファイルにしていない文書
    let mut d = Drive::quiet("untitled, before", Args::default());
    d.h.state_mut().c.apply_fig(FigAct::Edit(FigEdit::Insert {
        at: 0,
        pick: Box::new(crate::combo::Block::new(crate::combo::ElemKind::Plate)),
        air: 5.0,
        split: false,
        lock: false,
    }));
    d.settle();
    let mut kept = Kept::default();
    eframe::App::save(d.h.state_mut(), &mut kept);
    drop(d);
    let d = Drive::restored("came back, untitled", kept, Args::default());
    let t = said(&d);
    assert!(t.ends_with("(not saved to a file: Untitled)"), "{t}");
}

/// 起動で渡したファイルを読み終わる前に、戻った前の文書を変えたら、その文書は元に戻す段に残る
#[test]
fn flow_edit_while_the_first_file_is_read_can_be_undone_to() {
    let mut d = Drive::restored_then("edit while reading", stored(false), open(A0), |app| {
        let c = &mut app.c;
        let mut v = c.d.doc.truth_ref().clone();
        v.name = "edited while reading".into();
        let ops = lensbench_project::doc_ops::diff(c.d.doc.truth_ref(), &v).unwrap();
        c.apply_doc_ops(&ops).unwrap();
        assert!(c.d.dirty());
    });
    assert!(d.app().c.d.loc.shown().is_some_and(|p| p.ends_with(A0)));
    d.command(egui::Key::Z);
    assert!(d.doc_text().contains("edited while reading"));
}

/// 起動で渡したファイルがガラスの無いもので読めなかった後、今のタブに別のファイルを開いても、その前の文書は段に残る
#[test]
fn flow_open_here_after_a_missing_glass_keeps_the_step() {
    let dir = std::env::temp_dir().join(format!("lensbench-no-glass-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("bad.zmx");
    let text = lensbench_core::glass::decode_text(&std::fs::read(root().join(A0)).unwrap());
    let glass = text.lines().find_map(|l| l.trim().strip_prefix("GLAS "));
    let name = glass.unwrap().split(' ').next().unwrap();
    let text = text.replace(&format!("GLAS {name} "), "GLAS NOSUCHGLASS ");
    std::fs::write(&bad, text).unwrap();
    let mut args = open(A0);
    args.open = Some(bad);
    let mut d = Drive::restored("open here after no glass", stored(false), args);
    assert!(d.app().c.d.missing_glass.is_some());
    // 読めなかったタブに作りかけてから、別のファイルを同じタブに開く
    d.h.state_mut().c.d.missing_glass = None;
    d.settle();
    d.press("+ Add a surface");
    let made = d.ids();
    assert!(!made.is_empty());
    let c = &mut d.h.state_mut().c;
    c.open_here = true;
    c.open_doc(&root().join(A0));
    d.settle();
    let c = &d.app().c;
    assert_eq!(c.doc_count(), 1);
    assert!(c.d.loc.shown().is_some_and(|p| p.ends_with(A0)));
    assert_ne!(d.ids(), made);
    d.command(egui::Key::Z);
    assert_eq!(d.ids(), made, "the document before is gone");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 後の空気を持たない要素だけの系（取り込んだ .zmx）の後ろに足した面も、やり直した文書が足したときと同じ
#[test]
fn flow_redone_surface_leaves_the_same_document() {
    let mut d = Drive::new("redo add", open("examples/projects/P7_zmx_groups.json"));
    let doc = |d: &Drive| d.app().c.d.doc.project_now();
    let first = doc(&d);
    d.press("+ Surface");
    let added = doc(&d);
    assert_ne!(added["blocks"], first["blocks"], "nothing was added");
    d.command(egui::Key::Z);
    assert_eq!(doc(&d)["blocks"], first["blocks"], "Ctrl+Z");
    d.command(egui::Key::Y);
    assert_eq!(doc(&d)["blocks"], added["blocks"], "Ctrl+Y");
}

/// 表の升に打ちかけて Ctrl+Z を押し、ほかの升を押す: 元の値のまま（直す前は欄が空に戻り、平面・空気が入った。打つ速さに
/// よっては途中の字が入った）。Ctrl+Y なら打った字に進む
#[test]
fn flow_undo_in_a_cell_goes_back_to_its_value() {
    let mut d = Drive::quiet("undo in a cell", open(A0));
    // 狭い画面では、クリア半径の列の真ん中がプロパティの区画の下に入り、押しても升に届かない
    d.wide();
    let doc = |d: &Drive| d.app().c.d.doc.project_now();
    let was = doc(&d);
    let cells = [
        ("Radius", "27"),
        ("Thickness", "27"),
        ("Material", "N-BK7"),
        ("Semi-diameter", "27"),
        ("Comment", "xy"),
    ];
    for (col, typed) in cells {
        for (frames, f2) in [(1, false), (90, false), (1, true)] {
            let start = |d: &mut Drive| {
                d.press(&format!("Surface 1 {col}"));
                if f2 {
                    d.h.key_press(egui::Key::F2);
                    d.h.run_steps(3);
                }
                for c in typed.chars() {
                    d.h.event(egui::Event::Text(c.into()));
                    d.h.run_steps(frames);
                }
                d.h.run_steps(2);
                assert!(d.h.ctx.text_edit_focused(), "{col}");
                d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
                d.h.run_steps(2);
            };
            start(&mut d);
            d.press("Surface 3 Comment");
            d.settle();
            assert_eq!(doc(&d), was, "{col} {frames} {f2}");
            assert!(!d.app().c.can_undo(true), "{col} {frames} {f2}");
        }
    }
    d.press("Surface 1 Radius");
    d.h.event(egui::Event::Text("27".into()));
    d.h.run_steps(3);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.h.run_steps(2);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
    d.h.run_steps(2);
    d.press("Surface 3 Comment");
    d.settle();
    assert_eq!(d.app().c.d.sys.ld_rows[1].r, 27.0);
}

/// 日本語入力の変換中に Ctrl+Z（か Esc）を押すと、IME がキーを取り、欄には「変換の字が無くなった」としか届かない。その後に
/// 離れても元の値のまま（直す前は欄が空になり、平面・空気が入った）。同じ欄で打ち直せば、打った字が入る
#[test]
fn flow_dropped_composition_keeps_the_value() {
    use egui::{Event, ImeEvent};
    let pre = |t: &str| {
        Event::Ime(ImeEvent::Preedit {
            text: t.into(),
            active_range_chars: None,
        })
    };
    let commit = |t: &str| Event::Ime(ImeEvent::Commit(t.into()));
    let mut d = Drive::quiet("dropped composition", open(A0));
    let doc = |d: &Drive| d.app().c.d.doc.project_now();
    let was = doc(&d);
    let cols = [
        "Radius",
        "Thickness",
        "Material",
        "Semi-diameter",
        "Comment",
    ];
    for col in cols {
        for f2 in [false, true] {
            // 変換の字と、そのとりやめが届くフレーム
            let cases = [
                vec![vec![pre("２")], vec![pre("２７")], vec![pre("")]],
                vec![vec![pre("２")], vec![], vec![], vec![commit("")]],
                vec![vec![pre("２")], vec![pre("２７"), pre("")]],
                vec![vec![pre("２"), pre("２７"), pre("")]],
            ];
            for (k, frames) in cases.iter().enumerate() {
                for wait in [0, 3] {
                    let at = format!("{col} {f2} {k} {wait}");
                    d.press(&format!("Surface 1 {col}"));
                    if f2 {
                        d.h.key_press(egui::Key::F2);
                        d.h.run_steps(3);
                    }
                    let away = d.rects(&named("Surface 3 Comment", None))[0].center();
                    for evs in frames {
                        d.h.input_mut().events.extend(evs.iter().cloned());
                        if wait > 0 || evs != frames.last().unwrap() {
                            d.h.step();
                        }
                    }
                    d.h.run_steps(wait);
                    // wait 0 は、とりやめと押すのが 1 フレームに重なる
                    for pressed in [true, false] {
                        d.h.input_mut().events.extend([
                            Event::PointerMoved(away),
                            Event::PointerButton {
                                pos: away,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Default::default(),
                            },
                        ]);
                        d.h.step();
                    }
                    d.settle();
                    assert_eq!(doc(&d), was, "{at}");
                    assert!(!d.app().c.can_undo(true), "{at}");
                }
            }
        }
    }
    // とりやめた後の Ctrl+Y では何も変わらず、打てば元の字と入れ替わる
    d.press("Surface 1 Radius");
    for e in [pre("２"), pre("")] {
        d.h.event(e);
        d.h.run_steps(2);
    }
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
    d.h.run_steps(2);
    for e in [pre("３"), commit("３１")] {
        d.h.event(e);
        d.h.run_steps(2);
    }
    d.press("Surface 3 Comment");
    d.settle();
    assert_eq!(d.app().c.d.sys.ld_rows[1].r, 31.0);
    // 変換の前に打った字は残る。自分で消した欄は、今までどおり平面
    for (evs, want) in [
        (vec![Event::Text("4".into()), pre("２"), pre("")], 4.0),
        (vec![Event::Text("4".into())], f64::INFINITY),
    ] {
        d.press("Surface 1 Radius");
        for e in evs {
            d.h.event(e);
            d.h.run_steps(2);
        }
        if want.is_infinite() {
            d.h.key_press(egui::Key::Backspace);
            d.h.run_steps(2);
        }
        d.press("Surface 3 Comment");
        d.settle();
        assert_eq!(d.app().c.d.sys.ld_rows[1].r, want);
    }
}

/// 変換をとりやめた後に続けて打った字は、変換の前に打った字の続きに入る（前に打った字が消え、違う値が入っていた）
#[test]
fn flow_typing_goes_on_after_a_dropped_composition() {
    use egui::{Event, ImeEvent, Key};
    let pre = |t: &str| {
        Event::Ime(ImeEvent::Preedit {
            text: t.into(),
            active_range_chars: None,
        })
    };
    let t = |t: &str| Event::Text(t.into());
    let commit = |t: &str| Event::Ime(ImeEvent::Commit(t.into()));
    let mut d = Drive::quiet("typing after a dropped composition", open(A0));
    for (evs, want) in [
        (vec![t("4"), pre("２"), pre(""), t("5")], 45.0),
        (vec![t("4"), t("1"), pre("２"), pre(""), t("5")], 415.0),
        (vec![pre("２"), pre(""), t("5")], 5.0),
        (
            vec![t("4"), pre("２"), pre(""), pre("５"), commit("５")],
            45.0,
        ),
    ] {
        d.press("Surface 1 Radius");
        for e in &evs {
            d.h.event(e.clone());
            d.h.run_steps(2);
        }
        d.press("Surface 3 Comment");
        d.settle();
        // 半径は曲率で持つので、丸めの分だけずれる
        let r = d.app().c.d.sys.ld_rows[1].r;
        assert!((r / want - 1.0).abs() < 1e-12, "{evs:?}: {r}");
    }
    // 字の途中に置いたカーソルも残る（45 → F2 で開いて、先頭で変換をとりやめて 1）
    d.press("Surface 1 Radius");
    d.h.key_press(Key::F2);
    d.h.run_steps(3);
    d.h.key_press(Key::Home);
    for e in [pre("２"), pre(""), t("1")] {
        d.h.event(e);
        d.h.run_steps(2);
    }
    d.press("Surface 3 Comment");
    d.settle();
    let r = d.app().c.d.sys.ld_rows[1].r;
    assert!((r / 145.0 - 1.0).abs() < 1e-12, "{r}");
}
