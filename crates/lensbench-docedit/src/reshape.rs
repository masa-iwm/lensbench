//! レンズデータの表から自由に面を足す（11/16 masa 決定）: 要素の外の空気に面を足すと平面 1 枚の面の並びを置き、
//! 面の並びの面にガラスを入れると自作の玉に、鏡（`MIRROR`）を入れると鏡に分け、鏡を空気にすると面の並びに戻し、自作の玉の中のガラスを外すと面の並び・2 つの玉に分け直す。
//! 要素の分け方だけを変え、ほかの面の値は変えない

use crate::elem::prelude::*;
use std::ops::Range;

use lensbench_project::edit_ops::{BlockRef, Ref, SurfaceOp};

use crate::elem::{Air, Block, ElemKind, SurfKind, SurfRow};
use crate::i18n::tr;
use lensbench_project::Project;
use serde_json::Value;

/// 分けた後の 1 つ: 種類と面の行の範囲（後の空気は範囲の最後の行の厚さ）
type Part = (ElemKind, Range<usize>);

/// 面の並び p（後の空気の厚さ air）の面 rel の後をガラス glass（`MIRROR` ならその面を鏡）にした面の行と分け方
fn into_surfaces(
    p: &Block,
    air: f64,
    rel: usize,
    glass: &str,
) -> Result<(Vec<SurfRow>, Vec<Part>), String> {
    // 行の厚さ = 次の面までの間隔（最後の面は要素の後の空気まで含める）
    let mut rows = p.surf_rows();
    let n = rows.len();
    rows[n - 1].t += air;
    let i = nth_face(&rows, rel).ok_or_else(outside)?;
    let std = |r: &SurfRow| r.kind == SurfKind::Standard;
    if glass.eq_ignore_ascii_case("MIRROR") {
        if !std(&rows[i]) {
            return Err(tr("Only a standard surface can be turned into a mirror").into());
        }
        let mut parts = Vec::new();
        if i > 0 {
            parts.push((ElemKind::Surfaces, 0..i));
        }
        parts.push((ElemKind::Mirror, i..i + 1));
        if i + 1 < n {
            parts.push((ElemKind::Surfaces, i + 1..n));
        }
        return Ok((rows, parts));
    }
    if !std(&rows[i]) || rows.get(i + 1).is_some_and(|r| !std(r)) {
        return Err(tr("Only a standard surface can be followed by glass").into());
    }
    if i + 1 == n {
        // 出口の平面。玉の厚さは元の後の空気で、出口の後は 0（後の要素の位置は変わらない）
        rows.push(SurfRow {
            semi: rows[i].semi,
            semi_auto: rows[i].semi_auto,
            ..SurfRow::default()
        });
    }
    rows[i].glass = glass.trim().to_string();
    let m = rows.len();
    let mut parts = Vec::new();
    if i > 0 {
        parts.push((ElemKind::Surfaces, 0..i));
    }
    parts.push((ElemKind::Lens, i..i + 2));
    if i + 2 < m {
        parts.push((ElemKind::Surfaces, i + 2..m));
    }
    Ok((rows, parts))
}

/// 面の並び p（行は rows）の面 rel の後の媒質を glass（空なら空気）にしたもの
fn set_medium(p: &Block, mut rows: Vec<SurfRow>, rel: usize, glass: &str) -> Result<Block, String> {
    if glass.eq_ignore_ascii_case("MIRROR") {
        return Err(tr("A surface list with glass can't have a mirror (split it first)").into());
    }
    let i = nth_face(&rows, rel).ok_or_else(outside)?;
    if !glass.is_empty() && rows[i].kind != SurfKind::Standard {
        return Err(tr("Only a standard surface can be followed by glass").into());
    }
    if !glass.is_empty() && nth_face(&rows, rel + 1).is_none() {
        return Err(tr(
            "The last surface of a surface list is followed by air (add a surface after it first)",
        )
        .into());
    }
    rows[i].glass = glass.trim().to_string();
    let mut q = p.clone();
    q.set_surf_rows(&rows);
    Ok(q)
}

