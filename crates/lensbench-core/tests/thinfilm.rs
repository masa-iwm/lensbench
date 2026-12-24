//! 薄膜の物理の不変量。OpticStudio の基準値に頼らない。吸収のない膜の R + T = 1・1/4 波長・
//! 向きの相反性は coating/tests.rs の単体試験と polarization.rs、k の符号の誤りを断るのは polarization.rs

use lensbench_core::coating::{stack, Iface, Kind};
use num_complex::Complex64 as C64;

/// 吸収のある層・基板でも R + T ≤ 1（吸収 A = 1 − R − T ≥ 0）、k → 0 で R + T → 1。
/// 層の数・屈折率・厚さ・入射角は決まった種の擬似乱数で選ぶ
#[test]
fn absorbing_stack_does_not_create_energy() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for case in 0..400 {
        let nl = 1 + (rnd() * 6.0) as usize;
        let mut layers: Vec<(C64, f64)> = (0..nl)
            .map(|_| {
                (
                    C64::new(1.3 + 1.2 * rnd(), -0.5 * rnd()),
                    0.02 + 0.3 * rnd(),
                )
            })
            .collect();
        // 基板は透明か吸収（金属に近い k も）
        let ns = C64::new(
            1.4 + 0.6 * rnd(),
            if case % 3 == 0 { -3.0 * rnd() } else { 0.0 },
        );
        let th = 80f64.to_radians() * rnd();
        let wl = 0.4 + 0.6 * rnd();
        let (rs, rp, ts, tp) = stack(1.0, &layers, ns, wl, th);
        for (pol, r, t) in [("s", rs, ts), ("p", rp, tp)] {
            let sum = r.norm_sqr() + t.norm_sqr();
            assert!(
                sum.is_finite() && sum <= 1.0 + 1e-12,
                "{case} {pol}: R + T = {sum}"
            );
            assert!(r.norm_sqr() >= 0.0 && t.norm_sqr() >= 0.0);
        }
        // 吸収を消すと（透明な基板で）R + T = 1 に戻る
        if ns.im == 0.0 {
            for l in &mut layers {
                l.0.im = 0.0;
            }
            let (rs, rp, ts, tp) = stack(1.0, &layers, ns, wl, th);
            for (pol, r, t) in [("s", rs, ts), ("p", rp, tp)] {
                let sum = r.norm_sqr() + t.norm_sqr();
                assert!(
                    (sum - 1.0).abs() < 1e-12,
                    "{case} {pol} lossless: R + T = {sum}"
                );
            }
        }
    }
    // 吸収の強い厚い層は光を通さない（T → 0、R + T < 1）
    let (rs, _, ts, _) = stack(
        1.0,
        &[(C64::new(1.5, -0.5), 5.0)],
        C64::new(1.5, 0.0),
        0.55,
        0.0,
    );
    assert!(ts.norm_sqr() < 1e-20 && rs.norm_sqr() < 0.1);
}

