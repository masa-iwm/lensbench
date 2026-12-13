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

mod cells;
mod edits;
mod faces;
mod pick_ops;
pub(crate) mod picks;
mod read;
mod sheet_view;
pub(crate) use edits::McEdit;
use faces::face_items;
pub(crate) use picks::{
    from_states as picks_from_states, order_from_json, order_json, to_states as picks_to_states,
    zgroup_removed,
};
#[cfg(test)]
use picks::{remap_index_picks, remap_index_rank};
pub(crate) use read::{McDoc, McRead};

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
    /// 表の選択と書き換え中の文字
    pub sheet: crate::widgets::sheet::SheetState,
    /// 描いた後に当てる編集（[`McEdit`]。当てる側が取り出す）
    pub pending: Vec<McEdit>,
}

/// 要素の面の値（多重構成の面の行）。面は要素の面のうち座標ブレークを除いた番号、field は面の値の名前
/// （[`lensbench_core::edit::SURF_FIELDS`]）、idx は並びの値（asph）の何番目か
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Face {
    /// 要素のブロックの id（[`Combo::ids_all`]）
    pub id: Id,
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

/// 行の値を持つ要素（ブロックの id、[`Combo::ids_all`]）。要素を足しても消しても同じ要素を指す
pub(crate) type Id = String;

/// 表の 1 行が指す値
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Item {
    Sys(SysQ),
    /// 絞りの面（多重構成の STPS）
    Stop,
    Face(Face),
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
    /// コメント行（[`Combo::mc_comments`] の番号。OpticStudio の MCOM）
    Comment(usize),
}

impl Item {
    /// 行の値を持つ要素の id（要素の行でなければ None）
    pub(crate) fn id(&self) -> Option<&str> {
        match self {
            Item::Face(f) => Some(&f.id),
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
    Stop(Option<(Id, usize)>),
    /// 読めない（今の系に無い面の基本の値など）。打ち込めば値になる
    Unknown,
}

/// 面の値を読む: 今の系の面の値（基本の値。読めなければ None）
pub(crate) type FaceNow<'a> = &'a dyn Fn(&Face) -> Option<Value>;

/// 要素（id）の面の、今の系の通しの面番号（OpticStudio の面番号、物体面が 0）。`cb` は座標ブレークだけを数えた要素の面の番号。
/// 今の系に無い面（面の表がまだ無いときも）は None
pub(crate) type SurfNo<'a> = &'a dyn Fn(&str, usize, bool) -> Option<usize>;

const AP_KEYS: [&str; 6] = ["epd", "fnum", "na", "float", "pwfn", "cone"];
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

    /// 系 c（組合せか文書の系の値）の、状態 st（None は基本）の値を v にする（None は状態 st の値をやめる。基本の
    /// 値はやめられない）。基本の開口の種類は呼ぶ側（前の絞りの径も付いていく）
    pub(crate) fn write<S: SysParts>(self, c: &mut S, st: Option<&str>, v: Option<&Val>) {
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
                    if c.state_project(n)
                        .keys()
                        .all(|k| !crate::combo::state_sys::SNAP_KEYS.contains(&k.as_str()))
                    {
                        c.set_state_has_sys(n, false);
                    }
                }
            }
            (None, None) => {}
        }
    }

    /// 系の値の行の全部（波長・視野は基本と状態の最大の数まで）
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

/// 表を描くときに読むもの
struct Cx<'a> {
    now: FaceNow<'a>,
    cache: &'a HashMap<Face, Value>,
}

