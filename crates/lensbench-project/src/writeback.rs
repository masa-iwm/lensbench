//! 展開した系にした面の編集（serve の `edit`・GUI の面の表）を、面を足したブロックの面の上書き・操作
//! （[`FaceMods`]）としてプロジェクトに書き戻す。面は展開の面の名前（[`FaceId`]）でブロックへ戻す

use crate::edit_spec::{BlockFace, BlockRef, EditOp, Ref};
use crate::{Block, FaceId, FaceMods, NodePath, NodeStep, Project, SurfaceEdit, SurfaceOp};
use lensbench_core::{biconic::XSection, System};
use serde_json::{Map, Value};
use std::collections::HashMap;

use crate::turn_edits::{kind_of, Coefs, Terms};

/// 編集した系とその面の名前（[`crate::SurfOrigin::face`]、系の面と同じ並び）
#[derive(Clone, Copy)]
pub struct Edited<'a> {
    pub system: &'a System,
    pub faces: &'a [Option<FaceId>],
    /// 編集する前の系（プロジェクトを展開したまま。面の並びは system と同じ）。置くソルブ・ピックアップがブロックの
    /// 元（.zmx など）から出ていたかをこれで見る（編集した系では、編集で置いたものも出ている）
    pub before: &'a System,
    /// 展開した状態が、向きを基本と変えたブロックの id（[`crate::turn_edits::turned_ids`]）。上書きは基本の向きの番号と値で書く
    pub turned: &'a std::collections::BTreeSet<String>,
}

impl Edited<'_> {
    /// 展開した系の向きの、木の位置 n のブロック b の上書き e を、ブロックの基本の向きに
    fn in_base(&self, n: &NodePath, b: &Block, e: SurfaceEdit) -> Result<Vec<SurfaceEdit>, String> {
        if !self.turned.contains(crate::block_id(b)) {
            return Ok(vec![e]);
        }
        let of = |f: &&FaceId| f.node == *n && !f.cb && !f.back && f.pass == 0;
        let count = self.faces.iter().flatten().filter(of).count();
        let kinds = |i: usize, t| {
            let here = |f: &Option<FaceId>| f.as_ref().is_some_and(|f| of(&f) && f.index == i);
            let j = self.faces.iter().position(here)?;
            crate::turn_edits::kind_of(&self.system.surfaces[j], t)
        };
        crate::turn_edits::turned_edits(&[e], count, true, &kinds)
    }
}

/// 木の位置のブロック
pub(crate) fn node_mut<'p>(blocks: &'p mut [Block], path: &NodePath) -> Option<&'p mut Block> {
    let (first, rest) = path.0.split_first()?;
    let b = match *first {
        NodeStep::Block(i) => blocks.get_mut(i)?,
        NodeStep::Arm(..) => return None,
    };
    let mut cur = b;
    for st in rest {
        cur = match (cur, *st) {
            (Block::Group { blocks, .. }, NodeStep::Block(i)) => blocks.get_mut(i)?,
            (Block::Splitter { spec, .. }, NodeStep::Arm(a, i)) => match a {
                0 => spec.ports.b.get_mut(i)?,
                1 => spec.ports.c.get_mut(i)?,
                2 => spec.ports.d.get_mut(i)?,
                _ => return None,
            },
            _ => return None,
        };
    }
    Some(cur)
}

pub(crate) fn node<'p>(blocks: &'p [Block], path: &NodePath) -> Option<&'p Block> {
    let (first, rest) = path.0.split_first()?;
    let mut cur = match *first {
        NodeStep::Block(i) => blocks.get(i)?,
        NodeStep::Arm(..) => return None,
    };
    for st in rest {
        cur = match (cur, *st) {
            (Block::Group { blocks, .. }, NodeStep::Block(i)) => blocks.get(i)?,
            (Block::Splitter { spec, .. }, NodeStep::Arm(a, i)) => match a {
                0 => spec.ports.b.get(i)?,
                1 => spec.ports.c.get(i)?,
                2 => spec.ports.d.get(i)?,
                _ => return None,
            },
            _ => return None,
        };
    }
    Some(cur)
}

/// 展開した系の面 j を書き戻せるブロックの面（座標ブレークでない面）と、ブロックの面の番号。往路の 2 回目以降
/// （`pass > 0`）は往路の 1 回目と同じ番号、鏡の `back`・光束の `turn` で戻る復路の面は往路の番号（復路はその範囲の
/// 面を往路の逆の順に通るので、範囲の面の数を m として m − 1 − 範囲の中の番号。[`crate::edit_spec::BlockFace`] の
/// `back` と同じ数え方）
fn face_of(x: Edited, r: &Ref) -> Result<(FaceId, usize), String> {
    let j = match r {
        Ref::Index(j) => *j,
        Ref::Name(n) => x.system.find_surface(n).map_err(|e| e.to_string())?,
    };
    let f = x
        .faces
        .get(j)
        .cloned()
        .flatten()
        .ok_or_else(|| format!("surface {j} is not a surface of a block"))?;
    if f.cb {
        return Err(format!(
            "surface {j} is a coordinate break of a block (use the block decenter and tilt)"
        ));
    }
    if f.back {
        // 復路は範囲の面を往路の逆の順にたどる
        let m = x
            .faces
            .iter()
            .flatten()
            .filter(|g| g.node == f.node && !g.cb && g.back && g.pass == f.pass)
            .count();
        let i = m.checked_sub(f.index + 1).ok_or_else(|| {
            format!("surface {j} on the return pass has no surface on the forward pass")
        })?;
        return Ok((f, i));
    }
    let i = f.index;
    Ok((f, i))
}

