//! 単色の干渉縞: 試料・参照の 2 つの状態（マルチコンフィグの構成、プロジェクトの状態）の光を重ねた縞。
//!
//! - 瞳上（[`interferogram`]、OpticStudio の Interferogram に当たる）: 2 つの光束の波面（それぞれの主光線・参照球に
//!   対する OPD [波]）を同じ正規化瞳座標で引き、Δ = scale·(W1 − W2) + (xtilt·px + ytilt·py)/2 の縞
//!   I = (1 + cos 2πΔ) / 2 を出す。光束 2 を省くと参照球との干渉（W1 だけ）。
//!   格子は OpticStudio の Interferogram と同じ [`pupil_grid`]。瞳は正規化した入射瞳の座標で、OpticStudio の
//!   「Use Exit Pupil」を外したときと同じ（既定の射出瞳の形を使う設定では、軸外で射出瞳の形に合わせて点を
//!   取り直すので、縞の位置が少し違う）。A0 系の 16 条件で強度の差は 2e-9 以下（OpticStudio の結果と照合）。
//! - 像面上（[`detector`]）: 2 本の経路の光線の格子を像面（検出面）の画素へ補間し（[`crate::raygrid::rasterize`]）、
//!   画素ごとに場を足して I = |A_s e^{−ikL_s} + A_r e^{−ikL_r}|² を出す（約束は [`lensbench_core::phase`]）。瞳は一様に照らす
//!   （強度は瞳の正規化座標の面積の割合 / 検出面の面積）。偏光を指定すると Jones の場で重ねる。

use crate::raygrid::{self as rg, InputPol, RayGrid};
use lensbench_core::coating::{Coatings, C64};
use lensbench_core::grid::Grid2;
use lensbench_core::pupil::{ApodMap, PupilFunction, PupilGrid, Rim};
use lensbench_core::system::{FieldSel, PolIn, System};
use lensbench_core::{invalid, Result};

// ---------------------------------------------------------------------------------------------------------------
// 瞳上

/// 瞳上の干渉縞の設定
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PupilOpts {
    /// 格子の一辺（4 以上の偶数、[`pupil_grid`]）
    pub n: usize,
    /// OPD の差にかける数（ダブルパスなら 2）
    pub scale: f64,
    /// 傾きの縞の数（瞳の直径あたり、x・y。OpticStudio の X-Tilt・Y-Tilt）
    pub xtilt: f64,
    pub ytilt: f64,
}

impl Default for PupilOpts {
    fn default() -> Self {
        PupilOpts {
            n: 64,
            scale: 1.0,
            xtilt: 0.0,
            ytilt: 0.0,
        }
    }
}

/// 瞳上の干渉縞
#[derive(Debug, Clone)]
pub struct Interferogram {
    /// Δ [波]（行優先、行 = y。座標は正規化瞳で x・y 共通。どちらかの光束が通らない点は NaN）
    pub delta: lensbench_core::grid::Grid2,
    /// 縞の強度 (1 + cos 2πΔ) / 2（座標は delta と同じ、外は NaN）
    pub intensity: lensbench_core::grid::Grid2,
    /// scale·(W1 − W2) の P-V [波]（傾きの縞は含めない。OpticStudio の Peak to Valley と同じ）
    pub pv: f64,
    /// 同じ差の RMS [波]。2 つの光束のアポダイゼーションの振幅の積 A1·A2 で重みを付ける（干渉の項の振幅が A1·A2 に
    /// 比例する。参照球は 1 なので、光束 1 だけのときは `wavefront` の RMS と同じ重み A1）
    pub rms: f64,
}

