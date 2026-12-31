//! 系の設定: 文書の開口・視野・波長と重み・エイミング・物体距離・絞りの位置・アフォーカルなど。
//!
//! 値はプロジェクトファイル（lensbench-project）の項目で、名前（serde）はプロジェクトファイルと同じ。

use crate::sys_parts::SysParts;
use lensbench_core::projection::Projection;
use lensbench_core::system::AfocalUnit;
use serde::{Deserialize, Serialize};

use crate::i18n::tr;

#[doc(hidden)]
pub mod diff;
mod pts;
pub use diff::SysDiff;
use lensbench_project::FieldSolveSpec;
pub use lensbench_project::Wave;
pub use pts::FieldPt;

/// 開口・視野の種類・エイミング（core の型。名前はプロジェクトファイルと同じ）
pub use lensbench_core::system::{Aiming, ApertureKind, FieldKind};

/// 画面で選ぶ種類（並びと表示の名前・プロジェクトの JSON の名前）
pub trait Choice: Sized + Copy + 'static {
    const ALL: &'static [Self];
    fn label(self) -> &'static str;
    fn key(self) -> &'static str;
}

impl Choice for ApertureKind {
    const ALL: &'static [Self] = &[
        ApertureKind::Epd,
        ApertureKind::FNum,
        ApertureKind::Na,
        ApertureKind::Float,
        ApertureKind::Pwfn,
        ApertureKind::Cone,
    ];
    fn label(self) -> &'static str {
        match self {
            ApertureKind::Epd => tr("Entrance pupil diameter"),
            ApertureKind::FNum => tr("Image space F/#"),
            ApertureKind::Na => tr("Object space NA"),
            ApertureKind::Float => tr("Float by stop size"),
            ApertureKind::Pwfn => tr("Paraxial working F/#"),
            ApertureKind::Cone => tr("Object cone angle"),
        }
    }
    fn key(self) -> &'static str {
        match self {
            ApertureKind::Epd => "epd",
            ApertureKind::FNum => "fnum",
            ApertureKind::Na => "na",
            ApertureKind::Float => "float",
            ApertureKind::Pwfn => "pwfn",
            ApertureKind::Cone => "cone",
        }
    }
}

/// 開口の種類の欄の決まり
pub trait ApertureField {
    /// 値を入れる種類か（EPD は入射瞳径、Float は絞りの径で、どちらも「絞りの径」の欄）
    fn has_value(self) -> bool;
    /// 種類を変えたときの初めの値
    fn initial(self) -> f64;
    fn unit(self) -> &'static str;
    /// 物体が無限遠では使えない
    fn needs_finite(self) -> bool;
}

impl ApertureField for ApertureKind {
    fn has_value(self) -> bool {
        !matches!(self, ApertureKind::Epd | ApertureKind::Float)
    }
    fn initial(self) -> f64 {
        match self {
            ApertureKind::FNum | ApertureKind::Pwfn => 5.0,
            ApertureKind::Na => 0.1,
            ApertureKind::Cone => 5.0,
            ApertureKind::Epd | ApertureKind::Float => 0.0,
        }
    }
    fn unit(self) -> &'static str {
        match self {
            ApertureKind::Cone => "°",
            _ => "",
        }
    }
    fn needs_finite(self) -> bool {
        matches!(self, ApertureKind::Na | ApertureKind::Cone)
    }
}

impl Choice for FieldKind {
    const ALL: &'static [Self] = &[
        FieldKind::Angle,
        FieldKind::ObjectHeight,
        FieldKind::ParaxialImageHeight,
        FieldKind::RealImageHeight,
        FieldKind::Solve,
    ];
    fn label(self) -> &'static str {
        match self {
            FieldKind::Angle => tr("Angle"),
            FieldKind::ObjectHeight => tr("Object height"),
            FieldKind::ParaxialImageHeight => tr("Paraxial image height"),
            FieldKind::RealImageHeight => tr("Real image height"),
            FieldKind::Solve => tr("Field by condition (solve)"),
        }
    }
    fn key(self) -> &'static str {
        match self {
            FieldKind::Angle => "angle",
            FieldKind::ObjectHeight => "object_height",
            FieldKind::ParaxialImageHeight => "paraxial_image_height",
            FieldKind::RealImageHeight => "real_image_height",
            FieldKind::Solve => "solve",
        }
    }
}

