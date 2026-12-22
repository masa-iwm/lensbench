//! タブをまとめて閉じる: すべて（メニュー・Ctrl+Shift+W・タブの右クリック）とほかを。保存していない文書は 1 回だけ聞く

use super::*;
use egui::{Key, Modifiers};

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P6: &str = "examples/projects/P6_states_focus_group.json";
const ALL: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::COMMAND
};

impl Drive {
    /// ファイル p を新しいタブに開く
    fn open_tab(&mut self, p: PathBuf) -> u64 {
        crate::files::answer_next(Some(p));
        self.menu(&["File", "Open… (Ctrl+O)"]);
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

    fn asked(&self) -> bool {
        self.shown("Save all and close")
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

/// 閉じた文書で回している公差の計算は、終わりまで待たずに止まる
#[test]
fn flow_close_all_stops_the_running_calculation() {
    let mut d = Drive::quiet("close all, stop", open(P5));
    let engine = d.app().c.d.worker.engine().clone();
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
    d.close_all_key();
    d.expect_blank();
    wait(&mut d, false);
}
