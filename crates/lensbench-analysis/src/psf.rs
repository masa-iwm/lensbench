//! 回折 PSF（OpticStudio の FFT PSF 相当）と幾何 MTF（Geometric MTF 相当）。
//!
//! PSF は回折 MTF（[`crate::analysis::mtf`]）と同じ瞳関数 P = A exp(2πi W)（W は主波長の主光線を基準にした
//! OPD [波]、A はけられで 0）から、像の格子の点で直接フーリエ変換して求める（行列の DFT。FFT と同じ値を
//! 任意の間隔で出せる）。瞳から像への写像は MTF と同じく対角だけを使う。像の面は [`PsfPlane`] で選ぶ:
//! - 既定の [`PsfPlane::Image`] は像面の上（像面の局所座標の x・y、センサーの面）。位相の傾きは像面の局所座標の
//!   方向余弦の傾き ∂L/∂px・∂M/∂py で、回折 MTF の周波数と同じ面（PSF をフーリエ変換すると回折 MTF になる）。
//! - [`PsfPlane::ChiefPerp`] は主光線に垂直な面（OpticStudio の FFT PSF と同じ。照合用）で、主波長の主光線の
//!   向き k に垂直な単位ベクトル e1（x 寄り）・e2（y 寄り）に沿う。傾きは光線の向きの傾き ∂d/∂px・∂d/∂py を
//!   e1・e2 に射影したもの（斜めの視野では像面上より 1/cos だけ細かい。OS の FFT PSF と照合して確かめた）。
//!
//! 幾何 MTF は像面に届いた光線の位置の分布の特性関数 |Σ w exp(2πi ν x)| / Σ w（瞳の重なり求積と同じ
//! Gauss-Legendre の求積で光線を選ぶ）。球欠は x、子午は y の周波数。

use crate::analysis::{lens_quad, mtf_cutoff_axes, pupil_jacobian, LensGl, MtfAxes};
use crate::analysis::{psf_interp, psf_opd, PupilInterp};
use lensbench_core::coating::C64;
use lensbench_core::error::Result;
use lensbench_core::grid::Grid2;
use lensbench_core::invalid;
use lensbench_core::par::{map_or_cancel, scoped};
pub use lensbench_core::pupil::{cell_frac, cell_frac_mapped};
use lensbench_core::pupil::{PupilAmp, PupilFunction, PupilGrid, PupilSamples, WaveAmp};
use lensbench_core::system::{FieldSel, System};
use lensbench_core::{TanSag, Waves};

/// 回折 PSF
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Psf {
    /// 強度（行優先、行 = y）。収差のない同じ瞳（けられ込み）の多色 PSF の中心の値を 1 とする（ピークはストレール比）。
    /// 格子の座標 [レンズ単位]（中心 = 主波長の主光線の像点、[`Self::axes`] の向きに沿う）は `i.x()[m] = (m − M/2)·pixel.0`。
    /// アフォーカル像空間では向きの角度 [System::afocal_unit]（atan(l/n)・atan(m/n) の主光線との差、center・pixel も同じ）
    pub i: Grid2,
    /// 格子の面（像面の上か、主光線に垂直な面か）
    pub plane: PsfPlane,
    /// 主波長の主光線の像点（像面の局所座標）
    pub center: (f64, f64),
    pub pixel: (f64, f64),
    /// 格子の x・y の向き（像面の局所座標の単位ベクトル）。[`PsfPlane::Image`] なら像面の x̂・ŷ。
    /// [`PsfPlane::ChiefPerp`] なら主波長の主光線に垂直な e1・e2 で、像面上の点は v = x e1 + y e2 を主光線の向き
    /// k = e1 × e2 に沿って像面へ移した v − k v_z / k_z（アフォーカル像空間では使わない）
    pub axes: [[f64; 3]; 2],
    /// 格子の最大値（ストレール比の目安）
    pub peak: f64,
    /// 使った瞳の格子の一辺（自動ならその値）
    pub pupil: usize,
    /// 瞳の隣り合う標本の位相差の最大 [rad]（使う波長のうち最大）。π を超えると像が折り返して重なり、値は格子で
    /// 変わる（[`PHASE_STEP_WARN`] を超えたら warnings に入れる）
    pub phase_step: f64,
    /// 像の格子に入った光量の割合（全光量に対する、重みつきの波長の平均）。小さければ格子が PSF を覆えていない
    pub enclosed: f64,
    /// 標本不足・格子の外の光量の注意（空なら問題なし）
    pub warnings: Vec<String>,
    /// Huygens PSF の和を計算した装置（`cpu` か `gpu: アダプタの名前`）。FFT PSF は None
    pub device: Option<String>,
}

/// FFT PSF の 1 視野が使うメモリの見積もり [バイト]（瞳の格子 np、像の格子 ni）。波長は順に求めるので 1 波長分。
/// 瞳の標本あたり [`PSF_BYTES_PER_SAMPLE`]（瞳関数・OPD・FFT の複素数の配列と作業の写し。C0 で np = 2048 が 0.76 GB、
/// 4096 が 2.8 GB を測った）と、像の格子の和と 1 波長分
pub(crate) fn psf_bytes(np: usize, ni: usize) -> u64 {
    use lensbench_core::mem::{area, size};
    PSF_BYTES_PER_SAMPLE
        .saturating_mul(area(np, np))
        .saturating_add((2 * size::F64).saturating_mul(area(ni, ni)))
}

/// 視野ごとに並列に求めるときの 1 視野の見積もり [バイト]: 瞳の格子 pupil（None は自動。上限 [`PSF_PUPIL_CAP`] か
/// 予算に収まる大きさの小さい方とみなす）・像の格子 image の [`psf_bytes`]
pub(crate) fn field_bytes(pupil: Option<usize>, image: usize) -> u64 {
    let np = pupil.unwrap_or_else(|| {
        lensbench_core::mem::largest(64, PSF_PUPIL_CAP, |n| psf_bytes(n, image)).unwrap_or(64)
    });
    psf_bytes(np, image)
}

/// [`psf_bytes`] の瞳の標本あたりのバイト数（実測から）
const PSF_BYTES_PER_SAMPLE: u64 = 168;

/// 瞳の隣り合う標本の位相差の注意のしきい値 [rad]
pub const PHASE_STEP_WARN: f64 = std::f64::consts::FRAC_PI_2;
/// 像の格子に入った光量の割合の注意のしきい値
pub const ENCLOSED_WARN: f64 = 0.95;

/// 瞳の格子の一辺の自動の値: 隣り合う標本の位相差が [`PHASE_STEP_WARN`] 以下になるよう OPD の傾きの最大 g
/// [波 / 半径] から n ≥ 8g（標本の間隔 2/n で位相差 2π·g·2/n ≤ π/2）。64〜cap。加えて像の格子の幅が瞳の標本の
/// 周期を超えない大きさ（need）以上
#[doc(hidden)]
pub fn auto_pupil(
    s: &System,
    field: FieldSel,
    ws: &[usize],
    need: usize,
    cap: usize,
    bytes: &dyn Fn(usize) -> u64,
) -> Result<usize> {
    auto_pupil_slope(s, field, ws, need, cap, bytes, None)
}

