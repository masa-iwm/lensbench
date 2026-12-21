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
//! | `TFRN s` | 曲率 `s.c` を Δc = N λ / h²（h は半直径。縁のサグが N λ/2 変わる） |
//! | `TTHI s a` | 厚さ `s.t`。a ≠ s なら a の厚さを逆の符号で動かす（`scale` [1, −1]） |
//! | `TPAR s n` | 偶数次非球面の PARM n（r^{2n} の係数）`s.a{2n}`。ほかの種類は注意 |
//! | `TSDX`・`TSDY`・`TSTX`・`TSTY s` | 面だけの偏心・傾き `s.dx`・`s.dy`・`s.tx`・`s.ty` |
//! | `TIRX`・`TIRY s` | 面の傾き `s.ty`・`s.tx` を atan(TIR / 2h) |
//! | `TIRR s` | 標準面を Irregular にして Zs = Za = N λ/4（`s.a10`・`s.a12`）。非点収差の角度 `s.a16` は試行で 0〜360° の一様 |
//! | `TEXI s max min` | 標準面を Zernike Fringe Sag（正規化半径 h）にして、項 min〜max に N (λ/2) / √n ずつ |
//! | `TEZI s max min` | 標準面を Zernike Standard Sag にして、項 min〜max に RMS / √n ずつ。試行では向きが乱数で RMS がいつも上限 |
//! | `TSDR s`・`TEDR a b` | 偏心の大きさ。感度は y、試行では向きが一様（大きさは 0 を中心の分布） |
//! | `TEDX`・`TEDY`・`TETX`・`TETY`・`TETZ a b` | 面 a〜b の玉の偏心・傾き（範囲の同じ玉があればその玉、無ければ `s{a}_{b}` の名前で作る）。回転の中心は `MPVT` |
//! | `TARX`・`TARY`・`TARR a b c` | 面 a〜b の玉を面 c の曲率中心のまわりに傾ける（`s{a}_{b}_cc{c}` の玉）。TARX は y 軸まわりを逆の符号、TARY は x 軸まわり、TARR は感度が x 軸まわりで試行では向きが一様 |
//! | `TRLX`・`TRLY`・`TRLR a b c` | 同じ転がりを、もう一方の端の面の TIR から角度にして（中心のずれ d で縁のサグの差が TIR、角度 asin(d / 曲率中心の距離)） |
//! | `TMCO r c` | マルチコンフィグの表の行 r（THIC・CRVT・CONN・SDIA・MIND・MABB・偶数次非球面の PRAM）の値。構成が 1 つのファイルだけ |
//! | `TSDI s` | 半直径 `s.semi` |
//! | `TIND`・`TABB s` | ガラスの nd・vd のずれ `s.nd`・`s.vd` |
//! | `COMP s c` | 補償子: c = 0 厚さ `s.t`・1 曲率 `s.c`・2 円錐係数 `s.k`（Min・Max を範囲に） |
//! | `CPAR s n` | 補償子: 偶数次非球面の PARM n |
//! | `STAT t n` | 後の行の分布: t = 0 正規（±n σ で切る）・1 一様。2（放物）・3（利用者定義）は注意 |
//! | `MPVT c` | 後の玉の偏心・傾きの回転の中心: 0 前の頂点・1 後ろの頂点・4 中点。2・3（機械端）は注意。OpticStudio 26.1 は感度では MPVT を無視して前の頂点、モンテカルロの系だけで使う（実測）が、lensbench はどちらでも使う |
//! | `TWAV` | 後の縞の公差の波長（Min の欄、µm）。無ければ主波長（OpticStudio 26.1 で実測。マニュアルの 0.6328 µm ではない） |
//! | `SEED n` | 乱数の種（0 はそのまま既定） |
//! | `TOFF`・`COMM`・`SAVE` | 評価に効かない行（飛ばす） |
//!
//! 縞は試験の波長 λ のサグ λ/2。写し方は OpticStudio 2026 R1.01 が SAVE で書いた公差の系から読み、感度が評価の丸め
//! （8 桁）まで同じことを確かめた（`tests/tolerance_os/A0_1334`）。不規則性は標準面だけ（OpticStudio はほかの面を合成の面で
//! 表すが、lensbench では扱わない）。
//!
//! 転がりの写し方も SAVE の系から読んだ（回転の中心・角度・符号）。OpticStudio 26.1 は Int3 が玉の前の面のとき Min の側を
//! 計算できず（"Cannot pickup curvature"）、TRLY は TIR から角度にできなかったが、lensbench はどちらも同じ式で写す。
//!
//! ほかの演算子（ISOA〜D・膜・利用者定義の偏心・非順次・CMCO・CNPA・CNPS など）はまだ写さず、注意にする。

