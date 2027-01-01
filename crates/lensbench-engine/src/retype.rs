//! 視野・開口の種類を、文書の全部の状態と動きの表で替える（serve の `change_type`、GUI のシステムの設定）。
//!
//! 値は、状態ごと・動きの表の位置ごとに系を組んで、主光線（開口なら光束の太さ）が前と同じになるように換算する。系は変えず、
//! 当てる文書の操作を返す。
//!
//! - 種類を替える所: 基本と、同じ種類の値を使う状態の全部。状態だけの値を替えるときはその状態だけ。ただし動きの表がその値を
//!   持っていれば、表の数の意味は 1 つなので全部
//! - 換算した値が基本と同じになった状態は自分の値を外し、違うようになった状態は自分の値を持つ。換算できない状態は、前の種類の
//!   値を自分で持つ（光線は変わらない）
//! - ほかの状態の値のピックアップは、新しい種類の値でも同じ倍率・オフセットで決まれば残し、決まらなくなれば外して値を書く
//! - 動きの表は、最初の印の状態（無ければ替えた所）で換算する。どの位置でも同じ値になれば表から外し、位置で違うように
//!   なれば足す。換算できない表は残し、[`Retyped::left`] に書く
//! - 表は全部の状態に同じ値を当てるので、表を作った状態とレンズの違う状態では前と同じにならないことがある。位置ごとに比べて、
//!   違えば注意にする

use std::collections::{BTreeMap, BTreeSet};

use lensbench_core::error::Error;
use lensbench_core::par;
use lensbench_core::system::{tidy_fields, ApertureKind, FieldKind};
use lensbench_core::text::{fmt_sig, tidy, TIDY_ROUND};
use lensbench_core::{Result, System};
use lensbench_project::doc_ops::{self, DocOp};
use lensbench_project::motions::{Motion, MotionPos};
use lensbench_project::open::{Opened, Source};
use lensbench_project::value_at::ValueAt;
use lensbench_project::{ApertureSpec, Block, Project};
use serde_json::{json, Map, Value};

use crate::load::SysSpec;

/// 動きの位置を当てた系の値が、前と同じとみる差（一番大きい値に対する比。表の点の間の補間と、値の丸めより大きく取る）
const SAME: f64 = 1e-4;

/// 替える種類
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum To {
    Fields(FieldKind),
    Aperture(ApertureKind),
}

impl To {
    /// 種類の名前（プロジェクトに書く形）
    pub fn key(self) -> Value {
        match self {
            To::Fields(k) => json!(k),
            To::Aperture(k) => json!(k),
        }
    }
}

/// 種類を替えた結果
#[derive(Debug, Default)]
pub struct Retyped {
    /// 替えた所（state）の前の種類。もうその種類なら None（操作も無い）
    pub was: Option<To>,
    /// 当てる文書の操作
    pub ops: Vec<DocOp>,
    /// 替えた所（state）の前の値と新しい値（視野は x・y の並び、開口は 1 つ。絞りの径は半径）
    pub from: Vec<f64>,
    pub to: Vec<f64>,
    /// 換算できずに残した、動きの表の量（住所）。今の数は新しい種類の値として読まれる
    pub left: BTreeSet<String>,
    pub notes: Vec<String>,
}

/// 系のうち、絞りの半径を書く所
#[derive(Debug, Clone, PartialEq)]
enum StopAt {
    /// 前の絞り（id の無い先頭の絞り）
    Lead,
    /// 絞りのブロック
    Block(String),
    /// ブロックの面（光が当たる順の番号と、`surface_edits` の番号）
    Face(String, usize, usize),
}

