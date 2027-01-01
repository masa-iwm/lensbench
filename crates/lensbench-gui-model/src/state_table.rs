//! 組合せの状態の表（OpticStudio のマルチコンフィグのエディタに当たる表）。列 = 基本と状態（構成）、行 = 状態で変えられる値:
//! 系の値（波長・波長の重み・主波長・開口の種類と値・視野の種類・視野・物体距離）、要素の ON/OFF・後の空気・偏心と傾き・
//! .zmx の取り込みの構成・群の移動・BS の経路、要素の面の値（曲率半径・厚さ・円錐係数・非球面係数・半直径・無視・材料・モデルガラスの nd など、
//! 状態の面の上書き）。状態の列のセルを変えるとその状態の値になり、右クリックの「基本の値に戻す」で
//! 外れる。行は「+ 行」で足し（面の行は面の表の右クリックと、プロパティの値の横の印からも）、行の名前の右クリックで消す。構成（状態）は列の見出しの
//! 右クリックで写して足す・名前を変える・消す

pub use lensbench_docedit::names::{field_label, SysQ, PLACE};
use lensbench_docedit::selection::Pick;
use lensbench_docedit::sys_parts::SysParts;

use serde_json::{json, Value};
use std::collections::HashMap;

use lensbench_docedit::face_items::CB_FIELD;
use lensbench_docedit::sysset::{ApertureField, ApertureKind, Choice, FieldKind, SysSnap};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::num::Step;

pub mod add;
mod cells;
mod edits;
mod faces;
mod pick_ops;
pub mod picks;
mod read;
mod sheet;
mod stages;
mod sys_faces;
mod types;
mod view;
pub use edits::{EditOps, McEdit};
pub use faces::face_items;
pub use read::{McDoc, McElem, McRead};
pub use sheet::{check, Act, CellMenu, Done, McSheet, PartChoice, Parts, Row, Source};
pub use stages::stage_ranges;
pub use sys_faces::{FaceIndex, FaceSigns, SysFaces};
pub use types::{TypeEdits, TypesSaid};
pub use view::{about, rename_state_ops, row_mark, stateless, View};

/// 要素の面の値（マルチコンフィグの面の行）。面は要素の面のうち座標ブレークを除いた番号、field は面の値の名前
/// （[`lensbench_core::edit::SURF_FIELDS`]）、idx は並びの値（asph）の何番目か
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Face {
    /// 要素のブロックの id
    pub id: Id,
    pub surf: usize,
    pub field: String,
    pub idx: Option<usize>,
}

/// 面の行にできる値（名前・並びか）
pub const FACE_FIELDS: &[(&str, bool)] = &[
    ("r", false),
    ("t", false),
    ("k", false),
    ("asph", true),
    ("zern_coef", true),
    ("zern_norm", false),
    ("bic_cx", false),
    ("bic_kx", false),
    ("xy_coef", true),
    ("xy_norm", false),
    ("grating_lines", false),
    ("grating_order", false),
    ("binary1_order", false),
    ("binary1_norm", false),
    ("binary1_coef", true),
    ("binary2_order", false),
    ("err_on", false),
    ("err_size", false),
    ("err_scale", false),
    ("err_angle", false),
    ("semi", false),
    ("ignore", false),
    ("material", false),
    ("nd", false),
    ("vd", false),
    ("dpgf", false),
    ("coating", false),
    ("aperture", false),
];

/// 行の値を持つ要素（ブロックの id）。要素を足しても消しても同じ要素を指す
pub type Id = String;

/// 表の 1 行が指す値（足した行の鍵として保存・別のスレッドへの受け渡しもできる）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Item {
    Sys(SysQ),
    /// 絞りの面（マルチコンフィグの STPS）
    Stop,
    Face(Face),
    /// 要素か群の ON/OFF
    On(Id),
    /// 要素の後の空気
    Air(Id),
    Config(Id),
    /// 偏心・傾き（0〜4 = dx dy tx ty tz）
    Place(Id, usize),
    /// 組合せの群の移動（groups の番号）
    Shift(usize),
    /// .zmx の取り込みの中の群の移動（取り込み, 群の番号）
    ZShift(Id, usize),
    /// BS の経路
    Path,
    /// コメント行（見え方の `mc_comments` の番号。OpticStudio の MCOM）
    Comment(usize),
    /// 検出器のセンサのカタログのカメラ（ブロックの `sensor` の参照の型番）
    Sensor(Id),
    /// 光源（`sources` の id）のカタログの光源の型番（状態ではシステムの値 `sources`）
    Source(String),
}

