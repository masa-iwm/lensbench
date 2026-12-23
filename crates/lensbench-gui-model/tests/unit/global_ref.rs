//! `lensbench_gui_model::global_ref` の試験

use lensbench_gui_model::global_ref::{choices, text};
use lensbench_gui_model::state_table::SysFaces;
use lensbench_project::SurfAt;

/// 一覧は面 1・物体面（有限のときだけ）・要素の面（系の番号の順）・像面。一覧に出さない指し方も字にする
#[test]
fn lists_the_surfaces_in_order() {
    let mut f = SysFaces::default();
    f.faces.insert(("L2".into(), 0), 4);
    f.faces.insert(("L1".into(), 1), 3);
    f.faces.insert(("L1".into(), 0), 2);
    let names = |finite| -> Vec<String> { choices(&f, finite).into_iter().map(|c| c.1).collect() };
    let faces = [
        "L1 surface 1 (S2)",
        "L1 surface 2 (S3)",
        "L2 surface 1 (S4)",
    ];
    assert_eq!(
        names(true),
        [&["Surface 1 (default)", "Object"][..], &faces, &["Image"]].concat()
    );
    assert_eq!(
        names(false),
        [&["Surface 1 (default)"][..], &faces, &["Image"]].concat()
    );
    for (at, _) in choices(&f, true) {
        if let Some(at) = at {
            assert_eq!(SurfAt::parse(&at.text()).as_ref(), Ok(&at));
        }
    }
    let cb = SurfAt::parse("M1:cb0").unwrap();
    assert_eq!(text(Some(&cb)), "M1:cb0");
}
