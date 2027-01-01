//! 続いたブロックを 1 つの面の並び（`surfaces`）にまとめる・1 つの面の並びを途中の空気で 2 つに分ける文書の操作。
//! 取り込んだ .zmx も同じように 2 つの取り込みに分ける。系の面の並びは変えず、面・間隔を指す所（変数・公差・解析の設定・状態・機構部品など）は同じ面に付いて行かせる。
//! 直せない物（偏心・チルト、カタログの品、要素をまるごと指す設定など）があれば、理由を出して断る

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::doc_ops::{DocOp, FileCut};
use crate::refs::arr_mut;
use crate::{Block, FaceMods, LensSource, Place, Project, Semi, SurfSpec, SurfaceEdit};

type Res<T> = Result<T, String>;

/// 面・間隔・要素の名前の移り方
#[derive(Default)]
struct Moves {
    /// 番号の変わるブロックの面（座標ブレークを除く番号）→ 新しいブロックと番号
    faces: BTreeMap<String, Vec<(String, usize)>>,
    /// 同じく座標ブレーク（座標ブレークだけの番号）
    cbs: BTreeMap<String, Vec<(String, usize)>>,
    /// ブロックの項目（間隔の `t` など）→ 面の欄（ブロック・面・欄）
    items: BTreeMap<(String, String), (String, usize, String)>,
    /// 逆に、面の欄（ブロック・面・欄）→ 間隔の項目
    gaps: BTreeMap<(String, usize, String), (String, String)>,
    /// 名前だけが変わるもの（id の無い空気の名前）
    names: BTreeMap<String, String>,
    /// 見え方（ロック）で、このブロックの代わりに書くブロック
    views: BTreeMap<String, Vec<String>>,
    /// まるごと指されていたら断るブロック・間隔
    whole: BTreeSet<String>,
}

/// 文書の id の無い空気の名前（文書の順）
fn air_names(v: &Value) -> Res<Vec<(String, bool)>> {
    fn walk(bs: &[Block], names: &crate::auto_air::Named, out: &mut Vec<(String, bool)>) {
        for b in bs {
            match b {
                Block::Air { id, .. } => {
                    let auto = id.is_empty();
                    let name = if auto { names.of(b) } else { Some(id.clone()) };
                    out.push((name.unwrap_or_default(), auto));
                }
                Block::Group { blocks, .. } => walk(blocks, names, out),
                Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, names, out);
                    }
                }
                _ => {}
            }
        }
    }
    let blocks: Vec<Block> =
        serde_json::from_value(v["blocks"].clone()).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    walk(&blocks, &crate::auto_air::Named::new(&blocks), &mut out);
    Ok(out)
}

/// 面の行の数（座標ブレークを除く面、座標ブレーク）
fn counts(rows: &[SurfSpec]) -> (usize, usize) {
    let cb = (rows.iter().filter(|q| q.coordinate_break.is_some())).count();
    (rows.len() - cb, cb)
}

/// 玉の面の並びを、置いた向きの面の並びに（最後の面の後は空気、厚さ 0）
fn lens_rows(id: &str, surfaces: &[SurfSpec], reversed: bool) -> Res<Vec<SurfSpec>> {
    let mut rows = surfaces.to_vec();
    if reversed {
        rows = turned_rows(surfaces).map_err(|e| format!("{id}: {e}"))?;
    }
    if let Some(z) = rows.last_mut() {
        z.t = 0.0;
        z.medium = None;
    }
    Ok(rows)
}

/// 玉の面の並びを裏返した行（系に入る面と同じビットになる書き方で）
fn turned_rows(surfaces: &[SurfSpec]) -> Res<Vec<SurfSpec>> {
    use lensbench_core::elements::{reverse, Element, Kind};
    let mut v = Vec::new();
    for (i, q) in surfaces.iter().enumerate() {
        let mut s = crate::expand::surf(q).map_err(|e| e.to_string())?;
        if i + 1 == surfaces.len() {
            s.t = 0.0;
            s.mat = Default::default();
        }
        v.push(s);
    }
    let e = Element {
        kind: Kind::Lens,
        from: 0,
        surfaces: v,
        n: Vec::new(),
        um: Vec::new(),
        t: 0.0,
        reversed: false,
    };
    let r = reverse(&e).map_err(|e| e.to_string())?;
    let n = r.surfaces.len();
    let with_radius = surfaces.iter().any(|q| q.radius.is_some());
    (r.surfaces.iter().enumerate())
        .map(|(i, s)| {
            let mut q = crate::surface_spec(s, i + 1 == n).map_err(|e| e.to_string())?;
            let c = q.curv()?;
            // 半径で書いても曲率が同じビットに戻るときだけ半径に
            if with_radius && c != 0.0 && (1.0 / (1.0 / c)).to_bits() == c.to_bits() {
                q.set_curv(c, crate::CurvWord::Radius);
            }
            Ok(q)
        })
        .collect()
}

fn placed(id: &str, place: &Place) -> Res<()> {
    if !place.on {
        return Err(format!("{id} is OFF"));
    }
    if place.moved() {
        return Err(format!("{id} is decentered or tilted"));
    }
    Ok(())
}

