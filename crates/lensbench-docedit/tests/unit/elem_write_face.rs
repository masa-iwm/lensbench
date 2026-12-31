//! `lensbench_docedit::elem::write_face`（要素の欄 `Block` の面の値の書き込み）の試験

use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::*;
use lensbench_project::edit_ops::{BlockRef, SurfaceOp};
use serde_json::{json, Value};

use lensbench_docedit::elem::write_face::*;

fn lens() -> Block {
    let mut p = Block::new(ElemKind::Lens);
    p.set_custom(&CustomLens {
        r1: 50.0,
        r2: -50.0,
        t: 5.0,
        glass: "N-BK7".into(),
        semi: 10.0,
        semi_auto: false,
    });
    p
}

/// 自作の玉の R・厚さ・ガラスは欄に書き、上書きは残さない。コーニックは面の表にする
#[test]
fn custom_lens_takes_values() {
    let mut p = lens();
    p.set_edit(0, "r", json!(70.0));
    p.write_face(0, "r", json!(60.0)).unwrap();
    p.write_face(0, "t", json!(4.0)).unwrap();
    p.write_face(0, "material", json!("F2")).unwrap();
    assert_eq!(
        (p.custom().r1, p.custom().t, p.custom().glass.as_str()),
        (60.0, 4.0, "F2")
    );
    assert!(p.edits().is_empty() && p.lens_simple());
    // 平面
    p.write_face(1, "r", json!({ "$f": "inf" })).unwrap();
    assert_eq!(p.custom().r2, 0.0);
    p.write_face(1, "k", json!(-1.0)).unwrap();
    let r = p.lens_rows();
    assert_eq!(r.len(), 2);
    assert_eq!((r[0].radius, r[1].conic), (60.0, -1.0));
    // 玉の中を空気にするのは上書き
    p.write_face(0, "material", json!("")).unwrap();
    assert_eq!((p.custom().glass.as_str(), p.edits().len()), ("F2", 1));
    p.set_edits(&[]);
    // 最後の面の後（要素の後の空気）は上書き。欄の無い SurfSpec の値（膜）は面の more に
    p.write_face(1, "t", json!(9.0)).unwrap();
    p.write_face(0, "coating", json!("AR")).unwrap();
    assert_eq!(p.edits().len(), 1);
    assert_eq!(p.lens_rows()[0].more["coating"], "AR");
    p.write_face(0, "asph", json!([0.0, 1e-5])).unwrap();
    assert_eq!(p.lens_rows()[0].more["asph"], json!([0.0, 1e-5]));
    p.write_face(0, "coating", json!("")).unwrap();
    assert!(p.lens_rows()[0].more.get("coating").is_none());
}

/// 反転した玉: 系の面 0 は表の最後の面（半径の符号が逆）、系の面 0 の後の厚さは表の面 0 の後
#[test]
fn reversed_lens_maps_faces() {
    let mut p = lens();
    p.set_reversed(true);
    p.write_face(0, "r", json!(40.0)).unwrap();
    assert_eq!(p.custom().r2, -40.0);
    p.write_face(0, "t", json!(6.0)).unwrap();
    assert_eq!(p.custom().t, 6.0);
    p.write_face(1, "r", json!(-30.0)).unwrap();
    assert_eq!(p.custom().r1, 30.0);
    assert!(p.edits().is_empty());
}

