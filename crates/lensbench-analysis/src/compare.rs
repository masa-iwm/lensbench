//! 比べる相手の結果を並べた JSON（GUI の表・JSON の見方と保存・コピー、CLI の `--compare`）。同じ解析の 2 つの結果
//! （今と相手）の同じ形のところで、値の鍵 `k` の隣に相手の値 `k_other` と差 `k_diff`（今 − 相手）を足す。
//! 解析ごとには書かない
//!
//! - 数・数の並び（地図の行の並びも）: `k`・`k_other`・`k_diff`。並びの長さが違えば差は出さない
//! - 同じ整数（視野の番号・数など）はそのまま 1 つ（差の列を増やさない）
//! - オブジェクト・同じ長さのオブジェクトの並び（表の行）: 中で同じように
//! - 文字列など: 違えば `k_other` だけ
//! - 頭の `compare`: 相手の名前（`with`）と差の向き
//!
//! 結果の `unit` が違えば差は出さない（相手の値だけ）

use serde_json::{json, Map, Value};

/// 相手の値の鍵の後ろ
pub const OTHER: &str = "_other";
/// 差（今 − 相手）の鍵の後ろ
pub const DIFF: &str = "_diff";

/// 今の結果 now に相手の結果 other（名前 with）を並べた JSON
pub fn merge(now: &Value, other: &Value, with: &str) -> Value {
    let diff = match (now.get("unit"), other.get("unit")) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    };
    let mut v = merge_value(now, other, diff);
    if let Value::Object(o) = &mut v {
        o.insert(
            "compare".into(),
            json!({ "with": with, "diff": "this - other" }),
        );
    }
    v
}

/// 数か数の並び（入れ子も）の差。形が違えば None
fn num_diff(a: &Value, b: &Value) -> Option<Value> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let d = x.as_f64()? - y.as_f64()?;
            Some(if d.is_finite() { json!(d) } else { Value::Null })
        }
        (Value::Null | Value::Number(_), Value::Null | Value::Number(_)) => Some(Value::Null),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() && !x.is_empty() => x
            .iter()
            .zip(y)
            .map(|(p, q)| num_diff(p, q))
            .collect::<Option<Vec<_>>>()
            .map(Value::Array),
        _ => None,
    }
}

/// 整数か整数の並び
fn integers(v: &Value) -> bool {
    match v {
        Value::Number(n) => n.is_i64() || n.is_u64(),
        Value::Array(a) => !a.is_empty() && a.iter().all(integers),
        _ => false,
    }
}

/// オブジェクトの並び
fn objects(v: &Value) -> Option<&Vec<Value>> {
    v.as_array()
        .filter(|a| !a.is_empty() && a.iter().all(Value::is_object))
}

fn merge_value(a: &Value, b: &Value, diff: bool) -> Value {
    match (a, b) {
        (Value::Object(ao), Value::Object(bo)) => {
            let mut out = Map::new();
            for (k, x) in ao {
                let Some(y) = bo.get(k) else {
                    out.insert(k.clone(), x.clone());
                    continue;
                };
                let nested = (x.is_object() && y.is_object())
                    || matches!((objects(x), objects(y)), (Some(p), Some(q)) if p.len() == q.len());
                if nested {
                    out.insert(k.clone(), merge_value(x, y, diff));
                    continue;
                }
                out.insert(k.clone(), x.clone());
                if x == y && (integers(x) || !(x.is_number() || x.is_array())) {
                    continue;
                }
                out.insert(format!("{k}{OTHER}"), y.clone());
                if let Some(d) = diff.then(|| num_diff(x, y)).flatten() {
                    out.insert(format!("{k}{DIFF}"), d);
                }
            }
            for (k, y) in bo {
                if !ao.contains_key(k) {
                    out.insert(format!("{k}{OTHER}"), y.clone());
                }
            }
            Value::Object(out)
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => Value::Array(
            x.iter()
                .zip(y)
                .map(|(p, q)| merge_value(p, q, diff))
                .collect(),
        ),
        _ => a.clone(),
    }
}

/// 鍵 k が相手の値・差の鍵なら、もとの鍵と、差なら true
pub fn split_key(k: &str) -> Option<(&str, bool)> {
    if let Some(b) = k.strip_suffix(DIFF) {
        return Some((b, true));
    }
    k.strip_suffix(OTHER).map(|b| (b, false))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let m = merge(&a, &b, "B");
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
    }

    #[test]
    fn maps_subtract_and_units_must_match() {
        let a = json!({"unit": "waves", "map": [[1.0, null], [2.0, 3.0]]});
        let b = json!({"unit": "waves", "map": [[0.5, 1.0], [2.0, 1.0]]});
        let m = merge(&a, &b, "B");
        assert_eq!(m["map_diff"], json!([[0.5, null], [0.0, 2.0]]));
        let c = json!({"unit": "mm", "map": [[0.5, 1.0], [2.0, 1.0]]});
        let m = merge(&a, &c, "B");
        assert!(m.get("map_diff").is_none());
        assert_eq!(m["unit_other"], json!("mm"));
    }
}
