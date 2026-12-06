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
//!
//! 横軸: 解析が名指しした鍵（[`AxisKey`]、MTF の周波数・包囲エネルギーの半径など解析が自動で決める軸）の数の並びは
//! 横軸。今と相手で横軸が違えば、同じオブジェクトとその中の、横軸と同じ長さの数の並びは、相手の値を今の横軸へ
//! 線形に補間してから引く（範囲の外は null）。横軸そのものは差を出さず、`compare.interpolated` に鍵を挙げる。
//! 長さの同じ違う横軸が 2 つあるとき・2 次元の並び（地図）は差を出さない。名指しの無い鍵は、たまたま等間隔の値の
//! 並びでも横軸とみなさない

use serde_json::{json, Map, Value};

/// 相手の値の鍵の後ろ
pub const OTHER: &str = "_other";
/// 差（今 − 相手）の鍵の後ろ
pub const DIFF: &str = "_diff";

/// 解析が自動で決める横軸の鍵（[`crate::Analysis::axes`]）。結果の中のこの名前の数の並びが横軸
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AxisKey {
    /// 結果の中の鍵（どの深さでも）
    pub key: &'static str,
    /// 相手を今の横軸で計算し直すときの引数（[`align_params`]）
    pub rerun: Rerun,
}

/// 横軸が違うときに相手へ渡す引数
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rerun {
    /// 渡さない（相手の値を今の横軸へ補間）
    No,
    /// この名前の数の並びの引数に今の横軸の点を全部渡す（MTF の `freqs`。相手は今の点で計算するので補間しない）
    Points(&'static str),
    /// この名前の数の引数に今の横軸の端（絶対値の最大）を渡す（包囲エネルギーの `max`。点の数が同じなら同じ点）
    Max(&'static str),
}

/// 今の結果 now に相手の結果 other（名前 with）を並べた JSON。axes は解析の横軸（[`crate::Analysis::axes`]）
pub fn merge(now: &Value, other: &Value, with: &str, axes: &[AxisKey]) -> Value {
    let diff = match (now.get("unit"), other.get("unit")) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    };
    let mut cx = Cx {
        diff,
        keys: axes,
        axes: Vec::new(),
        interpolated: Vec::new(),
    };
    let mut v = merge_value(now, other, &mut cx);
    if let Value::Object(o) = &mut v {
        let mut c = json!({ "with": with, "diff": "this - other" });
        if !cx.interpolated.is_empty() {
            cx.interpolated.sort();
            cx.interpolated.dedup();
            c["interpolated"] = json!(cx.interpolated);
        }
        o.insert("compare".into(), c);
    }
    v
}

/// 違う横軸 1 つ（今の値・相手の値、長さは今と相手で別々）
#[derive(Clone)]
struct Axis {
    now: Vec<f64>,
    other: Vec<f64>,
}

struct Cx<'k> {
    diff: bool,
    /// 解析の横軸の鍵
    keys: &'k [AxisKey],
    /// 外のオブジェクトから効いている違う横軸
    axes: Vec<Axis>,
    /// 補間した横軸の鍵
    interpolated: Vec<String>,
}

/// 数の並び（null は NaN）
fn nums(v: &Value) -> Option<Vec<f64>> {
    v.as_array()?
        .iter()
        .map(|x| match x {
            Value::Null => Some(f64::NAN),
            _ => x.as_f64(),
        })
        .collect()
}

/// 横軸の値: 増えるか減る数の並び（2 つ以上。今の横軸の点を足して頼み直した相手は等間隔でない）
fn mono(v: &Value) -> Option<Vec<f64>> {
    let a = nums(v)?;
    let up = |w: &[f64]| w[1] > w[0];
    let down = |w: &[f64]| w[1] < w[0];
    (a.len() >= 2
        && a.iter().all(|x| x.is_finite())
        && (a.windows(2).all(up) || a.windows(2).all(down)))
    .then_some(a)
}

/// 2 つの横軸が同じか
fn same_axis(a: &[f64], b: &[f64]) -> bool {
    let span = a
        .iter()
        .chain(b)
        .fold(0.0_f64, |m, x| m.max(x.abs()))
        .max(1e-300);
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-9 * span)
}

