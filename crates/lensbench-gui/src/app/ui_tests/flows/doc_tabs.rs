//! 文書のタブ: いくつも一緒に開く、あふれたタブを見る・選ぶ、Ctrl+Tab で回る

use super::*;
use egui::accesskit::Role;
use lensbench_gui_model::menu::Host;

const CTRL: egui::Modifiers = egui::Modifiers::COMMAND;

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// 試験の間だけある、長い名前の系のファイル
struct Files(PathBuf, Vec<PathBuf>);

impl Files {
    fn new(name: &str, n: usize) -> Files {
        let dir = std::env::temp_dir().join(format!("lb-tabs-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let one = |i| {
            let p = dir.join(format!(
                "a-lens-with-a-rather-long-name-at-position-{i}-of-{n}.zmx"
            ));
            std::fs::copy(root().join("tests/refs/A0/system.zmx"), &p).unwrap();
            p
        };
        let v = (1..=n).map(one).collect();
        Files(dir, v)
    }

    fn name(&self, i: usize) -> String {
        self.1[i]
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Drive {
    fn drop_files(&mut self, files: &[PathBuf]) {
        let one =
            |p: &PathBuf| -> egui::DroppedFileHandle { std::sync::Arc::new(Dropped(p.clone())) };
        self.h.input_mut().dropped_files = files.iter().map(one).collect();
        self.settle();
    }

    fn tab_names(&self) -> Vec<String> {
        self.app().open_docs().into_iter().map(|d| d.text).collect()
    }

    fn now(&self) -> String {
        let docs = self.app().open_docs();
        docs.into_iter().find(|d| d.now).expect("a document").text
    }

    /// タブ `name` の場所（帯の中。メニューの同じ名前の行は下にある）
    fn tab(&self, name: &str) -> egui::Rect {
        let n = name.to_string();
        let v = self.rects(&(std::rc::Rc::new(move |l: &str, _| l == n) as Match));
        let top = v.into_iter().min_by(|a, b| a.top().total_cmp(&b.top()));
        top.unwrap_or_else(|| panic!("no tab {name}: {:?}", self.texts()))
    }

    /// タブの列の見えている範囲（＋の左まで）
    fn plus(&self) -> egui::Rect {
        self.tab("+")
    }

    fn sees(&self, name: &str) -> bool {
        let t = self.tab(name);
        t.left() >= 0.0 && t.right() <= self.plus().left()
    }
}

/// 一緒に落としたファイルは、空の文書と新しいタブに落とした順に開く（直す前は最初の 1 つだけ）
#[test]
fn flow_every_dropped_file_opens() {
    let files = Files::new("drop", 3);
    let mut d = Drive::quiet("drop files", Args::default());
    d.drop_files(&files.1);
    d.press("Separate tabs");
    d.settle();
    assert_eq!(d.tab_names(), [0, 1, 2].map(|i| files.name(i)));
    assert_eq!(d.now(), files.name(2));
    let c = &d.app().c;
    let loaded = |id: &u64| c.doc_by_id(*id).unwrap().sys.summary.is_some();
    assert!(c.order.iter().all(loaded));
}

/// 「開く」の窓でいくつも選ぶ。「このタブに開く」をやめた後に落としたファイルは、今の文書を置き換えない
#[test]
fn flow_several_files_from_the_dialog() {
    let files = Files::new("pick", 3);
    let mut d = Drive::quiet("pick files", open("tests/refs/A0/system.zmx"));
    crate::files::answer_several(files.1[..2].to_vec());
    d.menu(&["File", "Open… (Ctrl+O)"]);
    d.settle();
    d.press("Separate tabs");
    d.settle();
    assert_eq!(d.app().c.doc_count(), 3);
    crate::files::answer_next(None);
    d.menu(&["File", "Open in this tab…"]);
    d.settle();
    d.drop_files(&files.1[2..]);
    assert_eq!(d.app().c.doc_count(), 4, "{:?}", d.tab_names());
}

/// 起動のときに渡したファイルは全部開く
#[test]
fn flow_every_file_given_at_start_opens() {
    let files = Files::new("start", 3);
    let args = Args {
        open: Some(files.1[0].clone()),
        also: files.1[1..].to_vec(),
        ..Args::default()
    };
    let d = Drive::quiet("files at start", args);
    assert_eq!(d.tab_names(), [0, 1, 2].map(|i| files.name(i)));
}

/// あふれたタブ: 今のタブと ＋・▼ はいつも見え、タブの上には何も重ならない。タブの上のホイールで送れ、▼ と「表示」の
/// メニューからどの文書へも移れる
#[test]
fn flow_tabs_that_do_not_fit() {
    let files = Files::new("many", 9);
    let mut d = Drive::quiet("many tabs", Args::default());
    d.drop_files(&files.1);
    d.press("Separate tabs");
    d.settle();
    let [first, last] = [files.name(0), files.name(8)];
    let at = |d: &Drive| (d.tab(&first), d.tab(&last), d.plus());
    assert!(d.sees(&last) && !d.sees(&first), "{:?}", at(&d));
    let screen = d.h.ctx.content_rect();
    assert!(d.plus().right() < screen.right());
    // 縦のホイールで左端へ。タブの下の方を押しても選べる（直す前はスクロールバーが重なっていた）
    let over = d.tab(&last);
    for _ in 0..20 {
        d.wheel(over.center(), egui::vec2(0.0, 300.0));
    }
    assert!(d.sees(&first), "{:?}", d.tab(&first));
    let r = d.tab(&first);
    d.click_at(egui::pos2(r.center().x, r.bottom() - 2.0));
    d.settle();
    assert_eq!(d.now(), first);
    // ▼ の一覧で
    d.press_role("Open documents", Role::Button);
    d.press_role(&last, Role::RadioButton);
    d.settle();
    assert_eq!(d.now(), last);
    assert!(d.sees(&last));
    // 「表示」のメニューで。選ぶとメニューは閉じる
    d.menu(&["View", "Open documents", &first]);
    d.settle();
    assert_eq!(d.now(), first);
    assert!(d.sees(&first));
    assert!(d.rects(&named("Next tab (Ctrl+Tab)", None)).is_empty());
}

/// Ctrl+Tab で次の文書、Ctrl+Shift+Tab で前の文書へ（端は回る）。書きかけの値は、元の文書に決まってから移る
#[test]
fn flow_ctrl_tab_goes_through_the_documents() {
    let files = Files::new("cycle", 3);
    let mut d = Drive::quiet("ctrl tab", open("tests/refs/A0/system.zmx"));
    d.drop_files(&files.1);
    d.press("Separate tabs");
    d.settle();
    let ids = d.app().c.order.clone();
    let shift = CTRL | egui::Modifiers::SHIFT;
    // 今は右端。次は左端
    for (m, want) in [
        (CTRL, 0),
        (CTRL, 1),
        (CTRL, 2),
        (shift, 1),
        (shift, 0),
        (shift, 3),
    ] {
        d.h.key_press_modifiers(m, egui::Key::Tab);
        d.settle();
        assert_eq!(d.app().c.d.id, ids[want]);
    }
    d.h.key_press_modifiers(CTRL, egui::Key::Tab);
    d.settle();
    d.half_type("Surface 2 Thickness", "6.25");
    d.h.key_press_modifiers(CTRL, egui::Key::Tab);
    d.settle();
    assert_eq!(d.app().c.d.id, ids[1]);
    assert!(d.text_of(ids[0]).contains("6.25"));
    assert!(!d.text_of(ids[1]).contains("6.25"));
}

/// 間隔だけ違う 3 つの位置のファイル（`lens near.zmx`・`lens mid.zmx`・`lens far.zmx`）
fn positions(name: &str) -> Files {
    let mut f = Files::new(name, 0);
    let b = std::fs::read(root().join("tests/refs/A0/system.zmx")).unwrap();
    let u: Vec<u16> = b[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let t = String::from_utf16(&u).unwrap();
    for (n, z) in [("near", "1.2"), ("mid", "1.5"), ("far", "1.9")] {
        let p = f.0.join(format!("lens {n}.zmx"));
        let to = t.replace("DISZ 1.2\r\n", &format!("DISZ {z}\r\n"));
        std::fs::write(&p, to).unwrap();
        f.1.push(p);
    }
    f
}

fn states(d: &Drive) -> Vec<String> {
    let p = d.app().c.d.doc.truth_ref();
    p.states.iter().map(|s| s.name.clone()).collect()
}

/// 位置ごとのファイルを一緒に落として「1 つの文書の状態にまとめる」: 無題の 1 つの文書になり、違う間隔だけが状態に入る。
/// まとめられないファイルは理由を出し、前の文書のまま
#[test]
fn flow_dropped_positions_become_states() {
    let files = positions("merge");
    let mut d = Drive::quiet("merge files", Args::default());
    // 閉じれば何も開かない
    d.drop_files(&files.1);
    d.h.key_press(egui::Key::Escape);
    d.settle();
    assert!(!d.shown("One document with states") && d.app().c.d.loc.doc_from.is_none());
    d.drop_files(&files.1);
    d.press("One document with states");
    d.settle();
    assert_eq!(
        states(&d),
        ["near", "mid", "far"],
        "{}",
        d.app().c.d.status.text
    );
    assert_eq!(d.tab_names(), ["Untitled"]);
    let c = &d.app().c;
    assert!(c.d.loc.doc_path.is_none() && c.d.sys.summary.is_some());
    let set = &c.d.doc.truth_ref().states[2].set;
    assert_eq!(set["L2"]["surface_edits"][0]["set"]["t"], 1.9, "{set:?}");
    // 要素の数が違うファイルとは、まとめられない
    let before = c.d.doc.truth_ref().clone();
    let other = root().join("tests/refs/C0/system.zmx");
    d.drop_files(&[files.1[0].clone(), other]);
    d.press("One document with states");
    d.settle();
    let s = &d.app().c.d.status;
    assert!(
        s.error && s.text.contains("elements instead of"),
        "{}",
        s.text
    );
    let c = &d.app().c;
    let kept = c.doc_by_id(c.order[0]).unwrap();
    assert_eq!(*kept.doc.truth_ref(), before);
}

/// メニューの「ファイルを状態として足す…」: 今の文書が基本になり、足した状態を選べる。元に戻すは 1 段
#[test]
fn flow_files_are_added_as_states() {
    let files = positions("add");
    let args = Args {
        open: Some(files.1[0].clone()),
        ..Args::default()
    };
    let mut d = Drive::quiet("add files as states", args);
    let before = d.app().c.d.doc.truth_ref().clone();
    crate::files::answer_several(files.1[1..].to_vec());
    d.menu(&["File", "Add files as states…"]);
    d.settle();
    assert_eq!(
        states(&d),
        ["near", "mid", "far"],
        "{}",
        d.app().c.d.status.text
    );
    assert_eq!(d.app().c.doc_count(), 1);
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle();
    assert_eq!(*d.app().c.d.doc.truth_ref(), before);
}
