//! 要素を動かす・外すときの間隔の決まり: 間隔（空気）の合計を変えない。
//!
//! - 外した所: 要素の前の間隔に、後ろの間隔を足す
//! - 入れた所: そこの間隔を、要素の前と後ろに分ける。1 つだけ動かすときは元の所での前後の割合で分けるので、後へ動かして
//!   前へ動かすと元の値に戻る。続いて並んでいた要素（群の中も）は中の間隔のまま 1 つとして扱い、離れた所から集めた要素は
//!   等しく分ける
//!
//! 状態ごとの値も、状態ごとに同じ決まりで決める。状態のピックアップで決まる間隔は、ピックアップを残してオフセットで合わせる
//! （[`Held`]）。要素の後ろの空気のブロックは id ごと要素に付いて動き、変わるのは値だけ。
//! 並びの先頭の前が、無限遠の物体（間隔が無い）・有限の物体・前の絞りのすぐ後（間隔 0）なら、並びの中で先頭を出入りする
//! 要素は、前の間隔だけを持って動く（先頭から後へ動かすと、元の後ろの間隔が前に来て、入った所の間隔が後ろに残る。先頭へ
//! 動かすのはその逆）。隣と入れ替えるなら、間隔はどれも元の所に残る。物体距離は桁が違うことが多く、割合で分けると要素が隣に
//! くっつくので、並びから外す・ほかの並びから入れるときだけ物体距離を変える。
//! 要素が 1 つも残らない並びでは、頭の間隔は元のまま。
//! 並びの頭の間隔は、前の絞りの後・BS の口の先の頭の空気か、有限の物体までの距離

use lensbench_project::doc_ops::{self, DocOp};
use lensbench_project::state_picks::value_of;
use lensbench_project::value_at::{ItemAt, SystemAt, ValueAt};
use lensbench_project::{Block, Project, State};
use serde_json::Value;
use std::collections::BTreeSet;

use crate::doc_edit::group_ids;
use crate::doc_view::clean;
use crate::i18n::{tr, trf};
use crate::row_list::{rows_at, with_rows, Item, Rows};

/// 間隔の値: 基本と、状態ごと（文書の状態の順）
type Vals = Vec<f64>;

/// 要素 ids を動かす・外す操作 ops（空気は要素と一緒に動く・外れる）に、間隔を決め直す操作を続ける
pub(crate) fn keep(p: &Project, ops: Vec<DocOp>, ids: &[String]) -> Result<Vec<DocOp>, String> {
    let q = doc_ops::apply(p, &ops)?;
    let r = settle(p, &q, ids)?;
    let mut ops = ops;
    ops.extend(doc_ops::diff(&q, &r)?);
    Ok(ops)
}

/// 文書 p の要素・群 ids を動かした・外した文書 q の、間隔を決め直した文書
pub(crate) fn settle(p: &Project, q: &Project, ids: &[String]) -> Result<Project, String> {
    let mut moved: BTreeSet<String> = ids.iter().cloned().collect();
    for id in ids {
        moved.extend(group_ids(p, id));
    }
    let mut held = Held::read(p);
    let was: Vec<Line> = (keys(p).into_iter())
        .filter_map(|k| Line::read(p, k, &moved, &held))
        .collect();
    let mut r = q.clone();
    for key in keys(q) {
        let Some(old) = was.iter().find(|l| l.key == key) else {
            continue;
        };
        // 書くたびに読み直す（間隔に付けた名前がほかの並びの名前と重ならないように）
        let Some(rows) = rows_at(&r, &key) else {
            continue;
        };
        let here = |it: &Item| moved.contains(it.block.id());
        if !old.items.iter().any(|x| x.moved) && !rows.items.iter().any(here) {
            continue;
        }
        r = place(&r, old, rows, &was, &moved, &mut held)?;
    }
    held.write(&mut r)?;
    Ok(r)
}