/// 相手の値 y（横軸 xs）を x で線形に補間（範囲の外・NaN は NaN）
fn interp(xs: &[f64], y: &[f64], x: f64) -> f64 {
    let up = xs[xs.len() - 1] >= xs[0];
    let k = xs.partition_point(|&t| if up { t < x } else { t > x });
    if k < xs.len() && xs[k] == x {
        return y[k];
    }
    if k == 0 || k >= xs.len() {
        return f64::NAN;
    }
    let (x0, x1) = (xs[k - 1], xs[k]);
    let f = (x - x0) / (x1 - x0);
    y[k - 1] + f * (y[k] - y[k - 1])
}

/// 横軸が違うときの差（1 次元の並びで長さが今・相手の横軸に合うものだけ。合う横軸が 1 つでなければ None）
fn axis_diff(x: &Value, y: &Value, axes: &[Axis]) -> Option<Value> {
    let (a, b) = (nums(x)?, nums(y)?);
    let mut hits = axes
        .iter()
        .filter(|ax| ax.now.len() == a.len() && ax.other.len() == b.len());
    let ax = hits.next()?;
    if hits.next().is_some() {
        return None;
    }
    Some(Value::Array(
        a.iter()
            .zip(&ax.now)
            .map(|(&v, &t)| {
                let d = v - interp(&ax.other, &b, t);
                if d.is_finite() {
                    json!(d)
                } else {
                    Value::Null
                }
            })
            .collect(),
    ))
}

