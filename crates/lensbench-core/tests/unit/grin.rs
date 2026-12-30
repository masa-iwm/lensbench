//! `lensbench_core::grin` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::math::*;
use std::collections::HashMap;

use lensbench_core::grin::*;
use lensbench_core::shape::sag;

pub(crate) fn g9() -> Grin {
    Grin {
        kind: GrinKind::Grad9 {
            mat: Grad9Mat {
                b: 1.6,
                c: 0.01,
                k0: 0.3,
                k1: 0.004,
                k2: 0.0002,
            },
            tan: [0.0; 2],
        },
        dt: 0.5,
    }
}

const GRD: &str =
    "LBTG1 LBTGSF 6.000 4.5 0\n1.75\n-0.12\n0.03\n-0.01\n0.004\n0\n0\n0\n0\n0\n0\n0\n";
const SGRIN: &str =
    "LBTGSF\n0.4 1.0\n0.55\n3 2\n0.0331 0 -0.0331\n0.5 -0.2 0\n0 0 0\n0.0095 0.0003\n100 0\n1 0\n";

pub(crate) fn gradium(dec: [f64; 4]) -> Grin {
    let d = GrinData {
        profiles: parse_grd(GRD, "LBTEST.GRD").unwrap(),
        sgrin: parse_sgrin(SGRIN).unwrap(),
        grad9: HashMap::new(),
    };
    d.gradium("LBTG1", 1.5, dec, 0, 0.1).unwrap()
}

/// Gradium の n² の z の微分は差分と合い、基準波長では分散の項が消える
#[test]
fn gradium_index_and_gradient() {
    let g = gradium([0.0; 4]);
    let (n, _) = g.eval(0.55, [0.0; 3]).unwrap();
    // u = 1.5 / 6 = 0.25
    let u: f64 = 0.25;
    let nr = 1.75 - 0.12 * u + 0.03 * u * u - 0.01 * u.powi(3) + 0.004 * u.powi(4);
    assert!((n - nr).abs() < 1e-15);
    assert_eq!(g.ref_index(), Some(nr));
    let g = gradium([0.1, -0.05, 0.01, 0.02]);
    let p = [0.4, -0.3, 1.2];
    let (n, d) = g.eval(0.48, p).unwrap();
    for i in 0..3 {
        let h = 1e-6;
        let (mut a, mut b) = (p, p);
        a[i] += h;
        b[i] -= h;
        let dn = (g.eval(0.48, a).unwrap().0 - g.eval(0.48, b).unwrap().0) / (2.0 * h);
        assert!((n * dn - d[i]).abs() < 1e-9, "{i}");
    }
    // 範囲の外（z′ + Δz < 0）は止める
    assert!(g.eval(0.55, [0.0, 0.0, -1.6]).is_none());
}