impl StopAt {
    /// 文書 base の状態 state（当てたものが p）を開いた系 o の絞り
    fn of(o: &Opened, p: &Project, base: &Project, state: Option<&str>) -> Option<StopAt> {
        let j = o.system.stop();
        let Some((id, _)) = o.owners.get(j)? else {
            let lead = matches!(p.blocks.first(), Some(Block::Stop { id, .. }) if id.is_empty());
            // 前の絞りは物体面の次の面
            return (lead && j == 1).then_some(StopAt::Lead);
        };
        // インポートの中の面には、文書からは書けない
        if id.contains('/') {
            return None;
        }
        let span = (o.blocks.iter().find(|b| b.id == *id)?.forward.iter())
            .find(|r| (r[0]..=r[1]).contains(&j))?;
        let before = &o.system.surfaces[span[0]..j];
        let n = before.iter().filter(|s| !s.is_coord_break()).count();
        let blocks = serde_json::to_value(&p.blocks).ok()?;
        let block = raw_block(&blocks, id)?;
        Some(match block["type"] == "stop" {
            true => StopAt::Block(id.clone()),
            // 向きを基本と変える状態でも、上書きの番号は基本の向きのもの
            false => {
                let turned = state.and_then(|s| base.state_of(s));
                let turned =
                    turned.is_some_and(|s| lensbench_project::turn_edits::turned_by(base, s, id));
                let all = (o.system.surfaces[span[0]..=span[1]].iter())
                    .filter(|s| !s.is_coord_break())
                    .count();
                let i = if turned { all - 1 - n } else { n };
                StopAt::Face(id.clone(), n, i)
            }
        })
    }

    /// 動きの表の住所（前の絞りは指せない）
    fn key(&self) -> Option<String> {
        match self {
            StopAt::Lead => None,
            StopAt::Block(id) => Some(format!("{id}.semi")),
            StopAt::Face(id, n, _) => Some(format!("{id}:{n}.semi")),
        }
    }

    /// 状態のピックアップの住所（面の番号は `surface_edits` と同じ）
    fn pick_key(&self) -> Option<String> {
        match self {
            StopAt::Face(id, _, i) => Some(format!("{id}:{i}.semi")),
            _ => self.key(),
        }
    }

    /// 状態 state（None は基本）の絞りの半径を r にする操作。書けなければ None
    fn op(&self, p: &Project, state: Option<&str>, r: f64) -> Option<DocOp> {
        let blocks = serde_json::to_value(&p.blocks).ok()?;
        let (id, fields) = match self {
            StopAt::Lead if state.is_some() => return None,
            StopAt::Lead => {
                let mut b = p.blocks.first()?.clone();
                if let Block::Stop { semi, .. } = &mut b {
                    *semi = r;
                }
                return Some(DocOp::SetLead {
                    stop: Some(Box::new(b)),
                });
            }
            StopAt::Block(id) => (id, one("semi", json!(r))),
            StopAt::Face(id, _, n) => {
                // 状態の `surface_edits` は基本の並びを置き換えるので、状態に無ければ基本の並びから
                let own = state.and_then(|s| {
                    let s = p.states.iter().find(|x| x.name == s)?;
                    s.set.get(id)?.get("surface_edits").cloned()
                });
                let list = own.or_else(|| raw_block(&blocks, id)?.get("surface_edits").cloned());
                let mut list = match list {
                    Some(Value::Array(l)) => l,
                    _ => Vec::new(),
                };
                match list.iter_mut().find(|e| e["surface"] == json!(n)) {
                    Some(e) => e["set"]["semi"] = json!(r),
                    None => list.push(json!({"surface": n, "set": {"semi": r}})),
                }
                (id, one("surface_edits", Value::Array(list)))
            }
        };
        Some(match state {
            Some(s) => DocOp::SetState {
                state: s.into(),
                block: Some(id.clone()),
                fields,
                rows: None,
            },
            None => DocOp::SetBlock {
                block: id.clone(),
                fields,
            },
        })
    }
}

fn one(k: &str, v: Value) -> Map<String, Value> {
    Map::from_iter([(k.to_string(), v)])
}

/// ブロックの並び v の中の、id のブロック
fn raw_block<'a>(v: &'a Value, id: &str) -> Option<&'a Value> {
    let l = v.as_array()?;
    l.iter().find(|b| b["id"] == id).or_else(|| {
        l.iter().find_map(|b| {
            (lensbench_project::BLOCK_LISTS.iter()).find_map(|k| raw_block(b.pointer(k)?, id))
        })
    })
}

/// 2 つの値の並びが、丸めの幅で同じか
fn near(a: &[f64], b: &[f64], tol: f64) -> bool {
    let size = a.iter().chain(b).fold(0.0, |m: f64, x| m.max(x.abs()));
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol * size)
}

/// 項目（視野か開口）の JSON が、丸めの幅で同じか（ほかの項目は全部同じ）
fn same_item(a: &Value, b: &Value) -> bool {
    let split = |v: &Value| {
        let mut rest = v.clone();
        let o = rest.as_object_mut();
        let o = o.map(|o| (o.remove("points"), o.remove("value")));
        let (points, value) = o.unwrap_or_default();
        let l = points
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        let l = l.filter_map(Value::as_array).flatten().chain(&value);
        (l.filter_map(Value::as_f64).collect::<Vec<_>>(), rest)
    };
    let ((x, a), (y, b)) = (split(a), split(b));
    a == b && near(&x, &y, TIDY_ROUND)
}

