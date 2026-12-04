//! 横軸を振る解析: スルーフォーカス MTF、フィールド MTF、RMS の各種（視野・フォーカス・波長）。
//!
//! どれも [`crate::analysis`] の MTF・スポット・OPD を点ごとに呼ぶ。像面のずらしは像面の手前の面の厚さを
//! 変える（OpticStudio の Through Focus・RMS vs Focus と同じ。厚さのソルブは解き直さない）。視野の刻みは正規化
//! 視野で 0 から 1 まで（ケラレ係数のない系か、定義済みの視野の点だけ）。波長を振るときは、その波長を系の波長の
//! 末尾に重み 0 で足して単色で計算する（主波長・視野の定義は変えない）。
//!
//! 横軸のある点で計算できない（瞳の縁がけられる・光線が届かないなど）ときは、その点を NaN にして warnings に
//! 理由を残し、ほかの点は続ける。

use crate::analysis::{self, MtfAxes};
use lensbench_core::error::Result;
use lensbench_core::focus::{FocusBase, FocusShift};
use lensbench_core::invalid;
use lensbench_core::pupil::{PupilAmp, PupilFunction, PupilGrid};
use lensbench_core::system::{Cols, FieldSel, FieldType, RayBuf, System};
use lensbench_core::Waves;
use std::sync::Arc;

// ------------------------------------------------------------------------------------------ 系の変更
/// 像面を dz [レンズ単位] ずらした系（像面の手前の面の厚さに dz を足す。+ は光の進む向きに遠ざける）
pub fn defocus(s: &System, dz: f64) -> Result<System> {
    if !dz.is_finite() {
        invalid!("image surface shift {dz}");
    }
    let mut d = s.clone();
    if dz != 0.0 {
        let j = d.image() - 1;
        d.edit_raw(|p| {
            p.surfaces[j].t += dz;
            Ok(())
        })?;
    }
    Ok(d)
}

/// [`defocus`] で、掃引の点で共有する光線の表 fb（[`lensbench_core::focus`]、使えない系は None）から追う系
fn defocus_shared(s: &System, dz: f64, fb: Option<&Arc<FocusBase>>) -> Result<System> {
    let mut d = defocus(s, dz)?;
    if let Some((fb, z)) = fb.and_then(|fb| Some((fb, fb.shift_of(&d)?))) {
        d.set_focus(FocusShift {
            base: fb.clone(),
            z,
        });
    }
    Ok(d)
}

// ------------------------------------------------------------------------------------------ 刻み
/// 0 から 1 までの n 点（n = 1 なら [0]）
pub fn steps01(n: usize) -> Vec<f64> {
    if n <= 1 {
        return vec![0.0];
    }
    (0..n).map(|k| k as f64 / (n - 1) as f64).collect()
}

/// −range から +range までの n 点（n = 1 なら [0]）
pub fn steps_sym(range: f64, n: usize) -> Vec<f64> {
    if n <= 1 {
        return vec![0.0];
    }
    (0..n)
        .map(|k| -range + 2.0 * range * k as f64 / (n - 1) as f64)
        .collect()
}

/// 視野を振る向き
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FieldAxis {
    X,
    #[default]
    Y,
    /// −x の向き（OpticStudio の Minus X）
    MinusX,
    /// −y の向き（Minus Y）
    MinusY,
}

impl FieldAxis {
    pub fn sel(self, h: f64) -> FieldSel {
        match self {
            FieldAxis::X => FieldSel::Norm(h, 0.0),
            FieldAxis::Y => FieldSel::Norm(0.0, h),
            FieldAxis::MinusX => FieldSel::Norm(-h, 0.0),
            FieldAxis::MinusY => FieldSel::Norm(0.0, -h),
        }
    }
    /// 正規化視野 h の視野の値（系の視野の単位: 角度 [°] か高さ [レンズ単位]）
    pub fn value(self, s: &System, h: f64) -> f64 {
        let (nx, ny) = s.field_norm_values();
        // + 0.0 は軸上の −0.0 を 0.0 にする（出力に "-0.0" を出さない）
        match self {
            FieldAxis::X => h * nx,
            FieldAxis::Y => h * ny,
            FieldAxis::MinusX => -h * nx + 0.0,
            FieldAxis::MinusY => -h * ny + 0.0,
        }
    }
}

// ------------------------------------------------------------------------------------------ MTF
/// 横軸を振った MTF。tan・sag は格子（x = 横軸の点、y = 周波数。`tan[k][i]` は周波数 k・点 i）
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct MtfSweep {
    pub tan: lensbench_core::grid::Grid2,
    pub sag: lensbench_core::grid::Grid2,
    pub warnings: Vec<String>,
}

impl MtfSweep {
    /// 横軸の点（焦点のずれ・正規化視野）
    pub fn x(&self) -> &[f64] {
        self.tan.x()
    }

