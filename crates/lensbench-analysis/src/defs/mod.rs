//! 同梱の解析の定義（設定・結果の型と計算）。CLI・serve・GUI はここから作る（[`crate::registry`]）。
//!
//! 結果の JSON の形は GUI・Python のクライアントが鍵で読む約束（変えるときは壊れる変更として docs/changes.md に書く）。

#[doc(hidden)]
pub mod aber;
#[doc(hidden)]
pub mod basic;
#[doc(hidden)]
pub mod beam;
#[doc(hidden)]
pub mod bokeh;
#[doc(hidden)]
pub mod centers;
#[doc(hidden)]
pub mod coat;
pub mod color;
pub mod correction;
#[doc(hidden)]
pub mod disp;
#[doc(hidden)]
pub mod energy;
#[doc(hidden)]
pub mod figs;
#[doc(hidden)]
pub mod figs_map;
#[doc(hidden)]
pub mod figs_pol;
#[doc(hidden)]
pub mod full_field;
#[doc(hidden)]
pub mod illum;
#[doc(hidden)]
pub mod image;
#[doc(hidden)]
pub mod iris;
mod mtf_pixel;
mod mtf_sweeps;
#[doc(hidden)]
pub mod mtfs;
#[doc(hidden)]
pub mod pol;
#[doc(hidden)]
pub mod pol_prt;
#[doc(hidden)]
pub mod presc;
#[doc(hidden)]
pub mod surf;
#[doc(hidden)]
pub mod system;

/// 解析の定義（`impl Analysis`）に図の記述（[`crate::Analysis::figure`]）と JSON の結果の読み方を足す。
/// f は `(&結果, &FigureCx) -> Option<Figure>`（[`figs`] の関数）
macro_rules! figure_fns {
    ($out:ty, $f:expr) => {
        fn figure(&self, o: &$out, fx: &crate::figure::FigureCx) -> Option<crate::figure::Figure> {
            let f: fn(&$out, &crate::figure::FigureCx) -> Option<crate::figure::Figure> = $f;
            f(o, fx)
        }
        fn has_figure(&self) -> bool {
            true
        }
        fn read_output(&self, v: &serde_json::Value) -> Option<$out> {
            crate::registry::read_json(v)
        }
    };
}
use figure_fns;

/// 同梱の解析の結果の型（同じプロセスの呼び手は [`crate::Typed::get`] で引く。JSON は同じ形）
pub use aber::{
    CurvWave, FanOut, FanRow, FieldCurvOut, GridOut, GridPoint, LatOut, LatWave, LongOut, LongWave,
    SeidelOut, SeidelRow, SeidelWaves, ShiftOut,
};
pub use basic::{
    BestFocusOut, GhostOut, GhostRow, RayCountsOut, SpotOut, SpotPoints, SpotRow, WavefrontOut,
    WavefrontRow, ZKind, ZernikeFieldOut, ZernikeOut, ZernikeRow, ZernikeTerm,
};
pub use beam::{FiberOut, GaussOut, GaussRow, Orientation as GaussOrientation};
pub use bokeh::{BokehDisc, BokehOut, BokehPlace, BokehRow};
pub use centers::{ApparentPoint, CenterRow, CentersOut};
pub use coat::{CoatCurveOut, CoatVs};
pub use color::{
    ColorFocusOut, ColorFocusRow, ColorPsfOut, ColorPsfRow, ColorWave, FocusWave, LightMethod,
    PointWave,
};
pub use correction::{BeforeAfter, CameraCorrectionOut, CorrectedColor, CorrectedMtf};
pub use disp::{DispOther, DispQty, DispSegment, DispersionOut};
pub use energy::{
    Center as EnergyCenterSel, EncircledOut, EnergyCurve, EnergyMethod, LineSpreadOut,
    LineSpreadRow, Shape as EnergyShapeSel,
};
pub use full_field::{FfAberration, FfDisplay, FieldShape as FullFieldShape, FullFieldOut};
pub use illum::{
    mean_transmission, ray_transmissions, FootprintOut, FootprintRow, RelIllumOut, VignettingOut,
};
pub use image::{
    OtfType, PhaseUnit, Plane as PsfPlane, PsfAxes, PsfOut, PsfPoint, PsfSampling,
    Reference as RmsReference, RmsMapOut, RmsOut, RmsRow, SurfaceMtfOut, SurfaceMtfRow,
    Vs as RmsVs,
};
pub use iris::{auto_mtf_freq, IrisColumn, IrisFocus, IrisQty, IrisTableOut};
pub use mtf_sweeps::{FieldRow, FocusRow, MtfFieldOut, MtfFocusOut, MtfMapGrid, MtfMapOut};
pub use mtfs::{GeoMtfOut, MtfDiffLimit, MtfOut};
pub use pol::{
    PolFrom, PolPhaseOut, PolPupilMapOut, PolUsed, TransFanOut, TransFanRow, TransField,
    TransmissionOut,
};
pub use pol_prt::{PolRayTraceOut, PrtSurface};
pub use presc::{
    ElemPower, Powers, PrescElement, PrescField, PrescFno, PrescGeneral, PrescGlobal, PrescSurface,
    PrescWave, PrescriptionOut, SurfPower, SurfaceDataOut,
};
pub use surf::{
    SagTableOut, SurfDir, SurfQty, SurfRemove, SurfSphere, SurfaceMapOut, SurfaceSectionOut,
};
pub use system::{CardinalOut, CardinalPair};

