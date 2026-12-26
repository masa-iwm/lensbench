//! 表の Delete: 面・要素・状態の表の行を消す

use super::*;

const P6: &str = "examples/projects/P6_states_focus_group.json";

/// 位置もロックした要素は、たたんだ行の Delete で消えず、理由が出る
#[test]
fn flow_lens_data_delete_locked() {
    let mut d = Drive::quiet(
        "delete locked",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    let ids = d.app().c.d.doc.view().ids();
    let mut v = d.app().c.d.doc.gui_view().clone();
    v.set_lock(&ids[0], true, true);
    d.h.state_mut().c.apply_doc_view(&[], v).unwrap();
    d.press_role("Blocks", egui::accesskit::Role::Button);
    let b = &d.app().c.d.sys.ld_blocks;
    let last = *b
        .iter()
        .find(|b| b.name == ids[0])
        .unwrap()
        .surfs
        .last()
        .unwrap();
    d.press(&format!("Surface {last} Thickness"));
    d.h.key_press(egui::Key::Delete);
    d.settle();
    let s = d.app().test_state();
    assert_eq!(d.app().c.d.doc.view().ids(), ids);
    assert!(s["status"].as_str().unwrap().contains("is locked"), "{s}");
}

/// 面 j の番号のセルの位置（同じ高さにある右のプロパティの表の同じ数と取り違えないよう、厚みのセルより左から探す）
fn face_number(d: &mut Drive, j: usize) -> egui::Pos2 {
    let t = d.find(&format!("Surface {j} Thickness"), None);
    let (y, right) = (t.center().y, t.left());
    let t = j.to_string();
    let n = by().predicate(move |n| n.value().as_deref() == Some(&t));
    let mut at = d.h.query_all(n).filter_map(|n| rect_of(&n));
    at.find(|r| r.y_range().contains(y) && r.right() < right)
        .unwrap_or_else(|| panic!("no number of surface {j}"))
        .center()
}

/// 面の番号の列をドラッグしてレンズの面を全部選び、Delete → 木で外すのと同じくレンズごと消え、Ctrl+Z 1 回で戻る。
/// 一部の面だけなら断り、どうすれば消せるかを出す。絞りの面だけも断る
#[test]
fn flow_lens_data_delete_whole_lens() {
    let mut d = Drive::quiet(
        "delete whole lens",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    let c0 = d.app().c.d.doc.mark_ref();
    let ids = d.app().c.d.doc.view().ids();
    let depth0 = d.app().c.undo_list(true).len();
    let faces = |d: &Drive, id: &str| {
        let b = &d.app().c.d.sys.ld_blocks;
        b.iter().find(|b| b.name == id).unwrap().surfs.clone()
    };
    let lens = faces(&d, &ids[0]);
    let (first, last) = (lens[0], lens[lens.len() - 1]);
    let refused = |d: &mut Drive, why: &str| {
        d.h.key_press(egui::Key::Delete);
        d.settle();
        let s = d.app().test_state();
        assert!(s["status"].as_str().unwrap().contains(why), "{s}");
        assert!(d.app().c.d.doc.is_at(&c0), "{s}");
    };
    // 1 面だけ
    d.press(&format!("Surface {first} Thickness"));
    refused(&mut d, "select all its surfaces");
    let stop = d.app().c.d.sys.ld_rows.iter().position(|r| r.stop).unwrap();
    d.press(&format!("Surface {stop} Thickness"));
    refused(&mut d, "The stop surface cannot be deleted");
    // Shift+クリックと同じ選び
    let to = face_number(&mut d, last);
    let from = face_number(&mut d, first);
    d.drag(from, to);
    let ld = &d.app().c.d.p.ld;
    assert_eq!(
        (ld.anchor(), ld.cur.map(|x| x.0)),
        (Some(first), Some(last)),
        "{:?}",
        d.labels()
    );
    d.h.key_press(egui::Key::Delete);
    d.settle();
    assert_eq!(d.app().c.d.doc.view().ids(), ids[1..]);
    // 後で別の頼みが断られても、消す前の選びには戻らない
    let ld = &mut d.h.state_mut().c.d.p.ld;
    let now = (ld.anchor(), ld.cur);
    ld.rows_refused();
    assert_eq!((ld.anchor(), ld.cur), now);
    assert_eq!(d.app().test_state()["status_error"], false);
    assert_eq!(d.app().c.undo_list(true).len(), depth0 + 1);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(d.app().c.d.doc.is_at(&c0), "{}", d.app().test_state());
}

/// 表の全部の面を選んで Delete
fn delete_all_faces(d: &mut Drive, press: &str) {
    d.press(press);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    d.h.run_steps(1);
    d.h.key_press(egui::Key::Delete);
    d.settle();
}

/// レンズが 1 個の系: 一部の面の削除を断った後、全部の面を選んで Delete → 表に面が残らず、前の誤りも消える。Ctrl+Z 1 回で
/// 表も戻り、Ctrl+Y でまた空になる
#[test]
fn flow_lens_data_delete_the_only_lens() {
    let mut d = Drive::quiet("delete only lens", open("examples/projects/P1_tilted.json"));
    let c0 = d.app().c.d.doc.mark_ref();
    let depth0 = d.app().c.undo_list(true).len();
    let n = d.app().c.d.sys.ld_rows.len();
    let empty = |d: &Drive| {
        let c = &d.app().c;
        assert!(c.d.doc.view().is_empty() && c.d.sys.ld_rows.is_empty());
        assert_eq!(d.app().test_state()["status_error"], false);
        assert!(d.shown("+ Add a surface"), "{:?}", d.labels());
    };
    let key = |d: &mut Drive, k| {
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, k);
        d.settle();
    };
    d.press("Surface 3 Thickness");
    d.h.key_press(egui::Key::Delete);
    d.settle();
    let s = d.app().test_state();
    assert!(s["status"].as_str().unwrap().contains("select all"), "{s}");
    delete_all_faces(&mut d, "Surface 3 Thickness");
    empty(&d);
    let s = d.app().test_state();
    assert!(s["status"].as_str().unwrap().contains("Removed"), "{s}");
    key(&mut d, egui::Key::Z);
    assert!(d.app().c.d.doc.is_at(&c0), "{}", d.app().test_state());
    assert_eq!(d.app().c.d.sys.ld_rows.len(), n);
    assert_eq!(d.app().c.undo_list(true).len(), depth0);
    key(&mut d, egui::Key::Y);
    empty(&d);
    key(&mut d, egui::Key::Z);
    assert!(d.app().c.d.doc.is_at(&c0), "{}", d.app().test_state());
    // 自動で組み直さない設定でも同じ
    d.h.state_mut().c.s.auto_build = false;
    delete_all_faces(&mut d, "Surface 3 Thickness");
    empty(&d);
    key(&mut d, egui::Key::Z);
    assert_eq!(d.app().c.d.sys.ld_rows.len(), n);
    // 空にした後の「新規」を戻しても、消す前まで戻れる
    d.h.state_mut().c.s.auto_build = true;
    delete_all_faces(&mut d, "Surface 3 Thickness");
    d.h.state_mut().c.new_system();
    d.settle();
    key(&mut d, egui::Key::Z);
    empty(&d);
    key(&mut d, egui::Key::Z);
    assert!(d.app().c.d.doc.is_at(&c0), "{}", d.app().test_state());
    assert_eq!(d.app().c.d.sys.ld_rows.len(), n);
}

/// 要素を全部消した後に面を足す → Ctrl+Z 2 回で消す前の文書、やり直す 2 回で足した面。続けて押しても、待つ間に変えても、
/// 自動で組み直さない設定でも同じ
#[test]
fn flow_undo_past_the_emptied_system() {
    use egui::Key::{Y, Z};
    for auto in [true, false] {
        let mut d = Drive::quiet("undo past empty", open("examples/projects/P1_tilted.json"));
        d.h.state_mut().c.s.auto_build = auto;
        let c0 = d.app().c.d.doc.mark_ref();
        let n = d.app().c.d.sys.ld_rows.len();
        let depth0 = d.app().c.undo_list(true).len();
        let steps = |d: &mut Drive, k, times: usize| {
            for _ in 0..times {
                d.h.key_press_modifiers(egui::Modifiers::COMMAND, k);
            }
            d.settle();
        };
        let at = |d: &Drive, m: &_, what: &str| {
            let s = d.app().test_state();
            assert!(d.app().c.d.doc.is_at(m), "auto {auto}, {what}: {s}");
            assert_eq!(d.app().c.d.pending_undo, None, "auto {auto}, {what}");
            assert_eq!(s["status_error"], false, "auto {auto}, {what}: {s}");
        };
        delete_all_faces(&mut d, "Surface 3 Thickness");
        let none = d.app().c.d.doc.mark_ref();
        d.press("+ Add a surface");
        d.settle();
        d.h.state_mut().c.build_doc();
        d.settle();
        let added = d.app().c.d.doc.mark_ref();
        assert_eq!(d.app().c.undo_list(true).len(), depth0 + 2);
        // 1 回ずつ
        steps(&mut d, Z, 1);
        at(&d, &none, "undo 1");
        assert!(d.app().c.d.sys.ld_rows.is_empty());
        steps(&mut d, Z, 1);
        at(&d, &c0, "undo 2");
        assert_eq!(d.app().c.d.sys.ld_rows.len(), n);
        assert_eq!(d.app().c.undo_list(true).len(), depth0);
        steps(&mut d, Y, 1);
        at(&d, &none, "redo 1");
        assert!(d.app().c.d.sys.ld_rows.is_empty());
        steps(&mut d, Y, 1);
        at(&d, &added, "redo 2");
        assert!(!d.app().c.d.sys.ld_rows.is_empty());
        // 続けて押す
        steps(&mut d, Z, 2);
        at(&d, &c0, "undo twice");
        assert_eq!(d.app().c.d.sys.ld_rows.len(), n);
        steps(&mut d, Y, 2);
        at(&d, &added, "redo twice");
        // 待つ間に名前を変えて、もう 1 回戻す: 変えた名前の段から戻る
        let c = &mut d.h.state_mut().c;
        c.undo(true, 1);
        c.d.doc.edit_truth(|p| p.name = "later".into());
        d.settle();
        assert_eq!(d.app().c.d.doc.name(), "later", "auto {auto}");
        assert!(d.app().c.d.doc.view().is_empty(), "auto {auto}");
        steps(&mut d, Z, 1);
        at(&d, &none, "undo the later edit");
        steps(&mut d, Z, 1);
        at(&d, &c0, "undo after the later edit");
        assert_eq!(d.app().c.d.sys.ld_rows.len(), n);
    }
}

/// BS の枝の中に BS がある系: 全部の面を選んで Delete → 枝の中身ごと消える。Ctrl+Z 1 回で戻る
#[test]
fn flow_lens_data_delete_nested_splitters() {
    for f in ["P20_mach_zehnder", "P21_dispersion_balance"] {
        let mut d = Drive::quiet(
            "delete splitters",
            open(&format!("examples/projects/{f}.json")),
        );
        let c0 = d.app().c.d.doc.mark_ref();
        delete_all_faces(&mut d, "Surface 1 Thickness");
        let ids = d.app().c.d.doc.view().ids();
        let s = d.app().test_state();
        assert_eq!(s["status_error"], false, "{f}: {s}");
        assert!(!ids.iter().any(|x| x.starts_with("BS")), "{f}: {ids:?}");
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
        assert!(d.app().c.d.doc.is_at(&c0), "{f}: {}", d.app().test_state());
    }
}

/// 状態の表: 行の全体を選んで（Shift+Space）Delete → その行が消え、どの状態でも基本の値。Ctrl+Z 1 回で戻る。セルの
/// Delete は中身だけで、行は残る
#[test]
fn flow_state_row_delete() {
    let mut d = Drive::new("delete a state row", open(P6));
    d.press_role("States", egui::accesskit::Role::Tab);
    let c0 = d.app().c.d.doc.mark_ref();
    let rows = |d: &Drive| -> usize {
        (1..)
            .take_while(|k| d.shown(&format!("Row {k} far")))
            .count()
    };
    let n = rows(&d);
    assert!(n > 1, "{:?}", d.labels());
    let states = |d: &Drive| serde_json::to_value(&d.app().c.d.doc.truth_ref().states).unwrap();
    let before = states(&d);
    d.press("Row 1 far");
    d.h.key_press(egui::Key::Delete);
    d.settle();
    assert_eq!(rows(&d), n, "a cell was deleted, not the row");
    assert_ne!(states(&d), before);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(d.app().c.d.doc.is_at(&c0), "{}", d.app().test_state());

    d.press("Row 1 far");
    d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Space);
    d.h.run_steps(1);
    d.h.key_press(egui::Key::Delete);
    d.settle();
    assert_eq!(rows(&d), n - 1, "{:?}", d.labels());
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(d.app().c.d.doc.is_at(&c0), "{}", d.app().test_state());
    assert_eq!((rows(&d), states(&d)), (n, before));
}

