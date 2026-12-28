//! 横軸を振る解析: スルーフォーカス MTF、フィールド MTF、RMS の各種（視野・フォーカス・波長）。
//!
//! どれも [`crate::analysis`] の MTF・スポット・OPD を点ごとに呼ぶ。像面のずらしは光の進む向きに正で、像面の手前の
//! 面の厚さを変える（厚さのソルブは解き直さない。OpticStudio の Through Focus・RMS vs Focus は厚さに足す向きが正で、
//! ミラーが奇数枚の系では符号が逆）。視野の刻みは正規化
//! 視野で 0 から 1 まで（ケラレ係数のない系か、定義済みの視野の点だけ）。波長を振るときは、その波長を系の波長の
//! 末尾に重み 0 で足して単色で計算する（主波長・視野の定義は変えない）。
//!
//! 横軸のある点で計算できない（瞳の縁がけられる・光線が届かないなど）ときは、その点を NaN にして warnings に
//! 理由を残し、ほかの点は続ける。

use crate::analysis::{self, MtfAxes};
use lensbench_core::error::{Error, Result};
use lensbench_core::focus::{FocusBase, FocusShift};
use lensbench_core::invalid;
use lensbench_core::pupil::{PupilAmp, PupilFunction, PupilGrid};
use lensbench_core::system::{Cols, FieldSel, FieldType, RayBuf, System};
use lensbench_core::Waves;
use std::sync::Arc;

// ------------------------------------------------------------------------------------------ 系の変更
/// 像面を dz [レンズ単位] ずらした系（+ は光の進む向き）。像面の手前の面の厚さを変えるので、ミラーが奇数枚なら
/// 厚さから dz を引く
pub fn defocus(s: &System, dz: f64) -> Result<System> {
    if !dz.is_finite() {
        invalid!("image surface shift {dz}");
    }
    let mut d = s.clone();
    if dz != 0.0 {
        let j = d.image() - 1;
        let sign = forward(s);
        d.edit_raw(|p| {
            p.surfaces[j].t += sign * dz;
            Ok(())
        })?;
    }
    Ok(d)
}