/// 層の臨界角ちょうど・かすめ入射・指数があふれる厚い吸収の層でも有限で、すぐ隣の角度・十分に厚い層の値と連続
#[test]
fn stack_limits_are_finite() {
    let fin = |v: (C64, C64, C64, C64)| {
        for z in [v.0, v.1, v.2, v.3] {
            assert!(z.re.is_finite() && z.im.is_finite(), "{v:?}");
        }
        [v.0, v.1, v.2, v.3]
    };
    let near = |a: [C64; 4], b: [C64; 4], tol: f64| {
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).norm() < tol, "{a:?} {b:?}");
        }
    };
    let c = |re: f64, im: f64| C64::new(re, im);
    // 屈折率 2 の側から 30° で、屈折率 1 の隙間（ちょうど臨界角。sin 30° の丸めがあるので 1 の隣の値も試す）
    let gap = [(c(1.0, 0.0), 0.3)];
    let th = (0.5f64).asin();
    let mut exact = 0;
    for k in -4i64..=4 {
        let t = f64::from_bits((th.to_bits() as i64 + k) as u64);
        exact += usize::from(2.0 * t.sin() == 1.0);
        let a = fin(stack(2.0, &gap, c(2.0, 0.0), 0.55, t));
        near(a, fin(stack(2.0, &gap, c(2.0, 0.0), 0.55, th + 1e-7)), 1e-5);
    }
    assert!(exact > 0, "no angle exactly at the critical angle");
    // 屈折率 2 の側から 30° で、屈折率 1 の基板（基板の臨界角。膜の有無とも）
    for layers in [&[][..], &[(c(1.5, 0.0), 0.1)][..]] {
        for k in -4i64..=4 {
            let t = f64::from_bits((th.to_bits() as i64 + k) as u64);
            let a = fin(stack(2.0, layers, c(1.0, 0.0), 0.55, t));
            near(
                a,
                fin(stack(2.0, layers, c(1.0, 0.0), 0.55, th + 1e-12)),
                1e-3,
            );
        }
    }
    // 厚い金属（|Im δ| > 709）: 反射は半無限の金属と同じ、透過は 0
    let al = c(1.0, -6.6);
    for th in [0.0, 0.7] {
        let thick = fin(stack(1.0, &[(al, 20.0)], c(1.5, 0.0), 0.55, th));
        let bulk = fin(stack(1.0, &[], al, 0.55, th));
        near(
            [thick[0], thick[1], c(0.0, 0.0), c(0.0, 0.0)],
            [bulk[0], bulk[1], thick[2], thick[3]],
            1e-12,
        );
        // 指数を分ける境目の前後で値が変わらない（薄い金属を厚い透明な層と重ねて、粗い上限だけを超えさせる）
        let a = fin(stack(
            1.0,
            &[(al, 3.97), (c(1.45, 0.0), 0.1)],
            c(1.5, 0.0),
            0.55,
            th,
        ));
        let b = fin(stack(
            1.0,
            &[(al, 3.98), (c(1.45, 0.0), 0.1)],
            c(1.5, 0.0),
            0.55,
            th,
        ));
        near([a[0], a[1], b[0], b[1]], [b[0], b[1], a[0], a[1]], 1e-12);
        assert!(a[2].norm() > 0.0 && (b[2].norm() / a[2].norm()).ln() < 0.0);
    }
}

/// 入射角の余弦がちょうど 0（かすめ入射）の反射が、すぐ手前の角度の値とつながる（r_s → −1、r_p → +1）。
/// 屈折率の差が無い境界は反射しない
#[test]
fn grazing_reflection_is_the_limit_of_nearby_angles() {
    let c = |re: f64, im: f64| C64::new(re, im);
    let film = |n: f64, ns: C64| Kind::Stack {
        layers: vec![(c(n, 0.0), 0.1)],
        ns,
        n_out: 1.0,
        layer_phase: false,
        front: false,
    };
    let bare = |ns: C64| Kind::Fresnel { ns };
    let glass = c(1.5, 0.0);
    let cases = [
        (bare(glass), 1.0),
        (bare(c(0.1, -3.0)), 1.0),
        (film(1.38, glass), 1.0),
        (film(1.38, c(0.1, -3.0)), 1.0),
        (film(1.38, c(1.0, 0.0)), 1.0),
        (bare(c(1.0, 0.0)), 0.0),
    ];
    for (kind, r) in cases {
        let f = Iface {
            kind,
            mirror: false,
            n1: 1.0,
            wl: 0.55,
        };
        let at = f.ray_reflect(0.0).unwrap();
        let near = f.ray_reflect(1e-9).unwrap();
        for ((a, b), want) in at.iter().zip(near).zip([-r, r]) {
            assert!((a - b).norm() < 1e-6, "{f:?}: {at:?} {near:?}");
            assert!((a - want).norm() < 1e-12, "{f:?}: {at:?}");
        }
    }
}