/// 表に出す行 it の状態 st の値（試験用、[`Item::shown`]）
#[cfg(test)]
pub(crate) fn shown_value(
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
fn el_name(c: &dyn McRead, id: &str) -> String {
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

fn place_get(c: &Combo, l: &[usize], st: Option<&str>, k: usize) -> f64 {
    let pl = c.place_in(l, st);
    if k < 2 {
        pl.decenter[k]
    } else {
        pl.tilt[k - 2]
    }
}

impl Item {
    /// 行の要素の場所（要素の行でない・要素が無ければ None）
    fn at(&self, c: &Combo) -> Option<Loc> {
        c.loc_of(self.id()?)
    }

    /// 要素の行なら要素の場所（要素が無ければ None）、要素の行でなければ空の場所
    #[cfg(test)]
    fn at_or_none(&self, c: &Combo) -> Option<Loc> {
        match self.id() {
            Some(id) => c.loc_of(id),
            None => Some(Vec::new()),
        }
    }

    fn label(&self, c: &dyn McRead) -> String {
        let el = || el_name(c, self.id().unwrap_or_default());
        match self {
            Item::Sys(q) => q.label(),
            Item::Stop => tr("Stop surface").into(),
            Item::Face(f) => f.label(c),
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
        }
    }

    /// 表に出す値: 状態 st の行のピックアップは元の行の今の値から求める（文書は状態を当てるときにピックアップを
    /// 当てるので、書いてある値は元の値が変わると古い。面の欄のピックアップは展開が当てるので、状態を当てた写しも
    /// 古い値を持つ）
    fn shown(&self, c: &dyn McRead, st: Option<&str>, cx: &Cx) -> Option<Val> {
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
    fn get(&self, c: &dyn McRead, st: Option<&str>, cx: &Cx) -> Option<Val> {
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
        })
    }

    /// 動かす量の範囲（プロジェクトの `ranges`）の住所。範囲を書ける行（後の空気・偏心と傾き・群の移動・物体距離）
    /// でなければ None
    fn range_key(&self, c: &Combo) -> Option<String> {
        let at = self.at(c).unwrap_or_default();
        let l = &at;
        const KEYS: [&str; 5] = ["decenter/0", "decenter/1", "tilt/0", "tilt/1", "tilt/2"];
        match self {
            Item::Air(_) => Some(format!("{}.t", c.air_key(l, 0)?)),
            Item::Place(_, k) => Some(format!("{}.{}", c.elem_key(l)?, KEYS.get(*k)?)),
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
        let at = self.at(c).unwrap_or_default();
        let l = &at;
        match self {
            Item::Face(_) => c.get(l).is_some_and(|p| p.locked()),
            Item::Air(_) | Item::Place(_, _) => c.get(l).is_some_and(Pick::fixed),
            _ => false,
        }
    }

    /// 状態 st（None は基本）の値を v に
    #[cfg(test)]
    fn set(&self, c: &mut Combo, st: Option<&str>, v: Val, cx: &Cx) {
        // 要素の行の要素が無ければ何もしない
        let Some(at) = self.at_or_none(c) else { return };
        let l = &at;
        let key = st.map(str::to_string);
        match (self, v) {
            // 基本の開口の種類は前の絞りの径も付いていく（EPD から替えても絞りの径は同じ）
            (Item::Sys(SysQ::ApType), Val::Choice(i, _)) if st.is_none() => {
                if let Some(&k) = ApertureKind::ALL.get(i) {
                    c.set_aperture_kind(k);
                }
            }
            (Item::Sys(q), v) => q.write(c, st, Some(&v)),
            (Item::Stop, Val::Stop(at)) => {
                let at = match at {
                    Some((id, i)) => match c.loc_of(&id) {
                        Some(l) => Some((l, i)),
                        None => return,
                    },
                    None => None,
                };
                match st {
                    Some(n) if at == c.base_stop() => c.set_state_stop(n, None),
                    Some(n) => c.set_state_stop(n, at),
                    None => c.set_stop_face(at),
                }
            }
            (Item::Face(f), v) => {
                if c.get(l).is_none_or(|p| p.locked()) {
                    return;
                }
                let old = f.raw(c, st, cx.now, cx.cache);
                let Some(x) = face_json(&f.field, &v, f.idx, old.as_ref()) else {
                    return;
                };
                if let Some(n) = st {
                    c.set_state_edit(l, n, f.surf, &f.field, x);
                } else if let Some(p) = c.get_mut(l) {
                    // 表の欄は数の値で、面の種類を変えない（上書きで書けない値にならない）
                    let _ = p.write_face(f.surf, &f.field, x);
                }
            }
            (Item::On(_), Val::Bool(b)) => match key {
                Some(n) => c.set_state_on(l, &n, Some(b)),
                None => {
                    if let Some(p) = c.get_mut(l) {
                        p.set_on(b);
                    }
                }
            },
            (Item::Air(_), Val::Num(x)) => {
                if let Some(mut v) = c.air_at_mut(l, st) {
                    *v = x.max(0.0);
                }
            }
            (Item::Config(_), Val::Int(k)) => {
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
            (Item::Place(_, k), Val::Num(x)) => {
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
            (Item::ZShift(_, g), Val::Num(x)) => match key {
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
    #[cfg(test)]
    fn clear_cx(&self, c: &mut Combo, n: &str, cx: &Cx) {
        if let Item::Face(f @ Face { idx: Some(i), .. }) = self {
            let Some(at) = c.loc_of(&f.id) else { return };
            let l = &at;
            let base = f.raw(c, None, cx.now, cx.cache);
            let own = c.state_edit(l, n, f.surf, &f.field);
            if let (Some(Value::Array(mut a)), Some(Value::Array(b))) = (own, base) {
                let bi = b.get(*i).cloned().unwrap_or(json!(0.0));
                if *i < a.len() {
                    a[*i] = bi;
                }
                if a == b {
                    c.clear_state_edit(l, n, f.surf, &f.field);
                } else {
                    c.set_state_edit(l, n, f.surf, &f.field, Value::Array(a));
                }
                return;
            }
        }
        self.clear(c, n);
    }

    /// 状態 n で変えた値をやめる（基本の値に戻す）
    #[cfg(test)]
    fn clear(&self, c: &mut Combo, n: &str) {
        let Some(at) = self.at_or_none(c) else { return };
        let l = &at;
        match self {
            Item::Sys(q) => q.write(c, Some(n), None),
            Item::Face(f) => c.clear_state_edit(l, n, f.surf, &f.field),
            Item::Stop => c.set_state_stop(n, None),
            Item::On(_) => c.set_state_on(l, n, None),
            Item::Air(_) => c.set_state_air(l, n, None),
            Item::Config(_) => c.set_state_config(l, n, None),
            Item::Place(_, _) => c.set_state_place(l, n, None),
            Item::Shift(g) => c.set_group_state_shift(*g, n, None),
            Item::ZShift(_, g) => c.set_zgroup_state_shift(l, *g, n, None),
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
fn items(c: &dyn McRead, all: bool, pinned: &[Item]) -> Vec<Item> {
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
    for (g, _) in c.groups().into_iter().enumerate() {
        let it = Item::Shift(g);
        if owned(&it) || (all && c.group_role(g)) || pin(&it) {
            out.push(it);
        }
    }
    if owned(&Item::Path) || (all && !c.path_at(None).is_empty()) || pin(&Item::Path) {
        out.push(Item::Path);
    }
    out.extend((0..c.comment_count()).map(Item::Comment));
    out
}

/// 行を足す: どの状態も今の値（状態の値・無ければ基本の値）を持つ行にする（OpticStudio で行を足したときと同じ）。
/// 状態が無ければ構成を 2 つ（Config 1・Config 2）足す
#[cfg(test)]
pub(crate) fn add_row(c: &mut Combo, view: &mut View, it: Item, now: FaceNow) {
    if !row_addable(c, &it) {
        return;
    }
    add_row_values(c, &it, &view.base_cache, now);
    if !view.pinned.contains(&it) {
        view.pinned.push(it);
    }
}

/// 行を足せるか（ロックした要素の面の値は変えない）
fn row_addable(c: &Combo, it: &Item) -> bool {
    match it {
        Item::Face(f) => c
            .loc_of(&f.id)
            .and_then(|l| c.get(&l))
            .is_some_and(|p| !p.locked()),
        _ => true,
    }
}

/// [`add_row`] の組合せの値の側（見え方の足した行は呼ぶ側）
#[cfg(test)]
pub(crate) fn add_row_values(c: &mut Combo, it: &Item, cache: &HashMap<Face, Value>, now: FaceNow) {
    if c.state_count() == 0 {
        c.add_state("Config 1", None);
        c.add_state("Config 2", Some("Config 1"));
    }
    if let Some((f, l)) = match it {
        Item::Face(f) => c.loc_of(&f.id).map(|l| (f, l)),
        _ => None,
    } {
        let cx = Cx { now, cache };
        for n in c.state_list() {
            let key = Face {
                idx: None,
                ..f.clone()
            };
            if let Some(v) = key.raw(c, Some(&n), cx.now, cx.cache) {
                if c.state_edit(&l, &n, f.surf, &f.field).is_none() {
                    c.set_state_edit(&l, &n, f.surf, &f.field, v);
                }
            }
        }
    }
}

/// 行を組合せの上で消す（試験用。窓は [`McEdit::RemoveRows`]・[`McEdit::RemoveComments`]）
#[cfg(test)]
fn remove_row(c: &mut Combo, view: &mut View, it: &Item, now: FaceNow) {
    remove_row_values(c, it, &view.base_cache, now);
    view.pinned.retain(|x| x != it);
}

/// 行を消す: どの状態の値も基本の値に戻す（コメント行は行ごと消す）。組合せの側（見え方の足した行は呼ぶ側）
#[cfg(test)]
pub(crate) fn remove_row_values(
    c: &mut Combo,
    it: &Item,
    cache: &HashMap<Face, Value>,
    now: FaceNow,
) {
    picks::remove_row_picks(c, it);
    if let Item::Comment(k) = it {
        if *k < c.mc_comments.len() {
            c.mc_comments.remove(*k);
            picks::shift_comment_order(c, *k);
        }
        return;
    }
    let cx = Cx { now, cache };
    for n in c.state_list() {
        it.clear_cx(c, &n, &cx);
    }
}

/// 「+ 行」のメニュー: 系の値（波長・開口・視野・その他）、絞りの面、要素ごと（ON/OFF・後の空気・偏心と傾き・
/// 面ごとの値）、群の移動をグループの下の欄で選ぶ
fn add_row_menu(ui: &mut Ui, c: &Combo, view: &mut View, now: FaceNow) {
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
        let locs: Vec<(Loc, Id)> = c
            .ids_all()
            .into_iter()
            .filter(|(l, _)| {
                c.get(l)
                    .is_some_and(|p| !matches!(p.kind(), ElemKind::Splitter | ElemKind::Aperture))
            })
            .collect();
        if locs.is_empty() {
            ui.weak(tr("No elements"));
        }
        for (l, id) in &locs {
            let Some(p) = c.get(l) else { continue };
            crate::widgets::menu::menu_button(ui, el_name(c, id), |ui| {
                if p.kind().has_on() {
                    pick(ui, Item::On(id.clone()), tr("ON / OFF").into());
                }
                pick(ui, Item::Air(id.clone()), tr("Air after").into());
                if p.kind() == ElemKind::ZmxRange {
                    pick(ui, Item::Config(id.clone()), tr("Config").into());
                }
                if p.has_state_place() {
                    let ks: &[usize] = if p.kind() == ElemKind::Mirror {
                        &[2, 3]
                    } else {
                        &[0, 1, 2, 3, 4]
                    };
                    for &k in ks {
                        pick(ui, Item::Place(id.clone(), k), PLACE[k].to_string());
                    }
                }
                if p.locked() {
                    ui.weak(tr("The element is locked"));
                    return;
                }
                ui.separator();
                face_menu(ui, id, now, view, &mut |f| {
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
        view.pending.push(McEdit::AddComment);
        return;
    }
    if let Some(it) = add.into_inner().filter(|it| row_addable(c, it)) {
        if !view.pinned.contains(&it) {
            view.pinned.push(it.clone());
        }
        view.pending.push(McEdit::AddRow(it));
    }
}

/// コメントの行を組合せに足す（状態が無ければ構成を 2 つ足す）
#[cfg(test)]
pub(super) fn add_comment(c: &mut Combo) {
    if c.state_count() == 0 {
        c.add_state("Config 1", None);
        c.add_state("Config 2", Some("Config 1"));
    }
    c.mc_comments.push(Default::default());
}

/// 要素 l の面ごとの値の欄（面は今の系から読めた面。読めなければ番号を打つ）。選んだ面の値を add へ
fn face_menu(ui: &mut Ui, id: &str, now: FaceNow, view: &mut View, add: &mut dyn FnMut(Face)) {
    let face = |surf: usize, field: &str, idx: Option<usize>| Face {
        id: id.to_string(),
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

/// 状態の表。組合せは読むだけで、変える所は編集（[`View::pending`]）にする。表の欄で値を変えたら true。now は今の系の面の値（面の行の基本の値）、stops は絞りにできる
/// 要素の面（今の系の要素の面）
#[allow(clippy::too_many_arguments)]
pub(crate) fn ui(
    ui: &mut Ui,
    c: &Combo,
    view: &mut View,
    now: FaceNow,
    stops: &[(Id, usize)],
    surf_no: SurfNo,
    ranges: &[lensbench_project::ranges::Range],
    read: Option<&dyn McRead>,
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
        add_row_menu(ui, c, view, now);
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
    // 行と値は文書から読む（文書の正が無いときは組合せから）
    let rows = items(read.unwrap_or(c), view.all, &view.pinned);
    for it in &rows {
        if let Item::Face(f) = it {
            let key = Face {
                idx: None,
                ..f.clone()
            };
            let own = cur.as_deref().is_some_and(|n| read.unwrap_or(c).own(it, n));
            if !own {
                if let Some(v) = now(&key) {
                    view.base_cache.insert(key, v);
                }
            }
        }
    }
    // 行の並び（右クリック・Ctrl+Shift+↑↓ で入れ替えた順。見え方の `mc_order` に保存し、元に戻すの対象）
    let mut rows = rows;
    picks::sort_rows(&read.unwrap_or(c).order(), &mut rows);
    let mut srows: Vec<sheet_view::Row> = rows.iter().cloned().map(sheet_view::Row::It).collect();
    if c.state_names().any(|n| c.has_state_more(n)) {
        srows.push(sheet_view::Row::More);
    }
    let cols: Vec<Option<String>> = std::iter::once(None)
        .chain(c.state_list().into_iter().map(Some))
        .collect();
    // 覚えた値は表を描く間だけ借りる（毎フレーム写さない）
    let mut sh = sheet_view::McSheet {
        c,
        read,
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
            sheet_view::Act::Current(s) => view.pending.push(McEdit::Current(s)),
            sheet_view::Act::Rename(n) => {
                view.renaming = Some((n.clone(), n));
                view.rename_err = None;
            }
            sheet_view::Act::Clear(i, n) => view.pending.push(McEdit::Clear(rows[i].clone(), n)),
            sheet_view::Act::Set(i, st, v) => {
                view.pending.push(McEdit::Set(rows[i].clone(), st, v))
            }
            sheet_view::Act::Pick(i, n, a) => {
                view.pending.push(McEdit::Pick(rows[i].clone(), n, a))
            }
            sheet_view::Act::Remove(r) => {
                let sel: Vec<Item> = r.filter_map(|i| rows.get(i).cloned()).collect();
                view.pinned.retain(|x| !sel.contains(x));
                // コメント行は見え方（番号で指す）、ほかは文書の値
                let (cm, sel): (Vec<Item>, Vec<Item>) = sel
                    .into_iter()
                    .partition(|it| matches!(it, Item::Comment(_)));
                if !sel.is_empty() {
                    view.pending.push(McEdit::RemoveRows(sel));
                }
                let ks: Vec<usize> = cm
                    .iter()
                    .filter_map(|it| match it {
                        Item::Comment(k) => Some(*k),
                        _ => None,
                    })
                    .collect();
                if !ks.is_empty() {
                    view.pending.push(McEdit::RemoveComments(ks));
                }
            }
            sheet_view::Act::Add(Some(it)) => {
                if row_addable(c, &it) {
                    if !view.pinned.contains(&it) {
                        view.pinned.push(it.clone());
                    }
                    view.pending.push(McEdit::AddRow(it));
                }
            }
            sheet_view::Act::Add(None) => view.pending.push(McEdit::AddComment),
            sheet_view::Act::Swap(a) => {
                // 並べた順は見え方に持つ（保存し、元に戻すの対象）
                if a + 1 < rows.len() {
                    rows.swap(a, a + 1);
                    view.pending.push(McEdit::Order(rows.clone()));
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
        Some(HeadAct::WithPicks(n)) => view.pending.push(McEdit::WithPicks(n, rows.clone())),
        Some(HeadAct::Move(n, d)) => view.pending.push(McEdit::MoveState(n, d)),
        Some(HeadAct::Remove(n)) => view.pending.push(McEdit::RemoveState(n)),
        None => {}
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
#[cfg(test)]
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
#[cfg(test)]
mod tests_ops;
