//! `lensbench_docedit::trail` の試験: 名前を付け替える前後・元に戻した後の文書の間で、同じ物の名前を引く

use lensbench_docedit::doc::Doc;
use lensbench_docedit::doc_open;
use lensbench_docedit::elem_doc::rename_ops;
use lensbench_docedit::trail::follow;
use serde_json::json;

fn doc() -> Doc {
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 50.0, "t": 3.0, "medium": "N-BK7", "semi": 10.0}, {"radius": 80.0, "semi": 10.0}]}})
    };
    let v = json!({
        "format": "lensbench-project", "format_version": 2, "wavelengths": [{"um": 0.5876}],
        "aperture": {"type": "epd", "value": 4.0},
        "blocks": [lens("K"), {"type": "air", "t": 5.0}, lens("L"), {"type": "air", "t": 5.0}],
    });
    Doc::new(
        doc_open::open(&v, "/".as_ref()).unwrap(),
        &Default::default(),
    )
    .unwrap()
}

fn rename(d: &Doc, a: &str, b: &str) -> Doc {
    d.apply(&rename_ops(&d.project, a, b).unwrap()).unwrap()
}

/// 文書 a の名前 id の、文書 b での名前
fn name(a: &Doc, b: &Doc, id: &str) -> String {
    let mut id = id.to_owned();
    follow(&a.trail.to(&b.trail), &mut id);
    id
}

#[test]
fn a_name_is_followed_across_renames_and_undo() {
    let d0 = doc();
    let d1 = rename(&d0, "K", "X");
    let d2 = rename(&d1, "L", "K");
    assert_eq!([name(&d0, &d2, "K"), name(&d0, &d2, "L")], ["X", "K"]);
    assert_eq!([name(&d2, &d0, "X"), name(&d2, &d0, "K")], ["K", "L"]);
    // 取り込みの中の要素は、外の名前だけが替わる。頭の字が同じだけの名前は替わらない
    assert_eq!(name(&d0, &d2, "K/L2"), "X/L2");
    assert_eq!(name(&d0, &d2, "K2"), "K2");
    // d1 に戻してから別の名前にした文書とも引ける
    let other = rename(&d1, "L", "Y");
    assert_eq!([name(&d2, &other, "K"), name(&d2, &other, "X")], ["Y", "X"]);
    // 名前のほかの操作は跡に残らず、戻した文書は元と同じ
    let back = d2.renamed(&d2.trail.to(&d0.trail)).unwrap();
    assert_eq!(back, d0);
    // 無くなった物の分は飛ばす
    let ops = [lensbench_project::doc_ops::DocOp::RemoveBlock {
        block: "X".into(),
        air: false,
    }];
    let less = d2.apply(&ops).unwrap();
    let old = less.renamed(&less.trail.to(&d0.trail)).unwrap();
    let ids: Vec<&str> = old.project.blocks.iter().map(|b| b.id()).collect();
    assert!(ids.contains(&"L") && !ids.contains(&"K"), "{ids:?}");
}