/// [`auto_pupil`] で、OPD の傾きの最大（[`crate::analysis::opd_slope_max`] の ws の最大）を求めてあれば slope に
fn auto_pupil_slope(
    s: &System,
    field: FieldSel,
    ws: &[usize],
    need: usize,
    cap: usize,
    bytes: &dyn Fn(usize) -> u64,
    slope: Option<f64>,
) -> Result<usize> {
    // 像の格子が求める瞳の格子は上限を超えてもよい（与えた像の格子を重ねずに求める）が、メモリの予算
    // （[`lensbench_core::mem`]）を超えるなら配列を取る前に誤りにする
    lensbench_core::mem::need(bytes(need), &format!("PSF pupil grid {need}"))?;
    // 傾きから決める大きさは cap と予算に収まる大きさまで（予算に当たって cap より小さくなったら、位相差の注意が出る）
    let cap = lensbench_core::mem::largest(need.max(64), cap.max(need), bytes).unwrap_or(need);
    let g = match slope {
        Some(g) => g,
        None => {
            let mut g: f64 = 0.0;
            for &wi in ws {
                g = g.max(crate::analysis::opd_slope_max(s, field, wi)?);
            }
            g
        }
    };
    let n = if g.is_finite() {
        ((8.0 * g).ceil() as usize).next_multiple_of(16)
    } else {
        cap
    };
    Ok(n.max(need).clamp(64.min(cap), cap))
}

/// 瞳の格子 (ix, iy) の OPD [波]（使えない標本は NaN）から、隣り合う標本の位相差の最大 [rad]
#[doc(hidden)]
pub fn phase_step(np: usize, w: &[(usize, usize, f64)]) -> f64 {
    let mut g = vec![f64::NAN; np * np];
    for &(ix, iy, v) in w {
        g[iy * np + ix] = v;
    }
    phase_step_grid(np, &g)
}

/// [`phase_step`] の、OPD [波] の格子 g（行優先 [iy][ix]、使えない標本は NaN）から
fn phase_step_grid(np: usize, g: &[f64]) -> f64 {
    // 行ごとの最大の最大（有限の値の max なので順によらず同じ。大きい格子は行を並列に）
    let row = |iy: &usize| -> f64 {
        let iy = *iy;
        let mut m: f64 = 0.0;
        for ix in 0..np {
            let v = g[iy * np + ix];
            if !v.is_finite() {
                continue;
            }
            if ix + 1 < np && g[iy * np + ix + 1].is_finite() {
                m = m.max((g[iy * np + ix + 1] - v).abs());
            }
            if iy + 1 < np && g[(iy + 1) * np + ix].is_finite() {
                m = m.max((g[(iy + 1) * np + ix] - v).abs());
            }
        }
        m
    };
    let iys: Vec<usize> = (0..np).collect();
    let rows: Vec<f64> = if np * np >= 1 << 16 {
        lensbench_core::par::map(&iys, row)
    } else {
        iys.iter().map(row).collect()
    };
    let m = rows.into_iter().fold(0.0, f64::max);
    2.0 * std::f64::consts::PI * m
}

/// Huygens PSF の注意の文の頭
pub(crate) const HUYGENS_PSF: &str = "Huygens PSF";

/// 標本不足・格子の外の光量の注意の文
#[doc(hidden)]
pub fn sampling_warnings(what: &str, np: usize, step: f64, enclosed: f64) -> Vec<String> {
    let mut w = Vec::new();
    if step > PHASE_STEP_WARN {
        w.push(format!(
            "{what}: the phase changes by up to {step:.2} rad between neighboring pupil samples (pupil grid {np}); above π/2 the value depends on the pupil grid (increase the pupil grid)"
        ));
    }
    if enclosed < ENCLOSED_WARN {
        w.push(format!(
            "{what}: the image grid holds {:.1} % of the light; the grid does not cover the PSF (increase the image grid or spacing)",
            enclosed * 100.0
        ));
    }
    w
}

/// PSF p の warnings のうち、標本不足・格子の外の光量の注意（[`sampling_warnings`]）
pub(crate) fn sampling_notes(p: &Psf) -> Vec<String> {
    let what = match p.device {
        Some(_) => HUYGENS_PSF,
        None => "PSF",
    };
    sampling_warnings(what, p.pupil, p.phase_step, p.enclosed)
}

/// PSF から求めた値（Huygens MTF）に添える、元の PSF の格子の様子
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PsfCheck {
    /// 瞳の格子の一辺（[`Psf::pupil`]）
    pub pupil: usize,
    /// 瞳の隣り合う標本の位相差の最大 [rad]（[`Psf::phase_step`]）
    pub phase_step: f64,
    /// 像の格子に入った光量の割合（[`Psf::enclosed`]）
    pub enclosed: f64,
    /// 標本不足・格子の外の光量のほかの注意（GPU が使えなかった、など）
    pub notes: Vec<String>,
}

impl PsfCheck {
    pub(crate) fn of(p: &Psf) -> PsfCheck {
        let same = sampling_notes(p);
        PsfCheck {
            pupil: p.pupil,
            phase_step: p.phase_step,
            enclosed: p.enclosed,
            notes: (p.warnings.iter())
                .filter(|w| !same.contains(w))
                .cloned()
                .collect(),
        }
    }

    /// 元の PSF の注意（[`Psf::warnings`] と同じ）
    pub fn warnings(&self) -> Vec<String> {
        let mut w = sampling_warnings(HUYGENS_PSF, self.pupil, self.phase_step, self.enclosed);
        w.extend(self.notes.iter().cloned());
        w
    }

    /// 掃引の点（名前, 様子）の注意を、点ごとに並べずに種類ごとに 1 行に（いちばん悪い点の値で）。total は掃引の点の数
    pub(crate) fn sweep_warnings(points: &[(String, PsfCheck)], total: usize) -> Vec<String> {
        let mut out = Vec::new();
        let coarse = || points.iter().filter(|p| p.1.phase_step > PHASE_STEP_WARN);
        if let Some((what, c)) = coarse().max_by(|a, b| a.1.phase_step.total_cmp(&b.1.phase_step)) {
            out.push(format!(
                "Huygens PSF: at {n} of the {total} points the phase changes by more than π/2 between neighboring pupil samples (up to {step:.2} rad at {what}, pupil grid {np}); the value there depends on the pupil grid (increase the pupil grid)",
                n = coarse().count(),
                step = c.phase_step,
                np = c.pupil
            ));
        }
        let cut = || points.iter().filter(|p| p.1.enclosed < ENCLOSED_WARN);
        if let Some((what, c)) = cut().min_by(|a, b| a.1.enclosed.total_cmp(&b.1.enclosed)) {
            out.push(format!(
                "Huygens PSF: at {n} of the {total} points the image grid does not cover the PSF; it holds the least light, {held:.1} %, at {what} (increase the image grid or spacing)",
                n = cut().count(),
                held = c.enclosed * 100.0
            ));
        }
        for n in points.iter().flat_map(|p| &p.1.notes) {
            if !out.contains(n) {
                out.push(n.clone());
            }
        }
        out
    }
}

/// PSF を求める面
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PsfPlane {
    /// 像面の上（像面の局所座標の x・y）。センサーの面で、回折 MTF・Huygens PSF と同じ面
    #[default]
    Image,
    /// 主波長の主光線に垂直な面（OpticStudio の FFT PSF と同じ。照合用）。斜めの視野では像面の上より
    /// 1/cos だけ細かい（子午）
    ChiefPerp,
}

/// PSF の設定
#[derive(Debug, Clone, Copy)]
pub struct PsfOpts {
    /// 瞳の格子の一辺（直径を n 区間に分けた各区間の中心で標本化）。None で自動（隣り合う標本の位相差が π/2 以下に
    /// なる大きさ、64〜2048。超えたら格子を増やして求め直す）
    pub pupil: Option<usize>,
    /// 像の格子の一辺
    pub image: usize,
    /// 像の格子の間隔 [レンズ単位]（None で 1 / (2 × 遮断周波数)、x・y 別、使う波長のうち最も短い波長で、
    /// plane の面の上の値。単色の ChiefPerp なら OpticStudio の FFT PSF で像の格子 = 瞳の格子 × 2 のときと同じ）。
    /// 像の格子の幅は瞳の標本の周期を超えられない（間隔が既定なら image ≤ 2 pupil）
    pub pixel: Option<f64>,
    /// 像の面（既定は像面の上）
    pub plane: PsfPlane,
}