/// 要素 id を間に差し込む操作 ops に、前の間隔を基本と全部の状態で半分ずつに分ける操作を続ける
pub(crate) fn halve(p: &Project, ops: Vec<DocOp>, id: &str) -> Result<Vec<DocOp>, String> {
    let q = doc_ops::apply(p, &ops)?;
    let mut held = Held::read(p);
    let (key, rows, i) = find_row(&q, id)?;
    // 分ける前の間隔: 前の要素の後ろか、口の先の頭
    let old = Line::read(p, key.clone(), &BTreeSet::new(), &held);
    let gap = match i.checked_sub(1) {
        Some(j) => {
            let prev = rows.items[j].block.id();
            old.and_then(|l| l.items.into_iter().find(|x| x.id == prev)?.gap)
        }
        None => old.and_then(|l| l.front),
    };
    let half: Vals = gap.ok_or_else(lost)?.iter().map(|x| x / 2.0).collect();
    let mut w = Writer::new(&q, &key, rows, &mut held);
    w.set(i.checked_sub(1), &half)?;
    w.set(Some(i), &half)?;
    let mut r = w.done(&key)?;
    held.write(&mut r)?;
    let mut ops = ops;
    ops.extend(doc_ops::diff(&q, &r)?);
    Ok(ops)
}

/// 並びの最後に足した要素 id の前の間隔を、基本と全部の状態で t にする操作。今までの最後の間隔の状態ごとの違い（動きの
/// 表の値も）は、id の後ろの間隔へ移す: 見ている状態 state の後ろの間隔は今のまま、ほかの状態は前の間隔の差だけ違う
/// （違いを消さないので、群だけが動いて像面が止まっている系は、どの状態でも像面が止まったまま）
pub(crate) fn end_gap(
    p: &Project,
    state: Option<&str>,
    id: &str,
    t: f64,
) -> Result<Vec<DocOp>, String> {
    let mut held = Held::read(p);
    let (key, rows, i) = find_row(p, id)?;
    let line = Line::read(p, key.clone(), &BTreeSet::new(), &held).ok_or_else(lost)?;
    let (before, prev_airs) = match i.checked_sub(1) {
        Some(j) => (line.items[j].gap.clone(), rows.items[j].airs.as_slice()),
        None => (line.front.clone(), lead_airs(&rows)),
    };
    let before = before.ok_or_else(lost)?;
    let after = line.items[i].gap.as_ref().ok_or_else(lost)?;
    let prev: Vec<(String, f64)> = (prev_airs.iter())
        .filter_map(|b| match b {
            Block::Air { id, t, .. } if !id.is_empty() => Some((id.clone(), *t)),
            _ => None,
        })
        .collect();
    let now = state_row(p, state);
    let d = after[now] - before[now];
    let moved: Vals = before.iter().map(|x| x + d).collect();
    let mut w = Writer::new(p, &key, rows, &mut held);
    w.set(i.checked_sub(1), &vec![t; before.len()])?;
    w.set(Some(i), &moved)?;
    let tabled = (p.motions.iter()).any(|m| prev.iter().any(|a| has_motion(m, &a.0)));
    let to = match tabled {
        true => Some(w.name_air(i)?),
        false => None,
    };
    let mut r = w.done(&key)?;
    held.write(&mut r)?;
    if let Some(to) = to {
        for m in &mut r.motions {
            for (a, now) in &prev {
                // 続く空気がほかにもあれば、その分も足した長さ
                let d = d + before[0] - now;
                let (a, to) = (format!("{a}.t"), format!("{to}.t"));
                if let Some(mut v) = m.values.remove(&a) {
                    v.iter_mut().flatten().for_each(|x| *x = clean(*x + d));
                    m.values.insert(to.clone(), v);
                }
                if let Some(v) = m.add.remove(&a) {
                    m.add.insert(to, v);
                }
            }
        }
    }
    doc_ops::diff(p, &r)
}

/// 要素 id の後ろの間隔を、基本と全部の状態（動きの表の値も）で d だけ延ばす操作
pub(crate) fn lengthen(p: &Project, id: &str, d: f64) -> Result<Vec<DocOp>, String> {
    let mut held = Held::read(p);
    let (key, rows, i) = find_row(p, id)?;
    let line = Line::read(p, key.clone(), &BTreeSet::new(), &held).ok_or_else(lost)?;
    let gap = line.items[i].gap.as_ref().ok_or_else(lost)?;
    let airs: Vec<String> = (rows.items[i].airs.iter())
        .map(|b| format!("{}.t", b.id()))
        .collect();
    let mut w = Writer::new(p, &key, rows, &mut held);
    w.set(Some(i), &gap.iter().map(|x| x + d).collect())?;
    let mut r = w.done(&key)?;
    held.write(&mut r)?;
    for m in &mut r.motions {
        if let Some(v) = airs.first().and_then(|a| m.values.get_mut(a)) {
            v.iter_mut().flatten().for_each(|x| *x = clean(*x + d));
        }
    }
    doc_ops::diff(p, &r)
}

