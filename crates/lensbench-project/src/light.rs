//! 光量の通し計算（解析 `power-budget`）の単位の入口と出口: 光源（[`Project::sources`]、[`LightSource`]）と
//! 検出器のセンサ（[`Sensor`]、組み込みの検出器の種類 `camera` の項目 [`Camera`]）。
//!
//! 光源の出方（[`Emission`]）は追跡の入口（開口の種類・アポダイゼーション）を置き換えない。開口に入る割合と、
//! 光量の計算の中での瞳の光線の重みだけに使う。

use lensbench_core::error::Error;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Project;

/// 検出器の最初の面に届く光（光量の通し計算から。検出器が電子数の像を作るのに使う）
#[derive(Debug, Clone, PartialEq)]
pub struct DetectorLight {
    /// 光源の id（パワーを与えたときは "power"）
    pub source: String,
    /// どこから決めたか: "sources"（プロジェクトの光源）か "power"（与えたパワー）
    pub from: String,
    /// システムの波長 [µm]
    pub waves_um: Vec<f64>,
    /// その波長で届くパワー [W]
    pub power_w: Vec<f64>,
}

impl DetectorLight {
    /// 届くパワーの和 [W]
    pub fn total_w(&self) -> f64 {
        self.power_w.iter().sum()
    }
}

/// プランク定数 [J s]
const PLANCK: f64 = 6.626_070_15e-34;
/// 光速 [m/s]
const LIGHT_SPEED: f64 = 299_792_458.0;

/// 光源（[`Project::sources`]）: パワー・スペクトル・出方。光束（`beams`）が `source` に id を書いて選ぶ
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LightSource {
    /// 光源の id（光束の `source` が指す）
    pub id: String,
    /// カタログの光源の品（メーカーと型番）。`spectrum`・`emission` は品から（書くと誤り）。`power_w` は出すパワーで、
    /// 品の最大を超えると注意
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<crate::PartRef>,
    /// 光源が出す全パワー [W]（`from_beam` と一方だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_w: Option<f64>,
    /// 光束をつなぐ光源: ほかの光束がこの光源のファイバーに結合したパワーを出す（`power_w` と一方だけ。出方は
    /// `fiber` に限り、スペクトルはつなぐ元の光束から決まる）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_beam: Option<FromBeam>,
    /// スペクトルの形。省略でシステムの波長と重み
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectrum: Option<Spectrum>,
    /// 出方（ファイバー・点・平行光）。省略で全パワーが系の開口に入る（瞳の重みは系のアポダイゼーション）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emission: Option<Emission>,
}

/// 光束をつなぐ光源（[`LightSource::from_beam`]）: 光束 `beam`（光源はファイバーの端）の像面の点（視野 `field` の
/// 主光線が届く点）に、この光源のファイバーの端を置き、単一モードの結合効率（`fiber-coupling` と同じ重なり積分、
/// 膜の透過と入射の偏光を含む）× 接続の損失 をパワーにする。波長ごとのパワーが、この光源のスペクトルになる
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FromBeam {
    /// つなぐ元の光束の名前
    pub beam: String,
    /// 接続（コネクタ・融着・ファイバーの長さ）の損失 [dB]
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub loss_db: f64,
    /// つなぐ元の光束の視野の番号（1 始まり、既定 1）。その視野の物点に元のファイバーがあり、その主光線が像面に
    /// 届く点にこの光源のファイバーを置く（解析で選ぶ視野によらない）
    #[serde(default = "first_field", skip_serializing_if = "is_first_field")]
    pub field: usize,
}

fn first_field() -> usize {
    1
}

fn is_first_field(f: &usize) -> bool {
    *f == 1
}

/// 光源のスペクトルの形（[`LightSource::spectrum`]）。光量の計算はシステムの波長の点で重みを取り、和を 1 にする
/// （システムの波長の点が求積の点）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Spectrum {
    /// ガウス形（中心と半値全幅 [µm]）
    Gaussian {
        /// 中心の波長 [µm]
        center_um: f64,
        /// 半値全幅 [µm]
        fwhm_um: f64,
    },
    /// 表 `[[波長 µm, 重み], …]`（波長の順。間は線形に補間し、外は 0）
    Table(Vec<[f64; 2]>),
}

/// 光源の出方（[`LightSource::emission`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Emission {
    /// ファイバーの端（ガウス形の遠視野）。有限の物体の物点に置く
    Fiber(Fiber),
    /// 点光源（物点に置く。有限の物体だけ）
    Point(PointLaw),
    /// 平行光（無限遠の物体だけ）。光束の中心は主光線
    Collimated(Collimated),
}

