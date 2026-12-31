//! 系の設定の型（視野・開口・エイミング・座標系・近軸量・物体）

use super::*;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub enum FieldType {
    Angle,
    ObjH,
    ParH,
    RealH,
    /// 条件で定める視野: 視野の (x, y) が条件の目標値になる物体（有限なら物点、無限遠なら方向）を、
    /// 主波長の主光線で解く。実像高は `Solve(FieldCond::Position { surf: 像面 })` と同じ
    Solve(FieldCond),
}

/// 視野の種類（[`FieldType`] の条件を除いたもの。プロジェクトの `fields.type`・系ファイル版 2 の `field.type` の名前）。
/// JSON の名前は "angle"・"object_height"・"paraxial_image_height"・"real_image_height"・"solve"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(schemars::JsonSchema)]
pub enum FieldKind {
    /// 角度 [deg]
    #[default]
    Angle,
    /// 物体高 [mm]
    ObjectHeight,
    /// 近軸像高 [mm]
    ParaxialImageHeight,
    /// 実像高 [mm]
    RealImageHeight,
    /// 条件で定める視野（[`FieldType::Solve`]）
    Solve,
}

impl FieldType {
    /// OpticStudio の視野の種類の番号（.zmx の FTYP・マルチコンフィグの FLTP。0 角度、1 物体高、2 近軸像高、3 実像高）。
    /// 条件で定める視野は番号が無いので None
    pub fn os_code(self) -> Option<i64> {
        match self {
            FieldType::Angle => Some(0),
            FieldType::ObjH => Some(1),
            FieldType::ParH => Some(2),
            FieldType::RealH => Some(3),
            FieldType::Solve(_) => None,
        }
    }

    /// [`FieldType::os_code`] の逆（0〜3 のほかは None。経緯儀の角度 4 は読む側で角度にする）
    pub fn from_os_code(n: i64) -> Option<FieldType> {
        [
            FieldType::Angle,
            FieldType::ObjH,
            FieldType::ParH,
            FieldType::RealH,
        ]
        .into_iter()
        .find(|t| t.os_code() == Some(n))
    }
}

impl FieldKind {
    /// 視野の種類と条件
    pub fn of(t: FieldType) -> (FieldKind, Option<FieldCond>) {
        match t {
            FieldType::Angle => (FieldKind::Angle, None),
            FieldType::ObjH => (FieldKind::ObjectHeight, None),
            FieldType::ParH => (FieldKind::ParaxialImageHeight, None),
            FieldType::RealH => (FieldKind::RealImageHeight, None),
            FieldType::Solve(c) => (FieldKind::Solve, Some(c)),
        }
    }

    /// 条件のない種類の [`FieldType`]（Solve は None）
    pub fn plain(self) -> Option<FieldType> {
        match self {
            FieldKind::Angle => Some(FieldType::Angle),
            FieldKind::ObjectHeight => Some(FieldType::ObjH),
            FieldKind::ParaxialImageHeight => Some(FieldType::ParH),
            FieldKind::RealImageHeight => Some(FieldType::RealH),
            FieldKind::Solve => None,
        }
    }
}

/// 条件で定める視野の条件（主光線、局所座標）
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(tag = "cond", rename_all = "snake_case", deny_unknown_fields)]
pub enum FieldCond {
    /// 面 surf での位置 (x, y) = 視野の値（JSON の欄の名前は surface）
    Position {
        /// 面の番号
        #[serde(rename = "surface")]
        surf: usize,
    },
    /// 面 s1 と s2 での方向余弦 (l, m) の和 = 視野の値（法線入射で戻る主光線なら 0）
    DirSum {
        /// 1 つ目の面の番号
        s1: usize,
        /// 2 つ目の面の番号
        s2: usize,
    },
    /// 面 s1 と s2 での方向余弦 (l, m) の差（s1 − s2）= 視野の値
    DirDiff {
        /// 引かれる側の面の番号
        s1: usize,
        /// 引く側の面の番号
        s2: usize,
    },
}
/// 視野の正規化（瞳・視野の座標の 1 を何にとるか。.zmx の FTYP の 6 番目）。JSON の名前は "radial"・"rect"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(schemars::JsonSchema)]
pub enum FieldNorm {
    /// 半径（最も遠い視野が 1）
    #[default]
    Radial,
    /// 矩形（x・y の最大がそれぞれ 1）
    Rect,
}
/// 定義した視野以外の点のケラレ係数の求め方（[`System::vig_factors`]）
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub enum VigInterp {
    /// OpticStudio 2026 R1.01 と同じ（y だけの視野は r² で補間、ほかは L1 で最も近い視野の値。視野の間で段差になる）。
    /// OpticStudio と照合するとき
    #[serde(rename = "opticstudio")]
    OpticStudio,
    /// 連続（既定、2026-11-13 決定）: y だけの視野は r² で補間（外は最も外の視野の値。OpticStudio と同じ区間は
    /// 同じ値）、ほかは視野の点の Delaunay 三角形分割で線形、外側は凸包の縁の最も近い点の値
    #[default]
    #[serde(rename = "continuous")]
    Continuous,
}