/// 面の値の欄のうち、面の後ろの媒質と間隔の欄（復路では 1 つ前の面のもの）
fn gap_field(k: &str) -> bool {
    matches!(k, "t" | "material" | "dn" | "disp" | "nd" | "vd" | "dpgf")
}

/// 面の id のあるブロックの id（無ければ誤り。復路の面・ほかの面を指すのに要る）
fn block_id_of<'p>(p: &'p Project, f: &FaceId, r: &Ref) -> Result<&'p str, String> {
    let id = node(&p.blocks, &f.node).map(crate::block_id).unwrap_or("");
    if id.is_empty() {
        return Err(format!(
            "surface {} is in a block without an id (give the block an id to refer to it)",
            match r {
                Ref::Index(j) => j.to_string(),
                Ref::Name(n) => n.clone(),
            }
        ));
    }
    Ok(id)
}

/// 面のブロックが往復する（復路の面がある）
fn round_trip(x: Edited, f: &FaceId) -> bool {
    x.faces.iter().flatten().any(|g| g.node == f.node && g.back)
}

/// ほかの面を指す面（ピックアップの元・ソルブの参照の面）: id のあるブロックの面（復路の面も）
fn other_ref(p: &Project, x: Edited, r: &Ref) -> Result<BlockRef, String> {
    let (f, i) = face_of(x, r)?;
    let id = block_id_of(p, &f, r)?;
    Ok(BlockRef::Block(BlockFace {
        block: id.to_string(),
        surface: i,
        coordbrk: false,
        back: f.back,
        pass: f.pass,
    }))
}

/// 木の位置のブロックの面の上書き・操作
fn faces<'p>(p: &'p mut Project, n: &NodePath) -> Result<&'p mut FaceMods, String> {
    node_mut(&mut p.blocks, n)
        .ok_or("the block is not in the project")?
        .faces_mut()
        .ok_or_else(|| "this kind of block can't hold surface edits".into())
}

/// 書き戻す 1 つ: 面の上書きか操作。ソルブ・ピックアップを置く操作は、系にその面のソルブ・ピックアップが
/// 出ていたか（ブロックの元のものを置き換えるか、[`crate::surface_ops`]）も持つ
enum Mod {
    Edit(SurfaceEdit),
    Op(SurfaceOp, bool),
    /// ブロックの面 i を絞りに（ほかのブロックの stop は外す）
    Stop(usize),
    /// 空気のブロックの間隔: 系の面 `j`（ブロックの最後の面）の厚さを `t` にする。面の厚さはブロック自身の後ろの
    /// 厚さ + 空気の間隔 × 向き（鏡の後は −1）なので、空気には書き戻す前のプロジェクトの空気からの増分で書く
    Air {
        t: f64,
        j: usize,
    },
}

/// 木の位置 n のブロックのすぐ後の空気のブロック（同じ並びの次。どの状態でも間隔を変えないもの）の位置
fn air_after(p: &Project, n: &NodePath) -> Option<NodePath> {
    let mut next = n.clone();
    match next.0.last_mut()? {
        NodeStep::Block(i) | NodeStep::Arm(_, i) => *i += 1,
    }
    let Some(Block::Air { id, .. }) = node(&p.blocks, &next) else {
        return None;
    };
    let in_state = !id.is_empty()
        && p.states
            .iter()
            .any(|s| s.set.get(id).is_some_and(|m| m.contains_key("t")));
    (!in_state).then_some(next)
}

/// 面の番号（名前の面は系で引く）
fn sys_index(x: Edited, r: &Ref) -> Option<usize> {
    match r {
        Ref::Index(j) => Some(*j),
        Ref::Name(n) => x.system.find_surface(n).ok(),
    }
}