impl Default for PsfOpts {
    fn default() -> Self {
        PsfOpts {
            pupil: None,
            image: 128,
            pixel: None,
            plane: PsfPlane::Image,
        }
    }
}

/// 主光線（向き k）に垂直な面の単位ベクトル e1（x 寄り）・e2（y 寄り）
#[doc(hidden)]
pub fn perp_basis(k: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |a: [f64; 3]| {
        let n = dot(a, a).sqrt();
        [a[0] / n, a[1] / n, a[2] / n]
    };
    // e2 = ŷ から k の成分を除いたもの、e1 = e2 × k（k = ẑ なら x̂・ŷ）
    let e2 = unit([-k[1] * k[0], 1.0 - k[1] * k[1], -k[1] * k[2]]);
    let e1 = [
        e2[1] * k[2] - e2[2] * k[1],
        e2[2] * k[0] - e2[0] * k[2],
        e2[0] * k[1] - e2[1] * k[0],
    ];
    (e1, e2)
}

/// 面 plane の上の、瞳の座標から位相の傾きへの行列 ∂(x の傾き, y の傾き)/∂(px, py)。[`PsfPlane::Image`] は像面の
/// 局所座標の方向余弦の傾き J = n′·∂(L, M)/∂(px, py) そのもの（回折 MTF と同じ）、[`PsfPlane::ChiefPerp`] は
/// [`perp_jacobian`]。アフォーカル像空間では J がすでに角度の座標（atan(l/n)・atan(m/n)）の値なので、どちらも J
#[doc(hidden)]
pub fn plane_jacobian(
    s: &System,
    jm: [[f64; 2]; 2],
    k: [f64; 3],
    plane: PsfPlane,
) -> [[f64; 2]; 2] {
    match plane {
        PsfPlane::ChiefPerp if !s.afocal => perp_jacobian(jm, k),
        _ => jm,
    }
}

/// 主光線に垂直な面での [`plane_jacobian`] の行列式の大きさ（瞳の座標の面積あたりの、光線の向きの広がり）
#[doc(hidden)]
pub fn perp_area(s: &System, jm: [[f64; 2]; 2], k: [f64; 3]) -> f64 {
    let [[a, b], [c, d]] = plane_jacobian(s, jm, k, PsfPlane::ChiefPerp);
    (a * d - b * c).abs()
}

/// [`plane_jacobian`] の行列の x・y の傾き: 各行の長さに対角の符号をつけた値（行列が対角なら対角そのもの。非対角の
/// 項があるときは [`image_shear`] の写した瞳の格子での傾き）
#[doc(hidden)]
pub fn plane_slopes(j: [[f64; 2]; 2]) -> (f64, f64) {
    (
        j[0][0].signum() * j[0][0].hypot(j[0][1]),
        j[1][1].signum() * j[1][0].hypot(j[1][1]),
    )
}

/// FFT PSF の瞳の写像。像の点 (x, y) の位相は x ΔL + y ΔM = (x, y)·J p で（J は [`plane_jacobian`]）、J に非対角の項
/// （x・y の両方に角度のある視野や、像面を軸のまわりに回した系で出る）があると x と y の変換に分かれない。瞳の格子の点 c（区間の中心、[−1, 1]²）を
/// p = Q c、Q = J⁻¹ diag(ga, gb)（ga・gb は [`plane_slopes`] の値）で追うと J Q = diag(ga, gb) なので位相は
/// x ga c_x + y gb c_y に分かれ、行列の DFT がそのまま使える。単位円は c の上で [−1, 1]² に内接する楕円になる。
/// J が対角（非対角が対角の [`lensbench_core::tol::JACOBIAN_REL`] 以下）なら None（写さない）
#[doc(hidden)]
pub fn image_shear(jm: [[f64; 2]; 2]) -> Option<[[f64; 2]; 2]> {
    let [[a, b], [c, d]] = jm;
    let r = lensbench_core::tol::JACOBIAN_REL;
    if b.abs() <= r * a.abs() && c.abs() <= r * d.abs() {
        return None;
    }
    let det = a * d - b * c;
    let (ga, gb) = (a.signum() * a.hypot(b), d.signum() * c.hypot(d));
    Some([[d * ga / det, -b * gb / det], [-c * ga / det, a * gb / det]])
}

/// 主光線（向き k）に垂直な面の [`perp_basis`] の e1・e2 での、光線の向きの傾き ∂(d·e1, d·e2)/∂(px, py)。
/// J = ∂(L, M)/∂(px, py) から ∂N = −(L ∂L + M ∂M)/N（主光線で）
#[doc(hidden)]
pub fn perp_jacobian(jm: [[f64; 2]; 2], k: [f64; 3]) -> [[f64; 2]; 2] {
    let (e1, e2) = perp_basis(k);
    let at = |e: [f64; 3], c: usize| {
        let (dl, dm) = (jm[0][c], jm[1][c]);
        dl * e[0] + dm * e[1] - (k[0] * dl + k[1] * dm) / k[2] * e[2]
    };
    [[at(e1, 0), at(e1, 1)], [at(e2, 0), at(e2, 1)]]
}

/// 回折 PSF。w None なら全波長を重みで足した多色（各波長の全強度を重みに比例させる）。瞳の振幅は系の
/// アポダイゼーション（[`System::apodization`]）
pub fn psf(s: &System, field: FieldSel, w: Waves, o: PsfOpts) -> Result<Psf> {
    psf_with(s, field, w, o, None)
}

/// [`psf`] に、膜・偏光の振幅 extra（[`PupilAmp`]、OpticStudio の「Use Polarization」に当たる選択肢）を足す。多色では
/// 各波長の全強度を、重み × 透過した光量の割合に比例させる（[`lensbench_core::pupil::wave_weight`]）
pub fn psf_with(
    s: &System,
    field: FieldSel,
    w: Waves,
    o: PsfOpts,
    extra: Option<&dyn PupilAmp>,
) -> Result<Psf> {
    psf_slope(s, field, w, o, extra, None)
}

/// イメージシミュレーションの 1 波長 w の PSF（像面の上）。image が None なら像の格子を PSF の広がりから決める
/// （[`image_for_slope`]）。瞳の格子が自動で、上限 [`PSF_PUPIL_CAP`] でも隣り合う標本の位相差が π/2 を超える（自動の格子が
/// 上限を超える）なら、PSF を求めずに None（そこは幾何 PSF にする）
pub(crate) fn psf_for_image(
    s: &System,
    field: FieldSel,
    w: usize,
    pupil: Option<usize>,
    image: Option<usize>,
) -> Result<Option<Psf>> {
    let g = match (pupil, image) {
        (Some(_), Some(_)) => None,
        _ => Some(crate::analysis::opd_slope_max(s, field, w)?),
    };
    if pupil.is_none() && g.is_some_and(|g| g.is_finite() && 8.0 * g > PSF_PUPIL_CAP as f64) {
        return Ok(None);
    }
    let o = PsfOpts {
        pupil,
        image: image.unwrap_or_else(|| image_for_slope(g.unwrap_or(0.0), pupil)),
        pixel: None,
        plane: PsfPlane::Image,
    };
    let slope = g.filter(|_| pupil.is_none());
    psf_slope(s, field, Waves::One(w), o, None, slope).map(Some)
}

