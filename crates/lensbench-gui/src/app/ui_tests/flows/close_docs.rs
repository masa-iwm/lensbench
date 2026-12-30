//! タブをまとめて閉じる: すべて（メニュー・Ctrl+Shift+W・タブの右クリック）とほかを。窓を閉じるときも同じ窓で聞く。保存していない文書は 1 回だけ聞く

use super::*;
use egui::{Key, Modifiers};

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P6: &str = "examples/projects/P6_states_focus_group.json";
const ALL: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::COMMAND
};

impl Drive {
    /// ファイル p を新しいタブに開く（別の所へ写したファイルで、参照しているファイルが無くても）
    fn open_tab(&mut self, p: PathBuf) -> u64 {
        crate::files::answer_next(Some(p));
        self.menu(&["File", "Open… (Ctrl+O)"]);
        self.open_as_is();
        self.app().c.d.id
    }

    fn close_all_key(&mut self) {
        self.h.key_press_modifiers(ALL, Key::W);
        self.settle();
    }

    /// 確かめの窓に、保存していない文書の名前 name が並んでいるか（タブの印 ● と同じ字なので、窓の中のものだけ）
    fn lists(&self, name: &str) -> bool {
        let want = format!("● {name}");
        let p = by().predicate(move |n| {
            n.role() == egui::accesskit::Role::Label && n.value().is_some_and(|v| v == want)
        });
        self.h.query_all(p).next().is_some()
    }

    /// 「すべて保存して閉じる」を押し、保存が順に済む（かやめる）まで回す
    fn save_all(&mut self) {
        self.press("Save all and close");
        let t0 = Instant::now();
        while self.app().c.closing_many.is_some() {
            assert!(t0.elapsed() < Duration::from_secs(20), "[{}]", self.flow);
            self.h.run_steps(1);
        }
        self.settle();
    }

    /// 窓の × を押す（閉じる頼み）
    pub(super) fn close_window(&mut self) {
        let v = &mut self.h.input_mut().viewports;
        let root = v.get_mut(&egui::ViewportId::ROOT).unwrap();
        root.events.push(egui::ViewportEvent::Close);
        self.settle();
    }

    pub(super) fn asked(&self) -> bool {
        self.shown("Save all and close") || self.shown("Save and close")
    }

    /// 残ったのは起動直後と同じ、名前の無い空の文書 1 枚
    fn expect_blank(&self) {
        let c = &self.app().c;
        assert_eq!(c.doc_count(), 1, "[{}]", self.flow);
        assert_eq!(c.order, [c.d.id], "[{}]", self.flow);
        assert!(c.d.doc.view().is_empty() && c.d.loc.shown().is_none());
        assert!(!self.asked(), "[{}] still asking", self.flow);
    }

    /// 文言の部品を右クリックする
    pub(super) fn right_click(&mut self, label: &str) {
        let pos = self.find(label, None).center();
        self.right_click_at(pos);
    }

    pub(super) fn right_click_at(&mut self, pos: egui::Pos2) {
        self.h.hover_at(pos);
        for pressed in [true, false] {
            self.h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::default(),
            });
            self.h.run_steps(1);
        }
        self.settle();
    }
}

/// 2 枚開く → 片方を変える → すべて閉じる → 聞かれる → やめると 2 枚のまま → 保存せずに閉じる → 空の 1 枚。
/// 変更が無ければ聞かない
#[test]
fn flow_close_all_asks_once() {
    let mut d = Drive::quiet("close all", open(P5));
    let first = d.app().c.d.id;
    d.add_state();
    let second = d.open_tab(root().join(P6));
    assert_ne!(first, second);
    d.menu(&["File", "Close all (Ctrl+Shift+W)"]);
    assert!(d.asked(), "not asked");
    assert!(d.lists("P5_triplet_blocks.json"));
    assert!(!d.lists("P6_states_focus_group.json"));
    d.press("Cancel");
    assert!(!d.asked());
    assert_eq!(d.app().c.order, [first, second]);
    d.close_all_key();
    assert!(d.asked(), "Ctrl+Shift+W did not ask");
    d.h.key_press(Key::Escape);
    d.settle();
    assert_eq!(d.app().c.order, [first, second]);
    d.close_all_key();
    d.press("Close without saving");
    d.expect_blank();

    d.open_tab(root().join(P6));
    d.close_all_key();
    d.expect_blank();
}

