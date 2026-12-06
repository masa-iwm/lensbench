//! `lensbench_verify` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::coating::C64;
use lensbench_core::plugin::{Array, Arrays};
use serde_json::json;
use std::collections::BTreeMap;

use lensbench_verify::*;

fn f(shape: Vec<usize>, v: Vec<f64>) -> Array {
    Array::f64(shape, v).unwrap()
}

#[test]
fn abs_rel_exact_and_nan() {
    let e = f(vec![3], vec![1.0, 2.0, f64::NAN]);
    let a = f(vec![3], vec![1.0, 2.0 + 1e-9, f64::NAN]);
    let t = |abs: Option<f64>, rel: Option<f64>| Tol {
        abs,
        rel,
        ..Default::default()
    };
    assert!(compare_one("x", Some(&a), &e, &t(Some(2e-9), None)).passed);
    assert!(!compare_one("x", Some(&a), &e, &t(Some(5e-10), None)).passed);
    // 相対は基準の最大（2）に対して: 1e-9 / 2
    let r = compare_one("x", Some(&a), &e, &t(None, Some(6e-10)));
    assert!(r.passed && (r.max_rel - 0.5e-9).abs() < 1e-15 && r.worst == Some(1));
    let ex = Tol {
        exact: true,
        ..Default::default()
    };
    assert!(!compare_one("x", Some(&a), &e, &ex).passed);
    assert!(compare_one("x", Some(&e), &e, &ex).passed);
    // 片方だけ NaN（けられ）は許容差によらず不一致
    let b = f(vec![3], vec![1.0, 2.0, 3.0]);
    let r = compare_one("x", Some(&b), &e, &t(Some(1e9), None));
    assert!(!r.passed && r.mismatched == 1);
    // 形の違い・出力にない
    assert!(compare_one(
        "x",
        Some(&f(vec![2], vec![1.0, 2.0])),
        &e,
        &t(Some(1.0), None)
    )
    .error
    .is_some());
    assert!(compare_one("x", None, &e, &t(Some(1.0), None))
        .error
        .is_some());
    // 形 [] と [1] は同じ扱い
    assert!(compare_one("x", Some(&Array::scalar(1.0)), &f(vec![1], vec![1.0]), &ex).passed);
}

#[test]
fn complex_and_bool() {
    let c = |v: Vec<(f64, f64)>| {
        Array::c64(
            vec![v.len()],
            v.into_iter().map(|(a, b)| C64::new(a, b)).collect(),
        )
        .unwrap()
    };
    let e = c(vec![(1.0, 0.0), (0.0, 2.0)]);
    let a = c(vec![(1.0, 0.0), (0.0, 2.0 + 2e-9)]);
    let tol = Tol {
        rel: Some(1.1e-9),
        ..Default::default()
    };
    assert!(compare_one("j", Some(&a), &e, &tol).passed);
    // 値でない成分は f64 と同じ約束: NaN 同士・同じ Inf は一致、NaN と Inf は不一致
    let (nan, inf) = (f64::NAN, f64::INFINITY);
    let n1 = c(vec![(nan, 0.0), (inf, 1.0)]);
    assert!(compare_one("j", Some(&n1), &n1, &tol).passed);
    let n2 = c(vec![(inf, 0.0), (inf, 1.0)]);
    let r = compare_one("j", Some(&n2), &n1, &tol);
    assert!(!r.passed && r.mismatched == 1);
    let n3 = c(vec![(nan, 0.0), (-inf, 1.0)]);
    let r = compare_one("j", Some(&n3), &n1, &tol);
    assert!(!r.passed && r.mismatched == 1);
    let b1 = Array::bool(vec![2], vec![true, false]).unwrap();
    let b2 = Array::bool(vec![2], vec![true, true]).unwrap();
    let r = compare_one("ok", Some(&b2), &b1, &tol);
    assert!(!r.passed && r.mismatched == 1);
    assert!(compare_one("ok", Some(&b1), &b1, &tol).passed);
    assert!(compare_one("ok", Some(&a), &b1, &tol).error.is_some());
}

#[test]
fn json_arrays_round_trip() {
    for v in [
        json!(1.5),
        json!([[1.0, 2.0], [3.0, null]]),
        json!([true, false]),
        json!({"re": [1.0, 2.0], "im": [0.5, "inf"]}),
        json!([]),
    ] {
        let a = array_from_json(&v).unwrap();
        assert_eq!(array_to_json(&a), v, "{v}");
    }
    assert_eq!(
        array_from_json(&json!([[1.0], [2.0]])).unwrap().shape,
        vec![2, 1]
    );
    assert!(array_from_json(&json!([[1.0], [2.0, 3.0]])).is_err());
    assert!(array_from_json(&json!([[1.0], 2.0])).is_err());
    assert!(array_from_json(&json!(["a"])).is_err());
}

#[test]
fn every_expected_needs_a_check() {
    let e = Arrays::from([
        ("a".into(), Array::scalar(1.0)),
        ("b".into(), Array::scalar(1.0)),
    ]);
    let checks = BTreeMap::from([(
        "a".to_string(),
        Tol {
            exact: true,
            ..Default::default()
        },
    )]);
    let err = compare(&e, &e, &checks).unwrap_err();
    assert!(err.contains('b'), "{err}");
}
