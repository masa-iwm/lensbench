//! 文書の行の写し（[`crate::combo_doc::ComboDoc::view`]）が、同じ画面の中の書き換えの後に古い値を返さない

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
    assert!(h.state().c.d.doc.view().lead_stop);
    assert!(h.state().c.d.doc.view().lead_stop);
    h.state_mut().c.select_row(4);
    settle(&mut h);
    h.state_mut().c.d.p.ld.cur = Some((4, lens_data::Col::T));
    let _ = h.state_mut().update(Msg::LensData(lens_data::Act::Ops(vec![
        json!({ "op": "set_stop", "surface": 3 }),
    ])));
    assert!(!h.state().c.d.doc.view().lead_stop);
    // 同じ画面の中でも、行の写しは前の絞りが消えたのを見る
    assert!(!h.state().c.d.doc.view().lead_stop);
    // 選んだ面は要素の中の何枚目かで持つので、面の番号が 1 つ前へずれても同じ面（表へは描くときに写す）
    h.run();
    assert_eq!(h.state().c.d.p.ld.cur, Some((3, lens_data::Col::T)));
}

/// 前の絞りが消えても、選んでいた物体の面（面 0）は物体のまま。絞りの行を選んでいたら外れる
#[test]
fn set_stop_keeps_the_object_and_drops_the_lead_row() {
    let _g = serial();
    let r = root();
    for (row, want) in [(0, Some(0)), (1, None)] {
        let mut h = harness(Args {
            open: Some(r.join("examples/projects/P8_catalog_two.json")),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        assert!(h.state().c.d.doc.view().lead_stop);
        h.state_mut().c.select_row(row);
        settle(&mut h);
        let _ = h.state_mut().update(Msg::LensData(lens_data::Act::Ops(vec![
            json!({ "op": "set_stop", "surface": 3 }),
        ])));
        assert!(!h.state().c.d.doc.view().lead_stop);
        h.run();
        assert_eq!(h.state().c.d.p.ld.cur.map(|c| c.0), want, "row {row}");
    }
}

/// 例題を開いた直後は、保存していない変更が無い（文書に固めた id と保存の写しが同じ。自動で決まる設定も数えない）
#[test]
fn opened_examples_are_not_dirty() {
    let _g = serial();
    let r = root();
    let of = |p: std::io::Result<std::fs::DirEntry>| {
        let p = p.unwrap().path();
        (p.extension()? == "json").then(|| p.file_stem().unwrap().to_string_lossy().into_owned())
    };
    let all = std::fs::read_dir(r.join("examples/projects")).unwrap();
    let all: Vec<String> = all.filter_map(of).collect();
    assert!(all.len() > 10);
    for f in all {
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
