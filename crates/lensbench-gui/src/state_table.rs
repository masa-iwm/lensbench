//! 組合せの状態の表（OpticStudio の多重構成のエディタに当たる表）。列 = 基本と状態（構成）、行 = 状態で変えられる値:
//! 系の値（波長・波長の重み・主波長・開口の種類と値・視野の種類・視野・物体距離）、要素の ON/OFF・後の空気・偏心と傾き・
//! .zmx の取り込みの構成・群の移動・BS の経路、要素の面の値（曲率半径・厚さ・円錐係数・非球面係数・半直径・無視・材料など、
//! 状態の面の上書き [`Pick::state_edits`]）。状態の列のセルを変えるとその状態の値になり、右クリックの「基本の値に戻す」で
//! 外れる。行は「+ 行」で足し（面の行は面の表の右クリックからも）、行の名前の右クリックで消す。構成（状態）は列の見出しの
//! 右クリックで写して足す・名前を変える・消す

use egui::{RichText, Ui};
use lensbench_combo::sys_parts::SysParts;

use serde_json::{json, Value};
use std::collections::HashMap;

use crate::combo::{Combo, ElemKind, Pick};
use crate::combo_tree::{Loc, CB_FIELD};
use crate::i18n::{tr, trf};
use crate::sysset::{ApertureField, ApertureKind, Choice, FieldKind, SysSnap};
use crate::theme;

mod edits;
mod picks;
mod sheet_view;
pub(crate) use edits::McEdit;
pub(crate) use picks::{
    from_states as picks_from_states, order_from_json, order_json, to_states as picks_to_states,
    zgroup_removed,
};
#[cfg(test)]
use picks::{remap_index_picks, remap_index_rank};

/// 表の表示の設定
#[derive(Debug, Clone, Default)]
pub(crate) struct View {
    /// 状態で変えていない値の行も出す
    pub all: bool,
    /// 足した行（どの状態も基本と同じ値の系の値の行も出す。保存はしない）
    pub pinned: Vec<Item>,
    /// 「+ 行」の、今の系に無い要素の面の番号
    pub add_surf: usize,
    /// 名前を変えている構成（元の名前・新しい名前）
    pub renaming: Option<(String, String)>,
    /// 名前を変えられなかった理由（次に名前を変えるか構成を足すまで出す）
    pub rename_err: Option<String>,
    /// 面の値の基本の値（今の系から読めたとき覚えておく。今の状態が上書きしているときに使う）
    pub base_cache: HashMap<Face, Value>,
    /// 面の表を受け取ってピックアップを当て直し、組み直したところ（次の面の表では当て直さない。輪で止まらなくならないよう）
    pub picks_rebuilt: bool,
    /// 表の選択と書き換え中の文字
    pub sheet: crate::widgets::sheet::SheetState,
    /// 描いた後に当てる編集（[`McEdit`]。当てる側が取り出す）
    pub pending: Vec<McEdit>,
}

/// 要素の面の値（多重構成の面の行）。面は要素の面のうち座標ブレークを除いた番号、field は面の値の名前
/// （[`lensbench_core::edit::SURF_FIELDS`]）、idx は並びの値（asph）の何番目か
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Face {
    pub loc: Loc,
    pub surf: usize,
    pub field: String,
    pub idx: Option<usize>,
}

/// 面の行にできる値（名前・並びか）
pub(crate) const FACE_FIELDS: &[(&str, bool)] = &[
    ("r", false),
    ("t", false),
    ("k", false),
    ("asph", true),
    ("semi", false),
    ("ignore", false),
    ("material", false),
    ("coating", false),
    ("aperture", false),
];

/// 状態ごとに変えられる系の値（[`SysSnap`] の項目）
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SysQ {
    Wave(usize),
    WaveW(usize),
    Primary,
    ApType,
    ApValue,
    FieldType,
    FieldX(usize),
    FieldY(usize),
    FieldW(usize),
    ObjDist,
    Telecentric,
}

/// 表の 1 行が指す値
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Item {
    Sys(SysQ),
    /// 絞りの面（多重構成の STPS）
    Stop,
    Face(Face),
    On(Loc),
    Air(Loc),
    Config(Loc),
    /// 偏心・傾き（0〜4 = dx dy tx ty tz）
    Place(Loc, usize),
    /// 組合せの群の移動（groups の番号）
    Shift(usize),
    /// .zmx の取り込みの中の群の移動（取り込み, 群の番号）
    ZShift(Loc, usize),
    /// BS の経路
    Path,
    /// コメント行（[`Combo::mc_comments`] の番号。OpticStudio の MCOM）
    Comment(usize),
}

impl Item {
    /// 行の値を持つ要素の場所（要素の行でなければ None）
    pub(crate) fn loc(&self) -> Option<&Loc> {
        match self {
            Item::Face(f) => Some(&f.loc),
            Item::On(l)
            | Item::Air(l)
            | Item::Config(l)
            | Item::Place(l, _)
            | Item::ZShift(l, _) => Some(l),
            _ => None,
        }
    }
}

pub(crate) const PLACE: [&str; 5] = ["dx", "dy", "tx", "ty", "tz"];

/// 状態 st（None は基本）での行の値
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Val {
    Bool(bool),
    Num(f64),
    Int(usize),
    Text(String),
    /// 選ぶ値（番号と並び）
    Choice(usize, &'static [&'static str]),
    /// 絞りの面（要素の場所と要素の面の番号。None は先頭に自動で置く絞り）
    Stop(Option<(Loc, usize)>),
    /// 読めない（今の系に無い面の基本の値など）。打ち込めば値になる
    Unknown,
}

/// 面の値を読む: 今の系の面の値（基本の値。読めなければ None）
pub(crate) type FaceNow<'a> = &'a dyn Fn(&Face) -> Option<Value>;

/// 要素の面の、今の系の通しの面番号（OpticStudio の面番号、物体面が 0）。`cb` は座標ブレークだけを数えた要素の面の番号。
/// 今の系に無い面（面の表がまだ無いときも）は None
pub(crate) type SurfNo<'a> = &'a dyn Fn(&Loc, usize, bool) -> Option<usize>;

