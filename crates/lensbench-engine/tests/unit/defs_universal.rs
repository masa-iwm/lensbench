//! `lensbench_engine::defs::universal` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::{Analysis, Cx};
use lensbench_core::{Result, System};
use serde_json::{json, Value};

use lensbench_engine::defs::universal::*;

fn a0() -> System {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap()
}

fn run(s: &System, p: Value) -> Result<UniversalPlotOut> {
    let p: UniversalPlotParams = serde_json::from_value(p).unwrap();
    UniversalPlot.run(&Cx::new(s), &p)
}

/// 焦点距離は像面の手前の厚さに依らない。値は今の系の値と同じ
#[test]
fn efl_against_back_focus_is_flat() {
    let s = a0();
    let o = run(&s, json!({"term": "EFFL", "x_steps": 5})).unwrap();
    assert_eq!(o.x, format!("{}.t", s.image() - 1));
    assert_eq!(o.values.len(), 1);
    let now = o.now.unwrap();
    for v in &o.values[0] {
        assert!((v.unwrap() - now).abs() < 1e-9 * now.abs());
    }
    // 範囲は今の値の ±10%（0 なら ±1）
    let t = o.x_now.unwrap();
    if t == 0.0 {
        assert_eq!(o.x_values, vec![-1.0, -0.5, 0.0, 0.5, 1.0]);
        return;
    }
    assert!(
        (o.x_values[0] - (t - 0.1 * t.abs())).abs() < 1e-12,
        "{t} {:?}",
        o.x_values
    );
    assert!((o.x_values[4] - (t + 0.1 * t.abs())).abs() < 1e-12);
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
}

/// JSON の項と演算子の行が同じ値。面の曲率を振ると焦点距離が変わる
#[test]
fn json_term_and_operand_row_agree() {
    let s = a0();
    let a = run(
        &s,
        json!({"term": {"type": "paraxial", "q": "efl"}, "x": "1.c", "x_steps": 3}),
    )
    .unwrap();
    let b = run(&s, json!({"term": "EFFL 0 0", "x": "1.c", "x_steps": 3})).unwrap();
    assert_eq!(a.values, b.values);
    assert_eq!(b.operand, "EFFL 0 0");
    let v: Vec<f64> = a.values[0].iter().map(|v| v.unwrap()).collect();
    assert!(v[0] != v[2]);
    // 中の点は今の系
    assert!((v[1] - a.now.unwrap()).abs() < 1e-9);
}

/// 2-D: 瞳の座標の鍵を振る（既定の範囲 −1〜1）。並びは [y][x]
#[test]
fn two_d_over_term_keys() {
    let s = a0();
    let o = run(
        &s,
        json!({"term": {"type": "ray", "field": 1, "q": "y"}, "x": "@px", "y": "@py",
               "x_steps": 3, "y_steps": 5}),
    )
    .unwrap();
    assert_eq!(o.values.len(), 5);
    assert_eq!(o.values[0].len(), 3);
    assert_eq!(o.x_values, vec![-1.0, 0.0, 1.0]);
    assert_eq!(o.y_values[0], -1.0);
    // 光線の y は py に従って増え、px には（軸上の視野で）対称
    let at = |j: usize, i: usize| o.values[j][i].unwrap();
    assert!(at(0, 1) * at(4, 1) < 0.0);
    assert!((at(2, 0) - at(2, 2)).abs() < 1e-9);
}

/// 誤り: 知らない演算子・パラメータ、同じ両端
#[test]
fn errors() {
    let s = a0();
    let e = |p: Value| run(&s, p).unwrap_err().to_string();
    assert!(e(json!({"term": "XXXX"})).contains("XXXX"));
    assert!(e(json!({"term": "EFFL", "x": "nope"})).contains("nope"));
    assert!(e(json!({"term": "EFFL", "x": "1.c", "x_min": 0.1, "x_max": 0.1})).contains("range"));
    assert!(e(json!({"term": "EFFL", "x": "@"})).contains("@"));
}