/// 状態と動きの位置
type Spot = (Option<String>, Vec<MotionPos>);

struct Job<'a> {
    src: &'a Source,
    c: &'a SysSpec,
    p: &'a Project,
    to: To,
}

impl Job<'_> {
    /// 文書 src の、状態 state・動きの位置 at の系
    fn open(&self, src: &Source, state: Option<&str>, at: &[MotionPos]) -> Result<Opened> {
        let c = SysSpec {
            cfg: 1,
            state: state.map(str::to_string),
            at: at.to_vec(),
            ..self.c.clone()
        };
        crate::load::load_source_turns(src, &c)
    }

    /// 系 s の今の値を、新しい種類で表した値。表せなければ None
    fn value(&self, s: &System) -> Option<Vec<f64>> {
        match self.to {
            To::Fields(k) => {
                // 物体側テレセントリックの入射瞳は無限遠なので、角度と高さは対応しない
                let was = FieldKind::of(s.field_type).0;
                if s.telecentric && [was, k].contains(&FieldKind::Angle) {
                    return None;
                }
                let mut v: Vec<[f64; 2]> = (s.fields.iter())
                    .map(|f| match was == k {
                        true => Some([f.x, f.y]),
                        false => s.field_in_kinds(f.x, f.y).of(k),
                    })
                    .collect::<Option<_>>()?;
                tidy_fields(&mut v);
                Some(v.into_flattened())
            }
            To::Aperture(k) => Some(vec![tidy(s.aperture_in(k)?)]),
        }
    }

    /// 状態を当てた文書 p の値の種類が from か
    fn is_of(&self, p: &Project, from: To) -> bool {
        match from {
            To::Fields(k) => p.fields.kind == k,
            To::Aperture(k) => p.aperture.kind == k,
        }
    }

    /// 動きの表の量の住所 k が、替える値か
    fn moves(&self, k: &str) -> bool {
        match self.to {
            To::Fields(_) => k.starts_with("fields/points/"),
            To::Aperture(_) => k == "aperture/value",
        }
    }

    /// 項目の名前（系の値の中）
    fn item(&self) -> &'static str {
        match self.to {
            To::Fields(_) => "fields",
            To::Aperture(_) => "aperture",
        }
    }

    /// 文書 p（状態を当てたもの）の項目に、値 v を新しい種類で書いたもの
    fn written(&self, p: &Project, v: &[f64]) -> Value {
        match self.to {
            To::Fields(k) => {
                let mut f = p.fields.clone();
                f.kind = k;
                f.points = v.chunks(2).map(|a| [a[0], a[1]]).collect();
                f.solve = None;
                json!(f)
            }
            To::Aperture(kind) => json!(ApertureSpec {
                kind,
                value: if kind == ApertureKind::Float {
                    0.0
                } else {
                    v[0]
                },
            }),
        }
    }

    /// 今の値のまま書いたもの
    fn kept(&self, p: &Project) -> Value {
        match self.to {
            To::Fields(_) => json!(p.fields),
            To::Aperture(_) => json!(p.aperture),
        }
    }

    /// 種類を替える前と後の系で比べる量（新しい種類の視野の値か、絞りの上の光束の半径）
    fn light(&self, s: &System) -> Option<Vec<f64>> {
        match self.to {
            To::Fields(_) => self.value(s),
            To::Aperture(_) => Some(vec![s.aperture_in(ApertureKind::Float)?]),
        }
    }

    fn unit(&self) -> &'static str {
        match self.to {
            To::Fields(FieldKind::Angle) => "°",
            _ => " mm",
        }
    }
}

/// 動き m の位置の並び
fn spots(m: &Motion) -> Vec<Vec<MotionPos>> {
    let one = |at: &Option<f64>| {
        vec![MotionPos {
            name: m.name.clone(),
            at: *at,
        }]
    };
    m.at.iter().map(one).collect()
}

/// 状態の名前（None は基本）を文に出す形に
fn named(s: &Option<String>) -> String {
    match s {
        Some(n) => n.clone(),
        None => "(base)".into(),
    }
}