/// 自作の玉 p（後の空気の厚さ air）の面 rel の後のガラスを外した面の行と分け方
fn out_of_lens(p: &Block, air: f64, rel: usize) -> Result<(Vec<SurfRow>, Vec<Part>), String> {
    if p.reversed() {
        return Err(tr("Unreverse the lens first to change its glass to air").into());
    }
    let mut rows = p.lens_rows();
    let n = rows.len();
    if rel + 1 >= n {
        return Err(outside());
    }
    // 玉の最後の面の厚さは使わないので、要素の後の空気にする
    rows[n - 1].t = air;
    rows[rel].glass.clear();
    let kind = |r: &[SurfRow]| {
        if r.len() >= 2 && r[..r.len() - 1].iter().any(|x| !x.glass.is_empty()) {
            ElemKind::Lens
        } else {
            ElemKind::Surfaces
        }
    };
    let parts = match (kind(&rows[..=rel]), kind(&rows[rel + 1..])) {
        // 両方とも空気だけなら、1 つの面の並びのまま
        (ElemKind::Surfaces, ElemKind::Surfaces) => vec![(ElemKind::Surfaces, 0..n)],
        (a, b) => vec![(a, 0..rel + 1), (b, rel + 1..n)],
    };
    Ok((rows, parts))
}

/// 1 面だけの面の並び p を、同じ面の鏡（光軸に垂直）のブロックに
fn mirror_of(p: &Block) -> Result<Block, String> {
    let Block::Surfaces { surfaces, .. } = p else {
        return Err(outside());
    };
    let mut spec = surfaces.first().cloned().ok_or_else(outside)?;
    (spec.t, spec.medium) = (0.0, None);
    let v = serde_json::json!({ "type": "mirror", "surface": spec });
    crate::elem::raw::read_block(&v)
}

/// 鏡 p を、同じ面の空気中の面の並びのブロックに（id・絞り・面の上書き・操作は引き継ぐ）。折り曲げた鏡・往路を戻る鏡・
/// 軸外の鏡・大域の座標に置いた鏡・カタログの鏡は断る（光軸の向きや面の形が鏡のブロックで決まっているため）
fn plane_of(p: &Block) -> Result<Block, String> {
    let Block::Mirror {
        id,
        fold: [0.0, 0.0],
        off_axis: [0.0, 0.0],
        surface,
        source: None,
        back: false,
        at: None,
        place,
        faces,
    } = p
    else {
        return Err(not_plain());
    };
    let mut spec = (**surface).clone();
    spec.action = None;
    Ok(Block::Surfaces {
        id: id.clone(),
        surfaces: vec![spec],
        place: place.clone(),
        faces: faces.clone(),
    })
}

fn not_plain() -> String {
    tr("Only a mirror on the axis without fold, return or catalog item can be turned into air. Remove the mirror instead").into()
}

