//! 文書の行の写し（[`crate::doc_view::ViewCache`]）が、同じ画面の中の書き換えの後に古い値を返さない

use super::*;

/// 面に絞りを付けて前の絞りが消えると（要素の数は同じ）、面の番号が 1 つずれ、面の表で選んでいる面も合わせてずれる
#[test]
fn set_stop_keeps_selected_surface() {
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P8_catalog_two.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    assert!(h.state().c.d.doc.combo().lead_stop());
    assert!(h.state().c.d.doc.view().lead_stop);
    h.state_mut().c.d.p.ld.cur = Some((4, lens_data::Col::T));
    let _ = h.state_mut().update(Msg::LensData(lens_data::Act::Ops(vec![
        json!({ "op": "set_stop", "surface": 3 }),
    ])));
    assert!(!h.state().c.d.doc.combo().lead_stop());
    // 同じ画面の中でも、行の写しは前の絞りが消えたのを見る
    assert!(!h.state().c.d.doc.view().lead_stop);
    assert_eq!(h.state().c.d.p.ld.cur, Some((3, lens_data::Col::T)));
}

/// id の無い要素がある例題を開いた直後は、保存していない変更が無い（文書に固めた id と保存の写しが同じ）
#[test]
fn opened_examples_are_not_dirty() {
    let _g = serial();
    let r = root();
    for f in ["P3_fold", "P9_catalog_three", "P17_zoom_three_groups"] {
        let mut h = harness_quiet(Args {
            open: Some(r.join(format!("examples/projects/{f}.json"))),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        assert!(!h.state().c.d.dirty(), "{f}");
    }
}