/// まとめる 1 つのブロックの面の行と、面の設定。空気は None
fn part(b: &Block) -> Res<Option<(Vec<SurfSpec>, FaceMods)>> {
    let id = b.id();
    let (rows, faces) = match b {
        Block::Air { .. } => return Ok(None),
        Block::Lens {
            source: LensSource::Surfaces { surfaces },
            reversed,
            edge,
            at,
            place,
            faces,
            ..
        } => {
            placed(id, place)?;
            if at.is_some() {
                return Err(format!("{id} is placed in global coordinates"));
            }
            if edge.is_some() {
                return Err(format!("{id} has an edge finish"));
            }
            (lens_rows(id, surfaces, *reversed)?, faces.clone())
        }
        Block::Lens { .. } => {
            return Err(format!(
                "{id} takes its surfaces from a file or a catalog (make it a custom lens first)"
            ))
        }
        Block::Surfaces {
            surfaces,
            place,
            faces,
            ..
        } => {
            placed(id, place)?;
            (surfaces.clone(), faces.clone())
        }
        Block::Stop {
            semi,
            aperture,
            scatter,
            reflectance,
            place,
            faces,
            ..
        } => {
            placed(id, place)?;
            let row = SurfSpec {
                comment: "STOP".into(),
                semi: Some(Semi::Value(*semi)),
                aperture: *aperture,
                scatter: scatter.clone(),
                reflectance: *reflectance,
                ..Default::default()
            };
            let mut faces = faces.clone();
            faces.stop = Some(0);
            (vec![row], faces)
        }
        b => {
            return Err(format!(
                "{id} is a {} (only lenses, plates, stops, surface lists and gaps can be merged)",
                b.type_name()
            ))
        }
    };
    for q in &rows {
        if crate::expand::surf(q).is_ok_and(|s| s.is_mirror()) {
            return Err(format!("{id} has a mirror surface"));
        }
    }
    Ok(Some((rows, faces)))
}

/// 自分の面を番号で指す操作（`surface_ops`）の番号を足す
fn shift_op(mut op: Value, at: (usize, usize)) -> Value {
    for k in ["surface", "dst"] {
        if let Some(i) = op.get(k).and_then(Value::as_u64) {
            op[k] = Value::from(i as usize + at.0);
        }
    }
    op
}

/// 面の上書きの番号を足す
fn shift_edit(mut e: Value, at: (usize, usize)) -> Value {
    for (k, n) in [("surface", at.0), ("coordinate_break", at.1)] {
        if let Some(i) = e.get(k).and_then(Value::as_u64) {
            e[k] = Value::from(i as usize + n);
        }
    }
    e
}

/// 並びの欄 k の項目
fn items(v: &Value, k: &str) -> Vec<Value> {
    v[k].as_array().cloned().unwrap_or_default()
}

/// 面 i の `t` の上書きがあるか
fn has_t(edits: &[Value], i: usize) -> bool {
    (edits.iter()).any(|e| e["surface"] == i && e["set"].get("t").is_some())
}

/// 面 i の上書きに欄 k を足す（同じ面の上書きがあればその中へ）
fn put_edit(edits: &mut Vec<Value>, i: usize, k: &str, x: Value) {
    match edits.iter_mut().find(|e| e["surface"] == i) {
        Some(e) => e["set"][k] = x,
        None => {
            let mut set = Map::new();
            set.insert(k.into(), x);
            edits.push(json!({ "surface": i, "set": set }));
        }
    }
}

/// まとめたブロック 1 つ（面を持つもの）と、その後の空気
struct Member {
    id: String,
    /// 元の JSON
    was: Value,
    /// 前にある面・座標ブレークの数
    at: (usize, usize),
    n: (usize, usize),
    /// 最後の行の番号（全部の行の中で）と、間隔を足す前の厚さ
    last: usize,
    tail: f64,
    /// 後の空気（まとめた中のものだけ）
    airs: Vec<(Value, String)>,
}

