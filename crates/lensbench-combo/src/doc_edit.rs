//! 編集の口（DocEdit）: 面の表の値の変更を、文書（型つきのプロジェクト）の操作にする。組合せを書き換えずに、
//! 文書のブロックの写しに書いて、変わった項目を [`DocOp`] で返す（当てるのは `doc_ops::apply` の 1 か所）。
//!
//! 操作にできない変更（物体面・像面、要素の分け直し、状態を選んでいるときの間隔など）は `None` で、呼ぶ側が
//! 前の当て方（組合せの写しに当てて差を取る）に回す

use crate::combo::Pick;
use crate::face_edit::FaceWrite;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::{Block, Project};
use serde_json::{Map, Value};

/// 並び blocks の中の id のブロック（群・BS の口の先も）
pub fn find_block<'x>(blocks: &'x [Block], id: &str) -> Option<&'x Block> {
    if id.is_empty() {
        return None;
    }
    for b in blocks {
        if b.id() == id {
            return Some(b);
        }
        let kids: Vec<&Vec<Block>> = match b {
            Block::Group { blocks, .. } => vec![blocks],
            Block::Splitter { spec, .. } => vec![&spec.ports.b, &spec.ports.c, &spec.ports.d],
            _ => Vec::new(),
        };
        if let Some(x) = kids.into_iter().find_map(|k| find_block(k, id)) {
            return Some(x);
        }
    }
    None
}

/// 中に並びを持つブロック（群・分岐した BS）
fn nested(b: &Block) -> bool {
    match b {
        Block::Group { .. } => true,
        Block::Splitter { spec, .. } => !spec.ports.is_empty(),
        _ => false,
    }
}

/// 並び blocks の中で id のブロックのすぐ後の空気（群・BS の口の先も）。ブロックが無ければ None、空気が無ければ
/// Some(None)
fn air_after<'x>(blocks: &'x [Block], id: &str) -> Option<Option<&'x Block>> {
    for (i, b) in blocks.iter().enumerate() {
        if b.id() == id {
            return Some(blocks.get(i + 1).filter(|a| matches!(a, Block::Air { .. })));
        }
        let kids: Vec<&Vec<Block>> = match b {
            Block::Group { blocks, .. } => vec![blocks],
            Block::Splitter { spec, .. } => vec![&spec.ports.b, &spec.ports.c, &spec.ports.d],
            _ => Vec::new(),
        };
        if let Some(x) = kids.into_iter().find_map(|k| air_after(k, id)) {
            return Some(x);
        }
    }
    None
}

/// 文書のブロック 1 つの写しを要素として書き換え、変わった項目を集める（同じブロックへの書き換えは 1 つの操作に）
struct Edited {
    order: Vec<String>,
    picks: Vec<(Block, Pick)>,
}

impl Edited {
    fn new() -> Edited {
        Edited {
            order: Vec::new(),
            picks: Vec::new(),
        }
    }

    /// id のブロックの写し（群・分岐した BS は中の並びを持つので扱わない）
    fn pick(&mut self, p: &Project, id: &str) -> Option<&mut Pick> {
        if let Some(i) = self.order.iter().position(|x| x == id) {
            return Some(&mut self.picks[i].1);
        }
        let b = find_block(&p.blocks, id)?;
        if nested(b) {
            return None;
        }
        let pk = Pick::of_block(&serde_json::to_value(b).ok()?).ok()?;
        self.order.push(id.to_string());
        self.picks.push((b.clone(), pk));
        self.picks.last_mut().map(|x| &mut x.1)
    }

    /// 変わったブロックの `set_block`
    fn ops(self) -> Option<Vec<DocOp>> {
        let mut out = Vec::new();
        for (id, (before, pk)) in self.order.into_iter().zip(self.picks) {
            let a = serde_json::to_value(&before).ok()?;
            let b = serde_json::to_value(pk.out_block(&id)).ok()?;
            let fields = changed(&a, &b)?;
            if !fields.is_empty() {
                out.push(DocOp::SetBlock { block: id, fields });
            }
        }
        Some(out)
    }
}