const AP_KEYS: [&str; 6] = ["epd", "fnum", "na", "float", "pwfn", "cone"];
const FT_KEYS: [&str; 5] = [
    "angle",
    "object_height",
    "paraxial_image_height",
    "real_image_height",
    "solve",
];

fn snap_in(c: &Combo, st: Option<&str>) -> SysSnap {
    st.and_then(|n| c.state_snap(n)).unwrap_or_else(|| c.snap())
}

impl SysQ {
    /// 「+ 行」の欄のグループ（波長・開口・視野・その他）
    fn group(self) -> usize {
        match self {
            SysQ::Wave(_) | SysQ::WaveW(_) | SysQ::Primary => 0,
            SysQ::ApType | SysQ::ApValue => 1,
            SysQ::FieldType | SysQ::FieldX(_) | SysQ::FieldY(_) | SysQ::FieldW(_) => 2,
            SysQ::ObjDist | SysQ::Telecentric => 3,
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            SysQ::Wave(i) => trf("Wavelength {} [µm]", &[&(i + 1)]),
            SysQ::WaveW(i) => trf("Wavelength {} weight", &[&(i + 1)]),
            SysQ::Primary => tr("Primary wavelength").into(),
            SysQ::ApType => tr("Aperture type").into(),
            SysQ::ApValue => tr("Aperture value").into(),
            SysQ::FieldType => tr("Field type").into(),
            SysQ::FieldX(i) => trf("Field {} x", &[&(i + 1)]),
            SysQ::FieldY(i) => trf("Field {} y", &[&(i + 1)]),
            SysQ::FieldW(i) => trf("Field {} weight", &[&(i + 1)]),
            SysQ::ObjDist => tr("Object distance").into(),
            SysQ::Telecentric => tr("Object space telecentric").into(),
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
                Some(d) => crate::json_view::fmt_num(d),
                None => "inf".into(),
            }),
            SysQ::Telecentric => Val::Bool(s.telecentric),
        })
    }

    /// s の値を v に（変えられなければ何もしない）
    /// lead は前の絞りの径（EPD に替えたときの入射瞳径）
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

    /// 系の値の行の全部（波長・視野は基本と状態の最大の数まで）
    fn all(c: &Combo) -> Vec<SysQ> {
        let snaps: Vec<SysSnap> = std::iter::once(c.snap())
            .chain(c.state_names().filter_map(|n| c.state_snap(n)))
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
        out
    }
}