/// ブロック first から last まで（同じ並びの、間の空気も）を 1 つの面の並びにする。id は first のもの
pub(crate) fn merge(v: &mut Value, first: &str, last: &str) -> Res<()> {
    let names = air_names(v)?;
    let (list, i) = crate::doc_ops::find_list(v, first).ok_or(format!("no block {first}"))?;
    let j = list
        .iter()
        .position(|b| b["id"] == last)
        .filter(|&j| j > i)
        .ok_or_else(|| format!("{last} is not after {first} in the same list"))?;
    let old: Vec<Value> = list[i..=j].to_vec();
    let blocks: Vec<Block> = (old.iter())
        .map(|b| serde_json::from_value(b.clone()).map_err(|e| e.to_string()))
        .collect::<Res<_>>()?;
    if matches!(blocks[0], Block::Air { .. }) || matches!(blocks[j - i], Block::Air { .. }) {
        return Err("a merge starts and ends with an element, not with a gap".into());
    }
    // 文書の空気のうち、まとめる中にあるもの（番号は文書の順）
    let skip = air_index(v, first)?;
    let mut inner = names[skip..].iter();

    let id = first.to_string();
    let mut rows: Vec<SurfSpec> = Vec::new();
    let mut faces = FaceMods::default();
    let mut members: Vec<Member> = Vec::new();
    let mut n = (0, 0);
    for (b, was) in blocks.iter().zip(&old) {
        let Some((r, f)) = part(b)? else {
            let Block::Air { t, medium, .. } = b else {
                continue;
            };
            let name = inner.next().map(|x| x.0.clone()).unwrap_or_default();
            // 最初は要素なので、前の要素はいつもある
            let Some(m) = members.last_mut() else {
                continue;
            };
            // 間隔は最後の行（座標ブレークなら座標ブレーク）に、媒質は最後の面に入る
            rows[m.last].t += *t;
            if let Some(med) = medium {
                let k = (rows.iter().rposition(|q| q.coordinate_break.is_none()))
                    .ok_or("a gap filled with a medium needs a surface before it")?;
                if rows[k].medium.is_some() {
                    return Err(format!("the gap after {} is filled twice", m.id));
                }
                rows[k].medium = Some(med.clone());
            }
            m.airs.push((was.clone(), name));
            continue;
        };
        if r.is_empty() {
            return Err(format!("{} has no surface", b.id()));
        }
        if b.id().is_empty() {
            return Err("an element without an id can't be merged".into());
        }
        let k = counts(&r);
        if let Some(s) = f.stop {
            faces.stop = Some(n.0 + s);
        }
        for e in &f.surface_edits {
            let shift = if e.coordbrk { n.1 } else { n.0 };
            faces.surface_edits.push(SurfaceEdit {
                surface: e.surface + shift,
                ..e.clone()
            });
        }
        for o in items(was, "surface_ops") {
            let o = serde_json::from_value(shift_op(o, n)).map_err(|e| e.to_string())?;
            faces.surface_ops.push(o);
        }
        rows.extend(r);
        members.push(Member {
            id: b.id().to_string(),
            was: was.clone(),
            at: n,
            n: k,
            last: rows.len() - 1,
            tail: rows.last().map_or(0.0, |q| q.t),
            airs: Vec::new(),
        });
        n = (n.0 + k.0, n.1 + k.1);
    }

    let mut mv = Moves::default();
    for m in &members {
        let to = |at: usize, n: usize| (0..n).map(|k| (id.clone(), at + k)).collect();
        mv.faces.insert(m.id.clone(), to(m.at.0, m.n.0));
        mv.cbs.insert(m.id.clone(), to(m.at.1, m.n.1));
        mv.views.insert(m.id.clone(), vec![id.clone()]);
        mv.whole.insert(m.id.clone());
        let face = (m.at.0 + m.n.0).checked_sub(1);
        // 要素の最後の行が座標ブレークのときや、空気が 2 つ以上のとき・行にも厚さがあるときは、間隔の値がそのまま面の
        // 厚さにならないので、間隔を指す所があれば断る
        let same = m.tail == 0.0 && m.airs.len() == 1 && rows[m.last].coordinate_break.is_none();
        for (_, name) in &m.airs {
            mv.whole.insert(name.clone());
            if let Some(f) = face.filter(|_| same) {
                for k in ["t", "medium"] {
                    mv.items
                        .insert((name.clone(), k.into()), (id.clone(), f, k.into()));
                }
            }
        }
        if m.was["type"] == "stop" {
            mv.items.insert(
                (m.id.clone(), "semi".into()),
                (id.clone(), m.at.0, "semi".into()),
            );
        }
    }
    let ids: BTreeSet<&str> = members.iter().map(|m| m.id.as_str()).collect();
    for b in arr_mut(v, "beams") {
        for t in arr_mut(b, "turn") {
            if t["block"].as_str().is_some_and(|x| ids.contains(x)) {
                return Err(format!(
                    "a beam turns back in {}",
                    t["block"].as_str().unwrap_or_default()
                ));
            }
        }
    }
    merge_states(v, &id, &members, faces.stop)?;

    let new = Block::Surfaces {
        id: id.clone(),
        surfaces: rows,
        place: Place::default(),
        faces,
    };
    let new = serde_json::to_value(new).map_err(|e| e.to_string())?;
    let (list, i) = crate::doc_ops::find_list(v, first).ok_or(format!("no block {first}"))?;
    list.splice(i..=j, [new]);
    let airs: usize = members.iter().map(|m| m.airs.len()).sum();
    let mut left = names;
    left.drain(skip..skip + airs);
    rename_airs(&mut mv, &left, &air_names(v)?);
    follow(v, &mv)
}

/// id の無い空気の名前の変わり方（同じ空気が同じ順に並ぶ 2 つの一覧）
fn rename_airs(mv: &mut Moves, was: &[(String, bool)], now: &[(String, bool)]) {
    for (a, b) in was.iter().zip(now) {
        if a.1 && a.0 != b.0 {
            mv.names.insert(a.0.clone(), b.0.clone());
        }
    }
}

/// ブロック id より前にある空気の数（文書の順、群・BS の口の先も）
fn air_index(v: &Value, id: &str) -> Res<usize> {
    fn walk(bs: &Value, id: &str, n: &mut usize) -> bool {
        for b in bs.as_array().into_iter().flatten() {
            if b["id"] == id {
                return true;
            }
            *n += usize::from(b["type"] == "air");
            for k in crate::BLOCK_LISTS {
                if b.pointer(k).is_some_and(|sub| walk(sub, id, n)) {
                    return true;
                }
            }
        }
        false
    }
    let mut n = 0;
    walk(&v["blocks"], id, &mut n)
        .then_some(n)
        .ok_or_else(|| format!("no block {id}"))
}