use lensbench_core::mem::Load;
use lensbench_core::{Error, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::registry::Analyses;

/// 同梱の解析を登録する
pub fn register(a: &mut Analyses) {
    a.add(basic::Spot);
    a.add(basic::Wavefront);
    a.add(basic::Zernike);
    a.add(basic::ZernikeField);
    a.add(full_field::FullField);
    a.add(basic::Ghost);
    a.add(mtfs::Mtf);
    a.add(mtf_sweeps::MtfFocus);
    a.add(mtf_sweeps::MtfField);
    a.add(mtf_sweeps::MtfMap);
    a.add(iris::IrisTable);
    a.add(mtfs::GeoMtf);
    a.add(mtfs::HuygensMtf);
    a.add(image::Rms);
    a.add(image::RmsMap);
    a.add(image::Psf);
    a.add(color::ColorPsf);
    a.add(color::ColorFocus);
    a.add(bokeh::Bokeh);
    a.add(correction::CameraCorrection);
    a.add(energy::Encircled);
    a.add(energy::LineSpread);
    a.add(image::SurfaceMtf);
    a.add(aber::RayFan);
    a.add(aber::OpdFan);
    a.add(aber::PupilFan);
    a.add(aber::FieldCurv);
    a.add(aber::Longitudinal);
    a.add(aber::LateralColor);
    a.add(aber::FocalShift);
    a.add(aber::GridDistortion);
    a.add(aber::SeidelCoef);
    a.add(illum::Footprint);
    a.add(illum::RelIllum);
    a.add(illum::Vignetting);
    a.add(beam::Gauss);
    a.add(beam::FiberCoupling);
    a.add(coat::CoatCurve);
    a.add(pol::PolPupilMap);
    a.add(pol::Transmission);
    a.add(pol::TransmissionFan);
    a.add(pol::PolPhase);
    a.add(pol_prt::PolRayTrace);
    a.add(disp::Dispersion);
    a.add(system::CardinalPoints);
    a.add(centers::CurvatureCenters);
    a.add(presc::Prescription);
    a.add(presc::SurfaceData);
    a.add(surf::SurfaceMap);
    a.add(surf::SurfaceSection);
    a.add(surf::SagTable);
}

/// 視野の番号（1 始まり、None で全視野）を 0 始まりの並びにする
pub fn fields(s: &System, field: Option<usize>) -> Result<Vec<usize>> {
    match field {
        None => Ok((0..s.fields.len()).collect()),
        Some(i) if i >= 1 && i <= s.fields.len() => Ok(vec![i - 1]),
        Some(i) => Err(Error::Invalid(format!(
            "no field {i} (1 to {})",
            s.fields.len()
        ))),
    }
}

/// 番号で選ぶ設定（視野・波長）で計算する数: 選んでいれば 1、省けば全部の n（メモリの見積もりに使う）
pub fn chosen_count(one: Option<usize>, n: usize) -> u64 {
    if one.is_some() {
        1
    } else {
        n as u64
    }
}

/// 視野全体がけられた誤り（像面に届く光線が無い・主光線が届かず瞳を決められない）か
pub fn field_vignetted(e: &Error) -> bool {
    use lensbench_core::error::code;
    matches!(e.code(), code::ALL_VIGNETTED | code::PUPIL_VIGNETTED)
}

/// その視野だけ結果を出せない誤り（[`field_vignetted`]、または主光線が像面に・光線が参照球に届かず OPD が決まらない）か。
/// 後の 2 つは光が像面に届いていることがあるので、けられとして暗く数えてはいけない
pub(crate) fn field_skipped(e: &Error) -> bool {
    use lensbench_core::error::code;
    field_vignetted(e)
        || matches!(
            e.code(),
            code::CHIEF_RAY_MISSED | code::OPD_REFERENCE_MISSED
        )
}

/// 視野 i の結果 r を [`skip_vignetted`] の行にする。出せない誤り（[`field_skipped`]）は行として残し、それ以外の誤りは
/// 誤りとして返す。視野の繰り返しの中で `?` を付けるか [`lensbench_core::par::try_map`] の中で使うと、誤りが出た
/// 時点でほかの視野の計算をやめる（[`skip_vignetted`] はどのみち最初のその誤りを返すので、待っても結果は同じ）
pub(super) fn keep_vignetted<T>(i: usize, r: Result<T>) -> Result<(usize, Result<T>)> {
    match r {
        Err(e) if !field_skipped(&e) => Err(e),
        r => Ok((i, r)),
    }
}

/// 視野ごとの結果を集める。結果を出せない視野（[`field_skipped`]）は飛ばして注意「field N: …」を `warn` に足し、
/// ほかの視野の結果を返す（spot が全部けられた視野を空にするのと同じく、1 つの視野で解析全体を止めない）。
/// どの視野も残らないときは、最初の視野の誤り（文の頭に「field N: 」、符号はそのまま）。ほかの誤りはそのまま誤り
pub(super) fn skip_vignetted<T>(
    rows: Vec<(usize, Result<T>)>,
    warn: &mut Vec<String>,
) -> Result<Vec<T>> {
    let (mut out, mut first) = (Vec::new(), None);
    for (i, r) in rows {
        match r {
            Ok(x) => out.push(x),
            Err(e) if field_skipped(&e) => {
                warn.push(format!("field {}: {e}", i + 1, e = e.warning_text()));
                first.get_or_insert_with(|| e.map_message(|e| format!("field {}: {e}", i + 1)));
            }
            Err(e) => return Err(e),
        }
    }
    match first {
        Some(e) if out.is_empty() => Err(e),
        _ => Ok(out),
    }
}

/// 視野 i（0 始まり）の注意 notes に頭「field N: 」を付ける
fn field_notes(i: usize, notes: impl IntoIterator<Item = String>) -> impl Iterator<Item = String> {
    (notes.into_iter()).map(move |e| format!("field {}: {e}", i + 1))
}

/// 自動で選んだ瞳の標本が重いときの注意（1 行）。auto は標本を自動で選んだか、used は（視野の番号 0 始まり、選んだ数）、
/// limit はこれ以上を重いとみなす数、param は小さくするときの設定の名前（pupil・n）
#[doc(hidden)]
pub fn heavy_note(
    auto: bool,
    used: &[(usize, usize)],
    limit: usize,
    param: &str,
) -> Option<String> {
    if !auto {
        return None;
    }
    // 最大の視野（同じなら番号の小さい方）
    let &(f, n) = used.iter().rev().max_by_key(|x| x.1)?;
    (n >= limit).then(|| {
        format!(
            "the automatic pupil sampling is large (up to {n} at field {f1}, chosen from the wavefront slope) and takes long; setting a smaller {param} is faster but undersamples the wavefront phase",
            f1 = f + 1
        )
    })
}

/// 進み具合の数え（[`lensbench_core::par::with_steps`]）の全体: 視野の数 × 波長の数（単色なら 1）
fn steps_total(s: &System, nfields: usize, w: Option<usize>) -> usize {
    nfields * w.map_or(s.wavelengths.len(), |_| 1)
}

/// 設定 polarization の膜・偏光の振幅（系の入射偏光 `input_pol`、系の膜。[`crate::pupil_amp::PolAmp`]）。off なら None
fn pol_amp(
    s: &System,
    i: usize,
    w: Option<usize>,
    on: bool,
) -> Result<Option<crate::pupil_amp::PolAmp>> {
    pol_amp_at(s, lensbench_core::FieldSel::Index(i), w, on)
}

/// [`pol_amp`] を視野の選び方 f で（掃引の点など）
fn pol_amp_at(
    s: &System,
    f: lensbench_core::FieldSel,
    w: Option<usize>,
    on: bool,
) -> Result<Option<crate::pupil_amp::PolAmp>> {
    if !on {
        return Ok(None);
    }
    let co = lensbench_core::coating::Coatings::for_system(s)?;
    let ws: Vec<usize> = w.map_or_else(|| (0..s.wavelengths.len()).collect(), |w| vec![w]);
    crate::pupil_amp::PolAmp::new(
        s,
        f,
        &ws,
        &co,
        crate::pupil_amp::POL_GRID,
        s.input_pol.jones(),
    )
    .map(Some)
}

/// 膜を使う解析（polarization・ghost など）の結果の注意に足す、系の膜の注意（同じ名前の膜のどれを使ったかなど、
/// [`lensbench_core::coating::Coatings::notes`]）。on でなければ空
fn coat_notes(s: &System, on: bool) -> Result<Vec<String>> {
    if !on {
        return Ok(Vec::new());
    }
    Ok(lensbench_core::coating::Coatings::for_system(s)?.notes)
}

/// 波長の番号（1 始まり、None で多色）を 0 始まりにする
pub fn wave(s: &System, w: Option<usize>) -> Result<Option<usize>> {
    lensbench_core::waves::index_opt(w, s.wavelengths.len())
}

/// 視野・波長の数（[`chosen_count`]）
fn counts(cx: &crate::registry::Cx<'_>, f: Option<usize>, w: Option<usize>) -> (u64, u64) {
    let s = cx.system;
    (
        chosen_count(f, s.fields.len()),
        chosen_count(w, s.wavelengths.len()),
    )
}

/// 波面の OPD・Zernike の当てはめの瞳の格子（一辺 n）の 1 点が使うバイト数（n を変えて測った 113〜143）
const WAVE_POINT: u64 = 145;

/// 光線の密度の像（色つきの点像・ボケ）で持つ光線 1 本（位置と重み。本数を変えて測った 67）
const SPOT_POINT: u64 = 70;

/// MTF の掃引の 1 点の見積もり: 瞳の格子（回折 MTF の求積の点数 n・Huygens の一辺 pupil）と Huygens の像の格子
fn mtf_loads(n: Option<usize>, pupil: Option<usize>, image: usize) -> Vec<Load> {
    let n = n.unwrap_or(0);
    let np = pupil.unwrap_or(0);
    vec![
        Load::of(
            "MTF pupil sampling",
            &[n],
            crate::analysis::mtf::wave_bytes(n, false),
        ),
        Load::of(
            "Huygens PSF pupil grid",
            &[np, np],
            crate::huygens::huygens_bytes(np, 0),
        ),
        Load::of(
            "Huygens PSF image grid",
            &[image, image],
            crate::huygens::huygens_bytes(0, image),
        ),
    ]
}

/// スポット図・PSF の位置の単位: mm、アフォーカル像空間では角度の単位（前は mm を "lens" と書いた）
fn spot_unit(s: &System) -> String {
    s.image_unit().to_string()
}

/// 視野の値の単位（角度は deg、高さはレンズの単位、条件で定める視野は空）
fn field_unit(s: &System) -> String {
    match s.field_type {
        lensbench_core::system::FieldType::Angle => "deg".into(),
        lensbench_core::system::FieldType::ObjH => "mm".into(),
        lensbench_core::system::FieldType::Solve(_) => String::new(),
        _ => s.image_unit().to_string(),
    }
}

/// 視野の格子（MTF Map・RMS Field Map）の全幅 (x, y)。省けば x・y とも最大の視野の半径 × k
fn map_widths(s: &System, wx: Option<f64>, wy: Option<f64>, k: f64) -> Result<(f64, f64)> {
    let r = s.fields.iter().map(|f| f.x.hypot(f.y)).fold(0.0, f64::max);
    let wx = wx.unwrap_or(k * r);
    let wy = wy.unwrap_or(wx);
    for w in [wx, wy] {
        if !(w >= 0.0) || !w.is_finite() {
            return Err(Error::Invalid(format!(
                "the field width must be 0 or more ({w})"
            )));
        }
    }
    Ok((wx, wy))
}

/// 視野の格子の点（[`crate::sweep::field_grid`]、列の数 cols）の x（列）・y（行）の視野の値
fn map_axes(s: &System, pts: &[(f64, f64)], cols: usize) -> (Vec<f64>, Vec<f64>) {
    let (fx, fy) = s.field_norm_values();
    let xs = pts.iter().take(cols).map(|p| p.0 * fx).collect();
    let ys = pts.iter().step_by(cols).map(|p| p.1 * fy).collect();
    (xs, ys)
}

/// 周波数の単位（cycles/mm、アフォーカル像空間では cycles/角度の単位）
pub(super) fn freq_unit(s: &System) -> String {
    format!("cycles/{}", s.image_unit())
}

/// 0 から top までを steps 等分した周波数
fn auto_freqs(top: f64, steps: usize) -> Result<Vec<f64>> {
    if !(top.is_finite() && top > 0.0) {
        return Err(Error::Invalid(format!("max_freq must be positive ({top})")));
    }
    if steps == 0 {
        return Err(Error::Invalid("freq_steps must be 1 or more".into()));
    }
    Ok((0..=steps).map(|k| top * k as f64 / steps as f64).collect())
}

/// 周波数の選び方（与えた並び、または 0 から上限までの等分。上限の既定は子午・球欠の向き axes の遮断周波数の
/// 小さい方の 0.95 倍）
fn freqs_for(
    s: &System,
    field: usize,
    w: Option<usize>,
    freqs: &Option<Vec<f64>>,
    max_freq: Option<f64>,
    freq_steps: usize,
    axes: MtfDirs,
) -> Result<Vec<f64>> {
    if let Some(f) = freqs {
        if max_freq.is_some() {
            return Err(Error::Invalid(
                "freqs and max_freq can't be used together".into(),
            ));
        }
        return Ok(f.clone());
    }
    let top = match max_freq {
        Some(x) => x,
        None => {
            let f = lensbench_core::FieldSel::Index(field);
            let w = w.unwrap_or(s.primary);
            0.95 * crate::analysis::mtf_cutoff_axes(s, f, w, axes.core())?.min()
        }
    };
    auto_freqs(top, freq_steps)
}

/// MTF の子午・球欠の向き（core の [`crate::analysis::MtfAxes`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MtfDirs {
    /// 子午は視野の向き（物理的な子午面）、球欠はそれに直交
    #[default]
    Field,
    /// 子午は瞳の y、球欠は x の向き（OpticStudio の FFT MTF と同じ）
    Pupil,
}

