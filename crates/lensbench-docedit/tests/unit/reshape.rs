//! `lensbench_docedit::reshape::reshape_doc`（要素の面にガラスを入れる・玉の中を空気にして要素を分け直す）と、
//! 平面を外す `doc_edit::remove_plane_ops` の試験。文書を作って当て、結果の文書と系を確かめる

use super::doc_look::{doc_of, elems, glass, kinds, picks, root, state_item, system};
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::{Block, ElemKind, SurfRow};
use lensbench_docedit::reshape::reshape_doc;
use lensbench_project::doc_ops::apply;
use lensbench_project::edit_ops::{BlockRef, Ref, SurfaceOp};
use lensbench_project::Project;
use serde_json::{json, Value};

/// 系の面の行（曲率・厚さ・ガラス）
fn rows(p: &Project) -> Vec<(f64, f64, String)> {
    system(p, &root(), &glass())
        .surfaces
        .iter()
        .map(|s| {
            let mat = match s.is_mirror() {
                true => "MIRROR".to_string(),
                false => s.mat.name(),
            };
            ((s.c * 1e9).round() / 1e9, s.t, mat)
        })
        .collect()
}

/// 面の並びの要素（面 radius・厚さ t の行）
fn surfaces(r: &[(f64, f64)]) -> Block {
    let mut k = Block::new(ElemKind::Surfaces);
    k.set_surf_rows(
        &r.iter()
            .map(|&(radius, t)| SurfRow {
                radius,
                t,
                ..SurfRow::default()
            })
            .collect::<Vec<_>>(),
    );
    k
}

/// 分け直した文書（分けられなければ落とす）
fn reshape(p: &Project, id: &str, rel: usize, glass: &str) -> Project {
    reshape_doc(p, id, rel, glass, false).unwrap().unwrap()
}

/// 物体面と像面を除いた厚さの和（像面の位置）
fn z(r: &[(f64, f64, String)]) -> f64 {
    r[1..r.len() - 1].iter().map(|x| x.1).sum::<f64>()
}

/// 平面 1 つの面の並びにガラスを入れると出口の平面が付いた玉になり、玉の中を空気にすると面の並びに戻る
#[test]
fn plane_then_glass_then_air() {
    let p = doc_of(&[("S1", &surfaces(&[(30.0, 0.0)]), "", 20.0)], json!([]));
    let before = rows(&p);
    let q = reshape(&p, "S1", 0, "N-BK7");
    assert_eq!(kinds(&q), [ElemKind::Lens]);
    // 面が 1 つ増え（出口の平面）、後の空気がガラスになる。像面の位置は同じ
    let after = rows(&q);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(z(&after), z(&before));
    assert!(after.iter().any(|x| x.2 == "N-BK7"));
    // 分けた玉は玉のブロックの面を持つ（前の面の後がガラス）
    let e = elems(&q);
    assert_eq!(e[0].pick.lens_rows()[0].glass, "N-BK7");
    // 外すと 2 面の面の並びに
    let q = reshape(&q, &e[0].id, 0, "");
    assert_eq!(kinds(&q), [ElemKind::Surfaces]);
    assert_eq!(picks(&q)[0].surf_count(), 2);
    assert!(rows(&q).iter().all(|x| x.2.is_empty()));
    assert_eq!(z(&rows(&q)), z(&before));
}