/// 要素 id の後ろの間隔が、状態で違うか
pub(crate) fn differs(p: &Project, id: &str) -> bool {
    let gap = find_row(p, id).ok().and_then(|(key, _, i)| {
        let l = Line::read(p, key, &BTreeSet::new(), &Held::read(p))?;
        l.items.into_iter().nth(i)?.gap
    });
    gap.is_some_and(|g| g.iter().any(|x| clean(*x) != clean(g[0])))
}

/// 動き m の表に、空気 air の厚さがあるか
fn has_motion(m: &lensbench_project::motions::Motion, air: &str) -> bool {
    let key = format!("{air}.t");
    m.values.contains_key(&key) || m.add.contains_key(&key)
}

/// 間隔の値（[`Vals`]）の中の、状態 state（None は基本）の番号
fn state_row(p: &Project, state: Option<&str>) -> usize {
    state
        .and_then(|n| p.states.iter().position(|s| s.name == n))
        .map_or(0, |i| i + 1)
}

fn lost() -> String {
    tr("The spacings around the element cannot be kept").to_string()
}

/// 要素 id のある並びの鍵・行・並びの中の番号
fn find_row(p: &Project, id: &str) -> Result<(String, Rows, usize), String> {
    let found = (keys(p).into_iter()).find_map(|k| {
        let rows = rows_at(p, &k)?;
        let i = rows.items.iter().position(|it| it.block.id() == id)?;
        Some((k, rows, i))
    });
    found.ok_or_else(lost)
}

/// 状態のピックアップで決まる値（文書の状態の順に、行と今の値）。間隔を決め直すときは、文書の代わりにここを読み書きし、
/// 終わりに [`Held::write`] で文書のピックアップを合わせる
struct Held(Vec<Vec<(ValueAt, Option<f64>)>>);

/// 空気 id の厚さの行
fn air_at(id: &str) -> ValueAt {
    ValueAt::Item(ItemAt {
        block: id.into(),
        item: "t".into(),
    })
}

/// 物体距離の行
fn object_at() -> ValueAt {
    ValueAt::System(SystemAt {
        system: "object_distance".into(),
    })
}

impl Held {
    fn read(p: &Project) -> Held {
        let one = |s: &State| {
            // 組めない状態（ピックアップの輪など）は値が無いので、合わせずにそのまま残す
            let q = (!s.picks.is_empty()).then(|| p.with_state(&s.name).ok());
            let Some(q) = q.flatten() else {
                return Vec::new();
            };
            let read = |to: &ValueAt| Some((to.clone(), value_of(&q, to).ok()??.as_f64()));
            s.picks.iter().filter_map(|k| read(&k.to)).collect()
        };
        Held(p.states.iter().map(one).collect())
    }

    /// 状態 s の行 to の値（ピックアップで決まらなければ None、無限遠の物体距離は Some(None)）
    fn get(&self, s: usize, to: &ValueAt) -> Option<Option<f64>> {
        Some(self.0[s].iter().find(|x| x.0 == *to)?.1)
    }

    /// 状態 s の行 to を x にする。ピックアップで決まらなければ何もせず false
    fn set(&mut self, s: usize, to: &ValueAt, x: f64) -> bool {
        let mut any = false;
        for v in self.0[s].iter_mut().filter(|v| v.0 == *to) {
            v.1 = Some(x);
            any = true;
        }
        any
    }