use lensbench_core::freeform::ZernSag;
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
    /// 縞の公差の波長 [µm]（TWAV。無ければ主波長）
    wave: Option<f64>,
}

/// .zmx の公差の行を設定に写す。玉の偏心・傾きで範囲の同じ玉が無ければ、すべての構成の系に玉を定義する
pub fn tols_from_zmx(d: &TolData, configs: &mut [System]) -> ZmxTol {
    let mut z = ZmxTol::default();
    let mut st = State {
        dist: None,
        pivot: 0,
        wave: None,
    };
    for r in &d.rows {
        if let Err(e) = row(r, d, configs, &mut st, &mut z) {
            z.notes
                .push(format!("tolerance row {} ({}): {e}", r.row, r.op));
        }
    }
    z
}

fn row(
    r: &TolRow,
    d: &TolData,
    configs: &mut [System],
    st: &mut State,
    z: &mut ZmxTol,
) -> Result<(), String> {
    let lu = d.lens_unit_mm;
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
        // SAVE は OpticStudio が公差の系を .zmx に書く行で、評価には効かない
        "TOFF" | "COMM" | "SAVE" => {}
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
            let name = unit_for(configs, a, b, Pivot::of(st.pivot))?;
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
            if !matches!(i1, 0 | 1 | 4) {
                st.pivot = 0;
                return Err(format!(
                    "pivot {i1} (0 front vertex, 1 back vertex and 4 midpoint are supported; using the front vertex)"
                ));
            }
            st.pivot = i1;
        }
        "SEED" => {
            if i1 > 0 {
                z.seed = Some(i1 as u64);
            }
        }
        "TWAV" => {
            if !(r.min > 0.0 && r.min.is_finite()) {
                return Err(format!("test wavelength {} µm", r.min));
            }
            st.wave = Some(r.min);
        }
        "TFRN" | "TIRX" | "TIRY" | "TIRR" | "TEXI" | "TEZI" => {
            let j = surf(i1)?;
            let h = s0.surfaces[j].semi;
            if !(h > 0.0) {
                return Err(format!("surface {j} has no semi-diameter"));
            }
            // 縞は試験の波長 λ のサグ λ/2（OpticStudio 26.1: TWAV が無ければ主波長）
            let lam = st.wave.unwrap_or(s0.wavelengths[s0.primary]) * 1e-3;
            match r.op.as_str() {
                // 曲率 Δc = N λ / h²（縁のサグが N λ/2 変わる近軸の式）
                "TFRN" => {
                    let f = lam / (h * h);
                    z.tols
                        .push(item(json!(format!("{j}.c")), lo * f, hi * f, st));
                }
                // 面の傾き = atan(TIR / 直径)。TIRX は y 軸まわり、TIRY は x 軸まわり
                "TIRX" | "TIRY" => {
                    let a = |v: f64| (v * lu / (2.0 * h)).atan().to_degrees();
                    let k = if r.op == "TIRX" { "ty" } else { "tx" };
                    z.tols
                        .push(item(json!(format!("{j}.{k}")), a(lo), a(hi), st));
                }
                // Irregular の Zs = Za = N λ/4（ρ⁴ + ρ_y² の山谷が N 縞）、非点収差の向きは試行で一様
                "TIRR" => {
                    standard_to(configs, j, SurfType::Irregular, 0)?;
                    let f = lam / 4.0;
                    z.tols.push(item(
                        json!([format!("{j}.a10"), format!("{j}.a12")]),
                        lo * f,
                        hi * f,
                        st,
                    ));
                    z.tols.push(
                        json!({"label": format!("{label} angle"), "param": format!("{j}.a16"),
                                       "dist": "dir_angle"}),
                    );
                }
                // Zernike Fringe の項 Int3〜Int2 に N (λ/2) / √n ずつ
                "TEXI" => {
                    let (a, b) = zern_terms(i2, int3, 37)?;
                    standard_to(configs, j, SurfType::ZernikeFringe, b)?;
                    let f = lam / 2.0 / ((b - a + 1) as f64).sqrt();
                    let ps: Vec<String> = (a..=b).map(|k| format!("{j}.z{k}")).collect();
                    z.tols.push(item(json!(ps), lo * f, hi * f, st));
                }
                // Zernike Standard の項 Int3〜Int2 に RMS / √n ずつ。試行では向きが乱数で RMS はいつも上限
                _ => {
                    let (a, b) = zern_terms(i2, int3, 231)?;
                    standard_to(configs, j, SurfType::ZernikeStd, b)?;
                    let n = b - a + 1;
                    let f = lu / (n as f64).sqrt();
                    let ps: Vec<String> = (a..=b).map(|k| format!("{j}.z{k}")).collect();
                    z.tols.push(item(json!(ps), lo * f, hi * f, st));
                    for k in a..=b {
                        z.tols
                            .push(json!({"label": format!("{label} z{k}"), "dist": "dir_comp"}));
                    }
                }
            }
        }
        // 半径の向きの偏心: 感度は y、試行では向きが一様
        "TSDR" | "TEDR" => {
            let name = if r.op == "TSDR" {
                surf(i1)?.to_string()
            } else {
                let (a, b) = (surf(i1)?, surf(i2)?);
                if a > b {
                    return Err(format!("first surface {a} after last surface {b}"));
                }
                unit_for(configs, a, b, Pivot::of(st.pivot))?
            };
            let mut v = item(
                json!([format!("{name}.dx"), format!("{name}.dy")]),
                lo * lu,
                hi * lu,
                st,
            );
            v["scale"] = json!([0.0, 1.0]);
            z.tols.push(v);
            z.tols
                .push(json!({"label": format!("{label} angle"), "dist": "dir_angle"}));
        }
        // 転がり: 面 a〜b の玉を面 Int3 の曲率中心のまわりに傾ける。TAR* は角度、TRL* はもう一方の端の面の TIR から角度。
        // X は y 軸まわりを逆の符号、Y・R は x 軸まわり（OpticStudio 26.1 が SAVE で書いた座標ブレークのまま）。R の試行は向きが一様
        "TARX" | "TARY" | "TARR" | "TRLX" | "TRLY" | "TRLR" => {
            let (a, b) = (surf(i1)?, surf(i2)?);
            if a > b {
                return Err(format!("first surface {a} after last surface {b}"));
            }
            let c = usize::try_from(int3)
                .ok()
                .filter(|c| (a..=b).contains(c))
                .ok_or_else(|| format!("roll surface {int3} (Int3, one of surfaces {a} to {b})"))?;
            let conv = |v: f64| -> Result<f64, String> {
                if r.op.starts_with("TAR") {
                    Ok(v)
                } else {
                    roll_tir_angle(s0, a, b, c, v * lu)
                }
            };
            let (lo, hi) = (conv(lo)?, conv(hi)?);
            let name = unit_for(configs, a, b, Pivot::Center(c))?;
            match &r.op[3..] {
                "X" => z.tols.push(item(json!(format!("{name}.ty")), -hi, -lo, st)),
                "Y" => z.tols.push(item(json!(format!("{name}.tx")), lo, hi, st)),
                _ => {
                    let mut v = item(
                        json!([format!("{name}.ty"), format!("{name}.tx")]),
                        lo,
                        hi,
                        st,
                    );
                    v["scale"] = json!([0.0, 1.0]);
                    z.tols.push(v);
                    z.tols
                        .push(json!({"label": format!("{label} angle"), "dist": "dir_angle"}));
                }
            }
        }
        // マルチコンフィグの表の行 Int1 の、構成 Int2 の値。構成が 1 つのファイルだけ（lensbench の公差は全構成に同じずれを入れる）
        "TMCO" => {
            if d.nconf > 1 {
                return Err(format!(
                    "a tolerance on one configuration of {} (only files with one configuration are supported)",
                    d.nconf
                ));
            }
            let (mop, j, pn) = (i1 >= 1)
                .then(|| d.mce.get(i1 as usize - 1))
                .flatten()
                .ok_or_else(|| format!("multi-configuration row {i1}"))?;
            let j = surf(*j)?;
            let (k, f) = match mop.as_str() {
                "THIC" => ("t".to_string(), lu),
                "CRVT" => ("c".to_string(), 1.0 / lu),
                "CONN" => ("k".to_string(), 1.0),
                "SDIA" => ("semi".to_string(), lu),
                "MIND" => ("nd".to_string(), 1.0),
                "MABB" => ("vd".to_string(), 1.0),
                "PRAM" if s0.surfaces[j].typ() == SurfType::EvenAsph => {
                    let (p, f) = parm(s0, j, *pn, lu)?;
                    (p.split_once('.').map_or(p.clone(), |x| x.1.to_string()), f)
                }
                op => return Err(format!("multi-configuration operand {op} (THIC, CRVT, CONN, SDIA, MIND, MABB and even asphere PRAM are supported)")),
            };
            z.tols
                .push(item(json!(format!("{j}.{k}")), lo * f, hi * f, st));
        }
        // 半直径（光線を切らなければ評価は変わらない）
        "TSDI" => {
            let j = surf(i1)?;
            z.tols
                .push(item(json!(format!("{j}.semi")), lo * lu, hi * lu, st));
        }
        op => return Err(format!("{op} is not supported yet (the row is skipped)")),
    }
    Ok(())
}