/// ブロックの面の上書きに 1 つ足す。同じ面の同じ欄の前の上書きは外す（空になった上書きも）
/// 項目ごとに書く鍵（`zernike`・`biconic`・`xy`）の、書いていない項目は前の上書きから残す
fn put_edit(edits: &mut Vec<SurfaceEdit>, mut e: SurfaceEdit) {
    for q in edits
        .iter_mut()
        .filter(|q| q.surface == e.surface && q.coordbrk == e.coordbrk)
    {
        for k in crate::surface_edit::PART_KEYS {
            if let (Some(new), Some(old)) = (e.set.get_mut(k), q.set.get(k)) {
                crate::surface_edit::fill_parts(k, new, old);
            }
        }
        // 媒質を替えると、前の媒質の数だけの上書きも外れる
        let medium = e.set.contains_key("medium");
        (q.set).retain(|k, _| {
            !(e.set.contains_key(k) || medium && matches!(k.as_str(), "nd" | "vd" | "dpgf"))
        });
    }
    edits.retain(|q| !q.set.is_empty());
    edits.push(e);
}

/// 木のブロック（群・BS の腕・.zmx の群の中も）の stop を外す
fn clear_stops(blocks: &mut [Block]) {
    for b in blocks {
        if let Some(f) = b.faces_mut() {
            f.stop = None;
        }
        if let Block::Import { groups, .. } = b {
            groups.iter_mut().for_each(|g| g.faces.stop = None);
        }
        match b {
            Block::Group { blocks, .. } => clear_stops(blocks),
            Block::Splitter { spec, .. } => {
                clear_stops(&mut spec.ports.b);
                clear_stops(&mut spec.ports.c);
                clear_stops(&mut spec.ports.d);
            }
            _ => {}
        }
    }
}

/// ブロックの面の操作に 1 つ足す。ソルブ・ピックアップは同じ面・量のものを 1 つにまとめ、元のものを置き換える・
/// 外すときは外す操作も置く（[`crate::surface_ops`]）
fn put_op(ops: &mut Vec<SurfaceOp>, o: SurfaceOp, shown: bool) {
    use crate::surface_ops as so;
    match o {
        SurfaceOp::AddSolve(o) => so::put_solve(ops, o, shown),
        SurfaceOp::AddPickup(o) => so::put_pickup(ops, o, shown),
        SurfaceOp::AddMacroSolve(o) => so::put_macro_solve(ops, o, shown),
        SurfaceOp::RemoveMacroSolve {
            surface: at @ (BlockRef::Sys(Ref::Index(_)) | BlockRef::Block(_)),
            what,
        } => so::drop_macro_solve_at(ops, at, what),
        SurfaceOp::RemoveSolve {
            surface: at @ (BlockRef::Sys(Ref::Index(_)) | BlockRef::Block(_)),
            what,
        } => so::drop_solve_at(ops, at, what),
        SurfaceOp::RemovePickup {
            dst: at @ (BlockRef::Sys(Ref::Index(_)) | BlockRef::Block(_)),
            what,
        } => so::drop_pickup_at(ops, at, what),
        o => ops.push(o),
    }
}

/// 偏心・傾けた範囲の後ろの空気は、戻りの座標ブレークの厚さにある。その厚さを変える操作を、ブロックの前の面の厚さ（面の上書きの
/// 厚さは次の面までの間隔の全部）を変える操作にする。run は op を当てた系。範囲の中に残る厚さ（範囲の最後の面の厚さ）は、
/// 展開が戻りの後へ回して別の系になるので書かない。ほかの操作はそのまま
fn gap_behind_return(x: Edited, run: Option<&System>, mut op: EditOp) -> Result<EditOp, String> {
    let (surface, fields) = match &mut op {
        EditOp::SetSurface { surface, fields } => (surface, fields),
        EditOp::SetSurfaceData { surface, data } => (surface, data),
        _ => return Ok(op),
    };
    let (Some(t), Some(j), Some(s)) = (
        fields.get("t").and_then(Value::as_f64),
        sys_index(x, surface),
        run,
    ) else {
        return Ok(op);
    };
    let Some(f) = x.faces.get(j).and_then(Option::as_ref) else {
        return Ok(op);
    };
    // 同じ範囲（ブロック・向き・回）の、座標ブレークでない前と後ろの面
    let face = |k: &usize| {
        let g = x.faces[*k].as_ref();
        g.is_some_and(|g| (&g.node, g.back, g.pass) == (&f.node, f.back, f.pass) && !g.cb)
    };
    let (Some(from), Some(to)) = ((0..=j).rev().find(face), (j + 1..x.faces.len()).find(face))
    else {
        return Ok(op);
    };
    if f.back {
        return Ok(op);
    }
    let is_ret = |k: &usize| x.faces[*k].as_ref().is_some_and(|g| g.ret);
    // 次に置いた群の頭の空気（入口の座標ブレークの厚さ）も、面の上書きの間隔に入る
    let lead: f64 = (from + 1..to)
        .filter(|&k| x.faces[k].as_ref().is_some_and(|g| g.enter))
        .map(|k| s.gap_thickness(k))
        .sum();
    let Some(last) = (from + 1..to).rev().find(is_ret) else {
        if j == from && lead != 0.0 {
            fields.insert("t".into(), Value::from(t + lead));
        }
        return Ok(op);
    };
    if j == from || (f.ret && j < last) {
        return Err(format!(
            "the thickness after the last surface of a decentered or tilted range is on the coordinate break after it (change the thickness of surface {last})"
        ));
    }
    if j != last || fields.len() != 1 {
        return Ok(op);
    }
    let own = t - (s.surfaces[j].t - s.gap_thickness(j));
    let before = std::iter::once(from).chain((from + 1..j).filter(is_ret));
    let gap = own + before.map(|k| s.gap_thickness(k)).sum::<f64>() + lead;
    fields.insert("t".into(), Value::from(gap));
    *surface = Ref::Index(from);
    Ok(op)
}