impl Item {
    /// 要素の名前を付け替える（文書の付け替え `steps` に付いて行く）
    fn rename(&mut self, steps: &[(String, String)]) {
        match self {
            Item::Face(Face { id, .. })
            | Item::On(id)
            | Item::Air(id)
            | Item::Config(id)
            | Item::Place(id, _)
            | Item::ZShift(id, _)
            | Item::Sensor(id) => lensbench_docedit::trail::follow(steps, id),
            _ => {}
        }
    }

    /// 数の刻みの種類（整数の値は別）
    pub fn step(&self) -> Step {
        match self {
            Item::Air(_) | Item::Shift(_) | Item::ZShift(..) => Step::Gap,
            Item::Place(..) => Step::Offset,
            Item::Face(f) if f.field == "t" => Step::Gap,
            Item::Face(f) if f.field.starts_with(CB_FIELD) => Step::Offset,
            Item::Face(f) if matches!(f.field.as_str(), "zern_coef" | "xy_coef") => Step::Sag,
            _ => Step::Digits,
        }
    }

    /// 行の値を持つ要素の id（要素の行でなければ None）
    pub fn id(&self) -> Option<&str> {
        match self {
            Item::Face(f) => Some(&f.id),
            Item::On(l)
            | Item::Air(l)
            | Item::Config(l)
            | Item::Place(l, _)
            | Item::ZShift(l, _)
            | Item::Sensor(l) => Some(l),
            _ => None,
        }
    }

    /// 行の値を持つ要素か群（文書の選択の形。システムの値・コメントの行は None）
    pub fn pick(&self, c: &dyn McRead) -> Option<Pick> {
        match self {
            Item::Shift(g) => c.groups().get(*g).cloned().map(Pick::Group),
            Item::Source(s) => Some(Pick::Source(s.clone())),
            Item::On(g) if c.groups().contains(g) => Some(Pick::Group(g.clone())),
            it => it.id().map(|id| Pick::Element(id.to_string())),
        }
    }

    /// 文書で選んでいる物 sel の行か
    fn is_of(&self, c: &dyn McRead, sel: &Pick) -> bool {
        match (self, sel) {
            (Item::Shift(_) | Item::Source(_) | Item::On(_), Pick::Group(_) | Pick::Source(_)) => {
                self.pick(c).as_ref() == Some(sel)
            }
            (it, Pick::Element(e)) => it.id() == Some(e),
            _ => false,
        }
    }
}

/// 状態 st（None は基本）での行の値
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Bool(bool),
    Num(f64),
    Int(usize),
    Text(String),
    /// 選ぶ値（番号と並び）
    Choice(usize, &'static [&'static str]),
    /// 絞りの面（要素の場所と要素の面の番号。None は先頭に自動で置く絞り）
    Stop(Option<(Id, usize)>),
    /// カタログの品の型番（カメラ・光源の行）。None は品を参照しない（値を書いたセンサ・光源）
    Part(Option<Part>),
    /// 読めない（今の系に無い面の基本の値など）。打ち込めば値になる
    Unknown,
}

/// カタログの品（メーカーと型番）。color はカラーのカメラ（参照に色が要る。選んだときだけ分かる）
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub vendor: String,
    pub part: String,
    pub color: bool,
}

impl Part {
    /// 欄に出す名前（カタログの品の欄と同じ）
    pub fn name(&self) -> String {
        format!("{} {}", self.vendor, self.part)
    }

    /// 同じ品か（メーカー・型番。大小を区別しない）
    fn is(&self, o: &Part) -> bool {
        self.vendor.eq_ignore_ascii_case(o.vendor.trim())
            && self.part.eq_ignore_ascii_case(o.part.trim())
    }

    /// 参照の JSON `{"vendor", "part"}` から
    pub fn of(r: &Value) -> Option<Part> {
        Some(Part {
            vendor: r.get("vendor")?.as_str()?.to_string(),
            part: r.get("part")?.as_str()?.to_string(),
            color: false,
        })
    }
}

/// 面の値を読む: 今の系の面の値（基本の値。読めなければ None）
pub type FaceNow<'a> = &'a dyn Fn(&Face) -> Option<Value>;

