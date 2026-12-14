//! レンズデータの表から自由に面を足す（11/16 masa 決定）: 要素の外の空気に面を足すと平面 1 枚の面の並びを置き、
//! 面の並びの面に硝材を入れると自作の玉に分け、自作の玉の中の硝材を外すと面の並び・2 つの玉に分け直す。
//! 系（光線の通り方）は変えず、要素の分け方だけを変える

#[cfg(feature = "combination")]
use crate::sys_parts::SysParts;
use std::ops::Range;

use lensbench_project::edit_ops::{BlockRef, Ref, SurfaceOp};

#[cfg(feature = "combination")]
use crate::combo::air::first_mut;
#[cfg(feature = "combination")]
use crate::combo::Combo;
use crate::combo::{ElemKind, Pick, SurfKind, SurfRow};
#[cfg(feature = "combination")]
use crate::combo_tree::Gap;
use crate::i18n::tr;
use lensbench_project::{Block, Project};
use serde_json::Value;

/// 分けた後の 1 つ: 種類と面の行の範囲（後の空気は範囲の最後の行の厚さ）
type Part = (ElemKind, Range<usize>);

#[cfg(feature = "combination")]
impl Combo {
    /// 経路の at 番目に、平面 1 枚の面の並びを足す（後の空気は 0。前の要素の後の空気はそのまま）。足した番号
    pub fn insert_plane(&mut self, at: usize) -> usize {
        self.insert_chain_with(at, Pick::new(ElemKind::Surfaces), 0.0, false)
    }

    /// 経路の k 番目の 1 面の面の並びを外す。間隔（面の厚さと後の空気）は前の要素の後の空気（先頭なら前の絞りから
    /// の間隔）に足すので、後の要素の位置は変わらない
    pub fn remove_plane(&mut self, k: usize) -> Result<(), String> {
        let ploc = self.chain().get(k).ok_or_else(outside)?.loc.clone();
        let p = self.el(k).ok_or_else(outside)?;
        if p.locked {
            return Err(tr("A locked element cannot be changed").into());
        }
        let gap = p.surf_rows().iter().map(|r| r.t).sum::<f64>() + self.air_sum_in(&ploc, None);
        let id = self.ids().get(k).cloned().unwrap_or_default();
        let referred = self
            .all()
            .iter()
            .filter_map(|l| self.get(l))
            .flat_map(|q| q.ops().iter())
            .any(|o| refers_to(o, &id))
            || self.sys.glrs.as_ref().is_some_and(
                |g| matches!(g, lensbench_project::SurfAt::Block(f) if f.block == id.as_str()),
            );
        if referred || !p.ops().is_empty() {
            return Err(tr("This surface has a stop, solve or pickup; remove them first").into());
        }
        // OFF にできる面の並びは、外すと状態ごとの並びが変わるので外さない
        if !p.on() || self.has_state_on(&ploc) || self.has_state_faces(&ploc) {
            return Err(tr(
                "This surface list is turned off in some states, so it cannot be removed",
            )
            .into());
        }
        let rows_t = p.surf_rows().iter().map(|r| r.t).sum::<f64>();
        let plane = p.clone();
        let before = k
            .checked_sub(1)
            .map(|b| self.chain().get(b).and_then(|x| x.after.clone()));
        match before {
            // 前の要素の後の空気: 状態ごとの後の空気にも、その状態での面の並びの間隔を足す
            Some(Some(Gap::Air(l))) => {
                let names: Vec<String> = self
                    .state_names()
                    .map(str::to_string)
                    .filter(|n| {
                        self.state_air(&l, n).is_some()
                            || (0..plane.after.len()).any(|j| self.state_air_k(&ploc, j, n).is_some())
                    })
                    .collect();
                let vals: Vec<(String, f64)> = names
                    .into_iter()
                    .map(|n| {
                        let v = self.air_at(&l, Some(&n)) + rows_t + self.air_sum_in(&ploc, Some(&n));
                        (n, v)
                    })
                    .collect();
                for (n, v) in vals {
                    self.set_state_air(&l, &n, Some(v));
                }
                let q = self.get_mut(&l).ok_or_else(outside)?;
                first_mut(&mut q.after).t += gap;
            }
            // 状態ごとの値を持てない間隔（前の絞りから・BS の口の最初・最初の空気）
            _ if self.state_names().any(|n| {
                (0..plane.after.len()).any(|j| self.state_air_k(&ploc, j, n).is_some())
            }) =>
            {
                return Err(tr(
                    "This surface list has spacings for states, and the spacing before it cannot hold them, so it cannot be removed",
                )
                .into())
            }
            Some(Some(Gap::Lead(l, port))) => {
                let b = self
                    .get_mut(&l)
                    .and_then(|q| q.ports.get_mut(port))
                    .ok_or_else(outside)?;
                first_mut(&mut b.lead).t += gap;
            }
            Some(Some(Gap::Stop)) => *self.stop_gap_mut() += gap,
            Some(None) => return Err(outside()),
            None if self.lead_stop() => *self.stop_gap_mut() += gap,
            None => self.front_air.get_or_insert_with(Default::default).t += gap,
        }
        self.remove_chain(k);
        Ok(())
    }