/// 要素 p（後の空気の並び after）を、面の行 rows（厚さは次の面までの間隔）を parts に分けた要素と後の空気に
/// する。最初の部分が id と後の空気（id・媒質）を引き継ぎ、p の面の上書き・操作は分けた先の面へ移す
fn split(
    p: &Block,
    after: &[Air],
    rows: Vec<SurfRow>,
    parts: Vec<Part>,
) -> Result<Vec<(Block, Vec<Air>)>, String> {
    // 元の面（座標ブレークを除く番号）→ (部分, 部分の中の面)
    let mut face_of = Vec::new();
    for (pi, part) in parts.iter().enumerate() {
        let mut f = 0;
        for r in part.1.clone() {
            if rows[r].kind != SurfKind::Coordbrk {
                face_of.push((pi, f));
                f += 1;
            }
        }
    }
    let mut out: Vec<(Block, Vec<Air>)> = parts
        .iter()
        .enumerate()
        .map(|(pi, part)| {
            let mut q = if pi == 0 {
                let mut q = p.clone();
                q.set_edits(&[]);
                if let Some(o) = q.ops_mut() {
                    o.clear();
                }
                q
            } else {
                Block::new(part.0)
            };
            // 種類は中身のブロックから
            let mut kind = part.0;
            // 中身は分けた行（玉のブロック・面の並びは下で行から作り直す）
            let base = match part.0 {
                ElemKind::Mirror => ElemKind::Surfaces,
                k => k,
            };
            q.set_block(Block::new(base));
            // 行は光の進む順なので、反転は持たない（中身を作り直したので反転も消えている）
            let mut rs = rows[part.1.clone()].to_vec();
            // 最後の面の後の間隔は要素の後の空気（最初の部分は元の空気の id・媒質のまま。空気が無く間隔も 0 なら
            // 作らない）
            let t = rs.last().map_or(0.0, |r| r.t);
            let mut airs = if pi == 0 { after.to_vec() } else { Vec::new() };
            if t != 0.0 || !airs.is_empty() || pi > 0 {
                if airs.is_empty() {
                    airs.push(Air::default());
                }
                airs[0].t = t;
            }
            if let Some(r) = rs.last_mut() {
                r.t = 0.0;
            }
            if base == ElemKind::Surfaces {
                for r in &mut rs {
                    r.glass.clear();
                }
            }
            if let Some(r) = rs.last_mut() {
                r.glass.clear();
            }
            // 1 面の玉は書けないので面の並びに（ガラスの無い 2 面も）
            if kind == ElemKind::Lens && rs.len() < 2 {
                kind = ElemKind::Surfaces;
                q.set_block(Block::new(ElemKind::Surfaces));
            }
            // 玉は行を玉のブロックの面に、面の並びは面に
            if kind == ElemKind::Lens {
                q.set_lens_rows(&rs);
            } else {
                q.set_surf_rows(&rs);
            }
            if kind == ElemKind::Mirror {
                let m = mirror_of(&q)?;
                q.set_block(m);
            }
            Ok((q, airs))
        })
        .collect::<Result<_, String>>()?;
    // 面の上書き・操作を分けた先へ（ほかの部分の面を指す操作は移せないので分けない）
    for e in &p.edits() {
        if e.field.starts_with(crate::face_items::CB_FIELD) {
            return Err(
                tr("An element with changed coordinate break values can't be split").into(),
            );
        }
        let &(pi, f) = face_of.get(e.surface).ok_or_else(outside)?;
        let mut e = e.clone();
        e.surface = f;
        out[pi].0.with_edits(|v| v.push(e));
    }
    // 絞りの面も分けた先の面へ
    if let Some(i) = p.stop() {
        let &(pi, f) = face_of.get(i).ok_or_else(outside)?;
        out[pi].0.set_stop(Some(f));
    }
    for o in p.ops() {
        let mut o = o.clone();
        let mut part = None;
        let mut ok = true;
        for_each_own_ref(&mut o, &mut |r| {
            if let BlockRef::Sys(Ref::Index(i)) = r {
                match face_of.get(*i) {
                    Some(&(pi, f)) if part.is_none_or(|x| x == pi) => {
                        part = Some(pi);
                        *i = f;
                    }
                    _ => ok = false,
                }
            }
        });
        match part {
            Some(pi) if ok => out[pi].0.ops_mut().ok_or_else(outside)?.push(o),
            _ => {
                return Err(tr(
                    "A solve or pickup links surfaces that would be in different elements, so the element cannot be split",
                )
                .into())
            }
        }
    }
    Ok(out)
}

fn outside() -> String {
    tr("Surface outside the elements").into()
}

/// 座標ブレークを除いて数えた rel 番目の行
fn nth_face(rows: &[SurfRow], rel: usize) -> Option<usize> {
    (0..rows.len())
        .filter(|&i| rows[i].kind != SurfKind::Coordbrk)
        .nth(rel)
}

/// 視野の条件（`fields.solve`）がブロック id の面を指しているか
fn solve_refers(f: &lensbench_project::FieldsSpec, id: &str) -> bool {
    use lensbench_project::FieldSolveSpec as S;
    let hit = |s: &lensbench_project::SurfAt| matches!(s, lensbench_project::SurfAt::Block(f) if f.block == id);
    match &f.solve {
        Some(S::Position { surface }) => hit(surface),
        Some(S::DirSum { s1, s2 } | S::DirDiff { s1, s2 }) => hit(s1) || hit(s2),
        None => false,
    }
}

/// 操作がブロック id の面を指しているか
fn refers_to(o: &SurfaceOp, id: &str) -> bool {
    let mut hit = false;
    let mut o = o.clone();
    for_each_ref(&mut o, &mut |r| {
        hit |= matches!(r, BlockRef::Block(f) if f.block == id);
    });
    hit
}