/// ファイバーの端の出方（[`Emission::Fiber`]）: `na` か `mfd_um` のどちらか一方
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fiber {
    /// 遠視野の強度が 1/e² になる半角の sin
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub na: Option<f64>,
    /// モードフィールド径 [µm]（1/e² の径）。遠視野の半角の sin は波長ごとに λ/(π w₀)、w₀ は径の半分
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mfd_um: Option<f64>,
}

/// 点光源の放射強度の角度の分布（[`Emission::Point`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PointLaw {
    /// どの向きにも同じ強さ（全立体角 4π に出す）
    Isotropic,
    /// ランバート（強度が cos θ、前の半球に出す）
    Lambertian,
}

/// 平行光の出方（[`Emission::Collimated`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Collimated {
    /// 光束の径 [mm]（ガウスは 1/e² の径、平らなら縁の径）
    pub diameter_mm: f64,
    /// 断面の強度の分布（既定 gaussian）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub profile: BeamProfile,
}

/// 平行光の断面の強度の分布（[`Collimated::profile`]）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BeamProfile {
    /// ガウス形
    #[default]
    Gaussian,
    /// 径の中で一様
    Flat,
}

/// 系の開口の大きさ（[`Emission::fraction`]・[`Emission::weight`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ApertureSize {
    /// 有限の物体: 物体側の開口の半角の sin（主光線と瞳の縁の光線の角）
    Cone { sin: f64 },
    /// 無限遠の物体: 入射瞳の径 [mm]
    Pupil { diameter_mm: f64 },
}

impl Spectrum {
    /// システムの波長 waves [µm] の点での重み（和を 1 にする）
    pub fn weights(&self, waves: &[f64]) -> lensbench_core::Result<Vec<f64>> {
        let w: Vec<f64> = waves.iter().map(|&l| self.at(l)).collect();
        normalize(w).ok_or_else(|| {
            Error::Invalid(
                "the source spectrum is zero at every system wavelength (add wavelengths under the spectrum)"
                    .into(),
            )
        })
    }

    /// 波長 l [µm] の重み
    pub(crate) fn at(&self, l: f64) -> f64 {
        match self {
            Spectrum::Gaussian { center_um, fwhm_um } => {
                // 半値全幅 → σ: FWHM = 2 √(2 ln 2) σ
                let s = fwhm_um / (2.0 * (2.0 * std::f64::consts::LN_2).sqrt());
                (-0.5 * ((l - center_um) / s).powi(2)).exp()
            }
            Spectrum::Table(t) => interp(t, l).unwrap_or(0.0),
        }
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        match self {
            Spectrum::Gaussian { center_um, fwhm_um } => {
                if !(*center_um > 0.0 && center_um.is_finite()) {
                    return Err(format!("spectrum center_um {center_um} (more than 0)"));
                }
                if !(*fwhm_um > 0.0 && fwhm_um.is_finite()) {
                    return Err(format!("spectrum fwhm_um {fwhm_um} (more than 0)"));
                }
            }
            Spectrum::Table(t) => check_table(t, "spectrum table")?,
        }
        Ok(())
    }
}

/// 表 t（[x, y] の並び）の線形の補間。範囲の外は None
pub fn interp(t: &[[f64; 2]], x: f64) -> Option<f64> {
    let (first, last) = (t.first()?, t.last()?);
    if x < first[0] || x > last[0] {
        return None;
    }
    if t.len() == 1 {
        return Some(first[1]);
    }
    let i = t.partition_point(|p| p[0] <= x).clamp(1, t.len() - 1);
    let ([x0, y0], [x1, y1]) = (t[i - 1], t[i]);
    if x1 == x0 {
        return Some(y1);
    }
    Some(y0 + (y1 - y0) * (x - x0) / (x1 - x0))
}

/// 波長の表（[µm, 値]）の誤り: 空・波長が増えない・値が負か数でない
pub(crate) fn check_table(t: &[[f64; 2]], what: &str) -> Result<(), String> {
    if t.is_empty() {
        return Err(format!("{what} is empty"));
    }
    for (i, p) in t.iter().enumerate() {
        if !(p[0] > 0.0 && p[0].is_finite()) || !(p[1] >= 0.0 && p[1].is_finite()) {
            return Err(format!(
                "{what} row {}: [{}, {}] (a wavelength more than 0 and a value of 0 or more)",
                i + 1,
                p[0],
                p[1]
            ));
        }
        if i > 0 && p[0] <= t[i - 1][0] {
            return Err(format!(
                "{what}: the wavelengths must increase (row {})",
                i + 1
            ));
        }
    }
    Ok(())
}