/// z・x について裏返した媒質の屈折率と n∇n は、元の媒質を映した点のものと合い、2 回裏返すと元に戻る
#[test]
fn flipped_media_are_mirror_images() {
    let pts = [[0.4, -0.3, 1.2], [-0.2, 0.5, 2.5], [0.1, 0.1, 0.4]];
    for (dec, cap) in [
        ([0.0; 4], 0u8),
        ([0.1, -0.05, 0.01, 0.02], 1),
        ([0.0, 0.2, -0.03, 0.0], 2),
    ] {
        let mut g = gradium(dec);
        if let GrinKind::Gradium { cap: c, .. } = &mut g.kind {
            *c = cap;
        }
        let mut f = g.clone();
        f.flip_z();
        let mut x = g.clone();
        x.mirror_x();
        for p in pts {
            for lam in [0.48, 0.55, 0.65] {
                let a = g.eval(lam, p);
                let b = f.eval(lam, [p[0], p[1], -p[2]]);
                match (a, b) {
                    (Some((na, da)), Some((nb, db))) => {
                        assert!((na - nb).abs() < 1e-12, "{dec:?} {p:?} {na} {nb}");
                        assert!((da[0] - db[0]).abs() < 1e-10 && (da[1] - db[1]).abs() < 1e-10);
                        assert!((da[2] + db[2]).abs() < 1e-10, "{da:?} {db:?}");
                    }
                    (None, None) => {}
                    (a, b) => panic!("{dec:?} {p:?} {a:?} {b:?}"),
                }
                let (na, da) = g.eval(lam, p).unwrap();
                let (nx, dx) = x.eval(lam, [-p[0], p[1], p[2]]).unwrap();
                assert!((na - nx).abs() < 1e-14);
                assert!((da[0] + dx[0]).abs() < 1e-12 && (da[1] - dx[1]).abs() < 1e-12);
            }
        }
        // 端の扱い: 左を止めた分布は裏返すと右を止める（範囲の外は z の反対側）
        let out = g.eval(0.55, [0.0, 0.0, -1.6]).is_none();
        assert_eq!(f.eval(0.55, [0.0, 0.0, 1.6]).is_none(), out, "{cap}");
        assert!(matches!(&f.kind, GrinKind::Gradium { prof, .. } if prof.flipped));
        f.flip_z();
        let (
            GrinKind::Gradium {
                prof: p0,
                dz: z0,
                dec: d0,
                cap: c0,
                ..
            },
            GrinKind::Gradium {
                prof: p1,
                dz: z1,
                dec: d1,
                cap: c1,
                ..
            },
        ) = (&g.kind, &f.kind)
        else {
            unreachable!()
        };
        assert!(!p1.flipped && c0 == c1 && d0 == d1);
        assert!((z0 - z1).abs() < 1e-12);
        assert!(p0
            .coef
            .iter()
            .zip(&p1.coef)
            .all(|(a, b)| (a - b).abs() < 1e-12));
    }
    // Gradient 9 は媒質が z によらず、形の傾きだけが変わる
    let mut g = g9();
    if let GrinKind::Grad9 { tan, .. } = &mut g.kind {
        *tan = [0.01, -0.02];
    }
    let mut f = g.clone();
    f.flip_z();
    f.mirror_x();
    assert!(matches!(f.kind, GrinKind::Grad9 { tan, .. } if tan == [0.01, 0.02]));
    assert_eq!(
        g.eval(0.55, [0.3, 0.2, 1.0]),
        f.eval(0.55, [0.3, 0.2, -1.0])
    );
}

/// 軸方向の分布の速い経路は一般の経路（Runge–Kutta）と合う（曲がった出口の面）
#[test]
fn axial_path_matches_the_general_path() {
    let g = gradium([0.0; 4]);
    let (c2, t) = (-1.0 / 20.0, 3.0);
    let f = |q: V3| {
        let r2 = q[0] * q[0] + q[1] * q[1];
        q[2] - t - sag(c2, 0.0, &[], r2).0
    };
    for (p, k) in [
        ([0.0, 2.0, 0.3], normalize([0.0, -0.15, 1.0])),
        ([1.0, -1.5, 0.2], normalize([0.05, 0.1, 1.0])),
    ] {
        let a = propagate_with(&g, 0.4861327, p, k, f, 100.0, true).unwrap();
        let b = propagate_with(&g, 0.4861327, p, k, f, 100.0, false).unwrap();
        for i in 0..3 {
            assert!((a.p[i] - b.p[i]).abs() < 1e-9, "{:?} {:?}", a.p, b.p);
            assert!((a.k[i] - b.k[i]).abs() < 1e-9);
        }
        assert!((a.opl - b.opl).abs() < 1e-9);
        assert!(f(a.p).abs() < 1e-13);
    }
}

/// 径方向の分布の勾配は差分と合う
#[test]
fn gradient_matches_differences() {
    let g = g9();
    let p = [0.3, -0.2, 0.7];
    let (n, d) = g.eval(0.55, p).unwrap();
    for i in 0..3 {
        let h = 1e-6;
        let mut a = p;
        let mut b = p;
        a[i] += h;
        b[i] -= h;
        let dn = (g.eval(0.55, a).unwrap().0 - g.eval(0.55, b).unwrap().0) / (2.0 * h);
        assert!((n * dn - d[i]).abs() < 1e-9, "{i}: {} {}", n * dn, d[i]);
    }
}

/// 軸に平行に入った近軸光線は、径方向の分布の中で y cos(√A z) で進む（厳密解と比べる）
#[test]
fn selfoc_meridional_ray_follows_the_cosine() {
    let g = g9();
    let lam = 0.6;
    let (n0, a) = grad9_n0a(
        match &g.kind {
            GrinKind::Grad9 { mat, .. } => mat,
            _ => unreachable!(),
        },
        lam,
    );
    let y0 = 1e-4;
    let t = 3.0;
    let e = propagate(
        &g,
        lam,
        [0.0, y0, 0.0],
        [0.0, 0.0, 1.0],
        |q| q[2] - t,
        100.0,
    )
    .unwrap();
    let gg = a.sqrt();
    assert!((e.p[1] - y0 * (gg * t).cos()).abs() < 1e-10, "{}", e.p[1]);
    assert!((e.p[2] - t).abs() < 1e-13);
    // 光路長は n0 t に近い（y が小さい）
    assert!((e.opl - n0 * t).abs() < 1e-7, "{} {}", e.opl, n0 * t);
    // 近軸の受け渡しも同じ
    let (y, u, _) = g.paraxial(lam, y0, 0.0, 0.0, t, 1.0).unwrap();
    assert!((y - y0 * (gg * t).cos()).abs() < 1e-15);
    assert!((u + y0 * gg * (gg * t).sin()).abs() < 1e-15);
}

