//! .zmx の公差の行（[`lensbench_formats::zmx::tol`]、OpticStudio の Tolerance Data Editor）を公差の設定の JSON
//! （[`crate::tolerance`] の表の `tols`・`compensators`・`seed`）に写す。
//!
//! 写せる演算子は lensbench の公差で同じずれを表せるものだけ。写せない行は行番号つきの注意にして飛ばし、残りで設定を作る。
//! 長さはレンズ単位から mm に直す。行の `label` は `TRAD 3 0` の形（演算子と Int1・Int2）。
//!
//! | 行 | 写し先 |
//! |---|---|
//! | `TRAD s` | 曲率半径 `s.r`（Int3 の Code が 1 なら公称に対する %、`relative`）。平面には付けない |
//! | `TCUR s` | 曲率 `s.c` [1/mm] |
//! | `TCON s` | 円錐係数 `s.k` |
//! | `TTHI s a` | 厚さ `s.t`。a ≠ s なら a の厚さを逆の符号で動かす（`scale` [1, −1]） |
//! | `TPAR s n` | 偶数次非球面の PARM n（r^{2n} の係数）`s.a{2n}`。ほかの種類は注意 |
//! | `TSDX`・`TSDY`・`TSTX`・`TSTY s` | 面だけの偏心・傾き `s.dx`・`s.dy`・`s.tx`・`s.ty` |
//! | `TEDX`・`TEDY`・`TETX`・`TETY`・`TETZ a b` | 面 a〜b の玉の偏心・傾き（範囲の同じ玉があればその玉、無ければ `s{a}_{b}` の名前で作る）。回転の中心は `MPVT` |
//! | `TIND`・`TABB s` | ガラスの nd・vd のずれ `s.nd`・`s.vd` |
//! | `COMP s c` | 補償子: c = 0 厚さ `s.t`・1 曲率 `s.c`・2 円錐係数 `s.k`（Min・Max を範囲に） |
//! | `CPAR s n` | 補償子: 偶数次非球面の PARM n |
//! | `STAT t n` | 後の行の分布: t = 0 正規（±n σ で切る）・1 一様。2（放物）・3（利用者定義）は注意 |
//! | `MPVT c` | 後の玉の偏心・傾きの回転の中心: 0 前の頂点・1 後ろの頂点。2〜4（機械端・幾何中心）は注意 |
//! | `SEED n` | 乱数の種（0 はそのまま既定） |
//! | `TOFF`・`COMM` | コメント（飛ばす） |
//!
//! ほかの演算子（TFRN・TIRX・TIRY・TIRR・TEXI・TEZI・ISOA〜D・TSDR・TEDR・膜・Roll・利用者定義の偏心・非順次・
//! TMCO・CMCO・CNPA・CNPS・SAVE・TWAV など）はまだ写さず、注意にする。

use lensbench_core::surface::SurfType;
use lensbench_core::System;
use lensbench_formats::zmx::tol::{TolData, TolRow};
use serde_json::{json, Value};

/// .zmx から写した公差
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZmxTol {
    /// 個別の公差（`tols` の並び）
    pub tols: Vec<Value>,
    /// 補償子（`compensators` の並び）
    pub compensators: Vec<Value>,
    /// 乱数の種（SEED。0 か無ければ None）
    pub seed: Option<u64>,
    /// 飛ばした行などの注意
    pub notes: Vec<String>,
}

impl ZmxTol {
    /// 設定の JSON v に足す（`tols`・`compensators` は後ろに足し、`seed` は無いときだけ入れる）
    pub fn merge_into(&self, v: &mut Value) {
        if !v.is_object() {
            *v = json!({});
        }
        let Value::Object(o) = v else { return };
        for (k, xs) in [("tols", &self.tols), ("compensators", &self.compensators)] {
            if xs.is_empty() {
                continue;
            }
            let e = o.entry(k).or_insert_with(|| json!([]));
            if !e.is_array() {
                let one = e.take();
                *e = json!([one]);
            }
            if let Value::Array(a) = e {
                a.extend(xs.iter().cloned());
            }
        }
        if let Some(s) = self.seed {
            o.entry("seed").or_insert(json!(s));
        }
    }
}

/// 写すときの状態（STAT・MPVT は後の行に効く）
struct State {
    dist: Option<String>,
    pivot: i64,
}