/// 和を 1 にする（和が 0 なら None）
fn normalize(mut w: Vec<f64>) -> Option<Vec<f64>> {
    let s: f64 = w.iter().sum();
    if !(s > 0.0 && s.is_finite()) {
        return None;
    }
    for x in &mut w {
        *x /= s;
    }
    Some(w)
}

impl Emission {
    /// 有限の物体（物点）に置く出方か（平行光は無限遠の物体）
    pub fn needs_finite_object(&self) -> bool {
        !matches!(self, Emission::Collimated(_))
    }

    /// ファイバーの遠視野の 1/e² の半角の sin（波長 l [µm]）
    pub(crate) fn fiber_na(f: &Fiber, l: f64) -> f64 {
        match (f.na, f.mfd_um) {
            (Some(na), _) => na,
            // θ = λ / (π w₀)、w₀ = MFD / 2
            (None, Some(mfd)) => l / (std::f64::consts::PI * 0.5 * mfd),
            (None, None) => f64::NAN,
        }
    }

    /// 光源が出す全パワーのうち、大きさ a の開口に入る割合（波長 l [µm]）。開口は主光線のまわりに回転対称とみる
    /// （点・ファイバーは開口の半角の円錐、平行光は入射瞳の円）。ファイバーの遠視野は sin θ の上のガウスとみる
    pub fn fraction(&self, a: ApertureSize, l: f64) -> lensbench_core::Result<f64> {
        let f = match (self, a) {
            (Emission::Fiber(fb), ApertureSize::Cone { sin }) => {
                let na = Self::fiber_na(fb, l);
                1.0 - (-2.0 * (sin / na).powi(2)).exp()
            }
            (Emission::Point(PointLaw::Isotropic), ApertureSize::Cone { sin }) => {
                // 立体角 2π (1 − cos α) / 4π
                0.5 * (1.0 - (1.0 - sin * sin).max(0.0).sqrt())
            }
            (Emission::Point(PointLaw::Lambertian), ApertureSize::Cone { sin }) => sin * sin,
            (Emission::Collimated(c), ApertureSize::Pupil { diameter_mm }) => {
                let q = diameter_mm / c.diameter_mm;
                match c.profile {
                    // 1/e² の半径 w の中の割合 1 − exp(−2 R²/w²)
                    BeamProfile::Gaussian => 1.0 - (-2.0 * q * q).exp(),
                    BeamProfile::Flat => (q * q).min(1.0),
                }
            }
            (e, _) => return Err(Error::Invalid(e.object_mismatch())),
        };
        Ok(f.clamp(0.0, 1.0))
    }

    /// 正規化瞳の半径 rho（主光線から）の光線 1 本が運ぶパワーの重み（相対値。波長 l [µm]）。瞳の光線は物体側の
    /// 向きの sin（点・ファイバー）か入射瞳の位置（平行光）で等間隔に並ぶとみる。点・ファイバーは立体角の
    /// ヤコビアン 1/cos θ を掛ける
    pub fn weight(&self, a: ApertureSize, rho: f64, l: f64) -> f64 {
        match (self, a) {
            (Emission::Fiber(fb), ApertureSize::Cone { sin }) => {
                let s = (rho * sin).min(1.0);
                let na = Self::fiber_na(fb, l);
                (-2.0 * (s / na).powi(2)).exp() / cos_of(s)
            }
            (Emission::Point(PointLaw::Isotropic), ApertureSize::Cone { sin }) => {
                1.0 / cos_of((rho * sin).min(1.0))
            }
            (Emission::Point(PointLaw::Lambertian), ApertureSize::Cone { .. }) => 1.0,
            (Emission::Collimated(c), ApertureSize::Pupil { diameter_mm }) => {
                let r = rho * diameter_mm / c.diameter_mm;
                match c.profile {
                    BeamProfile::Gaussian => (-2.0 * r * r).exp(),
                    BeamProfile::Flat => {
                        if r <= 1.0 {
                            1.0
                        } else {
                            0.0
                        }
                    }
                }
            }
            _ => f64::NAN,
        }
    }