/// 状態 state（自分の値を替えるときだけ。None は基本）で、種類を to に替える。state の値が換算できなければ誤り
pub fn change_type(
    src: &Source,
    c: &SysSpec,
    state: Option<&str>,
    to: To,
) -> lensbench_core::Result<Retyped> {
    let p = (src.project()).ok_or_else(|| Error::Invalid("not a project file".into()))?;
    let job = Job { src, c, p, to };
    job.run(state)
}

/// 種類の変更 changes（状態と種類）を、前の変更を当てた文書に順に当てる。換算できない変更は飛ばし、理由を返す
pub fn change_types(
    src: &Source,
    c: &SysSpec,
    changes: &[(Option<String>, To)],
) -> lensbench_core::Result<Vec<Result<Retyped>>> {
    let mut now: Option<Source> = None;
    let mut out = Vec::new();
    for (state, to) in changes {
        let src = now.as_ref().unwrap_or(src);
        let r = change_type(src, c, state.as_deref(), *to);
        if matches!(r, Err(Error::Cancelled)) {
            return Err(Error::Cancelled);
        }
        if let (Ok(r), Some(p)) = (&r, src.project()) {
            if !r.ops.is_empty() {
                let p = doc_ops::apply(p, &r.ops).map_err(Error::Invalid)?;
                now = src.with_project(p);
            }
        }
        out.push(r);
    }
    Ok(out)
}