/// 操作 1 つを、書き戻す先のブロックと上書き・操作に（復路の面の値は、面の値と前の面の後ろの媒質・間隔の 2 つになる）
fn to_mod(p: &Project, x: Edited, op: &EditOp) -> Result<Vec<(NodePath, Mod)>, String> {
    use EditOp as E;
    // ブロックの面 i の上書き 1 つ。ブロックの最後の面の厚さには後ろの空気のブロックが入っている（状態で変わる間隔も）。
    // 上書きすると全部の状態で固定されるので、空気のブロックで変える。往復するブロックの最後の面の後の媒質（材料など）も
    // 同じ（展開で通らない）
    let one = |f: &FaceId,
               i: usize,
               fields: Map<String, Value>|
     -> Result<(NodePath, Mod), String> {
        let last = !x
            .faces
            .iter()
            .flatten()
            .any(|g| g.node == f.node && !g.cb && !g.back && g.pass == 0 && g.index > i);
        // 往路の 1 回目の最後の面の厚さだけなら、後ろの空気のブロックの間隔に（座標ブレークで包んだブロック・往復する
        // ブロックは、最後の面の厚さが空気と同じとは限らないので書かない）
        let plain =
            !x.faces.iter().flatten().any(|g| g.node == f.node && g.cb) && !round_trip(x, f);
        if last && plain && !f.back && f.pass == 0 && fields.len() == 1 {
            let j = x.faces.iter().position(|g| g.as_ref() == Some(f));
            if let (Some(t), Some(n), Some(j)) = (
                fields.get("t").and_then(Value::as_f64),
                air_after(p, &f.node),
                j,
            ) {
                return Ok((n, Mod::Air { t, j }));
            }
        }
        if last && fields.contains_key("t") {
            return Err(
                "the thickness after the last surface of a block includes the following air (change the air block)"
                    .into(),
            );
        }
        if last && round_trip(x, f) && fields.keys().any(|k| gap_field(k)) {
            return Err(
                "the medium after the last surface of a round-trip block is the following air (change the air block)"
                    .into(),
            );
        }
        // 上書きの値はブロックを光が進む向きの符号（往路の 1 回目の面の前の鏡の数で直す）
        let j = x
            .faces
            .iter()
            .position(|g| {
                g.as_ref().is_some_and(|g| {
                    g.node == f.node && g.index == i && !g.cb && !g.back && g.pass == 0
                })
            })
            .ok_or("the surface is not on the first forward pass of its block")?;
        let signs = crate::surface_edit::signs_at(x.system, j);
        let set = crate::surface_edit::fields_to_set(&fields, false, signs)?;
        Ok((
            f.node.clone(),
            Mod::Edit(SurfaceEdit {
                surface: i,
                coordbrk: false,
                set,
            }),
        ))
    };
    let edit = |r: &Ref, fields: Map<String, Value>| -> Result<Vec<(NodePath, Mod)>, String> {
        let (f, i) = face_of(x, r)?;
        // 往路の 2 回目以降は 1 回目と同じ面・同じ値
        if !f.back {
            return Ok(vec![one(&f, i, fields)?]);
        }
        // 復路の面は往路の面と同じ座標（曲率・コーニック・非球面・開口などは同じ値）。面の後ろの媒質と間隔は往路の
        // 1 つ前の面のもの（間隔は符号が逆）
        let (gap, own): (Map<String, Value>, Map<String, Value>) =
            fields.into_iter().partition(|(k, _)| gap_field(k));
        let mut out = Vec::new();
        if !own.is_empty() {
            out.push(one(&f, i, own)?);
        }
        if !gap.is_empty() {
            let Some(prev) = i.checked_sub(1) else {
                return Err(
                    "the medium and the spacing after this surface on the return pass are those before the block (change the block or air in front)"
                        .into(),
                );
            };
            let mut g = Map::new();
            for (k, v) in gap {
                let v = if k == "t" {
                    let t = v
                        .as_f64()
                        .ok_or("the thickness on the return pass must be a number")?;
                    Value::from(-t)
                } else {
                    v
                };
                g.insert(k, v);
            }
            out.push(one(&f, prev, g)?);
        }
        Ok(out)
    };
    // 当てる面（surface・dst）はブロックの面の番号。any なら復路・往路の 2 回目以降の面にもソルブ・ピックアップを置ける
    // （ブロックの面 `{"block": id, "surface": 往路の番号, "back": true, "pass": 回}` で指す）
    let at = |r: &Ref, any: bool| -> Result<(NodePath, BlockRef), String> {
        let (f, i) = face_of(x, r)?;
        if f.back || f.pass > 0 {
            if !any {
                let j = match r {
                    Ref::Index(j) => j.to_string(),
                    Ref::Name(n) => n.clone(),
                };
                return Err(format!(
                    "surface {j} is on a later pass of a block (choose the surface on its first forward pass)"
                ));
            }
            let id = block_id_of(p, &f, r)?.to_string();
            let b = BlockFace {
                block: id,
                surface: i,
                coordbrk: false,
                back: f.back,
                pass: f.pass,
            };
            return Ok((f.node, BlockRef::Block(b)));
        }
        Ok((f.node, BlockRef::Sys(Ref::Index(i))))
    };
    let own = |r: &Ref| at(r, false);
    let any = |r: &Ref| at(r, true);
    Ok(vec![match op {
        E::SetSurface { surface, fields } => return edit(surface, fields.clone()),
        E::SetSurfaceData { surface, data } => {
            let mut data = data.clone();
            // 面のデータの誤差は丸ごとの値（前の誤差の項目を残さない）
            if let Some(v) = data.get_mut("figure_error") {
                *v = crate::surface_edit::figure_set(v.take());
            }
            return edit(surface, data);
        }
        E::SetMaterial { surface, material } => {
            let mut m = Map::new();
            m.insert("material".into(), Value::String(material.clone()));
            return edit(surface, m);
        }
        E::SetStop(o) => {
            let (n, r) = own(&o.surface)?;
            let BlockRef::Sys(Ref::Index(i)) = r else {
                return Err("the stop can't be written to the block".into());
            };
            (n, Mod::Stop(i))
        }
        E::AddSolve(o) => {
            let (n, r) = any(&o.surface)?;
            let other = o.other.as_ref().map(|q| other_ref(p, x, q)).transpose()?;
            let j = sys_index(x, &o.surface);
            let shown = x
                .before
                .solves
                .iter()
                .any(|q| Some(q.surf) == j && q.kind.is_curv() == o.is_curv());
            (
                n,
                Mod::Op(
                    SurfaceOp::AddSolve(crate::edit_spec::SolveOp {
                        surface: r,
                        kind: o.kind.clone(),
                        value: o.value,
                        other,
                        param: o.param,
                        macro_ref: o.macro_ref.clone(),
                    }),
                    shown,
                ),
            )
        }
        E::AddMacroSolve(o) => {
            let (n, r) = any(&o.surface)?;
            let j = sys_index(x, &o.surface);
            let w = lensbench_core::param::Kind::parse(&o.what).ok();
            let shown = x
                .before
                .macro_parms
                .iter()
                .any(|q| Some(q.surf) == j && Some(q.what) == w);
            (
                n,
                Mod::Op(
                    SurfaceOp::AddMacroSolve(crate::edit_spec::MacroSolveOp {
                        surface: r,
                        macro_ref: o.macro_ref.clone(),
                        what: o.what.clone(),
                    }),
                    shown,
                ),
            )
        }
        E::RemoveMacroSolve { surface, what } => {
            let (n, r) = any(surface)?;
            (
                n,
                Mod::Op(
                    SurfaceOp::RemoveMacroSolve {
                        surface: r,
                        what: what.clone(),
                    },
                    false,
                ),
            )
        }
        E::AddPickup(o) => {
            let (n, r) = any(&o.dst)?;
            let src = other_ref(p, x, &o.src)?;
            let j = sys_index(x, &o.dst);
            let w = lensbench_core::pickup::pick_kind_parse(&o.what).ok();
            let shown = x
                .before
                .pickups
                .iter()
                .any(|q| Some(q.dst) == j && Some(q.what) == w);
            (
                n,
                Mod::Op(
                    SurfaceOp::AddPickup(crate::edit_spec::PickupOp {
                        dst: r,
                        src,
                        what: o.what.clone(),
                        scale: o.scale,
                        offset: o.offset,
                        from: o.from.clone(),
                    }),
                    shown,
                ),
            )
        }
        E::RemoveSolve { surface, what } => {
            let (n, r) = any(surface)?;
            (
                n,
                Mod::Op(
                    SurfaceOp::RemoveSolve {
                        surface: r,
                        what: *what,
                    },
                    false,
                ),
            )
        }
        E::RemovePickup { dst, what } => {
            let (n, r) = any(dst)?;
            (
                n,
                Mod::Op(
                    SurfaceOp::RemovePickup {
                        dst: r,
                        what: what.clone(),
                    },
                    false,
                ),
            )
        }
        E::SetParam { param, .. } => {
            return Err(format!(
                "parameter {param} can't be written back to blocks (only surface parameters)"
            ))
        }
        _ => return Err("only surface edits can be written back to blocks".into()),
    }])
}

