//! `lensbench_combo::combo_reshape` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_combo::combo::{Combo, ElemKind, Pick, SurfRow};
use lensbench_combo::sys_parts::SysParts;
use lensbench_project::edit_ops::{BlockRef, Ref, SurfaceOp};

use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// 組合せの系（面の行: 曲率半径・厚さ・硝材）
fn rows(c: &Combo) -> Vec<(f64, f64, String)> {
    let glass = vec![root().join("tests/glass")];
    let t = lensbench_project::Project::from_json(&c.project().to_string())
        .and_then(|q| {
            let env = lensbench_project::Env::in_dir(&root(), &glass, None);
            lensbench_project::expand(&q, &env, &Default::default())
                .map_err(lensbench_core::Error::from)
        })
        .unwrap()
        .system;
    t.surfaces
        .iter()
        .map(|s| ((s.c * 1e9).round() / 1e9, s.t, s.mat.name()))
        .collect()
}

fn base() -> Combo {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.sys.aperture.value = 5.0;
        c0
    };
    c.insert_plane(0);
    c
}

/// 空の組合せに平面を足し、硝材を入れると出口の平面が付いた玉になり、外すと面の並びに戻る
#[test]
fn plane_then_glass_then_air() {
    let mut c = base();
    assert_eq!(c.elems().len(), 1);
    c.set_air_after(0, 20.0);
    let mut r = c.elems()[0].surf_rows();
    r[0].radius = 30.0;
    c.elem_mut(0).set_surf_rows(&r);
    let before = rows(&c);
    c.glass_into_surfaces(0, 0, "N-BK7").unwrap();
    let kinds: Vec<_> = c.elems().iter().map(|p| p.kind()).collect();
    assert_eq!(kinds, [ElemKind::Lens]);
    // 面が 1 つ増え（出口の平面）、後の空気がガラスになる。像面の位置は同じ
    let after = rows(&c);
    assert_eq!(after.len(), before.len() + 1);
    let z = |r: &[(f64, f64, String)]| r[1..r.len() - 1].iter().map(|x| x.1).sum::<f64>();
    assert_eq!(z(&after), z(&before));
    assert!(after.iter().any(|x| x.2 == "N-BK7"));
    // 分けた玉は玉のブロックの面を持つ（前の面の後が硝材）
    assert_eq!(c.elems()[0].lens_rows()[0].glass, "N-BK7");
    // 外すと 2 面の面の並びに
    c.glass_out_of_lens(0, 0).unwrap();
    let kinds: Vec<_> = c.elems().iter().map(|p| p.kind()).collect();
    assert_eq!(kinds, [ElemKind::Surfaces]);
    assert_eq!(c.elems()[0].surf_count(), 2);
    assert!(rows(&c).iter().all(|x| x.2.is_empty()));
    assert_eq!(z(&rows(&c)), z(&before));
}

/// 要素の間に足した平面を外すと、間隔は前の要素の後の空気に足され、像面の位置は変わらない
#[test]
fn insert_then_remove_plane_keeps_spacing() {
    let mut c = base();
    let mut r = c.elems()[0].surf_rows();
    r[0].t = 3.0;
    c.elem_mut(0).set_surf_rows(&r);
    c.set_air_after(0, 7.0);
    c.insert_plane(1);
    c.set_air_after(1, 5.0);
    c.insert_plane(1);
    assert_eq!(c.elems().len(), 3);
    let z = |c: &Combo| rows(c).iter().map(|x| x.1).sum::<f64>();
    let before = z(&c);
    c.remove_plane(1).unwrap();
    assert_eq!(c.elems().len(), 2);
    assert_eq!(z(&c), before);
    c.remove_plane(0).unwrap();
    assert_eq!(z(&c), before);
}

/// 状態ごとの後の空気も足す（前の要素 20・状態 s1 で 10、平面 5・s1 で 7 → s1 で 17 のまま）
#[test]
fn remove_plane_keeps_state_spacing() {
    let mut c = base();
    c.set_state_names(&["s1"]);
    c.set_air_after(0, 20.0);
    c.set_state_air(&[0], "s1", Some(10.0));
    c.insert_plane(1);
    c.set_air_after(1, 5.0);
    c.set_state_air(&[1], "s1", Some(7.0));
    c.insert_plane(2);
    c.remove_plane(1).unwrap();
    assert_eq!(c.air_after(0), 25.0);
    assert_eq!(c.state_air(&[0], "s1"), Some(17.0));
    // 先頭の面の並びの状態ごとの間隔は、前の絞りからの間隔に持てないので断る
    c.set_state_air(&[0], "s1", Some(3.0));
    assert!(c.remove_plane(0).is_err());
}

