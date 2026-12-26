//! 保存した変更と操作の記録が、知らせなしに消えない: 同じファイルを 2 度開く、開いた後に書き換わったファイルに保存する、
//! 記録の保存先を選ぶ窓を取り消す・書けない

use super::*;
use lensbench_gui_model::record::Record;

/// 参照しているファイルの無い見本（写しをほかのフォルダで開ける）
const P11: &str = "examples/projects/P11_flat_double_pass.json";
const P6: &str = "examples/projects/P6_states_focus_group.json";
const CTRL: egui::Modifiers = egui::Modifiers::COMMAND;

/// 試験の間だけあるフォルダ
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("lb-lost-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    /// 見本 `from` の写し
    fn copy(&self, name: &str, from: &str) -> PathBuf {
        let p = self.0.join(name);
        std::fs::copy(root().join(from), &p).unwrap();
        p
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// ファイルに書いてある状態の数
fn states(p: &Path) -> usize {
    let v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    v["states"].as_array().map_or(0, Vec::len)
}

impl Drive {
    fn save_key(&mut self) {
        self.h.key_press_modifiers(CTRL, egui::Key::S);
        self.settle();
    }

    fn status_has(&self, t: &str) -> bool {
        self.app().c.d.status.text.contains(t)
    }
}

/// 同じファイルを 2 度開くと、新しいタブでなく、もう開いているタブへ移って知らせる（直す前は 2 つのタブになり、後の保存が
/// 先に保存した変更を消した）。上書きしない .zmx はいくつでも開ける
#[test]
fn flow_an_open_file_is_not_opened_twice() {
    let dir = Dir::new("twice");
    let (a, z) = (
        dir.copy("a.json", P11),
        dir.copy("z.zmx", "tests/refs/A0/system.zmx"),
    );
    let mut d = Drive::quiet("same file", open(&a.display().to_string()));
    let first = d.app().c.d.id;
    d.add_state();
    d.open_file(&root().join(P6));
    assert_eq!(d.app().c.doc_count(), 2);
    // 書き方の違うパスでも
    std::fs::create_dir_all(dir.0.join("sub")).unwrap();
    d.open_file(&dir.0.join("sub").join("..").join("a.json"));
    assert_eq!((d.app().c.doc_count(), d.app().c.d.id), (2, first));
    assert!(
        d.status_has("a.json is already open"),
        "{}",
        d.app().test_state()
    );
    assert!(!d.status_has("has changed"));
    // 変更は残っていて、保存できる
    assert!(d.app().c.dirty());
    d.save_key();
    assert_eq!(states(&a), 1);
    // ほかのアプリが書き換えた後なら、そのことも言う
    std::fs::copy(root().join(P11), &a).unwrap();
    d.open_file(&a);
    assert_eq!(d.app().c.doc_count(), 2);
    assert!(d.status_has("has changed since it was opened"));
    for n in [3, 4] {
        d.open_file(&z);
        assert_eq!(d.app().c.doc_count(), n);
    }
}

/// 開いた後にほかのアプリ（2 つ目の lensbench も）が書き換えたファイルに保存するときは聞く。閉じれば書かず、別の名前なら
/// 元は残り、上書きと答えれば書く。その後と、変わっていないファイルでは聞かない
#[test]
fn flow_a_file_changed_elsewhere_is_not_overwritten_silently() {
    let dir = Dir::new("changed");
    let (a, b) = (dir.copy("a.json", P11), dir.0.join("b.json"));
    let theirs = std::fs::read(root().join(P6)).unwrap();
    let mut d = Drive::quiet("changed file", open(&a.display().to_string()));
    d.add_state();
    d.save_key();
    assert!(!d.shown("Overwrite"), "asked about its own save");
    assert_eq!(states(&a), 1);
    d.add_state();
    std::fs::write(&a, &theirs).unwrap();
    d.save_key();
    d.expect("Overwrite", "the file has changed");
    assert_eq!(std::fs::read(&a).unwrap(), theirs);
    d.h.key_press(egui::Key::Escape);
    d.settle();
    assert!(d.status_has("Not saved") && d.app().c.dirty());
    assert_eq!(std::fs::read(&a).unwrap(), theirs);
    // 閉じるときの保存も聞き、やめれば閉じない
    d.h.key_press_modifiers(CTRL, egui::Key::W);
    d.settle();
    d.press("Save and close");
    d.expect("Overwrite", "the file has changed");
    d.h.key_press(egui::Key::Escape);
    d.settle();
    assert!(!d.app().c.d.doc.view().is_empty() && d.app().c.dirty());
    assert_eq!(std::fs::read(&a).unwrap(), theirs);
    // 別の名前で
    d.save_key();
    crate::files::answer_next(Some(b.clone()));
    d.press("Save As…");
    assert_eq!((states(&b), std::fs::read(&a).unwrap()), (2, theirs));
    assert!(!d.app().c.dirty());
    // 上書きする
    std::fs::copy(root().join(P11), &b).unwrap();
    d.add_state();
    d.save_key();
    d.press("Overwrite");
    assert_eq!(states(&b), 3);
    d.add_state();
    d.save_key();
    assert!(!d.shown("Overwrite"));
    assert_eq!(states(&b), 4);
}

/// 記録の保存先の窓を取り消しても、書けなくても、記録は残って続き、もう一度保存できる（直す前は消えた）。保存しないなら
/// 捨てられる
#[test]
fn flow_a_recording_outlives_a_cancelled_save() {
    let dir = Dir::new("record");
    let to = dir.0.join("ops.json");
    let stop = ["Edit", "Stop recording and save…"];
    let mut d = Drive::quiet("record", open(P11));
    d.menu(&["Edit", "Record operations"]);
    d.add_state();
    crate::files::answer_next(None);
    d.menu(&stop);
    assert!(d.app().c.rec.is_some(), "lost by cancelling");
    d.add_state();
    crate::files::answer_next(Some(dir.0.join("no-such-folder").join("ops.json")));
    d.menu(&stop);
    assert!(d.app().c.d.status.error, "{}", d.app().test_state());
    assert!(d.app().c.rec.is_some(), "lost by a failed write");
    crate::files::answer_next(Some(to.clone()));
    d.menu(&stop);
    assert!(d.app().c.rec.is_none());
    let r = Record::read(&std::fs::read_to_string(&to).unwrap()).unwrap();
    assert_eq!(r.ops.len(), 2, "{}", r.text());
    // 捨てる
    d.menu(&["Edit", "Record operations"]);
    d.add_state();
    d.menu(&["Edit", "Discard the recording"]);
    assert!(d.app().c.rec.is_none() && d.status_has("Discarded the recording"));
}