    /// 物体の種類と出方が合わないときの誤りの文
    fn object_mismatch(&self) -> String {
        if self.needs_finite_object() {
            "a point or fiber source needs a finite object distance (the source sits at the object point)"
                .into()
        } else {
            "a collimated source needs the object at infinity".into()
        }
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        match self {
            Emission::Fiber(f) => match (f.na, f.mfd_um) {
                (Some(na), None) if na > 0.0 && na <= 1.0 => Ok(()),
                (Some(na), None) => Err(format!("fiber na {na} (more than 0, at most 1)")),
                (None, Some(m)) if m > 0.0 && m.is_finite() => Ok(()),
                (None, Some(m)) => Err(format!("fiber mfd_um {m} (more than 0)")),
                _ => Err("fiber takes one of na and mfd_um".into()),
            },
            Emission::Point(_) => Ok(()),
            Emission::Collimated(c) => {
                if c.diameter_mm > 0.0 && c.diameter_mm.is_finite() {
                    Ok(())
                } else {
                    Err(format!(
                        "collimated diameter_mm {} (more than 0)",
                        c.diameter_mm
                    ))
                }
            }
        }
    }
}

/// sin s の角の cos
fn cos_of(s: f64) -> f64 {
    (1.0 - s * s).max(1e-12).sqrt()
}

impl LightSource {
    /// 値の誤り
    pub fn check(&self) -> lensbench_core::Result<()> {
        let id = &self.id;
        if id.trim().is_empty() {
            return Err("source: the id is empty".into());
        }
        if let Some(r) = &self.catalog {
            for (k, set) in [
                ("spectrum", self.spectrum.is_some()),
                ("emission", self.emission.is_some()),
                ("from_beam", self.from_beam.is_some()),
            ] {
                if set {
                    let item = format!("{}:{}", r.vendor, r.part);
                    return Err(format!(
                        "source {id}: {k} comes from the catalog item {item} (leave out {k}, or copy the item and leave out catalog)"
                    )
                    .into());
                }
            }
        }
        match (self.power_w, &self.from_beam) {
            (Some(p), None) if p > 0.0 && p.is_finite() => {}
            (Some(p), None) => return Err(format!("source {id}: power_w {p} (more than 0)").into()),
            (None, Some(f)) => {
                if f.field == 0 {
                    return Err(format!("source {id}: from_beam field 0 (from 1)").into());
                }
                if !(f.loss_db >= 0.0 && f.loss_db.is_finite()) {
                    return Err(format!(
                        "source {id}: from_beam loss_db {} (0 or more)",
                        f.loss_db
                    )
                    .into());
                }
                if self.spectrum.is_some() {
                    return Err(format!(
                        "source {id}: a source with from_beam takes its spectrum from the beam (leave out spectrum)"
                    )
                    .into());
                }
                if !matches!(self.emission, Some(Emission::Fiber(_))) {
                    return Err(format!(
                        "source {id}: a source with from_beam is the end of a fiber (emission fiber)"
                    )
                    .into());
                }
            }
            _ => return Err(format!("source {id}: give one of power_w and from_beam").into()),
        }
        if let Some(s) = &self.spectrum {
            s.check().map_err(|e| format!("source {id}: {e}"))?;
        }
        if let Some(e) = &self.emission {
            e.check().map_err(|e| format!("source {id}: {e}"))?;
        }
        Ok(())
    }

    /// 光源の全パワー [W]。光束をつなぐ光源（`from_beam`）は、解析がつなぐ元の光束から解いた後にだけ持つ
    pub fn power(&self) -> lensbench_core::Result<f64> {
        self.power_w.ok_or_else(|| {
            format!(
                "source {}: the power from the beam isn't resolved (from_beam)",
                self.id
            )
            .into()
        })
    }

    /// ファイバーの端の遠視野の 1/e² の半角の sin（波長 l [µm]）。出方がファイバーでなければ None
    pub fn fiber_na(&self, l: f64) -> Option<f64> {
        match &self.emission {
            Some(Emission::Fiber(f)) => Some(Emission::fiber_na(f, l)),
            _ => None,
        }
    }

    /// システムの波長 waves [µm]・重み weights の点でのスペクトルの重み（和を 1 にする）
    pub fn spectral_weights(
        &self,
        waves: &[f64],
        weights: &[f64],
    ) -> lensbench_core::Result<Vec<f64>> {
        match &self.spectrum {
            Some(s) => s
                .weights(waves)
                .map_err(|e| format!("source {}: {e}", self.id).into()),
            None => normalize(weights.to_vec()).ok_or_else(|| {
                format!(
                    "source {}: the system wavelength weights are all zero",
                    self.id
                )
                .into()
            }),
        }
    }
}

/// 画素の大きさ（[`Sensor::pixel_um`]）: 正方形なら数 1 つ、長方形なら [x, y]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PixelPitch {
    Square(f64),
    Rect([f64; 2]),
}

