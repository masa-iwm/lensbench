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
pub use pts::{FieldPt, WavePt};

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
    pub aperture: ApertureKind,
    pub ap_value: f64,
    pub epd: f64,
    pub field_kind: FieldKind,
    pub field_solve: FieldSolve,
    pub fields: Vec<FieldPt>,
    pub waves: Vec<WavePt>,
    pub primary: usize,
    pub object_distance: Option<f64>,
    pub telecentric: bool,
    pub aiming: Aiming,
    pub afocal: Option<String>,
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
            aperture: self.aperture,
            ap_value: self.ap_value,
            epd: self.epd,
            field_kind: self.field_kind,
            field_solve: self.field_solve.clone(),
            fields: self.fields.clone(),
            waves: self.waves.clone(),
            primary: self.primary,
            object_distance: self.object_distance,
            telecentric: self.telecentric,
            aiming: self.aiming,
            afocal: self.afocal.clone(),
        }
    }

    /// 状態 n の系の値（状態で変えていない値は基本の値）。状態で系の値を持たなければ None
    pub fn state_snap(&self, n: &str) -> Option<SysSnap> {
        self.state_sys.get(n).map(|d| d.apply(&self.snap()))
    }

    /// 状態 n の系の値を s に（基本と違う値だけを持つ）
    pub fn set_state_snap(&mut self, n: &str, s: &SysSnap) {
        let d = SysDiff::of(&self.snap(), s);
        self.state_sys.insert(n.to_string(), d);
    }

    /// [`Self::snap`] の値を当てる
    pub fn apply_snap(&mut self, s: &SysSnap) {
        self.aperture = s.aperture;
        self.ap_value = s.ap_value;
        self.epd = s.epd;
        self.field_kind = s.field_kind;
        self.field_solve = s.field_solve.clone();
        self.fields = s.fields.clone();
        self.waves = s.waves.clone();
        self.primary = s.primary;
        self.object_distance = s.object_distance;
        self.telecentric = s.telecentric;
        self.aiming = s.aiming;
        self.afocal = s.afocal.clone();
    }

    /// 状態 n の系の値を基本と比べ、違う項目をプロジェクトの状態の `system` の形で返す
    pub fn state_project(&self, n: &str) -> serde_json::Map<String, Value> {
        let mut out = serde_json::Map::new();
        if let Some(s) = self.state_snap(n) {
            let mut a = json!({});
            self.put_settings(&mut a);
            let mut t = self.clone();
            t.apply_snap(&s);
            let mut b = json!({});
            t.put_settings(&mut b);
            for k in [
                "wavelengths",
                "primary",
                "aperture",
                "fields",
                "object_distance",
                "telecentric",
                "aiming",
                "afocal",
                "afocal_unit",
            ] {
                if a.get(k) == b.get(k) {
                    continue;
                }
                // 書かない項目は既定（無限遠・テレセントリックなし・エイミングなし・アフォーカルなし）
                let x = b.get(k).cloned().unwrap_or(match k {
                    "telecentric" => json!(false),
                    "aiming" => json!("off"),
                    "afocal" => json!(false),
                    "afocal_unit" => json!(lensbench_core::system::AfocalUnit::default()),
                    _ => Value::Null,
                });
                out.insert(k.into(), x);
            }
        }
        if let Some(p) = self.state_path.get(n) {
            let p: String = p
                .chars()
                .map(|c| c.to_ascii_uppercase())
                .filter(|c| matches!(c, 'T' | 'R'))
                .collect();
            let base: String = self.path.chars().map(|c| c.to_ascii_uppercase()).collect();
            if p != base {
                out.insert(
                    "path".into(),
                    if p.is_empty() { Value::Null } else { json!(p) },
                );
            }
        }
        if let Some(m) = self.state_more.get(n) {
            out.extend(m.clone());
        }
        out
    }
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
        let mut p = Pick::new(ElemKind::Stop);
        p.set_semi(self.epd / 2.0);
        p.set_air(self.stop_gap);
        self.picks.insert(0, p);
        Some(0)
    }

    /// プロジェクトの `aperture`
    pub fn aperture_json(&self) -> Value {
        let value = match self.aperture {
            ApertureKind::Epd => self.epd,
            ApertureKind::Float => 0.0,
            _ => self.ap_value,
        };
        json!({ "type": self.aperture.key(), "value": value })
    }

    /// プロジェクトの `fields`
    pub fn fields_json(&self) -> Value {
        let mut f = json!({
            "type": self.field_kind.key(),
            "points": self.fields.iter().map(|p| json!([p.x, p.y])).collect::<Vec<_>>(),
        });
        if self.fields.iter().any(|p| p.w != 1.0) {
            f["weights"] = json!(self.fields.iter().map(|p| p.w).collect::<Vec<_>>());
        }
        if self.fields.iter().any(FieldPt::has_vig) {
            f["vignetting"] = json!(self.fields.iter().map(|p| p.vig).collect::<Vec<_>>());
        }
        if self.field_kind == FieldKind::Solve {
            f["solve"] = self.field_solve.json();
        }
        f
    }

    /// プロジェクトの系の値（波長・開口・視野・物体距離・エイミング・アフォーカル）を足す
    pub fn put_settings(&self, v: &mut Value) {
        v["wavelengths"] = json!(self
            .waves
            .iter()
            .map(|w| if w.w == 1.0 {
                json!({ "um": w.um })
            } else {
                json!({ "um": w.um, "weight": w.w })
            })
            .collect::<Vec<_>>());
        v["primary"] = json!(self.primary.clamp(1, self.waves.len().max(1)));
        v["aperture"] = self.aperture_json();
        v["fields"] = self.fields_json();
        self.extra.put(v);
        if let Some(d) = self.object_distance {
            v["object_distance"] = json!(d);
            if self.telecentric {
                v["telecentric"] = json!(true);
            }
        }
        if self.aiming != Aiming::Off {
            v["aiming"] = json!(self.aiming.key());
        }
        if let Some(u) = self
            .afocal
            .as_deref()
            .and_then(|u| lensbench_core::system::AfocalUnit::from_code(&u.to_ascii_uppercase()))
        {
            v["afocal"] = json!(true);
            if u != lensbench_core::system::AfocalUnit::default() {
                v["afocal_unit"] = json!(u);
            }
        }
        if !self.floating_clip {
            v["floating_clip"] = json!(false);
        }
        if !self.mech_clip {
            v["mech_clip"] = json!(false);
        }
        let cats: Vec<&str> = self
            .glass_catalogs
            .iter()
            .map(|c| c.trim())
            .filter(|c| !c.is_empty())
            .collect();
        if !cats.is_empty() {
            v["glass_catalogs"] = json!(cats);
        }
    }

    /// 設定の一行の要約（開口・視野・波長・物体）
    pub fn settings_summary(&self) -> String {
        let ap = match self.aperture {
            ApertureKind::Epd => format!("EPD {} mm", fmt_num(self.epd)),
            ApertureKind::Float => format!("{} {} mm", tr("Stop diameter"), fmt_num(self.epd)),
            k => format!("{} {}{}", k.label(), fmt_num(self.ap_value), k.unit()),
        };
        let obj = match self.object_distance {
            None => tr("Infinity").to_string(),
            Some(d) => format!("{} {} mm", tr("Object"), fmt_num(d)),
        };
        trf(
            "{} · {} {} points · {} wavelengths · {}",
            &[
                &ap,
                &self.field_kind.label(),
                &self.fields.len(),
                &self.waves.len(),
                &obj,
            ],
        )
    }

    /// 系を作れない設定の説明（作る前に画面で示す）
    pub fn settings_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(Err(e)) = self.detector.as_ref().map(|d| d.block()) {
            out.push(trf("Detector settings: {}", &[&e]));
        }
        if self.waves.is_empty() {
            out.push(tr("No wavelengths").to_string());
        }
        if self.fields.is_empty() {
            out.push(tr("No fields").to_string());
        }
        if self.object_distance.is_none() {
            if self.aperture.needs_finite() {
                out.push(tr("This aperture type needs a finite object").to_string());
            }
            if self.field_kind == FieldKind::ObjectHeight {
                out.push(tr("Object-height fields need a finite object").to_string());
            }
        }
        if self.telecentric && self.object_distance.is_some() {
            if self.aiming != Aiming::Off {
                out.push(
                    tr("Ray aiming cannot be used with object-space telecentricity").to_string(),
                );
            }
            if !self.aperture.needs_finite() {
                out.push(
                    tr("Object-space telecentricity needs an object space NA or object cone angle aperture").to_string(),
                );
            }
        }
        if self.field_kind == FieldKind::Solve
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

/// プロジェクトの JSON の `afocal`・`afocal_unit` を、組合せの欄の単位の記号（`mr` など。アフォーカルでなければ None）に
pub fn afocal_code(v: &Value) -> Result<Option<String>, String> {
    if v.get("afocal") != Some(&Value::Bool(true)) {
        return Ok(None);
    }
    let u: lensbench_core::system::AfocalUnit = match v.get("afocal_unit") {
        Some(x) => serde_json::from_value(x.clone()).map_err(|e| format!("afocal_unit: {e}"))?,
        None => Default::default(),
    };
    Ok(Some(u.code().to_ascii_lowercase()))
}