/// 面の値の JSON を表の値に（field で型を決める）
fn face_val(field: &str, idx: Option<usize>, v: Option<&Value>) -> Val {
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
        // 円形の開口・遮蔽の最大の半径（多重構成の APMX）。開口が無ければ 0、ほかの形は読めない
        "aperture" if v.is_null() => Val::Num(0.0),
        "aperture" => match (circular(v), v.get("max").and_then(Value::as_f64)) {
            (true, Some(x)) => Val::Num(x),
            _ => Val::Unknown,
        },
        "material" | "coating" | "comment" => Val::Text(v.as_str().unwrap_or_default().to_string()),
        "ignore" => Val::Bool(v == true),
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
fn face_json(field: &str, v: &Val, idx: Option<usize>, old: Option<&Value>) -> Option<Value> {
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

impl Face {
    fn label(&self, c: &Combo) -> String {
        let what = field_label(&self.field, self.idx);
        if self.field.starts_with(CB_FIELD) {
            return trf(
                "{} coordinate break {} {}",
                &[&el_name(c, &self.loc), &(self.surf + 1), &what],
            );
        }
        trf(
            "{} surface {} {}",
            &[&el_name(c, &self.loc), &(self.surf + 1), &what],
        )
    }

    /// 基本の値（基本の上書き、無ければ今の系の値か覚えた値）。今の状態がこの値を上書きしているときは
    /// 今の系の値は基本の値ではないので読まない（覚えた値が無ければ分からない）
    fn base(
        &self,
        c: &Combo,
        p: &Pick,
        now: FaceNow,
        cache: &HashMap<Face, Value>,
    ) -> Option<Value> {
        let key = Face {
            idx: None,
            ..self.clone()
        };
        let cur_own = c
            .active_state()
            .is_some_and(|n| c.state_edit(&self.loc, n, self.surf, &self.field).is_some());
        p.base_edit(self.surf, &self.field)
            .or_else(|| if cur_own { None } else { now(&key) })
            .or_else(|| cache.get(&key).cloned())
    }

    /// 状態 st（None は基本）の値の JSON（並びは並びのまま）
    fn raw(
        &self,
        c: &Combo,
        st: Option<&str>,
        now: FaceNow,
        cache: &HashMap<Face, Value>,
    ) -> Option<Value> {
        let p = c.get(&self.loc)?;
        st.and_then(|n| c.state_edit(&self.loc, n, self.surf, &self.field))
            .or_else(|| self.base(c, p, now, cache))
    }
}

/// 表を描くときに読むもの
struct Cx<'a> {
    now: FaceNow<'a>,
    cache: &'a HashMap<Face, Value>,
}

/// 面の値の名前の表示（idx は並びの値の何番目か）
pub(crate) fn field_label(field: &str, idx: Option<usize>) -> String {
    let field = field.strip_prefix(CB_FIELD).unwrap_or(field);
    match (field, idx) {
        ("cb", Some(i)) => PLACE.get(i).copied().unwrap_or_default().to_string(),
        ("cb_order", _) => tr("order").into(),
        ("asph", Some(i)) => trf("asphere {}", &[&(i + 1)]),
        ("asph", None) => tr("asphere").into(),
        ("r", _) => tr("radius").into(),
        ("t", _) => tr("thickness").into(),
        ("k", _) => tr("conic").into(),
        ("semi", _) => tr("semi-diameter").into(),
        ("ignore", _) => tr("ignore").into(),
        ("material", _) => tr("material").into(),
        ("coating", _) => tr("coating").into(),
        ("aperture", _) => tr("aperture max radius").into(),
        (f, _) => f.to_string(),
    }
}

/// 要素の表示の名前（プロジェクトの id と種類・品名。同じ種類の要素を見分けられるように）
fn el_name(c: &Combo, l: &Loc) -> String {
    let label = c.get(l).map(Pick::label).unwrap_or_default();
    match c.ids_all().into_iter().find(|(x, _)| x == l) {
        Some((_, id)) if !id.is_empty() => format!("{id} {label}"),
        _ => label,
    }
}

/// 絞りの面の表示（要素の名前と面の番号）
fn stop_label(c: &Combo, at: &Option<(Loc, usize)>) -> String {
    match at {
        Some((l, i)) => trf("{} surface {}", &[&el_name(c, l), &(i + 1)]),
        None => tr("Before the first element (automatic)").into(),
    }
}

fn place_get(c: &Combo, l: &[usize], st: Option<&str>, k: usize) -> f64 {
    let pl = c.place_in(l, st);
    if k < 2 {
        pl.decenter[k]
    } else {
        pl.tilt[k - 2]
    }
}

impl Item {
    fn label(&self, c: &Combo) -> String {
        let el = |l: &Loc| el_name(c, l);
        match self {
            Item::Sys(q) => q.label(),
            Item::Stop => tr("Stop surface").into(),
            Item::Face(f) => f.label(c),
            Item::On(l) => format!("{} ON", el(l)),
            Item::Air(l) => format!("{} {}", el(l), tr("air")),
            Item::Config(l) => format!("{} {}", el(l), tr("Config")),
            Item::Place(l, k) => format!("{} {}", el(l), PLACE[*k]),
            Item::Shift(g) => format!(
                "{} {}",
                c.groups()
                    .get(*g)
                    .map(|g| g.name.as_str())
                    .unwrap_or_default(),
                tr("shift")
            ),
            Item::ZShift(l, g) => format!(
                "{} {} {}",
                el(l),
                c.get(l)
                    .and_then(|p| p.zgroups().get(*g).map(|g| g.key().to_string()))
                    .unwrap_or_default(),
                tr("shift")
            ),
            Item::Path => tr("BS path").to_string(),
            Item::Comment(_) => tr("Comment").to_string(),
        }
    }

    fn get(&self, c: &Combo, st: Option<&str>, cx: &Cx) -> Option<Val> {
        Some(match self {
            Item::Sys(q) => q.get(&snap_in(c, st))?,
            Item::Stop => Val::Stop(c.stop_in(st)),
            Item::Face(f) => face_val(&f.field, f.idx, f.raw(c, st, cx.now, cx.cache).as_ref()),
            Item::On(l) => {
                c.get(l)?;
                Val::Bool(c.on_in(l, st))
            }
            Item::Air(l) => {
                c.get(l)?;
                Val::Num(c.air_at(l, st))
            }
            Item::Config(l) => {
                c.get(l)?;
                Val::Int(c.config_in(l, st))
            }
            Item::Place(l, k) => {
                c.get(l)?;
                Val::Num(place_get(c, l, st, *k))
            }
            Item::Shift(g) => {
                let base = c.groups().get(*g)?.shift;
                Val::Num(st.and_then(|n| c.group_state_shift(*g, n)).unwrap_or(base))
            }
            Item::ZShift(l, g) => {
                let base = c.get(l)?.zgroup_shift(*g)?;
                Val::Num(
                    st.and_then(|n| c.zgroup_state_shift(l, *g, n))
                        .unwrap_or(base),
                )
            }
            Item::Path => Val::Text(
                st.and_then(|n| c.state_path(n))
                    .unwrap_or_else(|| c.path().to_string()),
            ),
            Item::Comment(k) => {
                let m = c.mc_comments.get(*k)?;
                Val::Text(
                    st.and_then(|n| m.values.get(n).cloned())
                        .unwrap_or_else(|| m.base.clone()),
                )
            }
        })
    }

    /// 動かす量の範囲（プロジェクトの `ranges`）の住所。範囲を書ける行（後の空気・偏心と傾き・群の移動・物体距離）
    /// でなければ None
    fn range_key(&self, c: &Combo) -> Option<String> {
        const KEYS: [&str; 5] = ["decenter/0", "decenter/1", "tilt/0", "tilt/1", "tilt/2"];
        match self {
            Item::Air(l) => Some(format!("{}.t", c.air_key(l, 0)?)),
            Item::Place(l, k) => Some(format!("{}.{}", c.elem_key(l)?, KEYS.get(*k)?)),
            Item::Shift(g) => Some(format!("{}.shift", c.groups().get(*g)?.name)),
            Item::Sys(SysQ::ObjDist) => Some("object_distance".into()),
            _ => None,
        }
    }

    /// 値 v がこの行の範囲（ranges）の外なら、注意の文
    fn out_of_range(
        &self,
        c: &Combo,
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
        let end = |v: Option<f64>| v.map_or("—".to_string(), crate::json_view::fmt_num);
        Some(trf(
            "Out of the range of {} ({} to {})",
            &[&key, &end(r.min), &end(r.max)],
        ))
    }

    /// ロックで変えられない行（ロックした要素の面の値、位置もロックした要素の空気・偏心・傾き）
    fn locked(&self, c: &Combo) -> bool {
        match self {
            Item::Face(f) => c.get(&f.loc).is_some_and(|p| p.locked()),
            Item::Air(l) | Item::Place(l, _) => c.get(l).is_some_and(Pick::fixed),
            _ => false,
        }
    }

    /// 状態 n で値を変えているか
    fn own(&self, c: &Combo, n: &str) -> bool {
        match self {
            Item::Sys(q) => c
                .state_snap(n)
                .is_some_and(|s| q.get(&s) != q.get(&c.snap())),
            Item::Stop => c.all().iter().any(|l| c.state_stops(l).contains_key(n)),
            Item::Face(f) => c.state_edit(&f.loc, n, f.surf, &f.field).is_some(),
            Item::On(l) => c.state_on(l, n).is_some(),
            Item::Air(l) => c.state_air(l, n).is_some(),
            Item::Config(l) => c.state_config(l, n).is_some(),
            Item::Place(l, _) => c.state_place(l, n).is_some(),
            Item::Shift(g) => c.group_state_shift(*g, n).is_some(),
            Item::ZShift(l, g) => c.zgroup_state_shift(l, *g, n).is_some(),
            Item::Path => c.state_path(n).is_some(),
            Item::Comment(k) => c
                .mc_comments
                .get(*k)
                .is_some_and(|m| m.values.contains_key(n)),
        }
    }

    /// 状態 st（None は基本）の値を v に
    fn set(&self, c: &mut Combo, st: Option<&str>, v: Val, cx: &Cx) {
        let key = st.map(str::to_string);
        match (self, v) {
            // 基本の開口の種類は前の絞りの径も付いていく（EPD から替えても絞りの径は同じ）
            (Item::Sys(SysQ::ApType), Val::Choice(i, _)) if st.is_none() => {
                if let Some(&k) = ApertureKind::ALL.get(i) {
                    c.set_aperture_kind(k);
                }
            }
            (Item::Sys(q), v) => {
                let mut s = snap_in(c, st);
                q.set(&mut s, &v, 2.0 * c.lead_semi());
                match key {
                    Some(n) => c.set_state_snap(&n, &s),
                    None => c.set_base_snap(&s),
                }
            }
            (Item::Stop, Val::Stop(at)) => match st {
                Some(n) if at == c.base_stop() => c.set_state_stop(n, None),
                Some(n) => c.set_state_stop(n, at),
                None => c.set_stop_face(at),
            },
            (Item::Face(f), v) => {
                if c.get(&f.loc).is_none_or(|p| p.locked()) {
                    return;
                }
                let old = f.raw(c, st, cx.now, cx.cache);
                let Some(x) = face_json(&f.field, &v, f.idx, old.as_ref()) else {
                    return;
                };
                if let Some(n) = st {
                    c.set_state_edit(&f.loc, n, f.surf, &f.field, x);
                } else if let Some(p) = c.get_mut(&f.loc) {
                    // 表の欄は数の値で、面の種類を変えない（上書きで書けない値にならない）
                    let _ = p.write_face(f.surf, &f.field, x);
                }
            }
            (Item::On(l), Val::Bool(b)) => match key {
                Some(n) => c.set_state_on(l, &n, Some(b)),
                None => {
                    if let Some(p) = c.get_mut(l) {
                        p.set_on(b);
                    }
                }
            },
            (Item::Air(l), Val::Num(x)) => {
                if let Some(mut v) = c.air_at_mut(l, st) {
                    *v = x.max(0.0);
                }
            }
            (Item::Config(l), Val::Int(k)) => {
                let k = k.max(1);
                match key {
                    Some(n) => c.set_state_config(l, &n, Some(k)),
                    None => {
                        if let Some(p) = c.get_mut(l) {
                            p.set_zmx_config(k);
                        }
                    }
                }
            }
            (Item::Place(l, k), Val::Num(x)) => {
                if c.get(l).is_some() {
                    let mut pl = c.place_in(l, st);
                    if *k < 2 {
                        pl.decenter[*k] = x;
                    } else {
                        pl.tilt[*k - 2] = x;
                    }
                    c.set_place(l, st, pl);
                }
            }
            (Item::Shift(g), Val::Num(x)) => match key {
                Some(n) => c.set_group_state_shift(*g, &n, Some(x)),
                None => {
                    if let Some(g) = c.group_at_mut(*g) {
                        g.shift = x;
                    }
                }
            },
            (Item::ZShift(l, g), Val::Num(x)) => match key {
                Some(n) => c.set_zgroup_state_shift(l, *g, &n, Some(x)),
                None => {
                    if let Some(p) = c.get_mut(l) {
                        p.set_zgroup_shift(*g, x);
                    }
                }
            },
            (Item::Path, Val::Text(t)) => match key {
                Some(n) => {
                    c.set_state_path(&n, Some(t));
                }
                None => c.set_path(&t),
            },
            (Item::Comment(k), Val::Text(t)) => {
                if let Some(m) = c.mc_comments.get_mut(*k) {
                    match key {
                        // 基本と同じ文は状態の値にしない
                        Some(n) if t == m.base => {
                            m.values.remove(&n);
                        }
                        Some(n) => {
                            m.values.insert(n, t);
                        }
                        None => m.base = t,
                    }
                }
            }
            _ => {}
        }
    }

    /// 状態 n で変えた値をやめる。並びの値（非球面係数など）の 1 つの番号の行は、その番号だけ基本の値に戻す
    /// （状態の上書きは並びごとなので、ほかの番号の状態の値は残す）
    fn clear_cx(&self, c: &mut Combo, n: &str, cx: &Cx) {
        if let Item::Face(f @ Face { idx: Some(i), .. }) = self {
            let base = f.raw(c, None, cx.now, cx.cache);
            let own = c.state_edit(&f.loc, n, f.surf, &f.field);
            if let (Some(Value::Array(mut a)), Some(Value::Array(b))) = (own, base) {
                let bi = b.get(*i).cloned().unwrap_or(json!(0.0));
                if *i < a.len() {
                    a[*i] = bi;
                }
                if a == b {
                    c.clear_state_edit(&f.loc, n, f.surf, &f.field);
                } else {
                    c.set_state_edit(&f.loc, n, f.surf, &f.field, Value::Array(a));
                }
                return;
            }
        }
        self.clear(c, n);
    }

    /// 状態 n で変えた値をやめる（基本の値に戻す）
    fn clear(&self, c: &mut Combo, n: &str) {
        match self {
            Item::Sys(q) => {
                let base = c.snap();
                if let (Some(mut s), Some(v)) = (c.state_snap(n), q.get(&base)) {
                    match q {
                        // 種類を戻すと値も基本の値（種類ごとに意味が違うので）
                        SysQ::ApType => s.aperture = base.aperture,
                        q => q.set(&mut s, &v, 2.0 * c.lead_semi()),
                    }
                    c.set_state_snap(n, &s);
                    if c.state_project(n)
                        .keys()
                        .all(|k| !crate::combo::state_sys::SNAP_KEYS.contains(&k.as_str()))
                    {
                        c.set_state_has_sys(n, false);
                    }
                }
            }
            Item::Face(f) => c.clear_state_edit(&f.loc, n, f.surf, &f.field),
            Item::Stop => c.set_state_stop(n, None),
            Item::On(l) => c.set_state_on(l, n, None),
            Item::Air(l) => c.set_state_air(l, n, None),
            Item::Config(l) => c.set_state_config(l, n, None),
            Item::Place(l, _) => c.set_state_place(l, n, None),
            Item::Shift(g) => c.set_group_state_shift(*g, n, None),
            Item::ZShift(l, g) => c.set_zgroup_state_shift(l, *g, n, None),
            Item::Path => {
                c.set_state_path(n, None);
            }
            Item::Comment(k) => {
                if let Some(m) = c.mc_comments.get_mut(*k) {
                    m.values.remove(n);
                }
            }
        }
    }
}

/// 場所 l の要素の面の行: どれかの状態が上書きしている面の値（asph は値の入った番号ごと）
fn face_items(c: &Combo, l: &Loc) -> Vec<Face> {
    let own = c.state_edits(l);
    let mut out: Vec<Face> = Vec::new();
    for e in own.values().flatten() {
        // 並びの値（非球面の係数・座標ブレークの偏心と傾き）は 0 でない番号ごとの行
        let listed = e.field == "asph" || e.field == format!("{CB_FIELD}cb");
        let idxs: Vec<Option<usize>> = if listed {
            let n = own
                .values()
                .flatten()
                .filter(|x| x.surface == e.surface && x.field == e.field)
                .filter_map(|x| x.value.as_array().map(Vec::len))
                .max()
                .unwrap_or(0);
            (0..n)
                .filter(|&i| {
                    own.values().flatten().any(|x| {
                        x.surface == e.surface
                            && x.field == e.field
                            && x.value
                                .get(i)
                                .and_then(Value::as_f64)
                                .is_some_and(|v| v != 0.0)
                    })
                })
                .map(Some)
                .collect()
        } else {
            vec![None]
        };
        for idx in idxs {
            let f = Face {
                loc: l.clone(),
                surf: e.surface,
                field: e.field.clone(),
                idx,
            };
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out.sort_by(|a, b| (a.surf, &a.field, a.idx).cmp(&(b.surf, &b.field, b.idx)));
    out
}

/// 状態で変えた面の行の表示（試験用。言語の設定によらず英語の名前）
#[cfg(test)]
pub(crate) fn face_rows(c: &Combo) -> Vec<String> {
    items(c, false, &[])
        .iter()
        .filter(|it| matches!(it, Item::Face(_)))
        .map(|it| it.label(c))
        .collect()
}

/// 表の行。all なら状態で変えていない値（要素の ON/OFF・後の空気・構成、群の移動、系の値）も。pinned は足した行
fn items(c: &Combo, all: bool, pinned: &[Item]) -> Vec<Item> {
    // ピックアップのある行は値が基本と同じでも出す
    let mut pinned = pinned.to_vec();
    pinned.extend(picks::rows(c));
    let pinned = &pinned[..];
    let pin = |it: &Item| pinned.contains(it);
    let mut out = Vec::new();
    for q in SysQ::all(c) {
        let it = Item::Sys(q);
        if all || pinned.contains(&it) || c.state_names().any(|n| it.own(c, n)) {
            out.push(it);
        }
    }
    let stop = Item::Stop;
    if all || pinned.contains(&stop) || c.state_names().any(|n| stop.own(c, n)) {
        out.push(stop);
    }
    for l in c.all() {
        let Some(p) = c.get(&l) else { continue };
        let on = Item::On(l.clone());
        if p.kind().has_on() && (all || c.has_state_on(&l) || pin(&on)) {
            out.push(on);
        }
        let air = Item::Air(l.clone());
        if all || c.has_state_air(&l) || pin(&air) {
            out.push(air);
        }
        let cf = Item::Config(l.clone());
        if p.kind() == ElemKind::ZmxRange && (all || c.has_state_config(&l) || pin(&cf)) {
            out.push(cf);
        }
        let placed = (0..5).any(|k| pin(&Item::Place(l.clone(), k)));
        if p.has_state_place() && (c.has_state_place_values(&l) || placed) {
            let ks: &[usize] = if p.kind() == ElemKind::Mirror {
                &[2, 3]
            } else {
                &[0, 1, 2, 3, 4]
            };
            out.extend(ks.iter().map(|&k| Item::Place(l.clone(), k)));
        }
        for g in 0..p.zgroups().len() {
            if p.kind() == ElemKind::ZmxRange
                && (c.zgroup_has_state_shift(&l, g) || pin(&Item::ZShift(l.clone(), g)))
            {
                out.push(Item::ZShift(l.clone(), g));
            }
        }
        let mut faces: Vec<Item> = face_items(c, &l).into_iter().map(Item::Face).collect();
        for it in pinned {
            if matches!(it, Item::Face(f) if f.loc == l) && !faces.contains(it) {
                faces.push(it.clone());
            }
        }
        out.extend(faces);
    }
    for (g, d) in c.groups().into_iter().enumerate() {
        if c.group_has_state_shift(g) || (all && !d.role.is_empty()) || pin(&Item::Shift(g)) {
            out.push(Item::Shift(g));
        }
    }
    if c.any_state_path() || (all && !c.path().is_empty()) || pin(&Item::Path) {
        out.push(Item::Path);
    }
    out.extend((0..c.mc_comments.len()).map(Item::Comment));
    out
}

/// 行を足す: どの状態も今の値（状態の値・無ければ基本の値）を持つ行にする（OpticStudio で行を足したときと同じ）。
/// 状態が無ければ構成を 2 つ（Config 1・Config 2）足す
pub(crate) fn add_row(c: &mut Combo, view: &mut View, it: Item, now: FaceNow) {
    // ロックした要素の面の値は変えない
    if let Item::Face(f) = &it {
        if c.get(&f.loc).is_none_or(|p| p.locked()) {
            return;
        }
    }
    if c.state_count() == 0 {
        c.add_state("Config 1", None);
        c.add_state("Config 2", Some("Config 1"));
    }
    if let Item::Face(f) = &it {
        let cx = Cx {
            now,
            cache: &view.base_cache,
        };
        for n in c.state_list() {
            let key = Face {
                idx: None,
                ..f.clone()
            };
            if let Some(v) = key.raw(c, Some(&n), cx.now, cx.cache) {
                if c.state_edit(&f.loc, &n, f.surf, &f.field).is_none() {
                    c.set_state_edit(&f.loc, &n, f.surf, &f.field, v);
                }
            }
        }
    }
    if !view.pinned.contains(&it) {
        view.pinned.push(it);
    }
}

/// 表の行 r（描いた時の rows の番号）を消す。後ろから消す（コメント行を消すと後ろのコメント行の番号が詰まる）
fn remove_rows(
    c: &mut Combo,
    view: &mut View,
    rows: &[Item],
    r: std::ops::RangeInclusive<usize>,
    now: FaceNow,
) {
    let mut sel: Vec<&Item> = r.filter_map(|i| rows.get(i)).collect();
    // コメント行は番号で指し、消すと後ろの番号が詰まるので、表の並び（入れ替えた順）でなく番号の大きい順に消す
    sel.sort_by_key(|it| {
        std::cmp::Reverse(match it {
            Item::Comment(k) => Some(*k),
            _ => None,
        })
    });
    for it in sel {
        remove_row(c, view, it, now);
    }
}

/// 行を消す: どの状態の値も基本の値に戻す（コメント行は行ごと消す）
fn remove_row(c: &mut Combo, view: &mut View, it: &Item, now: FaceNow) {
    picks::remove_row_picks(c, it);
    if let Item::Comment(k) = it {
        if *k < c.mc_comments.len() {
            c.mc_comments.remove(*k);
            picks::shift_comment_order(c, *k);
        }
        return;
    }
    let cx = Cx {
        now,
        cache: &view.base_cache,
    };
    for n in c.state_list() {
        it.clear_cx(c, &n, &cx);
    }
    view.pinned.retain(|x| x != it);
}

/// 「+ 行」のメニュー: 系の値（波長・開口・視野・その他）、絞りの面、要素ごと（ON/OFF・後の空気・偏心と傾き・
/// 面ごとの値）、群の移動をグループの下の欄で選ぶ
fn add_row_menu(ui: &mut Ui, c: &mut Combo, view: &mut View, now: FaceNow) -> bool {
    let add: std::cell::RefCell<Option<Item>> = Default::default();
    let comment = std::cell::Cell::new(false);
    crate::widgets::menu::menu_button(ui, tr("+ Row"), |ui| {
        // 表にある行（欄を開いているときだけ求める）
        let shown = items(c, false, &view.pinned);
        // まだ表に無い行の欄（押すとその行を足す）
        let pick = |ui: &mut Ui, it: Item, label: String| {
            if !shown.contains(&it) && ui.button(label).clicked() {
                *add.borrow_mut() = Some(it);
                ui.close();
            }
        };
        let sys = SysQ::all(c);
        let groups = [
            tr("Wavelengths"),
            tr("Aperture"),
            tr("Fields"),
            tr("Other system values"),
        ];
        for (g, name) in groups.into_iter().enumerate() {
            crate::widgets::menu::menu_button(ui, name, |ui| {
                for q in sys.iter().filter(|q| q.group() == g) {
                    pick(ui, Item::Sys(*q), q.label());
                }
            });
        }
        pick(ui, Item::Stop, tr("Stop surface").into());
        if ui.button(tr("Comment row")).clicked() {
            comment.set(true);
            ui.close();
        }
        ui.separator();
        let locs: Vec<Loc> = c
            .all()
            .into_iter()
            .filter(|l| {
                c.get(l)
                    .is_some_and(|p| !matches!(p.kind(), ElemKind::Splitter | ElemKind::Aperture))
            })
            .collect();
        if locs.is_empty() {
            ui.weak(tr("No elements"));
        }
        for l in &locs {
            let Some(p) = c.get(l) else { continue };
            crate::widgets::menu::menu_button(ui, el_name(c, l), |ui| {
                if p.kind().has_on() {
                    pick(ui, Item::On(l.clone()), tr("ON / OFF").into());
                }
                pick(ui, Item::Air(l.clone()), tr("Air after").into());
                if p.kind() == ElemKind::ZmxRange {
                    pick(ui, Item::Config(l.clone()), tr("Config").into());
                }
                if p.has_state_place() {
                    let ks: &[usize] = if p.kind() == ElemKind::Mirror {
                        &[2, 3]
                    } else {
                        &[0, 1, 2, 3, 4]
                    };
                    for &k in ks {
                        pick(ui, Item::Place(l.clone(), k), PLACE[k].to_string());
                    }
                }
                if p.locked() {
                    ui.weak(tr("The element is locked"));
                    return;
                }
                ui.separator();
                face_menu(ui, l, now, view, &mut |f| {
                    *add.borrow_mut() = Some(Item::Face(f));
                });
            });
        }
        let gs: Vec<usize> = (0..c.groups().len()).collect();
        if !gs.is_empty() {
            ui.separator();
            for g in gs {
                let it = Item::Shift(g);
                let label = it.label(c);
                pick(ui, it, label);
            }
        }
    });
    if comment.get() {
        add_comment(c);
        return true;
    }
    match add.into_inner() {
        Some(it) => {
            add_row(c, view, it, now);
            true
        }
        None => false,
    }
}

/// コメントの行を足す（状態が無ければ構成を 2 つ足す）
fn add_comment(c: &mut Combo) {
    if c.state_count() == 0 {
        c.add_state("Config 1", None);
        c.add_state("Config 2", Some("Config 1"));
    }
    c.mc_comments.push(Default::default());
}

/// 要素 l の面ごとの値の欄（面は今の系から読めた面。読めなければ番号を打つ）。選んだ面の値を add へ
fn face_menu(ui: &mut Ui, l: &Loc, now: FaceNow, view: &mut View, add: &mut dyn FnMut(Face)) {
    let face = |surf: usize, field: &str, idx: Option<usize>| Face {
        loc: l.clone(),
        surf,
        field: field.to_string(),
        idx,
    };
    let fields = |ui: &mut Ui, surf: usize, add: &mut dyn FnMut(Face)| {
        for (f, list) in FACE_FIELDS {
            if ui.button(field_label(f, None)).clicked() {
                add(face(surf, f, list.then_some(0)));
                ui.close();
            }
        }
    };
    let n = (0..999)
        .take_while(|&i| now(&face(i, "r", None)).is_some())
        .count();
    for i in 0..n {
        let r = now(&face(i, "r", None))
            .and_then(|v| v.as_f64())
            .filter(|r| r.is_finite() && *r != 0.0);
        let label = match r {
            Some(r) => format!(
                "{}  (r {})",
                trf("Surface {}", &[&(i + 1)]),
                crate::json_view::fmt_num(r)
            ),
            None => trf("Surface {}", &[&(i + 1)]),
        };
        crate::widgets::menu::menu_button(ui, label, |ui| fields(ui, i, add));
    }
    // 座標ブレーク（座標ブレークだけを数えた番号）: 無視と偏心・傾き
    let ncb = (0..999)
        .take_while(|&i| now(&face(i, &format!("{CB_FIELD}cb"), None)).is_some())
        .count();
    for i in 0..ncb {
        crate::widgets::menu::menu_button(ui, trf("Coordinate break {}", &[&(i + 1)]), |ui| {
            let ign = format!("{CB_FIELD}ignore");
            if ui.button(field_label(&ign, None)).clicked() {
                add(face(i, &ign, None));
                ui.close();
            }
            for (k, name) in PLACE.iter().enumerate() {
                if ui.button(*name).clicked() {
                    add(face(i, &format!("{CB_FIELD}cb"), Some(k)));
                    ui.close();
                }
            }
        });
    }
    if n == 0 {
        // 今の系に無い要素（OFF など）は面の番号を打つ
        ui.horizontal(|ui| {
            ui.label(tr("Surface"));
            let mut k = view.add_surf + 1;
            ui.add(crate::widgets::Num::new(&mut k).range(1..=999))
                .on_hover_text(tr(
                    "Surfaces are counted within the element from 1, without coordinate breaks. Every configuration starts with its current value",
                ));
            view.add_surf = k - 1;
        });
        fields(ui, view.add_surf, add);
    }
}

/// 構成（状態）の列の見出しの右クリック: 写して足す・名前を変える・消す
#[derive(Debug, Clone)]
enum HeadAct {
    Copy(String),
    /// 基本の値の構成をその右に足す
    NewBase(String),
    /// どの行もその構成のピックアップにした構成をその右に足す
    WithPicks(String),
    Move(String, isize),
    Remove(String),
}

/// 状態の表。値を変えたら true（呼ぶ側が組み直す）。now は今の系の面の値（面の行の基本の値）、stops は絞りにできる
/// 要素の面（今の系の要素の面）
pub(crate) fn ui(
    ui: &mut Ui,
    c: &mut Combo,
    view: &mut View,
    now: FaceNow,
    stops: &[(Loc, usize)],
    surf_no: SurfNo,
    ranges: &[lensbench_project::ranges::Range],
) -> bool {
    let weak = theme::weak_text(ui.visuals());
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        let from = c.active_state().map(str::to_string);
        let hint = match &from {
            Some(n) => trf("Add a configuration (state) copied from {}", &[n]),
            None => tr("Add a configuration (state) with the base values").to_string(),
        };
        if ui
            .button(tr("+ Configuration"))
            .on_hover_text(hint)
            .clicked()
        {
            let name = format!("Config {}", c.state_count() + 1);
            let name = if c.has_state(&name) {
                c.free_state_name(&name)
            } else {
                name
            };
            view.pending.push(McEdit::AddState {
                name,
                after: from.clone(),
                from,
            });
        }
        changed |= add_row_menu(ui, c, view, now);
        if c.state_count() != 0 {
            ui.checkbox(&mut view.all, tr("Show values not changed in any state"));
        }
        rename_ui(ui, c, view);
        if let Some(e) = &view.rename_err {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    });
    if c.state_count() == 0 {
        ui.add_space(8.0);
        ui.label(tr(
            "No configurations yet. Add one with + Configuration, or add a row (states are the configurations of a combination: system values, element ON/OFF, spacing, decenter and tilt, group shift, surface values, .zmx configuration).",
        ));
        return changed;
    }
    ui.label(
        RichText::new(tr(
            "Double-click a column header to make it the current configuration; right-click it to copy, insert, move, rename or delete. Right-click a cell to use the base value or pick up another configuration or row. Empty a cell (Delete) to use the base value",
        ))
        .small()
        .color(weak),
    );
    // 面の行の基本の値を覚える（今の状態が上書きしていないときの今の系の値）
    let cur = c.active_state().map(str::to_string);
    let rows = items(c, view.all, &view.pinned);
    for it in &rows {
        if let Item::Face(f) = it {
            let key = Face {
                idx: None,
                ..f.clone()
            };
            let own = cur.as_deref().is_some_and(|n| it.own(c, n));
            if !own {
                if let Some(v) = now(&key) {
                    view.base_cache.insert(key, v);
                }
            }
        }
    }
    // 行の並び（右クリック・Ctrl+Shift+↑↓ で入れ替えた順。組合せに保存し、元に戻すの対象）
    let mut rows = rows;
    picks::sort_rows(c, &mut rows);
    let mut srows: Vec<sheet_view::Row> = rows.iter().cloned().map(sheet_view::Row::It).collect();
    if c.state_names().any(|n| c.has_state_more(n)) {
        srows.push(sheet_view::Row::More);
    }
    let cols: Vec<Option<String>> = std::iter::once(None)
        .chain(c.state_list().into_iter().map(Some))
        .collect();
    // 覚えた値は表を描く間だけ借りる（毎フレーム写さない）
    let mut sh = sheet_view::McSheet {
        c: &mut *c,
        rows: srows,
        cols,
        now,
        cache: &view.base_cache,
        stops,
        surf_no,
        ranges,
        acts: Default::default(),
    };
    changed |= crate::widgets::sheet::show(ui, "state_table", &mut view.sheet, &mut sh);
    let acts = sh.acts.take();
    let mut head = None;
    for a in acts {
        match a {
            sheet_view::Act::Head(h) => head = Some(h),
            sheet_view::Act::Current(s) => {
                c.state = s;
                changed = true;
            }
            sheet_view::Act::Rename(n) => {
                view.renaming = Some((n.clone(), n));
                view.rename_err = None;
            }
            sheet_view::Act::Clear(i, n) => view.pending.push(McEdit::Clear(rows[i].clone(), n)),
            sheet_view::Act::Set(i, st, v) => {
                view.pending.push(McEdit::Set(rows[i].clone(), st, v))
            }
            sheet_view::Act::Pick(i, n, a) => {
                match a {
                    Some((src, k, o)) => picks::set_pick(c, &rows[i], &n, &src, k, o),
                    None => picks::remove_pick(c, &rows[i], &n),
                }
                changed = true;
            }
            sheet_view::Act::Remove(r) => {
                remove_rows(c, view, &rows, r, now);
                changed = true;
            }
            sheet_view::Act::Add(Some(it)) => {
                add_row(c, view, it, now);
                changed = true;
            }
            sheet_view::Act::Add(None) => {
                add_comment(c);
                changed = true;
            }
            sheet_view::Act::Swap(a) => {
                // 並べた順は組合せに持つ（保存し、元に戻すの対象）
                if a + 1 < rows.len() {
                    rows.swap(a, a + 1);
                    picks::set_order(c, &rows);
                    changed = true;
                }
            }
        }
    }
    match head {
        Some(HeadAct::Copy(n)) => view.pending.push(McEdit::AddState {
            name: c.free_state_name(&n),
            from: Some(n.clone()),
            after: Some(n),
        }),
        Some(HeadAct::NewBase(n)) => view.pending.push(McEdit::AddState {
            name: c.next_config_name(),
            from: None,
            after: Some(n),
        }),
        Some(HeadAct::WithPicks(n)) => {
            changed |= picks::add_state_with_picks(c, &n, &rows).is_some();
        }
        Some(HeadAct::Move(n, d)) => view.pending.push(McEdit::MoveState(n, d)),
        Some(HeadAct::Remove(n)) => view.pending.push(McEdit::RemoveState(n)),
        None => {}
    }
    // 変えた値をピックアップの先にも
    if changed {
        apply_picks(c, &view.base_cache, now);
    }
    changed
}

/// 名前を変えている構成の欄（Enter で決める、Esc でやめる）
fn rename_ui(ui: &mut Ui, c: &Combo, view: &mut View) {
    let Some((from, to)) = view.renaming.as_mut() else {
        return;
    };
    let lbl = ui.label(trf("Rename {}", &[&from.as_str()]));
    let r = ui
        .add(egui::TextEdit::singleline(to).desired_width(100.0))
        .labelled_by(lbl.id);
    if !r.has_focus() && !r.lost_focus() {
        r.request_focus();
    }
    if r.lost_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let (from, to) = (from.clone(), to.trim().to_string());
            // 確かめは組合せの名前を変えるときと同じ（Combo::rename_state）
            if to.is_empty() {
                view.rename_err = Some(tr("The state name is empty").into());
            } else if to != from && c.has_state(&to) {
                view.rename_err = Some(trf("There is already a state named {}", &[&to]));
            } else if to != from {
                view.pending.push(McEdit::RenameState(from, to));
            }
        }
        view.renaming = None;
    }
}