/// .zmx の公差の行を設定に写す。玉の偏心・傾きで範囲の同じ玉が無ければ、すべての構成の系に玉を定義する
pub fn tols_from_zmx(d: &TolData, configs: &mut [System]) -> ZmxTol {
    let mut z = ZmxTol::default();
    let mut st = State {
        dist: None,
        pivot: 0,
    };
    for r in &d.rows {
        if let Err(e) = row(r, d.lens_unit_mm, configs, &mut st, &mut z) {
            z.notes
                .push(format!("tolerance row {} ({}): {e}", r.row, r.op));
        }
    }
    z
}

fn row(
    r: &TolRow,
    lu: f64,
    configs: &mut [System],
    st: &mut State,
    z: &mut ZmxTol,
) -> Result<(), String> {
    let s0 = configs.first().ok_or("no configurations")?;
    let ima = s0.image();
    let [i1, i2] = r.ints;
    let int3 = r.rest.first().copied().unwrap_or(0.0) as i64;
    let surf = |k: i64| -> Result<usize, String> {
        if k >= 1 && (k as usize) < ima {
            Ok(k as usize)
        } else {
            Err(format!("surface {k} (1 to {})", ima - 1))
        }
    };
    let label = format!("{} {i1} {i2}", r.op);
    let item = |param: Value, lo: f64, hi: f64, st: &State| -> Value {
        let mut v = json!({"label": label, "lo": lo, "hi": hi});
        match param {
            Value::Array(_) => v["params"] = param,
            p => v["param"] = p,
        }
        if let Some(d) = &st.dist {
            v["dist"] = json!(d);
        }
        v
    };
    let (lo, hi) = (r.min, r.max);
    match r.op.as_str() {
        "TOFF" | "COMM" => {}
        "TRAD" => {
            let s = surf(i1)?;
            if s0.surfaces[s].c == 0.0 {
                return Err("the surface is plane (no radius to vary)".into());
            }
            let v = match int3 {
                0 => item(json!(format!("{s}.r")), lo * lu, hi * lu, st),
                1 => {
                    let mut v = item(json!(format!("{s}.r")), lo / 100.0, hi / 100.0, st);
                    v["relative"] = json!(true);
                    v
                }
                c => return Err(format!("Code {c} (0 lens units, 1 percent)")),
            };
            z.tols.push(v);
        }
        "TCUR" => {
            let s = surf(i1)?;
            z.tols
                .push(item(json!(format!("{s}.c")), lo / lu, hi / lu, st));
        }
        "TCON" => {
            let s = surf(i1)?;
            z.tols.push(item(json!(format!("{s}.k")), lo, hi, st));
        }
        "TTHI" => {
            let s = surf(i1)?;
            let a = surf(i2)?;
            let v = if a == s {
                item(json!(format!("{s}.t")), lo * lu, hi * lu, st)
            } else {
                let mut v = item(
                    json!([format!("{s}.t"), format!("{a}.t")]),
                    lo * lu,
                    hi * lu,
                    st,
                );
                v["scale"] = json!([1.0, -1.0]);
                v
            };
            z.tols.push(v);
        }
        "TPAR" => {
            let (p, f) = parm(s0, surf(i1)?, i2, lu)?;
            z.tols.push(item(json!(p), lo * f, hi * f, st));
        }
        "TSDX" | "TSDY" | "TSTX" | "TSTY" => {
            let s = surf(i1)?;
            let (k, f) = match r.op.as_str() {
                "TSDX" => ("dx", lu),
                "TSDY" => ("dy", lu),
                "TSTX" => ("tx", 1.0),
                _ => ("ty", 1.0),
            };
            z.tols
                .push(item(json!(format!("{s}.{k}")), lo * f, hi * f, st));
        }
        "TEDX" | "TEDY" | "TETX" | "TETY" | "TETZ" => {
            let (a, b) = (surf(i1)?, surf(i2)?);
            if a > b {
                return Err(format!("first surface {a} after last surface {b}"));
            }
            let name = unit_for(configs, a, b, st.pivot)?;
            let (k, f) = match r.op.as_str() {
                "TEDX" => ("dx", lu),
                "TEDY" => ("dy", lu),
                "TETX" => ("tx", 1.0),
                "TETY" => ("ty", 1.0),
                _ => ("tz", 1.0),
            };
            z.tols
                .push(item(json!(format!("{name}.{k}")), lo * f, hi * f, st));
        }
        "TIND" | "TABB" => {
            let s = surf(i1)?;
            let k = if r.op == "TIND" { "nd" } else { "vd" };
            z.tols.push(item(json!(format!("{s}.{k}")), lo, hi, st));
        }
        "COMP" => {
            let s = surf(i1)?;
            let (k, f) = match i2 {
                0 => ("t", lu),
                1 => ("c", 1.0 / lu),
                2 => ("k", 1.0),
                c => return Err(format!("Code {c} (0 thickness, 1 curvature, 2 conic)")),
            };
            z.compensators
                .push(comp(format!("{s}.{k}"), lo * f, hi * f));
        }
        "CPAR" => {
            let (p, f) = parm(s0, surf(i1)?, i2, lu)?;
            z.compensators.push(comp(p, lo * f, hi * f));
        }
        "STAT" => {
            st.dist = match i1 {
                0 => Some(if i2 > 0 {
                    format!("normal:{i2}")
                } else {
                    "normal".into()
                }),
                1 => Some("uniform".into()),
                t => {
                    return Err(format!(
                        "distribution {t} (2 parabolic and 3 user defined are not supported; 0 normal and 1 uniform)"
                    ))
                }
            };
        }
        "MPVT" => {
            if !matches!(i1, 0 | 1) {
                st.pivot = 0;
                return Err(format!(
                    "pivot {i1} (0 front vertex and 1 back vertex are supported; using the front vertex)"
                ));
            }
            st.pivot = i1;
        }
        "SEED" => {
            if i1 > 0 {
                z.seed = Some(i1 as u64);
            }
        }
        op => return Err(format!("{op} is not supported yet (the row is skipped)")),
    }
    Ok(())
}