/// 中身に書いた系は、同じ値を面の上書きにした系と同じ（3 面の貼り合わせ玉・反転・平板・鏡・面の並び）
#[test]
fn same_system_as_override() {
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let env = lensbench_project::Env {
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let sys = |p: &Block| {
        let pr = super::doc_look::doc_of(&[("L1", p, "", 0.0)], json!([]));
        let s = lensbench_project::expand(
            &pr,
            &env,
            &lensbench_project::ExpandOpts {
                state: None,
                ..Default::default()
            },
        )
        .map(|x| x.system)
        .unwrap();
        format!("{:?}", s.surfaces).replace("-0.0,", "0.0,")
    };
    let mut l3 = lens();
    l3.set_lens_rows(&[
        SurfRow {
            radius: 50.0,
            t: 5.0,
            glass: "N-BK7".into(),
            semi: 10.0,
            ..Default::default()
        },
        SurfRow {
            radius: -40.0,
            t: 2.0,
            glass: "F2".into(),
            semi: 10.0,
            ..Default::default()
        },
        SurfRow {
            radius: -120.0,
            semi: 10.0,
            ..Default::default()
        },
    ]);
    let mut l3r = l3.clone();
    l3r.set_reversed(true);
    let mut lr = lens();
    lr.set_reversed(true);
    let mut plate = Block::new(ElemKind::Plate);
    plate.set_custom(&CustomLens {
        glass: "N-BK7".into(),
        ..plate.custom()
    });
    let mut surfs = Block::new(ElemKind::Surfaces);
    surfs.set_surf_rows(&[
        SurfRow {
            radius: 80.0,
            t: 3.0,
            semi: 8.0,
            ..Default::default()
        },
        SurfRow {
            t: 2.0,
            semi: 8.0,
            ..Default::default()
        },
        SurfRow {
            kind: SurfKind::Polarizer,
            axis_deg: 30.0,
            semi: 8.0,
            ..Default::default()
        },
    ]);
    let vals = [
        ("r", json!(77.0)),
        ("r", json!({ "$f": "inf" })),
        ("k", json!(-0.5)),
        ("t", json!(3.5)),
        ("material", json!("F2")),
        ("semi", json!(7.0)),
    ];
    for base in [
        lens(),
        lr,
        l3,
        l3r,
        plate,
        Block::new(ElemKind::Mirror),
        surfs,
    ] {
        for rel in 0..4 {
            for (key, v) in &vals {
                let mut a = base.clone();
                a.write_face(rel, key, v.clone()).unwrap();
                if !a.edits().is_empty() {
                    continue;
                }
                let mut b = base.clone();
                b.set_edit(rel, key, v.clone());
                assert_eq!(sys(&a), sys(&b), "{:?} 面 {rel} {key}={v}", base.kind());
            }
        }
    }
}

/// 行で書いた鏡（.zmx を分けた自由曲面の鏡）の r・k・semi は欄に書かず面の上書きになり、系に効く
#[test]
fn row_mirror_takes_overrides() {
    let m =
        lensbench_docedit::elem::raw::read_block(&json!({"type": "mirror", "surface": { "semi": 6,
        "action": "reflect", "c": 0.01, "shape": "irregular", "irregular": { "zs": 0.001 } } }))
        .unwrap();
    for (key, v) in [("r", json!(80.0)), ("k", json!(-0.5)), ("semi", json!(7.0))] {
        let mut a = m.clone();
        a.write_face(0, key, v.clone()).unwrap();
        assert_eq!(a.edits().len(), 1, "{key}");
        assert_eq!(a.mirror(), m.mirror(), "{key}");
        assert_eq!(a.mirror_semi(), m.mirror_semi(), "{key}");
        assert!(a.block("M")["surface"]["irregular"].is_object(), "{key}");
        // 上書きは展開した系の鏡に効く
        let pr = super::doc_look::doc_of(&[("M1", &a, "", 0.0)], json!([]));
        let env = lensbench_project::Env::default();
        let s = lensbench_project::expand(&pr, &env, &Default::default())
            .unwrap()
            .system;
        let f = s.surfaces.iter().find(|f| f.is_mirror()).unwrap();
        match key {
            "r" => assert_eq!(f.c, 1.0 / 80.0),
            "k" => assert_eq!(f.k, -0.5),
            _ => assert_eq!(f.semi, 7.0),
        }
    }
}

/// 前に保存した上書きは、書けるものだけ中身に移る（膜は面の more に）
#[test]
fn bake_old_edits() {
    let mut p = lens();
    p.set_edit(0, "r", json!(60.0));
    p.set_edit(0, "coating", json!("AR"));
    p.bake_edits(&|_| false);
    assert_eq!(p.lens_rows()[0].radius, 60.0);
    assert_eq!(p.lens_rows()[0].more["coating"], "AR");
    assert!(p.edits().is_empty());
}

/// 面を足しても系（焦点距離・バックフォーカス）は変わらず、面が 1 つ増える。消すと 1 つ減る（下限あり）
#[test]
fn insert_and_delete_faces() {
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let env = lensbench_project::Env {
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let sys = |p: &Block| {
        let pr = super::doc_look::doc_of(&[("L1", p, "", 0.0)], json!([]));
        lensbench_project::expand(
            &pr,
            &env,
            &lensbench_project::ExpandOpts {
                state: None,
                ..Default::default()
            },
        )
        .map(|x| x.system)
        .unwrap()
    };
    let mut l3 = lens();
    l3.set_lens_rows(&[
        SurfRow {
            radius: 50.0,
            t: 5.0,
            glass: "N-BK7".into(),
            semi: 10.0,
            ..Default::default()
        },
        SurfRow {
            radius: -40.0,
            t: 2.0,
            glass: "F2".into(),
            semi: 10.0,
            ..Default::default()
        },
        SurfRow {
            radius: -120.0,
            semi: 10.0,
            ..Default::default()
        },
    ]);
    let mut l3r = l3.clone();
    l3r.set_reversed(true);
    let mut lr = lens();
    lr.set_reversed(true);
    for base in [lens(), lr, l3, l3r] {
        let s0 = sys(&base);
        let c0 = lensbench_core::report::cardinal(&s0, 0);
        let n = base.lens_rows().len();
        for pos in 0..=n {
            let mut p = base.clone();
            p.insert_face(pos).unwrap();
            let s1 = sys(&p);
            let c1 = lensbench_core::report::cardinal(&s1, 0);
            assert_eq!(s1.surfaces.len(), s0.surfaces.len() + 1);
            assert!(
                (c1.efl - c0.efl).abs() < 1e-9,
                "{pos}: {} {}",
                c1.efl,
                c0.efl
            );
            assert!(
                (c1.bfl - c0.bfl).abs() < 1e-9,
                "{pos}: {} {}",
                c1.bfl,
                c0.bfl
            );
            // 足した面は消せる
            p.delete_face(pos).unwrap();
            assert_eq!(sys(&p).surfaces.len(), s0.surfaces.len());
        }
    }
    // 2 面の玉は消せない。カタログの玉は足せない
    assert!(lens().delete_face(0).is_err());
    assert!(Block::new(ElemKind::Catalog).insert_face(0).is_err());
    // 面の並び: 座標ブレークを除いて数える
    let mut p = Block::new(ElemKind::Surfaces);
    p.set_surf_rows(&[
        SurfRow {
            kind: SurfKind::Coordbrk,
            ..Default::default()
        },
        SurfRow {
            radius: 9.0,
            ..Default::default()
        },
    ]);
    p.insert_face(1).unwrap();
    assert_eq!(p.surf_count(), 3);
    assert_eq!(p.surf_rows()[1].radius, 9.0);
    // 足した面のクリア半径は自動、元の面はそのまま
    let auto: Vec<bool> = p.surf_rows().iter().map(|r| r.semi_auto).collect();
    assert_eq!(auto, [false, false, true]);
    p.delete_face(0).unwrap();
    assert_eq!(p.surf_rows()[1].radius, 0.0);
}

/// 面を足し引きしても、上書き・絞り・ほかの要素からのピックアップは番号をずらして残る（消した面の分は外す）
#[test]
fn faces_shift_with_insert_and_delete() {
    let mut p = lens();
    let mut rows = lens().lens_rows();
    rows[1].glass = "F2".into();
    rows[1].t = 2.0;
    rows.push(SurfRow::default());
    p.set_lens_rows(&rows);
    p.set_edit(2, "coating", json!("AR"));
    p.set_stop(Some(2));
    let mut other = Block::new(ElemKind::Lens);
    other.ops_mut().unwrap().push(
        serde_json::from_value(json!({ "op": "add_pickup",
            "dst": 0, "src": { "block": "L1", "surface": 2 }, "what": "c" }))
        .unwrap(),
    );
    // 面 1 の前に面を足す: 要素の上書き・絞りと、ほかの要素からのピックアップの番号がずれる
    let pr = super::doc_look::doc_of(&[("L1", &p, "", 5.0), ("L2", &other, "", 0.0)], json!([]));
    let at = |pr: &lensbench_project::Project, ops: Vec<lensbench_project::doc_ops::DocOp>| {
        lensbench_project::doc_ops::apply(pr, &ops).unwrap()
    };
    let q = at(
        &pr,
        lensbench_docedit::doc_edit::face_count_ops(&pr, None, "L1", 1, false).unwrap(),
    );
    let e = super::doc_look::picks(&q);
    assert_eq!(e[0].edits()[0].surface, 3);
    assert_eq!(e[0].stop(), Some(3));
    let src = |e: &[Block]| match &e[1].ops()[0] {
        SurfaceOp::AddPickup(o) => o.src.clone(),
        _ => unreachable!(),
    };
    assert!(matches!(src(&e), BlockRef::Block(b) if b.surface == 3));
    // 消した面の分は外れる
    let q = at(
        &q,
        lensbench_docedit::doc_edit::face_count_ops(&q, None, "L1", 3, true).unwrap(),
    );
    let e = super::doc_look::picks(&q);
    assert!(e[0].edits().is_empty() && e[0].stop().is_none());
    assert!(e[1].ops().is_empty());
}

/// 面の写しはすぐ後ろに入り、値と面の上書きを写す（絞りは写さない）。裏返した玉でも系の並びで後ろ。最後の面の写しは形と膜を
/// 持って端になり、間は同じガラス
#[test]
fn face_copies_go_right_behind() {
    let run = |reversed: bool, pos: usize| {
        let mut p = lens();
        let mut rows = p.lens_rows();
        rows[1].glass = "F2".into();
        rows[1].t = 2.0;
        rows[1].conic = -0.5;
        rows.push(SurfRow {
            radius: -80.0,
            conic: -1.5,
            ..SurfRow::default()
        });
        p.set_lens_rows(&rows);
        p.set_reversed(reversed);
        p.set_edit(pos, "coating", json!("AR"));
        p.set_stop(Some(pos));
        let pr = super::doc_look::doc_of(&[("L1", &p, "", 5.0)], json!([]));
        let ops = lensbench_docedit::doc_edit::face_copy_ops(&pr, None, "L1", pos).unwrap();
        let q = lensbench_project::doc_ops::apply(&pr, &ops).unwrap();
        let b = super::doc_look::picks(&q).remove(0);
        (rows, b)
    };
    let on = |b: &Block| {
        let mut v: Vec<usize> = b.edits().iter().map(|e| e.surface).collect();
        v.sort_unstable();
        v
    };
    // 中の面: 後のガラスと厚さも同じ
    let (r, b) = run(false, 1);
    assert_eq!(
        b.lens_rows(),
        [&r[0], &r[1], &r[1], &r[2]].map(Clone::clone)
    );
    assert_eq!((on(&b), b.stop()), (vec![1, 2], Some(1)));
    // 裏返した玉の中の面: 系で後ろの間（中身の 1 つ前の行のガラスと厚さ）がもう 1 つ
    let (r, b) = run(true, 1);
    let mut mid = r[1].clone();
    mid.glass.clone_from(&r[0].glass);
    mid.t = r[0].t;
    assert_eq!(b.lens_rows(), [&r[0], &mid, &r[1], &r[2]].map(Clone::clone));
    assert_eq!((on(&b), b.stop()), (vec![1, 2], Some(1)));
    // 最後の面
    let (r, b) = run(false, 2);
    let got = b.lens_rows();
    assert_eq!(got.len(), 4);
    assert_eq!((got[3].radius, got[3].conic), (r[2].radius, r[2].conic));
    assert_eq!((got[2].glass.as_str(), got[2].t), ("F2", 0.0));
    assert_eq!(got[3].glass, "");
    assert_eq!((on(&b), b.stop()), (vec![3], Some(2)));
}

/// 玉の端に足すと、端の面の膜の上書きは新しい端の面へ移る（中に足したときは番号がずれるだけ）
#[test]
fn coating_moves_to_new_end() {
    let faces = |pos: usize, on: usize| {
        let mut p = lens();
        p.set_edit(on, "coating", json!("AR"));
        p.set_edit(on, "semi", json!(9.0));
        p.insert_face(pos).unwrap();
        let f = |k: &str| p.edits().iter().find(|e| e.field == k).unwrap().surface;
        (f("coating"), f("semi"))
    };
    // 前の端: 膜は新しい面 0 へ、半径の上書きは元の面（1）に
    assert_eq!(faces(0, 0), (0, 1));
    // 後ろの端: 膜は新しい面 2 へ
    assert_eq!(faces(2, 1), (2, 1));
    // 中: どちらも番号がずれるだけ
    assert_eq!(faces(1, 1), (2, 2));
    assert_eq!(faces(1, 0), (0, 0));
}

/// 中身を変えない要素（カタログの玉）は上書き
#[test]
fn catalog_keeps_overrides() {
    let mut p = Block::new(ElemKind::Catalog);
    p.write_face(0, "r", json!(60.0)).unwrap();
    assert_eq!(p.edits().len(), 1);
}

/// クリア半径は数も auto も面の行に書く（auto だけ上書きにならない）。前の上書きは外す
#[test]
fn semi_auto_goes_into_the_row() {
    let mut p = Block::new(ElemKind::Surfaces);
    p.set_surf_rows(&[SurfRow {
        semi: 5.0,
        semi_auto: true,
        ..Default::default()
    }]);
    p.write_face(0, "semi", json!(20.0)).unwrap();
    let r = &p.surf_rows()[0];
    assert_eq!((r.semi, r.semi_auto), (20.0, false));
    p.write_face(0, "semi", json!("auto")).unwrap();
    assert!(p.surf_rows()[0].semi_auto);
    assert!(p.edits().is_empty(), "{:?}", p.edits());
    // 標準でない面の行も同じ
    let mut q = Block::new(ElemKind::Surfaces);
    q.set_surf_rows(&[SurfRow {
        kind: SurfKind::Polarizer,
        ..Default::default()
    }]);
    q.write_face(0, "semi", json!(3.0)).unwrap();
    q.write_face(0, "semi", json!("auto")).unwrap();
    assert!(
        q.surf_rows()[0].semi_auto && q.edits().is_empty(),
        "{:?}",
        q.edits()
    );
    // 欄で値を変えられない面（Irregular など）は、数も auto も上書き
    let mut z = Block::new(ElemKind::Surfaces);
    let mut row = SurfRow {
        radius: 50.0,
        ..SurfRow::default()
    };
    row.more.insert("shape".into(), json!("irregular"));
    row.more.insert("irregular".into(), json!({ "zs": 0.001 }));
    z.set_surf_rows(&[row]);
    z.write_face(0, "semi", json!(4.0)).unwrap();
    z.write_face(0, "semi", json!("auto")).unwrap();
    assert_eq!(z.base_edit(0, "semi"), Some(json!("auto")));
    // 自作の玉も同じ。前に保存した固定の上書きは外れる
    let mut l = lens();
    l.set_edit(0, "semi_auto", json!(false));
    l.write_face(0, "semi", json!("auto")).unwrap();
    assert!(
        l.lens_rows()[0].semi_auto && l.edits().is_empty(),
        "{:?}",
        l.edits()
    );
    // 中身を変えない要素（カタログの玉）は、数も auto も上書き
    let mut c = Block::new_catalog("LB", "X");
    c.write_face(0, "semi", json!(20.0)).unwrap();
    c.write_face(0, "semi", json!("auto")).unwrap();
    assert_eq!(c.base_edit(0, "semi"), Some(json!("auto")));
}

/// 面の並び: 座標ブレークを除いて数える
#[test]
fn surfaces_skip_coordinate_breaks() {
    let mut p = Block::new(ElemKind::Surfaces);
    p.set_surf_rows(&[
        SurfRow {
            kind: SurfKind::Coordbrk,
            ..Default::default()
        },
        SurfRow::default(),
    ]);
    p.write_face(0, "r", json!(25.0)).unwrap();
    assert_eq!(p.surf_rows()[1].radius, 25.0);
    assert!(p.edits().is_empty());
}

/// 面の並びの行を足す・消す・種類を変えると、面と座標ブレークの番号が付け替わる（上書き・状態の上書き・
/// マルチコンフィグのピックアップ・操作の参照）。種類が変わった行の上書きは外す
#[test]
fn surface_rows_remap_faces_and_coordinate_breaks() {
    // 行: 面 0・座標ブレーク 0・面 1・座標ブレーク 1。行 1 の前に面を足す
    let old = [false, true, false, true];
    let new = [false, false, true, false, true];
    let m = RowRemap::of(&old, &new, &|r| Some(r + usize::from(r >= 1)));
    assert_eq!(m.face, [Some(0), Some(2)]);
    assert_eq!(m.cb, [Some(0), Some(1)]);
    // 行 1（座標ブレーク 0）を消す
    let m = RowRemap::of(&old, &[false, false, true], &|r| {
        (r != 1).then(|| r - usize::from(r > 1))
    });
    assert_eq!(m.face, [Some(0), Some(1)]);
    assert_eq!(m.cb, [None, Some(0)]);
    // 行 2（面 1）を座標ブレークに
    let m = RowRemap::of(&old, &[false, true, true, true], &Some);
    assert_eq!(m.face, [Some(0), None]);
    assert_eq!(m.cb, [Some(0), Some(2)]);
    assert!(!m.is_identity());
    assert!(RowRemap::of(&old, &old, &Some).is_identity());

    let mut p = Block::new(ElemKind::Surfaces);
    *p.id_mut() = "S".into();
    let cbf = |k: &str| format!("{}{k}", lensbench_docedit::face_items::CB_FIELD);
    p.set_edits(&[
        SurfEdit {
            surface: 1,
            field: "t".into(),
            value: json!(3.0),
        },
        SurfEdit {
            surface: 1,
            field: cbf("ignore"),
            value: json!(true),
        },
    ]);
    let op: SurfaceOp = serde_json::from_value(json!({ "op": "add_pickup",
        "dst": { "block": "S", "surface": 1, "coordbrk": true },
        "src": { "block": "S", "surface": 0, "coordbrk": true }, "what": "p1" }))
    .unwrap();
    *p.ops_mut().unwrap() = vec![op];
    // 行 1（座標ブレーク 0）を消す: 座標ブレーク 1 → 0、座標ブレーク 0 の上書きは外れる（状態の上書き・ほかの所の
    // 参照の付け替えは文書の操作 `elem_doc::renumber_ops`。試験は elem_doc の期待値）
    let m = RowRemap::of(&old, &[false, false, true], &|r| {
        (r != 1).then(|| r - usize::from(r > 1))
    });
    p.shift_rows(&m);
    assert_eq!(p.base_edit(1, "t"), Some(json!(3.0)));
    assert_eq!(p.base_edit(0, &cbf("ignore")), Some(json!(true)));
}

/// 面の付け替え（`refs::renumber_faces`）で、大域座標の基準の面（glrs）も付いていく。消した面なら既定に戻す
#[test]
fn glrs_follows_face_shifts() {
    use lensbench_project::refs::renumber_faces;
    let at = |v: Value| serde_json::from_value::<lensbench_project::SurfAt>(v).unwrap();
    let mut v = json!({ "glrs": { "block": "S", "surface": 1 } });
    let glrs = |v: &Value| v.get("glrs").map(|g| at(g.clone()));
    renumber_faces(&mut v, "T", false, &|x| Some(x + 1)).unwrap();
    assert_eq!(glrs(&v), Some(at(json!({ "block": "S", "surface": 1 }))));
    renumber_faces(&mut v, "S", false, &|x| {
        Some(if x >= 1 { x + 1 } else { x })
    })
    .unwrap();
    assert_eq!(glrs(&v), Some(at(json!({ "block": "S", "surface": 2 }))));
    // 座標ブレークの付け替えは面の基準を動かさない
    renumber_faces(&mut v, "S", true, &|_| None).unwrap();
    assert_eq!(glrs(&v), Some(at(json!({ "block": "S", "surface": 2 }))));
    let mut v = json!({ "glrs": { "block": "S", "surface": 0, "coordbrk": true } });
    renumber_faces(&mut v, "S", true, &|x| Some(x + 1)).unwrap();
    assert_eq!(
        glrs(&v),
        Some(at(json!({ "block": "S", "surface": 1, "coordbrk": true })))
    );
    renumber_faces(&mut v, "S", false, &|_| None).unwrap();
    assert!(glrs(&v).is_some());
    renumber_faces(&mut v, "S", true, &|_| None).unwrap();
    assert_eq!(glrs(&v), None);
}

/// 中身を変えない要素（カタログの玉）の面の種類は、上書きで書ける種類だけ変えられ、書けない種類は誤りで何も変えない
#[test]
fn unwritable_face_types_are_refused() {
    let mut p = Block::new(ElemKind::Catalog);
    p.write_face(0, "type", json!("EVENASPH")).unwrap();
    let before = p.clone();
    let e = p.write_face(1, "type", json!("FRESNELS")).unwrap_err();
    assert!(e.contains("FRESNELS") && e.contains("unlock"), "{e}");
    assert_eq!(p, before);
}

#[test]
fn surface_edits_live_in_the_block() {
    // 面の上書きは要素の欄でなく、ブロックの surface_edits にある
    let mut p = lens();
    let e = |s: usize, f: &str, v: serde_json::Value| SurfEdit {
        surface: s,
        field: f.into(),
        value: v,
    };
    p.set_edits(&[e(0, "t", json!(6.0)), e(1, "semi", json!("auto"))]);
    let b = p.block("L1");
    assert_eq!(
        b["surface_edits"],
        json!([{"surface": 0, "set": {"t": 6.0}}, {"surface": 1, "set": {"semi": "auto"}}])
    );
    assert_eq!(p.edits().len(), 2);
    assert_eq!(p.face_set(0, "t"), Some(&json!(6.0)));
    // 変わらない書き換えはブロックを変えない・空にすると消える
    let before = p.clone();
    p.with_edits(|_| ());
    assert_eq!(p, before);
    p.set_edits(&[]);
    assert!(!p.has_edits());
    assert!(p.block("L1").get("surface_edits").is_none());
    // 面の上書きを持てない種類（BS）は何もしない
    let mut bs = Block::new(ElemKind::Splitter);
    bs.set_edits(&[e(0, "t", json!(1.0))]);
    assert!(!bs.has_edits());
}

/// 欄で書けない玉（面が 1 つ）は、面の表の値を中身に書かず面の上書きにする（中身を書き直すと、最後の面の後の
/// 媒質・厚さとして面の媒質が落ちる）
#[test]
fn raw_lens_takes_overrides() {
    let one = json!({ "type": "lens", "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 }] } });
    let (mut b, raw) = lensbench_docedit::doc_from::draft_of(&one).unwrap();
    assert!(raw);
    b.write_face(0, "r", json!(30.0)).unwrap();
    let v = b.block("A");
    assert_eq!(
        v["source"],
        raw::read_block(&one).unwrap().block("A")["source"]
    );
    assert_eq!(b.base_edit(0, "r"), Some(json!(30.0)));
}

/// 玉の中の Jones の面も欄で書けない: 厚さを中身に書くと Jones の面が普通の面になるので、面の上書きにする
#[test]
fn jones_lens_keeps_its_surface() {
    let jones = json!({ "type": "lens", "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5,
          "action": { "jones": { "matrix": [0, 0, 1, 0, 1, 0, 0, 0] } } },
        { "radius": -20, "semi": 5 }] } });
    let (mut b, raw) = lensbench_docedit::doc_from::draft_of(&jones).unwrap();
    assert!(raw);
    b.write_face(0, "t", json!(4.0)).unwrap();
    let v = b.block("A");
    assert_eq!(
        v["source"],
        raw::read_block(&jones).unwrap().block("A")["source"]
    );
    assert_eq!(b.base_edit(0, "t"), Some(json!(4.0)));
}

/// 組んだ系の面の字（-0 は 0 に）
fn built(p: &Block) -> String {
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let env = lensbench_project::Env {
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let pr = super::doc_look::doc_of(&[("L1", p, "", 0.0)], json!([]));
    let s = lensbench_project::expand(&pr, &env, &Default::default()).unwrap();
    format!("{:?}", s.system.surfaces).replace("-0.0,", "0.0,")
}

/// 自作の玉の面を Zernike にすると、種類と項は面の行に書く（上書きは残さない）。土台の曲率・コーニック・偶数次の係数も行に書け、
/// 反転した玉でも、同じ値を上書きした系と同じになる。標準の面に戻すと、項は行からも消える
#[test]
fn zernike_goes_to_the_rows() {
    let mut turned = lens();
    turned.set_reversed(true);
    for (base, row) in [(lens(), 0), (turned, 1)] {
        let mut a = base.clone();
        let mut b = base.clone();
        for (k, v) in [
            ("k", json!(-0.5)),
            ("type", json!("SZERNSAG")),
            ("zern_norm", json!(10.0)),
            ("zern_extrapolate", json!(true)),
            (
                "zern_coef",
                json!([0.0, 1e-3, 2e-3, 0.0, 1e-4, 2e-4, 3e-4, 4e-4]),
            ),
            ("zern_dx", json!(0.5)),
            ("zern_dy", json!(0.25)),
            ("r", json!(60.0)),
            ("asph", json!([0.0, 1e-6])),
        ] {
            a.write_face(0, k, v.clone()).unwrap();
            b.set_edit(0, k, v);
        }
        assert!(a.edits().is_empty(), "{:?}", a.edits());
        let more = &a.lens_rows()[row].more;
        assert_eq!(more["shape"], "zernike_standard");
        assert_eq!(more["zernike"]["norm"], 10.0);
        assert_eq!(built(&a), built(&b), "{row}");
        a.write_face(0, "type", json!("STANDARD")).unwrap();
        assert!(a.edits().is_empty(), "{:?}", a.edits());
        let more = &a.lens_rows()[row].more;
        assert!(!more.contains_key("shape") && !more.contains_key("zernike"));
    }
}

/// 上書きで Zernike にした面の種類を替えると、前の項の上書きも外れる（項だけが残ると、系を組めない）
#[test]
fn a_new_type_drops_the_old_terms() {
    let mut p = lens();
    for (k, v) in [
        ("type", json!("SZERNSAG")),
        ("zern_norm", json!(10.0)),
        ("zern_coef", json!([1e-3])),
    ] {
        p.set_edit(0, k, v);
    }
    p.set_edit(0, "type", json!("STANDARD"));
    let left: Vec<String> = p.edits().iter().map(|e| e.field.to_string()).collect();
    assert_eq!(left, ["type"]);
}

/// 自作の玉の面をバイコーニック + XY 多項式にすると、x の向きの断面と項も面の行に書く。反転した玉でも、同じ値を上書きした系と
/// 同じになり、標準の面に戻すと行から消える
#[test]
fn biconic_goes_to_the_rows() {
    let mut turned = lens();
    turned.set_reversed(true);
    for (base, row) in [(lens(), 0), (turned, 1)] {
        let mut a = base.clone();
        let mut b = base.clone();
        for (k, v) in [
            ("k", json!(-0.5)),
            ("type", json!("BICONICXY")),
            ("r", json!(60.0)),
            ("bic_kx", json!(0.25)),
            ("bic_cx", json!(0.03)),
            ("xy_norm", json!(10.0)),
            ("xy_coef", json!([1e-3, 2e-3, 3e-4, 4e-4, 0.0, 5e-4, 6e-4])),
        ] {
            a.write_face(0, k, v.clone()).unwrap();
            b.set_edit(0, k, v);
        }
        assert!(a.edits().is_empty(), "{:?}", a.edits());
        let more = &a.lens_rows()[row].more;
        assert_eq!(more["shape"], "biconic_xy");
        assert_eq!(more["xy"]["norm"], 10.0);
        assert_eq!(built(&a), built(&b), "{row}");
        a.write_face(0, "bic_free", json!(false)).unwrap();
        assert!(!a.lens_rows()[row].more.contains_key("biconic"));
        a.write_face(0, "type", json!("STANDARD")).unwrap();
        assert!(a.edits().is_empty(), "{:?}", a.edits());
        let more = &a.lens_rows()[row].more;
        assert!(["shape", "biconic", "xy"]
            .iter()
            .all(|k| !more.contains_key(*k)));
    }
}

/// 面の誤差は、自作の玉なら面の行に、品なら上書きに書く。どちらも一部だけの変更を今の誤差に重ね、反転した玉でも同じ系になる。
/// 上書きは、ファイルでは 1 つの面に 1 つの `figure_error` にまとまる（大きさだけの上書きは、系を組むとき読めない）
#[test]
fn figure_errors_take_partial_changes() {
    let mut turned = lens();
    turned.set_reversed(true);
    let whole = json!({
        "zernike": {"fringe": true, "norm": 10.0, "coef": [0.0, 1e-3, 0.0, 2e-3], "extrapolate": true,
            "dx": 0.5, "dy": 0.0},
        "grid": null, "added": null, "size": null, "scale": 1.0, "angle": 0.0, "on": true
    });
    let coef = json!([0.0, 1e-3, 0.0, 3e-3]);
    let parts = [
        whole,
        json!({"size": {"measure": "pv", "value": 0.5, "unit": "um"}, "scale": null}),
        json!({"size": {"value": 0.25}}),
        json!({"angle": 30.0}),
        json!({"zernike": {"coef": coef}}),
        json!({"on": false}),
        json!({"on": true}),
    ];
    for (base, row) in [(lens(), 0), (turned, 1)] {
        let (mut a, mut b) = (base.clone(), base.clone());
        for v in &parts {
            a.write_face(0, "figure_error", v.clone()).unwrap();
            b.set_edit(0, "figure_error", v.clone());
            assert_eq!(built(&a), built(&b), "{row} {v}");
        }
        assert!(built(&a).contains("FigureError"), "{}", built(&a));
        assert!(a.edits().is_empty(), "{:?}", a.edits());
        let e = &a.lens_rows()[row].more["figure_error"];
        assert_eq!(e["size"]["value"], 0.25, "{e}");
        assert!(e.get("scale").is_none(), "{e}");
        let file = serde_json::to_value(&b).unwrap();
        let l = file["surface_edits"].as_array().unwrap();
        assert_eq!(l.len(), 1, "{file}");
        let set = l[0]["set"].as_object().unwrap();
        assert_eq!(set.keys().collect::<Vec<_>>(), ["figure_error"], "{file}");
        // 倍率に替えると大きさは消え、外すと何も残らない
        for p in [&mut a, &mut b] {
            let v = json!({"size": null, "scale": 2.0});
            p.write_face(0, "figure_error", v).unwrap();
        }
        assert_eq!(built(&a), built(&b), "{row}");
        a.write_face(0, "figure_error", Value::Null).unwrap();
        assert!(!a.lens_rows()[row].more.contains_key("figure_error"));
        assert_eq!(built(&a), built(&base));
        b.set_edit(0, "figure_error", Value::Null);
        assert_eq!(built(&b), built(&base));
    }
}