/// 要素（id）の面の、今の系の通しの面番号（OpticStudio の面番号、物体面が 0）。`cb` は座標ブレークだけを数えた要素の面の番号。
/// 今の系に無い面（面の表がまだ無いときも）は None
pub type SurfNo<'a> = &'a dyn Fn(&str, usize, bool) -> Option<usize>;

/// 面の行の、文書の値（要素を光が進む向き）と今の系の行の値の符号の比（[`SysFaces::sign`]）。表は面の表と同じ系の符号で
/// 見せて受ける
pub type FaceSign<'a> = &'a dyn Fn(&Face) -> f64;

/// 行を足せない理由（今の系で決まるもの。[`SysFaces::refused`]）
pub type Refused<'a> = &'a dyn Fn(&Item) -> Option<String>;

/// 今の系での行の値（[`SysFaces::row_now`]）
pub type RowsNow<'a> = &'a dyn Fn(&Item) -> RowNow;

/// 行の値の、今の系で決まる性質（今の系に無い面は、どれも無し）
#[derive(Debug, Clone, Default)]
pub struct RowNow {
    /// 値のある面の、系の通しの面番号
    pub surf: Option<usize>,
    /// ソルブ・ピックアップが値を決めている（書いた値は使われない）
    pub solved: Option<Solved>,
    /// ガラスの厚み（負にしない）
    pub glass: bool,
}

/// 値を決めているソルブ・ピックアップ
#[derive(Debug, Clone)]
pub struct Solved {
    /// 今の系の値（表の符号）
    pub value: Val,
    /// 表の印（ソルブ 'S'・ピックアップ 'P'）と説明（レンズデータの表と同じ）
    pub mark: char,
    pub what: String,
}

/// 開口の種類の名前（セルの選択肢）
pub const AP_KEYS: [&str; 6] = ["epd", "fnum", "na", "float", "pwfn", "cone"];
const FT_KEYS: [&str; 5] = [
    "angle",
    "object_height",
    "paraxial_image_height",
    "real_image_height",
    "solve",
];

fn snap_in(c: &impl SysParts, st: Option<&str>) -> SysSnap {
    st.and_then(|n| c.state_snap(n)).unwrap_or_else(|| c.snap())
}

/// 系の値の読み書き（表の値 [`Val`] で）
pub trait SysVal: Sized {
    /// 「+ 行」の欄のグループ（波長・開口・視野・その他）
    fn group(self) -> usize;
    /// 系の値 s から読む（無ければ None）
    fn get(self, s: &SysSnap) -> Option<Val>;
    /// s の値を v に（変えられなければ何もしない）。lead は前の絞りの径（EPD に替えたときの入射瞳径）
    fn set(self, s: &mut SysSnap, v: &Val, lead: f64);
    /// 系 c（組合せか文書の系の値）の、状態 st（None は基本）の値を v にする（None は状態 st の値をやめる。基本の
    /// 値はやめられない）。基本の開口の種類は呼ぶ側（前の絞りの径も付いていく）
    fn write<S: SysParts>(self, c: &mut S, st: Option<&str>, v: Option<&Val>);
    /// 系の値の行の全部（波長・視野は基本と状態の最大の数まで）
    fn all(c: &dyn McRead) -> Vec<Self>;
}

/// 温度の下限 [°C]
pub(crate) const ABS_ZERO: f64 = -273.15;

impl SysVal for SysQ {
    fn group(self) -> usize {
        match self {
            SysQ::Wave(_) | SysQ::WaveW(_) | SysQ::Primary => 0,
            SysQ::ApType | SysQ::ApValue => 1,
            SysQ::FieldType | SysQ::FieldX(_) | SysQ::FieldY(_) | SysQ::FieldW(_) => 2,
            SysQ::ObjDist
            | SysQ::Telecentric
            | SysQ::Temperature
            | SysQ::Pressure
            | SysQ::AdjustIndex => 3,
        }
    }