    /// 周波数
    pub fn freqs(&self) -> &[f64] {
        self.tan.y()
    }
}

fn mtf_sweep(
    x: &[f64],
    freqs: &[f64],
    label: impl Fn(f64) -> String,
    bytes: impl Fn(f64) -> u64 + Sync + Send,
    one: impl Fn(f64) -> Result<analysis::Mtf> + Sync + Send,
) -> MtfSweep {
    let nf = freqs.len();
    let grid = || {
        lensbench_core::grid::Grid2::new(x.to_vec(), freqs.to_vec(), vec![f64::NAN; x.len() * nf])
    };
    let (mut tan, mut sag) = (grid(), grid());
    let mut warnings = Vec::new();
    // 点ごとに独立（周波数が少ないと 1 点の中の並列（周波数×向き）だけではコアが余るので、点でも並列にする。値は同じ）。
    // ただし求積の点数が大きい点（収差の大きい系・大きくずらした像面）は 1 点で数百 MB〜1.5 GB ほど使い、点を並列にすると
    // コアの数だけ掛かる（4 コアで 13 GB を超えて落ちた）。点ごとの見積もりの最大から、メモリの予算に収まる数ずつ求める
    let per = if x.len() > 1 {
        lensbench_core::par::map(x, |&xi| bytes(xi))
            .into_iter()
            .max()
            .unwrap_or(0)
    } else {
        0
    };
    let ms: Vec<Result<analysis::Mtf>> = lensbench_core::par::map_within(x, per, |&xi| one(xi));
    for ((i, &xi), m) in x.iter().enumerate().zip(ms) {
        match m {
            Ok(m) => {
                for k in 0..nf {
                    tan[k][i] = m.tan[k];
                    sag[k][i] = m.sag[k];
                }
            }
            Err(e) => warnings.push(format!("{}: {e}", label(xi), e = e.warning_text())),
        }
    }
    MtfSweep { tan, sag, warnings }
}

/// スルーフォーカス MTF（OpticStudio の FFT Through Focus MTF 相当）: 像面を dz ずつずらした回折 MTF。
/// w None なら多色、n は [`analysis::mtf`] の求積の点の数（None で自動）、axes は子午・球欠の向き
pub fn through_focus_mtf(
    s: &System,
    field: FieldSel,
    w: Waves,
    n: Option<usize>,
    freqs: &[f64],
    dz: &[f64],
    axes: MtfAxes,
) -> MtfSweep {
    let w = w.one();
    let fb = FocusBase::new(s);
    mtf_sweep(
        dz,
        freqs,
        |z| format!("shift {z}"),
        |z| {
            defocus_shared(s, z, fb.as_ref())
                .map_or(0, |d| analysis::point_bytes(&d, field, w, n, freqs.len()))
        },
        |z| {
            let d = defocus_shared(s, z, fb.as_ref())?;
            mtf_axes(&d, field, Waves::all_or(w), n, freqs, axes)
        },
    )
}

/// 掃引の 1 点の見積もり（[`through_focus_with`] などの bytes）で、点を 1 つずつ求める（1 点の中で並列に和をとり、
/// メモリを予算いっぱいまで使いうる求め方。Huygens MTF）
pub const ONE_AT_A_TIME: u64 = u64::MAX;

/// [`through_focus_mtf`] の 1 点の MTF の求め方を与えるもの（Huygens MTF・幾何 MTF の Through Focus）: 像面をずらした系と視野で
/// one を呼ぶ。bytes は 1 点が使うメモリの見積もり [バイト]（どの点も同じとする。ずらした系は作らない）で、予算に
/// 収まる数ずつ点を並列に求める（[`lensbench_core::par::map_within`]。[`ONE_AT_A_TIME`] は 1 点ずつ）
pub fn through_focus_with(
    s: &System,
    field: FieldSel,
    freqs: &[f64],
    dz: &[f64],
    bytes: u64,
    one: impl Fn(&System, FieldSel) -> Result<analysis::Mtf> + Sync + Send,
) -> MtfSweep {
    let fb = FocusBase::new(s);
    mtf_sweep(
        dz,
        freqs,
        |z| format!("shift {z}"),
        |_| bytes,
        |z| {
            let d = defocus_shared(s, z, fb.as_ref())?;
            one(&d, field)
        },
    )
}