/// 光束 1（系 `beam1`）と光束 2（`beam2`、None なら参照球）の瞳上の干渉縞。視野 `field` と波長 `w`（None なら主波長）は
/// どちらの系でも同じ番号を使う。各光束の OPD はその光束の波長での [波]（波長が違えば警告せずそのまま引く）
pub fn interferogram(
    beam1: &System,
    beam2: Option<&System>,
    field: FieldSel,
    w: Option<usize>,
    o: &PupilOpts,
) -> Result<Interferogram> {
    if !o.scale.is_finite() || !o.xtilt.is_finite() || !o.ytilt.is_finite() {
        invalid!("scale, xtilt and ytilt must be finite numbers");
    }
    if o.n < 4 || !o.n.is_multiple_of(2) {
        invalid!("grid side {} must be an even number 4 or more", o.n);
    }
    let n = o.n;
    let grid = PupilGrid::Interferogram(n);
    let p = pupil_grid(n);
    let w1 = opd_grid(beam1, field, w, grid)?;
    let w2 = match beam2 {
        Some(s) => Some(opd_grid(s, field, w, grid)?),
        None => None,
    };
    let a1 = ApodMap::new(beam1, field)?;
    let a2 = beam2.map(|s| ApodMap::new(s, field)).transpose()?;
    let mut delta = vec![vec![f64::NAN; n]; n];
    let mut inten = vec![vec![f64::NAN; n]; n];
    let (mut v, mut amp) = (Vec::new(), Vec::new());
    for iy in 0..n {
        for ix in 0..n {
            let a = w1[iy][ix];
            let b = match &w2 {
                Some(w2) => w2[iy][ix],
                None => 0.0,
            };
            if !(a.is_finite() && b.is_finite()) {
                continue;
            }
            let d = o.scale * (a - b) + 0.5 * (o.xtilt * p[ix] + o.ytilt * p[iy]);
            delta[iy][ix] = d;
            inten[iy][ix] = 0.5 * (1.0 + (2.0 * std::f64::consts::PI * d).cos());
            // P-V・RMS は傾きを除いた OPD の差（OpticStudio と同じ）
            v.push(o.scale * (a - b));
            amp.push(a1.amp(p[ix], p[iy]) * a2.map_or(1.0, |m| m.amp(p[ix], p[iy])));
        }
    }
    if v.is_empty() {
        invalid!("no point where the two beams overlap");
    }
    if v.len() < crate::analysis::MIN_POINTS {
        invalid!(code = lensbench_core::error::code::ALL_VIGNETTED; "no valid rays (all vignetted)");
    }
    let pv =
        v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min);
    let rms = crate::analysis::wave_rms::variance(&v, &amp).sqrt();
    Ok(Interferogram {
        delta: lensbench_core::grid::Grid2::from_rows(p.clone(), p.clone(), delta),
        intensity: lensbench_core::grid::Grid2::from_rows(p.clone(), p, inten),
        pv,
        rms,
    })
}

/// 瞳上の干渉縞の格子 p_i = (i − n/2 + 1)/(n/2 − 1)（n は 4 以上の偶数、[`PupilGrid::Interferogram`]）
pub fn pupil_grid(n: usize) -> Vec<f64> {
    PupilGrid::Interferogram(n).axis().unwrap_or_default()
}

/// 格子 grid の OPD [波]（波長 w 自身の主光線・参照球に対して。瞳の外・けられは NaN）。[iy][ix]
pub fn opd_grid(
    s: &System,
    field: FieldSel,
    w: Option<usize>,
    grid: PupilGrid,
) -> Result<Vec<Vec<f64>>> {
    if grid.side().is_none() {
        invalid!("the OPD map needs a square pupil grid");
    }
    Ok(PupilFunction::trace(s, field, w, grid, false)?.map())
}

// ---------------------------------------------------------------------------------------------------------------
// 像面上

/// 像面上の干渉縞の設定
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetectorOpts {
    /// 瞳の光線の格子の一辺（2 以上）
    pub pupil: usize,
    /// 画素の数（一辺）
    pub npx: usize,
    /// 検出面の範囲: 中心 (x, y) と一辺の長さ [mm]（None なら 2 本の経路が届く範囲を覆う正方形）
    pub center: Option<(f64, f64)>,
    pub width: Option<f64>,
    /// 試料・参照の強度にかける数
    pub sample_power: f64,
    pub reference_power: f64,
    /// 参照の経路に足す光路長 [mm]（縞の位相をずらす）
    pub delay: f64,
}

impl Default for DetectorOpts {
    fn default() -> Self {
        DetectorOpts {
            pupil: 65,
            npx: 256,
            center: None,
            width: None,
            sample_power: 1.0,
            reference_power: 1.0,
            delay: 0.0,
        }
    }
}

/// 偏光を扱うときの入射偏光と膜（None ならスカラー）
#[derive(Debug, Clone, Copy)]
pub struct Polarized<'a> {
    pub sample: InputPol,
    pub reference: InputPol,
    pub coat: &'a Coatings,
}