/// すべて保存して閉じる: 保存先のある文書はそこへ、無い文書は聞く。聞かれてやめたら 1 枚も閉じない
#[test]
fn flow_close_all_saves_each_document() {
    let dir = std::env::temp_dir().join(format!("lensbench-close-all-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.json"), dir.join("b.json"));
    std::fs::copy(root().join(P5), &a).unwrap();
    let mut d = Drive::quiet("close all, save", open(P6));
    // 名前の無い文書（新しいタブに面を 1 つ）
    let first = d.app().c.d.id;
    d.menu(&["File", "New tab (Ctrl+T)"]);
    d.press("+ Add a surface");
    let blank = d.app().c.d.id;
    assert!(d.app().c.d.loc.doc_path.is_none() && d.app().c.dirty());
    let named = d.open_tab(a.clone());
    d.add_state();
    let kept = d.app().c.d.doc.truth_ref().states[0].name.clone();
    assert_eq!(d.app().c.order, [first, blank, named]);

    crate::files::answer_next(None);
    d.close_all_key();
    d.save_all();
    assert_eq!(
        d.app().c.order,
        [first, blank, named],
        "closed after cancel"
    );
    assert_eq!(d.app().c.d.id, blank, "the document being saved is shown");
    assert!(d.app().c.closing_many.is_none() && !d.asked());

    crate::files::answer_next(Some(b.clone()));
    d.close_all_key();
    d.save_all();
    d.expect_blank();
    let text = std::fs::read_to_string(&a).unwrap();
    assert!(
        text.contains(&format!("\"{kept}\"")),
        "a.json was not saved"
    );
    assert!(b.is_file(), "b.json was not written");
    let _ = std::fs::remove_dir_all(&dir);
}

/// タブの右クリック: ほかを閉じる → 押したタブだけ残る（今のタブでなくても）。1 枚なら選べない
#[test]
fn flow_close_other_tabs() {
    let mut d = Drive::quiet("close others", open(P5));
    let first = d.app().c.d.id;
    d.open_tab(root().join(P6));
    d.open_tab(root().join("tests/refs/A0/system.zmx"));
    d.right_click("P5_triplet_blocks.json");
    d.press("Close others");
    assert_eq!(d.app().c.order, [first]);
    assert_eq!((d.app().c.d.id, d.app().c.doc_count()), (first, 1));
    assert!(!d.app().c.d.doc.view().is_empty());
}

/// 閉じた文書で回している公差の計算は、終わりまで待たずに止まる。まとめて閉じるときは止めてよいと答えた後に、変更もある
/// 文書を 1 枚閉じるときは保存が済んだら
#[test]
fn flow_close_stops_the_running_calculation() {
    let file = std::env::temp_dir().join(format!("lb-close-run-{}.json", std::process::id()));
    // 参照は元のフォルダからの相対なので、写した先から読めるように絶対パスにする
    let text = std::fs::read_to_string(root().join(P5)).unwrap();
    let refs = root()
        .join("tests")
        .display()
        .to_string()
        .replace('\\', "/");
    std::fs::write(&file, text.replace("../../tests", &refs)).unwrap();
    close_running(P5, None);
    close_running(&file.display().to_string(), Some(&file));
    let _ = std::fs::remove_file(&file);
}