    fn get(self, s: &SysSnap) -> Option<Val> {
        Some(match self {
            SysQ::Wave(i) => Val::Num(s.waves.get(i)?.um),
            SysQ::WaveW(i) => Val::Num(s.waves.get(i)?.weight),
            SysQ::Primary => Val::Int(s.primary),
            SysQ::ApType => Val::Choice(
                ApertureKind::ALL
                    .iter()
                    .position(|k| *k == s.aperture.kind)?,
                &AP_KEYS,
            ),
            SysQ::ApValue if s.aperture.kind == ApertureKind::Float => return None,
            SysQ::ApValue => Val::Num(s.aperture.value),
            SysQ::FieldType => Val::Choice(
                FieldKind::ALL.iter().position(|k| *k == s.field_kind)?,
                &FT_KEYS,
            ),
            SysQ::FieldX(i) => Val::Num(s.fields.get(i)?.x),
            SysQ::FieldY(i) => Val::Num(s.fields.get(i)?.y),
            SysQ::FieldW(i) => Val::Num(s.fields.get(i)?.w),
            SysQ::ObjDist => Val::Text(match s.object_distance {
                Some(d) => lensbench_gui_base::table_io::full(d),
                None => "inf".into(),
            }),
            SysQ::Telecentric => Val::Bool(s.telecentric),
            SysQ::Temperature => Val::Num(s.environment.temperature_c),
            SysQ::Pressure => Val::Num(s.environment.pressure_atm),
            SysQ::AdjustIndex => Val::Bool(s.environment.adjust_index),
        })
    }

    fn set(self, s: &mut SysSnap, v: &Val, lead: f64) {
        match (self, v) {
            (SysQ::Wave(i), Val::Num(x)) if *x > 0.0 => {
                if let Some(w) = s.waves.get_mut(i) {
                    w.um = *x;
                }
            }
            (SysQ::WaveW(i), Val::Num(x)) if *x >= 0.0 => {
                if let Some(w) = s.waves.get_mut(i) {
                    w.weight = *x;
                }
            }
            (SysQ::Primary, Val::Int(k)) => s.primary = (*k).clamp(1, s.waves.len().max(1)),
            (SysQ::ApType, Val::Choice(i, _)) => {
                if let Some(&k) = ApertureKind::ALL.get(*i).filter(|k| **k != s.aperture.kind) {
                    s.aperture.value = match k {
                        ApertureKind::Epd => lead,
                        k => k.initial(),
                    };
                    s.aperture.kind = k;
                }
            }
            (SysQ::ApValue, Val::Num(x)) if *x > 0.0 && s.aperture.kind != ApertureKind::Float => {
                s.aperture.value = *x;
            }
            (SysQ::FieldType, Val::Choice(i, _)) => {
                if let Some(&k) = FieldKind::ALL.get(*i) {
                    s.field_kind = k;
                }
            }
            (SysQ::FieldX(i), Val::Num(x)) => {
                if let Some(f) = s.fields.get_mut(i) {
                    f.x = *x;
                }
            }
            (SysQ::FieldY(i), Val::Num(x)) => {
                if let Some(f) = s.fields.get_mut(i) {
                    f.y = *x;
                }
            }
            (SysQ::FieldW(i), Val::Num(x)) if *x >= 0.0 => {
                if let Some(f) = s.fields.get_mut(i) {
                    f.w = *x;
                }
            }
            (SysQ::Telecentric, Val::Bool(b)) => s.telecentric = *b,
            (SysQ::Temperature, Val::Num(x)) if *x >= ABS_ZERO => s.environment.temperature_c = *x,
            (SysQ::Pressure, Val::Num(x)) if *x >= 0.0 => s.environment.pressure_atm = *x,
            (SysQ::AdjustIndex, Val::Bool(b)) => s.environment.adjust_index = *b,
            (SysQ::ObjDist, Val::Text(t)) => {
                let t = t.trim();
                if t.eq_ignore_ascii_case("inf") || t == "∞" || t.is_empty() {
                    s.object_distance = None;
                } else if let Ok(x) = t.parse::<f64>() {
                    s.object_distance = Some(x);
                }
            }
            _ => {}
        }
    }

    fn write<S: SysParts>(self, c: &mut S, st: Option<&str>, v: Option<&Val>) {
        match (st, v) {
            (st, Some(v)) => {
                let mut s = snap_in(c, st);
                self.set(&mut s, v, 2.0 * c.lead_semi());
                match st {
                    Some(n) => c.set_state_snap(n, &s),
                    None => c.set_base_snap(&s),
                }
            }
            (Some(n), None) => {
                let base = c.snap();
                if let (Some(mut s), Some(v)) = (c.state_snap(n), self.get(&base)) {
                    match self {
                        // 種類を戻すと値も基本の値（種類ごとに意味が違うので）
                        SysQ::ApType => s.aperture = base.aperture,
                        q => q.set(&mut s, &v, 2.0 * c.lead_semi()),
                    }
                    c.set_state_snap(n, &s);
                    if c.state_project(n).keys().all(|k| {
                        !lensbench_docedit::elem::state_sys::SNAP_KEYS.contains(&k.as_str())
                    }) {
                        c.set_state_has_sys(n, false);
                    }
                }
            }
            (None, None) => {}
        }
    }