    /// 文書 r のピックアップの値が、持っている値になるようにする: ずれた分をオフセットに足す（元の行と倍率は残る）。
    /// 元の行と一緒に外れたピックアップは、状態の値にする。間隔でない行も、元の間隔が変わった分を戻す
    fn write(&self, r: &mut Project) -> Result<(), String> {
        let all: usize = self.0.iter().map(Vec::len).sum();
        // ピックアップがピックアップを読んでいれば、元のほうから順に合う
        for _ in 0..=all {
            let mut same = true;
            for (s, rows) in self.0.iter().enumerate().filter(|x| !x.1.is_empty()) {
                let name = r.states[s].name.clone();
                let shown = r.with_state(&name).map_err(|e| e.to_string())?;
                for (to, want) in rows {
                    // 要素と一緒に外れた行は無い
                    let now = value_of(&shown, to).ok().flatten();
                    let Some((now, want)) = now.and_then(|v| v.as_f64()).zip(*want) else {
                        continue;
                    };
                    if (now - want).abs() <= 1e-9 * want.abs().max(1.0) {
                        continue;
                    }
                    same = false;
                    let st = &mut r.states[s];
                    match (st.picks.iter_mut().rfind(|k| k.to == *to), to) {
                        (Some(k), _) => k.offset = clean(k.offset + want - now),
                        (None, ValueAt::Item(i)) if !i.item.contains('/') => {
                            let m = st.set.entry(i.block.clone()).or_default();
                            m.insert(i.item.clone(), want.into());
                        }
                        (None, ValueAt::System(x)) if !x.system.contains('/') => {
                            st.system.insert(x.system.clone(), want.into());
                        }
                        // 並びの中の値は、外れたピックアップの代わりを書けない
                        _ => return Err(tr("This value cannot be changed here").into()),
                    }
                }
            }
            if same {
                return Ok(());
            }
        }
        Err(tr("The spacings around the element cannot be kept").into())
    }
}

