//! 面の材料の MIRROR と、系を組めない値を打った後の表

use super::*;
use crate::lens_data::{Act, Col};

const P5: &str = "examples/projects/P5_triplet_blocks.json";

impl Drive {
    fn act(&mut self, a: Act) {
        self.h.state_mut().c.on_ld(a);
        self.settle();
        self.settle_rest();
    }

    fn material(&mut self, j: usize, m: &str) {
        self.act(Act::Edit {
            j,
            col: Col::Material,
            value: json!(m),
        });
    }

    /// 像面の前の行
    fn last(&self) -> usize {
        self.app().c.d.sys.ld_rows.len() - 2
    }

    fn status(&self) -> String {
        self.app().c.d.status.text.clone()
    }
}

/// 像面の前に平面を足して材料に MIRROR と打つ → その面がミラーになり、系が組める。空気に戻せて、ミラーのまま消せる
#[test]
fn flow_lens_data_mirror_on_the_last_surface() {
    let mut d = Drive::quiet("mirror on the last surface", open(P5));
    let (ids, j) = (d.ids(), d.last() + 1);
    let add = json!({"op": "insert_surface", "at": j, "after": true});
    d.act(Act::Ops(vec![add]));
    let plane = d.app().c.d.doc.mark_ref();
    let id = d.ids().last().unwrap().clone();
    d.material(j, "MIRROR");
    assert_eq!(d.block_of(&id)["type"], "mirror", "{}", d.status());
    assert_eq!(d.app().c.d.sys.ld_rows[j].material, "MIRROR");
    // もうミラーの面に同じ値: 変わらない
    let mirror = d.app().c.d.doc.mark_ref();
    d.material(j, "MIRROR");
    assert!(d.app().c.d.doc.is_at(&mirror), "{}", d.status());
    d.material(j, "");
    assert_eq!(
        d.app().c.d.doc.truth_ref(),
        &*plane.project,
        "{}",
        d.status()
    );
    d.material(j, "MIRROR");
    d.act(Act::Ops(vec![
        json!({"op": "delete_surfaces", "surfaces": [j]}),
    ]));
    assert_eq!(d.ids(), ids, "{}", d.status());
}

/// 組めない材料（読めても引けないガラス）を打つと、打つ前へ戻って理由が出る。続けて表を変えられる
#[test]
fn flow_lens_data_unbuildable_value_is_taken_back() {
    let mut d = Drive::quiet("unbuildable value", open(P5));
    d.settle_rest();
    let was = d.app().c.d.doc.mark_ref();
    let j = d.app().c.d.sys.ld_rows.iter().position(|r| r.stop).unwrap() + 1;
    d.material(j, "NO-SUCH-GLASS");
    assert!(d.app().c.d.doc.is_at(&was), "{}", d.status());
    let s = d.status();
    assert!(
        s.contains("NO-SUCH-GLASS") && s.contains("taken back"),
        "{s}"
    );
    assert!(d.app().c.d.missing_glass.is_none());
    assert!(d.app().c.rows_current());
    d.act(Act::Edit {
        j,
        col: Col::R,
        value: json!(33.0),
    });
    assert!(!d.app().c.d.doc.is_at(&was));
    assert_eq!(d.app().c.d.sys.ld_rows[j].r, 33.0, "{}", d.status());
}

/// 組めない変更が表の外から来たら残し、表の操作は組めない理由と抜け方を出して断る。Ctrl+Z で戻れる
#[test]
fn flow_lens_data_says_why_it_is_held() {
    let mut d = Drive::quiet("held table", open(P5));
    d.settle_rest();
    let was = d.app().c.d.doc.mark_ref();
    let op = json!([{"op": "set_block", "block": "Z1", "fields": {"source": {"surfaces": [
        {"radius": 20.0, "t": 3.0, "medium": "NO-SUCH-GLASS"}, {"radius": -20.0}]}}}]);
    let ops: Vec<lensbench_project::doc_ops::DocOp> = serde_json::from_value(op).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle();
    d.settle_rest();
    assert!(!d.app().c.d.doc.is_at(&was));
    d.act(Act::Edit {
        j: 1,
        col: Col::R,
        value: json!(33.0),
    });
    let s = d.status();
    assert!(s.contains("Ctrl+Z") && s.contains("NO-SUCH-GLASS"), "{s}");
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    d.settle_rest();
    assert!(d.app().c.d.doc.is_at(&was) && d.app().c.rows_current());
}