/// [`field_mtf`] の 1 点の MTF の求め方を与えるもの（Huygens MTF・幾何 MTF の MTF vs Field）。ケラレ係数は使わない
pub fn field_mtf_with(
    s: &System,
    axis: FieldAxis,
    h: &[f64],
    freqs: &[f64],
    bytes: impl Fn(&System, FieldSel) -> u64 + Sync + Send,
    one: impl Fn(&System, FieldSel) -> Result<analysis::Mtf> + Sync + Send,
) -> MtfSweep {
    let (s, warn) = without_vig(s);
    let mut r = mtf_sweep(
        h,
        freqs,
        |h| format!("field {h}"),
        |h| bytes(&s, axis.sel(h)),
        |h| one(&s, axis.sel(h)),
    );
    r.warnings.splice(0..0, warn);
    r
}

/// 子午・球欠の向き axes の回折 MTF（既定の求め方、膜・偏光なし）
fn mtf_axes(
    s: &System,
    field: FieldSel,
    w: Waves,
    n: Option<usize>,
    freqs: &[f64],
    axes: MtfAxes,
) -> Result<analysis::Mtf> {
    analysis::mtf_amp(s, field, w, n, freqs, Default::default(), None, None, axes)
}

/// 視野の掃引用: ケラレ係数を 0 にした系（OpticStudio の MTF vs Field・RMS vs Field は定義済みの視野の点でも
/// ケラレ係数を使わない。A6 で確かめた）。係数があれば警告を返す
pub(crate) fn without_vig(s: &System) -> (std::borrow::Cow<'_, System>, Option<String>) {
    let has = s
        .fields
        .iter()
        .any(|f| f.vdx != 0.0 || f.vdy != 0.0 || f.vcx != 0.0 || f.vcy != 0.0 || f.van != 0.0);
    if !has {
        return (std::borrow::Cow::Borrowed(s), None);
    }
    (
        std::borrow::Cow::Owned(s.without_vignetting()),
        Some(
            "vignetting factors are not used (ignored in a field sweep, as in OpticStudio)".into(),
        ),
    )
}

/// フィールド MTF（OpticStudio の FFT MTF vs Field 相当）: 正規化視野 h（axis の向き）ごとの回折 MTF。ケラレ係数は使わない（OpticStudio と同じ）
pub fn field_mtf(
    s: &System,
    axis: FieldAxis,
    h: &[f64],
    w: Waves,
    n: Option<usize>,
    freqs: &[f64],
    axes: MtfAxes,
) -> MtfSweep {
    let w = w.one();
    let (s, warn) = without_vig(s);
    let mut r = mtf_sweep(
        h,
        freqs,
        |h| format!("field {h}"),
        |h| analysis::point_bytes(&s, axis.sel(h), w, n, freqs.len()),
        |h| mtf_axes(&s, axis.sel(h), Waves::all_or(w), n, freqs, axes),
    );
    r.warnings.splice(0..0, warn);
    r
}

/// 視野の格子（MTF Map・RMS Field Map）: 視野の値で中心 0・幅 (wx, wy) の nx × ny 点の正規化視野。
/// 点は y の行ごとに x の順（y・x とも小さい方から）。幅 0 の向きは 0 の 1 点。返すのは (点, 列の数)
pub fn field_grid(s: &System, wx: f64, wy: f64, nx: usize, ny: usize) -> (Vec<(f64, f64)>, usize) {
    let (fx, fy) = s.field_norm_values();
    let axis = |w: f64, n: usize| -> Vec<f64> {
        if n <= 1 || w == 0.0 {
            return vec![0.0];
        }
        (0..n)
            .map(|k| -w / 2.0 + w * k as f64 / (n - 1) as f64)
            .collect()
    };
    let (xs, ys) = (axis(wx, nx), axis(wy, ny));
    let pts = ys
        .iter()
        .flat_map(|&y| xs.iter().map(move |&x| (x / fx, y / fy)))
        .collect();
    (pts, xs.len())
}

/// MTF Map: 視野の格子の点 pts（正規化視野）ごとの MTF（点 one、1 点のメモリの見積もり bytes [バイト]）。tan・sag の x は点の番号。
/// ケラレ係数は使わない（MTF vs Field と同じ）
pub fn map_mtf_with(
    s: &System,
    pts: &[(f64, f64)],
    freqs: &[f64],
    bytes: impl Fn(&System, FieldSel) -> u64 + Sync + Send,
    one: impl Fn(&System, FieldSel) -> Result<analysis::Mtf> + Sync + Send,
) -> MtfSweep {
    let (s, warn) = without_vig(s);
    let idx: Vec<f64> = (0..pts.len()).map(|k| k as f64).collect();
    let at = |k: f64| {
        let (x, y) = pts[k as usize];
        FieldSel::Norm(x, y)
    };
    let mut r = mtf_sweep(
        &idx,
        freqs,
        |k| {
            let (x, y) = pts[k as usize];
            format!("field ({x}, {y})")
        },
        |k| bytes(&s, at(k)),
        |k| one(&s, at(k)),
    );
    r.warnings.splice(0..0, warn);
    r
}