/// 並びの中に、違う横軸と同じ長さの並びがあるか（補間できない差を出さない）
fn touches(v: &Value, axes: &[Axis]) -> bool {
    match v {
        Value::Array(a) => {
            axes.iter()
                .any(|ax| ax.now.len() == a.len() || ax.other.len() == a.len())
                || a.iter().any(|x| touches(x, axes))
        }
        _ => false,
    }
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

/// k が解析の横軸の鍵か
fn is_axis(keys: &[AxisKey], k: &str) -> bool {
    keys.iter().any(|a| a.key == k)
}

fn merge_value(a: &Value, b: &Value, cx: &mut Cx) -> Value {
    match (a, b) {
        (Value::Object(ao), Value::Object(bo)) => {
            // このオブジェクトの違う横軸（中のオブジェクトにも効く）
            let outer = cx.axes.len();
            for (k, x) in ao.iter().filter(|(k, _)| is_axis(cx.keys, k)) {
                if let (Some(p), Some(q)) = (mono(x), bo.get(k).and_then(mono)) {
                    if !same_axis(&p, &q) {
                        cx.axes.push(Axis { now: p, other: q });
                        cx.interpolated.push(k.clone());
                    }
                }
            }
            let mut out = Map::new();
            for (k, x) in ao {
                let Some(y) = bo.get(k) else {
                    out.insert(k.clone(), x.clone());
                    continue;
                };
                let nested = (x.is_object() && y.is_object())
                    || matches!((objects(x), objects(y)), (Some(p), Some(q)) if p.len() == q.len());
                if nested {
                    out.insert(k.clone(), merge_value(x, y, cx));
                    continue;
                }
                out.insert(k.clone(), x.clone());
                if x == y && (integers(x) || !(x.is_number() || x.is_array())) {
                    continue;
                }
                out.insert(format!("{k}{OTHER}"), y.clone());
                // 横軸そのものは（同じでも違っても）差を出さない
                if !cx.diff || is_axis(cx.keys, k) {
                    continue;
                }
                let d = if cx.axes.is_empty() {
                    num_diff(x, y)
                } else if let Some(d) = axis_diff(x, y, &cx.axes) {
                    Some(d)
                } else if touches(x, &cx.axes) || touches(y, &cx.axes) {
                    None
                } else {
                    num_diff(x, y)
                };
                if let Some(d) = d {
                    out.insert(format!("{k}{DIFF}"), d);
                }
            }
            for (k, y) in bo {
                if !ao.contains_key(k) {
                    out.insert(format!("{k}{OTHER}"), y.clone());
                }
            }
            cx.axes.truncate(outer);
            Value::Object(out)
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => Value::Array(
            x.iter()
                .zip(y)
                .map(|(p, q)| merge_value(p, q, cx))
                .collect(),
        ),
        _ => a.clone(),
    }
}

/// 今と相手で違う横軸（鍵と今の値。同じ鍵が何か所にもあれば（視野ごとの周波数など）今の値を合わせて並べたもの）
pub fn differing_axes(now: &Value, other: &Value, keys: &[AxisKey]) -> Vec<(String, Vec<f64>)> {
    fn walk(a: &Value, b: &Value, keys: &[AxisKey], out: &mut Vec<(String, Vec<f64>)>) {
        match (a, b) {
            (Value::Object(ao), Value::Object(bo)) => {
                for (k, x) in ao {
                    let Some(y) = bo.get(k) else { continue };
                    if !is_axis(keys, k) {
                        walk(x, y, keys, out);
                        continue;
                    }
                    if let (Some(p), Some(q)) = (mono(x), mono(y)) {
                        if !same_axis(&p, &q) {
                            match out.iter_mut().find(|o| &o.0 == k) {
                                Some(o) => o.1.extend(p),
                                None => out.push((k.clone(), p)),
                            }
                        }
                    }
                }
            }
            (Value::Array(x), Value::Array(y)) => {
                for (p, q) in x.iter().zip(y) {
                    walk(p, q, keys, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(now, other, keys, &mut out);
    for o in &mut out {
        o.1.sort_by(f64::total_cmp);
        // 視野ごとの横軸で丸めだけ違う点（14.137667 と 14.138）は 1 つにする（間は横軸の幅の [`NEAR`] 以下なので、
        // 補間しても値はほとんど変わらない。相手の計算を増やさない）
        let span = o.1.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        o.1.dedup_by(|b, a| (*b - *a).abs() <= NEAR * span);
    }
    out
}

/// 視野ごとの横軸を合わせるとき、同じ点とみなす間隔（横軸の幅に対して）
pub const NEAR: f64 = 1e-4;

/// 相手を今の横軸で計算し直すための引数（横軸が違うとき。補間の誤差を無くす）。横軸ごとの [`Rerun`] に従い、
/// 点の引数（MTF の `freqs` など）には今の横軸（視野ごとに違えば全部の点。横軸の幅の [`NEAR`] より近い点は 1 つにし、
/// それ以外はどの視野の点も補間でなく同じ点の値になる）、端の引数（`max`）には今の横軸の端を渡す。given（頼んだ引数）に既にある鍵は
/// 変えない。渡すものが無ければ None（差は補間で）
pub fn align_params(
    now: &Value,
    other: &Value,
    axes: &[AxisKey],
    given: &Map<String, Value>,
) -> Option<Map<String, Value>> {
    let mut extra = Map::new();
    for (k, a) in differing_axes(now, other, axes) {
        let Some(ax) = axes.iter().find(|x| x.key == k) else {
            continue;
        };
        let (name, v) = match ax.rerun {
            Rerun::No => continue,
            Rerun::Points(n) => (n, json!(a)),
            Rerun::Max(n) => (n, json!(a.iter().fold(0.0_f64, |m, x| m.max(x.abs())))),
        };
        if !given.contains_key(name) && !extra.contains_key(name) {
            extra.insert(name.into(), v);
        }
    }
    (!extra.is_empty()).then_some(extra)
}

/// 文書・ファイルの見せる名前: ファイル名。同じファイル名のほかのファイル（others）があれば親のフォルダの名前を
/// 前に足し（`A0/system.zmx`）、それでも重なれば全部のパス
pub fn distinct_name<'a>(
    p: &std::path::Path,
    others: impl IntoIterator<Item = &'a std::path::Path>,
) -> String {
    let file = |q: &std::path::Path| q.file_name().map(|n| n.to_string_lossy().into_owned());
    let two = |q: &std::path::Path| match (q.parent().and_then(|d| d.file_name()), file(q)) {
        (Some(d), Some(f)) => Some(format!("{}/{f}", d.to_string_lossy())),
        _ => None,
    };
    let Some(name) = file(p) else {
        return p.display().to_string();
    };
    let same: Vec<&std::path::Path> = others
        .into_iter()
        .filter(|q| *q != p && file(q).as_deref() == Some(name.as_str()))
        .collect();
    if same.is_empty() {
        return name;
    }
    match two(p) {
        Some(t) if same.iter().all(|q| two(q).as_deref() != Some(t.as_str())) => t,
        _ => p.display().to_string(),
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
        let n =
            json!({"rows": [{"freqs": [0.0, 14.137667, 30.0]}, {"freqs": [0.0, 14.138, 30.0]}]});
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
}