/// まとめたブロックの状態の値を、まとめた後のブロック id の値に。面の上書き・操作の並びは状態が基本の並びを丸ごと
/// 置き換えるので、状態が書いていないブロックの分は基本の並びを写す
fn merge_states(v: &mut Value, id: &str, members: &[Member], stop: Option<usize>) -> Res<()> {
    for st in arr_mut(v, "states") {
        let state = st["name"].as_str().unwrap_or_default().to_string();
        let Some(set) = st.get_mut("set").and_then(Value::as_object_mut) else {
            continue;
        };
        let own: BTreeMap<&str, Value> = (members.iter())
            .flat_map(|m| {
                let airs = m.airs.iter().filter_map(|a| a.0["id"].as_str());
                std::iter::once(m.id.as_str()).chain(airs)
            })
            .filter(|x| !x.is_empty())
            .filter_map(|x| Some((x, set.remove(x)?)))
            .collect();
        if own.is_empty() {
            continue;
        }
        let refuse = |x: &str, k: &str| {
            Err(format!(
                "state {state} changes {k} of {x}, which a surface list can't have"
            ))
        };
        let mut out = Map::new();
        let (mut edits, mut ops) = (Vec::new(), Vec::new());
        let (mut edited, mut operated) = (false, false);
        for m in members {
            let mine = own.get(m.id.as_str()).unwrap_or(&Value::Null);
            for (k, x) in mine.as_object().into_iter().flatten() {
                match k.as_str() {
                    "surface_edits" => edited = true,
                    "surface_ops" => operated = true,
                    "stop" => match x.as_u64() {
                        Some(s) => {
                            out.insert("stop".into(), Value::from(s as usize + m.at.0));
                        }
                        // 基本の絞りがこのブロックにあったときだけ外す
                        None if stop.is_some_and(|s| (m.at.0..m.at.0 + m.n.0).contains(&s)) => {
                            out.entry("stop").or_insert(Value::Null);
                        }
                        None => {}
                    },
                    "semi" if m.was["type"] == "stop" => edited = true,
                    _ => return refuse(&m.id, k),
                }
            }
            let from = |k: &str| match mine.get(k) {
                Some(x) => x.as_array().cloned().unwrap_or_default(),
                None => items(&m.was, k),
            };
            let mut list: Vec<Value> = (from("surface_edits").into_iter())
                .map(|e| shift_edit(e, m.at))
                .collect();
            ops.extend(from("surface_ops").into_iter().map(|o| shift_op(o, m.at)));
            if let Some(x) = mine.get("semi") {
                put_edit(&mut list, m.at.0, "semi", x.clone());
            }
            let face = (m.at.0 + m.n.0).checked_sub(1);
            let mut t = None;
            for (a, _) in &m.airs {
                let name = a["id"].as_str().unwrap_or_default();
                let change = own.get(name).and_then(Value::as_object);
                for (k, x) in change.into_iter().flatten() {
                    edited = true;
                    match (k.as_str(), face) {
                        ("t", _) => t = Some(()),
                        ("medium", Some(f)) => put_edit(&mut list, f, "medium", x.clone()),
                        _ => return refuse(name, k),
                    }
                }
            }
            if t.is_some() {
                let at = |a: &Value| {
                    let x = own.get(a["id"].as_str().unwrap_or_default());
                    let x = x.and_then(|x| x.get("t")).unwrap_or(&a["t"]);
                    x.as_f64().unwrap_or(0.0)
                };
                let sum = m.airs.iter().fold(m.tail, |s, a| s + at(&a.0));
                match face.filter(|_| m.n.1 == 0 || last_is_face(&m.was)) {
                    // 面の `t` の上書きは、後の空気も丸ごと替えている
                    Some(f) if has_t(&list, f) => {}
                    Some(f) => put_edit(&mut list, f, "t", Value::from(sum)),
                    None => return refuse(&m.id, "the gap after a coordinate break"),
                }
            }
            edits.extend(list);
        }
        if edited {
            out.insert("surface_edits".into(), Value::from(edits));
        }
        if operated {
            out.insert("surface_ops".into(), Value::from(ops));
        }
        if !out.is_empty() {
            set.insert(id.to_string(), Value::Object(out));
        }
    }
    Ok(())
}

/// 面の並びの最後の行が座標ブレークでないか
fn last_is_face(b: &Value) -> bool {
    let rows = b["surfaces"].as_array().and_then(|a| a.last());
    rows.is_none_or(|q| q["coordinate_break"].is_null())
}

/// ブロックの項目 b の面 i の上書き（`surface_edits`）から、面の後の間隔（`t`・`medium`）を取り出す。空になった上書きは消す
fn take_gap(b: &mut Value, i: usize) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(Value::Array(list)) = b.get_mut("surface_edits") else {
        return out;
    };
    for e in list.iter_mut().filter(|e| e["surface"] == i) {
        let Some(set) = e["set"].as_object_mut() else {
            continue;
        };
        for k in GAP {
            if let Some(x) = set.remove(k).filter(|x| !x.is_null()) {
                out.insert(k.into(), x);
            }
        }
    }
    list.retain(|e| e["surface"] != i || e["set"].as_object().is_none_or(|x| !x.is_empty()));
    out
}

/// 面の欄のうち、面の後の間隔のもの（空気のブロックの項目と同じ名前）
const GAP: [&str; 2] = ["t", "medium"];

/// 前から cut 個を block に、残りを to に分けた n 個の番号の移り方
fn two(block: &str, to: &str, cut: usize, n: usize) -> Vec<(String, usize)> {
    (0..n)
        .map(|k| match k.checked_sub(cut) {
            Some(j) => (to.to_string(), j),
            None => (block.to_string(), k),
        })
        .collect()
}

/// ブロック（か状態の変える値）x の、自分の面の番号を持つ設定を、面 at.0・座標ブレーク at.1 の前と後ろに分ける
fn cut(x: &Value, at: (usize, usize)) -> (Value, Value) {
    let (mut a, mut b) = (x.clone(), x.clone());
    for (o, second) in [(&mut a, false), (&mut b, true)] {
        let Some(o) = o.as_object_mut() else { continue };
        let side = |i: usize, cut: usize| match (second, i.checked_sub(cut)) {
            (true, Some(j)) => Some(j),
            (false, None) => Some(i),
            _ => None,
        };
        if let Some(Value::Array(es)) = o.get_mut("surface_edits") {
            es.retain_mut(|e| {
                let (k, c) = match e.get("surface").is_some() {
                    true => ("surface", at.0),
                    false => ("coordinate_break", at.1),
                };
                let j = e[k].as_u64().and_then(|i| side(i as usize, c));
                j.map(|j| e[k] = Value::from(j)).is_some()
            });
        }
        if let Some(Value::Array(os)) = o.get_mut("surface_ops") {
            os.retain_mut(|e| {
                let k = if e.get("dst").is_some() {
                    "dst"
                } else {
                    "surface"
                };
                let j = e[k].as_u64().and_then(|i| side(i as usize, at.0));
                j.map(|j| e[k] = Value::from(j)).is_some()
            });
        }
        if let Some(s) = o.get("stop").and_then(Value::as_u64) {
            match side(s as usize, at.0) {
                Some(j) => o.insert("stop".into(), Value::from(j)),
                None => o.remove("stop"),
            };
        }
    }
    (a, b)
}

