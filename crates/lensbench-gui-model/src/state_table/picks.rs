//! マルチコンフィグのピックアップ（OpticStudio の構成のピックアップ: 構成 j の値 × 倍率 ＋ オフセット）。
//! 行の持ち主（要素か組合せ）に [`McPick`] を持ち、値は求めて各状態に書く

use super::*;
use lensbench_docedit::elem::McPick;
use lensbench_project::state_picks::{StatePick, ValueAt};
use std::collections::BTreeSet;

fn sys_key(q: SysQ) -> String {
    match q {
        SysQ::Wave(i) => format!("wave:{i}"),
        SysQ::WaveW(i) => format!("wwt:{i}"),
        SysQ::Primary => "primary".into(),
        SysQ::ApType => "atype".into(),
        SysQ::ApValue => "aper".into(),
        SysQ::FieldType => "ftype".into(),
        SysQ::FieldX(i) => format!("fx:{i}"),
        SysQ::FieldY(i) => format!("fy:{i}"),
        SysQ::FieldW(i) => format!("fwt:{i}"),
        SysQ::ObjDist => "objdist".into(),
        SysQ::Telecentric => "tele".into(),
        SysQ::Temperature => "temp".into(),
        SysQ::Pressure => "pres".into(),
        SysQ::AdjustIndex => "adjidx".into(),
    }
}

fn sys_of(k: &str) -> Option<SysQ> {
    let (h, i) = match k.split_once(':') {
        Some((h, i)) => (h, i.parse::<usize>().ok()),
        None => (k, None),
    };
    Some(match (h, i) {
        ("wave", Some(i)) => SysQ::Wave(i),
        ("wwt", Some(i)) => SysQ::WaveW(i),
        ("primary", None) => SysQ::Primary,
        ("atype", None) => SysQ::ApType,
        ("aper", None) => SysQ::ApValue,
        ("ftype", None) => SysQ::FieldType,
        ("fx", Some(i)) => SysQ::FieldX(i),
        ("fy", Some(i)) => SysQ::FieldY(i),
        ("fwt", Some(i)) => SysQ::FieldW(i),
        ("objdist", None) => SysQ::ObjDist,
        ("tele", None) => SysQ::Telecentric,
        ("temp", None) => SysQ::Temperature,
        ("pres", None) => SysQ::Pressure,
        ("adjidx", None) => SysQ::AdjustIndex,
        _ => return None,
    })
}

/// 行の持ち主（要素の id。組合せの行は None）と、持ち主の中での行の名前
pub fn key_of(it: &Item) -> (Option<Id>, String) {
    match it {
        Item::Sys(q) => (None, format!("sys:{}", sys_key(*q))),
        Item::Stop => (None, "stop".into()),
        Item::Path => (None, "path".into()),
        Item::Shift(g) => (None, format!("shift:{g}")),
        Item::Face(f) => (
            Some(f.id.clone()),
            match f.idx {
                Some(i) => format!("face:{}:{}:{i}", f.surf, f.field),
                None => format!("face:{}:{}", f.surf, f.field),
            },
        ),
        Item::On(l) => (Some(l.clone()), "on".into()),
        Item::Air(l) => (Some(l.clone()), "air".into()),
        Item::Config(l) => (Some(l.clone()), "config".into()),
        Item::Place(l, k) => (Some(l.clone()), format!("place:{k}")),
        Item::ZShift(l, g) => (Some(l.clone()), format!("zshift:{g}")),
        Item::Comment(k) => (None, format!("comment:{k}")),
        Item::Sensor(l) => (Some(l.clone()), "sensor".into()),
        Item::Source(id) => (None, format!("source:{id}")),
    }
}

/// [`key_of`] の逆
pub fn item_of(loc: Option<&str>, key: &str) -> Option<Item> {
    let (h, rest) = key.split_once(':').unwrap_or((key, ""));
    let num = |s: &str| s.parse::<usize>().ok();
    Some(match (loc, h) {
        (None, "sys") => Item::Sys(sys_of(rest)?),
        (None, "stop") => Item::Stop,
        (None, "path") => Item::Path,
        (None, "shift") => Item::Shift(num(rest)?),
        (None, "comment") => Item::Comment(num(rest)?),
        (None, "source") if !rest.is_empty() => Item::Source(rest.to_string()),
        (Some(l), "sensor") => Item::Sensor(l.to_string()),
        (Some(l), "face") => {
            let mut it = rest.split(':');
            let surf = num(it.next()?)?;
            let field = it.next()?.to_string();
            let idx = match it.next() {
                Some(i) => Some(num(i)?),
                None => None,
            };
            Item::Face(Face {
                id: l.to_string(),
                surf,
                field,
                idx,
            })
        }
        (Some(l), "on") => Item::On(l.to_string()),
        (Some(l), "air") => Item::Air(l.to_string()),
        (Some(l), "config") => Item::Config(l.to_string()),
        (Some(l), "place") => Item::Place(l.to_string(), num(rest)?),
        (Some(l), "zshift") => Item::ZShift(l.to_string(), num(rest)?),
        _ => return None,
    })
}