/// [`psf_for_image`]（どちらの格子も自動）で、像の格子を主光線の像点から half [レンズ単位] まで広げた PSF
/// （格子の上限は同じ）。上限の格子でも、光線の届く範囲（[`image_for_slope`]）か光の [`ENCLOSED_WARN`] が入らなければ None
pub(crate) fn psf_covering(
    s: &System,
    field: FieldSel,
    w: usize,
    half: f64,
) -> Result<Option<Psf>> {
    let g = crate::analysis::opd_slope_max(s, field, w)?;
    if g.is_finite() && 8.0 * g > PSF_IMAGE_CAP as f64 {
        return Ok(None);
    }
    let image = if half > 0.0 {
        // 既定の間隔は 1 / (2 × 遮断周波数)
        let c = crate::analysis::mtf_cutoff_axes(s, field, w, crate::analysis::MtfAxes::Pupil)?;
        let n = (4.0 * half * c.tan.max(c.sag)).min(PSF_IMAGE_CAP as f64) as usize;
        Some(image_for_slope(g, None).max(n.next_multiple_of(16)))
    } else {
        None
    };
    Ok(psf_for_image(s, field, w, None, image)?.filter(|p| p.enclosed >= ENCLOSED_WARN))
}

/// 像の格子の一辺の自動の値の上限（格子の和の時間と、画素へ配る時間の兼ね合い）
const PSF_IMAGE_CAP: usize = 512;

/// 像の格子の一辺の自動の値。OPD の傾きが g [波 / 半径] の光線は像面で g λ/NA だけ離れた点に届き、既定の間隔 λ/(4 NA) で
/// 4g 点なので、中心から両側に 4g 点で光線が全部入る（n = 8g。64〜[`PSF_IMAGE_CAP`]、瞳の格子を与えたらその 2 倍まで）
#[doc(hidden)]
pub fn image_for_slope(g: f64, pupil: Option<usize>) -> usize {
    let n = match g.is_finite() {
        true => (8.0 * g).ceil() as usize,
        false => 0,
    };
    let n = n.next_multiple_of(16).clamp(64, PSF_IMAGE_CAP);
    pupil.map_or(n, |p| n.min(2 * p).max(2))
}

/// [`psf_with`] で、自動の瞳の格子の OPD の傾き（[`auto_pupil_slope`]）を求めてあれば slope に
fn psf_slope(
    s: &System,
    field: FieldSel,
    w: Waves,
    o: PsfOpts,
    extra: Option<&dyn PupilAmp>,
    slope: Option<f64>,
) -> Result<Psf> {
    let w = w.one();
    // 進み具合（[`lensbench_core::par::step`]）は波長ごと。自動の格子で求め直すときは全体の数にその分を足す
    let nw = w.map_or(s.wavelengths.len(), |_| 1);
    let first = std::sync::atomic::AtomicBool::new(true);
    let interps = Interps::default();
    retry_auto(o.pupil, PSF_PUPIL_CAP, &|n| psf_bytes(n, o.image), |np| {
        if !first.swap(false, std::sync::atomic::Ordering::Relaxed) {
            lensbench_core::par::grow_steps(nw);
        }
        psf_once(
            s,
            field,
            w,
            PsfOpts { pupil: np, ..o },
            extra,
            false,
            &interps,
            slope,
        )
    })
}

/// [`psf`] の、収差のない同じ瞳（OPD を 0 に。瞳の形・けられ・アポダイゼーション・透過はそのまま）の PSF（回折限界。
/// OpticStudio の Show Diffraction Limit と同じ考え方）。瞳の格子は与えたもの（None なら収差のある系と同じ自動の値）
pub fn psf_unaberrated(s: &System, field: FieldSel, w: Waves, o: PsfOpts) -> Result<Psf> {
    let w = w.one();
    let interps = Interps::default();
    retry_auto(o.pupil, PSF_PUPIL_CAP, &|n| psf_bytes(n, o.image), |np| {
        psf_once(
            s,
            field,
            w,
            PsfOpts { pupil: np, ..o },
            None,
            true,
            &interps,
            None,
        )
    })
}

/// 自動の瞳の格子の上限（FFT PSF。時間と精度の兼ね合いの上限で、メモリは別に予算で抑える: [`auto_pupil`]）
pub(crate) const PSF_PUPIL_CAP: usize = 2048;

/// 瞳の格子が自動（pupil = None）なら、見積もりで求めた結果の位相差が [`PHASE_STEP_WARN`] を超えたとき、超えた比の
/// 1.2 倍に格子を増やして求め直す（上限 cap とメモリの予算に収まる大きさ（bytes が格子の大きさのバイト数）まで、
/// 3 回まで）。見積もり（33×33 の OPD の傾き）は格子の上の差より少し小さく出るため
#[doc(hidden)]
pub fn retry_auto(
    pupil: Option<usize>,
    cap: usize,
    bytes: &dyn Fn(usize) -> u64,
    run: impl Fn(Option<usize>) -> Result<Psf>,
) -> Result<Psf> {
    let mut r = run(pupil)?;
    if pupil.is_some() {
        return Ok(r);
    }
    let cap = lensbench_core::mem::largest(r.pupil, cap.max(r.pupil), bytes).unwrap_or(r.pupil);
    for _ in 0..3 {
        if r.phase_step <= PHASE_STEP_WARN || r.pupil >= cap {
            break;
        }
        let n = ((r.pupil as f64 * r.phase_step / PHASE_STEP_WARN * 1.2).ceil() as usize)
            .next_multiple_of(16)
            .min(cap);
        r = run(Some(n))?;
    }
    Ok(r)
}