/// Zernike の項の範囲（Int3 = 最小、Int2 = 最大。最大は 3〜top）
fn zern_terms(max: i64, min: i64, top: i64) -> Result<(usize, usize), String> {
    if !(3..=top).contains(&max) || !(1..=max).contains(&min) {
        return Err(format!(
            "Zernike terms {min} to {max} (the maximum is 3 to {top}, the minimum 1 to the maximum)"
        ));
    }
    Ok((min as usize, max as usize))
}

/// 標準面 j を、公差のために種類 t（Irregular か Zernike Sag）にする（形は同じ。半直径は今の値に止め、Zernike の正規化
/// 半径は半直径、項は nterms 個の 0）。もう t なら何もしない。OpticStudio もこの形で表す（標準面でない面は合成の面で
/// 表すが、lensbench では扱わない）
fn standard_to(configs: &mut [System], j: usize, t: SurfType, nterms: usize) -> Result<(), String> {
    for s in configs.iter_mut() {
        let d = &s.surfaces[j];
        let now = d.typ();
        let enough = d.zern().is_none_or(|z| z.coef.len() >= nterms);
        if now == t && enough {
            continue;
        }
        if now != SurfType::Standard && now != t {
            return Err(format!(
                "surface {j} is {now:?} (only a standard surface can be turned into {t:?} for this tolerance)"
            ));
        }
        let semi = d.semi;
        s.edit(|rx| {
            let d = &mut rx.surfaces[j];
            if d.typ() != t {
                d.set_type(t);
            }
            d.semi = semi;
            d.semi_auto = false;
            if let Some(z) = d.zern_mut() {
                let mut coef = z.as_ref().map(|z| z.coef.clone()).unwrap_or_default();
                coef.resize(coef.len().max(nterms), 0.0);
                let fringe = t == SurfType::ZernikeFringe;
                // OpticStudio は Standard の項を正規化半径の外へ延ばす（PARM 0 = 1）、Fringe は延ばさない
                *z = Some(std::sync::Arc::new(ZernSag::new(
                    fringe, semi, coef, !fringe,
                )));
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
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
    Ok((
        format!("{j}.a{}", 2 * n),
        lensbench_core::jet::powi(lu, 1 - 2 * n as i32),
    ))
}

/// 玉の偏心・傾きの回転の中心
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pivot {
    /// 前の頂点（MPVT 0）
    Front,
    /// 後ろの頂点（MPVT 1）
    Back,
    /// 前と後ろの頂点の中点（MPVT 4。OpticStudio のモンテカルロの系の "PP at Midpoint"）
    Mid,
    /// 面の曲率中心（転がり TAR*・TRL* の Int3）
    Center(usize),
}

impl Pivot {
    /// MPVT の番号（1 は後ろの頂点、4 は中点、ほかは前の頂点）
    fn of(mpvt: i64) -> Pivot {
        match mpvt {
            1 => Pivot::Back,
            4 => Pivot::Mid,
            _ => Pivot::Front,
        }
    }
}

/// 転がりの TIR を玉の傾き [deg] に: もう一方の端の面 o（球、半径 R・半直径 h）が中心のずれ d で TIR = |サグ(h + d) − サグ(h − d)|
/// になる d を求め、曲率中心どうしの距離 D で asin(d / D)。o が平面なら atan(TIR / 2h)。OpticStudio 26.1 の TRLX・TRLR の
/// 角度と 1e-6 まで同じ（OpticStudio は反復で解くらしく、±で末尾が違う）
fn roll_tir_angle(s: &System, a: usize, b: usize, c: usize, tir: f64) -> Result<f64, String> {
    let o = match c {
        _ if c == b => a,
        _ if c == a => b,
        _ => {
            return Err(format!(
                "roll surface {c} for a TIR (the first or last surface, {a} or {b})"
            ))
        }
    };
    let (so, sc) = (&s.surfaces[o], &s.surfaces[c]);
    let h = so.semi;
    if !(h > 0.0) {
        return Err(format!("surface {o} has no semi-diameter"));
    }
    if sc.c == 0.0 {
        return Err(format!(
            "roll surface {c} is plane (no center of curvature)"
        ));
    }
    if so.c == 0.0 {
        return Ok((tir / (2.0 * h)).atan().to_degrees());
    }
    let (ro, rc) = (1.0 / so.c, 1.0 / sc.c);
    // 曲率中心の位置（面 a の頂点から z）
    let z = |j: usize| (a..j).map(|k| s.surfaces[k].t).sum::<f64>();
    let dist = (z(o) + ro - z(c) - rc).abs();
    if !(h < ro.abs()) || dist == 0.0 {
        return Err(format!(
            "surface {o} (semi-diameter {h}, radius {ro}) for a TIR, or concentric surfaces"
        ));
    }
    let sag = |y: f64| ro - ro.signum() * (ro * ro - y * y).sqrt();
    let t = |d: f64| (sag(h + d) - sag(h - d)).abs();
    let (mut lo, mut hi) = (0.0, ro.abs() - h);
    if !(t(hi) >= tir.abs()) {
        return Err(format!("TIR {} too large for surface {o}", tir.abs()));
    }
    for _ in 0..200 {
        let m = 0.5 * (lo + hi);
        if t(m) < tir.abs() {
            lo = m;
        } else {
            hi = m;
        }
    }
    let d = 0.5 * (lo + hi);
    Ok(((d / dist).min(1.0).asin().to_degrees()).copysign(tir))
}

/// 面 a〜b の玉の名前（回転の中心 pivot）。範囲と中心の同じ玉が無ければ作る
fn unit_for(configs: &mut [System], a: usize, b: usize, pivot: Pivot) -> Result<String, String> {
    let s0 = &configs[0];
    // 後ろの頂点・曲率中心: 前の頂点から厚さの和（と半径）だけ z（その間に座標ブレークがあれば注意）
    let along = |e: usize| -> Result<f64, String> {
        if (a..e).any(|j| s0.surfaces[j].typ() == SurfType::CoordBrk) {
            return Err("a pivot past a coordinate break in the range is not supported".into());
        }
        Ok((a..e).map(|j| s0.surfaces[j].t).sum::<f64>())
    };
    let z = match pivot {
        Pivot::Front => 0.0,
        Pivot::Back => along(b)?,
        Pivot::Mid => 0.5 * along(b)?,
        Pivot::Center(c) => {
            let cv = s0.surfaces[c].c;
            if cv == 0.0 {
                return Err(format!(
                    "roll surface {c} is plane (no center of curvature)"
                ));
            }
            along(c)? + 1.0 / cv
        }
    };
    let center = [0.0, 0.0, z];
    if let Some(u) = s0
        .units
        .iter()
        .find(|u| u.spans == [[a, b]] && u.pivot == center)
    {
        return Ok(u.name.clone());
    }
    let name = match pivot {
        Pivot::Front => format!("s{a}_{b}"),
        Pivot::Back => format!("s{a}_{b}_back"),
        Pivot::Mid => format!("s{a}_{b}_mid"),
        Pivot::Center(c) => format!("s{a}_{b}_cc{c}"),
    };
    for s in configs.iter_mut() {
        if s.find_unit(&name).is_none() {
            s.define_unit(&name, &[[a, b]], center)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(name)
}