/// 系の開口の種類。JSON の名前は "epd"・"fnum"・"na"・"float"・"pwfn"・"cone"
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub enum ApertureKind {
    /// 入射瞳径
    #[default]
    #[serde(rename = "epd")]
    Epd,
    /// 像側 F 値
    #[serde(rename = "fnum")]
    FNum,
    /// 物体側 NA
    #[serde(rename = "na")]
    Na,
    /// 絞り径（絞りの半直径）
    #[serde(rename = "float")]
    Float,
    /// 近軸作動 F 値
    #[serde(rename = "pwfn")]
    Pwfn,
    /// 物体側コーン角
    #[serde(rename = "cone")]
    Cone,
}

impl ApertureKind {
    /// OpticStudio の開口の種類の番号（.zmx・マルチコンフィグの SATP。0 入射瞳径、1 像側 F 値、2 物体側 NA、3 絞り径、
    /// 4 近軸作動 F 値、5 物体側の開き角）
    pub fn os_code(self) -> i64 {
        match self {
            ApertureKind::Epd => 0,
            ApertureKind::FNum => 1,
            ApertureKind::Na => 2,
            ApertureKind::Float => 3,
            ApertureKind::Pwfn => 4,
            ApertureKind::Cone => 5,
        }
    }

    /// [`ApertureKind::os_code`] の逆（番号が 0〜5 でなければ None）
    pub fn from_os_code(n: i64) -> Option<ApertureKind> {
        [
            ApertureKind::Epd,
            ApertureKind::FNum,
            ApertureKind::Na,
            ApertureKind::Float,
            ApertureKind::Pwfn,
            ApertureKind::Cone,
        ]
        .into_iter()
        .find(|k| k.os_code() == n)
    }
}
/// アフォーカル像空間の角度の単位（.zmx の UNIT の値の 6 番目、OpticStudio の Afocal Mode Units）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(schemars::JsonSchema)]
pub enum AfocalUnit {
    Microradians,
    #[default]
    Milliradians,
    Radians,
    ArcSeconds,
    ArcMinutes,
    Degrees,
}

impl AfocalUnit {
    const ALL: [AfocalUnit; 6] = [
        AfocalUnit::Microradians,
        AfocalUnit::Milliradians,
        AfocalUnit::Radians,
        AfocalUnit::ArcSeconds,
        AfocalUnit::ArcMinutes,
        AfocalUnit::Degrees,
    ];
    /// 1 単位あたりのラジアン
    pub fn radians(self) -> f64 {
        match self {
            AfocalUnit::Microradians => 1e-6,
            AfocalUnit::Milliradians => 1e-3,
            AfocalUnit::Radians => 1.0,
            AfocalUnit::ArcSeconds => std::f64::consts::PI / 648_000.0,
            AfocalUnit::ArcMinutes => std::f64::consts::PI / 10_800.0,
            AfocalUnit::Degrees => std::f64::consts::PI / 180.0,
        }
    }
    /// 名前 [`Self::label`] から
    pub fn from_label(c: &str) -> Option<AfocalUnit> {
        AfocalUnit::ALL.into_iter().find(|u| u.label() == c)
    }
    /// .zmx の UNIT 行の記号（UR・MR・RR・AS・AM・DG）
    pub fn code(self) -> &'static str {
        match self {
            AfocalUnit::Microradians => "UR",
            AfocalUnit::Milliradians => "MR",
            AfocalUnit::Radians => "RR",
            AfocalUnit::ArcSeconds => "AS",
            AfocalUnit::ArcMinutes => "AM",
            AfocalUnit::Degrees => "DG",
        }
    }
    pub fn from_code(c: &str) -> Option<AfocalUnit> {
        (AfocalUnit::ALL.into_iter()).find(|u| u.code().eq_ignore_ascii_case(c))
    }
    /// 表示の名前（urad・mrad・rad・arcsec・arcmin・deg）
    pub fn label(self) -> &'static str {
        match self {
            AfocalUnit::Microradians => "urad",
            AfocalUnit::Milliradians => "mrad",
            AfocalUnit::Radians => "rad",
            AfocalUnit::ArcSeconds => "arcsec",
            AfocalUnit::ArcMinutes => "arcmin",
            AfocalUnit::Degrees => "deg",
        }
    }
}

