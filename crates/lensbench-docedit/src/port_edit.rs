//! BS の分岐（口 B・C・D の先の並び）の欄の編集（分岐の入り切り・口の先の頭の空気・足す・消す）を、文書
//! （[`Project`]）の操作にする。BS と口の先の要素は id で指す

use crate::elem::prelude::*;
use lensbench_project::doc_ops::{apply, diff, DocOp};
use lensbench_project::splitter::{Arm, Ports};
use lensbench_project::{Block, Project};
use serde_json::Map;

use crate::fig_edit::new_id;

/// 分岐を作ったときの、既定でない口の先の頭の空気 [mm]（組合せの `Branch::default` と同じ）
const NEW_PORT_AIR: f64 = 20.0;

/// BS の分岐の欄の編集 1 つ。port は口の番号（0 = B、1 = C、2 = D）
#[derive(Debug, Clone, PartialEq)]
pub enum PortEdit {
    /// BS bs の分岐を作る（on、並びの BS の後のブロックを既定の口の先へ移す）・やめる（既定の口の先を BS の後へ
    /// 戻し、ほかの口の先は消す。消える要素は [`lost_elems`]）
    Branch { bs: String, on: bool },
    /// 口の先の頭の空気（口から最初の要素まで）を t mm に（空気が無ければ足す）
    Air { bs: String, port: usize, t: f64 },
    /// 口の先の並びの最後（合流・検出器があればその前。最後が分岐した BS なら、その既定の口の先の頭）に要素 pick を、後の
    /// 空気 air mm ごと足す（合流は後の空気を持たない）。往路を戻る鏡は並びの最後に、空気を後ろに残さず足す（前に空気が
    /// 無ければ air mm を置く。最後の検出器は口 D の先へ）
    Add {
        bs: String,
        port: usize,
        pick: Box<Block>,
        air: f64,
    },
    /// 口の先の要素 id を消す（後ろの間隔は前の間隔に足す）
    Remove { bs: String, port: usize, id: String },
}

/// 口の先の並び
fn port_ref(p: &Ports, port: usize) -> Option<&Vec<Block>> {
    [&p.b, &p.c, &p.d].get(port).copied()
}

/// 口の先の並び
fn port_mut(p: &mut Ports, port: usize) -> Option<&mut Vec<Block>> {
    match port {
        0 => Some(&mut p.b),
        1 => Some(&mut p.c),
        2 => Some(&mut p.d),
        _ => None,
    }
}

/// 編集 e を文書 p の操作にする。BS（口の先の BS も）が無ければ None
pub fn port_ops(p: &Project, e: &PortEdit) -> Option<Result<Vec<DocOp>, String>> {
    match e {
        PortEdit::Branch { bs, on } => branch_ops(p, bs, *on),
        PortEdit::Air { bs, port, t } => {
            let mut ports = ports_of(p, bs)?;
            let list = port_mut(&mut ports, *port)?;
            match list.first_mut() {
                Some(Block::Air { t: x, .. }) => *x = *t,
                _ => list.insert(0, air(*t)),
            }
            Some(set_ports(bs, &ports))
        }
        PortEdit::Add {
            bs,
            port,
            pick,
            air,
        } => {
            let mut ports = ports_of(p, bs)?;
            if pick.is_join() && ends(port_ref(&ports, *port)?) {
                return Some(Err(
                    "the row already ends with a join, a branched BS or a detector".into(),
                ));
            }
            // 並びの最後が分岐した BS なら、その既定の口の先へ（組合せの `normalize` と同じく、分岐した BS の後の要素は
            // 口の先へ移る）
            let (mut cur, mut k, mut deep) = (&mut ports, *port, false);
            while ends_branched(port_ref(cur, k)?) {
                let Some(Block::Splitter { spec, .. }) = port_mut(cur, k)?.last_mut() else {
                    return None;
                };
                k = usize::from(spec.arm == Arm::R);
                cur = &mut spec.ports;
                deep = true;
            }
            let list = port_mut(cur, k)?;
            let block = pick.out_block(&new_id(p, pick));
            let last = matches!(list.last(), Some(Block::Join { .. } | Block::Detector(_)));
            let end = list.len() - usize::from(last);
            if returns(&block) {
                // 往路を戻る鏡は並びの最後で、空気は鏡の前にだけ置く
                let gap = end > 0 && matches!(list[end - 1], Block::Air { .. });
                let lead = (!gap).then(|| crate::elem::Air::new(*air).block());
                let at = end + usize::from(!gap);
                list.splice(end..end, lead.into_iter().chain([block]));
                end_at_mirror(cur, k, at);
                return Some(set_ports(bs, &ports));
            }
            // 分岐した BS の口の先では頭（頭の空気の後）へ
            let at = if deep {
                list.iter()
                    .take_while(|b| matches!(b, Block::Air { .. }))
                    .count()
            } else {
                end
            };
            let mut add = vec![block];
            // 合流は並びの終わりで、後の空気を持たない
            if !pick.is_join() {
                add.push(crate::elem::Air::new(*air).block());
            }
            list.splice(at..at, add);
            Some(set_ports(bs, &ports))
        }
        PortEdit::Remove { id, .. } => {
            let ops = vec![DocOp::RemoveBlock {
                block: id.clone(),
                air: true,
            }];
            Some(crate::gap_keep::keep(p, ops, std::slice::from_ref(id)))
        }
    }
}

