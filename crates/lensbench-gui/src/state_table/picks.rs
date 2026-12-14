//! 多重構成のピックアップ（OpticStudio の構成のピックアップ: 構成 j の値 × 倍率 ＋ オフセット）。
//! 行の持ち主（要素か組合せ）に [`McPick`] を持ち、値は求めて各状態に書く

use super::*;
use crate::combo::McPick;
#[cfg(test)]
use lensbench_combo::sys_parts::SysParts;
#[cfg(test)]
use lensbench_project::state_picks::{FaceAt, ItemAt, SystemAt};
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
        _ => return None,
    })
}

/// 行の持ち主（要素の id。組合せの行は None）と、持ち主の中での行の名前
pub(super) fn key_of(it: &Item) -> (Option<Id>, String) {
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
    }
}

/// [`key_of`] の逆
pub(super) fn item_of(loc: Option<&str>, key: &str) -> Option<Item> {
    let (h, rest) = key.split_once(':').unwrap_or((key, ""));
    let num = |s: &str| s.parse::<usize>().ok();
    Some(match (loc, h) {
        (None, "sys") => Item::Sys(sys_of(rest)?),
        (None, "stop") => Item::Stop,
        (None, "path") => Item::Path,
        (None, "shift") => Item::Shift(num(rest)?),
        (None, "comment") => Item::Comment(num(rest)?),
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

#[cfg(test)]
fn list<'a>(c: &'a Combo, owner: &Option<Id>) -> Option<&'a Vec<McPick>> {
    match owner {
        None => Some(&c.mc_picks),
        Some(id) => c.loc_of(id).and_then(|l| c.get(&l)).map(|p| p.mc_picks()),
    }
}

#[cfg(test)]
fn list_mut<'a>(c: &'a mut Combo, owner: &Option<Id>) -> Option<&'a mut Vec<McPick>> {
    match owner {
        None => Some(&mut c.mc_picks),
        Some(id) => {
            let l = c.loc_of(id)?;
            c.get_mut(&l).map(|p| p.mc_picks_mut())
        }
    }
}

/// 状態 to の行 it のピックアップ
#[cfg(test)]
pub(super) fn pick_of<'a>(c: &'a Combo, it: &Item, to: &str) -> Option<&'a McPick> {
    let (loc, key) = key_of(it);
    list(c, &loc)?.iter().find(|m| m.key == key && m.to == to)
}

/// ピックアップの元: 状態 from（空なら基本）と行 row（空なら同じ行。[`row_key`]）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Src {
    pub from: String,
    pub row: String,
}

impl Src {
    /// 同じ行の、状態 from（空なら基本）の値
    #[cfg(test)]
    pub(crate) fn conf(from: &str) -> Src {
        Src {
            from: from.to_string(),
            row: String::new(),
        }
    }
}

/// 状態 to の行 it を、元 src の値 × scale ＋ offset にする（前のピックアップは置き換える）
#[cfg(test)]
pub(super) fn set_pick(c: &mut Combo, it: &Item, to: &str, src: &Src, scale: f64, offset: f64) {
    let (loc, key) = key_of(it);
    // 空気の行はプロジェクトの空気の id で指すので、先と元の空気の id を固める
    let from = (!src.row.is_empty())
        .then(|| row_item(loc.as_deref(), &src.row))
        .flatten();
    for r in std::iter::once(it).chain(from.as_ref()) {
        if let Some(l) = matches!(r, Item::Air(_)).then(|| r.at(c)).flatten() {
            c.freeze_air(&l, 0);
        }
    }
    if let Some(v) = list_mut(c, &loc) {
        v.retain(|m| !(m.key == key && m.to == to));
        v.push(McPick {
            key,
            to: to.to_string(),
            from: src.from.clone(),
            row: src.row.clone(),
            scale,
            offset,
        });
    }
}