/// ピックアップを全部当てる（値を変えたあと）。変えたか
pub(crate) fn apply_picks(c: &mut Combo, cache: &HashMap<Face, Value>, now: FaceNow) -> bool {
    picks::apply(c, &Cx { now, cache })
}

/// ピックアップの操作: (元の構成（空は基本）, 倍率, オフセット)。None はやめる
type PickAct = Option<(picks::Src, f64, f64)>;

/// ピックアップの値の表示
fn val_text(c: &Combo, v: &Val) -> String {
    match v {
        Val::Bool(b) => if *b { "1" } else { "0" }.into(),
        Val::Num(x) => crate::json_view::fmt_num(*x),
        Val::Int(k) => k.to_string(),
        Val::Text(t) => t.clone(),
        Val::Choice(k, keys) => keys.get(*k).copied().unwrap_or("—").into(),
        Val::Stop(at) => stop_label(c, at),
        Val::Unknown => "—".into(),
    }
}

/// セルの右クリックのピックアップの項目: 元の構成を選ぶ（同じ行か、同じ持ち主の別の行）・倍率とオフセットを変える・
/// やめる。rows は元にできる別の行（表示の名前・行の名前）、ok(行の名前, 構成) は元にできるか（輪にならないか）。
/// act に (元, 倍率, オフセット) か、やめるなら None を渡す
fn pick_menu(
    ui: &mut Ui,
    cols: &[Option<String>],
    ok: &dyn Fn(&str, &str) -> bool,
    rows: &[(String, String)],
    pk: Option<&crate::combo::McPick>,
    act: &mut dyn FnMut(PickAct),
) {
    let (scale, offset) = pk.map_or((1.0, 0.0), |m| (m.scale, m.offset));
    // 行 row の元にできる構成の欄（輪になる構成は除く）
    let mut confs = |ui: &mut Ui, row: &str| {
        for col in cols {
            let from = col.clone().unwrap_or_default();
            if !ok(row, &from) {
                continue;
            }
            let label = col.clone().unwrap_or_else(|| tr("Base").to_string());
            let on = pk.is_some_and(|m| m.from == from && m.row == row);
            if ui.selectable_label(on, label).clicked() {
                let src = picks::Src {
                    from,
                    row: row.to_string(),
                };
                act(Some((src, scale, offset)));
                ui.close();
            }
        }
    };
    crate::widgets::menu::menu_button(ui, tr("Pick up from"), |ui| confs(ui, ""));
    if !rows.is_empty() {
        crate::widgets::menu::menu_button(ui, tr("Pick up from another row"), |ui| {
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    for (label, key) in rows {
                        let on = pk.is_some_and(|m| m.row == *key);
                        let label = if on {
                            RichText::new(label).strong()
                        } else {
                            RichText::new(label)
                        };
                        crate::widgets::menu::menu_button(ui, label, |ui| confs(ui, key));
                    }
                });
        });
    }
    if let Some(m) = pk {
        let (mut k, mut o) = (m.scale, m.offset);
        ui.horizontal(|ui| {
            ui.label("×");
            let a = ui
                .add(crate::widgets::Num::new(&mut k).max_decimals(6))
                .accessible_name(tr("Scale"));
            ui.label("+");
            let b = ui
                .add(crate::widgets::Num::new(&mut o).max_decimals(6))
                .accessible_name(tr("Offset"));
            if a.changed() || b.changed() {
                let src = picks::Src {
                    from: m.from.clone(),
                    row: m.row.clone(),
                };
                act(Some((src, k, o)));
            }
        });
        if ui.button(tr("Remove pickup")).clicked() {
            act(None);
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests;