/// 像面上の干渉縞。値は n × n の画素の格子（[`Grid2`]、座標は画素の中心 [mm]、行 = y）
#[derive(Debug, Clone)]
pub struct DetectorFringe {
    /// 画素の間隔 [mm]（x・y で同じ）
    pub dx: f64,
    /// 波長 [µm]
    pub wavelength: f64,
    /// 試料・参照のどちらが届いたか
    pub ok_sample: Grid2<bool>,
    pub ok_reference: Grid2<bool>,
    /// 試料・参照だけの強度（power をかけた値。届かない画素は 0）
    pub i_sample: Grid2,
    pub i_reference: Grid2,
    /// 重ねた強度
    pub intensity: Grid2,
    /// 光路差 (L_s − L_r − delay) / λ [波]（両方届く画素だけ、ほかは NaN）
    pub opd: Grid2,
    /// 縞の明暗の比（可視度） 2|A_s·A_r*| / (|A_s|² + |A_r|²)（両方届く画素だけ、ほかは NaN）
    pub visibility: Grid2,
    /// 折り返した三角形の割合（試料・参照）
    pub fold: (f64, f64),
}

impl DetectorFringe {
    /// 1 辺の画素の数
    pub fn n(&self) -> usize {
        self.intensity.nx()
    }
}

/// 1 本の経路を瞳 G × G で波長 w の光線の格子にする（場は exp(−i k L) の約束の複素ベクトル、スカラーなら (1, 0, 0)）。
/// 光路長は物体から像面まで（理想レンズがあれば位相込み）
fn trace_grid(
    sys: &System,
    field: FieldSel,
    g: usize,
    w: usize,
    pol: Option<(InputPol, &Coatings)>,
) -> Result<(RayGrid, Vec<[C64; 3]>)> {
    // 偏光の追跡・光路長 opl_os が要るので PupilFunction でなく格子の標本だけを使う
    let smp = PupilGrid::Linear {
        n: g,
        rim: Rim::Closed,
    }
    .samples();
    let idx: Vec<usize> = smp.cell.iter().map(|&(ix, iy)| iy * g + ix).collect();
    let (pxs, pys) = (smp.px, smp.py);
    let mut r = RayGrid::new(g, 1);
    let mut e = vec![[C64::new(0.0, 0.0); 3]; g * g];
    // 偏光つきなら偏光追跡の結果の追跡（同じ光線、ビット単位で同じ）を使い、同じ点を 2 回追わない
    let pt = match pol {
        Some((p, coat)) => Some(sys.try_trace_pol(
            field,
            &pxs,
            &pys,
            Some(w),
            PolIn::new(&[p.jones()], coat).no_phase(),
        )?),
        None => None,
    };
    let plain;
    let t = match &pt {
        Some(pt) => &pt.trace,
        None => {
            plain = sys.try_trace(field, &pxs, &pys, Some(w), None, false)?;
            &plain
        }
    };
    let phase = sys
        .surfaces
        .iter()
        .any(|s| !s.ignore && s.action().is_ideal());
    let c_lens = if phase {
        let c = sys.try_trace(field, &[0.0], &[0.0], Some(w), None, false)?;
        if !c.traced(0) {
            invalid!("the chief ray doesn't reach the image");
        }
        c.rays[0].lens_opd
    } else {
        0.0
    };
    for (m, &q) in idx.iter().enumerate() {
        if !t.ok(m) {
            continue;
        }
        let ray = &t.rays[m];
        r.l[0][q] = if phase {
            t.opl_os[m] + ray.lens_opd - c_lens
        } else {
            t.opl_os[m]
        };
        r.xs[q] = ray.xyz[0];
        r.ys[q] = ray.xyz[1];
        r.sx[q] = pxs[m];
        r.sy[q] = pys[m];
        e[q] = match &pt {
            // 伝搬の位相を除いた振幅（exp(−i k L) の約束）
            Some(pt) => pt.e[m][0],
            None => [C64::new(1.0, 0.0), C64::new(0.0, 0.0), C64::new(0.0, 0.0)],
        };
        r.ok[q] = true;
    }
    Ok((r, e))
}