/// 量子効率（[`Sensor::qe`]）: 波長によらない数か、表 `[[波長 µm, QE], …]`（間は線形の補間）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Qe {
    Flat(f64),
    Table(Vec<[f64; 2]>),
}

/// 検出器のセンサ（画素・量子効率・飽和・雑音・AD 変換）。検出器の種類が共通に持つ項目 `sensor`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sensor {
    /// 画素の大きさ [µm]（数か [x, y]）
    pub pixel_um: PixelPitch,
    /// 画素の数 [x, y]。センサの面は像面の頂点を中心にした 画素の大きさ × 数 の長方形
    pub pixels: [u32; 2],
    /// 量子効率（数か `[[波長 µm, QE], …]`）。表の波長の外の波長は誤り
    pub qe: Qe,
    /// 飽和の電子数 [e⁻]（0 か省略で飽和しない）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub full_well: f64,
    /// 読み出し雑音 [e⁻ rms]
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub read_noise: f64,
    /// AD 変換のビット数（0 か省略で丸めない。飽和 full_well が全幅）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub bits: u32,
    /// 画素の上のフィルタ（省略でモノクロ）。今は偏光子だけ（偏光センサ）。カラーのセンサはカタログの参照で色を選ぶ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<PixelFilter>,
}

/// センサの画素の上のフィルタ（[`Sensor::filter`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PixelFilter {
    /// 偏光子の並びと消光比。あればセンサの `qe` は画素の偏光子の透過軸に沿った直線偏光での QE（カタログの偏光センサと同じ）
    pub polarizer: PixelPolarizer,
}

/// 偏光センサの画素の偏光子（[`PixelFilter::polarizer`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PixelPolarizer {
    /// 2×2 の超画素の偏光子の透過軸の角度 [deg]（上の行の左・右、下の行の左・右）。光の来る側から見て、画像の x（行の向き、右）から
    /// y の逆（上）へ回る向きを正として測る
    pub layout: [f64; 4],
    /// 消光比（数か `[[波長 µm, 消光比], …]`。例 300 は 300:1）。省略で無限（理想の偏光子）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extinction: Option<Qe>,
}

impl PixelPolarizer {
    /// 波長 l [µm] の消光比（表の外は端の値、省略は無限）
    pub fn extinction_at(&self, l: f64) -> f64 {
        match &self.extinction {
            None => f64::INFINITY,
            Some(Qe::Flat(e)) => *e,
            Some(Qe::Table(t)) => interp(t, l).unwrap_or_else(|| {
                if t.first().is_some_and(|r| l < r[0]) {
                    t[0][1]
                } else {
                    t.last().map_or(f64::INFINITY, |r| r[1])
                }
            }),
        }
    }
}

impl Sensor {
    /// 画素の大きさ [mm]（x, y）
    pub fn pixel_mm(&self) -> [f64; 2] {
        match self.pixel_um {
            PixelPitch::Square(p) => [p * 1e-3; 2],
            PixelPitch::Rect([x, y]) => [x * 1e-3, y * 1e-3],
        }
    }

    /// センサの面の大きさ [mm]（x, y）
    pub fn size_mm(&self) -> [f64; 2] {
        let p = self.pixel_mm();
        [p[0] * self.pixels[0] as f64, p[1] * self.pixels[1] as f64]
    }

    /// 波長 l [µm] の、偏光していない光での量子効率（光量の計算は偏光の状態を持たないのでこちら）。偏光センサは
    /// 透過軸に沿った直線偏光での QE × (1 + 1/消光比) / 2
    pub fn qe_at(&self, l: f64) -> lensbench_core::Result<f64> {
        let q = self.qe_axis_at(l)?;
        Ok(match &self.filter {
            Some(f) => q * (1.0 + 1.0 / f.polarizer.extinction_at(l)) / 2.0,
            None => q,
        })
    }

    /// 波長 l [µm] の表の量子効率のまま（偏光センサは透過軸に沿った直線偏光での QE。画素ごとの偏光子の向きを扱う計算が使う）
    pub fn qe_axis_at(&self, l: f64) -> lensbench_core::Result<f64> {
        match &self.qe {
            Qe::Flat(q) => Ok(*q),
            Qe::Table(t) => interp(t, l)
                .ok_or_else(|| format!("sensor qe: wavelength {l} µm is outside the table").into()),
        }
    }

    /// 波長 l [µm] の光 1 J が作る電子の数（QE × λ / (h c)）
    pub fn electrons_per_joule(&self, l: f64) -> lensbench_core::Result<f64> {
        Ok(self.qe_at(l)? * l * 1e-6 / (PLANCK * LIGHT_SPEED))
    }