/// 並びが分岐した BS で終わる
fn ends_branched(list: &[Block]) -> bool {
    matches!(list.last(), Some(Block::Splitter { spec, .. }) if !spec.ports.is_empty())
}

/// 往路を戻る鏡か
fn returns(b: &Block) -> bool {
    matches!(b, Block::Mirror { back: true, .. })
}

/// 口 port の先の並びを、番号 at の往路を戻る鏡で終える: 後の空気を外し、最後の検出器は戻る光の出る口 D の先の最後へ移す。
/// 鏡の後にほかの要素がある・口 D の先に検出器を置けないなら変えない（文書の確かめが断る）
fn end_at_mirror(ports: &mut Ports, port: usize, at: usize) {
    let d_open = port != 2 && !ends(&ports.d) && !ports.d.last().is_some_and(returns);
    let Some(list) = port_mut(ports, port) else {
        return;
    };
    let det = list.len() > at + 1 && matches!(list.last(), Some(Block::Detector(_)));
    let end = list.len() - usize::from(det);
    let airs = list[at + 1..end]
        .iter()
        .all(|b| matches!(b, Block::Air { .. }));
    if !airs || (det && !d_open) {
        return;
    }
    let moved = list.split_off(end);
    list.truncate(at + 1);
    ports.d.extend(moved);
}

