use lensbench_core::phase::{unwrap_2d_masked, wrap_rad};
use std::f64::consts::{PI, TAU};

#[test]
fn wrap_rad_keeps_values_within_minus_pi_to_pi() {
    assert_eq!(wrap_rad(0.0), 0.0);
    assert!((wrap_rad(0.5) - 0.5).abs() < 1e-15);
    assert!((wrap_rad(-0.5) + 0.5).abs() < 1e-15);
    assert!((wrap_rad(PI + 0.25) - (-PI + 0.25)).abs() < 1e-15);
    assert!((wrap_rad(-PI - 0.25) - (PI - 0.25)).abs() < 1e-15);
    assert!((wrap_rad(3.0 * TAU + 0.7) - 0.7).abs() < 1e-14);
    assert!((wrap_rad(-4.0 * TAU - 0.7) + 0.7).abs() < 1e-14);
    assert!(wrap_rad(7.3).abs() <= PI);
    assert!(wrap_rad(-7.3).abs() <= PI);
}

#[test]
fn unwrap_2d_masked_recovers_rectangular_ramp_with_hole() {
    let (nx, ny) = (17usize, 11usize);
    let mut truth = vec![0.0; nx * ny];
    let mut wrapped = vec![0.0; nx * ny];
    let mut mask = vec![true; nx * ny];
    for j in 0..ny {
        for i in 0..nx {
            let q = j * nx + i;
            if (6..=8).contains(&i) && (3..=5).contains(&j) {
                mask[q] = false;
                continue;
            }
            let v = 0.7 * i as f64 - 0.9 * j as f64 + 0.05 * ((i as f64) * (j as f64)).sin();
            truth[q] = v;
            wrapped[q] = wrap_rad(v);
        }
    }
    // 中心種点と一致させるための全体の 2π 整数倍のずれを除いて復元と比べる
    let got = unwrap_2d_masked(&wrapped, &mask, nx, ny);
    let ref_q = 5 * nx + 10;
    let offset = ((got[ref_q] - truth[ref_q]) / TAU).round() * TAU;
    for q in 0..nx * ny {
        if mask[q] {
            assert!(
                (got[q] - (truth[q] + offset)).abs() < 1e-12,
                "pixel {q}: got {}, expected {}",
                got[q],
                truth[q] + offset
            );
        } else {
            assert_eq!(got[q], 0.0);
        }
    }
}

#[test]
fn unwrap_2d_masked_handles_disconnected_islands() {
    let (nx, ny) = (9usize, 5usize);
    let mut mask = vec![false; nx * ny];
    let mut resid = vec![0.0; nx * ny];
    // 島 A（左）の種 (2, 2) は 2.6、島 B（右）は元の値 3.5..=3.9 が −2.78..=−2.38 に折り返されており、最初の種から ±π（+2π 補正）でつながる
    for j in 1..=3 {
        for i in 0..=2 {
            let q = j * nx + i;
            mask[q] = true;
            resid[q] = 2.2 + 0.2 * (i as f64);
        }
        for i in 6..=8 {
            let q = j * nx + i;
            mask[q] = true;
            resid[q] = wrap_rad(2.3 + 0.2 * (i as f64));
        }
    }
    assert!(resid[2 * nx + 6] < 0.0);
    let got = unwrap_2d_masked(&resid, &mask, nx, ny);
    for j in 1..=3 {
        for i in 0..=2 {
            let q = j * nx + i;
            assert!((got[q] - (2.2 + 0.2 * i as f64)).abs() < 1e-12);
        }
        for i in 6..=8 {
            let q = j * nx + i;
            assert!((got[q] - (2.3 + 0.2 * i as f64)).abs() < 1e-12);
        }
    }
}