/// 状態の変える値 x を [`cut`] で分ける。絞りをもう一方へ移した状態では、基本の絞り stop を外す
fn cut_state(x: &Value, at: (usize, usize), stop: Option<usize>) -> (Value, Value) {
    let (mut a, mut b) = cut(x, at);
    if x["stop"].is_u64() {
        let base = stop.map(|s| s >= at.0);
        for (y, second) in [(&mut a, false), (&mut b, true)] {
            if y.get("stop").is_none() && base == Some(second) {
                y["stop"] = Value::Null;
            }
        }
    }
    (a, b)
}

/// 空になった面の上書き・操作の並びを消す
fn drop_empty(x: &mut Value) {
    for k in ["surface_edits", "surface_ops"] {
        if x[k].as_array().is_some_and(Vec::is_empty) {
            x.as_object_mut().map(|o| o.remove(k));
        }
    }
}

/// 面の並び block を、面 after（座標ブレークを除く番号）の後の空気で 2 つに分け、後ろの分を id to のブロックにする。間は
/// 空気のブロックになり、その厚みを指す所（変数・状態の値など）は空気に付いて行く
pub(crate) fn split(v: &mut Value, block: &str, after: usize, to: &str) -> Res<()> {
    if to.is_empty() || crate::refs::ids(v).contains(to) {
        return Err(format!("block id {to} is already used"));
    }
    let names = air_names(v)?;
    let (list, i) = crate::doc_ops::find_list(v, block).ok_or(format!("no block {block}"))?;
    let was: Block = serde_json::from_value(list[i].clone()).map_err(|e| e.to_string())?;
    let Block::Surfaces {
        surfaces,
        place,
        faces,
        ..
    } = &was
    else {
        return Err(format!(
            "{block} is a {} (only a surface list can be split)",
            was.type_name()
        ));
    };
    if place.moved() {
        return Err(format!("{block} is decentered or tilted"));
    }
    let (n, ncb) = counts(surfaces);
    let row = (surfaces.iter().enumerate())
        .filter(|(_, q)| q.coordinate_break.is_none())
        .nth(after)
        .map(|(k, _)| k)
        .filter(|_| after + 1 < n)
        .ok_or_else(|| format!("{block} has no surface after surface {after}"))?;
    let air =
        |x: Option<&crate::MediumSpec>| x.is_none_or(|m| m.material().is_ok_and(|m| m.is_air()));
    if !air(surfaces[row].medium.as_ref()) {
        return Err(format!("there is glass after surface {after} of {block}"));
    }
    let cb = counts(&surfaces[..=row]).1;
    let at = (after + 1, cb);

    let mut mv = Moves::default();
    mv.faces.insert(block.into(), two(block, to, at.0, n));
    mv.cbs.insert(block.into(), two(block, to, at.1, ncb));
    mv.views.insert(block.into(), vec![block.into(), to.into()]);
    mv.whole.insert(block.into());
    let mut taken = crate::refs::ids(v);
    taken.insert(to.into());
    let gap = crate::auto_air::air_name(&taken, block);
    for k in GAP {
        mv.gaps.insert(
            (block.into(), after, k.into()),
            (gap.clone(), k.to_string()),
        );
    }

    let (list, i) = crate::doc_ops::find_list(v, block).ok_or(format!("no block {block}"))?;
    let (mut a, mut b) = cut(&list[i], at);
    // 間の厚み・媒質: 面の行の値と、基本の上書きを当てた値
    let mut line = Map::new();
    if let Some(q) = a["surfaces"][row].as_object_mut() {
        line.extend(
            GAP.iter()
                .filter_map(|k| Some((k.to_string(), q.remove(*k)?))),
        );
    }
    line.entry("t").or_insert(Value::from(0.0));
    let mut air = line.clone();
    air.extend(take_gap(&mut a, after));
    for st in arr_mut(v, "states") {
        let state = st["name"].as_str().unwrap_or_default().to_string();
        let Some(set) = st.get_mut("set").and_then(Value::as_object_mut) else {
            continue;
        };
        let Some(x) = set.remove(block) else { continue };
        for k in ["decenter", "tilt", "surfaces"] {
            if x.get(k).is_some() {
                return Err(format!("state {state} changes {k} of {block}"));
            }
        }
        let (mut a, b) = cut_state(&x, at, faces.stop);
        // 状態の上書きの並びは基本の並びを丸ごと替えるので、書いていない欄は行の値に戻る
        let mut change = Map::new();
        if a["surface_edits"].is_array() {
            let mut now = line.clone();
            now.extend(take_gap(&mut a, after));
            for k in GAP {
                if now.get(k) != air.get(k) {
                    change.insert(k.into(), now.remove(k).unwrap_or(Value::Null));
                }
            }
        }
        for (name, y) in [(block, a), (to, b), (gap.as_str(), Value::from(change))] {
            if y.as_object().is_some_and(|o| !o.is_empty()) {
                set.insert(name.to_string(), y);
            }
        }
    }
    for (x, r) in [(&mut a, 0..row + 1), (&mut b, row + 1..surfaces.len())] {
        if let Some(Value::Array(q)) = x.get_mut("surfaces") {
            *q = q[r].to_vec();
        }
        drop_empty(x);
    }
    b["id"] = Value::from(to);
    air.insert("type".into(), Value::from("air"));
    air.insert("id".into(), Value::from(gap));
    let (list, i) = crate::doc_ops::find_list(v, block).ok_or(format!("no block {block}"))?;
    list.splice(i..=i, [a, Value::Object(air), b]);
    let mut now = air_names(v)?;
    now.remove(air_index(v, block)?);
    rename_airs(&mut mv, &names, &now);
    follow(v, &mv)
}

