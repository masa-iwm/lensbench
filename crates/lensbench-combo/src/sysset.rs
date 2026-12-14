//! 系の設定: 組合せの開口・視野・波長と重み・エイミング・物体距離・絞りの位置・アフォーカルなど。
//!
//! 値は [`Combo`] が持ち、[`Combo::project`] でプロジェクトファイル（lensbench-project）の項目にする。
//! 名前（serde）はプロジェクトファイルと同じ。

use crate::sys_parts::SysParts;
use lensbench_core::system::AfocalUnit;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[cfg(feature = "combination")]
use crate::combo::Combo;
#[cfg(feature = "combination")]
use crate::combo::{ElemKind, Pick};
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
            SolveCond::DirSum => tr("Sum of direction cosines at 2 surfaces"),
            SolveCond::DirDiff => tr("Difference of direction cosines at 2 surfaces"),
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

/// 状態ごとに変えられる系の値（プロジェクトの状態の `system`）。絞りの位置・硝材カタログは全部の状態で共通
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SysSnap {
    pub aperture: lensbench_project::ApertureSpec,
    pub field_kind: FieldKind,
    pub field_solve: FieldSolve,
    pub fields: Vec<FieldPt>,
    pub waves: Vec<Wave>,
    pub primary: usize,
    pub object_distance: Option<f64>,
    pub telecentric: bool,
    pub aiming: Aiming,
    pub afocal: Option<lensbench_core::system::AfocalUnit>,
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
    /// k 番目（[`Combo::all`] の順、0 始まり）の絞りの要素
    Pick(usize),
    /// 今の経路に絞りの要素が 2 つ以上（系を作れない）
    Many(Vec<usize>),
    /// 絞りの要素はほかの経路（BS の別の腕）にだけあり、今の経路に無い（系を作れない）
    Off,
}

#[cfg(feature = "combination")]
impl Combo {
    pub fn stop_at(&self) -> StopAt {
        // 今の経路が通る要素（往復で 2 度通る要素は 1 つ）。番号は分岐の先も含めた [`Combo::all`] の順。展開と同じく、
        // 面を絞りにした要素（stop: i）があればそれを数え（絞りの要素は絞りでない面になる）、無ければ絞りの要素を数える
        // 経路は今の状態のもの（状態が `system.path` を持てばそれ、無ければ基本の経路。系を組むときと同じ）
        let all = self.all();
        let path = self.active_state().and_then(|n| self.state_path(n));
        let mut on_path: Vec<usize> = Vec::new();
        for st in self.chain_on(path.as_deref().unwrap_or(self.path())) {
            if let Some(k) = all.iter().position(|l| *l == st.loc) {
                if !on_path.contains(&k) {
                    on_path.push(k);
                }
            }
        }
        on_path.sort_unstable();
        let of = |f: &dyn Fn(&Pick) -> bool| -> Vec<usize> {
            on_path
                .iter()
                .copied()
                .filter(|&k| self.get(&all[k]).is_some_and(f))
                .collect()
        };
        let ops = of(&|p| p.stop().is_some());
        let ks = if ops.is_empty() {
            of(&Pick::is_stop)
        } else {
            ops
        };
        match ks.as_slice() {
            [] if self.lead_stop() => StopAt::Lead,
            [] => StopAt::Off,
            [k] => StopAt::Pick(*k),
            _ => StopAt::Many(ks),
        }
    }

    /// 前に自動で置いている絞りを、並びの先頭の「絞り」の要素にする（間隔・径はそのまま）
    pub fn make_stop_element(&mut self) -> Option<usize> {
        if !self.lead_stop() {
            return None;
        }
        // 前の絞りのブロックと後の空気をそのまま要素に（開口の形・空気の媒質も落とさない）
        let mut p = Pick::new(ElemKind::Stop);
        p.set_block(self.lead_stop.clone());
        p.set_semi(self.lead_semi());
        p.after = vec![self.stop_air.clone()];
        self.picks.insert(0, p);
        Some(0)
    }
}

/// プロジェクトの JSON の `afocal`・`afocal_unit` の単位（アフォーカルでなければ None）
pub fn afocal_of(v: &Value) -> Result<Option<lensbench_core::system::AfocalUnit>, String> {
    if v.get("afocal") != Some(&Value::Bool(true)) {
        return Ok(None);
    }
    match v.get("afocal_unit") {
        Some(x) => serde_json::from_value(x.clone())
            .map_err(|e| format!("afocal_unit: {e}"))
            .map(Some),
        None => Ok(Some(Default::default())),
    }
}
