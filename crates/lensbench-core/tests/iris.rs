//! 絞りを絞った系（`iris::stop_down`）: 同じ F 値を文書に書いた系と光線が一致し、レンズは開放のときのまま残る

use crate::common::root;
use lensbench_core::iris::{f_number, stop_down};
use lensbench_core::pupil::Apodization;
use lensbench_core::solves::{Solve, SolveKind};
use lensbench_core::system::{ApertureKind, FieldSel, RecSel, TraceOpts};
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};

fn load(name: &str) -> System {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root().join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap()
}

/// 開口だけを (kind, v) に書き換えた系（ほかの値はそのまま）
fn written(s: &System, kind: ApertureKind, v: f64) -> System {
    let mut t = s.clone();
    t.edit_raw(|p| {
        p.aperture = (kind, v);
        Ok(())
    })
    .unwrap();
    t
}

/// 全部の視野の像面の光線の位置と向き（届かない光線は None）
fn rays(s: &System) -> Vec<Option<[f64; 6]>> {
    let (px, py) = ([0.0, 0.0, 0.0, 0.7, -1.0], [0.0, 1.0, -1.0, 0.7, 0.0]);
    let mut out = Vec::new();
    for i in 0..s.fields.len() {
        let t = s
            .try_trace(
                FieldSel::Index(i),
                &px,
                &py,
                None,
                None,
                RecSel::from(false),
            )
            .unwrap();
        out.extend(t.rays.iter().map(|r| {
            let (a, b) = (r.xyz, r.lmn);
            r.status
                .is_ok()
                .then_some([a[0], a[1], a[2], b[0], b[1], b[2]])
        }));
    }
    out
}

fn same(a: &System, b: &System, what: &str) {
    for (x, y) in rays(a).iter().zip(&rays(b)) {
        match (x, y) {
            (Some(x), Some(y)) => {
                for (x, y) in x.iter().zip(y) {
                    assert!((x - y).abs() < 1e-9, "{what}: {x} と {y}");
                }
            }
            (None, None) => {}
            _ => panic!("{what}: 片方だけ届かない"),
        }
    }
}

#[test]
fn matches_the_same_f_number_written_in_the_document() {
    // 開口の種類ごと: 入射瞳径・像側 F 値・絞り径・近軸作動 F 値・物体側 NA・コーン角
    for name in ["A0", "A2", "A7", "A8", "A9", "B0", "B1", "B3"] {
        let s = load(name);
        let open = f_number(&s).unwrap();
        for stops in [1.0 / 3.0, 1.0, 2.0, 5.0] {
            let f = open * 2f64.powf(stops / 2.0);
            let mut t = s.clone();
            let r = stop_down(&mut t, f).unwrap();
            assert!(!r.clamped && r.f_number == f && r.open == open, "{name}");
            let now = f_number(&t).unwrap();
            assert!((now / f - 1.0).abs() < 1e-9, "{name}: {now} と {f}");
            let working = matches!(
                s.aperture.0,
                ApertureKind::Pwfn | ApertureKind::Na | ApertureKind::Cone
            );
            let kind = if working {
                ApertureKind::Pwfn
            } else {
                ApertureKind::FNum
            };
            same(&t, &written(&s, kind, f), &format!("{name} F{f}"));
        }
    }
}

#[test]
fn brighter_than_open_stays_open() {
    let s = load("A7");
    let mut t = s.clone();
    let r = stop_down(&mut t, 2.0).unwrap();
    assert!(r.clamped);
    assert_eq!((r.f_number, r.open), (r.open, f_number(&s).unwrap()));
    assert_eq!(t.aperture, s.aperture);
    assert_eq!(t.surfaces, s.surfaces);
    // 開放の F 値そのものは「止めた」ではない
    assert!(!stop_down(&mut t, r.open).unwrap().clamped);
    for bad in [0.0, -4.0, f64::NAN, f64::INFINITY] {
        assert!(stop_down(&mut t, bad).is_err());
    }
}

#[test]
fn lenses_keep_the_size_for_the_open_iris() {
    let s = load("A0");
    assert!(s.surfaces[1..].iter().all(|d| d.semi_auto));
    let mut t = s.clone();
    stop_down(&mut t, f_number(&s).unwrap() * 4.0).unwrap();
    for (a, b) in s.surfaces.iter().zip(&t.surfaces) {
        assert_eq!(a.semi, b.semi);
    }
    // この後の値の変更でも、絞った光線に合わせて小さくならない
    let p = t.param("2.t").unwrap();
    let u = t
        .with_params(&[(p, t.get_param(p).unwrap() + 0.01)])
        .unwrap();
    assert_eq!(u.surfaces[3].semi, s.surfaces[3].semi);
}

