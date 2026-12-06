//! `lensbench_analysis::nan` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use serde::Deserialize;

#[test]
fn nulls_read_as_nan() {
    #[derive(Deserialize)]
    struct T {
        #[serde(deserialize_with = "lensbench_analysis::nan::f")]
        x: f64,
        #[serde(deserialize_with = "lensbench_analysis::nan::v")]
        y: Vec<f64>,
    }
    let t: T = serde_json::from_str(r#"{"x": null, "y": [1, null]}"#).unwrap();
    assert!(t.x.is_nan() && t.y[0] == 1.0 && t.y[1].is_nan());
}