/// 面の並びの面に MIRROR を入れると、その面だけが鏡になり、前後の面は面の並びのまま（後の間隔は光の進む向きなので、系の
/// 上では符号が変わる）。空気にすると元の並びの系に戻る
#[test]
fn plane_then_mirror_then_air() {
    let p = doc_of(
        &[(
            "S1",
            &surfaces(&[(30.0, 4.0), (-50.0, 6.0), (0.0, 0.0)]),
            "",
            20.0,
        )],
        json!([]),
    );
    let before = rows(&p);
    let q = reshape(&p, "S1", 1, "mirror");
    assert_eq!(
        kinds(&q),
        [ElemKind::Surfaces, ElemKind::Mirror, ElemKind::Surfaces]
    );
    let after = rows(&q);
    assert_eq!(after.len(), before.len());
    assert_eq!(after[3].2, "MIRROR");
    assert_eq!(after[3].0, before[3].0);
    assert_eq!(
        after.iter().map(|x| x.1).collect::<Vec<_>>()[2..],
        [4.0, -6.0, -20.0, 0.0]
    );
    let back = reshape(&q, &elems(&q)[1].id, 0, "");
    assert_eq!(kinds(&back), [ElemKind::Surfaces; 3]);
    assert_eq!(rows(&back), before);

    // 最後の 1 面だけの並び
    let p = doc_of(&[("S1", &surfaces(&[(0.0, 0.0)]), "", 0.0)], json!([]));
    let q = reshape(&p, "S1", 0, "MIRROR");
    assert_eq!(kinds(&q), [ElemKind::Mirror]);
    assert_eq!(rows(&reshape(&q, "S1", 0, "")), rows(&p));

    // 絞りの面・ソルブの付いた面: ミラーにして空気に戻すと、絞りもソルブも残る
    let mut v = serde_json::to_value(&p).unwrap();
    let blocks = v["blocks"].as_array_mut().unwrap();
    blocks.retain(|b| b["type"] != "stop");
    let s1 = blocks.iter_mut().find(|b| b["id"] == "S1").unwrap();
    s1["stop"] = json!(0);
    s1["surface_ops"] = json!([{"op": "add_solve", "surface": 0, "kind": "marginal_height",
        "value": 0.0, "param": 0.0}]);
    let p: Project = serde_json::from_value(v).unwrap();
    let q = reshape(&p, "S1", 0, "MIRROR");
    assert_eq!(kinds(&q), [ElemKind::Mirror]);
    assert_eq!(reshape(&q, "S1", 0, "").blocks, p.blocks);

    // 折り曲げた鏡は空気にしない
    let fold = doc_of(
        &[("M1", &Block::new(ElemKind::Mirror), "", 20.0)],
        json!([]),
    );
    assert!(reshape_doc(&fold, "M1", 0, "", false).unwrap().is_err());
}

/// 要素の間の平面を外すと、間隔は前の要素の後の空気に足され、像面の位置は変わらない
#[test]
fn remove_plane_keeps_spacing() {
    let plane = surfaces(&[(0.0, 0.0)]);
    let p = doc_of(
        &[
            ("S1", &surfaces(&[(0.0, 3.0)]), "", 7.0),
            ("S2", &plane, "", 0.0),
            ("S3", &plane, "", 5.0),
        ],
        json!([]),
    );
    let at = |p: &Project| rows(p).iter().map(|x| x.1).sum::<f64>();
    let before = at(&p);
    let remove = |p: &Project, id: &str| {
        let ops = lensbench_docedit::doc_edit::remove_plane_ops(p, id)
            .unwrap()
            .unwrap();
        apply(p, &ops).unwrap()
    };
    let q = remove(&p, "S2");
    assert_eq!(elems(&q).len(), 2);
    assert_eq!(at(&q), before);
    let q = remove(&q, "S1");
    assert_eq!(at(&q), before);
}

/// 状態ごとの後の空気も足す（前の要素 20・状態 s1 で 10、平面 5・s1 で 7 → s1 で 17）
#[test]
fn remove_plane_keeps_state_spacing() {
    let plane = surfaces(&[(0.0, 0.0)]);
    let p = doc_of(
        &[
            ("S1", &plane, "a0", 20.0),
            ("S2", &plane, "a1", 5.0),
            ("S3", &plane, "", 0.0),
        ],
        json!([{ "name": "s1", "set": { "a0": { "t": 10 }, "a1": { "t": 7 } } }]),
    );
    let ops = lensbench_docedit::doc_edit::remove_plane_ops(&p, "S2")
        .unwrap()
        .unwrap();
    let q = apply(&p, &ops).unwrap();
    assert_eq!(elems(&q)[0].air_t, 25.0);
    assert_eq!(
        state_item(&q, "s1", "a0", "t").and_then(Value::as_f64),
        Some(17.0)
    );
    // 先頭の面の並びの状態ごとの間隔は、前の絞りからの間隔に持てないので断る
    assert!(matches!(
        lensbench_docedit::doc_edit::remove_plane_ops(&q, "S1"),
        Some(Err(_))
    ));
}

/// 反転の印が残った面の並びにガラスを入れても、面の順と曲率は変わらない。機構部品が置かれた要素は分けない
#[test]
fn reversed_flag_and_mechanics() {
    let mut k = surfaces(&[(40.0, 4.0), (-60.0, 0.0)]);
    k.set_reversed(true);
    let p = doc_of(&[("S1", &k, "", 30.0)], json!([]));
    let q = reshape(&p, "S1", 0, "N-BK7");
    assert!(!picks(&q)[0].reversed());
    let r: Vec<f64> = rows(&q).iter().map(|x| x.0).collect();
    assert!(r.contains(&(1.0 / 40.0)), "{r:?}");
    let mut d = p.clone();
    let mut m = lensbench_docedit::elem::mech::new_mech("M", "", "items.json", "TUBE");
    lensbench_docedit::elem::MechExt::set_on(&mut m, "S1", 0);
    d.mechanics.push(m);
    assert!(matches!(
        reshape_doc(&d, "S1", 0, "N-BK7", false),
        Some(Err(_))
    ));
}