    fn all(c: &dyn McRead) -> Vec<SysQ> {
        let snaps: Vec<SysSnap> = std::iter::once(c.sys_at(None))
            .chain(c.states().iter().map(|n| c.sys_at(Some(n))))
            .collect();
        let nw = snaps.iter().map(|s| s.waves.len()).max().unwrap_or(0);
        let nf = snaps.iter().map(|s| s.fields.len()).max().unwrap_or(0);
        let mut out = Vec::new();
        out.extend((0..nw).map(SysQ::Wave));
        out.extend((0..nw).map(SysQ::WaveW));
        out.push(SysQ::Primary);
        out.extend([SysQ::ApType, SysQ::ApValue, SysQ::FieldType]);
        for i in 0..nf {
            out.extend([SysQ::FieldX(i), SysQ::FieldY(i), SysQ::FieldW(i)]);
        }
        out.extend([SysQ::ObjDist, SysQ::Telecentric]);
        out.extend([SysQ::Temperature, SysQ::Pressure, SysQ::AdjustIndex]);
        out
    }
}

/// 面の値の JSON を表の値に（field で型を決める）
pub fn face_val(field: &str, idx: Option<usize>, v: Option<&Value>) -> Val {
    let Some(v) = v else { return Val::Unknown };
    let field = field.strip_prefix(CB_FIELD).unwrap_or(field);
    let v = match idx {
        Some(i) => match v.as_array() {
            Some(a) => a.get(i).unwrap_or(&Value::Null),
            None => return Val::Unknown,
        },
        None => v,
    };
    match field {
        // 円形の開口・遮蔽の最大の半径（マルチコンフィグの APMX）。開口が無ければ 0、ほかの形は読めない
        "aperture" if v.is_null() => Val::Num(0.0),
        "aperture" => match (circular(v), v.get("max").and_then(Value::as_f64)) {
            (true, Some(x)) => Val::Num(x),
            _ => Val::Unknown,
        },
        "material" | "coating" | "comment" => Val::Text(v.as_str().unwrap_or_default().to_string()),
        "ignore" | "err_on" => Val::Bool(v == true),
        _ => match v.as_f64() {
            Some(x) => Val::Num(x),
            None if v.is_null() && idx.is_some() => Val::Num(0.0),
            None => match v.get("$f").and_then(Value::as_str) {
                Some("inf") => Val::Num(f64::INFINITY),
                Some("-inf") => Val::Num(f64::NEG_INFINITY),
                _ => Val::Unknown,
            },
        },
    }
}

/// 円形の開口か遮蔽（最大の半径を持つ形）
fn circular(v: &Value) -> bool {
    matches!(
        v["type"].as_str(),
        Some("circular" | "obsc" | "obscuration")
    )
}

/// 表の値を面の値の JSON に。並び（idx）は前の並び old の idx 番目を変える
pub fn face_json(field: &str, v: &Val, idx: Option<usize>, old: Option<&Value>) -> Option<Value> {
    let field = field.strip_prefix(CB_FIELD).unwrap_or(field);
    if field == "aperture" {
        // 基本の開口が分かり、無いか円形・遮蔽のときだけ最大の半径を変える（ほかの形は置き換えない）
        let (Val::Num(x), Some(old)) = (v, old) else {
            return None;
        };
        let mut a = match old {
            Value::Null => json!({ "type": "circular", "min": 0.0 }),
            o if circular(o) => o.clone(),
            _ => return None,
        };
        if *x <= 0.0 {
            return Some(Value::Null);
        }
        a["max"] = json!(x);
        return Some(a);
    }
    let x = match v {
        Val::Num(x) if x.is_infinite() => json!({ "$f": if *x > 0.0 { "inf" } else { "-inf" } }),
        Val::Num(x) => json!(x),
        Val::Bool(b) => json!(b),
        Val::Text(t) => json!(t.trim()),
        _ => return None,
    };
    Some(match idx {
        // 前の並びが分からなければ（基本の値が読めない）ほかの番号を消さないよう書かない
        Some(i) => {
            let mut a: Vec<Value> = old?.as_array()?.clone();
            if a.len() <= i {
                a.resize(i + 1, json!(0.0));
            }
            a[i] = x;
            Value::Array(a)
        }
        None => x,
    })
}

