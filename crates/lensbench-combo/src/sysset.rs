//! 系の設定: 組合せの開口・視野・波長と重み・エイミング・物体距離・絞りの位置・アフォーカルなど。
//!
//! 値は [`Combo`] が持ち、[`Combo::project`] でプロジェクトファイル（lensbench-project）の項目にする。
//! 名前（serde）はプロジェクトファイルと同じ。

use lensbench_core::system::AfocalUnit;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::combo::{Combo, ElemKind, Pick};
use crate::fmt_num;
use crate::i18n::{tr, trf};

#[doc(hidden)]
pub mod diff;
mod pts;
pub use diff::SysDiff;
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
    /// プロジェクトの `fields.solve`。面の欄は `id:面`・`object`・`image`（[`SurfAt::text`]）で、読めない文字は
    /// そのまま書く（読むときに誤りになる）
    fn json(&self) -> Value {
        let at = |t: &str| {
            lensbench_project::SurfAt::parse(t)
                .ok()
                .and_then(|a| serde_json::to_value(a).ok())
                .unwrap_or_else(|| json!(t))
        };
        match self.cond {
            SolveCond::Position => json!({ "cond": "position", "surface": at(&self.s1) }),
            SolveCond::DirSum => {
                json!({ "cond": "dir_sum", "s1": at(&self.s1), "s2": at(&self.s2) })
            }
            SolveCond::DirDiff => {
                json!({ "cond": "dir_diff", "s1": at(&self.s1), "s2": at(&self.s2) })
            }
        }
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
        Combo::default().snap()
    }
}

impl Combo {
    /// 状態ごとに変えられる系の値
    pub fn snap(&self) -> SysSnap {
        SysSnap {
            aperture: self.sys.aperture,
            field_kind: self.sys.fields.kind,
            field_solve: self.field_solve.clone(),
            fields: self.fields().clone(),
            waves: self.sys.wavelengths.clone(),
            primary: self.sys.primary,
            object_distance: self.sys.object_distance,
            telecentric: self.sys.telecentric,
            aiming: self.sys.aiming,
            afocal: self.afocal(),
        }
    }

    /// [`Self::snap`] の値を当てる
    pub fn apply_snap(&mut self, s: &SysSnap) {
        self.sys.aperture = s.aperture;
        self.sys.fields.kind = s.field_kind;
        self.field_solve = s.field_solve.clone();
        self.set_fields(&s.fields);
        self.sys.wavelengths = s.waves.clone();
        self.sys.primary = s.primary;
        self.sys.object_distance = s.object_distance;
        self.sys.telecentric = s.telecentric;
        self.sys.aiming = s.aiming;
        self.set_afocal(s.afocal);
    }
}

/// プロジェクトの `aperture`（Float は値 0）
pub(crate) fn aperture_json(ap: &lensbench_project::ApertureSpec) -> Value {
    let value = match ap.kind {
        ApertureKind::Float => 0.0,
        _ => ap.value,
    };
    json!({ "type": ap.kind.key(), "value": value })
}

/// プロジェクトの `fields`
pub(crate) fn fields_json(kind: FieldKind, fields: &[FieldPt], solve: &FieldSolve) -> Value {
    let mut f = json!({
        "type": kind.key(),
        "points": fields.iter().map(|p| json!([p.x, p.y])).collect::<Vec<_>>(),
    });
    if fields.iter().any(|p| p.w != 1.0) {
        f["weights"] = json!(fields.iter().map(|p| p.w).collect::<Vec<_>>());
    }
    if fields.iter().any(FieldPt::has_vig) {
        f["vignetting"] = json!(fields.iter().map(|p| p.vig).collect::<Vec<_>>());
    }
    if kind == FieldKind::Solve {
        f["solve"] = solve.json();
    }
    f
}

/// 絞りがどこにあるか
#[derive(Debug, Clone, PartialEq)]
pub enum StopAt {
    /// 絞りの要素が無く、最初の要素の前に置く
    Lead,
    /// k 番目（0 始まり）の絞りの要素
    Pick(usize),
    /// 絞りの要素が 2 つ以上（系を作れない）
    Many(Vec<usize>),
}