/// [`defocus`] で、掃引の点で共有する光線の表 fb（[`lensbench_core::focus`]、使えない系は None）から追う系
pub(crate) fn defocus_shared(s: &System, dz: f64, fb: Option<&Arc<FocusBase>>) -> Result<System> {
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
    first: bool,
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
    // 元の PSF の格子の様子（Huygens MTF の点だけ）
    let mut checks: Vec<(String, crate::psf::PsfCheck)> = Vec::new();
    // 点ごとに独立（周波数が少ないと 1 点の中の並列（周波数×向き）だけではコアが余るので、点でも並列にする。値は同じ）。
    // ただし求積の点数が大きい点（収差の大きい系・大きくずらした像面）は 1 点で数百 MB〜1.5 GB ほど使い、点を並列にすると
    // コアの数だけ掛かる（4 コアで 13 GB を超えて落ちた）。点ごとの見積もりの最大から、メモリの予算に収まる数ずつ求める
    // first なら初めの点を先に 1 点だけ求め（1 点の中は並列）、残りをそのあと並列に。焦点の掃引で、ずらす前の系の
    // 光線の表（[`FocusBase`]）に初めの点が追った光線を置き、残りの点がそれを引けるように（はじめから点を並列にすると
    // 同じ瞳の点を同時に追い、表が役に立たない。全部を順にすると、1 点の中の並列が足りない重い系が遅くなる）
    let per = if x.len() > 1 {
        lensbench_core::par::map(x, |&xi| bytes(xi))
            .into_iter()
            .max()
            .unwrap_or(0)
    } else {
        0
    };
    let k0 = usize::from(first && x.len() > 1);
    let mut ms: Vec<Result<analysis::Mtf>> = x[..k0].iter().map(|&xi| one(xi)).collect();
    ms.extend(lensbench_core::par::map_within(&x[k0..], per, |&xi| {
        one(xi)
    }));
    for ((i, &xi), m) in x.iter().enumerate().zip(ms) {
        match m {
            Ok(m) => {
                for k in 0..nf {
                    tan[k][i] = m.tan[k];
                    sag[k][i] = m.sag[k];
                }
                checks.extend(m.psf.map(|c| (label(xi), c)));
            }
            Err(e) => warnings.push(format!("{}: {e}", label(xi), e = e.warning_text())),
        }
    }
    warnings.extend(crate::psf::PsfCheck::sweep_warnings(&checks, x.len()));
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
    // 光線の表が使えれば、自動の点数を波長ごとに掃引の点の最大にそろえる（点数が点ごとに変わると瞳の点の並びが全部
    // 変わり、表に当たらない。像面だけをずらすので瞳の点の光線はどの点でも同じ）。点数が増える点は求積が細かくなるだけ
    let ws: Vec<usize> = w.map_or_else(|| (0..s.wavelengths.len()).collect(), |w| vec![w]);
    let auto_n: Vec<Option<usize>> = match (&fb, n) {
        (Some(_), None) => (0..s.wavelengths.len())
            .map(|wi| {
                if !ws.contains(&wi) {
                    return None;
                }
                dz.iter()
                    .filter_map(|&z| {
                        let d = defocus_shared(s, z, fb.as_ref()).ok()?;
                        Some(analysis::mtf_points(
                            analysis::opd_slope_max(&d, field, wi).ok()?,
                        ))
                    })
                    .max()
            })
            .collect(),
        _ => vec![None; s.wavelengths.len()],
    };
    mtf_sweep(
        dz,
        fb.is_some(),
        freqs,
        |z| format!("shift {z}"),
        |z| {
            defocus_shared(s, z, fb.as_ref())
                .map_or(0, |d| analysis::point_bytes(&d, field, w, n, freqs.len()))
        },
        |z| {
            let d = defocus_shared(s, z, fb.as_ref())?;
            analysis::mtf_amp_auto(
                &d,
                field,
                Waves::all_or(w),
                n,
                freqs,
                Default::default(),
                None,
                None,
                axes,
                &|wi| auto_n.get(wi).copied().flatten(),
            )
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
        false,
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
        false,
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
        false,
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
        false,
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
///   当てはめの重みにも波長の重み ks を掛ける（後の平均と同じ重みで、平均した分散が最小になる。同じ光を波長 2 本に
///   分けても値が変わらない）。
/// - アフォーカル（参照が平面波）の centroid は (L − Lc, M − Mc) の代わりに瞳座標 (px, py)（参照の平面を傾けた分）。
///
/// os は波長ごとの瞳関数（ガウス求積の格子。参照の主光線は多色なら主波長）、ks はその波長の重み（正。相対値）。
/// 返すのは波長ごとの分散（os の順）
fn wfe_var(s: &System, os: &[&PupilFunction], ks: &[f64], r: RmsRef) -> Result<Vec<f64>> {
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
    let top = ks.iter().copied().fold(0.0, f64::max);
    for (j, rw) in rows.iter().enumerate() {
        for &(y, dl, dm, q) in rw {
            let q = q * (ks[j] / top);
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
    whole(rms_point(s, field, w, o)?)
}

/// 波面まで求まった値だけを返す
fn whole((r, missed): (Rms, Option<Error>)) -> Result<Rms> {
    missed.map_or(Ok(r), Err)
}

/// [`rms`] の値と、波面だけ求められなかった理由（[`rms_parts`]）
fn rms_point(s: &System, field: FieldSel, w: Waves, o: RmsOpts) -> Result<(Rms, Option<Error>)> {
    if !o.polarization {
        return rms_parts(s, field, w, o, None);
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
    rms_parts(s, field, w, o, Some(&pa))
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
    whole(rms_parts(s, field, w, o, extra)?)
}

/// [`rms_amp`] の値と、波面だけ求められなかった理由（光線が OPD の参照球に届かない
/// [`lensbench_core::error::code::OPD_REFERENCE_MISSED`]。スポットは OPD によらないので値を返し、波面とストレール比は NaN）
fn rms_parts(
    s: &System,
    field: FieldSel,
    w: Waves,
    o: RmsOpts,
    extra: Option<&dyn PupilAmp>,
) -> Result<(Rms, Option<Error>)> {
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
    // OPD を求めた波長は Ok（瞳関数）、重み 0 の波長と OPD の決まらない波長は Err（スポット用の追跡だけ）
    type Traced = std::result::Result<std::sync::Arc<PupilFunction>, RayBuf>;
    let mut rs: Vec<(usize, Traced)> = Vec::with_capacity(ws.len());
    let mut missed: Option<Error> = None;
    for &wi in &ws {
        if ks.iter().any(|k| k.0 == wi) {
            match PupilFunction::trace_amp(s, field, Some(wi), grid, poly, extra) {
                Ok(p) => {
                    rs.push((wi, Ok(p)));
                    continue;
                }
                Err(e) if e.code() == lensbench_core::error::code::OPD_REFERENCE_MISSED => {
                    missed.get_or_insert(e);
                }
                Err(e) => return Err(e),
            }
        }
        let mut b = RayBuf::with_cols(Cols::XYZ | Cols::LMN);
        s.try_trace_into(field, px, py, Some(wi), None, &mut b)?;
        rs.push((wi, Err(b)));
    }
    let os: Vec<&PupilFunction> = rs
        .iter()
        .filter_map(|(_, r)| r.as_ref().ok().map(|p| &**p))
        .collect();
    // スポットの主光線は単色ならその波長、多色なら主波長（OPD の参照の主光線と同じ）
    let chief;
    let rc = match os.first() {
        Some(o) => &o.chief,
        None => {
            let wc = if poly { s.primary } else { ks[0].0 };
            chief = s.try_trace(field, &[0.0], &[0.0], Some(wc), None, false)?;
            &chief
        }
    };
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
    if missed.is_some() {
        let r = Rms {
            spot: sx.hypot(sy),
            spot_x: sx,
            spot_y: sy,
            ..Rms::NAN
        };
        return Ok((r, missed));
    }
    let kw: Vec<f64> = ks.iter().map(|x| x.1).collect();
    let vars = wfe_var(s, &os, &kw, o.reference)?;
    let (mut var, mut st) = (0.0, 0.0);
    for (&(_, k), &v) in ks.iter().zip(&vars) {
        var += k * v;
        st += k * (-(2.0 * std::f64::consts::PI).powi(2) * v).exp();
    }
    let r = Rms {
        spot: sx.hypot(sy),
        spot_x: sx,
        spot_y: sy,
        wfe: (var / wsum).sqrt(),
        strehl: st / wsum,
    };
    Ok((r, None))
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
    one: impl Fn(f64) -> Result<(Rms, Option<Error>)> + Sync + Send,
) -> RmsSweep {
    let mut warnings = Vec::new();
    // 点ごとに独立なので並列（警告は点の順）
    let rms = lensbench_core::par::map(x, |&v| one(v))
        .into_iter()
        .zip(x)
        .map(|(r, &v)| {
            let (r, e) = r.unwrap_or_else(|e| (Rms::NAN, Some(e)));
            if let Some(e) = e {
                warnings.push(format!("{}: {e}", label(v), e = e.warning_text()));
            }
            r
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
        |h| rms_point(&s, axis.sel(h), Waves::all_or(w), o),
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
            rms_point(&s, FieldSel::Norm(x, y), Waves::all_or(w), o)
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
            rms_point(
                &defocus_shared(s, z, fb.as_ref())?,
                field,
                Waves::all_or(w),
                o,
            )
        },
    )
}

/// RMS スポットが最小になる像面の位置（[`best_spot_focus`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BestFocus {
    /// 今の像面からのずらし（光の進む向きに正）
    pub shift: f64,
    /// 像面の手前の面から像面までの間隔（光の進む向きに正）
    pub distance: f64,
    /// 像面の手前の面の厚み（面の表と同じ向き。鏡が奇数枚なら光の進む向きと逆）
    pub thickness: f64,
    /// そこでの RMS スポット半径（視野のウェイトで平均した二乗平均の平方根）
    pub rms: f64,
}

/// 像面を平行に動かして、視野 fields（0 始まり）と波長 w（既定は全波長、波長のウェイトつき）の重心からの RMS スポット半径の
/// 二乗平均（視野のウェイトつき）を最小にする位置。平らな像面なら二乗平均はずらしの 2 次式なので 1 回で決まり、曲がった・
/// 傾いた像面は 2 次式の当てはめを繰り返す。光線の届かない視野は除く
pub fn best_spot_focus(s: &System, fields: &[usize], w: Waves, rings: usize) -> Result<BestFocus> {
    // ウェイトが全部 0 なら同じ重み
    let total: f64 = fields.iter().map(|&f| s.fields[f].w).sum();
    let at: Vec<(f64, FieldSel)> = (fields.iter())
        .map(|&f| {
            let w = if total > 0.0 { s.fields[f].w } else { 1.0 };
            (w, FieldSel::Index(f))
        })
        .collect();
    best_spot_focus_at(s, &at, w, rings)
}

/// 光の進む向きに測ったずらしを、像面の手前の面の厚みの変化に直す符号（鏡が奇数枚なら −1）
fn forward(s: &System) -> f64 {
    let mirrors = (s.surfaces[1..s.image()].iter())
        .filter(|d| !d.ignore && d.is_mirror())
        .count();
    if mirrors % 2 == 1 {
        -1.0
    } else {
        1.0
    }
}

/// [`best_spot_focus`] を、(ウェイト, 視野) の並びで
pub fn best_spot_focus_at(
    s: &System,
    fields: &[(f64, FieldSel)],
    w: Waves,
    rings: usize,
) -> Result<BestFocus> {
    if s.afocal {
        invalid!("best focus: the image space is afocal");
    }
    let w = w.one();
    let fb = FocusBase::new(s);
    let squares = |z: f64| -> Result<Vec<f64>> {
        let d = defocus_shared(s, z, fb.as_ref())?;
        let one = |&(_, f): &(f64, FieldSel)| match analysis::spot(&d, f, Waves::all_or(w), rings) {
            Ok(p) => Ok(p.rms_centroid * p.rms_centroid),
            Err(e) if crate::defs::field_vignetted(&e) => Ok(f64::NAN),
            Err(e) => Err(e),
        };
        fields.iter().map(one).collect()
    };
    let start = squares(0.0)?;
    let used: Vec<bool> = (start.iter().zip(fields))
        .map(|(v, &(weight, _))| v.is_finite() && weight > 0.0)
        .collect();
    let sum: f64 = (used.iter().zip(fields))
        .filter(|(u, _)| **u)
        .map(|(_, &(weight, _))| weight)
        .sum();
    if !(sum > 0.0) {
        invalid!("best focus: no rays reach the image");
    }
    let mean = |v: &[f64]| -> f64 {
        (v.iter().zip(fields).zip(&used))
            .filter(|(_, u)| **u)
            .map(|((v, &(weight, _)), _)| v * weight)
            .sum::<f64>()
            / sum
    };
    let j = s.image() - 1;
    let t = s.surfaces[j].t;
    let sign = forward(s);
    // z・step は光の進む向き
    let small = 1e-3 * t.abs().max(1.0);
    let (mut z, mut at) = (0.0, mean(&start));
    let mut settled = false;
    for _ in 0..FOCUS_ROUNDS {
        // 最小から遠いと、細かい刻みの曲がりは今の値の丸めに埋もれる: 見えるまで 1 mm まで刻みを広げる（45 m 先の最小まで
        // 見える）。それでも見えなければ、光束の開きが無い（平行光）
        let mut fit = None;
        for step in [small, 0.01, 0.1, 1.0] {
            if step < small {
                continue;
            }
            let (lo, hi) = (mean(&squares(z - step)?), mean(&squares(z + step)?));
            let bend = hi + lo - 2.0 * at;
            if bend > 1e-9 * at {
                fit = Some(0.5 * step * (hi - lo) / bend);
                break;
            }
        }
        let Some(back) = fit else {
            invalid!("best focus: the spot has no minimum along the axis (collimated light)");
        };
        let next = z - back;
        let there = mean(&squares(next)?);
        // 当てはめた最小が今より悪ければ、今の位置が答え（丸めの差か、曲がった像面の行き過ぎ）
        settled = !(there < at);
        if settled {
            break;
        }
        (z, at) = (next, there);
        settled = back.abs() <= 1e-3 * small;
        if settled {
            break;
        }
    }
    if !settled {
        invalid!("best focus: the position did not settle");
    }
    Ok(BestFocus {
        shift: z,
        distance: sign * t + z,
        thickness: t + sign * z,
        rms: at.sqrt(),
    })
}

/// [`best_spot_focus`] の当てはめの回数の上限
const FOCUS_ROUNDS: usize = 30;

/// RMS vs Wavelength: 波長 lams [µm] ごとの単色（主波長・視野の定義は系のまま。o.field_wave で実像高の視野を各波長で解く）
pub fn rms_vs_wavelength(s: &System, field: FieldSel, lams: &[f64], o: RmsOpts) -> RmsSweep {
    rms_sweep(
        lams,
        |l| format!("wavelength {l} µm"),
        |l| {
            let (d, w) = s.with_wavelength(l)?;
            let d2: std::borrow::Cow<'_, System> = field_at_wave(&d, w, o)?;
            rms_point(&d2, field, Waves::One(w), o)
        },
    )
}

/// 系の波長の最小から最大までの n 点 [µm]
pub fn wavelength_steps(s: &System, n: usize) -> Vec<f64> {
    let lo = s.wavelengths.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = s.wavelengths.iter().cloned().fold(0.0, f64::max);
    steps01(n).iter().map(|t| lo + (hi - lo) * t).collect()
}