#[allow(clippy::too_many_arguments)]
fn psf_once(
    s: &System,
    field: FieldSel,
    w: Option<usize>,
    o: PsfOpts,
    extra: Option<&dyn PupilAmp>,
    ideal: bool,
    interps: &Interps,
    slope: Option<f64>,
) -> Result<Psf> {
    let ni = o.image;
    if o.pupil.is_some_and(|np| np < 4) || ni < 2 {
        invalid!(
            "the PSF pupil grid {:?} must be 4 or more and the image grid {ni} 2 or more",
            o.pupil
        );
    }
    let ws: Vec<usize> = match w {
        None => (0..s.wavelengths.len()).collect(),
        Some(w) => vec![w],
    };
    // 主波長の主光線（像の格子の中心と、垂直な面の向き）
    let c = s.try_trace(field, &[0.0], &[0.0], Some(s.primary), None, false)?;
    // 基準の光線なので開口は無視する。届かないなら中心は NaN、垂直な面は像面とする
    let (center, kc) = if c.traced(0) {
        (s.image_point(c.rays[0].xyz, c.rays[0].lmn), c.rays[0].lmn)
    } else {
        ((f64::NAN, f64::NAN), [0.0, 0.0, 1.0])
    };
    if !(kc[2].abs() > 1e-9) {
        invalid!("PSF: the chief ray is parallel to the image surface");
    }
    let axes = match o.plane {
        PsfPlane::Image => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        PsfPlane::ChiefPerp => {
            let (e1, e2) = perp_basis(kc);
            [e1, e2]
        }
    };
    // 遮断周波数（x・y）の、使う波長のうちの最大（短い波長）
    let mut cut: (f64, f64) = (0.0, 0.0);
    for &wi in &ws {
        if ws.len() > 1 && !(s.weights[wi] > 0.0) {
            continue;
        }
        let (ga, gb) = plane_slopes(plane_jacobian(
            s,
            pupil_jacobian(s, field, wi)?,
            kc,
            o.plane,
        ));
        let lam = s.wave(wi).mm();
        cut.0 = cut.0.max(2.0 * (ga / lam).abs());
        cut.1 = cut.1.max(2.0 * (gb / lam).abs());
    }
    let pixel = match o.pixel {
        Some(d) if d > 0.0 => (d, d),
        Some(d) => invalid!("PSF image grid spacing {d}"),
        None => (0.5 / cut.0, 0.5 / cut.1),
    };
    let half = (ni / 2) as f64;
    let xs: Vec<f64> = (0..ni).map(|m| (m as f64 - half) * pixel.0).collect();
    let ys: Vec<f64> = (0..ni).map(|m| (m as f64 - half) * pixel.1).collect();
    let np = match o.pupil {
        Some(n) => n,
        None => {
            let ws: Vec<usize> = ws
                .iter()
                .copied()
                .filter(|&wi| ws.len() == 1 || s.weights[wi] > 0.0)
                .collect();
            // 像の格子の幅が瞳の標本の周期を超えない大きさ（ni·Δ·|a|·h ≤ 1、h = 2/n）
            let need = (ni as f64 * (pixel.0 * cut.0).max(pixel.1 * cut.1)).ceil() as usize;
            auto_pupil_slope(
                s,
                field,
                &ws,
                need,
                PSF_PUPIL_CAP,
                &|n| psf_bytes(n, ni),
                slope,
            )?
        }
    };
    // 与えた瞳の格子も配列を取る前に予算と比べる
    lensbench_core::mem::need(psf_bytes(np, ni), &format!("PSF pupil grid {np}"))?;

    // 瞳の格子（区間の中心、重みは円内の面積の割合）。J に非対角の項があれば波長ごとに写す
    let h = 2.0 / np as f64;

    let mut tot = vec![vec![0.0; ni]; ni];
    let (mut norm, mut wsum) = (0.0, 0.0);
    let (mut step, mut encl): (f64, f64) = (0.0, 0.0);
    for &wi in &ws {
        lensbench_core::par::check_cancel()?;
        let k = lensbench_core::pupil::wave_weight(s, field, wi, ws.len() > 1, extra)?;
        if !(k > 0.0) {
            lensbench_core::par::step();
            continue;
        }
        let jm = plane_jacobian(s, pupil_jacobian(s, field, wi)?, kc, o.plane);
        let (ga, gb) = plane_slopes(jm);
        let grid = match image_shear(jm) {
            Some(q) => PupilGrid::Sheared { n: np, q },
            None => PupilGrid::Cells(np),
        };
        let lam = s.wave(wi).mm();
        // 位相の係数: exp(−2πi (a px x + b py y))、a = (∂L/∂px) / λ（垂直な面なら (∂d/∂px·e1) / λ）
        let (a, b) = (ga / lam, gb / lam);
        // 瞳の標本の間隔 h で像の DFT は周期 1 / (a h) で繰り返すので、像の格子がそれを超えると重なる
        // （OpticStudio の FFT PSF で像の格子 = 瞳の格子 × 2 のときがちょうど 1 周期）
        if ni as f64 * pixel.0 * a.abs() * h > 1.0 + 1e-9
            || ni as f64 * pixel.1 * b.abs() * h > 1.0 + 1e-9
        {
            invalid!(
                "PSF: the image grid is wider than the period of the pupil sampling (wavelength {}; add pupil grid points or reduce the image grid or spacing)",
                wi + 1
            );
        }
        // 瞳の標本は 300 万点を超えることがあり、並べる・つなぐだけの所も長いので、段ごとに中断を確かめる
        lensbench_core::par::check_cancel()?;
        let op = PupilVals::new(s, field, wi, grid, extra, interps.get(s, field, wi, np)?)?;
        lensbench_core::par::check_cancel()?;
        // 標本は行（iy）の順に並ぶ。瞳の格子の行ごとに、複素振幅（位相因子 × 面積の割合 × 振幅）・OPD・
        // s1 = Σ f A（収差なしの中心の振幅）・s2 = Σ f A²（光量）を並列に求め、和は行の順に足す（値はスレッド数によらず同じ）
        let cells = &op.samples().cell;
        let mut start = vec![0usize; np + 1];
        for &(_, iy) in cells {
            start[iy + 1] += 1;
        }
        for iy in 0..np {
            start[iy + 1] += start[iy];
        }
        let row = |iy: usize| -> (Vec<C64>, Vec<f64>, f64, f64) {
            let mut pr = vec![C64::new(0.0, 0.0); np];
            let mut wr = vec![f64::NAN; np];
            let (mut a1, mut a2) = (0.0, 0.0);
            for q in start[iy]..start[iy + 1] {
                let Some(o) = op.get(q) else {
                    continue;
                };
                let ix = cells[q].0;
                let am = op.amp(q);
                let fa = op.samples().wt[q] * am;
                let (o, phi) = if ideal {
                    (0.0, 0.0)
                } else {
                    (o, 2.0 * std::f64::consts::PI * o)
                };
                pr[ix] = C64::new(phi.cos(), phi.sin()) * fa;
                wr[ix] = o;
                a1 += fa;
                a2 += fa * am;
            }
            (pr, wr, a1, a2)
        };
        let iys: Vec<usize> = (0..np).collect();
        let rows: Vec<(Vec<C64>, Vec<f64>, f64, f64)> = if op.len() >= 1 << 14 {
            map_or_cancel(&iys, |&iy| row(iy))?
        } else {
            iys.iter().map(|&iy| row(iy)).collect()
        };
        let (mut s1, mut s2) = (0.0, 0.0);
        let mut p = Vec::with_capacity(np);
        let mut og = Vec::with_capacity(np * np);
        for (pr, wr, a1, a2) in rows {
            p.push(pr);
            og.extend(wr);
            s1 += a1;
            s2 += a2;
        }
        if !(s2 > 0.0) {
            invalid!(code = lensbench_core::error::code::ALL_VIGNETTED; "PSF: no valid rays (all vignetted)");
        }
        lensbench_core::par::check_cancel()?;
        step = step.max(phase_step_grid(np, &og));
        drop(og);
        lensbench_core::par::check_cancel()?;
        // 行列の DFT: U[y][x] = Σ_iy e^{−2πi b py y} Σ_ix e^{−2πi a px x} P[iy][ix]。
        // 瞳の標本 px = h (ix + n0) も像の点 x = Δ (mx + m0) も等間隔なので、軸ごとにチャープ z 変換（FFT 3 回分）で
        // 計算する（直接の和との差は丸めの範囲）
        let (n0, m0) = (0.5 - 0.5 * np as f64, -half);
        let cx = Czt::new(a * h * pixel.0, np, n0, ni, m0);
        let cy = Czt::new(b * h * pixel.1, np, n0, ni, m0);
        let big = np * ni >= 1 << 14;
        // 1 段目: 各瞳の行 iy について x 方向の変換 G[iy][mx]。行は互いに独立なので、大きければ並列に
        let stage1 = |row: &Vec<C64>| -> Vec<C64> { cx.apply(row) };
        let g: Vec<Vec<C64>> = if big {
            map_or_cancel(&p, stage1)?
        } else {
            p.iter().map(stage1).collect()
        };
        // 2 段目: 像の列 mx ごとに y 方向の変換。強度 |U|² の列を返す
        let one = |mx: usize| -> Vec<f64> {
            let col: Vec<C64> = g.iter().map(|r| r[mx]).collect();
            cy.apply(&col).iter().map(|u| u.norm_sqr()).collect()
        };
        let mxs: Vec<usize> = (0..ni).collect();
        let cols: Vec<Vec<f64>> = if big {
            map_or_cancel(&mxs, |&mx| one(mx))?
        } else {
            mxs.iter().map(|&mx| one(mx)).collect()
        };
        let iw: Vec<Vec<f64>> = (0..ni)
            .map(|my| cols.iter().map(|c| c[my]).collect())
            .collect();
        // 格子の点の強度は |Σ P|²（U の連続の積分の 1/h² 倍）。全強度は Parseval で
        // ∫|U|² dx dy = ∫|P|² dp / |a b| なので、同じ単位で Σ f A² / |a b h²|
        let e_w = s2 / (a * b * h * h).abs();
        // 収差なしの中心の値 |Σ f A|²（全強度あたり）
        let dl = s1 * s1 / e_w;
        for (t, r) in tot.iter_mut().zip(&iw) {
            for (a, v) in t.iter_mut().zip(r) {
                *a += k * v / e_w;
            }
        }
        // 格子に入った光量（格子の点の強度 × 1 点の面積）の全光量に対する割合
        encl += k * iw.iter().flatten().sum::<f64>() * pixel.0 * pixel.1 / e_w;
        norm += k * dl;
        wsum += k;
        lensbench_core::par::step();
    }
    if !(wsum > 0.0) {
        invalid!("no weighted wavelength");
    }
    for r in tot.iter_mut() {
        for v in r.iter_mut() {
            *v /= norm;
        }
    }
    let peak = tot.iter().flatten().cloned().fold(0.0, f64::max);
    let enclosed = encl / wsum;
    Ok(Psf {
        i: Grid2::from_rows(xs, ys, tot),
        plane: o.plane,
        center,
        pixel,
        axes,
        peak,
        pupil: np,
        phase_step: step,
        enclosed,
        warnings: sampling_warnings("PSF", np, step, enclosed),
        device: None,
    })
}