/// ブロックの JSON a から b への項目の差（id・中の並びを除く。消えた項目は null）
fn changed(a: &Value, b: &Value) -> Option<Map<String, Value>> {
    const SKIP: [&str; 3] = ["id", "blocks", "ports"];
    let (x, y) = (a.as_object()?, b.as_object()?);
    if SKIP[1..].iter().any(|k| x.get(*k) != y.get(*k)) {
        return None;
    }
    let mut f = Map::new();
    for (k, v) in y {
        if !SKIP.contains(&k.as_str()) && x.get(k) != Some(v) {
            f.insert(k.clone(), v.clone());
        }
    }
    for k in x.keys() {
        if !SKIP.contains(&k.as_str()) && !y.contains_key(k) {
            f.insert(k.clone(), Value::Null);
        }
    }
    Some(f)
}

/// 面の表の値の変更の当て先 writes（[`crate::face_edit::FaceMap::route`]）を文書 p の操作にする。ids は経路に
/// 沿った要素の id（`FaceMap::ids`）、state は今の状態。操作にできない当て先があれば None（呼ぶ側は組合せの写しに
/// 当てて差を取る）。要素に書けない値は誤り
pub fn face_ops(
    p: &Project,
    ids: &[String],
    state: Option<&str>,
    writes: &[FaceWrite],
) -> Option<Result<Vec<DocOp>, String>> {
    let mut ed = Edited::new();
    let mut airs = Vec::new();
    for w in writes {
        match w {
            FaceWrite::Face { k, rel, key, value } => {
                let pk = ed.pick(p, ids.get(*k)?)?;
                if let Err(e) = pk.write_face(*rel, key, value.clone()) {
                    return Some(Err(e));
                }
            }
            // 状態を選んでいれば間隔は状態の値（名前の無い空気には名前を付ける）なので、前の当て方に回す
            FaceWrite::Gap { k, t } if state.is_none() => {
                let id = ids.get(*k)?;
                let b = find_block(&p.blocks, id)?;
                if nested(b) {
                    return None;
                }
                // id のある空気はそのブロックの項目、無い空気は前のブロックで指す
                let air = air_after(&p.blocks, id)??;
                airs.push(if air.id().is_empty() {
                    DocOp::SetAir {
                        after: Some(id.clone()),
                        fields: one("t", *t),
                    }
                } else {
                    DocOp::SetBlock {
                        block: air.id().to_string(),
                        fields: one("t", *t),
                    }
                });
            }
            FaceWrite::StopGap(x)
                if lensbench_project::rows::lead_stop(p)
                    && matches!(p.blocks.get(1), Some(Block::Air { .. })) =>
            {
                airs.push(DocOp::SetAir {
                    after: None,
                    fields: one("t", *x),
                });
            }
            _ => return None,
        }
    }
    let mut ops = ed.ops()?;
    ops.extend(airs);
    Some(Ok(ops))
}

/// 要素 id の面 surface の値 fields の面の上書きを外す操作（変わらなければ空）。操作にできなければ None
pub fn drop_override(p: &Project, id: &str, surface: usize, fields: &[&str]) -> Option<Vec<DocOp>> {
    let mut ed = Edited::new();
    ed.pick(p, id)?.with_edits(|v| {
        v.retain(|e| !(e.surface == surface && fields.contains(&e.field.as_str())))
    });
    ed.ops()
}

fn one(k: &str, v: f64) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert(k.into(), Value::from(v));
    m
}

