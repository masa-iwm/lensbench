//! `lensbench_analysis::compare` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use serde_json::{json, Map, Value};

use lensbench_analysis::compare::*;

#[test]
fn rows_get_other_and_difference() {
    let a = json!({"unit": "waves", "zernike": [
        {"field": 1, "coef": [0.1, 0.2], "rms": 0.05, "name": "x"},
        {"field": 2, "coef": [0.3, 0.4], "rms": 0.07, "name": "y"}
    ]});
    let b = json!({"unit": "waves", "zernike": [
        {"field": 1, "coef": [0.0, 0.25], "rms": 0.04, "name": "x"},
        {"field": 2, "coef": [0.3], "rms": 0.07, "name": "z"}
    ]});
    let m = merge(&a, &b, "B", &[]);
    let r = &m["zernike"][0];
    assert_eq!(r["field"], json!(1));
    assert!(r.get("field_other").is_none());
    assert_eq!(r["coef_other"], json!([0.0, 0.25]));
    let d = r["coef_diff"].as_array().unwrap();
    assert!((d[0].as_f64().unwrap() - 0.1).abs() < 1e-15);
    assert!((d[1].as_f64().unwrap() + 0.05).abs() < 1e-15);
    assert!((r["rms_diff"].as_f64().unwrap() - 0.01).abs() < 1e-15);
    assert!(r.get("name_other").is_none());
    // 長さが違えば差なし、文字列は違えば相手だけ
    let r = &m["zernike"][1];
    assert!(r.get("coef_diff").is_none());
    assert_eq!(r["coef_other"], json!([0.3]));
    assert_eq!(r["name_other"], json!("z"));
    assert_eq!(r["rms_diff"], json!(0.0));
    assert_eq!(m["compare"]["with"], json!("B"));
    assert_eq!(split_key("rms_diff"), Some(("rms", true)));
    assert_eq!(split_key("coef_other"), Some(("coef", false)));
    // 整数（自動の瞳の格子の点数など）は違っても差を出さず、相手の値だけ
    let m = merge(
        &json!({"pupil": 32, "n": [1, 2]}),
        &json!({"pupil": 301, "n": [1, 3]}),
        "B",
        &[],
    );
    assert_eq!(
        (m["pupil_other"].clone(), m["n_other"].clone()),
        (json!(301), json!([1, 3]))
    );
    assert!(m.get("pupil_diff").is_none() && m.get("n_diff").is_none());
}

#[test]
fn different_axes_are_interpolated() {
    const F: &[AxisKey] = &[AxisKey {
        key: "freqs",
        rerun: Rerun::No,
    }];
    // 今の横軸 0,10,20,30、相手 0,12,24,36（相手の値 = 2 × 周波数 なので補間は正確）
    let a = json!({"rows": [{"freqs": [0.0, 10.0, 20.0, 30.0], "t": [1.0, 0.9, 0.7, 0.5], "map": [[1.0, 2.0, 3.0, 4.0]]}]});
    let b = json!({"rows": [{"freqs": [0.0, 12.0, 24.0, 36.0], "t": [0.0, 24.0, 48.0, 72.0], "map": [[1.0, 2.0, 3.0, 4.0]]}]});
    let m = merge(&a, &b, "B", F);
    let r = &m["rows"][0];
    assert!(r.get("freqs_diff").is_none());
    assert_eq!(r["freqs_other"], json!([0.0, 12.0, 24.0, 36.0]));
    let d = r["t_diff"].as_array().unwrap();
    for (k, f) in [0.0, 10.0, 20.0, 30.0].iter().enumerate() {
        let want = a["rows"][0]["t"][k].as_f64().unwrap() - 2.0 * f;
        assert!((d[k].as_f64().unwrap() - want).abs() < 1e-12, "{k}");
    }
    // 2 次元の並びは差を出さない
    assert!(r.get("map_diff").is_none());
    assert_eq!(m["compare"]["interpolated"], json!(["freqs"]));
    // 範囲の外は null
    let c = json!({"rows": [{"freqs": [0.0, 20.0, 40.0, 60.0], "t": [1.0, 1.0, 1.0, 1.0]}]});
    let m = merge(&c, &b, "B", F);
    assert_eq!(m["rows"][0]["t_diff"][3], Value::Null);
    assert!(m["rows"][0]["t_diff"][1].is_number());
    assert_eq!(m["rows"][0]["t_diff"][2], Value::Null);
    // 同じ横軸なら番号どうし。横軸そのものの差は同じでも出さない
    let m = merge(&a, &a, "B", F);
    assert!(m["rows"][0].get("t_diff").is_some());
    assert!(m["rows"][0].get("freqs_diff").is_none());
    assert!(m["compare"].get("interpolated").is_none());
    // 名指しの無い鍵は等間隔でも横軸にしない（値がたまたま等間隔の並び）: 番号どうしの差
    let m = merge(&a, &b, "B", &[]);
    assert!(m["rows"][0].get("freqs_diff").is_some());
    assert_eq!(m["rows"][0]["t_diff"][1], json!(0.9 - 24.0));
    assert!(m["compare"].get("interpolated").is_none());
}

