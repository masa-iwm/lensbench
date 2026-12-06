//! `lensbench_design::coat_fit` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::coating::{Measured, C64};

use lensbench_design::coat_fit::*;

#[test]
fn detect_kinks_finds_slope_jumps() {
    // 波数について滑らかな振動に、0.55 µm と 0.47 µm で傾きの跳びを足す
    let wls: Vec<f64> = (0..300).map(|i| 0.4 + 0.4 * i as f64 / 299.0).collect();
    // 実測の丸め程度のゆらぎ（1e-9）
    let noise = |x: f64, a: f64| ((x * 7919.0 + a * 104729.0).sin() * 43758.5453).fract() * 1e-9;
    let f = |wl: f64, a: f64| {
        let x = 1.0 / wl;
        let k1 = (x - 1.0 / 0.55).max(0.0);
        let k2 = (x - 1.0 / 0.47).max(0.0);
        C64::new(
            (3.0 * x + a).cos() + 1e-2 * k1 + 1e-3 * k2 + noise(x, a),
            (2.0 * x).sin() * a + noise(x, a + 0.5),
        )
    };
    let m = Measured {
        wavelengths: wls.clone(),
        angles_deg: vec![0.0, 30.0],
        data: wls
            .iter()
            .map(|&w| vec![[f(w, 0.1), f(w, 0.2)], [f(w, 0.3), f(w, 0.4)]])
            .collect(),
    };
    let k = detect_kinks(&m);
    let w: Vec<f64> = k.iter().map(|k| k.wl).collect();
    assert_eq!(w.len(), 2, "{k:?}");
    assert!(
        (w[0] - 0.47).abs() < 2e-5 && (w[1] - 0.55).abs() < 2e-5,
        "{w:?}"
    );
}

#[test]
fn detect_kinks_finds_two_close_kinks() {
    // 数点しか離れていない 2 つの傾きの跳び（0.5 µm と 0.504 µm）。1 つの折れ目では当たらないので 2 つで当て直す
    let wls: Vec<f64> = (0..300).map(|i| 0.4 + 0.4 * i as f64 / 299.0).collect();
    let noise = |x: f64, a: f64| ((x * 7919.0 + a * 104729.0).sin() * 43758.5453).fract() * 1e-9;
    let f = |wl: f64, a: f64| {
        let x = 1.0 / wl;
        let k1 = (x - 1.0 / 0.504).max(0.0);
        let k2 = (x - 1.0 / 0.5).max(0.0);
        C64::new(
            (3.0 * x + a).cos() + 1e-2 * k1 - 2e-2 * k2 + noise(x, a),
            (2.0 * x).sin() * a + noise(x, a + 0.5),
        )
    };
    let m = Measured {
        wavelengths: wls.clone(),
        angles_deg: vec![0.0, 30.0],
        data: wls
            .iter()
            .map(|&w| vec![[f(w, 0.1), f(w, 0.2)], [f(w, 0.3), f(w, 0.4)]])
            .collect(),
    };
    let w: Vec<f64> = detect_kinks(&m).iter().map(|k| k.wl).collect();
    assert_eq!(w.len(), 2, "{w:?}");
    assert!(
        (w[0] - 0.5).abs() < 2e-4 && (w[1] - 0.504).abs() < 2e-4,
        "{w:?}"
    );
}