/// 表を描くときに読むもの
pub struct Cx<'a> {
    pub now: FaceNow<'a>,
    pub cache: &'a HashMap<Face, Value>,
}

/// 表に出す行 it の状態 st の値（ピックアップは元の行の今の値から）
pub fn shown_value(
    c: &dyn McRead,
    it: &Item,
    st: Option<&str>,
    view: &View,
    now: FaceNow,
) -> Option<Val> {
    it.shown(
        c,
        st,
        &Cx {
            now,
            cache: &view.base_cache,
        },
    )
}

/// 要素の表示の名前（プロジェクトの id と種類・品名。同じ種類の要素を見分けられるように）
pub fn el_name(c: &dyn McRead, id: &str) -> String {
    let label = c.label(id).unwrap_or_default();
    if id.is_empty() {
        label
    } else {
        format!("{id} {label}")
    }
}

/// 絞りの面の表示（要素の名前と面の番号）
fn stop_label(c: &dyn McRead, at: &Option<(Id, usize)>) -> String {
    match at {
        Some((l, i)) => trf("{} surface {}", &[&el_name(c, l), &(i + 1)]),
        None => tr("Before the first element (automatic)").into(),
    }
}

impl Item {
    /// 行の名前
    pub fn label(&self, c: &dyn McRead) -> String {
        let el = || el_name(c, self.id().unwrap_or_default());
        match self {
            Item::Sys(q) => q.label(),
            Item::Stop => tr("Stop surface").into(),
            Item::Face(f) => f.label(c),
            Item::On(id) if c.groups().contains(id) => format!("{id} ON"),
            Item::On(_) => format!("{} ON", el()),
            Item::Air(_) => format!("{} {}", el(), tr("air")),
            Item::Config(_) => format!("{} {}", el(), tr("Config")),
            Item::Place(_, k) => format!("{} {}", el(), PLACE[*k]),
            Item::Shift(g) => format!(
                "{} {}",
                c.groups().get(*g).cloned().unwrap_or_default(),
                tr("shift")
            ),
            Item::ZShift(id, g) => format!(
                "{} {} {}",
                el(),
                c.zgroup_key(id, *g).unwrap_or_default(),
                tr("shift")
            ),
            Item::Path => tr("BS path").to_string(),
            Item::Comment(_) => tr("Comment").to_string(),
            Item::Sensor(id) => format!("{id} {}", tr("Camera")),
            Item::Source(id) => trf("Light source {}", &[id]),
        }
    }

    /// 表に出す値: 状態 st の行のピックアップは元の行の今の値から求める（文書は状態を当てるときにピックアップを
    /// 当てるので、書いてある値は元の値が変わると古い。面の欄のピックアップは展開が当てるので、状態を当てた写しも
    /// 古い値を持つ）
    pub fn shown(&self, c: &dyn McRead, st: Option<&str>, cx: &Cx) -> Option<Val> {
        self.shown_at(c, st, cx, 0)
    }

    /// [`Item::shown`]（d はたどったピックアップの数。輪になったピックアップで止まらなくならないよう打ち切る）
    fn shown_at(&self, c: &dyn McRead, st: Option<&str>, cx: &Cx, d: usize) -> Option<Val> {
        const DEPTH: usize = 16;
        if let Some(m) = st.filter(|_| d < DEPTH).and_then(|n| c.pick(self, n)) {
            let (owner, _) = picks::key_of(self);
            if let Some(src) = picks::src_item(owner.as_deref(), &m) {
                let from = (!m.from.is_empty()).then_some(m.from.as_str());
                if let Some(v) = src
                    .shown_at(c, from, cx, d + 1)
                    .and_then(|v| picks::picked(&m, v))
                {
                    return Some(v);
                }
            }
        }
        self.get(c, st, cx)
    }

