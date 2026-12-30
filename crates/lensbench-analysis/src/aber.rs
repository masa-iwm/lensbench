//! 収差図の計算: 横収差と OPD の扇（Ray Fan・OPD Fan）、瞳の収差の扇、像面湾曲（主光線の近くの焦点）、倍率色収差、色の焦点ずれ。
//!
//! どれも評価関数の演算子と同じ計算から作る（TRAY・TRAX は [`ray_fan`]、OPDC は [`opd_fan`]、FCGT・FCGS は
//! [`field_focus`]、LONA は `lensbench_core::seidel::longitudinal`）。図の値と演算子の値が合う。

use lensbench_core::{invalid, FieldSel, Result, System};

/// 子午・球欠の扇の 1 本（瞳の座標 p ごとの値。けられた・届かなかった光線は NaN）
#[derive(Debug, Clone, PartialEq)]
pub struct Fan {
    /// 正規化瞳座標（子午は Py、球欠は Px）
    pub p: Vec<f64>,
    /// 子午の扇（瞳 (0, p)）の値
    pub tan: Vec<f64>,
    /// 球欠の扇（瞳 (p, 0)）の値
    pub sag: Vec<f64>,
}

/// 主波長の主光線の像面の点（像面の点は [`System::image_point`]、アフォーカル像空間では角度）
fn chief_point(s: &System, field: FieldSel, w: usize) -> Result<(f64, f64)> {
    let t = s.try_trace(field, &[0.0], &[0.0], Some(w), None, false)?;
    if !t.traced(0) {
        let r = &t.rays[0];
        return Err(lensbench_core::Error::Invalid(s.advise_aiming(
            format!(
                "the chief ray (wavelength {}) doesn't reach the image (surface {})",
                w + 1,
                r.status.code()
            ),
            true,
        ))
        .with_code(lensbench_core::error::code::CHIEF_RAY_MISSED));
    }
    let r = &t.rays[0];
    Ok(s.image_point(r.xyz, r.lmn))
}

/// −1 から 1 までの 2n + 1 点（瞳の扇の座標。OpticStudio の Number of Rays の n）
pub fn fan_points(n: usize) -> Vec<f64> {
    let n = n.max(1);
    (0..=2 * n).map(|k| -1.0 + k as f64 / n as f64).collect()
}

/// 横収差の扇（Ray Fan）: 子午は ey（像面の y の、主波長の主光線との差）を Py に、球欠は ex（x の差）を Px に対して。
/// 演算子 TRAY・TRAX と同じ定義（アフォーカル像空間では向きの角度の差）
pub fn ray_fan(s: &System, field: FieldSel, w: usize, p: &[f64]) -> Result<Fan> {
    let (cx, cy) = chief_point(s, field, s.primary)?;
    let zeros = vec![0.0; p.len()];
    let tan = s.try_trace(field, &zeros, p, Some(w), None, false)?;
    let sag = s.try_trace(field, p, &zeros, Some(w), None, false)?;
    let val = |t: &lensbench_core::system::Trace, i: usize, y: bool| {
        if !t.ok(i) {
            return f64::NAN;
        }
        let r = &t.rays[i];
        let (x, yy) = s.image_point(r.xyz, r.lmn);
        if y {
            yy - cy
        } else {
            x - cx
        }
    };
    Ok(Fan {
        p: p.to_vec(),
        tan: (0..p.len()).map(|i| val(&tan, i, true)).collect(),
        sag: (0..p.len()).map(|i| val(&sag, i, false)).collect(),
    })
}

/// OPD の扇（OPD Fan）[波]: 参照球の中心は主波長の主光線（演算子 OPDC・波面図の ref_primary と同じ）、光路の基準は波長 w
/// 自身の主光線（瞳の中心で 0）
pub fn opd_fan(s: &System, field: FieldSel, w: usize, p: &[f64]) -> Result<Fan> {
    let zeros = vec![0.0; p.len()];
    let one = |px: &[f64], py: &[f64]| -> Result<Vec<f64>> {
        let o = lensbench_core::opd::opd(s, field, px, py, Some(w), true)?;
        Ok((0..p.len())
            .map(|i| if o.ok(i) { o.opd[i] } else { f64::NAN })
            .collect())
    };
    Ok(Fan {
        p: p.to_vec(),
        tan: one(&zeros, p)?,
        sag: one(p, &zeros)?,
    })
}

/// 主光線の近くの光線の焦点の、面 j からの z の距離（像面湾曲。OpticStudio の FCGT（tangential）・FCGS）。正規化瞳座標を y
/// （子午）か x（球欠）の向きに ±0.001 ずらした 2 本の光線が最も近づく z（横の位置の差 Δp と傾きの差 Δs から
/// −Δp·Δs / |Δs|²。回転対称でない系でも決まる）。OpticStudio 26.1 は主光線と +0.001 の光線の片側の差分で求め、ずらす向きが
/// 視野の向きと垂直なら中心差分と 1e-10 で合い、そうでなければ 1e-4 ほど違う（刻みを 0 に近づけた値は中心差分の側）
pub fn field_focus(
    s: &System,
    field: FieldSel,
    w: usize,
    j: usize,
    tangential: bool,
) -> Result<f64> {
    let (dp, ds) = near_pair(s, field, w, j, tangential)?;
    let z = -(dp[0] * ds[0] + dp[1] * ds[1]) / (ds[0] * ds[0] + ds[1] * ds[1]);
    if !z.is_finite() {
        invalid!("the field curvature is not finite (wavelength {})", w + 1);
    }
    Ok(z)
}