/// FFT MTF Map: [`map_mtf_with`] の点を回折 MTF（[`field_mtf`] と同じ）で
pub fn map_mtf(
    s: &System,
    pts: &[(f64, f64)],
    w: Waves,
    n: Option<usize>,
    freqs: &[f64],
    axes: MtfAxes,
) -> MtfSweep {
    let w = w.one();
    map_mtf_with(
        s,
        pts,
        freqs,
        |s, f| analysis::point_bytes(s, f, w, n, freqs.len()),
        |s, f| mtf_axes(s, f, Waves::all_or(w), n, freqs, axes),
    )
}

// ------------------------------------------------------------------------------------------ RMS
/// RMS の基準
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RmsRef {
    /// 主光線（スポットは主光線の像点、波面はピストンだけ除く）
    Chief,
    /// 重心（スポットは光線の重心、波面はピストンと、参照点を像面で動かした分の傾きを除く）
    #[default]
    Centroid,
}

impl std::str::FromStr for RmsRef {
    type Err = String;
    /// "centroid" か "chief"
    fn from_str(reference: &str) -> std::result::Result<Self, String> {
        match reference {
            "centroid" => Ok(RmsRef::Centroid),
            "chief" => Ok(RmsRef::Chief),
            _ => Err(format!(
                "reference must be \"centroid\" or \"chief\" ({reference})"
            )),
        }
    }
}

/// RMS の設定
#[derive(Debug, Clone, Copy)]
pub struct RmsOpts {
    /// 瞳のガウス求積のリング数（腕は 4 rings + 2）
    pub rings: usize,
    pub reference: RmsRef,
    /// 単色の視野・波長の掃引で、実像高（と条件で定める視野）の視野を解析の波長の主光線で解く
    /// （OpticStudio の単色の RMS vs Field・RMS vs Wavelength と同じ。既定 false は主波長で解き、
    /// スポット・演算子・多色と同じ）
    pub field_wave: bool,
    /// 膜の透過とフレネル損失を光線の重みに入れる（系の入射の偏光と膜で。OpticStudio の Use Polarization、[`rms_amp`]）
    pub polarization: bool,
}

impl Default for RmsOpts {
    fn default() -> Self {
        RmsOpts {
            rings: 6,
            reference: RmsRef::Centroid,
            field_wave: false,
            polarization: false,
        }
    }
}

/// 1 点の RMS
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Rms {
    /// スポット半径の RMS（√(x² + y²)）・x 方向・y 方向 [レンズ単位]
    pub spot: f64,
    pub spot_x: f64,
    pub spot_y: f64,
    /// 波面収差の RMS [波]（多色は波長ごとの分散を重みで平均した平方根。基準の取り方は [`wfe_var`]）
    pub wfe: f64,
    /// ストレール比の近似 exp(−(2π·wfe)²)（多色は波長ごとの値の重み付き平均。OpticStudio は多色の値を出さない）
    pub strehl: f64,
}

impl Rms {
    const NAN: Rms = Rms {
        spot: f64::NAN,
        spot_x: f64::NAN,
        spot_y: f64::NAN,
        wfe: f64::NAN,
        strehl: f64::NAN,
    };
}