/// 瞳の OPD を粗い格子の補間で求めてよい瞳の格子の一辺の下限（これ以下は標本ごとに全部追う）
pub const PUPIL_INTERP_MIN: usize = 256;
/// 瞳の OPD の補間の許す誤差 [波]（区間の中点の補間と直接追跡の差の最大）
pub const PUPIL_INTERP_TOL: f64 = 1e-6;
/// 補間の格子の一辺の上限（瞳の格子の上限の半分。これでも収まらなければ全部追う）
const PUPIL_INTERP_MAX: usize = PSF_PUPIL_CAP / 2;

/// 瞳の OPD を補間してよい系か: OPD が滑らかでないか、粗い格子の間に細い遮りが隠れうる系は全部追う
/// （格子の面・Fresnel・GRIN・利用者定義の面、円形遮蔽・スパイダーの開口）
#[doc(hidden)]
pub fn pupil_interp_ok(s: &System) -> bool {
    use lensbench_core::surface::{Aperture, SurfType};
    s.surfaces.iter().all(|f| {
        !matches!(
            f.form.typ(),
            SurfType::GridSag
                | SurfType::Fresnel
                | SurfType::CylFresnel
                | SurfType::Gradium
                | SurfType::Gradient9
                | SurfType::Gradient5
                | SurfType::User
                | SurfType::UserShape
        ) && f.figure().is_none_or(|e| e.grid().is_none())
            && !matches!(f.ap, Aperture::Obsc { .. } | Aperture::Spider { .. })
    })
}

/// 波長ごとの瞳の OPD の補間（[`crate::analysis::psf_interp`]）。自動の格子で求め直す間は作り直さない。None は全部追う
#[derive(Default)]
struct Interps {
    m: std::sync::Mutex<Vec<(usize, Option<std::sync::Arc<PupilInterp>>)>>,
}

impl Interps {
    /// 波長 wi・瞳の格子 np の補間（補間しないなら None）
    fn get(
        &self,
        s: &System,
        field: FieldSel,
        wi: usize,
        np: usize,
    ) -> Result<Option<std::sync::Arc<PupilInterp>>> {
        if np <= PUPIL_INTERP_MIN {
            return Ok(None);
        }
        let ip = self.build(s, field, wi)?;
        // 補間の格子が瞳の格子の半分より細かいなら、補間しても追う本数が減らない
        Ok(ip.filter(|ip| 2 * ip.cells() <= np))
    }

    /// 波長 wi の補間（作ったものは使い回す。補間しない系・設定なら None）
    fn build(
        &self,
        s: &System,
        field: FieldSel,
        wi: usize,
    ) -> Result<Option<std::sync::Arc<PupilInterp>>> {
        if lensbench_core::par::exact_pupil() || !pupil_interp_ok(s) {
            return Ok(None);
        }
        let hit = {
            let m = self.m.lock().unwrap_or_else(|e| e.into_inner());
            m.iter().find(|(w, _)| *w == wi).map(|(_, ip)| ip.clone())
        };
        let ip = match hit {
            Some(ip) => ip,
            None => {
                let ip = psf_interp(s, field, wi, PUPIL_INTERP_MAX, PUPIL_INTERP_TOL)?
                    .map(std::sync::Arc::new);
                let mut m = self.m.lock().unwrap_or_else(|e| e.into_inner());
                m.push((wi, ip.clone()));
                ip
            }
        };
        Ok(ip)
    }
}

/// 1 つの波長の瞳の標本の OPD と振幅。全部追う（[`PupilFunction`]）か、粗い格子の補間（けられの縁などの補間できない
/// 標本だけ追う）
enum PupilVals {
    Full(std::sync::Arc<PupilFunction>),
    Interp {
        samples: PupilSamples,
        /// OPD [波]（使えない標本は NaN）
        opd: Vec<f64>,
        amp: Vec<f64>,
    },
}

impl PupilVals {
    fn new(
        s: &System,
        field: FieldSel,
        wi: usize,
        grid: PupilGrid,
        extra: Option<&dyn PupilAmp>,
        ip: Option<std::sync::Arc<PupilInterp>>,
    ) -> Result<PupilVals> {
        let Some(ip) = ip else {
            return Ok(PupilVals::Full(PupilFunction::trace_amp(
                s,
                field,
                Some(wi),
                grid,
                true,
                extra,
            )?));
        };
        grid.check()?;
        lensbench_core::pupil::check_opd_reference(s)?;
        let samples = grid.samples();
        lensbench_core::par::check_cancel()?;
        let Some(opd) = psf_opd(s, field, wi, &ip, &samples.px, &samples.py)? else {
            return Self::new(s, field, wi, grid, extra, None);
        };
        lensbench_core::par::check_cancel()?;
        let wa = WaveAmp::new(s, field, wi, extra)?;
        let amp = if wa.is_uniform() {
            vec![1.0; samples.len()]
        } else {
            (0..samples.len())
                .map(|q| wa.at(samples.px[q], samples.py[q]))
                .collect()
        };
        Ok(PupilVals::Interp { samples, opd, amp })
    }

    fn samples(&self) -> &PupilSamples {
        match self {
            PupilVals::Full(p) => &p.samples,
            PupilVals::Interp { samples, .. } => samples,
        }
    }

    fn len(&self) -> usize {
        self.samples().len()
    }

    /// 使える標本の OPD（使えなければ None）
    #[inline]
    fn get(&self, q: usize) -> Option<f64> {
        match self {
            PupilVals::Full(p) => p.get(q),
            PupilVals::Interp { opd, .. } => opd[q].is_finite().then_some(opd[q]),
        }
    }

    #[inline]
    fn amp(&self, q: usize) -> f64 {
        match self {
            PupilVals::Full(p) => p.amp[q],
            PupilVals::Interp { amp, .. } => amp[q],
        }
    }
}