/// 組合せの並びの鍵（[`crate::row_list::home`]）の全部。最上位から、BS の口の先へ
fn keys(p: &Project) -> Vec<String> {
    fn walk(bs: &[Block], out: &mut Vec<String>) {
        for b in bs {
            match b {
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Splitter { id, spec, .. } => {
                    let ports = [
                        ("b", &spec.ports.b),
                        ("c", &spec.ports.c),
                        ("d", &spec.ports.d),
                    ];
                    for (k, l) in ports.into_iter().filter(|x| !x.1.is_empty()) {
                        out.push(format!("{id}/{k}"));
                        walk(l, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = vec![String::new()];
    walk(&p.blocks, &mut out);
    out
}

/// 動かす前の並び 1 つ
struct Line {
    key: String,
    /// 並びの頭の間隔（無限遠の物体の前なら None）
    front: Option<Vals>,
    items: Vec<Was>,
}

/// 動かす前の行
struct Was {
    id: String,
    moved: bool,
    /// 後ろの間隔（往路を戻る鏡・合流・分岐した BS には無い）
    gap: Option<Vals>,
    /// 外したときに間隔に足す、面の並びの最後の面の厚み
    tail: f64,
}

/// 並びの頭の間隔を持つ所
#[derive(PartialEq)]
enum Front {
    /// 前の絞りの後・口の先の頭の空気
    Air,
    /// 有限の物体までの距離（どれかの状態で有限）
    Object,
    None,
}

fn front(p: &Project, key: &str, held: &Held) -> Front {
    if !key.is_empty() || lensbench_project::rows::lead_stop(p) {
        return Front::Air;
    }
    match objects(p, held).iter().any(Option::is_some) {
        true => Front::Object,
        false => Front::None,
    }
}

/// 後ろに間隔を持つ要素
fn has_gap(b: &Block) -> bool {
    !(matches!(b, Block::Mirror { back: true, .. } | Block::Join { .. })
        || crate::doc_edit::nested(b))
}

/// 状態 s のブロック id の厚さ（状態の値が無い・数でないなら None）
fn own_t(s: &State, id: &str) -> Option<f64> {
    let m = s.set.get(id).filter(|_| !id.is_empty())?;
    m.get("t").and_then(Value::as_f64)
}

/// 空気の並び airs の厚さの和
fn sum(p: &Project, airs: &[Block], held: &Held) -> Vals {
    let one = |s: Option<(usize, &State)>| {
        let own = |id: &str| {
            let (i, s) = s?;
            held.get(i, &air_at(id)).flatten().or_else(|| own_t(s, id))
        };
        let t = |b: &Block| match b {
            Block::Air { id, t, .. } => own(id).unwrap_or(*t),
            _ => 0.0,
        };
        airs.iter().map(t).sum::<f64>()
    };
    (std::iter::once(one(None)))
        .chain(p.states.iter().enumerate().map(|s| one(Some(s))))
        .collect()
}

/// 物体距離（無限遠は None）: 基本と、状態ごと
fn objects(p: &Project, held: &Held) -> Vec<Option<f64>> {
    let of = |(i, s): (usize, &State)| match s.system.get("object_distance") {
        _ if held.get(i, &object_at()).is_some() => held.get(i, &object_at()).flatten(),
        Some(v) => v.as_f64(),
        None => p.object_distance,
    };
    (std::iter::once(p.object_distance))
        .chain(p.states.iter().enumerate().map(of))
        .collect()
}

/// 面の並びの最後の面の厚み（面の上書きがあればそれ。後ろの座標ブレークの分も）。後ろの空気と続く間隔なので、要素を
/// 外したら間隔に残す
fn tail(b: &Block) -> f64 {
    let Block::Surfaces {
        surfaces, faces, ..
    } = b
    else {
        return 0.0;
    };
    let (mut face, mut cb, mut t) = (0, 0, 0.0);
    for s in surfaces {
        let brk = s.coordinate_break.is_some();
        let n = if brk { &mut cb } else { &mut face };
        let edit = (faces.surface_edits.iter().rev())
            .filter(|e| e.surface == *n && e.coordbrk == brk)
            .find_map(|e| e.set.get("t"));
        let own = edit.map_or(s.t, |v| v.as_f64().unwrap_or(s.t));
        *n += 1;
        t = if brk { t + own } else { own };
    }
    t
}

impl Line {
    fn read(p: &Project, key: String, moved: &BTreeSet<String>, held: &Held) -> Option<Line> {
        let rows = rows_at(p, &key)?;
        let front = match front(p, &key, held) {
            Front::Air => Some(sum(p, lead_airs(&rows), held)),
            Front::Object => {
                let d = objects(p, held);
                Some(d.into_iter().map(|x| x.unwrap_or(0.0)).collect())
            }
            Front::None => None,
        };
        let items = (rows.items.iter())
            .map(|it| Was {
                id: it.block.id().to_string(),
                moved: moved.contains(it.block.id()),
                gap: has_gap(&it.block).then(|| sum(p, &it.airs, held)),
                tail: tail(&it.block),
            })
            .collect();
        Some(Line { key, front, items })
    }

    /// 続いて動く行 run の、前と後ろの間隔のうち前の割合（基本と状態ごと。前か後ろに間隔が無い・負なら半分）
    fn share(&self, run: (usize, usize)) -> Option<Vals> {
        let before = match run.0.checked_sub(1) {
            Some(i) => self.items[i].gap.as_ref(),
            None => self.front.as_ref(),
        };
        let r = |(a, b): (&f64, &f64)| Some(a / (a + b)).filter(|r| (0.0..=1.0).contains(r));
        let pairs = before?.iter().zip(self.items[run.1].gap.as_ref()?);
        Some(pairs.map(|x| r(x).unwrap_or(0.5)).collect())
    }
}

/// 並びの頭の空気（前の絞りは除く）
fn lead_airs(rows: &Rows) -> &[Block] {
    let at = (rows.lead.iter()).position(|b| matches!(b, Block::Air { .. }));
    at.map_or(&[], |i| &rows.lead[i..])
}

/// 動かした行の続き（前から続いて並んでいた物は 1 つ）
struct Unit {
    /// 動かした後の並びでの、最後の行の番号
    end: usize,
    /// 元の所での前の間隔の割合（[`Line::share`]）
    share: Option<Vals>,
    /// 元の所での後ろの間隔（無い要素は None）
    gap: Option<Vals>,
}

/// 動かした後の行 items（並びの from 番目から）を、前から続いて並んでいた物ごとにまとめる
fn units(items: &[Item], from: usize, was: &[Line]) -> Vec<Unit> {
    let find = |id: &str| {
        (was.iter().enumerate())
            .find_map(|(l, x)| Some((l, x.items.iter().position(|y| y.id == id)?)))
    };
    let at: Vec<Option<(usize, usize)>> = items.iter().map(|it| find(it.block.id())).collect();
    let mut out = Vec::new();
    let mut lo = 0;
    for i in 0..at.len() {
        let next = at.get(i + 1).copied().flatten();
        if next.is_some() && next == at[i].map(|(l, k)| (l, k + 1)) {
            continue;
        }
        let ends = at[lo].zip(at[i]);
        out.push(Unit {
            end: from + i,
            share: ends.and_then(|((l, a), (_, b))| was[l].share((a, b))),
            gap: at[i].and_then(|(l, k)| was[l].items[k].gap.clone()),
        });
        lo = i + 1;
    }
    out
}

/// 間隔 g を、入れた行の前・間・後ろに分ける（最後の行の後ろに間隔が無ければ、後ろの分は無い）
fn split(g: &Vals, us: &[Unit]) -> Vec<Vals> {
    let open = us.last().is_some_and(|u| u.gap.is_some());
    let parts = us.len() + usize::from(open);
    if let ([u], true) = (us, open) {
        let r = |s: usize| u.share.as_ref().map_or(0.5, |r| r[s]);
        let before: Vals = g.iter().enumerate().map(|(s, x)| x * r(s)).collect();
        let after = g.iter().zip(&before).map(|(x, a)| x - a).collect();
        return vec![before, after];
    }
    vec![g.iter().map(|x| x / parts as f64).collect(); parts]
}

/// 有限の物体と最初の行の間に入れる: 要素の後ろの間隔のまま、物体の側を縮める（足りなければ距離の半分まで）。
/// 物体までの距離 d が無限遠の状態では、後ろの間隔だけ
fn split_object(d: &[Option<f64>], us: &[Unit]) -> Vec<Vals> {
    let own = |u: &Unit, s: usize| u.gap.as_ref().map_or(0.0, |g| g[s]);
    let mut out = vec![vec![0.0; d.len()]; us.len() + 1];
    for (s, d) in d.iter().enumerate() {
        let all: f64 = us.iter().map(|u| own(u, s)).sum();
        let f = match d {
            Some(d) if all > d / 2.0 => d / 2.0 / all,
            _ => 1.0,
        };
        out[0][s] = d.unwrap_or(0.0) - f * all;
        for (u, v) in us.iter().zip(&mut out[1..]) {
            v[s] = f * own(u, s);
        }
    }
    out
}

/// 後ろに何も置けない要素 b の後ろに要素が来る
fn blocked(b: &Block) -> String {
    let id = b.id();
    match b {
        Block::Join { .. } => trf(
            "Nothing can follow {}, where the light joins another arm",
            &[&id],
        ),
        _ => trf("Nothing can follow {}, which sends the light back", &[&id]),
    }
}

/// 書いている並び
struct Writer<'a> {
    q: Project,
    rows: Rows,
    front: Front,
    /// 並びの頭の空気に付ける名前の元（最上位は前の絞り、口の先は BS と口）
    head: String,
    held: &'a mut Held,
}

impl<'a> Writer<'a> {
    /// 文書 q の並び key（その行 rows）を書く
    fn new(q: &Project, key: &str, rows: Rows, held: &'a mut Held) -> Self {
        Writer {
            q: q.clone(),
            rows,
            front: front(q, key, held),
            // 前の絞りは id が無いので `stop_air`
            head: match key.is_empty() {
                true => "stop".into(),
                false => key.replace('/', "_"),
            },
            held,
        }
    }

    /// 書いた並び key を入れた文書
    fn done(&self, key: &str) -> Result<Project, String> {
        with_rows(&self.q, key, &self.rows)
            .ok_or_else(|| tr("This value cannot be changed here").to_string())
    }

    /// 行 at の後ろ（None は並びの頭）の間隔を v にする。今と同じなら何もしない
    fn set(&mut self, at: Option<usize>, v: &Vals) -> Result<(), String> {
        let v: Vals = v.iter().map(|x| clean(*x)).collect();
        if at.is_none() && self.front != Front::Air {
            let now = objects(&self.q, self.held);
            if now
                .iter()
                .zip(&v)
                .any(|(d, x)| d.is_some_and(|d| clean(d) != *x))
            {
                self.set_object(&v);
            }
            return Ok(());
        }
        let now = match at {
            Some(i) => sum(&self.q, &self.rows.items[i].airs, self.held),
            None => sum(&self.q, lead_airs(&self.rows), self.held),
        };
        if now.iter().zip(&v).all(|(a, b)| clean(*a) == *b) {
            return Ok(());
        }
        let owner = match at {
            Some(i) => self.rows.items[i].block.id().to_string(),
            None => self.head.clone(),
        };
        let lead = self.rows.lead.len() - lead_airs(&self.rows).len();
        let airs = match at {
            Some(i) => &mut self.rows.items[i].airs,
            None => &mut self.rows.lead,
        };
        let first = if at.is_some() { 0 } else { lead };
        if airs.len() == first {
            airs.push(crate::elem::Air::new(0.0).block());
        }
        // 空気が 2 つ以上続くなら、最初の空気で合わせる
        let rest = sum(&self.q, &airs[first + 1..], self.held);
        let v: Vals = v.iter().zip(&rest).map(|(a, b)| clean(a - b)).collect();
        let Block::Air { id, t, .. } = &mut airs[first] else {
            return Err(tr("This value cannot be changed here").into());
        };
        *t = v[0];
        let need = v[1..].iter().any(|x| *x != v[0]);
        if id.is_empty() && need {
            // 状態の値を持てるよう、画面と同じ名前を付ける
            *id = new_air_name(&self.q, &owner)?;
        }
        for (n, (s, x)) in self.q.states.iter_mut().zip(&v[1..]).enumerate() {
            if self.held.set(n, &air_at(id), *x) {
                continue;
            }
            // 数でない値は、その状態で決めたとおりに残す
            let own = s.set.get(id.as_str()).and_then(|m| m.get("t"));
            if own.map_or(*x != v[0], Value::is_number) {
                let m = s.set.entry(id.clone()).or_default();
                m.insert("t".into(), Value::from(*x));
            }
        }
        Ok(())
    }

    /// 行 i の後ろの空気の名前（無ければ付ける）
    fn name_air(&mut self, i: usize) -> Result<String, String> {
        let it = &mut self.rows.items[i];
        let owner = it.block.id().to_string();
        if it.airs.is_empty() {
            it.airs.push(crate::elem::Air::new(0.0).block());
        }
        let Block::Air { id, .. } = &mut it.airs[0] else {
            return Err(tr("This value cannot be changed here").into());
        };
        if id.is_empty() {
            *id = new_air_name(&self.q, &owner)?;
        }
        Ok(id.clone())
    }

    /// 有限の物体までの距離を v にする
    fn set_object(&mut self, v: &Vals) {
        if let Some(d) = &mut self.q.object_distance {
            *d = v[0];
        }
        let base = self.q.object_distance;
        for (n, (s, x)) in self.q.states.iter_mut().zip(&v[1..]).enumerate() {
            // 無限遠の状態はそのまま
            match self.held.get(n, &object_at()) {
                Some(None) => continue,
                Some(_) => {
                    self.held.set(n, &object_at(), *x);
                    continue;
                }
                None => {}
            }
            let own = s.system.get("object_distance");
            let write = match own {
                Some(o) => o.is_number(),
                None => base.is_some_and(|b| b != *x),
            };
            if write {
                s.system.insert("object_distance".into(), Value::from(*x));
            }
        }
    }
}

/// 要素 owner の後ろの空気に付ける、文書 q に無い名前
fn new_air_name(q: &Project, owner: &str) -> Result<String, String> {
    if owner.is_empty() {
        return Err(tr("This value cannot be changed here").into());
    }
    let j = serde_json::to_value(q).map_err(|e| e.to_string())?;
    Ok(lensbench_project::air_name(
        &lensbench_project::refs::ids(&j),
        owner,
    ))
}

/// 動かした後の並び（文書 q の行 rows、動かす前は old）の間隔を決め直した文書
fn place(
    q: &Project,
    old: &Line,
    rows: Rows,
    was: &[Line],
    moved: &BTreeSet<String>,
    held: &mut Held,
) -> Result<Project, String> {
    // 外した所: 前の間隔に後ろの間隔を足す。gaps[0] は並びの頭、gaps[k + 1] は残った k 番目の行の後ろ
    let mut gaps = vec![old.front.clone()];
    // 先頭に間隔の無い並びで、先頭へ動く行が持って行く前の間隔と、先頭から動く行が持って行く後ろの間隔（続きの最後の行の id で）
    // 間隔 0 の頭と有限の物体の前も同じ。割合で分けると、入れた要素が隣に触れる
    let stays_here = |x: &Was| !x.moved || rows.items.iter().any(|it| it.block.id() == x.id);
    let heads: Vec<&str> = (rows.items.iter().map(|it| it.block.id()))
        .take_while(|id| moved.contains(*id))
        .collect();
    let whole = match front(q, &old.key, held) {
        Front::Air => (old.front.as_ref()).is_some_and(|v| v.iter().all(|x| *x == 0.0)),
        // 物体距離はそのまま。ほかの並びから先頭へ入れるときは、その分を物体の側から引く
        Front::Object => (heads.iter()).all(|id| old.items.iter().any(|x| x.id == *id)),
        Front::None => false,
    };
    let stay = whole && old.items.iter().all(stays_here);
    if stay {
        gaps[0] = None;
    }
    let open = stay || old.front.is_none() && front(q, &old.key, held) == Front::None;
    let mut to_head: Vec<(String, Vals)> = Vec::new();
    let mut from_head: Option<(String, Vals)> = None;
    for (i, it) in old.items.iter().enumerate() {
        if !it.moved {
            gaps.push(it.gap.clone());
            continue;
        }
        // 続いて動く行の中の間隔は、行と一緒に動く
        let gone = crate::doc_edit::find_block(&q.blocks, &it.id).is_none();
        let end = old.items.get(i + 1).is_none_or(|x| !x.moved);
        let stays = open && end && !gone;
        let (Some(g), Some(b)) = (gaps.last_mut().and_then(Option::as_mut), &it.gap) else {
            if let (true, 1, Some(b)) = (stays, gaps.len(), &it.gap) {
                from_head = Some((it.id.clone(), b.clone()));
            }
            continue;
        };
        if stays && heads.contains(&it.id.as_str()) {
            to_head.push((it.id.clone(), std::mem::replace(g, b.clone())));
            continue;
        }
        if gone || end {
            let tail = if gone { it.tail } else { 0.0 };
            g.iter_mut().zip(b).for_each(|(x, y)| *x += y + tail);
        }
    }
    let here: Vec<bool> = (rows.items.iter())
        .map(|it| moved.contains(it.block.id()))
        .collect();
    if here.iter().filter(|m| !**m).count() + 1 != gaps.len() {
        return Err(tr("The spacings around the element cannot be kept").into());
    }
    let mut w = Writer::new(q, &old.key, rows, held);
    // 要素が 1 つも残らない並びの頭は、元の間隔のまま（最初の要素を置く所が遠くならない）
    if here.is_empty() {
        gaps[0].clone_from(&old.front);
    }
    // 入れた所: 残った行（頭は None）と次の残った行の間ごとに分ける
    let mut from = 0usize;
    for (k, g) in gaps.iter().enumerate() {
        let at = from.checked_sub(1);
        let to = (from..here.len()).find(|&i| !here[i]).unwrap_or(here.len());
        let us = units(&w.rows.items[from..to], from, was);
        from = to + 1;
        // 往路を戻る鏡・合流を、ほかの要素の前へは動かせない
        if let Some(u) = us
            .iter()
            .find(|u| u.gap.is_none() && u.end + 1 < here.len())
        {
            return Err(blocked(&w.rows.items[u.end].block));
        }
        let Some(g) = g else {
            for u in us.iter().filter(|_| at.is_none()) {
                let id = w.rows.items[u.end].block.id();
                if let Some((_, v)) = to_head.iter().find(|x| x.0 == id) {
                    w.set(Some(u.end), v)?;
                }
            }
            // 往路を戻る鏡・合流の後ろには何も来ない（光は並びの先へ進まない）。無限遠の物体の前に入れた要素は、後ろの間隔のまま
            match at.filter(|_| !us.is_empty()) {
                Some(i) => return Err(blocked(&w.rows.items[i].block)),
                None => continue,
            }
        };
        let head = (from_head.as_ref())
            .filter(|h| us.iter().any(|u| w.rows.items[u.end].block.id() == h.0))
            .map(|h| &h.1);
        let parts = match us.is_empty() {
            true => vec![g.clone()],
            false if head.is_some() => {
                let h = head.unwrap_or(g);
                let all: Vals = g.iter().zip(h).map(|(a, b)| a + b).collect();
                match us.len() {
                    1 => vec![h.clone(), g.clone()],
                    _ => split(&all, &us),
                }
            }
            false if k == 0 && w.front == Front::Object => {
                // 外した分を足した後の距離を分ける
                let far = objects(q, w.held).into_iter().zip(g);
                split_object(&far.map(|(d, x)| d.map(|_| *x)).collect::<Vec<_>>(), &us)
            }
            false => split(g, &us),
        };
        w.set(at, &parts[0])?;
        for (u, v) in us.iter().zip(&parts[1..]) {
            w.set(Some(u.end), v)?;
        }
    }
    w.done(&old.key)
}