/// 面の並びの中の面にガラスを入れると、前後の面の並びと玉に分かれ、空気の間隔は変わらない
#[test]
fn glass_in_the_middle_splits_three() {
    let k = surfaces(&[(0.0, 5.0), (40.0, 4.0), (-40.0, 6.0), (0.0, 0.0)]);
    let p = doc_of(&[("S1", &k, "", 30.0)], json!([]));
    let before = rows(&p);
    let q = reshape(&p, "S1", 1, "N-BK7");
    assert_eq!(
        kinds(&q),
        [ElemKind::Surfaces, ElemKind::Lens, ElemKind::Surfaces]
    );
    let after = rows(&q);
    assert_eq!(after.len(), before.len());
    for (a, b) in after.iter().zip(&before) {
        assert_eq!((a.0, a.1), (b.0, b.1));
    }
    assert_eq!(after[3].2, "N-BK7");
    // 玉の中を空気にすると、元の分け方に近い形（面の並び 4 つ分の面）に戻る
    let q = reshape(&q, &elems(&q)[1].id, 0, "");
    assert!(kinds(&q).iter().all(|k| *k == ElemKind::Surfaces));
    let back = rows(&q);
    for (a, b) in back.iter().zip(&before) {
        assert_eq!((a.0, a.1, &a.2), (b.0, b.1, &b.2));
    }
}

/// 貼り合わせの玉の間を空気にすると 2 つの玉に分かれる。ソルブは分けた先の面へ移る
#[test]
fn cemented_splits_into_two_lenses() {
    let mut k = Block::new(ElemKind::Lens);
    k.set_lens_rows(&[
        SurfRow {
            radius: 50.0,
            t: 4.0,
            glass: "N-BK7".into(),
            ..SurfRow::default()
        },
        SurfRow {
            radius: -30.0,
            t: 2.0,
            glass: "N-SF5".into(),
            ..SurfRow::default()
        },
        SurfRow {
            radius: -80.0,
            ..SurfRow::default()
        },
    ]);
    k.ops_mut()
        .unwrap()
        .push(SurfaceOp::AddSolve(lensbench_project::edit_ops::SolveOp {
            surface: BlockRef::Sys(Ref::Index(2)),
            other: None,
            kind: Some("marginal_height".into()),
            value: None,
            param: None,
            macro_ref: None,
        }));
    let p = doc_of(&[("L1", &k, "", 40.0)], json!([]));
    let q = reshape(&p, "L1", 1, "");
    assert_eq!(kinds(&q), [ElemKind::Lens, ElemKind::Surfaces]);
    let e = elems(&q);
    assert_eq!(e[0].air_t, 2.0);
    // 2 枚目は面 1 つ（ガラスの無い出口）なので面の並び。ソルブは面 2 → 2 つ目の面 0
    assert!(
        matches!(&e[1].pick.ops()[0], SurfaceOp::AddSolve(o) if o.surface == BlockRef::Sys(Ref::Index(0)))
    );
}

/// ほかの要素から面を指されている要素は分けない
#[test]
fn referred_elements_are_not_split() {
    let mut q = Block::new(ElemKind::Surfaces);
    q.ops_mut().unwrap().push(SurfaceOp::AddPickup(
        lensbench_project::edit_ops::PickupOp {
            dst: BlockRef::Sys(Ref::Index(0)),
            src: BlockRef::Block(lensbench_project::edit_ops::BlockFace {
                block: "S".into(),
                surface: 0,
                coordbrk: false,
                back: false,
                pass: 0,
            }),
            what: "c".into(),
            scale: None,
            offset: None,
            from: None,
        },
    ));
    let p = doc_of(
        &[("S", &surfaces(&[(0.0, 0.0)]), "", 5.0), ("Q", &q, "", 0.0)],
        json!([]),
    );
    assert!(matches!(
        reshape_doc(&p, "S", 0, "N-BK7", false),
        Some(Err(_))
    ));
}

/// 視野の条件（`fields.solve`）が面を指している要素も分けない
#[test]
fn elements_named_by_the_field_solve_are_not_split() {
    let mut p = doc_of(&[("S", &surfaces(&[(0.0, 0.0)]), "", 5.0)], json!([]));
    p.fields.solve = Some(lensbench_project::FieldSolveSpec::Position {
        surface: lensbench_project::SurfAt::Block(lensbench_project::edit_ops::BlockFace {
            block: "S".into(),
            surface: 0,
            coordbrk: false,
            back: false,
            pass: 0,
        }),
    });
    let r = reshape_doc(&p, "S", 0, "N-BK7", false);
    assert!(matches!(r, Some(Err(_))), "{r:?}");
}