/// 表に行を足して（Insert・Alt+Insert）、増えた行の材料に打つ → 普通のガラスは玉に、MIRROR はミラーになり、ほかの面は
/// 同じ形のまま（ミラーの後は、表の曲率の符号が反対になる）。最初の玉の前・玉の間・像面の前で
#[test]
fn flow_lens_data_material_on_an_inserted_row() {
    let mut d = Drive::quiet("material on an inserted row", open(P5));
    d.settle_rest();
    let base = d.app().c.d.doc.mark_ref();
    let faces = |d: &Drive| -> Vec<(f64, String)> {
        let rows = d.app().c.d.sys.ld_rows.iter();
        rows.map(|r| (1.0 / r.r, r.material.clone())).collect()
    };
    let was = faces(&d);
    let image = was.len() - 1;
    let alt = egui::Modifiers::ALT;
    // 押す行・キー・足した面の行
    for (at, keys, j) in [
        (1, egui::Modifiers::NONE, 1),
        (2, alt, 3),
        (image, egui::Modifiers::NONE, image),
    ] {
        // ガラスは出口の平面も足す
        for (m, more) in [("N-BK7", 1), ("MIRROR", 0)] {
            let cell = format!("Surface {at} Thickness");
            d.press_where("a thickness cell", move |l| l == cell);
            d.h.key_press_modifiers(keys, egui::Key::Insert);
            d.settle();
            d.settle_rest();
            let what = format!("{m} at {j}: {}", d.status());
            assert_eq!(faces(&d).len(), was.len() + 1, "{what}");
            // 今のセルは足した行の厚み。右隣が材料
            d.h.key_press(egui::Key::ArrowRight);
            d.h.run_steps(1);
            d.h.event(egui::Event::Text(m.into()));
            d.h.run_steps(2);
            d.h.key_press(egui::Key::Enter);
            d.settle();
            d.settle_rest();
            let what = format!("{m} at {j}: {}", d.status());
            let mut now = faces(&d);
            assert_eq!(now.len(), was.len() + 1 + more, "{what}");
            assert_eq!(now[j].1, m, "{what}");
            now.drain(j..=j + more);
            if m == "MIRROR" {
                now[j..].iter_mut().for_each(|x| x.0 = -x.0);
            }
            assert_eq!(now, was, "{what}");
            d.h.state_mut().c.back_to_doc(base.clone()).unwrap();
            d.settle();
            d.settle_rest();
        }
    }
}

/// 絞りの面をミラーにして空気に戻しても、絞りのまま。表で絞りの面を消すと（組む前の検査で止まる）、消す前へ戻って理由が
/// 出て、続けて表を変えられる
#[test]
fn flow_lens_data_stop_surface_as_a_mirror() {
    let mut d = Drive::quiet("stop surface", open("tests/refs/A0/system.zmx"));
    d.settle_rest();
    let was = d.app().c.d.doc.mark_ref();
    let j = d.app().c.d.sys.ld_rows.iter().position(|r| r.stop).unwrap();
    d.material(j, "MIRROR");
    let r = &d.app().c.d.sys.ld_rows[j];
    assert!(r.stop && r.material == "MIRROR", "{}", d.status());
    d.material(j, "");
    assert_eq!(d.app().c.d.doc.truth_ref(), &*was.project, "{}", d.status());
    d.act(Act::Ops(vec![
        json!({"op": "delete_surfaces", "surfaces": [j]}),
    ]));
    assert_eq!(d.app().c.d.doc.truth_ref(), &*was.project);
    assert!(d.status().contains("taken back"), "{}", d.status());
    d.act(Act::Edit {
        j: 1,
        col: Col::R,
        value: json!(33.0),
    });
    assert_eq!(d.app().c.d.sys.ld_rows[1].r, 33.0, "{}", d.status());
}

/// 組む前に続けて変えたうちの 1 つを組めなければ、まとめて戻り、そのことが分かる文が出る
#[test]
fn flow_lens_data_says_that_several_changes_went_back() {
    let mut d = Drive::quiet("several changes", open(P5));
    d.settle_rest();
    let was = d.app().c.d.doc.mark_ref();
    let j = d.app().c.d.sys.ld_rows.iter().position(|r| r.stop).unwrap() + 1;
    for (j, col, value) in [
        (1, Col::R, json!(33.0)),
        (j, Col::Material, json!("NO-SUCH-GLASS")),
    ] {
        d.h.state_mut().c.on_ld(Act::Edit { j, col, value });
    }
    d.settle();
    d.settle_rest();
    assert!(d.app().c.d.doc.is_at(&was), "{}", d.status());
    let s = d.status();
    assert!(s.contains("changes in the table"), "{s}");
}