    /// 書いてある値（ピックアップを当てない）
    pub fn get(&self, c: &dyn McRead, st: Option<&str>, cx: &Cx) -> Option<Val> {
        Some(match self {
            Item::Sys(q) => q.get(&c.sys_at(st))?,
            Item::Stop => Val::Stop(c.stop(st)),
            Item::Face(f) => {
                c.has(&f.id).then_some(())?;
                face_val(&f.field, f.idx, f.raw(c, st, cx.now, cx.cache).as_ref())
            }
            Item::On(id) => Val::Bool(c.on(id, st)?),
            Item::Air(id) => Val::Num(c.air(id, st)?),
            Item::Config(id) => Val::Int(c.config(id, st)?),
            Item::Place(id, k) => Val::Num(c.place(id, st, *k)?),
            Item::Shift(g) => Val::Num(c.group_shift(c.groups().get(*g)?, st)?),
            Item::ZShift(id, g) => Val::Num(c.zshift(id, *g, st)?),
            Item::Path => Val::Text(c.path_at(st)),
            Item::Comment(k) => {
                let m = c.comment(*k)?;
                Val::Text(
                    st.and_then(|n| m.values.get(n).cloned())
                        .unwrap_or_else(|| m.base.clone()),
                )
            }
            Item::Sensor(id) => Val::Part(c.sensor_part(id, st)?),
            Item::Source(id) => Val::Part(c.source_part(id, st)?),
        })
    }

    /// 動かす量の範囲（プロジェクトの `ranges`）の住所。範囲を書ける行（後の空気・偏心と傾き・群の移動・物体距離）
    /// でなければ None
    pub fn range_key(&self, c: &dyn McRead) -> Option<String> {
        const KEYS: [&str; 5] = ["decenter/0", "decenter/1", "tilt/0", "tilt/1", "tilt/2"];
        match self {
            Item::Air(id) => Some(format!("{}.t", c.air_id(id)?)),
            Item::Place(id, k) => Some(format!("{}.{}", c.has(id).then_some(id)?, KEYS.get(*k)?)),
            Item::Shift(g) => Some(format!("{}.shift", c.groups().get(*g)?)),
            Item::Sys(SysQ::ObjDist) => Some("object_distance".into()),
            _ => None,
        }
    }

    /// 値 v がこの行の範囲（ranges）の外なら、注意の文
    fn out_of_range(
        &self,
        c: &dyn McRead,
        ranges: &[lensbench_project::ranges::Range],
        v: &Val,
    ) -> Option<String> {
        if ranges.is_empty() {
            return None;
        }
        let x = match v {
            Val::Num(x) => *x,
            Val::Text(t) => t.trim().parse().ok()?,
            _ => return None,
        };
        let key = self.range_key(c)?;
        let r = ranges.iter().find(|r| r.value == key)?;
        if r.contains(x) {
            return None;
        }
        let end = |v: Option<f64>| v.map_or("—".to_string(), lensbench_core::text::fmt_num);
        Some(trf(
            "Out of the range of {} ({} to {})",
            &[&key, &end(r.min), &end(r.max)],
        ))
    }

    /// ロックで変えられない行（ロックした要素の面の値、位置もロックした要素の空気・偏心・傾き）
    pub fn locked(&self, c: &dyn McRead) -> bool {
        match self {
            Item::Face(f) => c.locked(&f.id),
            Item::Air(id) | Item::Place(id, _) => c.fixed(id),
            _ => false,
        }
    }
}