/// 波面の RMS [波] を波長ごとに（ガウス求積、けられた光線は除く）。OpticStudio の RMS vs Field などと同じ定義
/// （26.1 の値と 1e-7 で一致を確かめた）:
/// - 単色（poly = false、ws は 1 波長）: その波長自身の主光線を基準にした OPD。chief はピストンだけ除く。centroid は
///   ピストンと、像空間の方向余弦の主光線からのずれ (L − Lc, M − Mc) に比例する項（参照点を像面で動かしたときの
///   OPD の変化と同じ形）を重み付き最小二乗で除く（瞳座標 px・py の傾きではない）。
/// - 多色（poly = true）: 全波長の OPD を主波長の主光線を基準に。chief は波長ごとにピストンを除く。centroid は
///   波長ごとのピストンと、全波長に共通の (L − Lc, M − Mc) の係数 [波]（Lc は主波長の主光線）を一緒に当てはめて除く。
/// - アフォーカル（参照が平面波）の centroid は (L − Lc, M − Mc) の代わりに瞳座標 (px, py)（参照の平面を傾けた分）。
///
/// os は波長ごとの瞳関数（ガウス求積の格子。参照の主光線は多色なら主波長）。
/// 返すのは波長ごとの分散（os の順）
fn wfe_var(s: &System, os: &[&PupilFunction], r: RmsRef) -> Result<Vec<f64>> {
    let nw = os.len();
    // 波長ごとの (OPD, L − Lc, M − Mc, 重み)（重みは求積の重み × 瞳関数の振幅 A（[`analysis::apodized_amplitude`]
    // と同じ理由）で、波長の中で和 1）
    let mut rows: Vec<Vec<(f64, f64, f64, f64)>> = Vec::with_capacity(nw);
    for &o in os {
        let c = &o.chief;
        let (px, py) = (&o.samples.px, &o.samples.py);
        let wt: Vec<f64> = (0..o.len()).map(|i| o.samples.wt[i] * o.amp[i]).collect();
        if !c.traced(0) {
            invalid!("the chief ray doesn't reach the image");
        }
        let (lc, mc) = (c.rays[0].lmn[0], c.rays[0].lmn[1]);
        let idx: Vec<usize> = (0..o.len()).filter(|&i| o.mask[i]).collect();
        let sw: f64 = idx.iter().map(|&i| wt[i]).sum();
        if idx.is_empty() || !(sw > 0.0) {
            invalid!(code = lensbench_core::error::code::ALL_VIGNETTED; "no valid rays (all vignetted)");
        }
        rows.push(
            idx.iter()
                .map(|&i| {
                    // アフォーカルは参照が平面波なので、参照の向きを傾けた分は瞳の位置に比例（瞳座標で）
                    if s.afocal {
                        return (o.opd[i], px[i], py[i], wt[i] / sw);
                    }
                    let k = o.rays.lmn[i];
                    (o.opd[i], k[0] - lc, k[1] - mc, wt[i] / sw)
                })
                .collect(),
        );
    }
    // 未知数: 波長ごとのピストン nw 個と、centroid なら傾きの係数 2 個（多色は全波長で共通、単色は 1 波長なので同じ）
    let nt = if r == RmsRef::Centroid { 2 } else { 0 };
    let m = nw + nt;
    let mut g = vec![vec![0.0; m]; m];
    let mut v = vec![0.0; m];
    for (j, rw) in rows.iter().enumerate() {
        for &(y, dl, dm, q) in rw {
            let mut b = vec![0.0; m];
            b[j] = 1.0;
            if nt == 2 {
                b[nw] = dl;
                b[nw + 1] = dm;
            }
            for p in 0..m {
                if b[p] == 0.0 {
                    continue;
                }
                v[p] += q * b[p] * y;
                for t in 0..m {
                    g[p][t] += q * b[p] * b[t];
                }
            }
        }
    }
    let c = lensbench_core::linalg::solve_or_zero(g, v);
    Ok(rows
        .iter()
        .enumerate()
        .map(|(j, rw)| {
            rw.iter()
                .map(|&(y, dl, dm, q)| {
                    let mut e = y - c[j];
                    if nt == 2 {
                        e -= c[nw] * dl + c[nw + 1] * dm;
                    }
                    q * e * e
                })
                .sum()
        })
        .collect())
}

/// 1 点の RMS（スポット半径・x・y、波面、ストレール比）。w None なら多色
pub fn rms(s: &System, field: FieldSel, w: Waves, o: RmsOpts) -> Result<Rms> {
    if !o.polarization {
        return rms_amp(s, field, w, o, None);
    }
    let co = lensbench_core::coating::Coatings::for_system(s)?;
    let ws: Vec<usize> = w
        .one()
        .map_or_else(|| (0..s.wavelengths.len()).collect(), |w| vec![w]);
    let pa = crate::pupil_amp::PolAmp::new(
        s,
        field,
        &ws,
        &co,
        crate::pupil_amp::POL_GRID,
        s.input_pol.jones(),
    )?;
    rms_amp(s, field, w, o, Some(&pa))
}