#[test]
fn align_params_follow_the_named_argument() {
    let a = json!({"rows": [{"freqs": [0.0, 10.0, 20.0]}, {"freqs": [0.0, 15.0, 30.0]}], "size": [0.0, 1.0, 2.0]});
    let b = json!({"rows": [{"freqs": [0.0, 12.0, 24.0]}, {"freqs": [0.0, 12.0, 24.0]}], "size": [0.0, 1.5, 3.0]});
    let keys = [
        AxisKey {
            key: "freqs",
            rerun: Rerun::Points("freqs"),
        },
        AxisKey {
            key: "size",
            rerun: Rerun::Max("max"),
        },
    ];
    let e = align_params(&a, &b, &keys, &Map::new()).unwrap();
    assert_eq!(e["freqs"], json!([0.0, 10.0, 15.0, 20.0, 30.0]));
    assert_eq!(e["max"], json!(2.0));
    // 丸めだけ違う点は 1 つ
    let n = json!({"rows": [{"freqs": [0.0, 14.137667, 30.0]}, {"freqs": [0.0, 14.138, 30.0]}]});
    let e = align_params(&n, &b, &keys, &Map::new()).unwrap();
    assert_eq!(e["freqs"], json!([0.0, 14.137667, 30.0]));
    // 頼んだ引数は変えない・補間だけの横軸は渡さない・名指しの無い鍵は見ない
    let mut given = Map::new();
    given.insert("max".into(), json!(5.0));
    let keys = [
        AxisKey {
            key: "freqs",
            rerun: Rerun::No,
        },
        AxisKey {
            key: "size",
            rerun: Rerun::Max("max"),
        },
    ];
    assert!(align_params(&a, &b, &keys, &given).is_none());
    assert!(align_params(&a, &b, &[], &Map::new()).is_none());
}

#[test]
fn names_tell_the_same_file_name_apart() {
    use std::path::Path;
    let (a, c) = (Path::new("/r/A0/system.zmx"), Path::new("/r/C0/system.zmx"));
    assert_eq!(distinct_name(a, [c]), "A0/system.zmx");
    assert_eq!(distinct_name(a, [a, Path::new("/r/b.zmx")]), "system.zmx");
    let d = Path::new("/s/A0/system.zmx");
    assert_eq!(distinct_name(a, [d]), "/r/A0/system.zmx");
}

#[test]
fn maps_subtract_and_units_must_match() {
    let a = json!({"unit": "waves", "map": [[1.0, null], [2.0, 3.0]]});
    let b = json!({"unit": "waves", "map": [[0.5, 1.0], [2.0, 1.0]]});
    let m = merge(&a, &b, "B", &[]);
    assert_eq!(m["map_diff"], json!([[0.5, null], [0.0, 2.0]]));
    let c = json!({"unit": "mm", "map": [[0.5, 1.0], [2.0, 1.0]]});
    let m = merge(&a, &c, "B", &[]);
    assert!(m.get("map_diff").is_none());
    assert_eq!(m["unit_other"], json!("mm"));
}

/// 合わせる引数は今の横軸だけで決まる: 合わせて計算し直した相手で、いちばん広い視野の横軸だけが同じになっても変わらない
#[test]
fn align_params_stay_after_realigning() {
    let keys = [
        AxisKey {
            key: "freqs",
            rerun: Rerun::Points("freqs"),
        },
        AxisKey {
            key: "radius",
            rerun: Rerun::Max("max"),
        },
    ];
    let rows = |f: [&[f64]; 2], r: [&[f64]; 2]| json!({"rows": [{"freqs": f[0], "radius": r[0]}, {"freqs": f[1], "radius": r[1]}]});
    let (wide, narrow) = ([0.0, 10.0, 20.0, 30.0], [0.0, 10.0, 20.0]);
    let (far, near) = ([0.0, 2.0, 4.0], [0.0, 1.0, 2.0]);
    let now = rows([&wide, &narrow], [&far, &near]);
    let first = rows([&[0.0, 12.0], &[0.0, 12.0]], [&near, &near]);
    let e = align_params(&now, &first, &keys, &Map::new()).unwrap();
    assert_eq!(e["freqs"], json!(wide));
    assert_eq!(e["max"], json!(4.0));
    let aligned = rows([&wide, &wide], [&far, &far]);
    assert_eq!(
        align_params(&now, &aligned, &keys, &Map::new()),
        Some(e),
        "asked for other points after realigning"
    );
    // どの視野も同じなら渡さない
    assert!(align_params(&now, &now, &keys, &Map::new()).is_none());
}
