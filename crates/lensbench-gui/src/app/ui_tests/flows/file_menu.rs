//! ファイルのメニュー: 開く・名前を付けて保存（ファイルの窓は出さずに答えを置く: files::answer_next）

use super::*;
use egui::accesskit::Role;

/// 開く → 系が出る → 状態を足す → 名前を付けて保存 → 書いたファイルに状態が入っている
#[test]
fn flow_open_and_save_as() {
    let mut d = Drive::new(
        "open and save",
        Args {
            glass_dirs: vec![root().join("tests/glass").to_string_lossy().into_owned()],
            ..Args::default()
        },
    );
    crate::files::answer_next(Some(
        root().join("examples/projects/P5_triplet_blocks.json"),
    ));
    d.menu(&["File", "Open… (Ctrl+O)"]);
    let st = d.app().test_state();
    assert_eq!(st["system"], true, "[open] {st}");
    assert!(!d.app().c.d.doc.view().is_empty(), "[open] {st}");
    d.add_state();
    let name = d.app().c.d.doc.truth_ref().states[0].name.clone();
    let dir = std::env::temp_dir().join(format!("lensbench-flows-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("saved.json");
    crate::files::answer_next(Some(out.clone()));
    d.menu(&["File", "Save As… (Ctrl+Shift+S)"]);
    let text = std::fs::read_to_string(&out).unwrap_or_else(|e| panic!("[save as] {e}"));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        text.contains(&format!("\"{name}\"")),
        "[save as] the state is not in the file"
    );
    assert_eq!(
        d.app().test_state()["doc"],
        "saved.json",
        "[save as] {}",
        d.app().test_state()
    );
}

/// 状態のある文書の .zmx の書き出し: 「.zmx にエクスポート…」は全部の状態、「今の状態だけ」は 1 つの構成
#[test]
fn flow_export_every_state_to_zmx() {
    let mut d = Drive::quiet(
        "export states",
        open("examples/projects/P6_states_focus_group.json"),
    );
    let n = d.app().c.d.doc.truth_ref().states.len();
    let dir = std::env::temp_dir().join(format!("lensbench-zmx-states-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("a.zmx");
    for (item, want) in [
        ("Export to .zmx…", n),
        ("Export the current state to .zmx…", 0),
    ] {
        crate::files::answer_next(Some(out.clone()));
        d.menu(&["File", "Export", item]);
        d.settle();
        let text =
            lensbench_core::glass::read_text(&out).unwrap_or_else(|e| panic!("[{item}] {e}"));
        let titles = text.lines().filter(|l| l.starts_with("LTTL ")).count();
        assert_eq!(titles, want, "[{item}]");
        std::fs::remove_file(&out).unwrap();
    }
    // 公差の設定は .zmx に入らないので知らせる
    let said = |d: &Drive| d.app().c.d.status.text.contains("the tolerance settings");
    assert!(!said(&d));
    let tol = &mut d.h.state_mut().c.d.p.tol;
    tol.set.insert("trials".into(), "3".into());
    crate::files::answer_next(Some(out.clone()));
    d.menu(&["File", "Export", "Export to .zmx…"]);
    d.settle();
    assert!(said(&d), "{}", d.app().c.d.status.text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// メニュー「ファイル」は、窓に入る間は送らずに最後の項目まで見える（窓に余白があるのに高さ 400 で切れていた）
#[test]
fn flow_menus_show_every_item_that_fits() {
    let mut d = Drive::quiet("menu height", open("tests/refs/A0/system.zmx"));
    // 4K の画面を 100・150・175 % で最大化した論理の大きさと、低い窓
    for (w, h) in [
        (3840.0, 2160.0),
        (2560.0, 1440.0),
        (2194.0, 1234.0),
        (1244.0, 700.0),
    ] {
        d.h.set_size(egui::vec2(w, h));
        d.settle();
        d.press_role("File", Role::Button);
        d.menu_is_whole("New (Ctrl+N)", h);
        d.h.key_press(egui::Key::Escape);
        d.settle();
        assert!(!d.shown("New (Ctrl+N)"));
    }
}

/// メニュー「ファイル」が入りきらない低い窓でも、開いたボタンに重ならず、下で送る（続けて押すと項目を選んでしまわない）
#[test]
fn flow_a_long_menu_does_not_cover_its_button() {
    let mut d = Drive::quiet("menu in a low window", open("tests/refs/A0/system.zmx"));
    d.h.set_size(egui::vec2(1244.0, 500.0));
    d.settle();
    let b = d.find("File", Some(Role::Button));
    let order = d.app().c.order.clone();
    d.click_at(b.center());
    let ctx = &d.h.ctx;
    let first = d.rects(&named("New (Ctrl+N)", None))[0];
    let layer = ctx.layer_id_at(first.center()).expect("the menu's layer");
    let r = egui::AreaState::load(ctx, layer.id).unwrap().rect();
    assert!(r.top() >= b.bottom() && r.bottom() <= 500.0, "{r:?} {b:?}");
    assert!(r.height() > 400.0, "{r:?}");
    // もう一度押すと閉じるだけ
    d.click_at(b.center());
    assert!(!d.shown("New (Ctrl+N)"));
    assert!(d.app().c.order == order && !d.app().c.d.doc.view().is_empty());
}

impl Drive {
    /// 項目 first のあるメニューの全部の項目が、窓の中で、切り抜かれずに見えている
    fn menu_is_whole(&self, first: &str, h: f32) {
        let ctx = &self.h.ctx;
        let p = self.rects(&named(first, None))[0].center();
        let layer = ctx.layer_id_at(p).expect("the menu's layer");
        let area = egui::AreaState::load(ctx, layer.id).expect("the menu's area");
        let r = area.rect();
        assert!(r.top() >= 0.0 && r.bottom() <= h, "[{}] {r:?}", self.flow);
        // 送りの欄は、はみ出した項目も木に出す。欄の左の端のそろったボタンの最後のものが欄の中にあること
        let x = self.rects(&named(first, None))[0].left();
        let last = (self
            .rects(&(std::rc::Rc::new(|_: &str, k| k == Role::Button) as Match))
            .iter())
        .filter(|b| (b.left() - x).abs() < 0.5 && b.top() > r.top())
        .map(|b| b.bottom())
        .fold(0.0, f32::max);
        assert!(last <= r.bottom(), "[{}] {last} is below {r:?}", self.flow);
    }
}