impl crate::combo::Combo {
    /// 文書の操作 ops を当てた文書 q に、組合せを合わせる（変わった要素と空気だけを q から作り直す）。合わせられない
    /// 操作（並びの形・状態・系の値を変えるもの）があれば false で、呼ぶ側は q から組合せを作り直す。false のとき
    /// 組合せは途中まで変わっている
    pub fn follow_doc(&mut self, q: &Project, ops: &[DocOp]) -> bool {
        use crate::combo::Air;
        // 要素の id → 場所（操作ごとに木をなめない。並びの形を変える操作は来ないので 1 度だけ作る）
        let locs: std::collections::HashMap<String, crate::combo_tree::Loc> = self
            .all()
            .into_iter()
            .filter_map(|l| Some((self.get(&l)?.id().to_string(), l)))
            .collect();
        for op in ops {
            match op {
                DocOp::SetBlock { block, fields } => {
                    // 基本の面の上書きを変えると状態の上書きも動く（状態は作り直す）
                    if fields.contains_key("surface_edits") && !q.states.is_empty() {
                        return false;
                    }
                    let Some(b) = find_block(&q.blocks, block) else {
                        return false;
                    };
                    if matches!(b, Block::Air { .. }) {
                        let Some(a) = self.named_air_mut(block) else {
                            return false;
                        };
                        let Some(x) = Air::of_block(b) else {
                            return false;
                        };
                        *a = x;
                        continue;
                    }
                    if nested(b) {
                        return false;
                    }
                    let Ok(new) = serde_json::to_value(b)
                        .map_err(|e| e.to_string())
                        .and_then(|v| Pick::of_block(&v))
                    else {
                        return false;
                    };
                    let Some(p) = locs.get(block).and_then(|l| self.get_mut(l)) else {
                        return false;
                    };
                    p.kind = new.kind;
                    p.vendor = new.vendor;
                    p.part = new.part;
                    p.block = new.block;
                }
                DocOp::SetAir {
                    after: Some(id), ..
                } => {
                    let Some(Some(b)) = air_after(&q.blocks, id) else {
                        return false;
                    };
                    let (Some(p), Some(x)) =
                        (locs.get(id).and_then(|l| self.get_mut(l)), Air::of_block(b))
                    else {
                        return false;
                    };
                    match p.after.first_mut() {
                        Some(a) if a.id.is_empty() => *a = x,
                        _ => return false,
                    }
                }
                DocOp::SetAir { after: None, .. } => {
                    let (true, Some(Some(x))) =
                        (self.lead_stop(), q.blocks.get(1).map(Air::of_block))
                    else {
                        return false;
                    };
                    self.stop_air = x;
                }
                _ => return false,
            }
        }
        true
    }

    /// id のある空気（要素の後・BS の口の先の頭）
    fn named_air_mut(&mut self, id: &str) -> Option<&mut crate::combo::Air> {
        fn walk<'x>(
            ps: &'x mut crate::combo::Elems,
            id: &str,
        ) -> Option<&'x mut crate::combo::Air> {
            for p in ps.iter_mut() {
                if let Some(a) = p.after.iter_mut().find(|a| a.id == id) {
                    return Some(a);
                }
                for b in p.ports.iter_mut() {
                    if let Some(a) = b.lead.iter_mut().find(|a| a.id == id) {
                        return Some(a);
                    }
                    if let Some(a) = walk(&mut b.picks, id) {
                        return Some(a);
                    }
                }
            }
            None
        }
        walk(&mut self.picks, id)
    }
}

/// 並び blocks の中で id のブロックのある並び（群・BS の口の先も）
fn list_of<'x>(blocks: &'x [Block], id: &str) -> Option<&'x [Block]> {
    if blocks.iter().any(|b| b.id() == id) {
        return Some(blocks);
    }
    blocks.iter().find_map(|b| {
        let kids: Vec<&Vec<Block>> = match b {
            Block::Group { blocks, .. } => vec![blocks],
            Block::Splitter { spec, .. } => vec![&spec.ports.b, &spec.ports.c, &spec.ports.d],
            _ => Vec::new(),
        };
        kids.into_iter().find_map(|k| list_of(k, id))
    })
}

/// 要素 first から last まで（同じ並びの、間の空気も）を群 name にまとめる操作。まとめられなければ理由の誤り
pub fn group_ops(p: &Project, first: &str, last: &str, name: &str) -> Result<Vec<DocOp>, String> {
    use crate::i18n::{tr, trf};
    let name = name.trim();
    crate::combo_groups::name_ok(name)?;
    match find_block(&p.blocks, name) {
        Some(Block::Group { .. }) => return Err(trf("A group named {} already exists", &[&name])),
        Some(_) => return Err(trf("{} is the same as an element name", &[&name])),
        None => {}
    }
    let across = || {
        tr("A group must be consecutive elements in one path (not across a beam splitter)")
            .to_string()
    };
    // 範囲の端の要素が群の端なら群ごと（群をまるごと含む範囲）。両端が同じ並びに来るまで外の群へ上がる
    let (pa, pb) = (
        path_to(&p.blocks, first).ok_or_else(across)?,
        path_to(&p.blocks, last).ok_or_else(across)?,
    );
    // 同じブロックを通る段の次の段が、両端が同じ並びにある段（同じ要素なら最後の段）
    let k = pa.iter().zip(&pb).take_while(|(x, y)| x.1 == y.1).count();
    let k = k.min(pa.len().min(pb.len()).saturating_sub(1));
    let (Some(a), Some(b)) = (pa.get(k), pb.get(k)) else {
        return Err(across());
    };
    let partial = || {
        tr("The range covers only part of a group (select the whole group, or only inside it)")
            .to_string()
    };
    if pa[k + 1..].iter().any(|x| !x.2) || pb[k + 1..].iter().any(|x| !x.3) {
        return Err(partial());
    }
    let (first, last) = (a.1.as_str(), b.1.as_str());
    let list = list_of(&p.blocks, first).ok_or_else(across)?;
    let i = list
        .iter()
        .position(|b| b.id() == first)
        .ok_or_else(across)?;
    let j = list
        .iter()
        .position(|b| b.id() == last)
        .filter(|&j| j >= i)
        .ok_or_else(across)?;
    if list[i..=j].iter().any(nested_bs) {
        return Err(tr("A beam splitter with arms cannot be put in a group").into());
    }
    Ok(vec![DocOp::Group {
        first: first.to_string(),
        last: last.to_string(),
        group: name.to_string(),
    }])
}