/// 取り込んだ .zmx（`source.file`）block を、面 after の後の空気で 2 つの取り込みに分け、後ろの分を id to のブロックにする。
/// 文書の操作はファイルを読まないので、ファイルの中の場所 file は呼ぶ側が渡す（[`crate::doc_ops::measured`]）。間の空気は
/// .zmx の面の厚さなので、前の取り込みの最後の面に付いたまま
pub(crate) fn split_import(
    v: &mut Value,
    block: &str,
    after: usize,
    to: &str,
    file: Option<&FileCut>,
) -> Res<()> {
    if to.is_empty() || crate::refs::ids(v).contains(to) {
        return Err(format!("block id {to} is already used"));
    }
    let names = air_names(v)?;
    let (list, i) = crate::doc_ops::find_list(v, block).ok_or(format!("no block {block}"))?;
    let was: Block = serde_json::from_value(list[i].clone()).map_err(|e| e.to_string())?;
    let (f, stop) = splittable(&was)?;
    let file = file.ok_or("the surface numbers of the imported file are not given")?;
    let at = (after + 1, file.coordinate_breaks[0]);

    let mut mv = Moves::default();
    let n = (
        at.0 + file.faces_after,
        file.coordinate_breaks.iter().sum::<usize>(),
    );
    mv.faces.insert(block.into(), two(block, to, at.0, n.0));
    mv.cbs.insert(block.into(), two(block, to, at.1, n.1));
    mv.views.insert(block.into(), vec![block.into(), to.into()]);
    mv.whole.insert(block.into());

    let source = |x: &mut Value, second: bool| {
        let (k, j) = match second {
            true => ("from", file.surface + 1),
            false => ("to", file.surface),
        };
        x["source"]["file"][k] = Value::from(j);
    };
    let (mut a, mut b) = cut(&list[i], at);
    for st in arr_mut(v, "states") {
        let state = st["name"].as_str().unwrap_or_default().to_string();
        let Some(set) = st.get_mut("set").and_then(Value::as_object_mut) else {
            continue;
        };
        let Some(x) = set.remove(block) else { continue };
        for k in x.as_object().into_iter().flatten().map(|(k, _)| k) {
            let ok = match k.as_str() {
                "on" | "off" | "stop" | "surface_edits" | "surface_ops" => true,
                // マルチコンフィグの番号だけを変える状態は、同じ面の範囲を分ける
                "source" => {
                    let y = x[k].get("file").cloned().unwrap_or_default();
                    let y = serde_json::from_value::<crate::ImportFile>(y);
                    y.is_ok_and(|y| (&y.path, y.from, y.to) == (&f.path, f.from, f.to))
                }
                _ => false,
            };
            if !ok {
                return Err(format!("state {state} changes {k} of {block}"));
            }
        }
        let (mut a, mut b) = cut_state(&x, at, stop);
        for (name, y, second) in [(block, &mut a, false), (to, &mut b, true)] {
            if y.get("source").is_some() {
                source(y, second);
            }
            if y.as_object().is_some_and(|o| !o.is_empty()) {
                set.insert(name.to_string(), y.take());
            }
        }
    }
    for (x, second) in [(&mut a, false), (&mut b, true)] {
        source(x, second);
        drop_empty(x);
    }
    b["id"] = Value::from(to);
    let (list, i) = crate::doc_ops::find_list(v, block).ok_or(format!("no block {block}"))?;
    list.splice(i..=i, [a, b]);
    rename_airs(&mut mv, &names, &air_names(v)?);
    follow(v, &mv)
}

/// 分けられる取り込みの、ファイルと絞りの面
fn splittable(b: &Block) -> Res<(&crate::ImportFile, Option<usize>)> {
    let Block::Import {
        id,
        source: crate::ImportSource::File(f),
        groups,
        place,
        faces,
        ..
    } = b
    else {
        return Err(format!(
            "{} is a {} (only a surface list or an imported .zmx can be split)",
            b.id(),
            b.type_name()
        ));
    };
    // プロジェクトの取り込みは、中のブロックを道（`T/L2`）で指す所がどちらに付くか文書から決まらない
    if std::path::Path::new(&f.path)
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("json"))
    {
        return Err(format!(
            "{id} imports a .json file (only an imported .zmx can be split)"
        ));
    }
    if !groups.is_empty() {
        return Err(format!("{id} has groups"));
    }
    if place.moved() {
        return Err(format!("{id} is decentered or tilted"));
    }
    Ok((f, faces.stop))
}

/// ブロック block を面 after の後の空気で分ける操作（[`DocOp::SplitBlock`]）。取り込んだ .zmx ならファイルを読み、
/// 分ける場所を入れる。分けた文書の系の面が、基本とどの状態でも変わらないことも確かめる
pub(crate) fn split_block_op(
    p: &Project,
    env: &crate::Env,
    block: &str,
    after: usize,
    to: &str,
) -> lensbench_core::Result<DocOp> {
    let refuse = |e: String| format!("{block} can't be split: {e}");
    let b =
        crate::doc_ops::find_block(&p.blocks, block).ok_or_else(|| format!("no block {block}"))?;
    let mut op = DocOp::SplitBlock {
        block: block.to_string(),
        after,
        to: to.to_string(),
        file: None,
    };
    if !matches!(b, Block::Import { .. }) {
        return Ok(op);
    }
    let (f, _) = splittable(b).map_err(refuse)?;
    if let DocOp::SplitBlock { file, .. } = &mut op {
        *file = Some(file_cut(f, env, block, after)?);
    }
    let q = crate::doc_ops::apply(p, std::slice::from_ref(&op))?;
    let states = p.states.iter().map(|s| Some(s.name.as_str()));
    for state in std::iter::once(None).chain(states) {
        let o = crate::ExpandOpts {
            state,
            ..crate::ExpandOpts::default()
        };
        // 前から組めない状態は比べない
        let Ok(was) = crate::expand(p, env, &o) else {
            continue;
        };
        let now = crate::expand(&q, env, &o).map_err(|e| refuse(e.to_string()))?;
        if let Some(j) = first_change(&was.system, &now.system) {
            let why =
                format!("the two parts would not build the same system (surface {j} changes)");
            return Err(refuse(why).into());
        }
    }
    Ok(op)
}