/// 等間隔の標本どうしの DFT y[m] = Σ_n x[n] exp(−2πi α (n + n0)(m + m0))（n は 0..n_in、m は 0..n_out）を、
/// チャープ z 変換（Bluestein）で計算する。(n + n0)(m + m0) の nm を (n² + m² − (m − n)²) / 2 と書くと、和は
/// チャープ exp(iπα k²) との畳み込みになり、長さ L ≥ n_in + n_out − 1 の FFT で計算できる
#[doc(hidden)]
pub struct Czt {
    l: usize,
    /// 入力にかける exp(−iπα (n² + 2 n m0))
    pre: Vec<C64>,
    /// 出力にかける exp(−iπα (m² + 2 n0 m + 2 n0 m0)) / L
    post: Vec<C64>,
    /// チャープ exp(iπα k²)（k = −(n_in − 1)..n_out、L で折り返して置く）の FFT
    kern: Vec<C64>,
    fwd: std::sync::Arc<dyn rustfft::Fft<f64>>,
    inv: std::sync::Arc<dyn rustfft::Fft<f64>>,
}

impl Czt {
    #[doc(hidden)]
    pub fn new(alpha: f64, n_in: usize, n0: f64, n_out: usize, m0: f64) -> Czt {
        let l = (n_in + n_out).next_power_of_two();
        // exp(iπα t)。α t を 2 で割った余りにしてから π をかける（sin・cos の引数が小さくなる。α t の積の丸めは残る）
        let chirp = |t: f64| -> C64 {
            let v = alpha * t;
            let v = v - 2.0 * (0.5 * v).floor();
            let (sn, cs) = (std::f64::consts::PI * v).sin_cos();
            C64::new(cs, sn)
        };
        let pre = (0..n_in)
            .map(|n| {
                let n = n as f64;
                chirp(-(n * n + 2.0 * n * m0))
            })
            .collect();
        let post = (0..n_out)
            .map(|m| {
                let m = m as f64;
                chirp(-(m * m + 2.0 * n0 * m + 2.0 * n0 * m0)) / l as f64
            })
            .collect();
        let mut kern = vec![C64::new(0.0, 0.0); l];
        for (k, v) in kern.iter_mut().enumerate().take(n_out) {
            *v = chirp((k * k) as f64);
        }
        for k in 1..n_in {
            kern[l - k] = chirp((k * k) as f64);
        }
        let (fwd, inv) = (crate::fft::plan(l, false), crate::fft::plan(l, true));
        fwd.process(&mut kern);
        Czt {
            l,
            pre,
            post,
            kern,
            fwd,
            inv,
        }
    }

    /// x（長さ n_in）の変換（長さ n_out）
    #[doc(hidden)]
    pub fn apply(&self, x: &[C64]) -> Vec<C64> {
        let mut buf = vec![C64::new(0.0, 0.0); self.l];
        for ((o, v), p) in buf.iter_mut().zip(x).zip(&self.pre) {
            *o = v * p;
        }
        self.fwd.process(&mut buf);
        for (o, k) in buf.iter_mut().zip(&self.kern) {
            *o *= k;
        }
        self.inv.process(&mut buf);
        buf.iter().zip(&self.post).map(|(v, p)| v * p).collect()
    }
}

// ------------------------------------------------------------------------------------------ 幾何 MTF
/// 幾何 MTF の結果（[`crate::analysis::Mtf`] と同じ形）
pub use crate::analysis::Mtf;

/// 円形瞳の回折限界の MTF（v = ν / 遮断周波数）
pub fn diffraction_limit(v: f64) -> f64 {
    let v = v.abs();
    if v >= 1.0 {
        return 0.0;
    }
    2.0 / std::f64::consts::PI * (v.acos() - v * (1.0 - v * v).sqrt())
}

/// 幾何 MTF（OpticStudio の Geometric MTF 相当）。n は瞳の求積の点の数の目安（点は約 n² 個）。
/// diff_limit なら波長ごとの回折限界の MTF をかける（OpticStudio の「Multiply by Diffraction Limit」）。
/// w None なら多色（全波長の光線をまとめたスポットで。波長ごとに有効な光線の重みの和を波長の重みにそろえる）
pub fn geometric_mtf(
    s: &System,
    field: FieldSel,
    w: Waves,
    n: usize,
    freqs: &[f64],
    diff_limit: bool,
) -> Result<Mtf> {
    geometric_mtf_axes(s, field, w, n, freqs, diff_limit, MtfAxes::default())
}

thread_local! {
    /// [`geometric_mtf_axes`] の周波数ごとの和の作業の配列（位相・位相因子）
    static GEO_BUF: std::cell::RefCell<(Vec<f64>, Vec<C64>)> = const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
}

/// [`geometric_mtf`] で、子午・球欠の向きを axes で（[`MtfAxes`]）
#[allow(clippy::too_many_arguments)]
pub fn geometric_mtf_axes(
    s: &System,
    field: FieldSel,
    w: Waves,
    n: usize,
    freqs: &[f64],
    diff_limit: bool,
    axes: MtfAxes,
) -> Result<Mtf> {
    geometric_mtf_amp(s, field, w, n, freqs, diff_limit, axes, None)
}