/// 視野の種類の名前。近軸像高には、f tan θ でない射影方式が付く
pub fn field_kind_label(k: FieldKind, p: &Projection) -> &'static str {
    match k {
        FieldKind::ParaxialImageHeight => tr(p.image_height_name()),
        k => k.label(),
    }
}

/// 視野の値の単位
pub fn field_unit(k: FieldKind) -> &'static str {
    match k {
        FieldKind::Angle => "°",
        FieldKind::Solve => "",
        _ => " mm",
    }
}

impl Choice for Aiming {
    const ALL: &'static [Self] = &[Aiming::Off, Aiming::Paraxial, Aiming::Real];
    fn label(self) -> &'static str {
        match self {
            Aiming::Off => tr("Off"),
            Aiming::Paraxial => tr("Paraxial"),
            Aiming::Real => tr("Real"),
        }
    }
    fn key(self) -> &'static str {
        match self {
            Aiming::Off => "off",
            Aiming::Paraxial => "paraxial",
            Aiming::Real => "real",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SolveCond {
    /// 面での主光線の位置
    #[default]
    Position,
    /// 2 面での方向余弦の和
    DirSum,
    /// 2 面での方向余弦の差
    DirDiff,
}

impl SolveCond {
    pub const ALL: [SolveCond; 3] = [SolveCond::Position, SolveCond::DirSum, SolveCond::DirDiff];
    pub fn label(self) -> &'static str {
        match self {
            SolveCond::Position => tr("Position at a surface"),
            SolveCond::DirSum => tr("Direction cosines: sum"),
            SolveCond::DirDiff => tr("Direction cosines: difference"),
        }
    }
}

/// 条件で定める視野の条件と面（番号か名前）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FieldSolve {
    pub cond: SolveCond,
    pub s1: String,
    pub s2: String,
}

impl FieldSolve {
    /// プロジェクトの `fields.solve`。面の欄は `id:面`・`object`・`image`（[`SurfAt::text`]）。読めない文字は誤り
    pub fn spec(&self) -> Result<FieldSolveSpec, String> {
        let at = |t: &str| {
            lensbench_project::SurfAt::parse(t).map_err(|e| format!("fields.solve {t:?}: {e}"))
        };
        Ok(match self.cond {
            SolveCond::Position => FieldSolveSpec::Position {
                surface: at(&self.s1)?,
            },
            SolveCond::DirSum => FieldSolveSpec::DirSum {
                s1: at(&self.s1)?,
                s2: at(&self.s2)?,
            },
            SolveCond::DirDiff => FieldSolveSpec::DirDiff {
                s1: at(&self.s1)?,
                s2: at(&self.s2)?,
            },
        })
    }
}

pub const AFOCAL_UNITS: [AfocalUnit; 6] = [
    AfocalUnit::Microradians,
    AfocalUnit::Milliradians,
    AfocalUnit::Radians,
    AfocalUnit::ArcSeconds,
    AfocalUnit::ArcMinutes,
    AfocalUnit::Degrees,
];

/// 状態ごとに変えられる系の値（プロジェクトの状態の `system`）。絞りの位置・ガラスカタログは全部の状態で共通
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SysSnap {
    pub aperture: lensbench_project::ApertureSpec,
    /// 瞳の振幅の分布
    pub apodization: lensbench_core::pupil::Apodization,
    pub field_kind: FieldKind,
    pub field_solve: FieldSolve,
    pub fields: Vec<FieldPt>,
    pub waves: Vec<Wave>,
    pub primary: usize,
    pub object_distance: Option<f64>,
    pub telecentric: bool,
    pub aiming: Aiming,
    pub afocal: Option<lensbench_core::system::AfocalUnit>,
    /// 温度・気圧と、屈折率をそれに合わせるか
    pub environment: lensbench_project::Environment,
}

impl Default for SysSnap {
    fn default() -> Self {
        crate::sys_doc::SysDoc::blank().snap()
    }
}

/// 絞りがどこにあるか（今の状態の経路の上で。展開と同じく、BS の腕ごとに別の絞りを置ける）
#[derive(Debug, Clone, PartialEq)]
pub enum StopAt {
    /// 絞りの要素が無く、最初の要素の前に置く
    Lead,
    /// k 番目（経路の行の順、0 始まり）の絞りの要素
    Pick(usize),
    /// 今の経路に絞りの要素が 2 つ以上（系を作れない）
    Many(Vec<usize>),
    /// 絞りの要素はほかの経路（BS の別の腕）にだけあり、今の経路に無い（系を作れない）
    Off,
}