/// BS の口の先の鏡 id を往路を戻る鏡にする前に、口の先の並びを鏡で終わる形にする操作（[`end_at_mirror`]。口の先に無い・
/// もう鏡で終わるなら空）
pub fn close_ops(p: &Project, id: &str) -> Result<Vec<DocOp>, String> {
    /// 鏡 id を直に持つ口の先
    fn find<'x>(blocks: &'x mut [Block], id: &str) -> Option<(&'x mut Ports, usize, usize)> {
        for b in blocks {
            match b {
                Block::Group { blocks, .. } => {
                    if let Some(x) = find(blocks, id) {
                        return Some(x);
                    }
                }
                Block::Splitter { spec, .. } => {
                    let ports = &spec.ports;
                    let at = [&ports.b, &ports.c, &ports.d]
                        .into_iter()
                        .enumerate()
                        .find_map(|(k, l)| Some((k, l.iter().position(|b| b.id() == id)?)));
                    if let Some((k, at)) = at {
                        return Some((&mut spec.ports, k, at));
                    }
                    let p = &mut spec.ports;
                    for l in [&mut p.b, &mut p.c, &mut p.d] {
                        if let Some(x) = find(l, id) {
                            return Some(x);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }
    let mut q = p.clone();
    let Some((ports, port, at)) = find(&mut q.blocks, id) else {
        return Ok(Vec::new());
    };
    end_at_mirror(ports, port, at);
    diff(p, &q)
}

/// 編集 e で一緒に消える要素の id（分岐をやめるときの、BS の後へ戻らない口の先の要素。並びの順で、口の先の BS・群の
/// 中も）。画面が当てた後に知らせる
pub fn lost_elems(p: &Project, e: &PortEdit) -> Vec<String> {
    fn ids(l: &[Block], out: &mut Vec<String>) {
        for b in l {
            if !b.id().is_empty() && !matches!(b, Block::Air { .. }) {
                out.push(b.id().to_string());
            }
            match b {
                Block::Group { blocks, .. } => ids(blocks, out),
                Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        ids(l, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    if let PortEdit::Branch { bs, on: false } = e {
        if let Some(Block::Splitter { spec, .. }) = crate::doc_edit::find_block(&p.blocks, bs) {
            let port = usize::from(spec.arm == Arm::R);
            for k in dropped_ports(&spec.ports, port) {
                ids(port_ref(&spec.ports, k).map_or(&[], |l| l), &mut out);
            }
        }
    }
    out
}

/// 分岐をやめたとき、BS の後へ戻らない口（port は既定の口）
fn dropped_ports(ports: &Ports, port: usize) -> Vec<usize> {
    (0..3)
        .filter(|&k| k != port && !(k == 2 && follows_mirror(ports, port)))
        .collect()
}

/// 口 D の先が、既定の口 port の先の戻る鏡の後（分岐を作るときに口 D の先へ移した検出器の場所）に戻せるか
fn follows_mirror(ports: &Ports, port: usize) -> bool {
    let Some((Block::Detector(_), rest)) = ports.d.split_last() else {
        return false;
    };
    rest.iter().all(|b| matches!(b, Block::Air { .. }))
        && port_ref(ports, port)
            .and_then(|l| l.last())
            .is_some_and(returns)
}

/// BS bs の口 port の先の頭の空気 [mm]（空気が無ければ 0）。BS でなければ None
pub(crate) fn lead_air(p: &Project, bs: &str, port: usize) -> Option<f64> {
    let ports = ports_of(p, bs)?;
    match port_ref(&ports, port)?.first() {
        Some(Block::Air { t, .. }) => Some(*t),
        _ => Some(0.0),
    }
}

/// 並びが合流・分岐した BS・検出器で終わる（合流を足せない）
pub fn ends(list: &[Block]) -> bool {
    match list.last() {
        Some(Block::Join { .. } | Block::Detector(_)) => true,
        Some(b) => crate::doc_edit::nested(b) && matches!(b, Block::Splitter { .. }),
        None => false,
    }
}

/// BS bs の口の先（BS でなければ None）
fn ports_of(p: &Project, bs: &str) -> Option<Ports> {
    match crate::doc_edit::find_block(&p.blocks, bs)? {
        Block::Splitter { spec, .. } => Some(spec.ports.clone()),
        _ => None,
    }
}

fn air(t: f64) -> Block {
    Block::Air {
        id: String::new(),
        t,
        medium: None,
    }
}

/// BS bs の口の先を ports にする操作
fn set_ports(bs: &str, ports: &Ports) -> Result<Vec<DocOp>, String> {
    let mut fields = Map::new();
    fields.insert(
        "ports".into(),
        if ports.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::to_value(ports).map_err(|e| e.to_string())?
        },
    );
    Ok(vec![DocOp::SetBlock {
        block: bs.to_string(),
        fields,
    }])
}

/// 並び（最上位・BS の口の先）のうち id のブロックの入っている並びと番号（群の中なら、その並びの中の群の番号）、
/// 最上位の並びか。in_group なら群の中の並びと番号
fn parent<'x>(
    blocks: &'x mut Vec<Block>,
    id: &str,
    top: bool,
    in_group: bool,
) -> Option<(&'x mut Vec<Block>, usize, bool)> {
    if let Some(i) = blocks.iter().position(|b| b.id() == id) {
        return Some((blocks, i, top));
    }
    // 借用を分けるため、入っている枝を先に探す
    let at = blocks.iter().position(|b| contains(b, id))?;
    if !in_group && matches!(blocks[at], Block::Group { .. }) {
        return Some((blocks, at, top));
    }
    match &mut blocks[at] {
        Block::Group { blocks, .. } => parent(blocks, id, false, true),
        Block::Splitter { spec, .. } => {
            let p = &mut spec.ports;
            for l in [&mut p.b, &mut p.c, &mut p.d] {
                if l.iter().any(|b| b.id() == id || contains(b, id)) {
                    return parent(l, id, false, in_group);
                }
            }
            None
        }
        _ => None,
    }
}

/// 中身が BS bs と空気だけの群の id
fn lone_group(blocks: &[Block], bs: &str) -> Option<String> {
    blocks.iter().find_map(|b| match b {
        Block::Group { id, blocks, .. } => {
            let lone = blocks.iter().any(|x| x.id() == bs)
                && blocks
                    .iter()
                    .all(|x| x.id() == bs || matches!(x, Block::Air { .. }));
            if lone {
                Some(id.clone())
            } else {
                lone_group(blocks, bs)
            }
        }
        Block::Splitter { spec, .. } => [&spec.ports.b, &spec.ports.c, &spec.ports.d]
            .into_iter()
            .find_map(|l| lone_group(l, bs)),
        _ => None,
    })
}

/// 群の中の BS bs を 1 段外の並びへ出す（組合せの `set_branched` と同じ）。群の頭の BS は後の空気ごと群の前へ
/// （残りは群のまま。群が空になれば群を消し、群の中の空気は並びに残す）、途中の BS はその後の群の中身ごと群の後ろへ（群の外の要素として）。
/// 出したら true
fn lift(list: &mut Vec<Block>, bs: &str) -> bool {
    let air = |b: &Block| matches!(b, Block::Air { .. });
    for g in 0..list.len() {
        let (j, head) = match &mut list[g] {
            Block::Group { blocks, .. } => match blocks.iter().position(|b| b.id() == bs) {
                Some(j) => (j, blocks[..j].iter().all(air)),
                None if lift(blocks, bs) => return true,
                None => continue,
            },
            Block::Splitter { spec, .. } => {
                let p = &mut spec.ports;
                if [&mut p.b, &mut p.c, &mut p.d]
                    .into_iter()
                    .any(|l| lift(l, bs))
                {
                    return true;
                }
                continue;
            }
            _ => continue,
        };
        let Block::Group { blocks, .. } = &mut list[g] else {
            return false;
        };
        let out: Vec<Block> = if head {
            let end = if blocks.get(j + 1).is_some_and(air) {
                j + 2
            } else {
                j + 1
            };
            blocks.drain(j..end).collect()
        } else {
            blocks.drain(j..).collect()
        };
        let empty = blocks.iter().all(air);
        if head {
            // 空になった群は消す（群の前の空気は並びに残す）
            if empty {
                let Block::Group { blocks, .. } = list.remove(g) else {
                    return false;
                };
                let n = blocks.len();
                list.splice(g..g, blocks);
                list.splice(g + n..g + n, out);
                return true;
            }
            list.splice(g..g, out);
        } else {
            list.splice(g + 1..g + 1, out);
        }
        return true;
    }
    false
}

/// 並び blocks の中（群・口の先も）の id のブロック
fn find_block_mut<'x>(blocks: &'x mut [Block], id: &str) -> Option<&'x mut Block> {
    for b in blocks {
        if b.id() == id {
            return Some(b);
        }
        let kids: Vec<&mut Vec<Block>> = match b {
            Block::Group { blocks, .. } => vec![blocks],
            Block::Splitter { spec, .. } => {
                let p = &mut spec.ports;
                vec![&mut p.b, &mut p.c, &mut p.d]
            }
            _ => Vec::new(),
        };
        for l in kids {
            if let Some(x) = find_block_mut(l, id) {
                return Some(x);
            }
        }
    }
    None
}

/// b の中（群・口の先）に id のブロックがある
fn contains(b: &Block, id: &str) -> bool {
    let kids: Vec<&Vec<Block>> = match b {
        Block::Group { blocks, .. } => vec![blocks],
        Block::Splitter { spec, .. } => vec![&spec.ports.b, &spec.ports.c, &spec.ports.d],
        _ => Vec::new(),
    };
    kids.into_iter()
        .flatten()
        .any(|x| x.id() == id || contains(x, id))
}

/// 分岐を作る・やめる操作
fn branch_ops(p: &Project, bs: &str, on: bool) -> Option<Result<Vec<DocOp>, String>> {
    let ports = ports_of(p, bs)?;
    if ports.is_empty() != on {
        return Some(Ok(Vec::new()));
    }
    let arm = match crate::doc_edit::find_block(&p.blocks, bs)? {
        Block::Splitter { spec, .. } => spec.arm,
        _ => return None,
    };
    let port = usize::from(arm == Arm::R);
    // やめるとき、ほかの口の先のブロックは参照ごと先に消す
    let mut ops = Vec::new();
    let mut p1 = p.clone();
    if !on {
        for k in dropped_ports(&ports, port) {
            ops.extend(
                port_ref(&ports, k)?
                    .iter()
                    .filter(|b| !b.id().is_empty())
                    .map(|b| DocOp::RemoveBlock {
                        block: b.id().to_string(),
                        air: false,
                    }),
            );
        }
        if !ops.is_empty() {
            p1 = match apply(p, &ops) {
                Ok(q) => q,
                Err(e) => return Some(Err(e)),
            };
        }
    }
    // 中身が BS（と空気）だけの群は先に解く（群を指す状態の値などの参照ごと。組合せも群を落とす）
    while let Some(g) = on.then(|| lone_group(&p1.blocks, bs)).flatten() {
        let un = vec![DocOp::Ungroup { group: g }];
        p1 = match apply(&p1, &un) {
            Ok(q) => q,
            Err(e) => return Some(Err(e)),
        };
        ops.extend(un);
    }
    let mut p2 = p1.clone();
    if on {
        // 分岐のある BS は並びの最後で、群に入れない: 群から出す
        while lift(&mut p2.blocks, bs) {}
        // 後のブロックは、並びの最後の検出器（光が終わる所に付く）ごと口の先へ
        let (list, i, _) = parent(&mut p2.blocks, bs, true, false)?;
        let mut rest = list.split_off(i + 1);
        let mut back_det = None;
        // 往路を戻る鏡は口の先の最後で、後の空気（戻る光の像面までの間）は持たない（戻る光は口 D の先へ。検出器も）
        if let Some(m) = rest
            .iter()
            .position(|b| matches!(b, Block::Mirror { back: true, .. }))
        {
            let end = rest.len() - usize::from(matches!(rest.last(), Some(Block::Detector(_))));
            if (rest[(m + 1).min(end)..end].iter()).all(|b| matches!(b, Block::Air { .. })) {
                back_det = rest.split_off(end).pop();
                rest.truncate(m + 1);
            }
        }
        let Some(Block::Splitter { spec, .. }) = list.get_mut(i) else {
            return None;
        };
        let mut ps = Ports {
            b: vec![air(NEW_PORT_AIR)],
            c: vec![air(NEW_PORT_AIR)],
            d: vec![air(NEW_PORT_AIR)],
        };
        *port_mut(&mut ps, port)? = rest;
        ps.d.extend(back_det);
        spec.ports = ps;
    } else {
        // 既定の口の先は BS の後へ。群の中の BS なら群の後ろへ（組合せと同じ。分岐した BS は群の最後）
        let (list, i, _) = parent(&mut p2.blocks, bs, true, false)?;
        let Some(Block::Splitter { spec, .. }) =
            find_block_mut(std::slice::from_mut(&mut list[i]), bs)
        else {
            return None;
        };
        let mut ps = std::mem::take(&mut spec.ports);
        let mut back = std::mem::take(port_mut(&mut ps, port)?);
        // 戻る光の出る口 D の先の検出器は、戻る鏡の後へ（分岐を作るときの逆）
        if follows_mirror(&ports, port) {
            back.append(&mut ps.d);
        }
        list.splice(i + 1..i + 1, back);
    }
    Some(diff(&p1, &p2).map(|d| {
        ops.extend(d);
        ops
    }))
}