/// [`rms`] に、膜・偏光の振幅 extra（[`PupilAmp`]、OpticStudio の「Use Polarization」）を足す。スポットの光線の重みに透過の
/// 強度 extra²、波面の重みに瞳関数の振幅（extra を含む）を掛け、多色の波長の重みには振幅の透過率の平均を掛ける
/// （[`lensbench_core::pupil::wave_weight_wavefront`]。スポットは系の波長の重みと光線ごとの強度で重み付けする）
pub fn rms_amp(
    s: &System,
    field: FieldSel,
    w: Waves,
    o: RmsOpts,
    extra: Option<&dyn PupilAmp>,
) -> Result<Rms> {
    let w = w.one();
    if o.rings == 0 {
        invalid!("the number of rings must be 1 or more");
    }
    let ws: Vec<usize> = match w {
        None => (0..s.wavelengths.len()).collect(),
        Some(w) => vec![w],
    };
    let ks: Vec<(usize, f64)> = ws
        .iter()
        .map(|&wi| -> Result<(usize, f64)> {
            Ok((
                wi,
                match extra {
                    None if ws.len() == 1 => 1.0,
                    None => s.weights[wi],
                    Some(_) => lensbench_core::pupil::wave_weight_wavefront(
                        s,
                        field,
                        wi,
                        ws.len() > 1,
                        extra,
                    )?,
                },
            ))
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .filter(|x| x.1 > 0.0)
        .collect();
    let wsum: f64 = ks.iter().map(|x| x.1).sum();
    if !(wsum > 0.0) {
        invalid!("no weighted wavelength");
    }
    // 同じ求積の点の追跡からスポットと OPD の両方を作る（スポットは重み 0 の波長も含め、その分は OPD を求めない）
    let grid = PupilGrid::Gauss {
        rings: o.rings,
        arms: None,
    };
    let smp = grid.samples();
    let (px, py, wt) = (&smp.px, &smp.py, &smp.wt);
    let poly = w.is_none();
    // OPD を求めた波長は Ok（瞳関数）、重み 0 の波長は Err（スポット用の追跡だけ）
    type Traced = std::result::Result<std::sync::Arc<PupilFunction>, RayBuf>;
    let mut rs: Vec<(usize, Traced)> = Vec::with_capacity(ws.len());
    for &wi in &ws {
        rs.push(if ks.iter().any(|k| k.0 == wi) {
            (
                wi,
                Ok(PupilFunction::trace_amp(
                    s,
                    field,
                    Some(wi),
                    grid,
                    poly,
                    extra,
                )?),
            )
        } else {
            let mut b = RayBuf::with_cols(Cols::XYZ | Cols::LMN);
            s.try_trace_into(field, px, py, Some(wi), None, &mut b)?;
            (wi, Err(b))
        });
    }
    let os: Vec<&PupilFunction> = rs
        .iter()
        .filter_map(|(_, r)| r.as_ref().ok().map(|p| &**p))
        .collect();
    // スポットの主光線は単色ならその波長、多色なら主波長（OPD の参照の主光線と同じ）
    let rc = &os[0].chief;
    let tr: Vec<(usize, &RayBuf)> = rs
        .iter()
        .map(|(wi, r)| (*wi, r.as_ref().map_or_else(|t| t, |o| &o.rays)))
        .collect();
    // スポットの重みにもアポダイゼーションの強度（波面は wfe_var が瞳関数の振幅で掛ける）
    let wt = analysis::apodized(s, field, px, py, wt)?;
    // 光線の重みに透過の強度（spot_of は全光線の重みの和で割るので、多色の波長の取り分は透過した光量に比例する）
    let per = |wi: usize, i: usize| -> f64 {
        extra.map_or(1.0, |a| {
            let v = a.amp(wi, px[i], py[i]);
            if v.is_finite() {
                v * v
            } else {
                0.0
            }
        })
    };
    let sp = analysis::spot_of_with(s, &tr, &wt, rc, &per);
    let (rx, ry) = match o.reference {
        RmsRef::Chief => sp.chief,
        RmsRef::Centroid => sp.centroid,
    };
    let sw: f64 = sp.weight.iter().sum();
    let mom = |f: &dyn Fn(usize) -> f64| {
        ((0..sp.x.len()).map(|i| f(i) * sp.weight[i]).sum::<f64>() / sw).sqrt()
    };
    let sx = mom(&|i| (sp.x[i] - rx).powi(2));
    let sy = mom(&|i| (sp.y[i] - ry).powi(2));
    let vars = wfe_var(s, &os, o.reference)?;
    let (mut var, mut st) = (0.0, 0.0);
    for (&(_, k), &v) in ks.iter().zip(&vars) {
        var += k * v;
        st += k * (-(2.0 * std::f64::consts::PI).powi(2) * v).exp();
    }
    Ok(Rms {
        spot: sx.hypot(sy),
        spot_x: sx,
        spot_y: sy,
        wfe: (var / wsum).sqrt(),
        strehl: st / wsum,
    })
}

/// 横軸を振った RMS
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct RmsSweep {
    pub x: Vec<f64>,
    pub rms: Vec<Rms>,
    pub warnings: Vec<String>,
}

fn rms_sweep(
    x: &[f64],
    label: impl Fn(f64) -> String,
    one: impl Fn(f64) -> Result<Rms> + Sync + Send,
) -> RmsSweep {
    let mut warnings = Vec::new();
    // 点ごとに独立なので並列（警告は点の順）
    let rms = lensbench_core::par::map(x, |&v| one(v))
        .into_iter()
        .zip(x)
        .map(|(r, &v)| {
            r.unwrap_or_else(|e| {
                warnings.push(format!("{}: {e}", label(v), e = e.warning_text()));
                Rms::NAN
            })
        })
        .collect();
    RmsSweep {
        x: x.to_vec(),
        rms,
        warnings,
    }
}

/// o.field_wave のとき、実像高・条件で定める視野を波長 w の主光線で解く系（主波長・エイミングはそのまま）
fn field_at_wave(s: &System, w: usize, o: RmsOpts) -> Result<std::borrow::Cow<'_, System>> {
    let by_ray = matches!(s.field_type, FieldType::RealH | FieldType::Solve(_));
    if !o.field_wave || !by_ray || w == s.primary {
        return Ok(std::borrow::Cow::Borrowed(s));
    }
    let mut d = s.clone();
    d.edit_raw(|p| {
        p.field_wave = Some(w);
        Ok(())
    })?;
    Ok(std::borrow::Cow::Owned(d))
}

/// RMS vs Field: 正規化視野 h（axis の向き）ごと。ケラレ係数は使わない（OpticStudio と同じ）
pub fn rms_vs_field(s: &System, axis: FieldAxis, h: &[f64], w: Waves, o: RmsOpts) -> RmsSweep {
    let w = w.one();
    let (s, warn) = without_vig(s);
    let s = match w {
        Some(w) => match field_at_wave(&s, w, o) {
            Ok(d) => std::borrow::Cow::Owned(d.into_owned()),
            Err(e) => {
                let mut r = rms_sweep(h, |h| format!("field {h}"), |_| Err(e.clone()));
                r.warnings.splice(0..0, warn);
                return r;
            }
        },
        None => s,
    };
    let mut r = rms_sweep(
        h,
        |h| format!("field {h}"),
        |h| rms(&s, axis.sel(h), Waves::all_or(w), o),
    );
    r.warnings.splice(0..0, warn);
    r
}

/// RMS Field Map: 視野の格子の点 pts（正規化視野、[`field_grid`]）ごと。x は点の番号。ケラレ係数は使わない
pub fn rms_map(s: &System, pts: &[(f64, f64)], w: Waves, o: RmsOpts) -> RmsSweep {
    let w = w.one();
    let (s, warn) = without_vig(s);
    let s = match w {
        Some(w) => match field_at_wave(&s, w, o) {
            Ok(d) => std::borrow::Cow::Owned(d.into_owned()),
            Err(e) => {
                let idx: Vec<f64> = (0..pts.len()).map(|k| k as f64).collect();
                let mut r = rms_sweep(&idx, |k| format!("field {k}"), |_| Err(e.clone()));
                r.warnings.splice(0..0, warn);
                return r;
            }
        },
        None => s,
    };
    let idx: Vec<f64> = (0..pts.len()).map(|k| k as f64).collect();
    let mut r = rms_sweep(
        &idx,
        |k| {
            let (x, y) = pts[k as usize];
            format!("field ({x}, {y})")
        },
        |k| {
            let (x, y) = pts[k as usize];
            rms(&s, FieldSel::Norm(x, y), Waves::all_or(w), o)
        },
    );
    r.warnings.splice(0..0, warn);
    r
}

/// RMS vs Focus: 像面のずらし dz ごと
pub fn rms_vs_focus(s: &System, field: FieldSel, dz: &[f64], w: Waves, o: RmsOpts) -> RmsSweep {
    let w = w.one();
    let fb = FocusBase::new(s);
    rms_sweep(
        dz,
        |z| format!("shift {z}"),
        |z| {
            rms(
                &defocus_shared(s, z, fb.as_ref())?,
                field,
                Waves::all_or(w),
                o,
            )
        },
    )
}

/// RMS vs Wavelength: 波長 lams [µm] ごとの単色（主波長・視野の定義は系のまま。o.field_wave で実像高の視野を各波長で解く）
pub fn rms_vs_wavelength(s: &System, field: FieldSel, lams: &[f64], o: RmsOpts) -> RmsSweep {
    rms_sweep(
        lams,
        |l| format!("wavelength {l} µm"),
        |l| {
            let (d, w) = s.with_wavelength(l)?;
            let d2: std::borrow::Cow<'_, System> = field_at_wave(&d, w, o)?;
            rms(&d2, field, Waves::One(w), o)
        },
    )
}

/// 系の波長の最小から最大までの n 点 [µm]
pub fn wavelength_steps(s: &System, n: usize) -> Vec<f64> {
    let lo = s.wavelengths.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = s.wavelengths.iter().cloned().fold(0.0, f64::max);
    steps01(n).iter().map(|t| lo + (hi - lo) * t).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load_zmx(rel: &str) -> System {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        lensbench_formats::zmx::load_with(
            &root.join(rel),
            &lensbench_formats::zmx::LoadOptions {
                cfg: 1,
                catalog_dirs: vec![root.join("tests/glass")],
                ..Default::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn point_bytes_grow_for_strongly_aberrated_systems() {
        // O5 は MTF が 1e-5 台まで落ちる収差の大きい系で、自動の求積の点数が上限 4096 になる（掃引の点を並列に
        // すると 1 点 1.5 GB ほどがコアの数だけ掛かった）。A0 はふつうの系
        let o5 = load_zmx("tests/surftypes_os/O5/system.zmx");
        let f = FieldSel::Index(0);
        let one = analysis::point_bytes(&o5, f, Some(o5.primary), None, 20);
        assert!(one > lensbench_core::mem::GIB, "{one}");
        // 波長は並列に求めるので全波長は和（O5 は 1 波長）
        assert_eq!(
            analysis::point_bytes(&o5, f, None, None, 20),
            one * o5.wavelengths.len() as u64
        );
        assert!(
            analysis::point_bytes(&o5, f, None, Some(200), 20) < 100 * lensbench_core::mem::MIB
        );
        let a0 = load_zmx("tests/refs/A0/system.zmx");
        assert!(analysis::point_bytes(&a0, f, None, None, 20) < 100 * lensbench_core::mem::MIB);
        // 予算 4 GB なら O5 の 1 波長の点は同時に 2 点まで（13 GB を超えて落ちた 4 点並列にしない）
        lensbench_core::mem::with_budget(Some(4 * lensbench_core::mem::GIB), || {
            assert!(lensbench_core::mem::parallel(one) <= 3);
        });
    }

    /// 予算を超える MTF は配列を取る前に符号 resource.memory の誤り。掃引ではその点が注意になる
    #[test]
    fn mtf_over_the_budget_fails_with_the_memory_code() {
        use lensbench_core::mem;
        let o5 = load_zmx("tests/surftypes_os/O5/system.zmx");
        let f = FieldSel::Index(0);
        mem::with_budget(Some(256 * mem::MIB), || {
            let e = analysis::mtf(&o5, f, Waves::One(o5.primary), None, &[0.0, 10.0]).unwrap_err();
            assert_eq!(e.code(), lensbench_core::error::code::MEMORY);
            assert!(e.english().contains("MTF pupil sampling 4096"), "{e}");
            let r = through_focus_mtf(
                &o5,
                f,
                Waves::One(o5.primary),
                None,
                &[10.0],
                &[0.0, 0.01],
                MtfAxes::default(),
            );
            assert_eq!(r.warnings.len(), 2, "{:?}", r.warnings);
            assert!(r.warnings[0].contains("--max-memory"), "{:?}", r.warnings);
        });
    }

    #[test]
    fn solve_singular_returns_weighted_mean() {
        // 点がすべて x = 0 の線上にあると特異。傾き x は 0 に、ピストンと y の傾きは当てはまる
        let pts = [(0.0, 3.0, 1.0), (0.0, 4.0, 2.0), (0.0, 5.0, 0.5)];
        let mut g = vec![vec![0.0; 3]; 3];
        let mut v = vec![0.0; 3];
        for &(x, y, w) in &pts {
            let f = [1.0, x, y];
            let z: f64 = 1.5 + 2.0 * y;
            for p in 0..3 {
                v[p] += w * f[p] * z;
                for q in 0..3 {
                    g[p][q] += w * f[p] * f[q];
                }
            }
        }
        let r = lensbench_core::linalg::solve_or_zero(g, v);
        assert!(
            (r[0] - 1.5).abs() < 1e-12 && r[1] == 0.0 && (r[2] - 2.0).abs() < 1e-12,
            "{r:?}"
        );
        // 傾きの列がすべて 0 ならピストンは重み付き平均
        let r = lensbench_core::linalg::solve_or_zero(
            vec![vec![2.0, 0.0, 0.0], vec![0.0; 3], vec![0.0; 3]],
            vec![3.0, 0.0, 0.0],
        );
        assert_eq!(r, vec![1.5, 0.0, 0.0]);
    }

    #[test]
    fn solve_recovers_a_plane() {
        let pts = [(0.1, 0.2), (-0.5, 0.3), (0.7, -0.4), (0.0, 0.0), (0.3, 0.9)];
        let (a, b, c) = (0.3, -1.2, 2.5);
        let mut g = vec![vec![0.0; 3]; 3];
        let mut v = vec![0.0; 3];
        for &(x, y) in &pts {
            let f = [1.0, x, y];
            let z = a + b * x + c * y;
            for p in 0..3 {
                v[p] += f[p] * z;
                for q in 0..3 {
                    g[p][q] += f[p] * f[q];
                }
            }
        }
        let r = lensbench_core::linalg::solve_or_zero(g, v);
        assert!((r[0] - a).abs() < 1e-12 && (r[1] - b).abs() < 1e-12 && (r[2] - c).abs() < 1e-12);
    }

    #[test]
    fn steps() {
        assert_eq!(steps01(3), vec![0.0, 0.5, 1.0]);
        assert_eq!(steps_sym(0.1, 3), vec![-0.1, 0.0, 0.1]);
        assert_eq!(steps_sym(0.1, 1), vec![0.0]);
    }
}
