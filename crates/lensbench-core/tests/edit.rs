//! 系の編集: 面の挿入・削除・種類と材料の変更、ピックアップとソルブの付け外し、マルチコンフィグの表。

use crate::common::root;
use lensbench_core::edit::surf_type_parse;
use lensbench_core::param::{Kind, Param};
use lensbench_core::pickup::Pickup;
use lensbench_core::solves::{Solve, SolveKind};
use lensbench_core::surface::{Aperture, SurfType, Surface};
use lensbench_core::system::{Aiming, ApertureKind, Field, FieldNorm, FieldSel, FieldType};
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};
use std::collections::HashMap;

fn load(name: &str) -> System {
    zmx::load_with(
        &root().join("tests/refs").join(name).join("system.zmx"),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap()
}

fn grid() -> (Vec<f64>, Vec<f64>) {
    let mut px = Vec::new();
    let mut py = Vec::new();
    for i in 0..7 {
        for j in 0..7 {
            let (x, y) = (i as f64 / 3.0 - 1.0, j as f64 / 3.0 - 1.0);
            if x * x + y * y <= 1.0 {
                px.push(x);
                py.push(y);
            }
        }
    }
    (px, py)
}

/// 全視野・全波長の像面での光線（位置・方向・光路長・止まり）
fn rays(s: &System) -> Vec<f64> {
    let (px, py) = grid();
    let mut out = Vec::new();
    for f in 0..s.fields.len() {
        for w in 0..s.wavelengths.len() {
            let t = s
                .try_trace(FieldSel::Index(f), &px, &py, Some(w), None, false)
                .unwrap();
            for r in &t.rays {
                out.extend(r.xyz.iter().chain(&r.lmn));
                out.push(r.opl);
                out.push(r.status.code() as f64);
                out.push(r.vig as f64);
            }
        }
    }
    out
}

fn same_bits(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

fn close(a: &[f64], b: &[f64], tol: f64) -> f64 {
    assert_eq!(a.len(), b.len());
    let mut m: f64 = 0.0;
    for (x, y) in a.iter().zip(b) {
        if x.is_nan() && y.is_nan() {
            continue;
        }
        m = m.max((x - y).abs());
    }
    assert!(m <= tol, "最大差 {m:e} > {tol:e}");
    m
}

fn surf(t: f64) -> Surface {
    Surface {
        t,
        ..Default::default()
    }
}

/// 物体（無限遠）・絞り・像面だけの系
fn empty() -> System {
    let mut sf = vec![surf(f64::INFINITY), surf(10.0), surf(0.0)];
    sf[1].stop = true;
    System::new(
        sf,
        vec![0.4861, 0.5876, 0.6563],
        vec![1.0; 3],
        1,
        vec![Field::xy(0.0, 0.0), Field::xy(0.0, 1.0)],
        FieldType::Angle,
        FieldNorm::Radial,
        (ApertureKind::Epd, 10.0),
        false,
        Aiming::Off,
        HashMap::new(),
    )
    .unwrap()
}

/// 何も変えない編集は、読み込んだ系の追跡を変えない（全部の照合系）
#[test]
fn noop_edit_keeps_bits() {
    let mut n = 0;
    for e in std::fs::read_dir(root().join("tests/refs")).unwrap() {
        let name = e.unwrap().file_name().into_string().unwrap();
        if !root()
            .join("tests/refs")
            .join(&name)
            .join("system.zmx")
            .exists()
        {
            continue;
        }
        let s = load(&name);
        let mut t = s.clone();
        t.edit(|_| Ok(())).unwrap();
        for j in 0..s.surfaces.len() {
            let (a, b) = (s.n(j), t.n(j));
            assert!(same_bits(a, b), "{name} 面 {j}: 屈折率 {a:?} {b:?}");
        }
        assert!(same_bits(&rays(&s), &rays(&t)), "{name}");
        n += 1;
    }
    assert!(n >= 30, "{n}");
}

/// 空気中に厚さ 0 の平面を入れても追跡は変わらず、消すと元とビット一致
#[test]
fn insert_and_delete_dummy() {
    for name in ["A0", "A3", "B0", "C0"] {
        let s = load(name);
        let r0 = rays(&s);
        // 後ろが空気の面の後に入れる
        let j = (1..s.image())
            .find(|&j| s.n(j).iter().all(|&x| x == 1.0) && !s.surfaces[j].is_mirror())
            .unwrap();
        let mut t = s.clone();
        t.insert_surface(j + 1, surf(0.0)).unwrap();
        assert_eq!(t.surfaces.len(), s.surfaces.len() + 1);
        assert_eq!(t.stop(), s.stop() + usize::from(s.stop() > j));
        close(&r0, &rays(&t), 1e-9);
        let notes = t.delete_surface(j + 1).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert!(same_bits(&r0, &rays(&t)), "{name}");
    }
}

/// 何もない系に単レンズを組む: 近軸の焦点距離がレンズの式と合い、厚さのソルブで像面が近軸の焦点に来る
#[test]
fn build_singlet() {
    let mut s = empty();
    // 絞りの後ろに 2 面（前面 R=50、後面 R=-50、厚さ 5、n=1.5 分散なし）
    let mut a = surf(5.0);
    a.c = 1.0 / 50.0;
    a.mat = "1.5,0".into();
    a.semi = 8.0;
    let mut b = surf(40.0);
    b.c = -1.0 / 50.0;
    s.insert_surface(2, a).unwrap();
    s.insert_surface(3, b).unwrap();
    assert_eq!(s.surfaces.len(), 5);
    assert_eq!(s.n(2), vec![1.5; 3]);
    assert_eq!(s.n(3), vec![1.0; 3]);
    let (n, r1, r2, d) = (1.5_f64, 50.0, -50.0, 5.0);
    let p = (n - 1.0) * (1.0 / r1 - 1.0 / r2 + (n - 1.0) * d / (n * r1 * r2));
    let efl = s.paraxial().efl;
    assert!((efl - 1.0 / p).abs() < 1e-9, "{efl} {}", 1.0 / p);
    // 像面の手前の厚さを近軸のマージナル光線の高さ 0 で解く
    s.add_solve(Solve {
        surf: 3,
        kind: SolveKind::MarginalHeight { height: 0.0 },
    })
    .unwrap();
    let t = s
        .try_trace(FieldSel::Index(0), &[0.0], &[0.1], Some(1), None, false)
        .unwrap();
    let y = t.rays[0].xyz[1];
    assert!(y.abs() < 1e-3, "{y}");
    // 解いた厚さはパラメータで変えられない、外せば変えられる
    let th = Param::new(3, Kind::Thick);
    assert!(s.with_params(&[(th, 40.0)]).is_err());
    s.remove_solve(3, Kind::Thick).unwrap();
    s.set_param(th, 40.0).unwrap();
    // 材料をガラス名に: 無ければエラー、カタログを足せば読める
    assert!(s.set_material(2, "N-BK7").is_err());
    let miss = s.add_glass_catalogs(&["SCHOTT".into()], &[root().join("tests/glass")]);
    assert!(miss.is_empty(), "{miss:?}");
    s.set_material(2, "N-BK7").unwrap();
    assert!((s.n(2)[1] - 1.5168).abs() < 1e-3, "{:?}", s.n(2));
    // 鏡にすると後ろの媒質は前の媒質（空気）
    s.set_material(3, "MIRROR").unwrap();
    assert!(s.surfaces[3].is_mirror());
    assert_eq!(s.n(3), s.n(2));
    s.set_material(3, "").unwrap();
    assert_eq!(s.n(3), vec![1.0; 3]);
    // 開口・膜
    s.set_aperture(
        2,
        Aperture::Circular {
            min: 0.0,
            max: 3.0,
            dx: 0.0,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        },
    )
    .unwrap();
    let t = s
        .try_trace(FieldSel::Index(0), &[0.0], &[1.0], Some(1), None, false)
        .unwrap();
    assert!(t.rays[0].vig != 0 || t.rays[0].status.surf().is_some());
    s.set_coating(2, "AR").unwrap();
    assert_eq!(s.surfaces[2].coat, "AR");
}

/// ピックアップを付けると先が元に追従し、元の面を消すと外れて説明が返る
#[test]
fn pickups_follow_and_renumber() {
    let mut s = empty();
    let mut a = surf(5.0);
    a.c = 0.02;
    a.mat = "1.5,0".into();
    s.insert_surface(2, a).unwrap();
    s.insert_surface(3, surf(40.0)).unwrap();
    s.add_pickup(Pickup::new(3, 2, Kind::Curv, -1.0, 0.0))
        .unwrap();
    assert_eq!(s.surfaces[3].c, -0.02);
    s.set_param(Param::new(2, Kind::Curv), 0.03).unwrap();
    assert_eq!(s.surfaces[3].c, -0.03);
    // 前に面を入れると番号が付け替わる
    s.insert_surface(2, surf(1.0)).unwrap();
    assert_eq!((s.pickups[0].src, s.pickups[0].dst), (3, 4));
    s.set_param(Param::new(3, Kind::Curv), 0.01).unwrap();
    assert_eq!(s.surfaces[4].c, -0.01);
    // 外すと値は残り、もう追従しない
    s.remove_pickup(4, Kind::Curv).unwrap();
    s.set_param(Param::new(3, Kind::Curv), 0.02).unwrap();
    assert_eq!(s.surfaces[4].c, -0.01);
    // 付け直して元を消す
    s.add_pickup(Pickup::new(4, 3, Kind::Curv, 1.0, 0.0))
        .unwrap();
    let notes = s.delete_surface(3).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(s.pickups.is_empty());
    // 絞り・物体・像面は消せない
    assert!(s.delete_surface(s.stop()).is_err());
    assert!(s.delete_surface(0).is_err());
    assert!(s.delete_surface(s.image()).is_err());
}

/// 面の前の傾き偏心（before0〜4）をピックアップの先にできる（倍率つき）。先に傾き偏心がなければ作り、
/// 面の後は「前を戻す」になる。パラメータで元を動かすと先も動き、微分の連鎖にも入る
#[test]
fn pickup_before_tilt() {
    let mut s = empty();
    s.insert_surface(2, surf(5.0)).unwrap();
    s.insert_surface(3, surf(40.0)).unwrap();
    // 元に値がないうちは先に作らない
    for i in 0..5u8 {
        s.add_pickup(Pickup::new(3, 2, Kind::Before(i), -1.0, 0.0))
            .unwrap();
    }
    assert!(s.surfaces[3].before.is_none());
    s.set_param(Param::new(2, Kind::Dx), 0.01).unwrap();
    s.set_param(Param::new(2, Kind::Ty), 0.5).unwrap();
    let b = s.surfaces[3].before.unwrap();
    assert_eq!(b.d, [-0.01, 0.0, 0.0, -0.5, 0.0]);
    assert_eq!(s.surfaces[3].after, lensbench_core::surface::After::Reverse);
    // with_params（元の系は変わらない）
    let t = s
        .with_params(&[
            (Param::new(2, Kind::Dy), 0.02),
            (Param::new(2, Kind::Tz), 1.0),
        ])
        .unwrap();
    assert_eq!(
        t.surfaces[3].before.unwrap().d,
        [-0.01, -0.02, 0.0, -0.5, -1.0]
    );
    assert_eq!(s.surfaces[3].before.unwrap().d[1], 0.0);
    // 先のパラメータはピックアップで決まる
    assert!(s.pickup_of(Param::new(3, Kind::Dx)).is_some());
    // 後の傾き偏心（after）も先にできる（面 4 の後 = 面 2 の前）
    s.insert_surface(4, surf(10.0)).unwrap();
    s.add_pickup(Pickup {
        from: Some(Kind::Before(0)),
        ..Pickup::new(4, 2, Kind::After(0), 1.0, 0.0)
    })
    .unwrap();
    s.set_param(Param::new(2, Kind::Dx), 0.03).unwrap();
    assert_eq!(s.surfaces[3].before.unwrap().d[0], -0.03);
    match s.surfaces[4].after {
        lensbench_core::surface::After::Tilt(t) => assert_eq!(t.d[0], 0.03),
        a => panic!("{a:?}"),
    }
}

/// 同じ面の前と後の両方をピックアップの先にしても、前を作るときに後を「前を戻す」にしない（後は後のピックアップで決まる）
#[test]
fn pickup_before_and_after_together() {
    use lensbench_core::surface::{After, Tilt};
    let mut s = empty();
    s.insert_surface(2, surf(5.0)).unwrap();
    s.insert_surface(3, surf(40.0)).unwrap();
    s.edit_raw(|p| {
        p.surfaces[2].before = Some(Tilt {
            d: [0.0; 5],
            order: 0,
        });
        p.surfaces[2].after = After::Tilt(Tilt {
            d: [0.0; 5],
            order: 1,
        });
        Ok(())
    })
    .unwrap();
    s.add_pickup(Pickup::new(3, 2, Kind::Before(0), 1.0, 0.0))
        .unwrap();
    s.add_pickup(Pickup::new(3, 2, Kind::After(0), 1.0, 0.0))
        .unwrap();
    s.set_param(Param::new(2, Kind::Dx), 0.01).unwrap();
    assert_eq!(s.surfaces[3].before.unwrap().d[0], 0.01);
    // 面 2 の後は 0 のまま（値 0 のうちは作らない）
    assert_eq!(s.surfaces[3].after, After::None);
    s.edit(|p| {
        if let After::Tilt(t) = &mut p.surfaces[2].after {
            t.d[0] = -0.02;
        }
        Ok(())
    })
    .unwrap();
    match s.surfaces[3].after {
        After::Tilt(t) => assert_eq!(t.d[0], -0.02),
        a => panic!("{a:?}"),
    }
}

/// 面の種類: 座標ブレークにすると材料・曲率が消え、媒質は前を引き継ぐ。戻すと材料（空気）から作る
#[test]
fn surface_type_change() {
    let mut s = empty();
    let mut a = surf(5.0);
    a.c = 0.02;
    a.mat = "1.5,0".into();
    s.insert_surface(2, a).unwrap();
    s.insert_surface(3, surf(2.0)).unwrap();
    s.set_surface_type(3, surf_type_parse("COORDBRK").unwrap())
        .unwrap();
    assert_eq!(s.n(3), vec![1.5; 3]);
    s.set_param(Param::new(3, Kind::Tx), 1.0).unwrap();
    s.set_surface_type(3, SurfType::Standard).unwrap();
    assert_eq!(s.surfaces[3].cb(), [0.0; 5]);
    assert_eq!(s.n(3), vec![1.0; 3]);
    // 形のデータの要る種類はエラー（.zmx から読む）
    assert!(s.set_surface_type(3, SurfType::GridSag).is_err());
    // 失敗した編集で系は変わらない
    assert_eq!(s.surfaces[3].typ(), SurfType::Standard);
    assert!(s.set_surface_type(s.stop(), SurfType::CoordBrk).is_err());
}

/// マルチコンフィグの表: 構成ごとの値を入れた系、面の挿入で行の面番号が付け替わる、消した面の行は外れる
#[test]
fn configs_table() {
    let mut s = empty();
    let mut a = surf(5.0);
    a.c = 0.02;
    a.mat = "1.5,0".into();
    s.insert_surface(2, a).unwrap();
    s.insert_surface(3, surf(40.0)).unwrap();
    let th = Param::new(3, Kind::Thick);
    assert!(s.set_config_row(th, vec![40.0, 45.0]).is_err());
    s.set_config_count(3).unwrap();
    s.set_config_row(th, vec![40.0, 45.0, 50.0]).unwrap();
    s.set_config_row(Param::new(2, Kind::Curv), vec![0.02, 0.02, 0.025])
        .unwrap();
    let c3 = s.config(3).unwrap();
    assert_eq!(c3.surfaces[3].t, 50.0);
    assert_eq!(c3.surfaces[2].c, 0.025);
    assert_eq!(c3.configs().unwrap().active, 3);
    assert_eq!(c3.config(1).unwrap().surfaces[3].t, 40.0);
    assert!(s.config(4).is_err());
    // 面を前に入れると行の面が付け替わる
    s.insert_surface(1, surf(1.0)).unwrap();
    let rows = &s.configs().unwrap().rows;
    assert_eq!(rows[0].param, Param::new(4, Kind::Thick));
    assert_eq!(s.config(2).unwrap().surfaces[4].t, 45.0);
    // 面を消すとその行は外れる
    let notes = s.delete_surface(4).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(s.configs().unwrap().rows.len(), 1);
    // 今の構成が無くなるまで減らすと構成 1 の値が入る
    let mut c3 = s.config(3).unwrap();
    assert_eq!(c3.surfaces[3].c, 0.025);
    c3.set_config_count(2).unwrap();
    assert_eq!(c3.configs().unwrap().active, 1);
    assert_eq!(c3.surfaces[3].c, 0.02);
    // 構成の数を減らす・1 にすると表が消える
    s.set_config_count(2).unwrap();
    assert_eq!(s.configs().unwrap().rows[0].values.len(), 2);
    s.set_config_count(1).unwrap();
    assert!(s.configs().is_none());
}

/// マルチコンフィグの表の系の値の行（波長・重み・主波長・開口・視野）: 構成の系に入り、範囲の外の値と物点の移動はエラー
#[test]
fn configs_system_values() {
    let mut s = empty();
    s.set_config_count(2).unwrap();
    let sys = Param::system;
    s.set_config_row(sys(Kind::Aper), vec![10.0, 20.0]).unwrap();
    s.set_config_row(sys(Kind::Primary), vec![2.0, 1.0])
        .unwrap();
    s.set_config_row(sys(Kind::WaveW(0)), vec![1.0, 3.0])
        .unwrap();
    s.set_config_row(sys(Kind::Wave(0)), vec![0.4861, 0.45])
        .unwrap();
    s.set_config_row(sys(Kind::FieldY(1)), vec![1.0, 2.0])
        .unwrap();
    s.set_config_row(sys(Kind::FieldX(1)), vec![0.0, 0.5])
        .unwrap();
    s.set_config_row(sys(Kind::FieldW(1)), vec![1.0, 0.5])
        .unwrap();
    let c2 = s.config(2).unwrap();
    assert_eq!(c2.aperture.1, 20.0);
    assert_eq!(c2.paraxial().epd, 20.0);
    assert_eq!(c2.primary, 0);
    assert_eq!(c2.weights[0], 3.0);
    assert_eq!(c2.wavelengths[0], 0.45);
    assert_eq!(
        (c2.fields[1].x, c2.fields[1].y, c2.fields[1].w),
        (0.5, 2.0, 0.5)
    );
    let c1 = c2.config(1).unwrap();
    assert_eq!((c1.aperture.1, c1.primary, c1.fields[1].y), (10.0, 1, 1.0));
    for p in ["aper", "primary", "wwt1", "fx2", "fy2", "fwt2"] {
        assert_eq!(s.param(p).unwrap().name(), p);
    }
    // 範囲の外
    assert!(s
        .set_config_row(sys(Kind::Primary), vec![1.0, 4.0])
        .is_err());
    assert!(s
        .set_config_row(sys(Kind::Primary), vec![1.0, 1.5])
        .is_err());
    assert!(s.set_config_row(sys(Kind::Aper), vec![10.0, 0.0]).is_err());
    assert!(s
        .set_config_row(sys(Kind::FieldY(2)), vec![1.0, 2.0])
        .is_err());
    assert!(s.set_config_row(sys(Kind::ObjX), vec![0.0, 1.0]).is_err());
}

/// 面の材料の行（名前の値）。構成ごとの系はその材料になり、面の表で変えた材料は今の構成の列に入る
#[test]
fn configs_material_rows() {
    let mut s = empty();
    s.insert_surface(2, surf(5.0)).unwrap();
    s.set_config_count(3).unwrap();
    let names: Vec<String> = ["1.5,60", "1.6,40", "1.5,60"].map(String::from).into();
    s.set_config_materials(2, &names).unwrap();
    let c = s.configs().unwrap();
    assert_eq!(c.rows[0].names, ["1.5,60", "1.6,40"]);
    assert_eq!(c.rows[0].values, [0.0, 1.0, 0.0]);
    let n = |s: &System| s.surfaces[2].mat.name();
    assert_eq!(
        n(&s.config(2).unwrap()),
        n(&s.config(2).unwrap().config(2).unwrap())
    );
    assert_ne!(n(&s.config(1).unwrap()), n(&s.config(2).unwrap()));
    // 数の値・最適化の変数にはできない
    let p = Param::new(2, Kind::Material);
    assert!(p.kind.is_table_only());
    assert!(s.set_config_row(p, vec![0.0; 3]).is_err());
    assert!(s.get_param(p).is_err());
    // 面の表で材料を変えると今の構成の列に入る（無い名前は足す）
    s.set_material(2, "1.7,30").unwrap();
    s.sync_active_config();
    let r = &s.configs().unwrap().rows[0];
    assert_eq!(r.name_at(1).unwrap(), "1.7,30");
    assert_eq!(r.name_at(3).unwrap(), "1.5,60");
    // 構成を減らして 1 つにすると、残った構成の材料が系に入る
    let mut t = s.clone();
    t.remove_config(1).unwrap();
    t.remove_config(1).unwrap();
    assert!(t.configs().is_none());
    assert_eq!(n(&t), "1.5,60");
}

/// 温度・気圧・アフォーカル・アポダイゼーション・光線エイミング・OPD の基準もマルチコンフィグの行にできる
#[test]
fn configs_environment_and_settings() {
    use lensbench_core::pupil::Apodization;
    use lensbench_core::system::Aiming;
    let mut s = empty();
    s.set_config_count(3).unwrap();
    let sys = Param::system;
    for (k, v) in [
        (Kind::Temp, [20.0, 40.0, -10.0]),
        (Kind::Pres, [1.0, 0.5, 2.0]),
        (Kind::Afocal, [0.0, 1.0, 0.0]),
        (Kind::ApodType, [0.0, 1.0, 2.0]),
        (Kind::Apod, [0.0, 1.5, 0.0]),
        (Kind::Aiming, [0.0, 1.0, 2.0]),
        (Kind::Ropd, [2.0, 1.0, 2.0]),
    ] {
        s.set_config_row(sys(k), v.to_vec()).unwrap();
        assert_eq!(Kind::parse(&k.name()).unwrap(), k);
        assert!(k.is_system_value());
    }
    let c2 = s.config(2).unwrap();
    assert_eq!((c2.temperature, c2.pressure), (40.0, 0.5));
    assert!(c2.afocal);
    assert_eq!(c2.apodization, Apodization::Gaussian(1.5));
    assert_eq!(c2.aiming, Aiming::Paraxial);
    assert_eq!(c2.ropd, 1);
    let c3 = s.config(3).unwrap();
    assert_eq!(c3.apodization, Apodization::CosineCubed);
    assert_eq!(c3.aiming, Aiming::Real);
    assert_eq!(c3.get_param(sys(Kind::Temp)).unwrap(), -10.0);
    // 番号の外・整数でない値・負の気圧
    for (k, v) in [
        (Kind::Pres, -1.0),
        (Kind::Afocal, 0.5),
        (Kind::ApodType, 3.0),
        (Kind::Apod, -1.0),
        (Kind::Aiming, 1.5),
        (Kind::Ropd, 4.0),
    ] {
        assert!(
            s.set_config_row(sys(k), vec![0.0, v, 0.0]).is_err(),
            "{k:?}"
        );
    }
}

/// 面の前後の傾き偏心の値・順序と、開口の最小の半径・偏心・種類もマルチコンフィグの行にできる
#[test]
fn configs_surface_tilt_and_aperture() {
    use lensbench_core::surface::{After, Aperture};
    let mut s = empty();
    s.insert_surface(2, surf(5.0)).unwrap();
    s.set_config_count(2).unwrap();
    let p = |k| Param::new(2, k);
    // 傾き偏心の無い面に表で値を入れても、面の後は値 0 のまま（OpticStudio と同じ）
    s.set_config_row(p(Kind::Before(1)), vec![0.0, 0.3])
        .unwrap();
    s.set_config_row(p(Kind::BeforeOrder), vec![0.0, 1.0])
        .unwrap();
    s.set_config_row(p(Kind::After(2)), vec![0.0, -0.4])
        .unwrap();
    let c2 = s.config(2).unwrap();
    let d = &c2.surfaces[2];
    assert_eq!(d.before.unwrap().d[1], 0.3);
    assert_eq!(d.before.unwrap().order, 1);
    assert!(matches!(d.after, After::Tilt(t) if t.d[2] == -0.4));
    assert!(s.config(1).unwrap().surfaces[2].before.is_none());
    assert!(Kind::Before(0).is_table_only() && Kind::ApType.is_table_only());
    // 開口: 円形の開口の面だけ。種類は 0〜2 の間で変え、半径はそのまま
    assert!(s.set_config_row(p(Kind::ApMin), vec![0.0, 1.0]).is_err());
    s.edit_raw(|rx| {
        rx.surfaces[2].ap = Aperture::Circular {
            min: 0.0,
            max: 3.0,
            dx: 0.0,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        };
        Ok(())
    })
    .unwrap();
    s.set_config_row(p(Kind::ApMin), vec![0.0, 1.0]).unwrap();
    s.set_config_row(p(Kind::ApDy), vec![0.0, 0.5]).unwrap();
    s.set_config_row(p(Kind::ApType), vec![1.0, 2.0]).unwrap();
    let c2 = s.config(2).unwrap();
    assert_eq!(
        c2.surfaces[2].ap,
        Aperture::Obsc {
            min: 1.0,
            max: 3.0,
            dx: 0.0,
            dy: 0.5
        }
    );
    assert!(s.set_config_row(p(Kind::ApType), vec![1.0, 4.0]).is_err());
    assert!(s
        .set_config_row(p(Kind::AfterOrder), vec![0.0, 2.0])
        .is_err());
}

/// モデルガラスの値・熱膨張係数・膜もマルチコンフィグの行にできる（モデルガラスの値はモデルガラスの面だけ、膜は名前の行）
#[test]
fn configs_model_glass_tce_and_coating() {
    let mut s = empty();
    s.insert_surface(2, surf(5.0)).unwrap();
    s.set_config_count(2).unwrap();
    let p = |k| Param::new(2, k);
    assert!(s.set_config_row(p(Kind::ModelNd), vec![1.5, 1.6]).is_err());
    s.set_material(2, "1.5,60,0.001").unwrap();
    s.set_config_row(p(Kind::ModelNd), vec![1.5, 1.6]).unwrap();
    s.set_config_row(p(Kind::ModelVd), vec![60.0, 40.0])
        .unwrap();
    s.set_config_row(p(Kind::ModelDpgf), vec![0.001, -0.002])
        .unwrap();
    s.set_config_row(p(Kind::Tce), vec![0.0, 7.5]).unwrap();
    assert!(s.set_config_row(p(Kind::ModelNd), vec![1.5, 0.0]).is_err());
    let c2 = s.config(2).unwrap();
    assert_eq!(c2.surfaces[2].mat.name(), "1.6,40,-0.002");
    assert_eq!(c2.surfaces[2].tce, 7.5);
    assert!(c2.n(2)[0] > s.config(1).unwrap().n(2)[0]);
    assert_eq!(s.config(1).unwrap().surfaces[2].mat.name(), "1.5,60,0.001");
    for k in [
        Kind::ModelNd,
        Kind::ModelVd,
        Kind::ModelDpgf,
        Kind::Tce,
        Kind::Coating,
    ] {
        assert_eq!(k.is_table_only(), !k.is_model_glass(), "{k:?}");
        assert_eq!(Kind::parse(&k.name()).unwrap(), k);
    }
    // 膜は名前で（空は膜なし）。数の行にはできない
    assert!(s.set_config_row(p(Kind::Coating), vec![0.0, 1.0]).is_err());
    s.set_config_coatings(2, &["".into(), "AR".into()]).unwrap();
    assert_eq!(s.config(2).unwrap().surfaces[2].coat, "AR");
    assert_eq!(s.config(1).unwrap().surfaces[2].coat, "");
    // 面の表で膜を変えると今の構成の列に入る
    s.set_coating(2, "HEAR1").unwrap();
    s.sync_active_config();
    let r = s
        .configs()
        .unwrap()
        .rows
        .iter()
        .find(|r| r.is_coating())
        .unwrap();
    assert_eq!(r.name_at(1).unwrap(), "HEAR1");
    assert_eq!(r.name_at(2).unwrap(), "AR");
}

/// 視野のけられ係数もマルチコンフィグの行にできる（名前は vdx1・vdy1・vcx1・vcy1・van1 から）
#[test]
fn configs_field_vignetting() {
    let mut s = empty();
    s.set_config_count(2).unwrap();
    for (j, n) in ["vdx1", "vdy1", "vcx1", "vcy1", "van1"].iter().enumerate() {
        let k = Kind::parse(n).unwrap();
        assert_eq!(k, Kind::FieldVig(0, j as u8));
        assert_eq!(k.name(), *n);
        assert!(k.is_system_value());
        s.set_config_row(Param::system(k), vec![0.0, 0.1 * (j as f64 + 1.0)])
            .unwrap();
    }
    let f = s.config(2).unwrap().fields[0];
    assert_eq!(
        [f.vdx, f.vdy, f.vcx, f.vcy, f.van],
        [0.1, 0.2, 0.30000000000000004, 0.4, 0.5]
    );
    assert_eq!(s.config(1).unwrap().fields[0].van, 0.0);
    assert!(Kind::parse("vdx0").is_err());
    let nf = s.fields.len();
    assert!(s
        .set_config_row(Param::system(Kind::FieldVig(nf as u8, 0)), vec![0.0, 0.1])
        .is_err());
}

/// ソルブ・ピックアップの条件の値もマルチコンフィグの行にできる（名前は csp1・tsp1・psp1_n から）。ソルブもピックアップも無い面は断る
#[test]
fn configs_solve_values() {
    for (n, k) in [
        ("csp2", Kind::CurvSolve(1)),
        ("tsp3", Kind::ThickSolve(2)),
        ("psp2_4", Kind::ParmSolve(4, 1)),
    ] {
        assert_eq!(Kind::parse(n).unwrap(), k);
        assert_eq!(k.name(), n);
        assert!(k.is_table_only() && k.is_solve_value());
    }
    assert!(Kind::parse("tsp4").is_err() && Kind::parse("psp1_0").is_err());
    let mut s = empty();
    s.insert_surface(2, surf(5.0)).unwrap();
    s.set_config_count(2).unwrap();
    let p = |k| Param::new(2, k);
    assert!(s
        .set_config_row(p(Kind::ThickSolve(0)), vec![0.0, 0.1])
        .is_err());
    // 面 2 の厚さを面 1 の厚さのピックアップに（倍率・オフセットを構成で変える）
    s.add_pickup(Pickup::new(2, 1, Kind::Thick, 1.0, 0.0))
        .unwrap();
    let t1 = s.surfaces[1].t;
    s.set_config_row(p(Kind::ThickSolve(1)), vec![1.0, 2.0])
        .unwrap();
    s.set_config_row(p(Kind::ThickSolve(2)), vec![0.0, 0.5])
        .unwrap();
    assert_eq!(s.config(2).unwrap().surfaces[2].t, 2.0 * t1 + 0.5);
    assert_eq!(s.config(1).unwrap().surfaces[2].t, t1);
    // 元の面は別の面の番号だけ
    assert!(s
        .set_config_row(p(Kind::ThickSolve(0)), vec![1.0, 2.0])
        .is_err());
    assert!(s
        .set_config_row(p(Kind::ThickSolve(0)), vec![1.0, 1.5])
        .is_err());
}

/// 面の無視の行: 無視したガラスの面の後ろの鏡・像面の媒質は、無視しない前の面の媒質になる（ガラスのまま残らない）
#[test]
fn ignored_glass_does_not_leave_its_index_behind_a_mirror() {
    let mut s = empty();
    s.insert_surface(2, surf(5.0)).unwrap();
    s.insert_surface(3, surf(-5.0)).unwrap();
    s.set_material(2, "1.5,60").unwrap();
    s.set_material(3, "MIRROR").unwrap();
    s.set_config_count(2).unwrap();
    s.set_config_row(Param::new(2, Kind::Ignore), vec![0.0, 1.0])
        .unwrap();
    let n = |s: &System| (s.n(3)[0], s.n(4)[0]);
    let c2 = s.config(2).unwrap();
    assert!(n(&s).0 > 1.4 && n(&s).0 == n(&s).1);
    assert_eq!(n(&c2), (1.0, 1.0));
    assert_eq!(n(&c2.config(1).unwrap()), n(&s));
}

/// 開口の種類（OpticStudio の番号）と絞りの面もマルチコンフィグの行にできる
#[test]
fn configs_aperture_type_and_stop() {
    let mut s = empty();
    s.insert_surface(2, surf(5.0)).unwrap();
    s.set_config_count(2).unwrap();
    let sys = Param::system;
    s.set_config_row(sys(Kind::ApertureType), vec![0.0, 4.0])
        .unwrap();
    s.set_config_row(sys(Kind::Stop), vec![1.0, 2.0]).unwrap();
    s.set_config_row(sys(Kind::FieldType), vec![0.0, 2.0])
        .unwrap();
    let c2 = s.config(2).unwrap();
    assert_eq!(c2.field_type, FieldType::ParH);
    assert_eq!(c2.aperture.0, ApertureKind::Pwfn);
    assert_eq!(c2.stop(), 2);
    assert_eq!(c2.surfaces.iter().filter(|d| d.stop).count(), 1);
    let c1 = c2.config(1).unwrap();
    assert_eq!((c1.aperture.0, c1.stop()), (ApertureKind::Epd, 1));
    s.set_config_row(Param::new(2, Kind::Semi), vec![3.0, 4.0])
        .unwrap();
    s.set_config_row(Param::new(2, Kind::Ignore), vec![0.0, 1.0])
        .unwrap();
    let c2 = s.config(2).unwrap();
    assert_eq!(
        (c2.surfaces[2].semi, c2.surfaces[2].semi_auto),
        (4.0, false)
    );
    assert!(c2.surfaces[2].ignore && !c2.config(1).unwrap().surfaces[2].ignore);
    // 開口の最大の半径は円形の開口・遮蔽の面だけ
    assert!(s
        .set_config_row(Param::new(2, Kind::ApMax), vec![3.0, 4.0])
        .is_err());
    s.set_aperture(
        2,
        lensbench_core::surface::Aperture::Circular {
            min: 0.0,
            max: 3.0,
            dx: 0.0,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        },
    )
    .unwrap();
    s.set_config_row(Param::new(2, Kind::ApMax), vec![3.0, 2.5])
        .unwrap();
    let c2 = s.config(2).unwrap();
    assert!(matches!(
        c2.surfaces[2].ap,
        lensbench_core::surface::Aperture::Circular { max, .. } if max == 2.5
    ));
    assert!(s
        .set_config_row(Param::new(2, Kind::ApMax), vec![3.0, -1.0])
        .is_err());
    // 半直径・面の無視は最適化の変数にできない（表の行だけ）
    assert!(Kind::Semi.is_table_only() && Kind::Ignore.is_table_only());
    for p in ["atype", "stop", "ftype"] {
        assert_eq!(s.param(p).unwrap().name(), p);
    }
    // 番号の外・整数でない値・物体面と像面は絞りにできない
    assert!(s
        .set_config_row(sys(Kind::ApertureType), vec![0.0, 6.0])
        .is_err());
    assert!(s.set_config_row(sys(Kind::Stop), vec![1.0, 1.5]).is_err());
    assert!(s.set_config_row(sys(Kind::Stop), vec![1.0, 3.0]).is_err());
    assert!(s.set_config_row(sys(Kind::Stop), vec![0.0, 1.0]).is_err());
    assert!(s
        .set_config_row(Param::new(2, Kind::Ignore), vec![0.0, 0.5])
        .is_err());
    assert!(s
        .set_config_row(Param::new(0, Kind::Ignore), vec![0.0, 1.0])
        .is_err());
    assert!(s
        .set_config_row(Param::new(2, Kind::Semi), vec![1.0, -1.0])
        .is_err());
    assert!(s
        .set_config_row(sys(Kind::FieldType), vec![0.0, 4.0])
        .is_err());
}

/// 名前で面の値を変える: ピックアップ・ソルブで決まる値はエラー、値の読み出しと往復
#[test]
fn surface_fields_by_name() {
    use lensbench_core::edit::SurfValue::*;
    let mut s = empty();
    s.insert_surface(2, surf(5.0)).unwrap();
    s.insert_surface(3, surf(40.0)).unwrap();
    s.set_surface_fields(
        2,
        &[
            ("r".into(), Num(50.0)),
            ("material".into(), Text("1.6,0".into())),
            ("comment".into(), Text("L1 front".into())),
            ("semi".into(), Num(6.0)),
        ],
    )
    .unwrap();
    assert_eq!(s.surfaces[2].c, 0.02);
    assert_eq!(s.n(2), vec![1.6; 3]);
    assert_eq!(s.find_surface("L1 front").unwrap(), 2);
    s.set_surface_fields(2, &[("dn".into(), Num(0.01))])
        .unwrap();
    assert!((s.n(2)[0] - 1.61).abs() < 1e-15);
    // 材料を変えても dn は残る
    s.set_surface_fields(2, &[("material".into(), Text("1.5,0".into()))])
        .unwrap();
    assert!((s.n(2)[0] - 1.51).abs() < 1e-15);
    let f = s.surface_fields(2).unwrap();
    assert!(f.contains(&("material", Text("1.5,0".into()))));
    // 機械半径（数で固定、auto で自動。読む値は玉の半径）とチップゾーン
    s.set_surface_fields(2, &[("mech".into(), Num(100.0)), ("chip".into(), Num(0.5))])
        .unwrap();
    let f = s.surface_fields(2).unwrap();
    assert!(f.contains(&("mech", Num(100.0))));
    assert!(f.contains(&("mech_auto", Bool(false))));
    assert!(f.contains(&("chip", Num(0.5))));
    s.set_surface_fields(2, &[("mech".into(), Text("auto".into()))])
        .unwrap();
    assert_eq!(s.surfaces[2].mech_semi, None);
    assert!(s
        .set_surface_fields(2, &[("chip".into(), Num(-1.0))])
        .is_err());
    s.set_surface_fields(2, &[("chip".into(), Num(0.0))])
        .unwrap();
    assert!(s
        .set_surface_fields(2, &[("nope".into(), Num(1.0))])
        .is_err());
    s.add_pickup(Pickup::new(3, 2, Kind::Curv, -1.0, 0.0))
        .unwrap();
    assert!(s.set_surface_fields(3, &[("c".into(), Num(0.1))]).is_err());
    // dn・semi・面タイプのパラメータもピックアップ先なら拒む
    s.add_pickup(Pickup::new(3, 2, Kind::Semi, 1.0, 0.0))
        .unwrap();
    assert!(s
        .set_surface_fields(3, &[("semi".into(), Num(4.0))])
        .is_err());
    assert!(s.set_surface_fields(3, &[("dn".into(), Num(0.0))]).is_ok());
    // 種類を変えて座標ブレークの値を入れる
    s.insert_surface(4, surf(0.0)).unwrap();
    s.set_surface_fields(
        4,
        &[
            ("type".into(), Text("COORDBRK".into())),
            ("cb".into(), Nums(vec![0.0, 0.1, 1.0, 0.0, 0.0])),
        ],
    )
    .unwrap();
    assert_eq!(s.surfaces[4].typ(), SurfType::CoordBrk);
    assert_eq!(s.surfaces[4].cb()[1], 0.1);
}

/// 値が有限にならないピックアップ（無限遠の物体距離から）は付けられない
#[test]
fn pickup_must_be_finite() {
    let mut s = empty();
    let p = Pickup::new(1, 0, Kind::Thick, 0.0, 2.0);
    assert!(s.add_pickup(p).is_err());
    assert!(s.pickups.is_empty());
}

/// 曲率のソルブ: 別の面の番号も付け替わり、曲率は名前でも変えられない。厚さと曲率のソルブは別に持てる
#[test]
fn curvature_solve_renumber() {
    let mut s = empty();
    let mut a = surf(5.0);
    a.c = 0.02;
    a.mat = "1.5,0".into();
    s.insert_surface(2, a).unwrap();
    s.insert_surface(3, surf(40.0)).unwrap();
    // 面 3 の曲率中心を面 2 の頂点に
    s.add_solve(Solve {
        surf: 3,
        kind: SolveKind::ConcentricSurface { other: 2 },
    })
    .unwrap();
    assert!(
        (s.surfaces[3].c - (-1.0 / 5.0)).abs() < 1e-12,
        "{}",
        s.surfaces[3].c
    );
    s.add_solve(Solve {
        surf: 3,
        kind: SolveKind::Position {
            other: 2,
            length: 45.0,
        },
    })
    .unwrap();
    assert_eq!(s.solves.len(), 2);
    assert!((s.surfaces[3].t - 40.0).abs() < 1e-12);
    use lensbench_core::edit::SurfValue::Num;
    assert!(s.set_surface_fields(3, &[("c".into(), Num(0.1))]).is_err());
    s.insert_surface(1, surf(1.0)).unwrap();
    let k: Vec<_> = s.solves.iter().map(|q| (q.surf, q.kind)).collect();
    assert!(
        k.contains(&(4, SolveKind::ConcentricSurface { other: 3 })),
        "{k:?}"
    );
    assert!(
        k.contains(&(
            4,
            SolveKind::Position {
                other: 3,
                length: 45.0
            }
        )),
        "{k:?}"
    );
    s.remove_solve(4, Kind::Thick).unwrap();
    assert_eq!(s.solves.len(), 1);
    // 参照先の面を消すとそのソルブは外れる
    let notes = s.delete_surface(3).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(s.solves.is_empty());
}

/// .zmx のマルチコンフィグで、同じ数を違う書き方（10 と 1.0E+01）にした行は構成で変わらない（表に入れない）
#[test]
fn configs_same_number_other_spelling() {
    let txt = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\nSURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\nSURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n\
MNUM 2 1\nTHIC 1 1 10 0 0 0 1 1 1 0 0 \"\" 0\nTHIC 1 2 1.0E+01 0 0 0 1 1 1 0 0 \"\" 0\nAPER 0 1 10 0 0 0 1 1 1 0 0 \"\" 0\nAPER 0 2 12 0 0 0 1 1 1 0 0 \"\" 0\n";
    let raw = lensbench_formats::zmx::parse_text(txt).unwrap();
    let s = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
    let names: Vec<String> = s
        .configs()
        .unwrap()
        .rows
        .iter()
        .map(|r| r.param.name())
        .collect();
    assert_eq!(names, ["aper"]);
}

/// マルチコンフィグの FLTP: 経緯儀の角度（4）は角度（0）として表に読む。レンズ単位が mm でなく、角度と高さが構成で入れ替わるとき、
/// 高さの視野は構成ごとの種類で換算し、行の無い視野（元の種類で換算した XFLN・YFLN を使う）があれば断る
#[test]
fn configs_field_type_rows() {
    let head = |unit: &str, fields: &str| {
        format!(
            "VERS 260327 42\nMODE SEQ\nUNIT {unit} X W X CM MR CPMM\nENPD 1\nFTYP 0 0 2 1 0 0 0\nYFLN 0 {fields}\nFWGN 1 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\nSURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\nSURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\nMNUM 2 1\n"
        )
    };
    let load = |txt: &str| {
        let raw = lensbench_formats::zmx::parse_text(txt).unwrap();
        lensbench_formats::zmx::build(&raw, &Default::default(), &[], None)
    };
    // 経緯儀の角度
    let t =
        head("MM", "5") + "FLTP 0 1 0 0 0 0 1 1 1 0 0 \"\" 0\nFLTP 0 2 4 0 0 0 1 1 1 0 0 \"\" 0\n";
    let s = load(&t).unwrap();
    assert!(
        s.configs().is_none_or(|c| c.rows.is_empty()),
        "{:?}",
        s.configs()
    );
    // インチ: 構成 2 は近軸像高、視野 2 の行があれば 25.4 倍
    let rows = "FLTP 0 1 0 0 0 0 1 1 1 0 0 \"\" 0\nFLTP 0 2 2 0 0 0 1 1 1 0 0 \"\" 0\n\
YFIE 2 1 5 0 0 0 1 1 1 0 0 \"\" 0\nYFIE 2 2 2 0 0 0 1 1 1 0 0 \"\" 0\n";
    let s = load(&(head("IN", "5") + rows)).unwrap();
    let c2 = s.config(2).unwrap();
    assert_eq!(c2.field_type, FieldType::ParH);
    assert!((c2.fields[1].y - 50.8).abs() < 1e-12, "{}", c2.fields[1].y);
    assert_eq!(s.config(1).unwrap().fields[1].y, 5.0);
    // 行の無い視野があれば断る
    let rows = "FLTP 0 1 0 0 0 0 1 1 1 0 0 \"\" 0\nFLTP 0 2 1 0 0 0 1 1 1 0 0 \"\" 0\n";
    let e = load(&(head("IN", "5") + rows)).unwrap_err().to_string();
    assert!(
        e.contains("FLTP switches between angles and heights"),
        "{e}"
    );
}

/// 物体側の開きが 90° 以上になる開口は断る（縁の光線が無く、入射瞳径が NaN になる）
#[test]
fn an_object_side_aperture_beyond_90_degrees_is_refused() {
    let of = |kind, v| {
        let mut sf = vec![surf(10.0), surf(10.0), surf(0.0)];
        sf[1].stop = true;
        System::new(
            sf,
            vec![0.5876],
            vec![1.0],
            0,
            vec![Field::xy(0.0, 0.0)],
            FieldType::ObjH,
            FieldNorm::Radial,
            (kind, v),
            false,
            Aiming::Off,
            HashMap::new(),
        )
    };
    for (kind, v) in [
        (ApertureKind::Na, 1.0),
        (ApertureKind::Na, 1.2),
        (ApertureKind::Na, 10.0),
        (ApertureKind::Na, f64::NAN),
        (ApertureKind::Cone, 90.0),
    ] {
        let e = of(kind, v).err().unwrap().to_string();
        assert!(e.contains("must be less than"), "{e}");
    }
    for (kind, v) in [(ApertureKind::Na, 0.95), (ApertureKind::Cone, 80.0)] {
        assert!(of(kind, v).unwrap().paraxial().epd.is_finite());
    }
}

/// 面の種類を Zernike に替えると項の無い形になり、係数・正規化半径を面の値で変えられる。Standard と Fringe の間では、
/// 係数を新しい順に書き直して同じ形のままにする。Zernike でない種類に替えると項は消える
#[test]
fn zernike_terms_are_surface_values() {
    use lensbench_core::edit::SurfValue as V;
    use lensbench_core::freeform::sag_xy;
    let mut s = load("A0");
    let j = (1..s.image())
        .find(|&j| s.surfaces[j].typ() == SurfType::Standard && s.surfaces[j].semi > 1.0)
        .unwrap();
    let (c, semi) = (s.surfaces[j].c, s.surfaces[j].semi);
    let get = |s: &System, k: &str| {
        let f = s.surface_fields(j).unwrap();
        f.into_iter().find(|x| x.0 == k).map(|x| x.1)
    };
    let plain = sag_xy(&s.surfaces[j], 1.0, 0.5).0;
    assert!(get(&s, "zern_coef").is_none());
    s.set_surface_type(j, SurfType::ZernikeFringe).unwrap();
    assert_eq!(s.surfaces[j].c, c);
    assert_eq!(get(&s, "zern_norm"), Some(V::Num(semi)));
    assert_eq!(sag_xy(&s.surfaces[j], 1.0, 0.5).0, plain);

    let coef = vec![0.0, 1e-3, 0.0, 2e-3, -1e-3, 5e-4, 3e-4, 0.0, 1e-4];
    let set = |s: &mut System, k: &str, v: V| s.set_surface_fields(j, &[(k.to_string(), v)]);
    set(&mut s, "zern_coef", V::Nums(coef.clone())).unwrap();
    set(&mut s, "zern_norm", V::Num(6.0)).unwrap();
    set(&mut s, "zern_dx", V::Num(0.2)).unwrap();
    assert!(set(&mut s, "zern_norm", V::Num(0.0)).is_err());
    assert!(set(&mut s, "zern_coef", V::Nums(vec![0.0; 38])).is_err());
    let at = [(1.0, 0.5), (-0.7, 1.1), (0.3, -1.4)];
    let sags = |s: &System| at.map(|(x, y)| sag_xy(&s.surfaces[j], x, y).0);
    let fringe = sags(&s);
    // ρ cos θ・2ρ² − 1 の項: 値が式のとおり
    let r2 = |x: f64, y: f64| ((x - 0.2) * (x - 0.2) + y * y) / 36.0;
    set(&mut s, "zern_coef", V::Nums(vec![0.0, 0.0, 0.0, 2e-3])).unwrap();
    for ((x, y), z) in at.into_iter().zip(sags(&s)) {
        let base = lensbench_core::shape::sag(c, s.surfaces[j].k, &[], x * x + y * y).0;
        assert!((z - base - 2e-3 * (2.0 * r2(x, y) - 1.0)).abs() < 1e-14);
    }
    set(&mut s, "zern_coef", V::Nums(coef)).unwrap();

    s.set_surface_type(j, SurfType::ZernikeStd).unwrap();
    for (a, b) in fringe.iter().zip(sags(&s)) {
        assert!((a - b).abs() < 1e-14, "{a} {b}");
    }
    // Fringe に無い項（Z28 は 6 次の cos 6θ）があれば、黙って落とさずに断る
    let mut t = s.clone();
    let mut high = vec![0.0; 28];
    high[27] = 1e-4;
    set(&mut t, "zern_coef", V::Nums(high.clone())).unwrap();
    let e = t.set_surface_type(j, SurfType::ZernikeFringe).unwrap_err();
    assert!(e.to_string().contains("term 28"), "{e}");
    assert_eq!(get(&t, "zern_coef"), Some(V::Nums(high.clone())));
    // 種類を面の値として書くときも同じ（系の外で持つ像面も）。係数も一緒に書けば替えられる
    let typ = || ("type".to_string(), V::Text("FZERNSAG".into()));
    let new = ("zern_coef".to_string(), V::Nums(vec![0.0, 1e-3]));
    let e = t.set_surface_fields(j, &[typ()]).unwrap_err();
    assert!(e.to_string().contains("term 28"), "{e}");
    assert_eq!(get(&t, "zern_coef"), Some(V::Nums(high)));
    let mut end = t.surfaces[j].clone();
    assert!(lensbench_core::edit::set_end_surface_fields(&mut end, j, true, &[typ()]).is_err());
    t.set_surface_fields(j, &[typ(), new]).unwrap();
    assert_eq!(get(&t, "zern_coef"), Some(V::Nums(vec![0.0, 1e-3])));
    assert_eq!(get(&t, "zern_norm"), Some(V::Num(6.0)));

    s.set_surface_type(j, SurfType::Standard).unwrap();
    assert!(get(&s, "zern_coef").is_none());
    assert_eq!(sag_xy(&s.surfaces[j], 1.0, 0.5).0, plain);
    // Zernike でない面に係数は置けない
    assert!(set(&mut s, "zern_coef", V::Nums(vec![1.0])).is_err());
}
