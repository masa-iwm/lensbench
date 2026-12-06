//! `lensbench_core::landing` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::param::Kind;
use lensbench_core::shape::sag;
use lensbench_core::shape_param::sag_uu;

use lensbench_core::shape_param::dsag_u;

#[test]
fn sag_derivatives_match_differences() {
    let (c, k) = (0.02, -0.7);
    let asph = [1e-5, -2e-8, 3e-11];
    let u = 30.0;
    let h = 1e-4;
    let z1 = |c: f64, k: f64, a: &[f64], u: f64| sag(c, k, a, u).1;
    let num = (z1(c, k, &asph, u + h) - z1(c, k, &asph, u - h)) / (2.0 * h);
    let a = sag_uu(c, k, &asph, u);
    assert!((a - num).abs() < 1e-7 * num.abs(), "{a} {num}");
    let hc = 1e-7;
    let num = (z1(c + hc, k, &asph, u) - z1(c - hc, k, &asph, u)) / (2.0 * hc);
    assert!((dsag_u(c, k, Kind::Curv, u) - num).abs() < 1e-6 * num.abs());
    let num = (z1(c, k + hc, &asph, u) - z1(c, k - hc, &asph, u)) / (2.0 * hc);
    assert!((dsag_u(c, k, Kind::Conic, u) - num).abs() < 1e-6 * num.abs().max(1e-9));
    let r = 1.0 / c;
    let num = (z1(1.0 / (r + 1e-4), k, &asph, u) - z1(1.0 / (r - 1e-4), k, &asph, u)) / 2e-4;
    assert!((dsag_u(c, k, Kind::Radius, u) - num).abs() < 1e-6 * num.abs());
    let mut a2 = asph;
    a2[1] += 1e-9;
    let num = (z1(c, k, &a2, u) - z1(c, k, &asph, u)) / 1e-9;
    assert!((dsag_u(c, k, Kind::Asph(1), u) - num).abs() < 1e-5 * num.abs());
}