#[test]
fn a_solve_on_the_marginal_angle_does_not_bend_the_lens() {
    let mut s = load("A0");
    let last = s.image() - 1;
    // 最後の屈折面の曲率を、今の周辺光線の傾きで解く
    let j = (1..last).rev().find(|&j| s.surfaces[j].c != 0.0).unwrap();
    let angle = s.paraxial().marginal.1[j];
    s.edit(|p| {
        p.solves.push(Solve {
            surf: j,
            kind: SolveKind::MarginalAngle { angle },
        });
        Ok(())
    })
    .unwrap();
    let mut t = s.clone();
    let r = stop_down(&mut t, f_number(&s).unwrap() * 2.0).unwrap();
    assert_eq!(r.notes.len(), 1, "{:?}", r.notes);
    assert!((t.paraxial().efl - s.paraxial().efl).abs() < 1e-12);
    // 近軸像面までの間隔のように開口によらないソルブは残る
    let mut s = load("A0");
    s.edit(|p| {
        p.solves.push(Solve {
            surf: last,
            kind: SolveKind::MarginalHeight { height: 0.0 },
        });
        Ok(())
    })
    .unwrap();
    let n = s.solves.len();
    let r = stop_down(&mut s, 50.0).unwrap();
    assert!(r.notes.is_empty(), "{:?}", r.notes);
    assert_eq!(s.solves.len(), n);
}

#[test]
fn the_light_on_the_pupil_keeps_its_profile() {
    let mut s = load("A0");
    s.edit_raw(|p| {
        p.apodization = Apodization::Gaussian(1.2);
        Ok(())
    })
    .unwrap();
    let f = f_number(&s).unwrap() * 2.0;
    stop_down(&mut s, f).unwrap();
    assert!((s.apodization.factor() - 0.3).abs() < 1e-12);
}

/// 視野 i のケラレ係数を v にした系
fn with_vig(name: &str, i: usize, v: [f64; 5]) -> System {
    let mut s = load(name);
    s.edit_raw(|p| {
        let f = &mut p.fields[i];
        [f.vdx, f.vdy, f.vcx, f.vcy, f.van] = v;
        Ok(())
    })
    .unwrap();
    s
}

fn vig(s: &System, i: usize) -> [f64; 5] {
    let f = &s.fields[i];
    [f.vdx, f.vdy, f.vcx, f.vcy, f.van]
}

#[test]
fn vignetting_goes_away_when_the_iris_is_the_smaller() {
    // 上 0.6・下 −0.8 まで光の通る視野（エイミングあり: 瞳座標は絞りの面の座標）
    for van in [0.0, 30.0] {
        let s = with_vig("A2", 1, [0.0, -0.1, 0.0, 0.3, van]);
        let open = f_number(&s).unwrap();
        let mut t = s.clone();
        stop_down(&mut t, open / 0.5).unwrap();
        assert_eq!(vig(&t, 1), [0.0; 5]);
        // 0.7 まで絞ると、上は 0.6 のまま、下は絞りの縁
        let mut t = s.clone();
        stop_down(&mut t, open / 0.7).unwrap();
        let v = vig(&t, 1);
        // 絞りの面で測った半径の比（実光線のエイミングなので、入射瞳の比 0.7 とは球面収差の分だけ違う）
        let top = 0.6 * s.stop_radius().1 / t.stop_radius().1;
        assert!((top - 0.6 / 0.7).abs() < 0.01);
        let (lo, hi) = (v[1] - (1.0 - v[3]), v[1] + (1.0 - v[3]));
        assert!((lo + 1.0).abs() < 1e-3 && (hi - top).abs() < 1e-9, "{v:?}");
        assert!(v[0].abs() < 1e-9 && v[4] == van);
        // 横は縦の中心の高さでの絞りの縁
        let half = (1.0 - v[1] * v[1]).sqrt();
        assert!((1.0 - v[2] - half).abs() < 1e-6, "{v:?}");
    }
}

#[test]
fn without_aiming_the_edge_rays_go_through_the_edge_of_the_iris() {
    // エイミングなし: 瞳座標は入射瞳の座標なので、絞りの面で測って合わせる
    let i = 2;
    let s = with_vig("A0", i, [0.0, 0.05, 0.05, 0.25, 0.0]);
    let mut t = s.clone();
    let r = stop_down(&mut t, f_number(&s).unwrap() * 2.0).unwrap();
    assert!(r.notes.is_empty());
    let (hx, hy) = t.hxhy(i);
    let o = TraceOpts::new()
        .vig(vig(&t, i))
        .upto(t.stop())
        .hxy((hx, hy));
    let spec = t.object_spec(hx, hy).unwrap();
    let ray = t.trace_spec(
        spec,
        &[0.0, 0.0, 1.0, -1.0],
        &[1.0, -1.0, 0.0, 0.0],
        t.primary,
        o,
    );
    let r0 = t.stop_radius().0.abs();
    for q in &ray.rays {
        let h = q.xyz[0].hypot(q.xyz[1]);
        assert!((h / r0 - 1.0).abs() < 1e-5, "{h} と {r0}");
    }
}