/// 反転の印が残った面の並びにガラスを入れても、面の順と曲率は変わらない。機構部品が置かれた要素は分けない
#[test]
fn reversed_flag_and_mechanics() {
    let mut c = base();
    c.elem_mut(0).set_surf_rows(
        &(0..2)
            .map(|i| SurfRow {
                radius: [40.0, -60.0][i],
                t: [4.0, 0.0][i],
                ..SurfRow::default()
            })
            .collect::<Vec<_>>(),
    );
    c.set_air_after(0, 30.0);
    c.elem_mut(0).set_reversed(true);
    let mut d = c.clone();
    c.glass_into_surfaces(0, 0, "N-BK7").unwrap();
    assert!(!c.elems()[0].reversed());
    let r: Vec<f64> = rows(&c).iter().map(|x| x.0).collect();
    assert!(r.contains(&(1.0 / 40.0)), "{r:?}");
    let id = d.ids()[0].clone();
    let mut m = lensbench_combo::combo::mech::new_mech("M", "", "items.json", "TUBE");
    lensbench_combo::combo::MechExt::set_on(&mut m, &id, 0);
    d.sys.mechanics.push(m);
    assert!(d.glass_into_surfaces(0, 0, "N-BK7").is_err());
}

/// 面の並びの中の面に硝材を入れると、前後の面の並びと玉に分かれ、空気の間隔は変わらない
#[test]
fn glass_in_the_middle_splits_three() {
    let mut c = base();
    c.elem_mut(0).set_surf_rows(
        &(0..4)
            .map(|i| SurfRow {
                radius: [0.0, 40.0, -40.0, 0.0][i],
                t: [5.0, 4.0, 6.0, 0.0][i],
                ..SurfRow::default()
            })
            .collect::<Vec<_>>(),
    );
    c.set_air_after(0, 30.0);
    let before = rows(&c);
    c.glass_into_surfaces(0, 1, "N-BK7").unwrap();
    let kinds: Vec<_> = c.elems().iter().map(|p| p.kind()).collect();
    assert_eq!(
        kinds,
        [ElemKind::Surfaces, ElemKind::Lens, ElemKind::Surfaces]
    );
    let after = rows(&c);
    assert_eq!(after.len(), before.len());
    for (a, b) in after.iter().zip(&before) {
        assert_eq!((a.0, a.1), (b.0, b.1));
    }
    assert_eq!(after[3].2, "N-BK7");
    // 玉の中を空気にすると、元の分け方に近い形（面の並び 4 つ分の面）に戻る
    c.glass_out_of_lens(1, 0).unwrap();
    assert!(c.elems().iter().all(|p| p.kind() == ElemKind::Surfaces));
    let back = rows(&c);
    for (a, b) in back.iter().zip(&before) {
        assert_eq!((a.0, a.1, &a.2), (b.0, b.1, &b.2));
    }
}

/// 貼り合わせの玉の間を空気にすると 2 つの玉に分かれる。ソルブは分けた先の面へ移る
#[test]
fn cemented_splits_into_two_lenses() {
    let mut c = base();
    let mut p = Pick::new(ElemKind::Lens);
    p.set_lens_rows(&[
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
    p.ops_mut()
        .unwrap()
        .push(SurfaceOp::AddSolve(lensbench_project::edit_ops::SolveOp {
            surface: BlockRef::Sys(Ref::Index(2)),
            other: None,
            kind: Some("marginal_height".into()),
            value: None,
            param: None,
            macro_ref: None,
        }));
    c.set_elems(vec![p]);
    c.set_air_after(0, 40.0);
    c.glass_out_of_lens(0, 1).unwrap();
    let kinds: Vec<_> = c.elems().iter().map(|p| p.kind()).collect();
    assert_eq!(kinds, [ElemKind::Lens, ElemKind::Surfaces]);
    assert_eq!(c.air_after(0), 2.0);
    // 2 枚目は面 1 つ（ガラスの無い出口）なので面の並び。ソルブは面 2 → 2 つ目の面 0
    assert!(
        matches!(&c.elems()[1].ops()[0], SurfaceOp::AddSolve(o) if o.surface == BlockRef::Sys(Ref::Index(0)))
    );
}

/// ほかの要素から面を指されている要素は分けない
#[test]
fn referred_elements_are_not_split() {
    let mut c = base();
    *c.elem_mut(0).id_mut() = "S".into();
    let mut q = Pick::new(ElemKind::Surfaces);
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
    c.push_elem(q);
    assert!(c.glass_into_surfaces(0, 0, "N-BK7").is_err());
    assert_eq!(c.elems().len(), 2);
}

/// 視野の条件（`fields.solve`）が面を指している要素も分けない（組合せと文書の道の両方）
#[test]
fn elements_named_by_the_field_solve_are_not_split() {
    let mut c = base();
    *c.elem_mut(0).id_mut() = "S".into();
    let face = lensbench_project::edit_ops::BlockFace {
        block: "S".into(),
        surface: 0,
        coordbrk: false,
        back: false,
        pass: 0,
    };
    let solve = lensbench_project::FieldSolveSpec::Position {
        surface: lensbench_project::SurfAt::Block(face),
    };
    let mut p = lensbench_project::Project::from_json(&c.project().to_string()).unwrap();
    p.fields.solve = Some(solve.clone());
    c.sys.fields.solve = Some(solve);
    assert!(c.glass_into_surfaces(0, 0, "N-BK7").is_err());
    let r = lensbench_combo::combo_reshape::reshape_doc(&p, "S", 0, "N-BK7", false);
    assert!(matches!(r, Some(Err(_))), "{r:?}");
}
