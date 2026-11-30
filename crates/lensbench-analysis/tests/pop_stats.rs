//! POP の場の評価（D4σ・M²・くびれ・包囲エネルギー）: 解析的な Gauss・一様な円との一致

use lensbench_analysis::pop::{Beam, Pilot};
use lensbench_core::coating::C64;
use std::f64::consts::PI;

const WL: f64 = 0.6328e-3;

/// くびれ w0 から z だけ進んだ所の Gauss（パイロットに曲率を入れるか u に入れるか選ぶ）
fn gauss_at(w0: f64, z: f64, n: usize, half: f64, curv_in_pilot: bool) -> Beam {
    let zr = PI * w0 * w0 / WL;
    let q = C64::new(z, zr);
    let k = 2.0 * PI / WL;
    let d = 2.0 * half / n as f64;
    let kap = (1.0 / q).re;
    let pilot = Pilot {
        ax: 0.0,
        ay: 0.0,
        curv: if curv_in_pilot { kap } else { 0.0 },
    };
    Beam::from_fn((n, n), (d, d), (0.0, 0.0), WL, 1.0, pilot, |x, y| {
        let r2 = x * x + y * y;
        // exp(−ik r²/2q)（位相の約束 exp(−ikL)）から、パイロットに入れた分を戻す
        let e = (C64::new(0.0, -k * r2 / 2.0) / q).exp() / q;
        if curv_in_pilot {
            e * C64::from_polar(1.0, k * kap * r2 / 2.0)
        } else {
            e
        }
    })
}

#[test]
fn gauss_waist_has_m2_one_and_d4s_twice_the_radius() {
    let b = gauss_at(0.5, 0.0, 256, 2.5, false);
    let s = b.stats();
    for a in [s.x, s.y] {
        assert!((a.m2 - 1.0).abs() < 1e-3, "{a:?}");
        assert!((a.d4s - 1.0).abs() < 1e-4, "{a:?}");
        assert!(a.waist_z.abs() < 1e-3, "{a:?}");
        assert!((a.waist - 0.5).abs() < 1e-4, "{a:?}");
        let zr = PI * 0.25 / WL;
        assert!((a.rayleigh / zr - 1.0).abs() < 1e-3, "{a:?}");
    }
}

#[test]
fn gauss_away_from_the_waist_finds_the_waist_with_or_without_the_pilot() {
    let (w0, zr) = (0.05, PI * 0.05 * 0.05 / WL);
    let z = 2.0 * zr;
    let w = w0 * (1.0 + 4.0f64).sqrt();
    for pil in [true, false] {
        let half = 4.0 * w;
        let n = if pil { 128 } else { 512 };
        let b = gauss_at(w0, z, n, half, pil);
        let a = b.stats().x;
        assert!((a.m2 - 1.0).abs() < 2e-3, "pilot {pil}: {a:?}");
        assert!((a.d4s / (2.0 * w) - 1.0).abs() < 1e-3, "pilot {pil}: {a:?}");
        // くびれは後ろ（−z）
        assert!((a.waist_z / -z - 1.0).abs() < 2e-3, "pilot {pil}: {a:?}");
        assert!((a.waist / w0 - 1.0).abs() < 2e-3, "pilot {pil}: {a:?}");
    }
}

#[test]
fn tilted_and_decentered_gauss_keeps_m2() {
    let mut b = gauss_at(0.3, 0.0, 256, 1.5, false);
    b.pilot.ax = 0.01;
    b.x0 = 0.2;
    let a = b.stats().x;
    assert!((a.m2 - 1.0).abs() < 1e-3, "{a:?}");
    assert!((a.tilt - 0.01).abs() < 1e-9, "{a:?}");
    assert!((a.center - 0.2).abs() < 1e-9, "{a:?}");
}

#[test]
fn encircled_energy_of_gauss_follows_one_minus_exp() {
    let b = gauss_at(0.5, 0.0, 256, 2.0, false);
    let e = b.encircled(400);
    // 1/e² 半径で 1 − e^{−2}
    let r = e.radius_at(1.0 - (-2.0f64).exp());
    assert!((r / 0.5 - 1.0).abs() < 0.01, "{r}");
    let r50 = e.radius_at(0.5);
    let want = 0.5 * (0.5f64.ln() / -2.0).sqrt();
    assert!((r50 / want - 1.0).abs() < 0.01, "{r50} {want}");
    assert!((e.frac.last().unwrap() - 1.0).abs() < 1e-12);
}

#[test]
fn uniform_disk_has_d4s_of_its_diameter() {
    // 半径 a の一様な円: Vx = a²/4 → D4σ = 2a
    let a = 1.0;
    let n = 512;
    let d = 3.0 / n as f64;
    let b = Beam::from_fn(
        (n, n),
        (d, d),
        (0.0, 0.0),
        WL,
        1.0,
        Pilot::default(),
        |x, y| {
            if x * x + y * y <= a * a {
                C64::new(1.0, 0.0)
            } else {
                C64::default()
            }
        },
    );
    let s = b.stats().x;
    assert!((s.d4s / 2.0 - 1.0).abs() < 5e-3, "{s:?}");
    assert!(s.m2 > 3.0, "{s:?}");
}

#[test]
fn fiber_overlap_matches_the_gaussian_formulas() {
    use lensbench_analysis::pop_stats::FiberMode;
    let w = 0.5;
    let b = gauss_at(w, 0.0, 256, 2.5, false);
    let m = |c: f64, t: f64, ww: f64| FiberMode {
        waist: (ww, ww),
        center: (c, 0.0),
        tilt: (t, 0.0),
    };
    // 整合
    let e = b.fiber_overlap(&m(0.0, 0.0, w)).receiver;
    assert!((e - 1.0).abs() < 1e-6, "{e}");
    // ずれ d: exp(−d²/w²)
    let d = 0.2;
    let e = b.fiber_overlap(&m(d, 0.0, w)).receiver;
    assert!((e / (-(d * d) / (w * w)).exp() - 1.0).abs() < 1e-4, "{e}");
    // 傾き θ: exp(−(π w θ/λ)²)
    let t = 2e-4;
    let e = b.fiber_overlap(&m(0.0, t, w)).receiver;
    let want = (-(PI * w * t / WL).powi(2)).exp();
    assert!((e / want - 1.0).abs() < 1e-4, "{e} {want}");
    // 半径の違い: (2 w1 w2 / (w1² + w2²))²（2 次元）
    let w2 = 0.8;
    let e = b.fiber_overlap(&m(0.0, 0.0, w2)).receiver;
    let want = (2.0 * w * w2 / (w * w + w2 * w2)).powi(2);
    assert!((e / want - 1.0).abs() < 1e-4, "{e} {want}");
    // パイロットに曲率を持つ場: くびれの半径 w のモードと、くびれから z 離れた同じビームの重なりは
    // 1/(1 + (z/(2 z_R))²)（2 次元）
    let zr = PI * w * w / WL;
    let b = gauss_at(w, zr, 128, 4.0 * w * 2f64.sqrt(), true);
    let e = b.fiber_overlap(&m(0.0, 0.0, w)).receiver;
    assert!((e / 0.8 - 1.0).abs() < 1e-3, "{e}");
}