    /// 経路の k 番目の面の並びの面 rel（座標ブレークを除く）の後を硝材 glass にして、その面と次の面を自作の玉に
    /// 分ける。次の面が無ければ平面の出口を足す（後の空気がガラスになり、後の要素の位置は変わらない）
    pub fn glass_into_surfaces(&mut self, k: usize, rel: usize, glass: &str) -> Result<(), String> {
        let (rows, parts) = into_surfaces(self.el(k).ok_or_else(outside)?, rel, glass)?;
        self.reshape(k, rows, parts)
    }

    /// 経路の k 番目の自作の玉の面 rel の後の硝材を外して（空気に）、玉をその前後に分ける。ガラスの無い部分は
    /// 面の並びになる。最後の面の後は要素の後の空気なので、ここでは扱わない
    pub fn glass_out_of_lens(&mut self, k: usize, rel: usize) -> Result<(), String> {
        let (rows, parts) = out_of_lens(self.el(k).ok_or_else(outside)?, rel)?;
        self.reshape(k, rows, parts)
    }

    /// 経路の k 番目の要素を、面の行 rows（厚さは次の面までの間隔）を parts に分けた要素に置き換える。最初の部分が id・ロックなどを引き継ぎ、
    /// この要素の面の上書き・操作は分けた先の面へ移す。ほかの要素から面を指されている・置き方や状態を持つ要素は分けない
    fn reshape(&mut self, k: usize, rows: Vec<SurfRow>, parts: Vec<Part>) -> Result<(), String> {
        let ids = self.ids();
        let id = ids.get(k).cloned().unwrap_or_default();
        let ploc = self.chain().get(k).ok_or_else(outside)?.loc.clone();
        let p = self.el(k).ok_or_else(outside)?.clone();
        let moved = p.decenter() != [0.0; 2]
            || p.tilt() != [0.0; 3]
            || self.has_state_on(&ploc)
            || self.has_state_air(&ploc)
            || p.after.len() > 1
            || self.has_state_place_values(&ploc)
            || self.has_state_faces(&ploc)
            || !self.group_path(&ploc).is_empty()
            || !p.on()
            || p.mirror().back;
        if p.locked {
            return Err(tr("A locked element cannot be changed").into());
        }
        let referred = self
            .all()
            .iter()
            .filter_map(|l| self.get(l))
            .flat_map(|q| q.ops().iter())
            .any(|o| refers_to(o, &id))
            || self
                .sys
                .glrs
                .as_ref()
                .is_some_and(|g| matches!(g, lensbench_project::SurfAt::Block(f) if f.block == id.as_str()))
            || solve_refers(&self.sys.fields, &id)
            // 機構部品は要素の id と面の番号で置くので、面が別の要素へ移るとずれる
            || self
                .sys
                .mechanics
                .iter()
                .any(|m| crate::combo::MechExt::at(m) == id || m.holds.contains(&id));
        if moved || referred {
            return Err(tr(
                "This element has a placement, states or references from other elements, so it cannot be split into lenses and surface lists",
            )
            .into());
        }
        let out = split(&p, rows, parts)?;
        let s = self.chain().get(k).cloned().ok_or_else(outside)?;
        let (&i, pre) = s.loc.split_last().ok_or_else(outside)?;
        let l = self.list_at_mut(pre).ok_or_else(outside)?;
        l.remove(i);
        for p in out.into_iter().rev() {
            l.insert(i, p);
        }
        Ok(())
    }
}