/// 場の 3 成分を画素へ（x・y は rasterize の ex・ey、z は同じ走査で添える）
fn raster(
    r: &RayGrid,
    e: &[[C64; 3]],
    npx: usize,
    x0: f64,
    y0: f64,
    dx: f64,
) -> (rg::PixelData, Vec<C64>) {
    let mut a = r.clone();
    a.ex = e.iter().map(|v| v[0]).collect();
    a.ey = e.iter().map(|v| v[1]).collect();
    let z: Vec<C64> = e.iter().map(|v| v[2]).collect();
    rg::rasterize_with(&a, Some(&z), npx, x0, y0, dx, f64::INFINITY)
}

/// 2 本の光束の主光線の、像面での差（光束 1 − 光束 2）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChiefGap {
    /// 光路長の差 [mm]（物体から像面まで。理想レンズの位相を含まない）
    pub path: f64,
    /// 進む向きの差 [°]（像面の局所座標の x・y）
    pub tilt: [f64; 2],
}

impl ChiefGap {
    /// 傾きの差の大きさ [°]
    pub fn tilt_size(&self) -> f64 {
        self.tilt[0].hypot(self.tilt[1])
    }
}

/// 2 本の光束の主光線の差（[`ChiefGap`]）。どちらかの主光線が像面に届かなければ None
pub fn chief_gap(
    beam1: &System,
    beam2: &System,
    field: FieldSel,
    w: Option<usize>,
) -> Result<Option<ChiefGap>> {
    let chief = |s: &System| -> Result<Option<(f64, [f64; 2])>> {
        let t = s.try_trace(field, &[0.0], &[0.0], w, None, false)?;
        let k = t.rays[0].lmn;
        let tilt = [k[0], k[1]].map(|c| c.atan2(k[2].abs()).to_degrees());
        Ok(t.traced(0).then_some((t.opl_os[0], tilt)))
    };
    Ok(chief(beam1)?
        .zip(chief(beam2)?)
        .map(|((p1, a), (p2, b))| ChiefGap {
            path: p1 - p2,
            tilt: [a[0] - b[0], a[1] - b[1]],
        }))
}

/// 試料（系 `sample`）と参照（`reference`）の 2 本の経路の像面上の干渉縞。視野 `field` と波長 `w`（None なら主波長）
/// はどちらも同じ番号で、波長は同じでなければならない。`pol` を指定すると偏光追跡の場で重ねる
pub fn detector(
    sample: &System,
    reference: &System,
    field: FieldSel,
    w: Option<usize>,
    o: &DetectorOpts,
    pol: Option<Polarized>,
) -> Result<DetectorFringe> {
    if o.pupil < 2 {
        invalid!("the pupil grid must be 2 or more");
    }
    if o.npx < 1 {
        invalid!("the number of pixels must be 1 or more");
    }
    if !(o.sample_power >= 0.0 && o.reference_power >= 0.0) || !o.delay.is_finite() {
        invalid!("intensity weights must be 0 or more and delay finite");
    }
    let ws = w.unwrap_or(sample.primary);
    let wr = w.unwrap_or(reference.primary);
    if ws >= sample.wavelengths.len() || wr >= reference.wavelengths.len() {
        invalid!("the wavelength number is out of range");
    }
    let lam = sample.wavelengths[ws];
    if (reference.wavelengths[wr] - lam).abs() > 1e-12 * lam {
        invalid!(
            "the sample and reference wavelengths differ ({} µm, {} µm)",
            lam,
            reference.wavelengths[wr]
        );
    }
    let (rs, es) = trace_grid(sample, field, o.pupil, ws, pol.map(|p| (p.sample, p.coat)))?;
    let (rr, er) = trace_grid(
        reference,
        field,
        o.pupil,
        wr,
        pol.map(|p| (p.reference, p.coat)),
    )?;
    let n = o.npx;
    let (x0, y0, dx) = area(&[&rs, &rr], n, o.center, o.width)?;
    let (ps, zs) = raster(&rs, &es, n, x0, y0, dx);
    let (pr, zr) = raster(&rr, &er, n, x0, y0, dx);
    let k = 2.0 * std::f64::consts::PI / (lam * 1e-3);
    let n2 = n * n;
    let pi = std::f64::consts::PI;
    let xs: Vec<f64> = (0..n).map(|i| x0 + i as f64 * dx).collect();
    let ys: Vec<f64> = (0..n).map(|j| y0 + j as f64 * dx).collect();
    let grid = |v: Vec<f64>| Grid2::new(xs.clone(), ys.clone(), v);
    let mut out = DetectorFringe {
        dx,
        wavelength: lam,
        ok_sample: Grid2::new(xs.clone(), ys.clone(), ps.ok.clone()),
        ok_reference: Grid2::new(xs.clone(), ys.clone(), pr.ok.clone()),
        i_sample: grid(vec![0.0; n2]),
        i_reference: grid(vec![0.0; n2]),
        intensity: grid(vec![0.0; n2]),
        opd: grid(vec![f64::NAN; n2]),
        visibility: grid(vec![f64::NAN; n2]),
        fold: (ps.fold_fraction, pr.fold_fraction),
    };
    for q in 0..n2 {
        // 振幅 = √(強度) × 場（強度は瞳の面積の割合 / 検出面の面積）
        let amp = |p: &rg::PixelData, z: &[C64], pw: f64| -> [C64; 3] {
            let a = (pw * p.i[q] / pi).sqrt();
            [p.ex[q] * a, p.ey[q] * a, z[q] * a]
        };
        let n2v = |v: &[C64; 3]| v.iter().map(|c| c.norm_sqr()).sum::<f64>();
        let a_s = if ps.ok[q] {
            amp(&ps, &zs, o.sample_power)
        } else {
            [C64::new(0.0, 0.0); 3]
        };
        let a_r = if pr.ok[q] {
            amp(&pr, &zr, o.reference_power)
        } else {
            [C64::new(0.0, 0.0); 3]
        };
        let (is, ir) = (n2v(&a_s), n2v(&a_r));
        out.i_sample.data_mut()[q] = is;
        out.i_reference.data_mut()[q] = ir;
        if ps.ok[q] && pr.ok[q] {
            let dl = ps.l[0][q] - pr.l[0][q] - o.delay;
            let cross: C64 = (0..3).map(|c| a_s[c] * a_r[c].conj()).sum::<C64>();
            let ph = C64::from_polar(1.0, -k * dl);
            out.intensity.data_mut()[q] = is + ir + 2.0 * (cross * ph).re;
            out.opd.data_mut()[q] = dl / (lam * 1e-3);
            out.visibility.data_mut()[q] = if is + ir > 0.0 {
                2.0 * cross.norm() / (is + ir)
            } else {
                0.0
            };
        } else {
            out.intensity.data_mut()[q] = is + ir;
        }
    }
    Ok(out)
}