/// 表の行。all なら状態で変えていない値（要素の ON/OFF・後の空気・構成、群の移動、系の値）も。pinned は足した行
pub fn items(c: &dyn McRead, all: bool, pinned: &[Item]) -> Vec<Item> {
    // ピックアップのある行は値が基本と同じでも出す
    let mut pinned = pinned.to_vec();
    pinned.extend(c.pick_rows());
    let pinned = &pinned[..];
    let pin = |it: &Item| pinned.contains(it);
    let states = c.states();
    // どれかの状態が変えている行
    let owned = |it: &Item| states.iter().any(|n| c.own(it, n));
    let mut out = Vec::new();
    for q in SysQ::all(c) {
        let it = Item::Sys(q);
        if all || pin(&it) || owned(&it) {
            out.push(it);
        }
    }
    let stop = Item::Stop;
    if all || pin(&stop) || owned(&stop) {
        out.push(stop);
    }
    for e in c.elems() {
        let id = &e.id;
        let on = Item::On(id.clone());
        if e.on && (all || owned(&on) || pin(&on)) {
            out.push(on);
        }
        let air = Item::Air(id.clone());
        if all || owned(&air) || pin(&air) {
            out.push(air);
        }
        let cf = Item::Config(id.clone());
        if e.range && (all || owned(&cf) || pin(&cf)) {
            out.push(cf);
        }
        let place: Vec<Item> = e
            .place
            .iter()
            .map(|&k| Item::Place(id.clone(), k))
            .collect();
        if place.iter().any(|it| owned(it) || pin(it)) {
            out.extend(place);
        }
        for g in 0..e.zgroups {
            let it = Item::ZShift(id.clone(), g);
            if e.range && (owned(&it) || pin(&it)) {
                out.push(it);
            }
        }
        let mut faces: Vec<Item> = face_items(c, id).into_iter().map(Item::Face).collect();
        for it in pinned {
            if matches!(it, Item::Face(f) if &f.id == id) && !faces.contains(it) {
                faces.push(it.clone());
            }
        }
        out.extend(faces);
    }
    for (g, id) in c.groups().into_iter().enumerate() {
        let on = Item::On(id);
        if owned(&on) || (all && c.group_role(g)) || pin(&on) {
            out.push(on);
        }
        let it = Item::Shift(g);
        if owned(&it) || (all && c.group_role(g)) || pin(&it) {
            out.push(it);
        }
    }
    if owned(&Item::Path) || (all && !c.path_at(None).is_empty()) || pin(&Item::Path) {
        out.push(Item::Path);
    }
    for (id, part) in c.detectors() {
        let it = Item::Sensor(id);
        if owned(&it) || pin(&it) || (all && part) {
            out.push(it);
        }
    }
    for (id, part) in c.sources() {
        let it = Item::Source(id);
        if owned(&it) || pin(&it) || (all && part) {
            out.push(it);
        }
    }
    out.extend((0..c.comment_count()).map(Item::Comment));
    out
}

/// 行を足せるか（ロックした要素・面を文書に持たない要素の面の値と、置けない後の空気は変えない）
pub fn row_addable(c: &dyn McRead, it: &Item) -> bool {
    match it {
        Item::Face(f) => c.faced(&f.id) && !c.locked(&f.id),
        Item::Air(id) => c.airy(id),
        _ => true,
    }
}

/// 名前 base の後に空いた番号を付けた状態の名前（`base 2`・`base 3`…）
pub fn free_state_name(c: &dyn McRead, base: &str) -> String {
    let states = c.states();
    (2..)
        .map(|k| format!("{base} {k}"))
        .find(|s| !states.contains(s))
        .unwrap_or_default()
}

/// 「State N」の形の空いた名前（N は状態の数 + 1）
pub fn next_config_name(c: &dyn McRead) -> String {
    let name = format!("State {}", c.states().len() + 1);
    if c.states().contains(&name) {
        free_state_name(c, &name)
    } else {
        name
    }
}

/// 構成（状態）の列の見出しの右クリック: 写して足す・名前を変える・消す
#[derive(Debug, Clone)]
pub enum HeadAct {
    Copy(String),
    /// 基本の値の構成をその右に足す
    NewBase(String),
    /// どの行もその構成のピックアップにした構成をその右に足す
    WithPicks(String),
    Move(String, isize),
    Rename(String),
    Remove(String),
}

/// ピックアップの操作: (元の構成（空は基本）, 倍率, オフセット)。None はやめる
pub type PickAct = Option<(picks::Src, f64, f64)>;

/// ピックアップの値の表示
fn val_text(c: &dyn McRead, v: &Val) -> String {
    match v {
        Val::Bool(b) => if *b { "1" } else { "0" }.into(),
        Val::Num(x) => lensbench_core::text::fmt_num(*x),
        Val::Int(k) => k.to_string(),
        Val::Text(t) => t.clone(),
        Val::Choice(k, keys) => keys.get(*k).copied().unwrap_or("—").into(),
        Val::Stop(at) => stop_label(c, at),
        Val::Part(p) => part_text(p.as_ref()),
        Val::Unknown => "—".into(),
    }
}

/// 品の欄の文字（品を参照しなければ「値」）
fn part_text(p: Option<&Part>) -> String {
    match p {
        Some(p) => p.name(),
        None => tr("(values)").to_string(),
    }
}