    /// [`Sensor::electrons_per_joule`] の、表の量子効率のまま（[`Sensor::qe_axis_at`]）の値。画素ごとの偏光子の向きを扱う計算が使う
    pub fn axis_electrons_per_joule(&self, l: f64) -> lensbench_core::Result<f64> {
        Ok(self.qe_axis_at(l)? * l * 1e-6 / (PLANCK * LIGHT_SPEED))
    }

    /// 届く光 l の電子の数の毎秒（波長ごとに QE × λ / (h c) を掛けて足す）
    pub fn electron_rate(&self, l: &DetectorLight) -> lensbench_core::Result<f64> {
        let mut e = 0.0;
        for (&um, &w) in l.waves_um.iter().zip(&l.power_w) {
            if w > 0.0 {
                e += w * self.electrons_per_joule(um)?;
            }
        }
        Ok(e)
    }

    /// 値の誤り
    pub fn check(&self) -> Result<(), String> {
        let p = self.pixel_mm();
        if !(p[0] > 0.0 && p[1] > 0.0 && p[0].is_finite() && p[1].is_finite()) {
            return Err("sensor pixel_um must be more than 0".into());
        }
        if self.pixels[0] == 0 || self.pixels[1] == 0 {
            return Err("sensor pixels must be 1 or more".into());
        }
        match &self.qe {
            Qe::Flat(q) if !(*q >= 0.0 && *q <= 1.0) => {
                return Err(format!("sensor qe {q} (0 to 1)"));
            }
            Qe::Flat(_) => {}
            Qe::Table(t) => {
                check_table(t, "sensor qe table")?;
                if let Some(r) = t.iter().find(|r| r[1] > 1.0) {
                    return Err(format!("sensor qe {} at {} µm (0 to 1)", r[1], r[0]));
                }
            }
        }
        if !(self.full_well >= 0.0 && self.full_well.is_finite()) {
            return Err(format!("sensor full_well {} (0 or more)", self.full_well));
        }
        if !(self.read_noise >= 0.0 && self.read_noise.is_finite()) {
            return Err(format!("sensor read_noise {} (0 or more)", self.read_noise));
        }
        if self.bits > 0 && self.full_well == 0.0 {
            return Err("sensor bits need full_well (the AD conversion range)".into());
        }
        if self.bits > 32 {
            return Err(format!("sensor bits {} (at most 32)", self.bits));
        }
        if let Some(f) = &self.filter {
            let p = &f.polarizer;
            if !p.layout.iter().all(|a| a.is_finite()) {
                return Err("sensor polarizer layout takes 4 finite angles".into());
            }
            match &p.extinction {
                Some(Qe::Flat(e)) if !(*e >= 1.0 && !e.is_nan()) => {
                    return Err(format!("sensor polarizer extinction {e} (1 or more)"));
                }
                Some(Qe::Table(t)) => {
                    check_table(t, "sensor polarizer extinction table")?;
                    if let Some(r) = t.iter().find(|r| r[1] < 1.0) {
                        return Err(format!(
                            "sensor polarizer extinction {} at {} µm (1 or more)",
                            r[1], r[0]
                        ));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// 画像の値の単位（検出器に共通）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageUnit {
    /// 電子数 [e⁻]（露光時間か露光の目標から）
    Electrons,
    /// 電子数の毎秒 [e⁻/s]（届く光があり、露光時間も目標も無いとき）
    ElectronsPerSecond,
    /// 相対の強度（届く光も露光の目標も無いとき）
    Relative,
}

impl ImageUnit {
    /// 結果に書く名前
    pub fn name(self) -> &'static str {
        match self {
            ImageUnit::Electrons => "e-",
            ImageUnit::ElectronsPerSecond => "e-/s",
            ImageUnit::Relative => "relative",
        }
    }
}

/// 露光の決め方。検出器の項目 `exposure_s`（露光時間 [s]）か `exposure_target_e`（目標の電子数 [e⁻]）のどちらか 1 つ。
/// 目標は 1 露光（1 フレーム）あたりの雑音なしの値で、どこで取るかは検出器が決める（多くは雑音なしの像の
/// 最大の画素）
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Exposure {
    /// どちらも無い（届く光があれば電子数の毎秒、無ければ相対の値）
    #[default]
    Rate,
    /// 露光時間 [s]
    Time(f64),
    /// 目標の電子数 [e⁻]
    Target(f64),
}

/// 決めた露光（[`Exposure::resolve`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Exposed {
    /// 画像の値 = 雑音なしの強度（検出器の決める単位）× scale
    pub scale: f64,
    pub unit: ImageUnit,
    /// 露光時間 [s]（与えたもの、目標から決めたもの。光が無ければ None）
    pub exposure_s: Option<f64>,
    /// どちらで決めたか（`time`・`target`。どちらも無ければ None）
    pub from: Option<&'static str>,
}

impl Exposure {
    /// 項目 `exposure_s`・`exposure_target_e` から（両方あれば誤り、値は 0 より大きい有限）
    pub fn from_keys(exposure_s: Option<f64>, target_e: Option<f64>) -> Result<Exposure, String> {
        match (exposure_s, target_e) {
            (Some(_), Some(_)) => Err("give only one of exposure_s and exposure_target_e".into()),
            (Some(t), None) if !(t > 0.0 && t.is_finite()) => {
                Err(format!("exposure_s {t} (more than 0)"))
            }
            (Some(t), None) => Ok(Exposure::Time(t)),
            (None, Some(e)) if !(e > 0.0 && e.is_finite()) => {
                Err(format!("exposure_target_e {e} (more than 0)"))
            }
            (None, Some(e)) => Ok(Exposure::Target(e)),
            (None, None) => Ok(Exposure::Rate),
        }
    }

    /// 目標がセンサの飽和（0 でないとき）を超えていれば注意の文
    pub fn note(&self, sensor: &Sensor) -> Option<String> {
        match *self {
            Exposure::Target(e) if sensor.full_well > 0.0 && e > sensor.full_well => Some(format!(
                "the exposure target {e} e- is above the full well {} e- of the sensor",
                sensor.full_well
            )),
            _ => None,
        }
    }

    /// 露光を決める。rate は雑音なしの強度 1 あたりの電子数の毎秒（届く光が無ければ None）、peak は目標を取る所の
    /// 雑音なしの強度（目標のときだけ呼ぶ）。目標は光が無くても電子数を決め、光があれば要る露光時間も出す
    pub fn resolve(
        &self,
        rate: Option<f64>,
        peak: impl FnOnce() -> f64,
    ) -> lensbench_core::Result<Exposed> {
        Ok(match (*self, rate) {
            (Exposure::Target(e), _) => {
                let p = peak();
                if !(p > 0.0 && p.is_finite()) {
                    return Err(format!(
                        "no light where the exposure target is taken ({p}); give exposure_s instead"
                    )
                    .into());
                }
                Exposed {
                    scale: e / p,
                    unit: ImageUnit::Electrons,
                    exposure_s: rate.map(|r| e / (p * r)),
                    from: Some("target"),
                }
            }
            (Exposure::Time(t), Some(r)) => Exposed {
                scale: r * t,
                unit: ImageUnit::Electrons,
                exposure_s: Some(t),
                from: Some("time"),
            },
            (Exposure::Rate, Some(r)) => Exposed {
                scale: r,
                unit: ImageUnit::ElectronsPerSecond,
                exposure_s: None,
                from: None,
            },
            (_, None) => Exposed {
                scale: 1.0,
                unit: ImageUnit::Relative,
                exposure_s: None,
                from: None,
            },
        })
    }
}

/// 組み込みの検出器の種類 `camera` の名前
pub const CAMERA: &str = "camera";

/// 検出器の種類 `camera` の項目（`"type"`・`"id"` のほか）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    /// センサ
    pub sensor: Sensor,
    /// 露光時間 [s]（省略で露光あたりの電子数は出さない）。`exposure_target_e` とどちらか 1 つ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure_s: Option<f64>,
    /// 露光の目標 [e⁻]: 最も明るい画素の 1 露光の電子数。要る露光時間を出す。`exposure_s` とどちらか 1 つ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure_target_e: Option<f64>,
}

/// 検出器の `sensor` の書き方: 値か、カタログのカメラの参照（[`crate::device_ref`]）
#[allow(dead_code)]
#[derive(JsonSchema)]
#[serde(untagged)]
enum SensorField {
    Value(Sensor),
    Catalog(crate::device_ref::SensorRef),
}

/// 検出器の種類 `camera` の項目のスキーマ（[`Camera`] の `sensor` にカタログの参照も書ける）
#[allow(dead_code)]
#[derive(JsonSchema)]
#[serde(deny_unknown_fields)]
struct CameraSchema {
    /// センサ（値か、カタログのカメラの参照 `{"catalog": {"vendor", "part"}, "mode", "channel"}`）
    sensor: SensorField,
    /// 露光時間 [s]（省略で露光あたりの電子数は出さない）。`exposure_target_e` とどちらか 1 つ
    #[serde(default)]
    exposure_s: Option<f64>,
    /// 露光の目標 [e⁻]: 最も明るい画素の 1 露光の電子数。要る露光時間を出す。`exposure_s` とどちらか 1 つ
    #[serde(default)]
    exposure_target_e: Option<f64>,
}

impl Camera {
    /// 検出器のブロックの項目から
    pub fn from_params(m: &Map<String, Value>) -> lensbench_core::Result<Camera> {
        let c: Camera = serde_json::from_value(Value::Object(m.clone()))
            .map_err(|e| Error::Invalid(e.to_string()))?;
        c.sensor.check()?;
        c.exposure()?;
        Ok(c)
    }

    /// 露光の決め方
    pub fn exposure(&self) -> Result<Exposure, String> {
        Exposure::from_keys(self.exposure_s, self.exposure_target_e)
    }
}

/// 検出器の種類 `camera`（[`crate::detectors`] の組み込みの種類）
pub(crate) fn camera_kind() -> crate::detectors::DetectorKind {
    crate::detectors::DetectorKind {
        name: CAMERA,
        doc: "カメラ: 像面のセンサ（画素・量子効率・飽和・雑音）。光量の通し計算（power-budget）に使う。最後のブロックか BS の口の先の並びの最後だけに置け、面は足さない",
        check: |m| Camera::from_params(m).map(|_| ()),
        schema: Some(|| serde_json::to_value(schemars::schema_for!(CameraSchema)).unwrap_or_default()),
    }
}

impl Project {
    /// 光源の誤り: id の空・重なり、値。光束の `source` が無い光源を指す
    pub fn check_sources(&self) -> lensbench_core::Result<()> {
        for (i, s) in self.sources.iter().enumerate() {
            s.check()?;
            if self.sources[..i].iter().any(|t| t.id == s.id) {
                return Err(format!("two or more sources with id {}", s.id).into());
            }
        }
        for b in &self.beams {
            if let Some(id) = &b.source {
                if !self.sources.iter().any(|s| s.id == *id) {
                    return Err(format!("beam {}: no source {id}", b.name).into());
                }
            }
        }
        for s in &self.sources {
            self.check_from_beam(s)?;
        }
        Ok(())
    }

    /// 光束をつなぐ光源の誤り: つなぐ元の光束が無い・その光源がファイバーでない・つなぎが輪になる
    fn check_from_beam(&self, s: &LightSource) -> lensbench_core::Result<()> {
        let mut seen = vec![s.id.as_str()];
        let mut cur = s;
        while let Some(f) = &cur.from_beam {
            let who = &cur.id;
            if self.beam(&f.beam).is_none() {
                return Err(format!("source {who}: from_beam: no beam {}", f.beam).into());
            }
            let up = self
                .beam_source(Some(&f.beam))
                .map_err(|e| format!("source {who}: from_beam: beam {}: {e}", f.beam))?;
            if !matches!(up.emission, Some(Emission::Fiber(_))) {
                return Err(format!(
                    "source {who}: from_beam: the source of beam {} ({}) must be the end of a fiber (emission fiber)",
                    f.beam, up.id
                )
                .into());
            }
            if seen.contains(&up.id.as_str()) {
                seen.push(&up.id);
                return Err(format!(
                    "the sources link the beams in a loop ({})",
                    seen.join(" → ")
                )
                .into());
            }
            seen.push(&up.id);
            cur = up;
        }
        Ok(())
    }

    /// 光束 beam（None は光束を選ばない系）の光源: 光束の `source`、省略なら光源が 1 つならそれ
    pub fn beam_source(&self, beam: Option<&str>) -> lensbench_core::Result<&LightSource> {
        let named = beam
            .and_then(|n| self.beam(n))
            .and_then(|b| b.source.as_deref());
        if let Some(id) = named {
            return self
                .sources
                .iter()
                .find(|s| s.id == id)
                .ok_or_else(|| format!("no source {id}").into());
        }
        match self.sources.as_slice() {
            [s] => Ok(s),
            [] => Err("the project has no sources (sources: [{\"id\": …, \"power_w\": …}])".into()),
            _ => {
                let ids: Vec<&str> = self.sources.iter().map(|s| s.id.as_str()).collect();
                let who = beam.map_or("the system".to_string(), |n| format!("beam {n}"));
                Err(format!(
                    "{who} has no source and the project has two or more ({}); give the beam a source",
                    ids.join(", ")
                )
                .into())
            }
        }
    }
}