/// [`geometric_mtf_axes`] に、膜・偏光の振幅 extra（[`PupilAmp`]、OpticStudio の「Use Polarization」）を足す。光線の重みに
/// 透過の強度 extra² を掛け、多色の波長の重みには透過した光量の割合を掛ける（[`crate::analysis::mtf_amp`] と同じ考え）
#[allow(clippy::too_many_arguments)]
pub fn geometric_mtf_amp(
    s: &System,
    field: FieldSel,
    w: Waves,
    n: usize,
    freqs: &[f64],
    diff_limit: bool,
    axes: MtfAxes,
    extra: Option<&dyn PupilAmp>,
) -> Result<Mtf> {
    let w = w.one();
    // 子午の向き t（像面の上）。球欠は (t.y, −t.x)。None なら y・x
    let tdir = crate::analysis::mtf_tangential(s, field, axes)?;
    if n < 4 {
        invalid!("geometric MTF needs 4 or more quadrature points ({n})");
    }
    let ws: Vec<usize> = match w {
        None => (0..s.wavelengths.len()).collect(),
        Some(w) => vec![w],
    };
    let gl = LensGl::new(n)?;
    let (t, u, wq) = lens_quad(0.0, &gl);
    // 求積の重みにアポダイゼーションの強度 A² を掛ける（OpticStudio の GMTT と同じ）。瞳の点は (x, y) = (u, t)
    let wa = crate::analysis::apodized(s, field, &u, &t, &wq)?;
    // 波長ごとの (重み / 有効な光線の重みの和, 光線の位置と求積の重み, 遮断周波数)
    let mut sets = Vec::new();
    for &wi in &ws {
        lensbench_core::par::check_cancel()?;
        let k = if ws.len() == 1 { 1.0 } else { s.weights[wi] };
        if !(k > 0.0) {
            continue;
        }
        let r = s.try_trace(field, &u, &t, Some(wi), None, false)?;
        // 透過の強度（extra が無ければ 1、求まらない点は 0）
        let tr = |i: usize| -> f64 {
            extra.map_or(1.0, |a| {
                let v = a.amp(wi, u[i], t[i]);
                if v.is_finite() {
                    v * v
                } else {
                    0.0
                }
            })
        };
        let ok: Vec<usize> = (0..t.len()).filter(|&i| r.ok(i)).collect();
        // 波長の中の規格化は透過を掛ける前の重みの和（透過した光量の割合が波長の重みに掛かる）
        let e: f64 = ok.iter().map(|&i| wa[i]).sum();
        let pts: Vec<(f64, f64, f64)> = ok
            .iter()
            .map(|&i| {
                let (x, y) = s.image_point(r.rays[i].xyz, r.rays[i].lmn);
                // 球欠・子午の向きの座標
                let (x, y) = match tdir {
                    None => (x, y),
                    Some(t) => (x * t[1] - y * t[0], x * t[0] + y * t[1]),
                };
                (x, y, wa[i] * tr(i))
            })
            .collect();
        if pts.is_empty() || !(e > 0.0) || !(pts.iter().map(|p| p.2).sum::<f64>() > 0.0) {
            invalid!(code = lensbench_core::error::code::ALL_VIGNETTED; "geometric MTF: no valid rays (all vignetted)");
        }
        let cut = if diff_limit {
            mtf_cutoff_axes(s, field, wi, axes)?
        } else {
            TanSag::new(f64::INFINITY, f64::INFINITY)
        };
        sets.push((k / e, pts, cut));
    }
    let wsum: f64 = sets
        .iter()
        .map(|x| x.0 * x.1.iter().map(|p| p.2).sum::<f64>())
        .sum();
    if sets.is_empty() || !(wsum > 0.0) {
        invalid!("no weighted wavelength");
    }
    // 全波長の光線をまとめたスポットの特性関数（位置は全体の重心から測る。絶対値には効かない）
    let (mut mx, mut my) = (0.0, 0.0);
    for (k, pts, _) in &sets {
        for p in pts {
            mx += k * p.2 * p.0;
            my += k * p.2 * p.1;
        }
    }
    let (mx, my) = (mx / wsum, my / wsum);
    // 波長ごとの、重心から測った位置 (x, y) と求積の重みの列
    let cols: Vec<[Vec<f64>; 3]> = sets
        .iter()
        .map(|(_, pts, _)| {
            [
                pts.iter().map(|p| p.0 - mx).collect(),
                pts.iter().map(|p| p.1 - my).collect(),
                pts.iter().map(|p| p.2).collect(),
            ]
        })
        .collect();
    // 周波数ごとの (球欠, 子午)。周波数は互いに独立なので、点が多ければ並列に（周波数の中の和の順は変えないので同じビット）。
    // 位相因子は [`lensbench_core::trig::cis_scaled`]（MTF・Huygens と同じ。libm の sin・cos との差は丸めの範囲）
    let one = |f: f64| -> (f64, f64) {
        let ph = 2.0 * std::f64::consts::PI * f;
        let (mut a, mut b) = (C64::new(0.0, 0.0), C64::new(0.0, 0.0));
        // 位相と位相因子の作業の配列は、スレッドごとに 1 組を使い回す（周波数ごとに確保しない）
        let sum = |pos: &[f64], wq: &[f64]| -> C64 {
            GEO_BUF.with_borrow_mut(|(arg, out)| {
                arg.clear();
                arg.extend(pos.iter().map(|&x| ph * x));
                out.clear();
                out.resize(pos.len(), C64::new(0.0, 0.0));
                lensbench_core::trig::cis_scaled(arg, wq, out);
                let mut acc = C64::new(0.0, 0.0);
                for &c in out.iter() {
                    acc += c;
                }
                acc
            })
        };
        for ((k, _, cut), [xs, ys, wq]) in sets.iter().zip(&cols) {
            let (aw, bw) = (sum(xs, wq), sum(ys, wq));
            let (ds, dt) = if diff_limit {
                (
                    diffraction_limit(f / cut.sag),
                    diffraction_limit(f / cut.tan),
                )
            } else {
                (1.0, 1.0)
            };
            a += aw * (k * ds);
            b += bw * (k * dt);
        }
        (a.norm() / wsum, b.norm() / wsum)
    };
    let npts: usize = sets.iter().map(|x| x.1.len()).sum();
    let st: Vec<(f64, f64)> = if freqs.len() * npts >= 1 << 16 && !lensbench_core::par::sequential()
    {
        use rayon::prelude::*;
        freqs.par_iter().map(scoped(|&f: &f64| one(f))).collect()
    } else {
        freqs.iter().map(|&f| one(f)).collect()
    };
    let (sag, tan): (Vec<f64>, Vec<f64>) = st.into_iter().unzip();
    Ok(Mtf {
        freqs: freqs.to_vec(),
        tan,
        sag,
        cutoff: mtf_cutoff_axes(s, field, w.unwrap_or(s.primary), axes)?,
        pupil: None,
        otf: None,
        psf: None,
    })
}

/// 2 次元の OTF の求め方の値（OpticStudio の Surface MTF の Type）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OtfPart {
    /// 絶対値（MTF）
    #[default]
    Modulus,
    /// 実部
    Real,
    /// 虚部
    Imaginary,
    /// 位相 [rad]
    Phase,
    /// 位相 [度]（OpticStudio の MTF の Phase と同じ）
    PhaseDeg,
}

/// 2 次元の OTF（Surface MTF）: PSF（[`Psf`]）の格子の DFT を 0 周波数で 1 にしたもの。周波数 [cycles/レンズ単位] は
/// `f[k] = (k − M/2) / (M·pixel)`、値は `v[ky][kx]`（行 = y）。位相の基準は PSF の格子の中心（主波長の主光線の像点）
pub struct Otf2 {
    pub fx: Vec<f64>,
    pub fy: Vec<f64>,
    pub v: Vec<Vec<f64>>,
}

/// PSF の格子から 2 次元の OTF の part を。像の格子が瞳の格子の 2 倍で間隔が既定なら、PSF は 1 周期ぶんで
/// 瞳関数の自己相関（OpticStudio の FFT Surface MTF）と同じ
pub fn otf_2d(p: &Psf, part: OtfPart) -> Otf2 {
    use rustfft::num_complex::Complex;
    let (nx, ny) = (p.i.nx(), p.i.ny());
    let mut a: Vec<Complex<f64>> = p.i.data().iter().map(|&v| Complex::new(v, 0.0)).collect();
    crate::fft::Fft2::new(nx, ny, false).process(&mut a);
    let dc = a[0].re;
    let dc = if dc != 0.0 { dc } else { 1.0 };
    // 座標の中心が M/2 なので、ずれ k の値に (−1)^k を掛ける
    let at = |kx: isize, ky: isize| -> Complex<f64> {
        let ix = kx.rem_euclid(nx as isize) as usize;
        let iy = ky.rem_euclid(ny as isize) as usize;
        let s = if (kx + ky).rem_euclid(2) == 0 {
            1.0
        } else {
            -1.0
        };
        a[iy * nx + ix] * (s / dc)
    };
    let half = |n: usize| (n / 2) as isize;
    let v = (0..ny)
        .map(|j| {
            (0..nx)
                .map(|i| {
                    let c = at(i as isize - half(nx), j as isize - half(ny));
                    match part {
                        OtfPart::Modulus => c.norm(),
                        OtfPart::Real => c.re,
                        OtfPart::Imaginary => c.im,
                        OtfPart::Phase => c.arg(),
                        OtfPart::PhaseDeg => c.arg().to_degrees(),
                    }
                })
                .collect()
        })
        .collect();
    let f = |n: usize, d: f64| -> Vec<f64> {
        (0..n)
            .map(|k| (k as f64 - (n / 2) as f64) / (n as f64 * d))
            .collect()
    };
    Otf2 {
        fx: f(nx, p.pixel.0),
        fy: f(ny, p.pixel.1),
        v,
    }
}