impl MtfDirs {
    pub(super) fn core(self) -> crate::analysis::MtfAxes {
        match self {
            MtfDirs::Field => crate::analysis::MtfAxes::Field,
            MtfDirs::Pupil => crate::analysis::MtfAxes::Pupil,
        }
    }
}

/// 視野を振る向き
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    /// y の向き
    #[default]
    Y,
    /// x の向き
    X,
    /// −y の向き（OpticStudio の Minus Y）
    #[serde(rename = "-y")]
    MinusY,
    /// −x の向き
    #[serde(rename = "-x")]
    MinusX,
}

impl Axis {
    /// y か −y の向き
    fn is_y(self) -> bool {
        matches!(self, Axis::Y | Axis::MinusY)
    }
    fn core(self) -> crate::sweep::FieldAxis {
        match self {
            Axis::X => crate::sweep::FieldAxis::X,
            Axis::Y => crate::sweep::FieldAxis::Y,
            Axis::MinusX => crate::sweep::FieldAxis::MinusX,
            Axis::MinusY => crate::sweep::FieldAxis::MinusY,
        }
    }
}

/// 回折 MTF の 1 視野（mtf・geo-mtf・huygens-mtf の共通の形）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MtfRow {
    /// Field number (from 1)
    pub field: usize,
    #[serde(deserialize_with = "crate::nan::v")]
    pub freqs: Vec<f64>,
    /// 子午
    #[serde(deserialize_with = "crate::nan::v")]
    pub tangential: Vec<f64>,
    /// 球欠
    #[serde(deserialize_with = "crate::nan::v")]
    pub sagittal: Vec<f64>,
    /// 回折限界の遮断周波数 [cycles/mm]（計算した波長。多色は主波長）
    pub cutoff: Cutoff,
    /// 波長ごと（mtf の each_wave）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waves: Option<Vec<WaveMtf>>,
    /// 使った瞳の標本の数（自動なら選んだ値）: mtf は求積の点数の目安 n（波長の最大）、huygens-mtf は瞳の格子の一辺
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pupil: Option<usize>,
}

/// 子午・球欠の遮断周波数
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
pub struct Cutoff {
    #[serde(deserialize_with = "crate::nan::f")]
    pub tangential: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub sagittal: f64,
}

/// 1 波長の MTF
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WaveMtf {
    /// 波長の番号（1 始まり）
    pub wave: usize,
    #[serde(deserialize_with = "crate::nan::v")]
    pub tangential: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub sagittal: Vec<f64>,
}

impl MtfRow {
    fn of(field: usize, m: crate::analysis::Mtf) -> MtfRow {
        MtfRow {
            field: field + 1,
            freqs: m.freqs,
            tangential: m.tan,
            sagittal: m.sag,
            cutoff: Cutoff {
                tangential: m.cutoff.tan,
                sagittal: m.cutoff.sag,
            },
            waves: None,
            pupil: m.pupil,
        }
    }
}