impl Job<'_> {
    fn run(&self, state: Option<&str>) -> Result<Retyped> {
        let (p, item) = (self.p, self.item());
        let mut out = Retyped::default();
        let edited = state.map(str::to_string);
        let at_state = |s: &Option<String>| match s {
            Some(n) => p.with_state(n),
            None => Ok(p.clone()),
        };
        let here = at_state(&edited)?;
        let from = match self.to {
            To::Fields(_) => To::Fields(here.fields.kind),
            To::Aperture(_) => To::Aperture(here.aperture.kind),
        };
        if from == self.to {
            return Ok(out);
        }
        out.was = Some(from);

        // 替える所。表がその値を持てば、1 つの状態だけを替えることはできない
        let tabled = (p.motions.iter()).any(|m| m.moves().iter().any(|k| self.moves(k)));
        let only = state.is_some() && !tabled;
        let mut places = vec![edited.clone()];
        let mut docs: BTreeMap<Option<String>, Project> = BTreeMap::from([(edited.clone(), here)]);
        if !only {
            let states = p.states.iter().map(|s| Some(s.name.clone()));
            for s in std::iter::once(None).chain(states) {
                if s == edited {
                    continue;
                }
                let d = at_state(&s)?;
                if self.is_of(&d, from) {
                    places.push(s.clone());
                    docs.insert(s, d);
                }
            }
        }

        // 場所ごとの、新しい種類の値
        let opened = par::map_or_cancel(&places, |s| self.open(self.src, s.as_deref(), &[]))?;
        let mut values: BTreeMap<Option<String>, Vec<f64>> = BTreeMap::new();
        let mut stops: BTreeMap<Option<String>, StopAt> = BTreeMap::new();
        for (s, o) in places.iter().zip(opened) {
            let o = match o {
                Ok(o) => o,
                Err(e) if *s == edited => return Err(e),
                Err(_) => continue,
            };
            if self.to == To::Aperture(ApertureKind::Float) {
                match StopAt::of(&o, &docs[s], p, s.as_deref()) {
                    Some(at) => drop(stops.insert(s.clone(), at)),
                    None if *s == edited => {
                        return Err(Error::Invalid(
                            "the stop's radius can't be written in the project (give the stop surface's block an id)".into(),
                        ))
                    }
                    None => continue,
                }
            }
            if let Some(v) = self.value(&o.system) {
                values.insert(s.clone(), v);
            }
            if *s == edited {
                out.from = match self.to {
                    To::Fields(_) => o.system.fields.iter().flat_map(|f| [f.x, f.y]).collect(),
                    To::Aperture(_) => vec![match o.system.aperture {
                        (ApertureKind::Float, _) => o.system.surfaces[o.system.stop()].semi,
                        (_, v) => v,
                    }],
                };
            }
        }
        let Some(v) = values.get(&edited).cloned() else {
            return Err(Error::Invalid(match self.to {
                To::Fields(_) => "the fields can't be written in the new type: a chief ray doesn't reach the image, or the type can't express the field".into(),
                To::Aperture(_) => "the aperture can't be written in the new type for this system".into(),
            }));
        };
        out.to = v;

        let has = |s: &str| (p.states.iter()).any(|x| x.name == s && x.system.contains_key(item));
        let (mut own, mut kept) = (Vec::new(), Vec::new());
        let set_state = |s: &str, v: Value| DocOp::SetState {
            state: s.into(),
            block: None,
            fields: one(item, v),
            rows: Some(Vec::new()),
        };
        let mut ops = Vec::new();
        // 基本（換算できなければ前の種類のまま）
        let base = match (docs.get(&None), values.get(&None)) {
            (Some(d), Some(v)) => {
                let w = self.written(d, v);
                ops.push(DocOp::SetProject {
                    fields: one(item, w.clone()),
                    rows: Some(Vec::new()),
                });
                // 前の絞りは、入射瞳径で書いた系では入射瞳径と同じ径で描く
                let semi = match self.to {
                    To::Aperture(ApertureKind::Float) => {
                        stops.get(&None).map(|a| (a.clone(), v[0]))
                    }
                    To::Aperture(ApertureKind::Epd) if matches!(p.blocks.first(), Some(Block::Stop { id, .. }) if id.is_empty()) => {
                        Some((StopAt::Lead, v[0] / 2.0))
                    }
                    _ => None,
                };
                ops.extend(semi.and_then(|(at, r)| at.op(p, None, r)));
                w
            }
            _ => self.kept(p),
        };
        if places.contains(&None) && !values.contains_key(&None) {
            kept.push(named(&None));
        }
        let mut wanted = BTreeMap::new();
        for s in &places {
            let Some(name) = s else { continue };
            let w = match values.get(s) {
                Some(v) => self.written(&docs[s], v),
                None => {
                    kept.push(name.clone());
                    self.kept(&docs[s])
                }
            };
            wanted.insert(name.clone(), w.clone());
            if same_item(&w, &base) {
                if has(name) {
                    ops.push(set_state(name, Value::Null));
                }
            } else {
                if !has(name) {
                    own.push(name.clone());
                }
                ops.push(set_state(name, w));
            }
        }
        let mut doc = doc_ops::apply(p, &ops).map_err(Error::Invalid)?;
        let mut unpicked = Vec::new();
        if self.to == To::Aperture(ApertureKind::Float) {
            // 絞りの半径を書く所: 替えた状態と、もともと絞りの径を使う状態（基本の半径に付いていく値を前のままに）
            let mut stop_at: Vec<(String, f64, Option<StopAt>)> = Vec::new();
            for s in &p.states {
                let key = Some(s.name.clone());
                if let (Some(v), Some(at)) = (values.get(&key), stops.get(&key)) {
                    stop_at.push((s.name.clone(), v[0], Some(at.clone())));
                } else if !places.contains(&key) {
                    let d = p.with_state(&s.name)?;
                    let Ok(o) = self.open(self.src, Some(&s.name), &[]) else {
                        continue;
                    };
                    if d.aperture.kind == ApertureKind::Float {
                        let r = o.system.surfaces[o.system.stop()].semi;
                        stop_at.push((s.name.clone(), r, StopAt::of(&o, &d, p, Some(&s.name))));
                    }
                }
            }
            // 書いた半径をほかの状態のピックアップが写すので、どの状態も変わらなくなるまで
            let mut round = 0;
            loop {
                let mut again = false;
                let mut given_up = Vec::new();
                for (name, r, at) in &stop_at {
                    let now = self.open(&self.source(&doc)?, Some(name), &[]).ok();
                    let now = now.map(|o| o.system.surfaces[o.system.stop()].semi);
                    if now.is_some_and(|x| near(&[x], &[*r], TIDY_ROUND)) {
                        continue;
                    }
                    let write = at.as_ref().and_then(|at| at.op(&doc, Some(name), *r));
                    let add = match write.filter(|_| round <= stop_at.len()) {
                        Some(op) => {
                            if places.contains(&Some(name.clone()))
                                && !has(name)
                                && !own.contains(name)
                            {
                                own.push(name.clone());
                            }
                            let key = at.as_ref().and_then(StopAt::pick_key);
                            let state = doc.states.iter().find(|x| x.name == *name);
                            let picks = state.map(|x| x.picks.clone()).unwrap_or_default();
                            let (gone, picks): (Vec<_>, Vec<_>) = (picks.into_iter())
                                .partition(|x| Some(x.to.to_string()) == key);
                            let mut add = Vec::new();
                            if !gone.is_empty() {
                                unpicked.extend(key.map(|k| format!("{k} ({name})")));
                                add.push(DocOp::SetPicks {
                                    state: name.clone(),
                                    picks,
                                });
                            }
                            add.push(op);
                            add
                        }
                        // 書けない状態（前の絞りの径は状態で変えられない）は、前の種類の値を持つ
                        None if places.contains(&Some(name.clone())) => {
                            let w = self.kept(&docs[&Some(name.clone())]);
                            kept.push(name.clone());
                            own.retain(|x| x != name);
                            wanted.insert(name.clone(), w.clone());
                            given_up.push(name.clone());
                            vec![set_state(name, w)]
                        }
                        None => {
                            return Err(Error::Invalid(
                                "the stop's radius can't be written in the project (give the stop surface's block an id)".into(),
                            ))
                        }
                    };
                    doc = doc_ops::apply(&doc, &add).map_err(Error::Invalid)?;
                    ops.extend(add);
                    again = true;
                }
                stop_at.retain(|x| !given_up.contains(&x.0));
                if !again {
                    break;
                }
                round += 1;
            }
        }
        // 外したピックアップの値を写す状態もあるので、外す物が無くなるまで
        loop {
            let (more, told) = self.unpick(&doc, &wanted)?;
            if more.is_empty() {
                break;
            }
            doc = doc_ops::apply(&doc, &more).map_err(Error::Invalid)?;
            ops.extend(more);
            unpicked.extend(told);
        }

        // 動きの表
        let mut done: Vec<(String, Option<String>)> = Vec::new();
        let mut motions = p.motions.clone();
        let mut told = Vec::new();
        let first = (motions.iter().enumerate()).min_by_key(|(_, m)| m.role);
        let first = first.map(|(i, _)| i);
        for i in 0..motions.len() {
            let tabled_here = motions[i].moves().iter().any(|k| self.moves(k));
            if !tabled_here && (tabled || only || first != Some(i)) {
                continue;
            }
            let marked = (motions[i].marks.iter())
                .map(|m| Some(m.state.clone()))
                .find(|s| values.contains_key(s));
            let refer = marked.unwrap_or_else(|| edited.clone());
            match self.table(&motions[i], &refer, &values[&refer], stops.get(&refer))? {
                Some(new) => {
                    let old = std::mem::replace(&mut motions[i], new);
                    let mut trial = doc.clone();
                    trial.motions.clone_from(&motions);
                    if trial.check_motions().is_err() {
                        motions[i] = old;
                    } else {
                        if motions[i] != old {
                            told.push(old.name.clone());
                        }
                        done.push((old.name, refer));
                        continue;
                    }
                }
                None if !tabled_here => continue,
                None => {}
            }
            let m = &motions[i];
            let keys = m.moves();
            out.left
                .extend(keys.into_iter().filter(|k| self.moves(k)).map(String::from));
        }
        if motions != p.motions {
            let v = serde_json::to_value(&motions).map_err(|e| Error::Invalid(e.to_string()))?;
            let op = DocOp::SetProject {
                fields: one("motions", v),
                rows: None,
            };
            doc = doc_ops::apply(&doc, std::slice::from_ref(&op)).map_err(Error::Invalid)?;
            ops.push(op);
        }
        if !told.is_empty() {
            out.notes.push(format!(
                "also converted: the table of motion {}",
                told.join(", ")
            ));
        }
        if !own.is_empty() {
            out.notes.push(format!(
                "these states now have their own values, because the same light needs a different value in each state: {}",
                own.join(", ")
            ));
        }
        if !unpicked.is_empty() {
            out.notes.push(format!(
                "the pickups of these values were removed, because the same light is no longer a multiple of the value they follow: {}",
                unpicked.join(", ")
            ));
        }
        if !kept.is_empty() {
            out.notes.push(format!(
                "these states keep the old type, because their values can't be written in the new one: {}",
                kept.join(", ")
            ));
        }
        if out.left.is_empty() {
            // 変えた表は、別の種類で自分の値を持つ状態にも当たる
            if doc.motions != p.motions {
                places = (std::iter::once(None))
                    .chain(p.states.iter().map(|s| Some(s.name.clone())))
                    .collect();
            }
            self.compare(&doc, &places, &done, &mut out.notes)?;
        }
        out.ops = ops;
        Ok(out)
    }

    /// 種類を替えた文書 doc で、状態のピックアップが項目の値を替えてしまう所: 値が前と違うようになったピックアップを外し、値
    /// （wanted、替えなかった状態は前の値）を状態に書く操作と、外した所の名前
    fn unpick(
        &self,
        doc: &Project,
        wanted: &BTreeMap<String, Value>,
    ) -> Result<(Vec<DocOp>, Vec<String>)> {
        let item = self.item();
        let mut off = Vec::new();
        for s in &doc.states {
            let of = |at: &ValueAt| match at {
                ValueAt::System(x) => x.system.strip_prefix(item).map(str::to_string),
                _ => None,
            };
            if !s.picks.iter().any(|x| of(&x.to).is_some()) {
                continue;
            }
            let want = match wanted.get(&s.name) {
                Some(w) => w.clone(),
                None => self.kept(&self.p.with_state(&s.name)?),
            };
            let now = self.kept(&doc.with_state(&s.name)?);
            let same = |k: &str| match (want.pointer(k), now.pointer(k)) {
                (Some(a), Some(b)) => match (a.as_f64(), b.as_f64()) {
                    (Some(a), Some(b)) => near(&[a], &[b], TIDY_ROUND),
                    _ => a == b,
                },
                (a, b) => a == b,
            };
            let (gone, picks): (Vec<_>, Vec<_>) =
                (s.picks.iter().cloned()).partition(|x| of(&x.to).is_some_and(|k| !same(&k)));
            if gone.is_empty() {
                continue;
            }
            let keys = gone.iter().filter_map(|x| of(&x.to));
            let told: Vec<String> = keys.map(|k| format!("{item}{k} ({})", s.name)).collect();
            let from: Vec<String> = gone.iter().map(|x| x.from.clone()).collect();
            let ops = vec![
                DocOp::SetPicks {
                    state: s.name.clone(),
                    picks,
                },
                DocOp::SetState {
                    state: s.name.clone(),
                    block: None,
                    fields: one(item, want),
                    rows: Some(Vec::new()),
                },
            ];
            off.push((&s.name, from, ops, told));
        }
        // 写す元の状態も直すなら、元を直してから見る（元が前の値に戻れば、ピックアップは残せる）
        let waits = |x: &(&String, Vec<String>, _, _)| {
            (off.iter()).any(|y| y.0 != x.0 && x.1.contains(y.0))
        };
        let first: Vec<bool> = off.iter().map(|x| !waits(x)).collect();
        let all = !first.contains(&true);
        let (mut ops, mut told) = (Vec::new(), Vec::new());
        for (x, now) in off.into_iter().zip(first) {
            if now || all {
                ops.extend(x.2);
                told.extend(x.3);
            }
        }
        Ok((ops, told))
    }

    fn source(&self, p: &Project) -> Result<Source> {
        (self.src.with_project(p.clone()))
            .ok_or_else(|| Error::Invalid("not a project file".into()))
    }

    /// 動き m の表を、状態 refer の系で換算したもの。fixed は位置を当てない refer の新しい値、stop は refer の絞りの所。
    /// 換算できない位置があれば None
    fn table(
        &self,
        m: &Motion,
        refer: &Option<String>,
        fixed: &[f64],
        stop: Option<&StopAt>,
    ) -> Result<Option<Motion>> {
        // 足す量は、当てる前の値で意味が変わる
        if m.add.keys().any(|k| self.moves(k)) {
            return Ok(None);
        }
        let v = par::map_or_cancel(&spots(m), |at| {
            self.value(&self.open(self.src, refer.as_deref(), at).ok()?.system)
        })?;
        let Some(v) = v.into_iter().collect::<Option<Vec<_>>>() else {
            return Ok(None);
        };
        if v.iter().any(|x| x.len() != fixed.len()) {
            return Ok(None);
        }
        let key = |i: usize| match self.to {
            To::Fields(_) => Some(format!("fields/points/{}/{}", i / 2, i % 2)),
            To::Aperture(ApertureKind::Float) => stop?.key(),
            To::Aperture(_) => Some("aperture/value".into()),
        };
        let mut new = m.clone();
        new.values.retain(|k, _| !self.moves(k));
        let all = v.iter().all(|x| near(x, fixed, TIDY_ROUND));
        for (i, f) in fixed.iter().enumerate() {
            let row: Vec<f64> = v.iter().map(|x| x[i]).collect();
            // 同じ値だけの量は書かない（動かす量が無くなるなら書く）
            if row.iter().all(|x| x == f) || all && !new.moves().is_empty() {
                continue;
            }
            let Some(k) = key(i) else { return Ok(None) };
            new.values.insert(k, row.into_iter().map(Some).collect());
        }
        if new.moves().is_empty() {
            for i in 0..fixed.len() {
                let Some(k) = key(i) else { return Ok(None) };
                let row = v.iter().map(|x| Some(x[i])).collect();
                new.values.insert(k, row);
            }
        }
        Ok(Some(new))
    }

    /// 動きの位置で、種類を替えた文書 doc の光が前と同じかを状態ごとに見て、違えば注意を足す。done は表を換算した動きと、
    /// 換算に使った状態
    fn compare(
        &self,
        doc: &Project,
        places: &[Option<String>],
        done: &[(String, Option<String>)],
        notes: &mut Vec<String>,
    ) -> Result<()> {
        let p = self.p;
        if p.motions.is_empty() {
            return Ok(());
        }
        let ends: Vec<MotionPos> = (p.motions.iter())
            .map(|m| MotionPos {
                name: m.name.clone(),
                at: m.ends()[0],
            })
            .collect();
        // 位置を当てると同じ系になる状態をまとめる
        let mut groups: Vec<(Project, Vec<Option<String>>)> = Vec::new();
        for s in places {
            let d = match s {
                Some(n) => p.with_state(n)?,
                None => p.clone(),
            };
            let Ok(d) = d.with_positions(&ends, s.as_deref()) else {
                continue;
            };
            match groups.iter_mut().find(|g| g.0 == d) {
                Some(g) => g.1.push(s.clone()),
                None => groups.push((d, vec![s.clone()])),
            }
        }
        // 動きごとの表の点と、全部の動きの端の組
        let mut at: Vec<Vec<MotionPos>> = p.motions.iter().flat_map(spots).collect();
        if p.motions.len() > 1 {
            let mut corners: Vec<Vec<MotionPos>> = vec![Vec::new()];
            for m in &p.motions {
                corners = (corners.iter())
                    .flat_map(|c| {
                        m.ends().map(|at| {
                            let name = m.name.clone();
                            [&c[..], &[MotionPos { name, at }]].concat()
                        })
                    })
                    .collect();
            }
            at.extend(corners);
        }
        let known = |g: &[Option<String>], at: &[MotionPos]| matches!(at, [a] if done.iter().any(|(m, s)| *m == a.name && g.contains(s)));
        let list: Vec<(usize, Spot)> = (groups.iter().enumerate())
            .flat_map(|(i, (_, g))| {
                (at.iter().filter(|at| !known(g, at)))
                    .map(move |at| (i, (g[0].clone(), at.clone())))
            })
            .collect();
        let after = self.source(doc)?;
        let off = par::map_or_cancel(&list, |(_, (s, at))| {
            let s = s.as_deref();
            let a = self.light(&self.open(self.src, s, at).ok()?.system)?;
            let b = self.open(&after, s, at).ok();
            let b = b.and_then(|o| self.light(&o.system)).unwrap_or_default();
            (!near(&a, &b, SAME)).then_some((a, b))
        })?;
        let size = |v: &[f64]| v.iter().fold(0.0, |m: f64, x| m.max(x.abs()));
        for (i, (_, g)) in groups.iter().enumerate() {
            let worst = (list.iter().zip(&off))
                .filter(|((k, _), _)| *k == i)
                .filter_map(|((_, (_, at)), d)| Some((at, d.as_ref()?)))
                .max_by(|a, b| {
                    let of = |(a, b): &(Vec<f64>, Vec<f64>)| (size(a) / size(b)).ln().abs();
                    of(a.1).total_cmp(&of(b.1))
                });
            let Some((at, (a, b))) = worst else { continue };
            let at: Vec<String> = (at.iter())
                .map(|x| format!("{} = {}", x.name, crate::motion::text(x.at)))
                .collect();
            let names: Vec<String> = g.iter().map(named).collect();
            let u = self.unit();
            notes.push(format!(
                "at the positions of the motions, the light is not the same as before in {} (at {}: {} → {}). The table of a motion sets the same values in every state",
                names.join(", "),
                at.join(", "),
                format_args!("{}{u}", fmt_sig(size(a), 4)),
                format_args!("{}{u}", fmt_sig(size(b), 4)),
            ));
        }
        Ok(())
    }
}