/// 取り込み block のファイル f を、面 after の後で分ける場所
fn file_cut(
    f: &crate::ImportFile,
    env: &crate::Env,
    block: &str,
    after: usize,
) -> lensbench_core::Result<FileCut> {
    let opt = lensbench_formats::zmx::LoadOptions {
        cfg: f.config,
        catalog_dirs: env.glass_dirs.clone(),
        ..Default::default()
    };
    let s = lensbench_formats::zmx::load_with(&env.base.join(&f.path), &opt)
        .map_err(|e| e.at(&f.path))?;
    let (a, z) = (
        f.from.unwrap_or(1),
        f.to.unwrap_or(usize::MAX).min(s.image() - 1),
    );
    let cb = |j: &usize| s.surfaces[*j].is_coord_break();
    let faces: Vec<usize> = (a..=z).filter(|j| !cb(j)).collect();
    let refuse = |e: String| format!("{block} can't be split: {e}");
    let surface = (faces.get(after).copied())
        .filter(|_| after + 1 < faces.len())
        .ok_or_else(|| refuse(format!("{block} has no surface after surface {after}")))?;
    // 1 つの玉・貼り合わせの途中は分けられない
    let inside = |e: &lensbench_core::elements::Element| {
        e.from <= surface && surface + 1 < e.from + e.surfaces.len()
    };
    if lensbench_core::elements::split_any(&s).iter().any(inside) {
        let why = format!("there is glass after surface {after} of {block}");
        return Err(refuse(why).into());
    }
    // ミラーの後のファイルの厚さ・曲率は符号が逆で、取り込みは光の進む向きで始まるとみて置くので、同じ面にならない
    let mirrors = (a..=surface).filter(|&j| s.surfaces[j].is_mirror());
    if mirrors.count() % 2 == 1 {
        let why = format!(
            "light runs backwards after surface {after} of {block} (a mirror comes before it)"
        );
        return Err(refuse(why).into());
    }
    Ok(FileCut {
        surface,
        faces_after: faces.len() - after - 1,
        coordinate_breaks: [
            (a..=surface).filter(cb).count(),
            (surface + 1..=z).filter(cb).count(),
        ],
    })
}

/// 系 b の面のうち、系 a と違う最初の面。つながり（ピックアップ・ソルブ・座標の戻り）が値になった分は最後の桁が変わりうるので、
/// 厚さ・曲率・円錐係数・半直径・座標ブレークは 1e-9 まで、ほかの欄（係数・開口・膜など）はそのまま比べる
fn first_change(a: &lensbench_core::System, b: &lensbench_core::System) -> Option<usize> {
    let near = |x: f64, y: f64| x == y || (x - y).abs() <= 1e-9 * (1.0 + x.abs());
    let (x, y) = (&a.surfaces, &b.surfaces);
    (0..x.len().max(y.len())).find(|&j| {
        let (Some(p), Some(q)) = (x.get(j), y.get(j)) else {
            return true;
        };
        let close = near(p.t, q.t) && near(p.c, q.c) && near(p.k, q.k) && near(p.semi, q.semi);
        if p.is_coord_break() && q.is_coord_break() {
            return !(close && p.cb().iter().zip(q.cb()).all(|(x, y)| near(*x, y)));
        }
        let (mut p, mut q) = (p.clone(), q.clone());
        for d in [&mut p, &mut q] {
            (d.t, d.c, d.k, d.semi, d.coord_return) = (0.0, 0.0, 0.0, 0.0, None);
            if let lensbench_core::surface::Aperture::Floating { semi } = &mut d.ap {
                *semi = 0.0;
            }
        }
        !close || format!("{p:?}") != format!("{q:?}")
    })
}

impl Moves {
    /// 設定の中の名前 s（`L1:0.c`・`d1.t`・`L1` と、後に範囲などが付いたもの）の新しい名前。関係なければ None、
    /// 付いて行けない名前は stuck に入れて None
    fn name(&self, s: &str, stuck: &RefCell<BTreeSet<String>>) -> Option<String> {
        let t = s.trim_start();
        let (lead, body) = (&s[..s.len() - t.len()], t);
        let ids = (self.faces.keys())
            .chain(&self.whole)
            .chain(self.names.keys());
        // 長い id から見る（`L1` と `L1.a` があるとき）
        let id = ids
            .filter(|id| crate::var_refs::rename_name(body, id, id).is_some())
            .max_by_key(|id| id.len())?;
        let rest = &body[id.len()..];
        if let Some(new) = self.names.get(id) {
            return Some(format!("{lead}{new}{rest}"));
        }
        if let Some(r) = rest.strip_prefix(':') {
            let n = r.bytes().take_while(u8::is_ascii_digit).count();
            let i = r[..n].parse::<usize>().ok()?;
            for ((b, j, f), (air, item)) in &self.gaps {
                let rest = r[n..]
                    .strip_prefix('.')
                    .and_then(|x| x.strip_prefix(&f[..]));
                let end =
                    |x: &&str| !x.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
                if let Some(rest) = rest.filter(end).filter(|_| b == id && *j == i) {
                    return Some(format!("{lead}{air}.{item}{rest}"));
                }
            }
            let to = self.faces.get(id)?.get(i);
            return to.map(|(b, j)| format!("{lead}{b}:{j}{}", &r[n..]));
        }
        if let Some(r) = rest.strip_prefix('.') {
            let n = r
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '/'))
                .unwrap_or(r.len());
            if let Some((b, j, f)) = self.items.get(&(id.clone(), r[..n].to_string())) {
                return Some(format!("{lead}{b}:{j}.{f}{}", &r[n..]));
            }
        }
        if self.whole.contains(id) {
            stuck.borrow_mut().insert(body.trim_end().to_string());
        }
        None
    }

    /// x の中の面・項目の参照（`{"block", "surface"}`・`{"block", "item"}`）を直す
    fn refs(&self, x: &mut Value, stuck: &RefCell<BTreeSet<String>>) {
        match x {
            Value::Object(o) => {
                if let Some(id) = o.get("block").and_then(Value::as_str).map(str::to_string) {
                    if let Some(item) = o.get("item").and_then(Value::as_str) {
                        let key = (id.clone(), item.to_string());
                        if let Some((b, j, f)) = self.items.get(&key) {
                            o.remove("item");
                            o.insert("block".into(), Value::from(b.as_str()));
                            o.insert("surface".into(), Value::from(*j));
                            o.insert("field".into(), Value::from(f.as_str()));
                        } else if let Some(new) = self.names.get(&id) {
                            o.insert("block".into(), Value::from(new.as_str()));
                        } else if self.whole.contains(&id) {
                            stuck.borrow_mut().insert(format!("{id}.{item}"));
                        }
                    } else {
                        let cb = o.get("coordbrk") == Some(&Value::Bool(true));
                        let map = if cb { &self.cbs } else { &self.faces };
                        let k = o.get("surface").and_then(Value::as_u64).unwrap_or(0) as usize;
                        let field = o.get("field").and_then(Value::as_str).unwrap_or_default();
                        let gap = self.gaps.get(&(id.clone(), k, field.to_string()));
                        if let Some((air, item)) = gap.filter(|_| !cb) {
                            o.remove("surface");
                            o.remove("field");
                            o.insert("block".into(), Value::from(air.as_str()));
                            o.insert("item".into(), Value::from(item.as_str()));
                        } else if let Some((b, j)) = map.get(&id).and_then(|m| m.get(k)) {
                            o.insert("block".into(), Value::from(b.as_str()));
                            o.insert("surface".into(), Value::from(*j));
                        }
                    }
                }
                let rest = o.iter_mut().filter(|(k, _)| *k != "design");
                rest.for_each(|(_, y)| self.refs(y, stuck));
            }
            Value::Array(a) => a.iter_mut().for_each(|y| self.refs(y, stuck)),
            _ => {}
        }
    }
}