/// 補償子の JSON（範囲が両方 0 なら範囲なし）
fn comp(p: String, lo: f64, hi: f64) -> Value {
    if lo == 0.0 && hi == 0.0 {
        json!(p)
    } else {
        json!({"param": p, "lo": lo, "hi": hi})
    }
}

/// 偶数次非球面の PARM n の名前と、レンズ単位からの換算の数（r^{2n} の係数は 長さ^{1−2n}）
fn parm(s: &System, j: usize, n: i64, lu: f64) -> Result<(String, f64), String> {
    let t = s.surfaces[j].typ();
    if t != SurfType::EvenAsph {
        return Err(format!(
            "parameter {n} of a {t:?} surface (only even asphere PARM 1 to 8 are supported)"
        ));
    }
    if !(1..=8).contains(&n) {
        return Err(format!("even asphere parameter {n} (1 to 8)"));
    }
    Ok((format!("{j}.a{}", 2 * n), lu.powi(1 - 2 * n as i32)))
}

/// 面 a〜b の玉の名前（回転の中心 pivot: 0 前の頂点・1 後ろの頂点）。範囲と中心の同じ玉が無ければ作る
fn unit_for(configs: &mut [System], a: usize, b: usize, pivot: i64) -> Result<String, String> {
    let s0 = &configs[0];
    let center = match pivot {
        0 => [0.0, 0.0, 0.0],
        // 後ろの頂点: 前の頂点から厚さの和だけ z（範囲の中に座標ブレークがあれば注意）
        _ => {
            if (a..b).any(|j| s0.surfaces[j].typ() == SurfType::CoordBrk) {
                return Err(
                    "a back-vertex pivot over a range with coordinate breaks is not supported"
                        .into(),
                );
            }
            [0.0, 0.0, (a..b).map(|j| s0.surfaces[j].t).sum::<f64>()]
        }
    };
    if let Some(u) = s0
        .units
        .iter()
        .find(|u| u.spans == [[a, b]] && u.pivot == center)
    {
        return Ok(u.name.clone());
    }
    let name = if pivot == 0 {
        format!("s{a}_{b}")
    } else {
        format!("s{a}_{b}_back")
    };
    for s in configs.iter_mut() {
        if s.find_unit(&name).is_none() {
            s.define_unit(&name, &[[a, b]], center)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(name)
}

#[cfg(test)]
mod tests;