/// 文書 at で公差を回して閉じる。saved があれば、変えてから 1 枚を「保存して閉じる」
fn close_running(at: &str, saved: Option<&std::path::Path>) {
    let mut d = Drive::quiet("close, stop", open(at));
    d.open_as_is();
    if saved.is_some() {
        d.add_state();
    }
    // 開けていないと、計算の場に残った前の試験の系で回る（場はプロセスで 1 つ）
    assert!(
        d.app().c.d.sys.summary.is_some(),
        "{}",
        d.app().test_state()
    );
    let engine = d.app().c.d.lanes.main.engine().clone();
    let c = &mut d.h.state_mut().c;
    let mut spec = c.run_settings(RunKind::Tolerance).unwrap();
    // 放っておくと 1 分より長くかかる数
    spec["trials"] = 20_000_000.into();
    c.start_run(RunKind::Tolerance, Ok(spec), false);
    let wait = |d: &mut Drive, on: bool| {
        let t0 = Instant::now();
        while engine.tolerance_progress().is_some() != on {
            assert!(
                t0.elapsed() < Duration::from_secs(20),
                "running should be {on}: {}",
                d.app().test_state()
            );
            d.h.run_steps(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait(&mut d, true);
    // 計算が終わるのを待たずに押す
    let tap = |d: &mut Drive, label: &str| {
        let pos = d.find(label, None).center();
        d.h.hover_at(pos);
        d.h.run_steps(1);
        for pressed in [true, false] {
            d.h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            });
        }
        d.h.run_steps(3);
    };
    match saved {
        None => d.h.key_press_modifiers(ALL, Key::W),
        Some(_) => d.h.key_press_modifiers(Modifiers::COMMAND, Key::W),
    }
    d.h.run_steps(5);
    assert!(engine.tolerance_progress().is_some());
    tap(
        &mut d,
        match saved {
            None => "Stop and close",
            Some(_) => "Save and close",
        },
    );
    wait(&mut d, false);
    d.settle();
    d.expect_blank();
    if let Some(f) = saved {
        let text = std::fs::read_to_string(f).unwrap();
        assert!(text.contains("\"states\""), "not saved");
    }
}

/// 窓を閉じる: 今のタブだけでなく、ほかのタブの保存していない変更も並べて聞く。やめると閉じない。保存せずに
/// 閉じると、タブは最後に保存した形で作業の保存に残る（それまでの作業の保存には変更が入り、落ちたときは戻る）
#[test]
fn flow_close_window_lists_every_unsaved_tab() {
    let mut d = Drive::quiet("close window", open(P5));
    d.add_state();
    let first = d.app().c.d.id;
    let second = d.open_tab(root().join(P6));
    d.add_state();
    d.close_window();
    assert!(d.lists("P5_triplet_blocks.json"));
    assert!(d.lists("P6_states_focus_group.json"));
    d.press("Cancel");
    assert!(!d.asked() && !d.app().c.close_ok);
    let changed = |d: &mut Drive| {
        let ses = d.h.state_mut().c.all_sessions();
        assert_eq!(ses.others.len(), 1);
        [&ses, &ses.others[0]].map(|s| s.combo.file() != s.saved.as_ref().unwrap().file())
    };
    assert_eq!(changed(&mut d), [true, true]);
    d.close_window();
    d.press("Close without saving");
    assert!(d.app().c.close_ok && !d.asked());
    assert_eq!(d.app().c.order, [first, second]);
    assert_eq!(changed(&mut d), [false, false]);
}

/// 「保存しないで閉じる」では、実行の設定もファイルに保存した分に戻る（捨てた変更の要素を指したまま残さない）
#[test]
fn flow_close_without_saving_drops_the_run_settings() {
    let dir = std::env::temp_dir().join(format!("lensbench-close-sets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("sets.json");
    let mut v: Value =
        serde_json::from_str(&std::fs::read_to_string(root().join(P5)).unwrap()).unwrap();
    let tol = |name: &str| json!({"tolerance": {"tols": [{"param": name, "pm": 0.01}]}});
    v["design"] = tol("1.r");
    std::fs::write(&file, v.to_string()).unwrap();
    let mut d = Drive::quiet("close window, settings", open(P6));
    d.add_state();
    d.open_tab(file.clone());
    d.add_state();
    for id in d.app().c.order.clone() {
        let c = &mut d.h.state_mut().c;
        c.switch_doc(id);
        c.set_panels(&tol("2.r"));
    }
    d.settle_rest();
    d.close_window();
    d.press("Close without saving");
    let ses = d.h.state_mut().c.all_sessions();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(ses.panels["tolerance"]["tols"][0]["param"], "1.r");
    assert!(ses.others[0].panels.is_null(), "{}", ses.others[0].panels);
}

/// 窓を閉じるときの「すべて保存して閉じる」: 裏のタブもそれぞれの保存先へ書いてから閉じる。無題の文書は聞かない
/// （作業の保存に残る）。保存先を選ぶのをやめると閉じない
#[test]
fn flow_close_window_saves_every_tab() {
    let dir = std::env::temp_dir().join(format!("lensbench-close-win-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.json"), dir.join("b.json"));
    std::fs::copy(root().join(P5), &a).unwrap();
    let mut d = Drive::quiet("close window, save", open(P6));
    d.menu(&["File", "New tab (Ctrl+T)"]);
    d.press("+ Add a surface");
    d.close_window();
    assert!(!d.asked(), "asked for an untitled document");

    d.open_tab(a.clone());
    d.add_state();
    let kept = d.app().c.d.doc.truth_ref().states[0].name.clone();
    // .zmx から開いた文書は保存先を聞く
    let zmx = d.open_tab(root().join("tests/refs/A0/system.zmx"));
    d.add_state();
    crate::files::answer_next(None);
    d.close_window();
    d.save_all();
    assert!(!d.app().c.close_ok, "closed after cancel");
    assert_eq!(d.app().c.d.id, zmx, "the document being saved is shown");
    let text = std::fs::read_to_string(&a).unwrap();
    assert!(text.contains(&format!("\"{kept}\"")), "a.json not saved");

    crate::files::answer_next(Some(b.clone()));
    d.close_window();
    assert!(!d.lists("a.json"), "already saved");
    d.press("Save and close");
    let t0 = Instant::now();
    while !d.app().c.close_ok {
        assert!(t0.elapsed() < Duration::from_secs(20), "not closed");
        d.h.run_steps(1);
    }
    assert!(b.is_file(), "b.json was not written");
    assert_eq!(d.app().c.doc_count(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 画面を描かない回（最小化している・描画が遅れている）に閉じる頼みが来ても、失う変更があれば止めて、描いたときに聞く
#[test]
fn flow_close_without_a_frame_still_asks() {
    // 描かない回に閉じる頼みを渡し、窓へ頼んだことを返す
    fn close(d: &mut Drive, minimized: bool) -> Vec<egui::ViewportCommand> {
        let ctx = d.h.ctx.clone();
        let mut raw = egui::RawInput::default();
        let root = raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        root.minimized = Some(minimized);
        root.events.push(egui::ViewportEvent::Close);
        let app = d.h.state_mut();
        let mut out = ctx.run_logic(&raw, |ctx| {
            eframe::App::logic(app, ctx, &mut eframe::Frame::_new_kittest());
        });
        (out.viewport_commands.remove(&egui::ViewportId::ROOT)).unwrap_or_default()
    }
    for minimized in [false, true] {
        let mut d = Drive::quiet("close without a frame", open(P5));
        assert_eq!(close(&mut d, minimized), [], "nothing to lose");
        d.settle();
        assert!(!d.asked());
        d.add_state();
        let asks = close(&mut d, minimized);
        assert_eq!(asks[0], egui::ViewportCommand::CancelClose);
        // 最小化したままだと聞く窓が見えない
        let shown = asks.contains(&egui::ViewportCommand::Minimized(false));
        assert_eq!(shown, minimized);
        d.settle();
        assert!(d.asked(), "minimized: {minimized}");
    }
}

/// 計算中の実行がある文書は、変更が無くても閉じる・終える前に聞く。やめれば続き、止めて閉じるは保存のボタンを出さない。
/// 計算が終われば聞かずに閉じる
#[test]
fn flow_close_while_calculating_asks() {
    let mut d = Drive::quiet("close while calculating", open(P5));
    let first = d.app().c.d.id;
    let second = d.open_tab(root().join(P6));
    let begin = |d: &mut Drive| {
        let runs = &mut d.h.state_mut().c.d.p.runs;
        runs.begin(RunKind::Swap, json!({}), false, None)
    };
    let id = begin(&mut d);
    let still = "P6_states_focus_group.json is still calculating";
    let says = |d: &Drive, t: &str| {
        let t = t.to_string();
        let p = by().predicate(move |n| n.value().is_some_and(|v| v.starts_with(&t)));
        d.h.query_all(p).next().is_some()
    };
    d.menu(&["File", "Close tab (Ctrl+W)"]);
    assert!(says(&d, still) && !d.asked(), "no question");
    d.press("Cancel");
    assert_eq!(d.app().c.order, [first, second]);
    // 窓を閉じる・まとめて閉じる（裏の文書でも）
    d.h.state_mut().c.switch_doc(first);
    d.settle();
    for quit in [true, false] {
        match quit {
            true => d.close_window(),
            false => d.close_all_key(),
        }
        assert!(says(&d, "P6_states_focus_group.json (calculating)"));
        assert!(!d.asked() && !d.app().c.close_ok);
        d.press("Cancel");
    }
    // 終われば聞かない
    d.h.state_mut().c.switch_doc(second);
    d.h.state_mut().c.d.p.runs.get_mut(id).unwrap().state = lensbench_docedit::runs::RunState::Done;
    d.menu(&["File", "Close tab (Ctrl+W)"]);
    assert_eq!(d.app().c.order, [first]);
    // 変更もあれば、保存も選べる
    d.add_state();
    begin(&mut d);
    d.menu(&["File", "Close tab (Ctrl+W)"]);
    assert!(d.asked() && says(&d, "P5_triplet_blocks.json has unsaved changes"));
    d.press("Close without saving");
    d.expect_blank();
}