/// 並び blocks の中の id のブロックへの道: 段ごとに（入っている並びの印、その段のブロックの id、その段のブロックが
/// 並びの最初の要素か、最後の要素か）。並びの印は外の群・BS の id と口（最上位は空）
fn path_to(blocks: &[Block], id: &str) -> Option<Vec<(String, String, bool, bool)>> {
    fn walk(
        blocks: &[Block],
        id: &str,
        at: &str,
        out: &mut Vec<(String, String, bool, bool)>,
    ) -> bool {
        let elems: Vec<usize> = (0..blocks.len())
            .filter(|&i| !matches!(blocks[i], Block::Air { .. }))
            .collect();
        for (i, b) in blocks.iter().enumerate() {
            let edge = (elems.first() == Some(&i), elems.last() == Some(&i));
            out.push((at.to_string(), b.id().to_string(), edge.0, edge.1));
            if b.id() == id {
                return true;
            }
            let kids: Vec<(String, &Vec<Block>)> = match b {
                Block::Group { blocks, .. } => vec![(b.id().to_string(), blocks)],
                Block::Splitter { spec, .. } => vec![
                    (format!("{}/b", b.id()), &spec.ports.b),
                    (format!("{}/c", b.id()), &spec.ports.c),
                    (format!("{}/d", b.id()), &spec.ports.d),
                ],
                _ => Vec::new(),
            };
            for (k, list) in kids {
                if walk(list, id, &k, out) {
                    return true;
                }
            }
            out.pop();
        }
        false
    }
    let mut out = Vec::new();
    walk(blocks, id, "", &mut out).then_some(out)
}

/// 分岐した BS
fn nested_bs(b: &Block) -> bool {
    matches!(b, Block::Splitter { spec, .. } if !spec.ports.is_empty())
}

/// 群 name を解く操作（文書に id が name の群が無ければ None）
pub fn ungroup_ops(p: &Project, name: &str) -> Option<Vec<DocOp>> {
    match find_block(&p.blocks, name)? {
        Block::Group { .. } => Some(vec![DocOp::Ungroup {
            group: name.to_string(),
        }]),
        _ => None,
    }
}

/// 要素 id（自作の玉・面の並び）の面 pos（座標ブレークを除く、系の並びの向き）の前に面を足す（remove なら面 pos を
/// 消す）操作: ほかの所の面の番号を付け替え（`renumber_surfaces`）、要素の中身を書く（`set_block`）。足せなければ
/// 理由の誤り
pub fn face_count_ops(
    p: &Project,
    id: &str,
    pos: usize,
    remove: bool,
) -> Result<Vec<DocOp>, String> {
    let renum = DocOp::RenumberSurfaces {
        block: id.to_string(),
        at: pos,
        remove,
    };
    let q = lensbench_project::doc_ops::apply(p, std::slice::from_ref(&renum))?;
    let mut ed = Edited::new();
    let pk = ed
        .pick(&q, id)
        .ok_or_else(|| crate::i18n::tr("Surface outside the combination elements").to_string())?;
    if remove {
        pk.delete_face(pos)?;
    } else {
        pk.insert_face(pos)?;
    }
    let mut ops = vec![renum];
    ops.extend(
        ed.ops()
            .ok_or_else(|| crate::i18n::tr("The element can't be written back").to_string())?,
    );
    Ok(ops)
}