/// 操作の面（surface・dst・src・other）を全部 f に渡す
fn for_each_ref(o: &mut SurfaceOp, f: &mut dyn FnMut(&mut BlockRef)) {
    match o {
        SurfaceOp::AddMacroSolve(s) => f(&mut s.surface),
        SurfaceOp::AddSolve(s) => {
            f(&mut s.surface);
            if let Some(x) = s.other.as_mut() {
                f(x);
            }
        }
        SurfaceOp::AddPickup(s) => {
            f(&mut s.dst);
            f(&mut s.src);
        }
        SurfaceOp::RemoveSolve { surface, .. } => f(surface),
        SurfaceOp::RemoveMacroSolve { surface, .. } => f(surface),
        SurfaceOp::RemovePickup { dst, .. } => f(dst),
    }
}

/// 要素自身の面（番号で書いた面）だけを f に渡す
fn for_each_own_ref(o: &mut SurfaceOp, f: &mut dyn FnMut(&mut BlockRef)) {
    for_each_ref(o, &mut |r| {
        if matches!(r, BlockRef::Sys(Ref::Index(_))) {
            f(r);
        }
    });
}

/// 文書 p の面の並び・自作の玉 id の面 rel（座標ブレークを除く）の後をガラス glass にした（空なら空気にした）、要素を
/// 分け直した文書（分けた後の部分の id は
/// [`crate::fig_edit::new_id`] と同じ決め方）。locked はロックした要素。分けられなければ理由の誤り、要素が無ければ None
pub fn reshape_doc(
    p: &Project,
    id: &str,
    rel: usize,
    glass: &str,
    locked: bool,
) -> Option<Result<Project, String>> {
    let mut q = p.clone();
    let list = list_of_mut(&mut q.blocks, id)?;
    let i = list.iter().position(|b| b.id() == id)?;
    let b = list[i].clone();
    let airs = list[i + 1..]
        .iter()
        .take_while(|x| matches!(x, Block::Air { .. }))
        .count();
    let pk = crate::doc_from::block_of(&serde_json::to_value(&b).ok()?).ok()?;
    let after: Vec<Air> = list[i + 1..i + 1 + airs]
        .iter()
        .filter_map(Air::of_block)
        .collect();
    let air_id = after.first().map(|a| a.id.clone()).unwrap_or_default();
    let air_t = after.first().map_or(0.0, |a| a.t);
    // ガラスのある面の並び（要素をまとめたもの）と、面の並びのガラスを外すときは、分け直さずに面の媒質だけを変える
    let rows = pk.surf_rows();
    if !rows.is_empty() && (glass.is_empty() || rows.iter().any(|r| !r.glass.is_empty())) {
        if locked {
            return Some(Err(tr("A locked element cannot be changed").into()));
        }
        return Some(set_medium(&pk, rows, rel, glass).map(|b| {
            if let Some(list) = list_of_mut(&mut q.blocks, id) {
                list[i] = b;
            }
            q
        }));
    }
    let to_air = matches!(pk, Block::Mirror { .. });
    // 組合せと同じくガラスで分ける（空なら玉の中を空気に）
    let shaped = if to_air {
        Ok((Vec::new(), Vec::new()))
    } else if glass.is_empty() {
        out_of_lens(&pk, air_t, rel)
    } else {
        into_surfaces(&pk, air_t, rel, glass)
    };
    let (rows, parts) = match shaped {
        Ok(x) => x,
        Err(e) => return Some(Err(e)),
    };
    // 状態の値（入り切り・向き・置き方・面の上書き・絞り、後の空気の厚さ）
    let in_state = |key: &str, k: &str| {
        !key.is_empty()
            && p.states
                .iter()
                .any(|s| s.set.get(key).is_some_and(|m| m.contains_key(k)))
    };
    let place = crate::elem::state_elem::place_keys(&pk);
    let moved = pk.decenter() != [0.0; 2]
        || pk.tilt() != [0.0; 3]
        || ["on", "reversed", "surface_edits", "stop"]
            .iter()
            .chain(place)
            .any(|k| in_state(id, k))
        || in_state(&air_id, "t")
        || airs > 1
        || crate::elem_doc::group_path(&p.blocks, id).is_some_and(|g| !g.is_empty())
        || !pk.on()
        || pk.mirror().back;
    if locked {
        return Some(Err(tr("A locked element cannot be changed").into()));
    }
    let mut referred = p
        .glrs
        .as_ref()
        .is_some_and(|g| matches!(g, lensbench_project::SurfAt::Block(f) if f.block == id))
        || solve_refers(&p.fields, id)
        || p.mechanics
            .iter()
            .any(|m| crate::elem::MechExt::at(m) == id || m.holds.iter().any(|h| h == id));
    walk(&p.blocks, &mut |x| {
        let ops = x.faces().map_or(&[][..], |f| &f.surface_ops);
        referred |= ops.iter().any(|o| refers_to(o, id));
    });
    if moved || referred {
        return Some(Err(tr(
            "This element has a placement, states or references from other elements, so it cannot be split into lenses and surface lists",
        )
        .into()));
    }
    // 鏡は 1 面のままなので、ブロックの種類だけを替える
    if to_air {
        let b = match plane_of(&pk) {
            Ok(b) => b,
            Err(e) => return Some(Err(e)),
        };
        list_of_mut(&mut q.blocks, id)?[i] = b.out_block(id);
        return Some(Ok(q));
    }
    let out = match split(&pk, &after, rows, parts) {
        Ok(x) => x,
        Err(e) => return Some(Err(e)),
    };
    // 要素と後の空気を、分けた要素と後の空気に置き換える（分けた先の id は前から順に決める）
    let list = list_of_mut(&mut q.blocks, id)?;
    list.drain(i..i + 1 + airs);
    let mut at = i;
    let mut later = Vec::new();
    for (n, (part, after)) in out.iter().enumerate() {
        if n > 0 {
            later.push((at, part));
        }
        list.insert(at, part.out_block(if n == 0 { id } else { "" }));
        for a in after {
            at += 1;
            list.insert(at, a.block());
        }
        at += 1;
    }
    for (k, part) in later {
        let x = crate::fig_edit::new_id(&q, part);
        set_id(&mut list_of_mut(&mut q.blocks, id)?[k], &x);
    }
    // 状態の値を今のブロックが受けなければ断る（黙って外すと、その状態が別の系で計算される）
    if !state_values_taken(&q, id) {
        return Some(Err(tr(
            "This element has a placement, states or references from other elements, so it cannot be split into lenses and surface lists",
        )
        .into()));
    }
    Some(Ok(q))
}