/// [`field_focus`] の 2 本の光線の、面 j の上の横の位置の差 Δp と傾きの差 Δs
fn near_pair(
    s: &System,
    field: FieldSel,
    w: usize,
    j: usize,
    tangential: bool,
) -> Result<([f64; 2], [f64; 2])> {
    const H: f64 = 1e-3;
    let (px, py) = if tangential {
        ([0.0, 0.0], [-H, H])
    } else {
        ([-H, H], [0.0, 0.0])
    };
    let t = s.try_trace(field, &px, &py, Some(w), Some(j), false)?;
    if let Some(r) = t.rays.iter().find(|r| r.status.surf().is_some()) {
        invalid!(
            "the ray near the chief ray stopped (wavelength {}, surface {})",
            w + 1,
            r.status.code()
        );
    }
    let (a, b) = (&t.rays[0], &t.rays[1]);
    let dp = [b.xyz[0] - a.xyz[0], b.xyz[1] - a.xyz[1]];
    let ds = [
        b.lmn[0] / b.lmn[2] - a.lmn[0] / a.lmn[2],
        b.lmn[1] / b.lmn[2] - a.lmn[1] / a.lmn[2],
    ];
    Ok((dp, ds))
}

/// アフォーカル像空間の系の像面湾曲 [視度]: [`field_focus`] の z [mm] を主光線に沿った距離 z / cos θ' [m] にし、その逆数
/// （OpticStudio のアフォーカルの Field Curvature。2026 R1.01 で実測）。z を経ずに逆数を求めるので、平行に出る光（焦点が
/// 無限遠）は 0 視度
pub fn field_focus_diopters(
    s: &System,
    field: FieldSel,
    w: usize,
    j: usize,
    tangential: bool,
) -> Result<f64> {
    let (dp, ds) = near_pair(s, field, w, j, tangential)?;
    let t = s.try_trace(field, &[0.0], &[0.0], Some(w), Some(j), false)?;
    if !t.traced(0) {
        invalid!("the chief ray (wavelength {}) stopped", w + 1);
    }
    // 1 / z = −|Δs|² / (Δp·Δs)（傾きの差がちょうど 0 なら平行で 0）
    let s2 = ds[0] * ds[0] + ds[1] * ds[1];
    let inv = if s2 == 0.0 {
        0.0
    } else {
        -s2 / (dp[0] * ds[0] + dp[1] * ds[1])
    };
    let d = 1000.0 * t.rays[0].lmn[2] * inv;
    if !d.is_finite() {
        invalid!("the field curvature is not finite (wavelength {})", w + 1);
    }
    // 平行のときの −0 は 0 に
    Ok(d + 0.0)
}

/// 瞳の収差の扇（OpticStudio の Pupil Aberration Fan）[%]: エイミングをせずに近軸の入射瞳の正規化座標へ向けた実光線の、絞りの
/// 面での y（子午）・x（球欠）の、近軸の点（瞳座標 × 主波長の近軸の絞りの半径）からのずれを、絞りの半径に対する %
/// で（近軸 − 実）。絞りまでにけられた光線は NaN
pub fn pupil_fan(s: &System, field: FieldSel, w: usize, p: &[f64]) -> Result<Fan> {
    let st = s.stop();
    let (rx, ry) = s.stop_radius();
    if rx == 0.0 || ry == 0.0 {
        invalid!("the paraxial stop radius is 0");
    }
    let zeros = vec![0.0; p.len()];
    let tan = s.try_trace(field, &zeros, p, Some(w), Some(st), false)?;
    let sag = s.try_trace(field, p, &zeros, Some(w), Some(st), false)?;
    let val = |t: &lensbench_core::system::Trace, i: usize, y: bool| {
        if !t.ok(i) {
            return f64::NAN;
        }
        let (k, r) = if y { (1, ry) } else { (0, rx) };
        100.0 * (p[i] * r - t.rays[i].xyz[k]) / r
    };
    Ok(Fan {
        p: p.to_vec(),
        tan: (0..p.len()).map(|i| val(&tan, i, true)).collect(),
        sag: (0..p.len()).map(|i| val(&sag, i, false)).collect(),
    })
}

/// 視野 field の波長 w の実主光線の像面の点と、主波長の実主光線の点の差 (dx, dy)（倍率色収差。アフォーカル像空間では角度）
pub fn lateral_color(s: &System, field: FieldSel, w: usize) -> Result<(f64, f64)> {
    let (x0, y0) = chief_point(s, field, s.primary)?;
    let (x, y) = chief_point(s, field, w)?;
    Ok((x - x0, y - y0))
}