impl Combo {
    pub fn stop_at(&self) -> StopAt {
        // 分岐の先も含めた全部の要素（[`Combo::all`] の順。分岐が無ければ並びの番号）
        let ks: Vec<usize> = self
            .all()
            .iter()
            .enumerate()
            .filter(|(_, l)| self.get(l).is_some_and(Pick::is_stop))
            .map(|(k, _)| k)
            .collect();
        match ks.as_slice() {
            [] => StopAt::Lead,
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

    /// プロジェクトの `aperture`
    pub fn aperture_json(&self) -> Value {
        aperture_json(&self.sys.aperture)
    }

    /// 視野の点（[`Combo::sys`] の `fields` の点・重み・ケラレ係数）
    pub fn fields(&self) -> Vec<FieldPt> {
        let f = &self.sys.fields;
        f.points
            .iter()
            .enumerate()
            .map(|(i, p)| FieldPt {
                vig: f.vignetting.get(i).copied().unwrap_or_default(),
                ..FieldPt::xyw(p[0], p[1], f.weights.get(i).copied().unwrap_or(1.0))
            })
            .collect()
    }

    /// 視野の点を置き換える
    pub fn set_fields(&mut self, pts: &[FieldPt]) {
        let f = &mut self.sys.fields;
        f.points = pts.iter().map(|p| [p.x, p.y]).collect();
        f.weights = if pts.iter().any(|p| p.w != 1.0) {
            pts.iter().map(|p| p.w).collect()
        } else {
            Vec::new()
        };
        f.vignetting = if pts.iter().any(FieldPt::has_vig) {
            pts.iter().map(|p| p.vig).collect()
        } else {
            Vec::new()
        };
    }

    /// 視野の種類
    pub fn field_kind(&self) -> FieldKind {
        self.sys.fields.kind
    }

    /// BS を通る順の透過 T・反射 R の並び（プロジェクトの `path`、打った文字のまま。足りない文字は BS の既定の口）
    pub fn path(&self) -> &str {
        self.sys.path.as_deref().unwrap_or_default()
    }

    pub fn set_path(&mut self, p: &str) {
        self.sys.path = (!p.is_empty()).then(|| p.to_string());
    }

    /// アフォーカルの単位（アフォーカルでなければ None）
    pub fn afocal(&self) -> Option<AfocalUnit> {
        self.sys.afocal.then_some(self.sys.afocal_unit)
    }

    pub fn set_afocal(&mut self, u: Option<AfocalUnit>) {
        self.sys.afocal = u.is_some();
        self.sys.afocal_unit = u.unwrap_or_default();
    }

    /// プロジェクトの `fields`
    pub fn fields_json(&self) -> Value {
        fields_json(self.field_kind(), &self.fields(), &self.field_solve)
    }

    /// プロジェクトの系の値（[`Combo::sys`] と視野・アフォーカル）を足す
    pub fn put_settings(&self, v: &mut Value) {
        let mut s = self.sys.clone();
        s.primary = s.primary.clamp(1, s.wavelengths.len().max(1));
        if s.object_distance.is_none() {
            s.telecentric = false;
        }
        s.glass_catalogs = s
            .glass_catalogs
            .iter()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
        if s.glass_catalogs.is_empty() {
            s.glass_catalogs = Combo::default().sys.glass_catalogs;
        }
        let norm = s.fields.norm;
        if let (Value::Object(o), Value::Object(to)) =
            (serde_json::to_value(&s).unwrap_or_default(), &mut *v)
        {
            for (k, x) in o {
                // 硝材カタログ・膜・マクロは後に（ブロックの後、[`Combo::project`]）
                if !matches!(
                    k.as_str(),
                    "blocks"
                        | "mechanics"
                        | "fields"
                        | "path"
                        | "glass_catalogs"
                        | "coatings"
                        | "coating_file"
                        | "macros"
                ) {
                    to.insert(k, x);
                }
            }
        }
        // 重み 1 の波長は重みを書かない
        v["wavelengths"] = json!(s
            .wavelengths
            .iter()
            .map(|w| if w.weight == 1.0 {
                json!({ "um": w.um })
            } else {
                json!({ "um": w.um, "weight": w.weight })
            })
            .collect::<Vec<_>>());
        v["aperture"] = self.aperture_json();
        v["fields"] = self.fields_json();
        if norm != lensbench_core::system::FieldNorm::Radial {
            v["fields"]["norm"] = json!(norm);
        }
        if let Some(f) = &self.finishes {
            v["finishes"] = f.clone();
        }
        v["glass_catalogs"] = json!(s.glass_catalogs);
    }

    /// 設定の一行の要約（開口・視野・波長・物体）
    pub fn settings_summary(&self) -> String {
        let ap = match self.sys.aperture.kind {
            ApertureKind::Epd => format!("EPD {} mm", fmt_num(self.sys.aperture.value)),
            ApertureKind::Float => format!(
                "{} {} mm",
                tr("Stop diameter"),
                fmt_num(2.0 * self.lead_semi())
            ),
            k => format!(
                "{} {}{}",
                k.label(),
                fmt_num(self.sys.aperture.value),
                k.unit()
            ),
        };
        let obj = match self.sys.object_distance {
            None => tr("Infinity").to_string(),
            Some(d) => format!("{} {} mm", tr("Object"), fmt_num(d)),
        };
        trf(
            "{} · {} {} points · {} wavelengths · {}",
            &[
                &ap,
                &self.sys.fields.kind.label(),
                &self.fields().len(),
                &self.sys.wavelengths.len(),
                &obj,
            ],
        )
    }

    /// 系を作れない設定の説明（作る前に画面で示す）
    pub fn settings_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(Err(e)) = self.detector.as_ref().map(|d| d.check()) {
            out.push(trf("Detector settings: {}", &[&e.to_string()]));
        }
        if self.sys.wavelengths.is_empty() {
            out.push(tr("No wavelengths").to_string());
        }
        if self.fields().is_empty() {
            out.push(tr("No fields").to_string());
        }
        if self.sys.object_distance.is_none() {
            if self.sys.aperture.kind.needs_finite() {
                out.push(tr("This aperture type needs a finite object").to_string());
            }
            if self.sys.fields.kind == FieldKind::ObjectHeight {
                out.push(tr("Object-height fields need a finite object").to_string());
            }
        }
        if self.sys.telecentric && self.sys.object_distance.is_some() {
            if self.sys.aiming != Aiming::Off {
                out.push(
                    tr("Ray aiming cannot be used with object-space telecentricity").to_string(),
                );
            }
            if !self.sys.aperture.kind.needs_finite() {
                out.push(
                    tr("Object-space telecentricity needs an object space NA or object cone angle aperture").to_string(),
                );
            }
        }
        if self.sys.fields.kind == FieldKind::Solve
            && (self.field_solve.s1.trim().is_empty()
                || (self.field_solve.cond != SolveCond::Position
                    && self.field_solve.s2.trim().is_empty()))
        {
            out.push(tr("Enter the surfaces for the field condition").to_string());
        }
        if let StopAt::Many(ks) = self.stop_at() {
            out.push(trf("{} stop elements (keep only one)", &[&ks.len()]));
        }
        out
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