/// 状態がブロック id に書いた値を、今のブロックがすべて受けるか（玉を面の並びにした後の反転は受けない）
fn state_values_taken(q: &Project, id: &str) -> bool {
    q.states.iter().all(|s| {
        s.set.get(id).is_none_or(|m| {
            let mut probe = q.clone();
            // with_state は光束の名前を先に引くので、光束は外してこの状態だけを当てる
            probe.beams.clear();
            probe.states = vec![lensbench_project::State {
                name: s.name.clone(),
                set: [(id.to_string(), m.clone())].into_iter().collect(),
                ..Default::default()
            }];
            probe.with_state(&s.name).is_ok()
        })
    })
}

/// 並び blocks の中で id のブロックのある並び（群・BS の口の先も）
fn list_of_mut<'x>(blocks: &'x mut Vec<Block>, id: &str) -> Option<&'x mut Vec<Block>> {
    if blocks.iter().any(|b| b.id() == id) {
        return Some(blocks);
    }
    blocks.iter_mut().find_map(|b| {
        let kids: Vec<&mut Vec<Block>> = match b {
            Block::Group { blocks, .. } => vec![blocks],
            Block::Splitter { spec, .. } => {
                vec![&mut spec.ports.b, &mut spec.ports.c, &mut spec.ports.d]
            }
            _ => Vec::new(),
        };
        kids.into_iter().find_map(|k| list_of_mut(k, id))
    })
}

/// 並びの全部のブロック（群・BS の口の先も）
fn walk(bs: &[Block], f: &mut dyn FnMut(&Block)) {
    for b in bs {
        f(b);
        match b {
            Block::Group { blocks, .. } => walk(blocks, f),
            Block::Splitter { spec, .. } => {
                for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    walk(l, f);
                }
            }
            _ => {}
        }
    }
}

/// ブロックの id を x に
fn set_id(b: &mut Block, x: &str) {
    if let Ok(mut v) = serde_json::to_value(&*b) {
        v["id"] = Value::from(x);
        if let Ok(nb) = serde_json::from_value(v) {
            *b = nb;
        }
    }
}