/// 検出面の範囲: 左下の画素の中心 (x0, y0) と画素の間隔。center・width を省けば光線の届く範囲を覆う正方形
fn area(
    rays: &[&RayGrid],
    n: usize,
    center: Option<(f64, f64)>,
    width: Option<f64>,
) -> Result<(f64, f64, f64)> {
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for r in rays {
        for q in 0..r.ok.len() {
            if r.ok[q] {
                x0 = x0.min(r.xs[q]);
                x1 = x1.max(r.xs[q]);
                y0 = y0.min(r.ys[q]);
                y1 = y1.max(r.ys[q]);
            }
        }
    }
    if x0 > x1 {
        invalid!("no ray reaches the image");
    }
    let c = center.unwrap_or((0.5 * (x0 + x1), 0.5 * (y0 + y1)));
    let wd = width.unwrap_or_else(|| {
        let h = (x1 - c.0)
            .abs()
            .max((x0 - c.0).abs())
            .max((y1 - c.1).abs())
            .max((y0 - c.1).abs());
        2.0 * h
    });
    if !(wd > 0.0) {
        invalid!("detector width {wd} mm");
    }
    let dx = if n > 1 { wd / (n - 1) as f64 } else { wd };
    Ok((
        c.0 - 0.5 * dx * (n - 1) as f64,
        c.1 - 0.5 * dx * (n - 1) as f64,
        dx,
    ))
}

/// N 本の経路の 1 本（[`detector_sum`]）: 系・強度にかける数・足す光路長 [mm]・入射偏光（偏光を扱うとき）
#[derive(Debug, Clone, Copy)]
pub struct BeamIn<'a> {
    pub sys: &'a System,
    pub power: f64,
    pub delay: f64,
    pub input: InputPol,
}

/// N 本の経路を重ねた像面上の強度（[`detector_sum`]）
#[derive(Debug, Clone)]
pub struct DetectorSum {
    /// 画素の間隔 [mm]
    pub dx: f64,
    /// 波長 [µm]
    pub wavelength: f64,
    /// 重ねた強度 |Σ A_i e^{−ikL_i}|²
    pub intensity: Grid2,
    /// 経路ごとの強度（power をかけた値。届かない画素は 0）
    pub each: Vec<Grid2>,
    /// 画素に届いた経路の数
    pub count: Grid2<usize>,
}