/// 光線エイミング。JSON の名前は "off"・"paraxial"・"real"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(schemars::JsonSchema)]
pub enum Aiming {
    /// なし
    #[default]
    Off,
    /// 近軸
    Paraxial,
    /// 実光線
    Real,
}

impl Aiming {
    /// OpticStudio の番号（0 なし・1 近軸・2 実光線）
    pub fn os_code(self) -> i64 {
        match self {
            Aiming::Off => 0,
            Aiming::Paraxial => 1,
            Aiming::Real => 2,
        }
    }

    /// 番号 n から（1 近軸・2 実光線、それ以外はなし）
    pub fn from_os_code(n: i64) -> Aiming {
        match n {
            1 => Aiming::Paraxial,
            2 => Aiming::Real,
            _ => Aiming::Off,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct Field {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub vdx: f64,
    pub vdy: f64,
    pub vcx: f64,
    pub vcy: f64,
    pub van: f64,
}

impl Field {
    pub fn xy(x: f64, y: f64) -> Field {
        Field {
            x,
            y,
            w: 1.0,
            vdx: 0.0,
            vdy: 0.0,
            vcx: 0.0,
            vcy: 0.0,
            van: 0.0,
        }
    }
}

/// 面の座標系（原点、列が軸の回転行列）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub o: V3,
    pub r: M3,
}

/// 局所座標の間の変換 q = r · p + t。`shift` は r が単位行列で t = (0, 0, shift) のとき（共軸の面の間）
#[derive(Debug, Clone, Copy)]
pub struct Rel {
    pub r: M3,
    pub t: V3,
    pub shift: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Frames {
    /// 面ごと（無視する面と、無限遠の物体面は None）
    pub surf: Arc<Vec<Option<Frame>>>,
    /// 面ごとの、直前の有効な面の局所座標からこの面の局所座標への変換（追跡の内側で大域座標を経ずに進むため）
    pub rel: Arc<Vec<Option<Rel>>>,
    /// 面 1 の変換の前の座標系（入射瞳を測る物体空間の軸）
    pub obj: Frame,
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Paraxial {
    pub enpp: f64,
    pub epd: f64,
    pub efl: f64,
    pub expp: f64,
    pub expd: f64,
    pub stop: usize,
    pub stop_radius: f64,
    pub u_obj: Option<f64>,
    pub marginal: (Vec<f64>, Vec<f64>),
    pub chief: (Vec<f64>, Vec<f64>),
    pub chief_image_per_unit: f64,
    /// 主光線の近軸像面（マージナル光線の高さが 0 の面）での高さ。近軸像高の視野はこの面で決める（OpticStudio と同じ）
    pub chief_parimage_per_unit: f64,
    pub wfno: f64,
    pub isfn: f64,
    pub pmag: f64,
}

/// 物体: 無限遠なら物体空間の単位方向、有限なら物体面上の点 (x, y)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ObjSpec {
    Dir(V3),
    Point([f64; 2]),
}

/// 光線エイミングの瞳のずれ・圧縮（[`super::Prescription::aim_pupil`]）。追跡には使わない
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Default,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub struct AimPupil {
    /// 瞳のずれ x・y・z（レンズ単位）
    #[serde(default)]
    pub shift: [f64; 3],
    /// 瞳の圧縮 x・y
    #[serde(default)]
    pub compress: [f64; 2],
    /// ずれを視野で倍率する（Scale Pupil Shift Factors By Field）
    #[serde(default)]
    pub scale_by_field: bool,
    /// ずれを自動で求める（Automatic pupil shifting）。None は書いていない（.zmx に書くときは 1）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_shift: Option<bool>,
}

impl AimPupil {
    pub fn is_default(&self) -> bool {
        *self == AimPupil::default()
    }

    /// マルチコンフィグの行の値（0〜2 ずれ x・y・z、3・4 圧縮 x・y）
    pub fn value(&self, i: u8) -> f64 {
        match i {
            0..=2 => self.shift[i as usize],
            _ => self.compress[(i as usize - 3).min(1)],
        }
    }

    pub fn set(&mut self, i: u8, v: f64) {
        match i {
            0..=2 => self.shift[i as usize] = v,
            _ => self.compress[(i as usize - 3).min(1)] = v,
        }
    }
}

/// ガラス置換のテンプレート（OpticStudio の Glass Substitution Template、.zmx の GSTD）。最適化のガラスの置き換えの候補の
/// 絞り込みに使う（lensbench-design の `glass_sub`）。並びは GSTD と同じで、OpticStudio 2026 R1.01 で 1 欄ずつ確かめた
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(default)]
pub struct GlassTemplate {
    /// テンプレートを使う（GSTD の 1 番目）
    pub enabled: bool,
    /// 上限: 相対価格・耐候性 CR・耐汚染性 FR・耐酸性 SR・耐アルカリ性 AR・耐リン酸塩性 PR（2〜7 番目）
    pub max: [f64; 6],
    /// 値の無いガラスを除く（Exclude Glasses With Incomplete Data、8 番目）
    pub exclude_incomplete: bool,
    /// 使ってよい状態: 標準・推奨・廃止・特殊（9〜12 番目。溶解は選べず、テンプレートを使うといつも除く）
    pub status: [bool; 4],
    /// 上限を確かめる性質（相対価格・CR・FR・SR・AR・PR、13〜18 番目）。上限が 0 以下なら確かめない
    pub check: [bool; 6],
}

impl Default for GlassTemplate {
    fn default() -> GlassTemplate {
        GlassTemplate {
            enabled: false,
            max: [100.0; 6],
            exclude_incomplete: false,
            status: [true, true, false, false],
            check: [true; 6],
        }
    }
}

impl GlassTemplate {
    pub fn is_default(&self) -> bool {
        *self == GlassTemplate::default()
    }
}

/// 系の入射偏光（OpticStudio の System Explorer の Polarization、.zmx の POLS）: 膜・偏光を入れる解析（MTF・PSF・相対照度の
/// `polarization`）の入射の偏光。既定は偏光なし（光線に垂直な面の正規直交の 2 つの偏光の平均）
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct InputPolarization {
    /// 偏光なし（true なら jx・jy・位相は使わない）
    #[serde(default = "yes")]
    pub unpolarized: bool,
    /// 電場の x・y の振幅（正規化しない。強度をそろえて使う）
    #[serde(default)]
    pub jx: f64,
    /// 電場の y の振幅（省略は 1）
    #[serde(default = "one")]
    pub jy: f64,
    /// x・y の位相 [deg]
    #[serde(default)]
    pub phase_x: f64,
    /// y の位相 [deg]
    #[serde(default)]
    pub phase_y: f64,
}

fn yes() -> bool {
    true
}

fn one() -> f64 {
    1.0
}

impl Default for InputPolarization {
    fn default() -> InputPolarization {
        InputPolarization {
            unpolarized: true,
            jx: 0.0,
            jy: 1.0,
            phase_x: 0.0,
            phase_y: 0.0,
        }
    }
}

impl InputPolarization {
    pub fn is_default(&self) -> bool {
        *self == InputPolarization::default()
    }

    /// 入射の偏光 (Ex, Ey)（偏光なしは None）
    pub fn jones(&self) -> Option<[crate::coating::C64; 2]> {
        use crate::coating::C64;
        (!self.unpolarized).then(|| {
            [
                C64::from_polar(self.jx, self.phase_x.to_radians()),
                C64::from_polar(self.jy, self.phase_y.to_radians()),
            ]
        })
    }

    /// マルチコンフィグの行の値（0 偏光なし（1 か 0）、1・2 振幅 x・y、3・4 位相 x・y）
    pub fn value(&self, i: u8) -> f64 {
        match i {
            0 => self.unpolarized as u8 as f64,
            1 => self.jx,
            2 => self.jy,
            3 => self.phase_x,
            _ => self.phase_y,
        }
    }

    pub fn set(&mut self, i: u8, v: f64) {
        match i {
            0 => self.unpolarized = v != 0.0,
            1 => self.jx = v,
            2 => self.jy = v,
            3 => self.phase_x = v,
            _ => self.phase_y = v,
        }
    }
}