/// 面の並び p の面 rel の後を硝材 glass にした面の行と分け方（[`Combo::glass_into_surfaces`]）
fn into_surfaces(p: &Pick, rel: usize, glass: &str) -> Result<(Vec<SurfRow>, Vec<Part>), String> {
    // 行の厚さ = 次の面までの間隔（最後の面は要素の後の空気まで含める）
    let mut rows = p.surf_rows();
    let n = rows.len();
    rows[n - 1].t += p.after.first().map_or(0.0, |a| a.t);
    let i = nth_face(&rows, rel).ok_or_else(outside)?;
    let std = |r: &SurfRow| r.kind == SurfKind::Standard;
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

/// 自作の玉 p の面 rel の後の硝材を外した面の行と分け方（[`Combo::glass_out_of_lens`]）
fn out_of_lens(p: &Pick, rel: usize) -> Result<(Vec<SurfRow>, Vec<Part>), String> {
    if p.reversed() {
        return Err(tr("Unreverse the lens first to change its glass to air").into());
    }
    let mut rows = p.lens_rows();
    let n = rows.len();
    if rel + 1 >= n {
        return Err(outside());
    }
    // 玉の最後の面の厚さは使わないので、要素の後の空気にする
    rows[n - 1].t = p.after.first().map_or(0.0, |a| a.t);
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

/// 要素 p（後の空気も）を、面の行 rows（厚さは次の面までの間隔）を parts に分けた要素にする。最初の部分が id・
/// ロックなどを引き継ぎ、p の面の上書き・操作は分けた先の面へ移す
fn split(p: &Pick, rows: Vec<SurfRow>, parts: Vec<Part>) -> Result<Vec<Pick>, String> {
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
    let mut out: Vec<Pick> = parts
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
                Pick::new(part.0)
            };
            q.kind = part.0;
            // 中身は分けた行（玉のブロック・面の並びは下で行から作り直す）
            q.set_block(Pick::new(part.0).block);
            // 行は光の進む順なので、反転は持たない（中身を作り直したので反転も消えている）
            let mut rs = rows[part.1.clone()].to_vec();
            // 最後の面の後の間隔は要素の後の空気
            q.set_air(rs.last().map_or(0.0, |r| r.t));
            if let Some(r) = rs.last_mut() {
                r.t = 0.0;
            }
            if part.0 == ElemKind::Surfaces {
                for r in &mut rs {
                    r.glass.clear();
                }
            }
            if let Some(r) = rs.last_mut() {
                r.glass.clear();
            }
            // 1 面の玉は書けないので面の並びに（ガラスの無い 2 面も）
            if q.kind == ElemKind::Lens && rs.len() < 2 {
                q.kind = ElemKind::Surfaces;
                q.set_block(Pick::new(ElemKind::Surfaces).block);
            }
            // 玉は行を玉のブロックの面に、面の並びは面に
            if q.kind == ElemKind::Lens {
                q.set_lens_rows(&rs);
            } else {
                q.set_surf_rows(&rs);
            }
            if pi > 0 {
                if let Some(a) = q.after.first_mut() {
                    a.id.clear();
                }
            }
            q.edits_for.clear();
            q
        })
        .collect();
    // 面の上書き・操作を分けた先へ（ほかの部分の面を指す操作は移せないので分けない）
    for e in &p.edits() {
        if e.field.starts_with(crate::combo_tree::CB_FIELD) {
            return Err(
                tr("An element with changed coordinate break values can't be split").into(),
            );
        }
        let &(pi, f) = face_of.get(e.surface).ok_or_else(outside)?;
        let mut e = e.clone();
        e.surface = f;
        out[pi].with_edits(|v| v.push(e));
    }
    // 絞りの面も分けた先の面へ
    if let Some(i) = p.stop() {
        let &(pi, f) = face_of.get(i).ok_or_else(outside)?;
        out[pi].set_stop(Some(f));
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
            Some(pi) if ok => out[pi].ops_mut().ok_or_else(outside)?.push(o),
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
    tr("Surface outside the combination elements").into()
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

/// 文書 p の面の並び・自作の玉 id の面 rel（座標ブレークを除く）の後を硝材 glass にした（空なら空気にした）、要素を
/// 分け直した文書（規則は [`Combo::glass_into_surfaces`]・[`Combo::glass_out_of_lens`] と同じ。分けた後の部分の
/// id は組合せと同じ決め方）。locked はロックした要素。分けられなければ理由の誤り、要素が無ければ None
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
    let mut pk = Pick::of_block(&serde_json::to_value(&b).ok()?).ok()?;
    pk.after = list[i + 1..i + 1 + airs]
        .iter()
        .filter_map(crate::combo::Air::of_block)
        .collect();
    let air_id = pk.after.first().map(|a| a.id.clone()).unwrap_or_default();
    // 組合せと同じく硝材で分ける（空なら玉の中を空気に）
    let shaped = if glass.is_empty() {
        out_of_lens(&pk, rel)
    } else {
        into_surfaces(&pk, rel, glass)
    };
    let (rows, parts) = match shaped {
        Ok(x) => x,
        Err(e) => return Some(Err(e)),
    };
    // 状態の値（入り切り・置き方・面の上書き・絞り、後の空気の厚さ）
    let in_state = |key: &str, k: &str| {
        !key.is_empty()
            && p.states
                .iter()
                .any(|s| s.set.get(key).is_some_and(|m| m.contains_key(k)))
    };
    let place = crate::combo::state_elem::place_keys(&pk);
    let moved = pk.decenter() != [0.0; 2]
        || pk.tilt() != [0.0; 3]
        || ["on", "surface_edits", "stop"]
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
            .any(|m| crate::combo::MechExt::at(m) == id || m.holds.iter().any(|h| h == id));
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
    let out = match split(&pk, rows, parts) {
        Ok(x) => x,
        Err(e) => return Some(Err(e)),
    };
    // 要素と後の空気を、分けた要素と後の空気に置き換える（分けた先の id は前から順に決める）
    let list = list_of_mut(&mut q.blocks, id)?;
    list.drain(i..i + 1 + airs);
    let mut at = i;
    let mut later = Vec::new();
    for (n, part) in out.iter().enumerate() {
        if n > 0 {
            later.push((at, part));
        }
        list.insert(at, part.out_block(if n == 0 { id } else { "" }));
        for a in &part.after {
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