/// 文書 v の、動いた面・間隔を指す所を直す。まるごと指していて直せない所があれば誤り
fn follow(v: &mut Value, mv: &Moves) -> Res<()> {
    let stuck = RefCell::new(BTreeSet::new());
    mv.refs(v, &stuck);
    let name = |s: &str| mv.name(s, &stuck).map(Some);
    for d in crate::row_refs::var_sections(v) {
        crate::var_refs::map_names(d, &name);
    }
    crate::row_refs::each_face_name(v, &name, &str::to_string);
    for r in arr_mut(v, "ranges") {
        let Some(s) = r["value"].as_str().map(str::to_string) else {
            continue;
        };
        match name(&s).flatten() {
            // 動かす量の範囲は面の欄には書けない
            Some(t) if t.contains(':') => {
                stuck.borrow_mut().insert(s);
            }
            Some(t) => r["value"] = Value::from(t),
            None => {}
        }
    }
    crate::motions::map_moved(v, &name);
    for m in arr_mut(v, "mechanics") {
        let holds = m["holds"].as_array().into_iter().flatten();
        let held = (holds.chain([&m["gap"]]))
            .filter_map(Value::as_str)
            .find(|x| mv.whole.contains(*x));
        if let Some(x) = held {
            return Err(format!("a mechanical part holds {x}"));
        }
        let gap = m["gap"].as_str().and_then(|x| mv.names.get(x)).cloned();
        if let Some(new) = gap {
            m["gap"] = Value::from(new);
        }
    }
    for p in arr_mut(v, "parts") {
        let at = p["at"].as_str().unwrap_or_default();
        if mv.whole.contains(at) {
            return Err(format!("the parts list has its own entry for {at}"));
        }
    }
    if let Some(view) = v.pointer_mut("/gui/view") {
        for k in ["locked", "lock_place"] {
            if let Some(Value::Array(a)) = view.get_mut(k) {
                let mut out: Vec<Value> = Vec::new();
                for x in a.drain(..) {
                    let new = x.as_str().and_then(|x| mv.views.get(x));
                    let new = new.map(|n| n.iter().map(|s| Value::from(s.as_str())).collect());
                    for y in new.unwrap_or_else(|| vec![x]) {
                        if !out.contains(&y) {
                            out.push(y);
                        }
                    }
                }
                *a = out;
            }
        }
        if let Some(Value::Array(a)) = view.get_mut("mc_order") {
            a.retain_mut(|x| {
                let Some(id) = x[0].as_str().map(str::to_string) else {
                    return true;
                };
                if !mv.whole.contains(&id) {
                    return true;
                }
                // 面の行は同じ面へ。ほかの行（間隔など）は並べ直しの控えから外す
                let key = x[1].as_str().and_then(|k| k.strip_prefix("face:"));
                let Some((i, field)) = key.and_then(|k| k.split_once(':')) else {
                    return false;
                };
                let map = if field.starts_with("cb:") {
                    &mv.cbs
                } else {
                    &mv.faces
                };
                let k = i.parse::<usize>().ok();
                let gap = k.and_then(|k| mv.gaps.get(&(id.clone(), k, field.to_string())));
                if let Some((air, item)) = gap {
                    (x[0], x[1]) = (Value::from(air.as_str()), Value::from(item.as_str()));
                    return true;
                }
                let to = k.and_then(|k| map.get(&id)?.get(k));
                let Some((b, j)) = to else { return false };
                let (b, key) = (Value::from(b.as_str()), format!("face:{j}:{field}"));
                x[0] = b;
                x[1] = Value::from(key);
                true
            });
        }
    }
    let stuck = stuck.into_inner();
    if stuck.is_empty() {
        return Ok(());
    }
    let list: Vec<String> = stuck.into_iter().collect();
    Err(format!(
        "the settings (variables, tolerances, analyses or states) use {} as a whole element or gap",
        list.join(", ")
    ))
}
