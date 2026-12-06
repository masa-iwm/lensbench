//! `lensbench_core::quantity` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use std::f64::consts::PI;

use lensbench_core::quantity::*;

#[test]
fn wavelength_units() {
    let w = Wavelength::from_um(0.5875618);
    assert_eq!(w.um(), 0.5875618);
    assert!((w.mm() - 0.5875618e-3).abs() < 1e-18);
    assert!((Wavelength::from_mm(w.mm()).um() - w.um()).abs() < 1e-15);
    assert!((w.k_mm() * w.mm() - 2.0 * PI).abs() < 1e-12);
}

#[test]
fn angle_units() {
    let a = Angle::from_deg(30.0);
    assert!((a.rad() - PI / 6.0).abs() < 1e-15);
    assert!((a.deg() - 30.0).abs() < 1e-12);
    assert!((a.sin_cos().0 - 0.5).abs() < 1e-15);
    assert!((Angle::from_deg(45.0).tan() - 1.0).abs() < 1e-15);
}
