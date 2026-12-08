//! `lensbench_combo::combo_split::reversed` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_combo::combo_split::reversed::*;
use serde_json::json;

/// 裏返した面: 面の順と半径の符号が逆、厚さ・ガラスは間の順が逆
#[test]
fn faces_reverse_with_gaps_in_between() {
    let a = vec![
        json!({ "radius": 50.0, "t": 4.0, "medium": "N-BK7", "semi": 8.0 }),
        json!({ "radius": -30.0, "t": 2.0, "medium": "F2", "semi": 8.0 }),
        json!({ "radius": -100.0, "semi": 7.0 }),
    ];
    let r = reversed_faces(&a).unwrap();
    assert_eq!(
        r,
        vec![
            json!({ "radius": 100.0, "t": 2.0, "medium": "F2", "semi": 7.0 }),
            json!({ "radius": 30.0, "t": 4.0, "medium": "N-BK7", "semi": 8.0 }),
            json!({ "radius": -50.0, "semi": 8.0 }),
        ]
    );
    assert_eq!(reversed_faces(&r).unwrap(), a);
    // 非球面の係数は裏返すと符号が変わるので確かめない
    let mut b = a.clone();
    b[0]["asph"] = json!([0.0, 1e-5]);
    assert!(reversed_faces(&b).is_none());
}

/// 後の玉が前の玉を裏返した処方なら前の玉の処方の reversed に、対称な玉（裏返しても同じ）は替えない
#[test]
fn a_later_reversed_lens_takes_the_earlier_prescription() {
    let l1 = json!([{ "radius": 50.0, "t": 4.0, "medium": "N-BK7" }, { "radius": -100.0 }]);
    let l2 = json!([{ "radius": 100.0, "t": 4.0, "medium": "N-BK7" }, { "radius": -50.0 }]);
    let sym = json!([{ "radius": 40.0, "t": 3.0, "medium": "F2" }, { "radius": -40.0 }]);
    let mut blocks = vec![
        json!({ "type": "lens", "id": "L1", "source": { "surfaces": l1 } }),
        json!({ "type": "air", "t": 10.0 }),
        json!({ "type": "lens", "id": "L2", "source": { "surfaces": l2 } }),
        json!({ "type": "lens", "id": "L3", "source": { "surfaces": sym } }),
        json!({ "type": "lens", "id": "L4", "source": { "surfaces": sym } }),
    ];
    assert!(merge_reversed(&mut blocks));
    assert_eq!(blocks[2]["source"]["surfaces"], l1);
    assert_eq!(blocks[2]["reversed"], true);
    assert!(blocks[3].get("reversed").is_none());
    assert!(blocks[4].get("reversed").is_none());
    // 面の操作のある玉は替えない
    let mut b2 = vec![
        json!({ "type": "lens", "id": "L1", "source": { "surfaces": l1 } }),
        json!({ "type": "lens", "id": "L2", "source": { "surfaces": l2 }, "surface_ops": [] }),
    ];
    assert!(!merge_reversed(&mut b2));
}

/// 同じ処方の玉を裏返して置いた .zmx は、後の玉が前の玉の処方の裏返し（Reverse）の要素に分かれる
#[test]
fn a_zmx_with_a_flipped_copy_opens_as_the_same_lens_reversed() {
    use lensbench_combo::combo::{Combo, ElemKind};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tmp = std::env::temp_dir().join(format!("lb_gui_rev_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let f = tmp.join("relay.zmx");
    std::fs::write(
        &f,
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 50\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n  DIAM 5 0 0 0 1 \"\"\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 4\n  GLAS N-BK7 0 0 1.5168 64.17 0 0 0 0 0\n  DIAM 8 0 0 0 1 \"\"\n\
SURF 3\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 20\n  DIAM 7 0 0 0 1 \"\"\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.01\n  DISZ 4\n  GLAS N-BK7 0 0 1.5168 64.17 0 0 0 0 0\n  DIAM 7 0 0 0 1 \"\"\n\
SURF 5\n  TYPE STANDARD\n  CURV -0.02\n  DISZ 40\n  DIAM 8 0 0 0 1 \"\"\n\
SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
    )
    .unwrap();
    let r = Combo::from_zmx(&f, &[root.join("tests/glass")], &[]);
    std::fs::remove_dir_all(&tmp).ok();
    let c = r.unwrap();
    let lenses: Vec<_> = c
        .elems()
        .iter()
        .filter(|p| p.kind() == ElemKind::Lens)
        .collect();
    assert_eq!(
        lenses.len(),
        2,
        "{:?}",
        c.elems().iter().map(|p| p.kind()).collect::<Vec<_>>()
    );
    assert!(!lenses[0].reversed());
    assert!(lenses[1].reversed());
    assert_eq!(lenses[0].lens_rows(), lenses[1].lens_rows());
    assert_eq!(
        (lenses[0].data().is_some(), lenses[0].drawn_semi()),
        (lenses[1].data().is_some(), lenses[1].drawn_semi())
    );
}