/// 番号の列の速いドラッグ: 押下か離したのが動きと同じフレームに届いても、押した行から離した行までを選ぶ（向きによらない）
#[test]
fn flow_fast_drag_on_the_numbers_keeps_both_ends() {
    let mut d = Drive::quiet(
        "fast drag",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for (a, b) in [(1, 4), (4, 1)] {
        let (p, q) = (face_number(&mut d, a), face_number(&mut d, b));
        let events = [
            button(p, true),
            egui::Event::PointerMoved(q),
            egui::Event::PointerMoved(q),
            button(q, false),
        ];
        for split in [[2, 1, 1], [1, 1, 2]] {
            d.h.hover_at(p);
            d.h.run_steps(1);
            let mut left = events.iter().cloned();
            for n in split {
                d.h.input_mut().events.extend(left.by_ref().take(n));
                d.h.step();
            }
            d.settle();
            let ld = &d.app().c.d.p.ld;
            let picked = (ld.anchor(), ld.cur.map(|x| x.0));
            assert_eq!(picked, (Some(a), Some(b)), "{split:?}");
        }
    }
    // 離したすぐ次のフレームに番号の列の外（見出しの行）を押して引いても、選んだ行は変わらない
    let (p, q, far) = (
        face_number(&mut d, 1),
        face_number(&mut d, 2),
        face_number(&mut d, 4),
    );
    let head = d.find("Columns", None).center();
    let frames = [
        vec![egui::Event::PointerMoved(p)],
        vec![button(p, true)],
        vec![egui::Event::PointerMoved(p + (q - p) * 0.7)],
        vec![egui::Event::PointerMoved(q)],
        vec![button(q, false)],
        vec![egui::Event::PointerMoved(head), button(head, true)],
        vec![egui::Event::PointerMoved(far)],
        vec![button(far, false)],
    ];
    for e in frames {
        d.h.input_mut().events.extend(e);
        d.h.step();
    }
    d.settle();
    let ld = &d.app().c.d.p.ld;
    let picked = (ld.anchor(), ld.cur.map(|x| x.0));
    assert_eq!(picked, (Some(1), Some(2)));
}