/// ピックアップの元: 状態 from（空なら基本）と行 row（空なら同じ行。[`row_key`]）
#[derive(Debug, Clone, PartialEq)]
pub struct Src {
    pub from: String,
    pub row: String,
}

impl Src {
    /// 同じ行の、状態 from（空なら基本）の値
    pub fn conf(from: &str) -> Src {
        Src {
            from: from.to_string(),
            row: String::new(),
        }
    }
}

/// 行 it がピックアップを持てるか（プロジェクトの値の住所で書けない行: 絞りの面・座標ブレークの面の値・コメント行・
/// id の無い群の移動は持てない）
pub fn pickable(c: &dyn McRead, it: &Item) -> bool {
    match it {
        // 品の参照はまるごと選ぶ値（倍率・オフセットが無い）
        Item::Stop | Item::Comment(_) | Item::Sensor(_) | Item::Source(_) => false,
        Item::Shift(g) => *g < c.groups().len(),
        Item::Face(f) => !f.field.starts_with(lensbench_docedit::face_items::CB_FIELD),
        _ => true,
    }
}

/// 行 it のピックアップの元にできる行 r の名前（同じ行は空。持ち主の違う要素の行・ピックアップを持てない行は元に
/// できないので None）
pub fn row_key(c: &dyn McRead, it: &Item, r: &Item) -> Option<String> {
    if !pickable(c, it) || !pickable(c, r) {
        return None;
    }
    if it == r {
        return Some(String::new());
    }
    let ((a, _), (b, k)) = (key_of(it), key_of(r));
    (b.is_none() || a == b).then_some(k)
}

/// ピックアップ m（持ち主 owner）の元の行
pub(super) fn src_item(owner: Option<&str>, m: &McPick) -> Option<Item> {
    if m.row.is_empty() {
        return item_of(owner, &m.key);
    }
    row_item(owner, &m.row)
}

/// 持ち主 owner の行の名前 row（同じ持ち主か組合せの行）の行
pub(super) fn row_item(owner: Option<&str>, row: &str) -> Option<Item> {
    item_of(owner, row).or_else(|| item_of(None, row))
}

/// 状態 to の行 it を、状態 from（空なら基本）の行 src から取ると輪になるか（src の値がピックアップをたどって
/// 状態 to の it から来る。自分自身も輪）
pub fn would_loop(c: &dyn McRead, it: &Item, to: &str, src: &Item, from: &str) -> bool {
    let (mut cur, mut st) = (src.clone(), from.to_string());
    // 行と状態ごとにピックアップは 1 つなので、たどる道は 1 本。長すぎる道も輪とみなす
    for _ in 0..256 {
        if st.is_empty() {
            return false;
        }
        if cur == *it && st == to {
            return true;
        }
        let Some(m) = c.pick(&cur, &st) else {
            return false;
        };
        let (owner, _) = key_of(&cur);
        let Some(s) = src_item(owner.as_deref(), &m) else {
            return false;
        };
        (cur, st) = (s, m.from.clone());
    }
    true
}

/// 行を並び order（保存の形、見え方の `mc_order`）の順に並べる（並びに無い行は元の順で後ろ）
pub fn sort_rows(order: &[(Option<String>, String)], rows: &mut [Item]) {
    let rank: HashMap<(Option<&str>, &str), usize> = order
        .iter()
        .enumerate()
        .map(|(i, (o, k))| ((o.as_deref(), k.as_str()), i))
        .collect();
    rows.sort_by_cached_key(|it| {
        let (o, k) = key_of(it);
        rank.get(&(o.as_deref(), k.as_str()))
            .copied()
            .unwrap_or(usize::MAX)
    });
}

/// 表の並び rows を保存の形（見え方の `mc_order`）に（文書に無い要素・群の行は捨てる）
pub(super) fn order_of(c: &dyn McRead, rows: &[Item]) -> Vec<(Option<String>, String)> {
    let mut ids: BTreeSet<String> = c.elems().into_iter().map(|e| e.id).collect();
    ids.extend(c.groups());
    rows.iter()
        .map(key_of)
        .filter(|(o, _)| o.as_ref().is_none_or(|id| ids.contains(id)))
        .collect()
}

/// 保存の形の並び v から、コメント行 k を消したときの並び（後ろのコメント行の番号を詰める）
pub(super) fn comment_removed(
    v: &[(Option<String>, String)],
    k: usize,
) -> Vec<(Option<String>, String)> {
    v.iter()
        .filter_map(|(o, key)| {
            let j = (o.is_none())
                .then(|| key.strip_prefix("comment:")?.parse::<usize>().ok())
                .flatten();
            match j {
                Some(j) if j == k => None,
                Some(j) if j > k => Some((None, format!("comment:{}", j - 1))),
                _ => Some((o.clone(), key.clone())),
            }
        })
        .collect()
}

/// ピックアップの値 v（状態 from の値）から状態 to の値
pub(super) fn picked(m: &McPick, v: Val) -> Option<Val> {
    match v {
        Val::Num(x) => Some(Val::Num(x * m.scale + m.offset)),
        Val::Unknown => None,
        v => Some(v),
    }
}

