//! `lensbench_project::filter` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::coating::Table;

use lensbench_project::filter::*;

/// 表の (角度, 波長) の透過（角度は表にある値、波長は線形補間）
fn t_at(t: &Table, a: f64, l: f64) -> f64 {
    let rows = &t.iter().find(|x| x.0 == a).unwrap().1;
    let xs: Vec<f64> = rows.iter().map(|r| r[0]).collect();
    let ys: Vec<f64> = rows.iter().map(|r| r[3]).collect();
    lensbench_core::coating::interp(l, &xs, &ys)
}

fn ideal() -> Ideal {
    serde_json::from_str("{}").unwrap()
}

#[test]
fn longpass_edge_od_and_shift() {
    let c = CoatSpec::Longpass {
        edge_nm: 600.0,
        ideal: Ideal {
            width_nm: Some(10.0),
            ..ideal()
        },
    };
    let t = c.table().unwrap();
    assert!((t_at(&t, 0.0, 0.6) - (1e-4 + (0.95 - 1e-4) * 0.5)).abs() < 1e-9);
    assert!((t_at(&t, 0.0, 0.8) - 0.95).abs() < 1e-9);
    assert!((t_at(&t, 0.0, 0.4) - 1e-4).abs() < 1e-9);
    // 10〜90 % の幅
    let f = |l: f64| (t_at(&t, 0.0, l) - 1e-4) / (0.95 - 1e-4);
    assert!((f(0.605) - 0.9).abs() < 1e-3 && (f(0.595) - 0.1).abs() < 1e-3);
    // 45° ではエッジが 600·√(1 − (sin45°/2)²) nm へ
    let e45 = 0.6 * (1.0 - (45f64.to_radians().sin() / 2.0).powi(2)).sqrt();
    assert!((f_at(&t, 45.0, e45) - 0.5).abs() < 1e-6, "{e45}");
    // 反射は 1 − T
    let r = &t[0].1[0];
    assert!((r[1] + r[3] - 1.0).abs() < 1e-12);
}

fn f_at(t: &Table, a: f64, l: f64) -> f64 {
    (t_at(t, a, l) - 1e-4) / (0.95 - 1e-4)
}

#[test]
fn bandpass_notch_nd_curve() {
    let b = CoatSpec::Bandpass {
        center_nm: 532.0,
        fwhm_nm: 10.0,
        ideal: ideal(),
    };
    let t = b.table().unwrap();
    assert!((t_at(&t, 0.0, 0.532) - 0.95).abs() < 1e-6);
    assert!((f_at(&t, 0.0, 0.527) - 0.5).abs() < 0.02);
    assert!((t_at(&t, 0.0, 0.6) - 1e-4).abs() < 1e-9);
    let n = CoatSpec::Notch {
        center_nm: 532.0,
        fwhm_nm: 10.0,
        ideal: Ideal { od: 6.0, ..ideal() },
    };
    let t = n.table().unwrap();
    assert!((t_at(&t, 0.0, 0.532) - 1e-6).abs() < 1e-8);
    assert!((t_at(&t, 0.0, 0.7) - 0.95).abs() < 1e-9);
    let nd = CoatSpec::Nd {
        od: 1.0,
        absorptive: true,
    };
    let t = nd.table().unwrap();
    assert!((t_at(&t, 0.0, 1.0) - 0.1).abs() < 1e-12);
    assert_eq!(t[0].1[0][1], 0.0);
    let c: CoatSpec = serde_json::from_value(serde_json::json!({
        "type": "curve", "wavelengths_nm": [400, 500, 600], "t": [0.1, 0.5, 0.9]
    }))
    .unwrap();
    let t = c.table().unwrap();
    assert!((t_at(&t, 0.0, 0.45) - 0.3).abs() < 1e-12);
    assert!((t_at(&t, 89.0, 0.55) - 0.7).abs() < 1e-12);
}

#[test]
fn table_rows_and_errors() {
    let c: CoatSpec = serde_json::from_value(serde_json::json!({
        "type": "table", "rows": [[0, 0.5, 0.1, 0.1, 0.9, 0.9], [0, 0.6, 0.2, 0.2, 0.8, 0.8], [45, 0.5, 0.3, 0.2, 0.7, 0.8]]
    }))
    .unwrap();
    let t = c.table().unwrap();
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].1.len(), 2);
    assert_eq!(t[1].1[0][2], 0.2);
    for bad in [
        serde_json::json!({"type": "table", "rows": []}),
        serde_json::json!({"type": "table", "rows": [[0, 0.5, 0.1, 0.1, 1.5, 0.9]]}),
        serde_json::json!({"type": "table", "rows": [[0, 0.5, 0, 0, 1, 1], [0, 0.5, 0, 0, 1, 1]]}),
        serde_json::json!({"type": "curve", "wavelengths_nm": [500], "t": [0.5]}),
        serde_json::json!({"type": "curve", "wavelengths_nm": [500, 400], "t": [0.5, 0.5]}),
        serde_json::json!({"type": "curve", "wavelengths_nm": [400, 500], "t": [0.5, 0.6], "r": [0.6, 0]}),
        serde_json::json!({"type": "longpass", "edge_nm": -1}),
        serde_json::json!({"type": "longpass", "edge_nm": 500, "t": 2}),
        serde_json::json!({"type": "bandpass", "center_nm": 500, "fwhm_nm": 600}),
        serde_json::json!({"type": "nd", "od": -1}),
    ] {
        let c: CoatSpec = serde_json::from_value(bad.clone()).unwrap();
        assert!(c.table().is_err(), "{bad}");
    }
}