/// 視野の x・y の向きが、像面の上で写る向き [σ, τ]（単位ベクトル）。軸上の主光線の像の点が視野で動く写像の、回転の分
/// （[`crate::analysis::mtf_frame::image_dirs`]。像が光軸まわりに回らない系では x・y のまま。符号は y が正の側）。主光線が
/// 届かず決まらなければ x・y
pub fn field_dirs(s: &System) -> [[f64; 2]; 2] {
    const XY: [[f64; 2]; 2] = [[1.0, 0.0], [0.0, 1.0]];
    let d = 1e-3;
    let at = |x: f64, y: f64| chief_point(s, FieldSel::Norm(x, y), s.primary);
    let j = (|| -> Result<_> {
        let (a, b) = (at(-d, 0.0)?, at(d, 0.0)?);
        let (p, q) = (at(0.0, -d)?, at(0.0, d)?);
        Ok([[b.0 - a.0, q.0 - p.0], [b.1 - a.1, q.1 - p.1]])
    })();
    match j
        .ok()
        .and_then(|j| crate::analysis::mtf_frame::image_dirs(&j))
    {
        // 回っていない系の丸めは入れない
        Some([s, t]) if t[0].abs() > 1e-9 => [s, t],
        _ => XY,
    }
}

/// 波長 lam [µm] の近軸焦点の、主波長の近軸焦点からのずれ [レンズ単位]（色の焦点ずれ。像面の位置に対する近軸の後側焦点の
/// ずれで、光の進む向きに正。鏡が偶数枚なら演算子 LONA の帯 0 の差、AXCL と同じ）
pub fn focal_shift(s: &System, lam: f64) -> Result<f64> {
    let base = lensbench_core::seidel::longitudinal(s, s.primary, 0.0)?;
    let (d, w) = s.with_wavelength(lam)?;
    let shift = lensbench_core::seidel::longitudinal(&d, w, 0.0)? - base;
    // LONA は像面の局所の z で測る（主波長の差 0 は −0 にしない）
    Ok(shift * s.light_into(s.image()) + 0.0)
}

/// アフォーカル像空間の系の色の焦点ずれ [視度]: 波長 lam [µm] と主波長の近軸の焦点の、像面からの距離 z [m] の逆数の差
/// （OpticStudio のアフォーカルの Chromatic Focal Shift。2026 R1.01 で実測）。平行に出る光は 0 視度
pub fn focal_shift_diopters(s: &System, lam: f64) -> Result<f64> {
    let base = paraxial_diopters(s, s.primary)?;
    let (d, w) = s.with_wavelength(lam)?;
    Ok(paraxial_diopters(&d, w)? - base + 0.0)
}

/// アフォーカル像空間の系の縦収差 [視度]: 波長 w の軸上の光線（瞳の高さ zone、0 は近軸周辺光線）が光軸を横切る点の、
/// 像面の頂点からの距離 z [m] の逆数（OpticStudio のアフォーカルの Longitudinal Aberration）。像面湾曲と同じく光の進む
/// 向きに正（像面の前の虚の焦点は負）。z を経ずに逆数を求めるので、光軸と平行に出る光（焦点が無限遠）は 0 視度
pub fn longitudinal_diopters(s: &System, w: usize, zone: f64) -> Result<f64> {
    if zone == 0.0 {
        return paraxial_diopters(s, w);
    }
    let t = s.try_trace(
        FieldSel::Norm(0.0, 0.0),
        &[0.0],
        &[zone],
        Some(w),
        None,
        false,
    )?;
    let r = &t.rays[0];
    if let Some(j) = r.status.surf() {
        invalid!("the ray of zone {zone} stopped (surface {j})");
    }
    // 軸を横切る点 z = z0 − y n / m（seidel::longitudinal）の逆数 m / (m z0 − y n)
    let (m, n) = (r.lmn[1], r.lmn[2]);
    let den = m * r.xyz[2] - r.xyz[1] * n;
    let d = if m == 0.0 { 0.0 } else { 1000.0 * m / den };
    if !d.is_finite() {
        invalid!(
            "the ray of zone {zone} crosses the axis on the image surface (wavelength {})",
            w + 1
        );
    }
    // 光線は像面の局所の z で測っている
    Ok(d * s.light_into(s.image()) + 0.0)
}

/// 波長 w の近軸周辺光線（LONA の帯 0 と同じ光線）の焦点の、像面からの距離 [m] の逆数 −u / y [視度]
fn paraxial_diopters(s: &System, w: usize) -> Result<f64> {
    let img = s.image();
    let p = s.paraxial();
    let (ym, um) = s.ptrace(p.marginal.0[1], p.marginal.1[0], w, None);
    let d = -1000.0 * um[img - 1] / ym[img];
    if !d.is_finite() {
        invalid!(
            "the paraxial focus is on the image surface (wavelength {})",
            w + 1
        );
    }
    Ok(d)
}