/// id のあるブロックの面の上書き・操作（木の全部のブロック、群の中・BS の口の先も）。書き戻しの前後で比べて、
/// 変わったブロックだけを返すのに使う（GUI の組合せの要素へ当てる）
pub fn face_mods(p: &Project) -> Vec<(&str, &FaceMods)> {
    fn walk<'p>(bs: &'p [Block], out: &mut Vec<(&'p str, &'p FaceMods)>) {
        for b in bs {
            let id = crate::block_id(b);
            if let (false, Some(f)) = (id.is_empty(), b.faces()) {
                out.push((id, f));
            }
            match b {
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Splitter { spec, .. } => {
                    for arm in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(arm, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.blocks, &mut out);
    out
}

/// 展開した系の面 faces の中で、プロジェクト p の id のあるブロックごとの最後の面の番号（往路の、座標ブレークを除いた
/// 番号。この面の厚さはブロックの後ろの間隔）
pub fn last_faces<'p>(p: &'p Project, faces: &[Option<FaceId>]) -> HashMap<&'p str, usize> {
    let mut out = HashMap::new();
    for f in faces.iter().flatten().filter(|f| !f.cb && !f.back) {
        let id = node(&p.blocks, &f.node).map(crate::block_id).unwrap_or("");
        if !id.is_empty() {
            let last = out.entry(id).or_insert(f.index);
            *last = f.index.max(*last);
        }
    }
    out
}

/// パラメータの値を変える操作を、面の値・面のデータの上書きにする。厚さ・半径・曲率・コーニックは面の値、ほかの
/// 値（非球面係数・Zernike・偏心など）は、ここまでの操作をすべて順に当てた系の写し run に当てて、変わった面の
/// データの項目（同じ項目を先に変えた値も入った今の値）にする。ほかの操作はそのまま返し、run にも当てる。
/// 値の変わらないパラメータは None（書くものが無い）
fn param_op(run: &mut Option<System>, x: Edited, op: &EditOp) -> Result<Option<EditOp>, String> {
    let cur = run.get_or_insert_with(|| x.before.clone());
    let EditOp::SetParam { param, value } = op else {
        // 当てられない操作（書き戻せないものなど）は写しに当てずに進む。書けるかは後で to_mod が見る
        let mut next = cur.clone();
        match crate::edit_ops::apply(&mut next, std::slice::from_ref(op)) {
            Ok(_) => *cur = next,
            // 面の誤差が持たない値（大きさのある誤差の倍率など）は、上書きにすると別の誤差に替わるので書かない
            Err(e) => {
                if let EditOp::SetSurface { fields, .. } = op {
                    if fields.keys().any(|k| k.starts_with("err_")) {
                        return Err(e.to_string());
                    }
                }
            }
        }
        return Ok(Some(op.clone()));
    };
    let no =
        || format!("parameter {param} can't be written back to blocks (only surface parameters)");
    let (s, k) = param.trim().rsplit_once('.').ok_or_else(no)?;
    let s = s.strip_prefix("surf:").unwrap_or(s);
    let j: usize = s.trim().parse().map_err(|_| no())?;
    use lensbench_core::param::{Kind, Param};
    use lensbench_core::surface::SurfType;
    let kind = Kind::parse(k).map_err(|e| e.to_string())?;
    // 並びの値は面の値の名前で全部を書く
    let list = |s: &System| match kind {
        Kind::Zern(_) => (s.surfaces[j].zern()).map(|z| ("zern_coef", serde_json::json!(z.coef))),
        Kind::ErrTerm(_) => (s.surfaces[j].figure_error.as_ref())
            .and_then(|e| e.added())
            .map(|z| ("err_added", serde_json::json!(z.coef))),
        Kind::Xy(_) => (s.surfaces[j].xy()).map(|p| ("xy_coef", serde_json::json!(p.coef()))),
        Kind::Phase(_) => {
            (s.surfaces[j].bin1()).map(|b| ("binary1_coef", serde_json::json!(b.poly.coef())))
        }
        _ => None,
    };
    let key = match kind {
        Kind::Curv => Some("c"),
        Kind::Radius => Some("r"),
        Kind::Conic => Some("k"),
        Kind::Thick => Some("t"),
        Kind::CurvX | Kind::RadiusX => Some("bic_cx"),
        Kind::ConicX => Some("bic_kx"),
        Kind::ErrSize => Some("err_size"),
        Kind::ErrScale => Some("err_scale"),
        Kind::ErrAngle => Some("err_angle"),
        Kind::ModelNd => Some("nd"),
        Kind::ModelVd => Some("vd"),
        Kind::ModelDpgf => Some("dpgf"),
        Kind::Lines => Some("grating_lines"),
        Kind::Order => match cur.surfaces.get(j).map(|d| d.typ()) {
            Some(SurfType::Grating) => Some("grating_order"),
            Some(SurfType::Binary1) => Some("binary1_order"),
            _ => Some("binary2_order"),
        },
        _ => None,
    };
    // 今と同じ値なら書くものは無い（注意も出さない）
    if cur.get_param(Param::new(j, kind)).ok() == Some(value.0) {
        return Ok(None);
    }
    let mut fields = Map::new();
    let next = cur
        .with_params(&[(Param::new(j, kind), value.0)])
        .map_err(|e| e.to_string())?;
    if let Some(key) = key {
        // 厚さのパラメータは後ろの間隔だけの値。面の値は偏心・傾けた範囲の戻りの分も入る
        let v = match kind {
            Kind::Thick => next.surfaces[j].t,
            Kind::RadiusX => next.surfaces[j].x_section().map_or(0.0, |x| x.c),
            _ => value.0,
        };
        fields.insert(key.into(), Value::from(v));
        *cur = next;
        return Ok(Some(EditOp::SetSurface {
            surface: Ref::Index(j),
            fields,
        }));
    }
    if let Some((key, v)) = list(&next) {
        fields.insert(key.into(), v);
        *cur = next;
        return Ok(Some(EditOp::SetSurface {
            surface: Ref::Index(j),
            fields,
        }));
    }
    let a = crate::edit_ops::surface_data(cur, j).map_err(|e| e.to_string())?;
    let b = crate::edit_ops::surface_data(&next, j).map_err(|e| e.to_string())?;
    for (k, v) in b["data"].as_object().into_iter().flatten() {
        if !matches!(k.as_str(), "semi" | "semi_auto") && a["data"].get(k) != Some(v) {
            fields.insert(k.clone(), v.clone());
        }
    }
    *cur = next;
    if fields.is_empty() {
        return Err(no());
    }
    Ok(Some(EditOp::SetSurfaceData {
        surface: Ref::Index(j),
        data: fields,
    }))
}

/// x の向きの断面を別に持たせる操作 op に、書いていない断面の値を足す: op までの操作を当てた系 run の断面（無ければ
/// y の向き）。一緒に変えた y の値も入る
fn own_section(mut op: EditOp, x: Edited, run: Option<&System>) -> EditOp {
    if let EditOp::SetSurface { surface, fields } = &mut op {
        let d = index_in(x, surface).and_then(|j| run?.surfaces.get(j));
        if let (Some(Value::Bool(true)), Some(d)) = (fields.get("bic_free"), d) {
            let now = d.x_section().unwrap_or(XSection { c: d.c, k: d.k });
            fields.entry("bic_cx").or_insert(now.c.into());
            fields.entry("bic_kx").or_insert(now.k.into());
        }
    }
    op
}

/// 面 r の系の番号
fn index_in(x: Edited, r: &Ref) -> Option<usize> {
    match r {
        Ref::Index(j) => Some(*j),
        Ref::Name(n) => x.system.find_surface(n).ok(),
    }
}

/// 面の種類を替える操作 op の、替える前（ここまでの操作を当てた系 run）の `asph` の読み方
fn typed_kind(x: Edited, run: Option<&System>, op: &EditOp) -> Option<Coefs> {
    let EditOp::SetSurface { surface, fields } = op else {
        return None;
    };
    fields.get("type")?;
    let d = run
        .unwrap_or(x.before)
        .surfaces
        .get(index_in(x, surface)?)?;
    kind_of(d, Terms::Shape)
}

/// 種類だけを替える操作 op に、op までの操作を当てた系 run の `asph` を足す: 系の編集は数を残すが、文書の上書きは種類の
/// 読み方（was から変わるもの）に合わせて鏡の後の符号を決め直す
fn own_asph(mut op: EditOp, x: Edited, run: Option<&System>, was: Option<Coefs>) -> EditOp {
    if let (EditOp::SetSurface { surface, fields }, Some(was)) = (&mut op, was) {
        let d = index_in(x, surface).and_then(|j| run?.surfaces.get(j));
        if let Some(d) = d.filter(|d| !d.asph().is_empty()) {
            let now = kind_of(d, Terms::Shape);
            let mirrors = x.before.surfaces.iter().any(|d| d.is_mirror());
            if mirrors && now != Some(was) && [now, Some(was)].contains(&Some(Coefs::Irregular)) {
                fields.entry("asph").or_insert_with(|| d.asph().into());
            }
        }
    }
    op
}

/// 展開した系 x（プロジェクト p の展開。状態・経路は問わない、ブロックの木が同じこと）にした編集 ops を、面を足した
/// ブロックの [`FaceMods`] に足す。書き戻せない操作（面を入れる・消す、座標ブレーク、面の上書きを持てないブロックの面、
/// 系の設定など）は書かずに、説明を返す。復路・往路の 2 回目以降の面の値はブロックの面へ書く（ブロックのどの回にも
/// 当たる。復路の面の後ろの媒質・間隔は往路の 1 つ前の面のもの）。面を入れる・消す操作の後の操作は面の番号が
/// ずれるので書かない。check は足した後のプロジェクトを確かめる（展開できるか）。通らない上書きは外して説明を返す
/// ので、書き戻したプロジェクトは check を通る
pub fn write_back(
    p: &mut Project,
    x: Edited,
    ops: &[EditOp],
    check: &dyn Fn(&Project) -> Result<(), String>,
) -> Vec<String> {
    let mut notes = Vec::new();
    let mut run = None;
    // 書き戻す前のプロジェクト（空気の間隔を増分で書く元）
    let orig = p.clone();
    for (k, op) in ops.iter().enumerate() {
        if matches!(
            op,
            EditOp::InsertSurface { .. } | EditOp::DeleteSurface { .. }
        ) {
            notes.push(format!(
                "edit {}: {} and the later edits are not written back (surfaces of blocks can't be inserted or deleted here)",
                k + 1,
                op.name()
            ));
            break;
        }
        let was = typed_kind(x, run.as_ref(), op);
        let op2 = match param_op(&mut run, x, op) {
            Ok(Some(o)) => own_asph(own_section(o, x, run.as_ref()), x, run.as_ref(), was),
            Ok(None) => continue,
            Err(e) => {
                notes.push(format!(
                    "edit {}: {} is not written back ({e})",
                    k + 1,
                    op.name()
                ));
                continue;
            }
        };
        let r = gap_behind_return(x, run.as_ref(), op2)
            .and_then(|op| to_mod(p, x, &op))
            .and_then(|mods| {
                // 面の値を変えるブロックを何回通るか（往路の範囲の数と復路があるか）。値はどの回にも当たる
                let mut rt = (false, false);
                let mut saved: Vec<(NodePath, Block)> = Vec::new();
                for (n, m) in mods {
                    if matches!(m, Mod::Edit(_)) {
                        let g = x.faces.iter().flatten().filter(|g| g.node == n);
                        rt.0 |= g.clone().any(|g| g.back);
                        rt.1 |= g.clone().any(|g| !g.back && g.pass > 0);
                    }
                    if !saved.iter().any(|(s, _)| *s == n) {
                        let b = node(&p.blocks, &n).ok_or("the block is not in the project")?;
                        saved.push((n.clone(), b.clone()));
                    }
                    if let Mod::Air { t: want, j } = m {
                        let air0 = match node(&orig.blocks, &n) {
                            Some(Block::Air { t, .. }) => *t,
                            _ => return Err("the air block is not in the project".into()),
                        };
                        // 面 j の後ろの向き（鏡を通るたびに反転。鏡自身の厚さも反転した後の向き）
                        let mirrors = x.before.surfaces[..=j]
                            .iter()
                            .filter(|s| s.is_mirror())
                            .count();
                        let par = if mirrors % 2 == 1 { -1.0 } else { 1.0 };
                        let own = x.before.surfaces[j].t - air0 * par;
                        if let Some(Block::Air { t, .. }) = node_mut(&mut p.blocks, &n) {
                            *t = (want - own) * par;
                        }
                        continue;
                    }
                    if let Mod::Stop(_) = m {
                        clear_stops(&mut p.blocks);
                    }
                    let edits = match &m {
                        Mod::Edit(e) => {
                            let b = node(&p.blocks, &n).ok_or("the block is not in the project")?;
                            x.in_base(&n, b, e.clone())?
                        }
                        _ => Vec::new(),
                    };
                    let f = faces(p, &n)?;
                    match m {
                        Mod::Edit(_) => {
                            for e in edits {
                                put_edit(&mut f.surface_edits, e);
                            }
                        }
                        Mod::Op(o, shown) => put_op(&mut f.surface_ops, o, shown),
                        Mod::Stop(i) => f.stop = Some(i),
                        Mod::Air { .. } => {}
                    }
                }
                if let Err(e) = check(p) {
                    for (n, before) in saved.into_iter().rev() {
                        if let Some(b) = node_mut(&mut p.blocks, &n) {
                            *b = before;
                        }
                    }
                    return Err(format!("the project would not expand: {e}"));
                }
                Ok(rt)
            });
        match r {
            Ok((true, _)) => notes.push(format!(
                "edit {}: {} also changes the return path of the round-trip block",
                k + 1,
                op.name()
            )),
            Ok((false, true)) => notes.push(format!(
                "edit {}: {} also changes the other passes through the block",
                k + 1,
                op.name()
            )),
            Ok((false, false)) => {}
            Err(e) => notes.push(format!(
                "edit {}: {} is not written back ({e})",
                k + 1,
                op.name()
            )),
        }
    }
    notes
}