/// 行 it がピックアップを持てるか（プロジェクトの値の住所で書けない行: 絞りの面・座標ブレークの面の値・コメント行・
/// id の無い群の移動は持てない）
pub(super) fn pickable(c: &dyn McRead, it: &Item) -> bool {
    match it {
        Item::Stop | Item::Comment(_) => false,
        Item::Shift(g) => *g < c.groups().len(),
        Item::Face(f) => !f.field.starts_with(crate::combo_tree::CB_FIELD),
        _ => true,
    }
}

/// 行 it のピックアップの元にできる行 r の名前（同じ行は空。持ち主の違う要素の行・ピックアップを持てない行は元に
/// できないので None）
pub(super) fn row_key(c: &dyn McRead, it: &Item, r: &Item) -> Option<String> {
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
pub(super) fn would_loop(c: &dyn McRead, it: &Item, to: &str, src: &Item, from: &str) -> bool {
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

/// 状態 to の行 it のピックアップをやめる（値はそのまま）
#[cfg(test)]
pub(super) fn remove_pick(c: &mut Combo, it: &Item, to: &str) {
    let (loc, key) = key_of(it);
    if let Some(v) = list_mut(c, &loc) {
        v.retain(|m| !(m.key == key && m.to == to));
    }
}

/// 行 it のピックアップを全部やめる（行を消すとき）
#[cfg(test)]
pub(super) fn remove_row_picks(c: &mut Combo, it: &Item) {
    let (loc, key) = key_of(it);
    if let Some(v) = list_mut(c, &loc) {
        v.retain(|m| m.key != key);
    }
}

pub(crate) use lensbench_combo::combo::{remap_index_picks, remap_index_rank};

/// 表の今の並び rows を行の順位にする（前の順位は全部捨てる）
#[cfg(test)]
pub(super) fn set_order(c: &mut Combo, rows: &[Item]) {
    c.mc_rank.clear();
    for l in c.all() {
        if let Some(p) = c.get_mut(&l) {
            p.mc_rank_mut().clear();
        }
    }
    let locs: HashMap<String, Loc> = c.ids_all().into_iter().map(|(l, id)| (id, l)).collect();
    for (r, it) in rows.iter().enumerate() {
        let (owner, key) = key_of(it);
        let m = match &owner {
            None => Some(&mut c.mc_rank),
            Some(id) => locs
                .get(id)
                .and_then(|l| c.get_mut(l))
                .map(|p| p.mc_rank_mut()),
        };
        if let Some(m) = m {
            m.insert(key, r as u32);
        }
    }
}

/// 行を並び order（保存の形、[`order_json`]）の順に並べる（並びに無い行は元の順で後ろ）
pub(crate) fn sort_rows(order: &[(Option<String>, String)], rows: &mut [Item]) {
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

/// 保存の形: 順位の順に（要素の id（組合せの行は None）, 行の名前）
#[cfg(test)]
pub(crate) fn order_json(c: &Combo) -> Vec<(Option<String>, String)> {
    let mut v: Vec<(u32, Option<String>, String)> = c
        .mc_rank
        .iter()
        .map(|(k, r)| (*r, None, k.clone()))
        .collect();
    for (l, id) in c.ids_all() {
        if let Some(p) = c.get(&l) {
            v.extend(
                p.mc_rank()
                    .iter()
                    .map(|(k, r)| (*r, Some(id.clone()), k.clone())),
            );
        }
    }
    v.sort();
    v.into_iter().map(|(_, id, k)| (id, k)).collect()
}

/// [`order_json`] の形から順位を戻す（無い要素の行は捨てる）
#[cfg(test)]
pub(crate) fn order_from_json(c: &mut Combo, v: &[(Option<String>, String)]) {
    let ids: HashMap<String, Loc> = c.ids_all().into_iter().map(|(l, id)| (id, l)).collect();
    for (r, (id, key)) in v.iter().enumerate() {
        let m = match id {
            None => Some(&mut c.mc_rank),
            Some(id) => ids
                .get(id)
                .and_then(|l| c.get_mut(l))
                .map(|p| p.mc_rank_mut()),
        };
        if let Some(m) = m {
            m.insert(key.clone(), r as u32);
        }
    }
}

/// 表の並び rows を保存の形（[`order_json`]）に（組合せに無い要素の行は捨てる。[`set_order`] と同じ）
pub(super) fn order_of(c: &dyn McRead, rows: &[Item]) -> Vec<(Option<String>, String)> {
    let ids: BTreeSet<String> = c.elems().into_iter().map(|e| e.id).collect();
    rows.iter()
        .map(key_of)
        .filter(|(o, _)| o.as_ref().is_none_or(|id| ids.contains(id)))
        .collect()
}

/// 保存の形の並び v から、コメント行 k を消したときの並び（後ろのコメント行の番号を詰める。[`shift_comment_order`] と同じ）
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

/// コメント行 k を消したとき、後ろのコメント行の順位の番号を詰める
#[cfg(test)]
pub(super) fn shift_comment_order(c: &mut Combo, k: usize) {
    remap_index_rank(&mut c.mc_rank, "comment", &|j| match j.cmp(&k) {
        std::cmp::Ordering::Less => Some(j),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(j - 1),
    });
}

/// ピックアップのある行（表に出す）
#[cfg(test)]
pub(super) fn rows(c: &Combo) -> Vec<Item> {
    let mut out: Vec<Item> = c
        .mc_picks
        .iter()
        .filter_map(|m| item_of(None, &m.key))
        .collect();
    for (l, id) in c.ids_all() {
        if let Some(p) = c.get(&l) {
            out.extend(
                p.mc_picks()
                    .iter()
                    .filter_map(|m| item_of(Some(&id), &m.key)),
            );
        }
    }
    out.dedup();
    out
}

/// ピックアップの値 v（状態 from の値）から状態 to の値
pub(super) fn picked(m: &McPick, v: Val) -> Option<Val> {
    match v {
        Val::Num(x) => Some(Val::Num(x * m.scale + m.offset)),
        Val::Unknown => None,
        v => Some(v),
    }
}

/// ピックアップを全部当てる（ピックアップの先からのピックアップもあるので、変わらなくなるまで数回）。変えたか
#[cfg(test)]
pub(super) fn apply(c: &mut Combo, cx: &Cx) -> bool {
    let mut all: Vec<(Option<Id>, McPick)> = c.mc_picks.iter().map(|m| (None, m.clone())).collect();
    for (l, id) in c.ids_all() {
        if let Some(p) = c.get(&l) {
            all.extend(p.mc_picks().iter().map(|m| (Some(id.clone()), m.clone())));
        }
    }
    let mut changed = false;
    // 1 回りで連なりが 1 段は進むので、ピックアップの数 + 1 回りで端まで届く（並びの順に依らない）
    for _ in 0..=all.len() {
        let mut any = false;
        for (loc, m) in &all {
            let Some(it) = item_of(loc.as_deref(), &m.key) else {
                continue;
            };
            if !c.has_state(&m.to) || it.locked(c) {
                continue;
            }
            let from = (!m.from.is_empty()).then_some(m.from.as_str());
            let Some(src) = src_item(loc.as_deref(), m) else {
                continue;
            };
            // 輪になったピックアップ（前の版で作ったものなど）は当てない
            if would_loop(c, &it, &m.to, &src, &m.from) {
                continue;
            }
            let Some(v) = src.get(c, from, cx).and_then(|v| picked(m, v)) else {
                continue;
            };
            let before = it.get(c, Some(&m.to), cx);
            if before.as_ref() != Some(&v) {
                // 書けない値（範囲の外・読めない基本の値など）もあるので、読み直して変わったときだけ変えたとする
                // 書けなかったときは書く前に戻す（システムの値の写しなどを残さない）
                let saved = c.clone();
                it.set(c, Some(&m.to), v, cx);
                if it.get(c, Some(&m.to), cx) == before {
                    *c = saved;
                } else {
                    any = true;
                }
            }
        }
        if !any {
            break;
        }
        changed = true;
    }
    changed
}

/// 状態 from を写し、どの行も from のピックアップにした状態を from の右に足す（OpticStudio の
/// Insert Config with Pickups）。足した状態の名前
#[cfg(test)]
pub(super) fn add_state_with_picks(c: &mut Combo, from: &str, rows: &[Item]) -> Option<String> {
    let name = c.free_state_name(from);
    if !c.add_state(&name, Some(from)) {
        return None;
    }
    for it in rows {
        if !it.locked(c) && pickable(c, it) {
            set_pick(c, it, &name, &Src::conf(from), 1.0, 0.0);
        }
    }
    Some(name)
}

/// 組合せの行のピックアップを、v（組合せの書き出し）のプロジェクトの状態のピックアップ（`states[].picks`）に書く。
/// 書けないもの（元の要素・群がブロックにならないなど）は書かない
#[cfg(test)]
pub(crate) fn to_states(c: &Combo, v: &mut Value) {
    let grouped = c.blocks(&mut Vec::new());
    let put = |owner: Option<&str>, list: &[McPick], v: &mut Value| {
        for pk in list {
            to_state(c, &grouped, owner, pk, v);
        }
    };
    put(None, &c.mc_picks, v);
    for (l, id) in c.ids_all() {
        if let Some(p) = c.get(&l).filter(|p| !p.mc_picks().is_empty()) {
            put(Some(&id), p.mc_picks(), v);
        }
    }
}

/// 面の行の欄（[`crate::state_table::FACE_FIELDS`]）と、状態のピックアップの欄（面の書式の鍵）
const FACE_KEYS: &[(&str, &str)] = &[
    ("r", "radius"),
    ("t", "t"),
    ("k", "conic"),
    ("asph", "asph"),
    ("semi", "semi"),
    ("ignore", "ignore"),
    ("material", "medium"),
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

/// 組合せの行 it の、プロジェクトの状態のピックアップの行（書けなければ None）
#[cfg(test)]
fn item_row(c: &Combo, grouped: &BTreeSet<String>, it: &Item) -> Option<ValueAt> {
    // 今の系にある要素の id
    let id = |id: &str| {
        c.loc_of(id)?;
        Some(id.to_string())
    };
    let item = |l: &str, item: String| -> Option<ValueAt> {
        Some(ValueAt::Item(ItemAt {
            block: id(l)?,
            item,
        }))
    };
    match it {
        Item::Sys(q) => Some(ValueAt::System(SystemAt {
            system: match q {
                SysQ::Wave(i) => format!("wavelengths/{i}/um"),
                SysQ::WaveW(i) => format!("wavelengths/{i}/weight"),
                SysQ::Primary => "primary".into(),
                SysQ::ApType => "aperture/type".into(),
                SysQ::ApValue => "aperture/value".into(),
                SysQ::FieldType => "fields/type".into(),
                SysQ::FieldX(i) => format!("fields/points/{i}/0"),
                SysQ::FieldY(i) => format!("fields/points/{i}/1"),
                SysQ::FieldW(i) => format!("fields/weights/{i}"),
                SysQ::ObjDist => "object_distance".into(),
                SysQ::Telecentric => "telecentric".into(),
            },
        })),
        Item::Path => Some(ValueAt::System(SystemAt {
            system: "path".into(),
        })),
        Item::Face(f) if !f.field.starts_with(crate::combo_tree::CB_FIELD) => {
            Some(ValueAt::Face(FaceAt {
                block: id(&f.id)?,
                surface: f.surf,
                field: face_key(&f.field)?.to_string(),
                index: f.idx,
            }))
        }
        Item::On(l) => item(l, "on".into()),
        Item::Air(l) => {
            let l = c.loc_of(l)?;
            let a = c.air_id_at(&l);
            (!a.is_empty()).then(|| {
                ValueAt::Item(ItemAt {
                    block: a.to_string(),
                    item: "t".into(),
                })
            })
        }
        Item::Config(l) => item(
            l,
            if c.get(&c.loc_of(l)?)?.kind() == crate::combo::ElemKind::Zmx {
                "source/config".into()
            } else {
                "config".into()
            },
        ),
        Item::Place(l, k) if *k < 2 => item(l, format!("decenter/{k}")),
        Item::Place(l, k) => item(l, format!("tilt/{}", k - 2)),
        Item::ZShift(l, g) => item(l, format!("groups/{g}/shift")),
        // 群の移動は群のブロック（名前の無い群・ブロックにならない群は書けない）
        Item::Shift(g) => {
            let gs = c.groups();
            let d = gs.get(*g).filter(|d| grouped.contains(&d.name))?;
            Some(ValueAt::Item(ItemAt {
                block: d.name.clone(),
                item: "shift".into(),
            }))
        }
        Item::Face(_) | Item::Stop | Item::Comment(_) => None,
    }
}

/// [`item_row`] の逆: 行の持ち主と行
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

/// 組合せの行のピックアップ pk（持ち主 owner）を、v（組合せの書き出し）の状態 `pk.to` のピックアップに書く。書けたか
#[cfg(test)]
fn to_state(
    c: &Combo,
    grouped: &BTreeSet<String>,
    owner: Option<&str>,
    pk: &McPick,
    v: &mut Value,
) -> bool {
    let row = |k: &str| item_of(owner, k).and_then(|it| item_row(c, grouped, &it));
    let Some(to) = row(&pk.key) else { return false };
    let src = if pk.row.is_empty() {
        None
    } else {
        match row_item(owner, &pk.row).and_then(|it| item_row(c, grouped, &it)) {
            Some(r) => Some(r),
            None => return false,
        }
    };
    let Some(st) = v["states"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|s| s["name"] == pk.to.as_str()))
    else {
        return false;
    };
    let sp = StatePick {
        to,
        from: pk.from.clone(),
        src,
        scale: pk.scale,
        offset: pk.offset,
    };
    let Ok(x) = serde_json::to_value(sp) else {
        return false;
    };
    match st["picks"].as_array_mut() {
        Some(a) => a.push(x),
        None => st["picks"] = Value::Array(vec![x]),
    }
    true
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

/// 組合せが持つ状態のピックアップ（[`Combo::state_picks`]）のうち、組合せの行にできるものを行のピックアップにする
/// （行にできないものは組合せに残り、書き出しで状態に戻る）
#[cfg(test)]
pub(crate) fn from_states(c: &mut Combo) {
    let all = c.take_state_picks();
    for (st, picks) in all {
        let mut rest = Vec::new();
        for pk in picks {
            // 行にできないもの（ほかの要素の行を元にするものなど）は組合せに残して状態に戻す
            let Some((owner, it, row)) = pick_row(c, &pk) else {
                rest.push(pk);
                continue;
            };
            let m = McPick {
                key: key_of(&it).1,
                to: st.clone(),
                from: pk.from.clone(),
                row,
                scale: pk.scale,
                offset: pk.offset,
            };
            match list_mut(c, &owner) {
                Some(l) => l.push(m),
                None => rest.push(pk),
            }
        }
        if !rest.is_empty() {
            c.set_state_picks(&st, rest);
        }
    }
}

/// 取り込みの群 i を消した後: 群の移動の行は群を番号で指すので、後ろの群の番号を詰める（消した群のピックアップは外す）
pub(crate) fn zgroup_removed(p: &mut crate::combo::Pick, i: usize) {
    let map = |j: usize| match j.cmp(&i) {
        std::cmp::Ordering::Less => Some(j),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(j - 1),
    };
    remap_index_picks(p.mc_picks_mut(), "zshift", &map);
    remap_index_rank(p.mc_rank_mut(), "zshift", &map);
}