/// 速い経路は、長さの上限が無限でも桁あふれせずに終わり、中断も見る
#[test]
fn axial_path_ends_without_a_length_limit() {
    let g = gradium([0.0; 4]);
    let run = |max_len: f64| {
        propagate(
            &g,
            0.55,
            [0.0; 3],
            [0.0, 0.0, 1.0],
            // どこでも符号が変わらない（次の面に届かない）
            |_| -1.0,
            max_len,
        )
    };
    assert!(run(f64::INFINITY).is_none());
    assert!(run(1e30).is_none());
}

/// Gradient 5 の近軸の受け渡し: 軸方向だけの分布は閉じた形と、半径方向も持つ分布は軸のすぐ近くの実光線と合う。
/// けた違いに長い・無限の厚みでも終わる
#[test]
fn gradient5_paraxial_transfer_converges_and_ends() {
    let d = GrinData {
        profiles: HashMap::new(),
        sgrin: parse_sgrin(SGRIN).unwrap(),
        grad9: HashMap::new(),
    };
    let coef = |r2: f64| Grad5Coef {
        n0: 1.7,
        r: [r2, 0.0],
        z: [0.02, 0.0, 0.0, 0.0],
    };
    let g = d.grad5("LBTGSF", coef(0.0), 0.1).unwrap();
    for t in [0.3f64, 5.0, 40.0, -5.0] {
        // n u は一定、y = y0 + n0 u0 ∫ dz / (n0 + b z)
        let (yo, uo, ne) = g.paraxial(0.55, 1.0, 0.1, 0.0, t, 1.0).unwrap();
        let end = 1.7 + 0.02 * t;
        assert!((ne - end).abs() < 1e-14);
        assert!((uo - 0.17 / end).abs() < 1e-13, "{t} {uo}");
        let want = 1.0 + 0.17 * (end / 1.7).ln() / 0.02;
        assert!((yo - want).abs() < 1e-12 * want.abs(), "{t} {yo} {want}");
    }
    let g = d.grad5("LBTGSF", coef(-0.002), 0.1).unwrap();
    let (yo, uo, _) = g.paraxial(0.55, 1.0, 0.0, 0.0, 40.0, 1.0).unwrap();
    let h = 1e-4;
    let e = propagate(
        &g,
        0.55,
        [0.0, h, 0.0],
        [0.0, 0.0, 1.0],
        |p| p[2] - 40.0,
        100.0,
    )
    .unwrap();
    assert!((e.p[1] / h - yo).abs() < 1e-6, "{} {yo}", e.p[1] / h);
    assert!((e.k[1] / e.k[2] / h - uo).abs() < 1e-6);
    let t0 = std::time::Instant::now();
    for t in [1e9, f64::INFINITY, f64::NAN] {
        assert_eq!(g.paraxial(0.55, 1.0, 0.1, 0.0, t, 1.0), None, "{t}");
    }
    assert!(t0.elapsed().as_secs() < 20);
}

/// 出発点で次の面の式が値を持たなくても（面の定義域の外）、進んだ先で値を持てば面に着く
#[test]
fn a_start_outside_the_next_surface_still_reaches_it() {
    let g = g9();
    let (p, k) = ([0.0, 1.5, 0.0], normalize([0.0, -0.3, 1.0]));
    let plane = |q: V3| q[2] - 3.0;
    let part = |q: V3| if q[1] > 1.3 { f64::NAN } else { plane(q) };
    let a = propagate_with(&g, 0.55, p, k, plane, 100.0, true).unwrap();
    let b = propagate_with(&g, 0.55, p, k, part, 100.0, true).unwrap();
    assert!(
        a.p[1] < 1.3 && (a.opl - b.opl).abs() < 1e-9,
        "{} {}",
        a.opl,
        b.opl
    );
}