/// N 本の経路（多光束の干渉計、ゴーストの重なり）の像面上の干渉: 画素ごとに場を足して I = |Σ A_i e^{−ik(L_i + delay_i)}|²。
/// 範囲・瞳の照らし方・偏光の扱いは [`detector`] と同じ（2 本なら [`detector`] の intensity と同じ）。
/// `coat` を指定すると偏光追跡の場で重ねる（入射偏光は各経路の input）
pub fn detector_sum(
    beams: &[BeamIn],
    field: FieldSel,
    w: Option<usize>,
    o: &DetectorOpts,
    coat: Option<&Coatings>,
) -> Result<DetectorSum> {
    if beams.is_empty() {
        invalid!("no beams to overlay");
    }
    if o.pupil < 2 {
        invalid!("the pupil grid must be 2 or more");
    }
    if o.npx < 1 {
        invalid!("the number of pixels must be 1 or more");
    }
    if beams
        .iter()
        .any(|b| !(b.power >= 0.0) || !b.delay.is_finite())
    {
        invalid!("intensity weights must be 0 or more and delay finite");
    }
    let s0 = beams[0].sys;
    let lam = s0.wavelengths[w.unwrap_or(s0.primary).min(s0.wavelengths.len() - 1)];
    let mut grids = Vec::with_capacity(beams.len());
    for b in beams {
        let wi = w.unwrap_or(b.sys.primary);
        if wi >= b.sys.wavelengths.len() {
            invalid!("the wavelength number is out of range");
        }
        if (b.sys.wavelengths[wi] - lam).abs() > 1e-12 * lam {
            invalid!(
                "the beam wavelengths differ ({} µm, {} µm)",
                lam,
                b.sys.wavelengths[wi]
            );
        }
        grids.push(trace_grid(
            b.sys,
            field,
            o.pupil,
            wi,
            coat.map(|c| (b.input, c)),
        )?);
    }
    let n = o.npx;
    let rs: Vec<&RayGrid> = grids.iter().map(|g| &g.0).collect();
    let (x0, y0, dx) = area(&rs, n, o.center, o.width)?;
    let px: Vec<(rg::PixelData, Vec<C64>)> = grids
        .iter()
        .map(|(r, e)| raster(r, e, n, x0, y0, dx))
        .collect();
    // 光路長の基準（位相の桁落ちを避ける。差だけが効く）
    let l0 = px
        .iter()
        .flat_map(|(p, _)| (0..p.ok.len()).filter(|&q| p.ok[q]).map(|q| p.l[0][q]))
        .fold(f64::INFINITY, f64::min);
    let k = 2.0 * std::f64::consts::PI / (lam * 1e-3);
    let n2 = n * n;
    let pi = std::f64::consts::PI;
    let xs: Vec<f64> = (0..n).map(|i| x0 + i as f64 * dx).collect();
    let ys: Vec<f64> = (0..n).map(|j| y0 + j as f64 * dx).collect();
    let mut total = vec![0.0; n2];
    let mut each = vec![vec![0.0; n2]; beams.len()];
    let mut count = vec![0usize; n2];
    for q in 0..n2 {
        let mut sum = [C64::new(0.0, 0.0); 3];
        for (i, ((p, z), b)) in px.iter().zip(beams).enumerate() {
            if !p.ok[q] {
                continue;
            }
            count[q] += 1;
            let a = (b.power * p.i[q] / pi).sqrt();
            let v = [p.ex[q] * a, p.ey[q] * a, z[q] * a];
            each[i][q] = v.iter().map(|c| c.norm_sqr()).sum();
            let ph = C64::from_polar(1.0, -k * (p.l[0][q] + b.delay - l0));
            for c in 0..3 {
                sum[c] += v[c] * ph;
            }
        }
        total[q] = sum.iter().map(|c| c.norm_sqr()).sum();
    }
    let grid = |v: Vec<f64>| Grid2::new(xs.clone(), ys.clone(), v);
    Ok(DetectorSum {
        dx,
        wavelength: lam,
        intensity: grid(total),
        each: each.into_iter().map(grid).collect(),
        count: Grid2::new(xs.clone(), ys.clone(), count),
    })
}
