//! `lensbench_project::lenient` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use ciborium::value::Value as C;

use lensbench_project::lenient::*;
use serde::Deserialize;

#[derive(Deserialize, Debug, PartialEq)]
struct S {
    t: f64,
    n: usize,
    v: Vec<f64>,
    o: Option<f64>,
    e: E,
}

#[derive(Deserialize, Debug, PartialEq)]
enum E {
    A,
    B { x: f64 },
}

fn c(v: serde_json::Value) -> C {
    lensbench_project::sysfile::from_json(v).unwrap()
}

#[test]
fn integers_in_float_fields_and_paths() {
    let s: S = decode(
        c(serde_json::json!({
            "t": 3, "n": 2, "v": [0, 2e-5, {"$f": "inf"}], "o": null, "e": {"B": {"x": 1}}
        })),
        "s",
    )
    .unwrap();
    assert_eq!((s.t, s.n, s.o), (3.0, 2, None));
    assert_eq!(s.v[..2], [0.0, 2e-5]);
    assert!(s.v[2].is_infinite());
    assert_eq!(s.e, E::B { x: 1.0 });
    let a: E = decode(c(serde_json::json!("A")), "e").unwrap();
    assert_eq!(a, E::A);
    let e = decode::<Vec<S>>(
        c(serde_json::json!([
            { "t": 1, "n": 1, "v": [], "o": 1, "e": "A" },
            { "t": "x", "n": 1, "v": [], "o": 1, "e": "A" },
        ])),
        "v",
    )
    .unwrap_err();
    assert!(
        e.message().unwrap_or_default().starts_with("v[1].t: "),
        "{e}"
    );
    // 一番外で足りない欄は道なし
    let e = decode::<S>(c(serde_json::json!({})), "s").unwrap_err();
    assert!(
        e.message()
            .unwrap_or_default()
            .starts_with("s: missing field"),
        "{e}"
    );
}