/// 面の行の欄（[`crate::state_table::FACE_FIELDS`]）と、状態のピックアップの欄（面の書式の鍵）
const FACE_KEYS: &[(&str, &str)] = &[
    ("r", "radius"),
    ("t", "t"),
    ("k", "conic"),
    ("asph", "asph"),
    ("zern_coef", "zernike_coef"),
    ("zern_norm", "zernike_norm"),
    ("grating_lines", "grating_lines"),
    ("grating_order", "grating_order"),
    ("err_on", "figure_error_on"),
    ("err_size", "figure_error_size"),
    ("err_scale", "figure_error_scale"),
    ("err_angle", "figure_error_angle"),
    ("semi", "semi"),
    ("ignore", "ignore"),
    ("material", "medium"),
    ("nd", "nd"),
    ("vd", "vd"),
    ("dpgf", "dpgf"),
    ("coating", "coating"),
    ("aperture", "aperture"),
];

/// 面の行の欄の、ピックアップの欄の名前
pub(super) fn face_key(field: &str) -> Option<&'static str> {
    FACE_KEYS.iter().find(|(f, _)| *f == field).map(|(_, k)| *k)
}

/// ピックアップの欄の名前の、面の行の欄
fn face_field(key: &str) -> Option<&'static str> {
    FACE_KEYS.iter().find(|(_, k)| *k == key).map(|(f, _)| *f)
}

/// 状態のピックアップの書き先 r の行の持ち主と行
fn row_item_of(c: &dyn McRead, r: &ValueAt) -> Option<(Option<Id>, Item)> {
    // 今の系にある要素の id
    let loc = |id: &str| c.has(id).then(|| id.to_string());
    let num = |s: &str| s.parse::<usize>().ok();
    Some(match r {
        ValueAt::System(s) => {
            let p: Vec<&str> = s.system.split('/').collect();
            let q = match p.as_slice() {
                ["path"] => return Some((None, Item::Path)),
                ["wavelengths", i, "um"] => SysQ::Wave(num(i)?),
                ["wavelengths", i, "weight"] => SysQ::WaveW(num(i)?),
                ["primary"] => SysQ::Primary,
                ["aperture", "type"] => SysQ::ApType,
                ["aperture", "value"] => SysQ::ApValue,
                ["fields", "type"] => SysQ::FieldType,
                ["fields", "points", i, "0"] => SysQ::FieldX(num(i)?),
                ["fields", "points", i, "1"] => SysQ::FieldY(num(i)?),
                ["fields", "weights", i] => SysQ::FieldW(num(i)?),
                ["object_distance"] => SysQ::ObjDist,
                ["telecentric"] => SysQ::Telecentric,
                ["environment", "temperature_c"] => SysQ::Temperature,
                ["environment", "pressure_atm"] => SysQ::Pressure,
                ["environment", "adjust_index"] => SysQ::AdjustIndex,
                _ => return None,
            };
            (None, Item::Sys(q))
        }
        ValueAt::Face(f) => {
            let l = loc(&f.block)?;
            (
                Some(l.clone()),
                Item::Face(Face {
                    id: l,
                    surf: f.surface,
                    field: face_field(&f.field)?.to_string(),
                    idx: f.index,
                }),
            )
        }
        ValueAt::Item(i) => {
            if i.item == "shift" {
                if let Some(g) = c.groups().iter().position(|d| *d == i.block) {
                    return Some((None, Item::Shift(g)));
                }
            }
            if i.item == "t" {
                if let Some(id) = c.air_owner(&i.block) {
                    return Some((Some(id.clone()), Item::Air(id)));
                }
            }
            let l = loc(&i.block)?;
            let p: Vec<&str> = i.item.split('/').collect();
            let it = match p.as_slice() {
                ["on"] => Item::On(l.clone()),
                ["config"] | ["source", "config"] => Item::Config(l.clone()),
                ["decenter", k] if num(k)? < 2 => Item::Place(l.clone(), num(k)?),
                ["tilt", k] if num(k)? < 3 => Item::Place(l.clone(), num(k)? + 2),
                ["groups", g, "shift"] => Item::ZShift(l.clone(), num(g)?),
                _ => return None,
            };
            (Some(l), it)
        }
    })
}

/// 状態のピックアップ pk の、表の行にできる持ち主と行と元の行の名前（元の行が先と違う要素の行なら None）
pub(super) fn pick_row(c: &dyn McRead, pk: &StatePick) -> Option<(Option<Id>, Item, String)> {
    let (owner, it) = row_item_of(c, &pk.to)?;
    let row = match &pk.src {
        None => String::new(),
        Some(r) => {
            let (o, src) = row_item_of(c, r)?;
            // 元の行は先と同じ持ち主か組合せの行だけ（行の名前は持ち主の中で引く、[`row_item`]）
            if o.is_some() && o != owner {
                return None;
            }
            key_of(&src).1
        }
    };
    Some((owner, it, row))
}
