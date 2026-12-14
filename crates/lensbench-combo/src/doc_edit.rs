//! 編集の口（DocEdit）: 面の表の値の変更を、文書（型つきのプロジェクト）の操作にする。組合せを書き換えずに、
//! 文書のブロックの写しに書いて、変わった項目を [`DocOp`] で返す（当てるのは `doc_ops::apply` の 1 か所）。
//!
//! 操作にできない変更（物体面・像面、要素の分け直し、状態を選んでいるときの間隔など）は `None` で、呼ぶ側が
//! 前の当て方（組合せの写しに当てて差を取る）に回す

use crate::combo::Pick;
use crate::face_edit::FaceWrite;
#[cfg(feature = "combination")]
use crate::sys_parts::SysParts;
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
pub(crate) fn nested(b: &Block) -> bool {
    match b {
        Block::Group { .. } => true,
        Block::Splitter { spec, .. } => !spec.ports.is_empty(),
        _ => false,
    }
}

/// 文書 p の要素 id の基本のブロック（状態は当てない）と後の空気（群の最後の要素は群の後の空気。組合せの要素の形）。
/// 無い・要素にできなければ None
pub fn pick_in(p: &Project, id: &str) -> Option<Pick> {
    let b = find_block(&p.blocks, id)?;
    let mut x = Pick::of_block(&serde_json::to_value(b).ok()?).ok()?;
    x.after = match air_after(&p.blocks, id) {
        Some((Some(a), _)) => crate::combo::Air::of_block(a).into_iter().collect(),
        _ => Vec::new(),
    };
    Some(x)
}

/// id のブロックの後の空気: 空気（無ければ None）と、空気を置く・指す前のブロックの id
pub(crate) type AirAfter<'x> = (Option<&'x Block>, &'x str);

/// 並び blocks の中で id のブロックのすぐ後の空気（群・BS の口の先も）。群の最後のブロックの後の空気は群の後の
/// 空気（多重構成の表と組合せの読み方）。ブロックが無ければ None
pub(crate) fn air_after<'x>(blocks: &'x [Block], id: &str) -> Option<AirAfter<'x>> {
    let next = |i: usize| blocks.get(i + 1).filter(|a| matches!(a, Block::Air { .. }));
    for (i, b) in blocks.iter().enumerate() {
        if b.id() == id {
            return Some((next(i), b.id()));
        }
        match b {
            Block::Group { blocks: kids, .. } => {
                if let Some((air, at)) = air_after(kids, id) {
                    let last = kids.last().is_some_and(|k| k.id() == id);
                    return Some(if air.is_none() && last && !b.id().is_empty() {
                        (next(i), b.id())
                    } else {
                        (air, at)
                    });
                }
            }
            Block::Splitter { spec, .. } => {
                let ports = [&spec.ports.b, &spec.ports.c, &spec.ports.d];
                if let Some(x) = ports.into_iter().find_map(|k| air_after(k, id)) {
                    return Some(x);
                }
            }
            _ => {}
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

    /// id のブロックの写し（群は中の並びを持つので扱わない。分岐した BS は口の先の並びごと写す）
    fn pick(&mut self, p: &Project, id: &str) -> Option<&mut Pick> {
        if let Some(i) = self.order.iter().position(|x| x == id) {
            return Some(&mut self.picks[i].1);
        }
        let b = find_block(&p.blocks, id)?;
        if matches!(b, Block::Group { .. }) {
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
            let mut b = serde_json::to_value(pk.out_block(&id)).ok()?;
            // 分岐した BS の要素は口の先の並びを持たない（組合せは並びで持つ）。口の先はそのまま
            if nested_bs(&before) {
                b["ports"] = a["ports"].clone();
            }
            let fields = changed(&a, &b)?;
            if !fields.is_empty() {
                out.push(DocOp::SetBlock { block: id, fields });
            }
        }
        Some(out)
    }
}

/// ブロックの JSON a から b への項目の差（id・中の並びを除く。消えた項目は null）
pub(crate) fn changed(a: &Value, b: &Value) -> Option<Map<String, Value>> {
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
    let mut ends: Option<Project> = None;
    for w in writes {
        match w {
            FaceWrite::Face { k, rel, key, value } => {
                let pk = ed.pick(p, ids.get(*k)?)?;
                if let Err(e) = pk.write_face(*rel, key, value.clone()) {
                    return Some(Err(e));
                }
            }
            // 要素の後の空気。状態を選んでいれば状態の値（名前の無い空気には「要素の id_air」の名前を付ける）。
            // 分岐した BS は経路が出る口の先の頭の空気
            FaceWrite::Gap { k, t } => {
                let id = ids.get(*k)?;
                if nested_bs(find_block(&p.blocks, id)?) {
                    match port_head_ops(p, id, state, *t)? {
                        Ok(o) => airs.extend(o),
                        Err(e) => return Some(Err(e)),
                    }
                } else {
                    airs.extend(air_ops(p, id, state, Some(*t))?);
                }
            }
            // 物体面・像面の面の値（物体面の厚さ＝物体距離は状態の系の値と絡むので前の当て方に回す）
            FaceWrite::End {
                image, j, fields, ..
            } if !fields.contains_key("t") => {
                let mut q = ends.take().unwrap_or_else(|| p.clone());
                let end = if *image {
                    lensbench_project::edit_spec::EndSurf::Image
                } else {
                    lensbench_project::edit_spec::EndSurf::Object
                };
                if let Err(e) = q.set_end_fields(end, *j, fields) {
                    return Some(Err(e));
                }
                ends = Some(q);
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
    if let Some(q) = ends {
        let mut f = Map::new();
        for (k, a, b) in [
            ("object", &p.object, &q.object),
            ("image", &p.image, &q.image),
        ] {
            if serde_json::to_value(a).ok()? != serde_json::to_value(b).ok()? {
                f.insert(k.into(), serde_json::to_value(b).ok()?);
            }
        }
        if !f.is_empty() {
            ops.push(DocOp::SetProject { fields: f });
        }
    }
    ops.extend(airs);
    Some(Ok(ops))
}

/// 面の表の値の変更の当て先 writes のうち、ブロックの操作にならないもの（物体面の厚さ＝物体距離、前の絞りの後の
/// 間隔、硝材の変更での要素の分け直し）を文書 p の写しに当てる（規則は組合せと同じ）。state は今の状態、sys_own は
/// 自分の系の値を使う状態、locked は要素がロックされているか。ほかの当て先なら None（[`face_ops`] で操作に）
pub fn face_doc(
    p: &Project,
    ids: &[String],
    state: Option<&str>,
    sys_own: &std::collections::BTreeSet<String>,
    locked: &dyn Fn(&str) -> bool,
    writes: &[FaceWrite],
) -> Option<Result<crate::sys_doc::SysDoc, String>> {
    use crate::sys_doc::SysDoc;
    use crate::sys_parts::SysHead;
    let mut sd = SysDoc::new(p, state, sys_own);
    let r = match writes {
        [FaceWrite::End {
            image,
            j,
            row_t,
            fields,
        }] if fields.contains_key("t") => {
            crate::combo::end_face::end_fields(&mut sd, *image, *j, *row_t, fields.clone())
        }
        [FaceWrite::StopGap(x)] => {
            sd.set_stop_gap(*x);
            Ok(())
        }
        [FaceWrite::Reshape { k, rel, glass }] => {
            let id = ids.get(*k).filter(|x| !x.is_empty())?;
            match crate::combo_reshape::reshape_doc(p, id, *rel, glass, locked(id))? {
                Ok(q) => {
                    sd = SysDoc::new(&q, state, sys_own);
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        _ => return None,
    };
    Some(r.map(|()| sd))
}

/// 要素 id の面 surface の値 fields の面の上書きを外す操作（変わらなければ空）。操作にできなければ None
pub fn drop_override(p: &Project, id: &str, surface: usize, fields: &[&str]) -> Option<Vec<DocOp>> {
    let mut ed = Edited::new();
    ed.pick(p, id)?.with_edits(|v| {
        v.retain(|e| !(e.surface == surface && fields.contains(&e.field.as_str())))
    });
    ed.ops()
}

/// 要素 id の後の空気に id を付ける操作（付いていれば無し）と空気の id。名前は「要素の id_air」で、ほかの id と
/// 重なれば `#2`… を付ける（組合せの `Combo::freeze_air` と同じ）。空気が無ければ置く。操作にできなければ None
pub fn name_air_ops(p: &Project, id: &str) -> Option<(Vec<DocOp>, String)> {
    let b = find_block(&p.blocks, id)?;
    if nested(b) {
        return None;
    }
    let (air, at) = air_after(&p.blocks, id)?;
    if air.is_none() && matches!(b, Block::Mirror { back: true, .. } | Block::Join { .. }) {
        return None;
    }
    if let Some(a) = air.filter(|a| !a.id().is_empty()) {
        return Some((Vec::new(), a.id().to_string()));
    }
    let v = serde_json::to_value(p).ok()?;
    let taken = lensbench_project::refs::ids(&v);
    let base = format!("{id}_air");
    let name = std::iter::once(base.clone())
        .chain((2..).map(|j| format!("{base}#{j}")))
        .find(|x| !taken.contains(x))?;
    let mut f = Map::new();
    f.insert("id".into(), Value::from(name.clone()));
    let op = DocOp::SetAir {
        after: Some(at.to_string()),
        fields: f,
    };
    Some((vec![op], name))
}

/// 要素 id の後の空気の厚さを t にする操作（None は状態 state の値をやめる）。state を選んでいれば状態の値に
/// （id の無い空気には「要素の id_air」の名前を付ける）。基本の値はやめられない。操作にできなければ None
pub fn air_ops(p: &Project, id: &str, state: Option<&str>, t: Option<f64>) -> Option<Vec<DocOp>> {
    let b = find_block(&p.blocks, id)?;
    if nested(b) {
        return None;
    }
    // id のある空気はそのブロックの項目、無い空気は前のブロックで指す（空気が無ければ置く）
    let (air, at) = air_after(&p.blocks, id)?;
    // 往路を戻る鏡・口へのつなぎの後には空気を置けない（並びの最後）
    if air.is_none() && matches!(b, Block::Mirror { back: true, .. } | Block::Join { .. }) {
        return None;
    }
    let air_id = air.map_or("", Block::id);
    let Some(n) = state else {
        let t = t?;
        return Some(vec![if air_id.is_empty() {
            DocOp::SetAir {
                after: Some(at.to_string()),
                fields: one("t", t),
            }
        } else {
            DocOp::SetBlock {
                block: air_id.to_string(),
                fields: one("t", t),
            }
        }]);
    };
    // 名前の無い空気は状態の値を持たない
    if air_id.is_empty() && t.is_none() {
        return Some(Vec::new());
    }
    let (mut ops, name) = name_air_ops(p, id)?;
    let mut f = Map::new();
    f.insert("t".into(), t.map_or(Value::Null, Value::from));
    ops.push(DocOp::SetState {
        state: n.to_string(),
        block: Some(name),
        fields: f,
    });
    Some(ops)
}

/// 分岐した BS id の後の間隔（面の表の BS の範囲の最後の間隔）を t にする操作: 経路（状態 state を選んでいればその
/// 状態の経路）が出る口の先の頭の空気。出る口の先で往路を戻って口 D へ出るなら D の先の頭の空気（表に出ている間隔。
/// 組合せは出る口の先に書いていた）。口の先の頭の空気は状態ごとの値を持たない
fn port_head_ops(
    p: &Project,
    id: &str,
    state: Option<&str>,
    t: f64,
) -> Option<Result<Vec<DocOp>, String>> {
    let q;
    let at = match state {
        Some(n) => {
            q = p.with_state(n).ok()?;
            &q
        }
        None => p,
    };
    let r = lensbench_project::rows::rows(at)
        .into_iter()
        .find(|r| r.id == id)?;
    let port = if r.back_to_d { 2 } else { r.port? };
    let e = crate::port_edit::PortEdit::Air {
        bs: id.to_string(),
        port,
        t,
    };
    crate::port_edit::port_ops(p, &e)
}

fn one(k: &str, v: f64) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert(k.into(), Value::from(v));
    m
}

#[cfg(feature = "combination")]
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
                    let Some((Some(b), _)) = air_after(&q.blocks, id) else {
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
                // 状態の値のうち、組合せが書いたまま持つ項目（要素の ON/OFF・空気の厚さ・群の移動）
                DocOp::SetState {
                    state,
                    block: Some(id),
                    fields,
                } if fields
                    .keys()
                    .all(|k| ["on", "t", "shift"].contains(&k.as_str()))
                    && self.state_ref(state).is_some() =>
                {
                    for (k, v) in fields {
                        self.set_state_item(state, id, k, Some(v.clone()).filter(|v| !v.is_null()));
                    }
                }
                // 状態（列）を足す・動かす・名前を変える・消す。組合せの見え方の値（コメント行・ピックアップの行）も
                DocOp::AddState { state, from, after } => {
                    if !self.add_state(state, from.as_deref()) {
                        return false;
                    }
                    if let Some(a) = after.as_deref().filter(|a| Some(*a) != from.as_deref()) {
                        self.place_state_after(state, a);
                    }
                }
                DocOp::MoveState { state, after } => match after {
                    Some(a) => self.place_state_after(state, a),
                    None => self.place_state_first(state),
                },
                DocOp::RenameState { state, to } => {
                    if self.rename_state(state, to).is_err() {
                        return false;
                    }
                    self.sys.beams = q.beams.clone();
                }
                DocOp::RemoveState { state } => self.remove_state(state),
                // 系の名前だけ（名前の欄は 1 文字ごとに当てるので、組合せを作り直さない）
                DocOp::SetProject { fields }
                    if fields.len() == 1 && fields.contains_key("name") =>
                {
                    self.name = q.name.clone();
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
pub(crate) fn path_to(blocks: &[Block], id: &str) -> Option<Vec<(String, String, bool, bool)>> {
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
        coordbrk: false,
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

/// 要素 before（id）の前に、平面 1 枚の面の並び（後の空気 0）を置く操作と、置いた要素の id（`S1` から空いている
/// 番号。組合せが付ける名前と同じ）。before が群の先頭なら群の前に置く（組合せの群は行の範囲で、先頭の前に足した
/// 要素は群に入らない）。BS の口の先頭なら口の中
pub fn plane_ops(p: &Project, before: &str) -> Option<(Vec<DocOp>, String)> {
    let path = path_to(&p.blocks, before)?;
    let mut i = path.len() - 1;
    while i > 0 && path[i].2 && !path[i].0.contains('/') {
        i -= 1;
    }
    let before = path[i].1.as_str();
    let (block, id) = new_plane(p)?;
    let air = crate::combo::Air::new(0.0).block();
    let at = |b: Block| DocOp::InsertBlock {
        block: Box::new(b),
        after: None,
        before: Some(before.to_string()),
        into: None,
    };
    Some((vec![at(block), at(air)], id))
}

/// 平面 1 枚の面の並びのブロックと id（`S1` から空いている番号。組合せが付ける名前と同じ）
fn new_plane(p: &Project) -> Option<(Block, String)> {
    let v = serde_json::to_value(p).ok()?;
    let taken = lensbench_project::refs::ids(&v);
    let base = crate::combo::ElemKind::Surfaces.prefix();
    let id = (1..)
        .map(|k| format!("{base}{k}"))
        .find(|id| !taken.contains(id))?;
    Some((
        Pick::new(crate::combo::ElemKind::Surfaces).out_block(&id),
        id,
    ))
}

/// 経路の最後の要素の後（像面の前）に、平面 1 枚の面の並び（後の空気 0）を置く操作と id（組合せの
/// `insert_plane(経路の数)`）。最後の要素の後の空気はそのままで、置いた面が像面の前の最後の面になる。最後が往路を
/// 戻る鏡・合流なら、その前に置く。最後が分岐した BS なら今の経路の口の先に置く。要素が無ければ None
pub fn plane_end_ops(p: &Project) -> Option<(Vec<DocOp>, String)> {
    let last = lensbench_project::rows::rows(p).pop()?;
    if matches!(
        last.block,
        Block::Mirror { back: true, .. } | Block::Join { .. }
    ) {
        return plane_ops(p, &last.id);
    }
    let key = match (&last.block, last.port) {
        (Block::Splitter { spec, .. }, Some(port)) if !spec.ports.is_empty() => {
            format!("{}/{}", last.id, ["b", "c"][port.min(1)])
        }
        _ => crate::row_list::home(p, &last.id)?.0,
    };
    let (block, id) = new_plane(p)?;
    let mut rows = crate::row_list::rows_at(p, &key)?;
    rows.items.push(crate::row_list::Item {
        block,
        airs: vec![crate::combo::Air::new(0.0).block()],
    });
    let q = crate::row_list::with_rows(p, &key, &rows)?;
    Some((lensbench_project::doc_ops::diff(p, &q).ok()?, id))
}

/// 面の並び id（1 面）を外す操作（組合せの `remove_plane`）: 面の厚さと後の空気を、組合せの並びの前の行の後の空気
/// （状態ごとの値にも）か、最初の行なら並びの頭の空気（前の絞りの後・BS の口の先の頭・最初の空気）に足し、要素を後の
/// 空気ごと外す（群の端なら行の並びで、[`crate::row_list::remove_ops`]）。外せなければ理由の誤り。面の並びでなければ None
pub fn remove_plane_ops(p: &Project, id: &str) -> Option<Result<Vec<DocOp>, String>> {
    use crate::i18n::tr;
    let v = serde_json::to_value(p).ok()?;
    let list = list_of(&p.blocks, id)?;
    let i = list.iter().position(|b| b.id() == id)?;
    let Block::Surfaces {
        surfaces,
        place,
        faces,
        ..
    } = &list[i]
    else {
        return None;
    };
    let locked = v
        .pointer("/gui/view/locked")
        .and_then(Value::as_array)
        .is_some_and(|l| l.iter().any(|x| x.as_str() == Some(id)));
    if locked {
        return Some(Err(tr("A locked element cannot be changed").into()));
    }
    // ほかの要素の面の操作・大域座標の基準が指している、自分に面の操作がある
    let names = |o: &Value| {
        let mut hit = false;
        let mut stack = vec![o];
        while let Some(x) = stack.pop() {
            match x {
                Value::Object(m) => {
                    hit |= m.get("block").and_then(Value::as_str) == Some(id);
                    stack.extend(m.values());
                }
                Value::Array(a) => stack.extend(a),
                _ => {}
            }
        }
        hit
    };
    let mut referred = v.get("glrs").is_some_and(names);
    let mut stack: Vec<&Value> = vec![&v["blocks"]];
    while let Some(x) = stack.pop() {
        match x {
            Value::Object(m) => {
                referred |= m.get("surface_ops").is_some_and(names);
                stack.extend(
                    m.iter()
                        .filter(|(k, _)| *k != "surface_ops")
                        .map(|(_, y)| y),
                );
            }
            Value::Array(a) => stack.extend(a),
            _ => {}
        }
    }
    if referred || !faces.surface_ops.is_empty() {
        return Some(Err(tr(
            "This surface has a stop, solve or pickup; remove them first",
        )
        .into()));
    }
    let in_state = |k: &str| {
        p.states
            .iter()
            .any(|s| s.set.get(id).is_some_and(|m| m.get(k).is_some()))
    };
    if !place.on || in_state("on") || in_state("surface_edits") || in_state("stop") {
        return Some(Err(tr(
            "This surface list is turned off in some states, so it cannot be removed",
        )
        .into()));
    }
    use crate::row_list::{home, rows_at};
    let (key, _) = home(p, id)?;
    let rows = rows_at(p, &key)?;
    let k = rows.find(id)?;
    let air_t = |b: &Block| match b {
        Block::Air { t, .. } => *t,
        _ => 0.0,
    };
    let rows_t = surfaces.iter().map(|s| s.t).sum::<f64>();
    let airs = &rows.items[k].airs;
    let gap = rows_t + airs.iter().map(air_t).sum::<f64>();
    // 足す先の空気: 前の行の後の空気、最初の行なら並びの頭の空気（どちらも無ければ足す）
    let before: Option<&Block> = match k.checked_sub(1) {
        Some(j) => rows.items[j].airs.first(),
        None => rows.lead.iter().find(|b| matches!(b, Block::Air { .. })),
    };
    let mut to = before.map(|b| b.id().to_string()).unwrap_or_default();
    // 前の行の後の空気に id が無ければ、状態の値を持てるよう「前の要素の id_air」を付ける（組合せの freeze_air と同じ）
    let mut named: Option<String> = None;
    let state_t = |s: &lensbench_project::State, a: &Block| {
        s.set
            .get(a.id())
            .filter(|_| !a.id().is_empty())
            .and_then(|m| m.get("t"))
            .and_then(Value::as_f64)
    };
    let mut sets = Vec::new();
    for s in &p.states {
        let own = airs.iter().any(|a| state_t(s, a).is_some());
        let at = before.and_then(|b| state_t(s, b));
        if !own && at.is_none() {
            continue;
        }
        if to.is_empty() && k > 0 {
            let taken = lensbench_project::refs::ids(&v);
            let base = format!("{}_air", rows.items[k - 1].block.id());
            let name = std::iter::once(base.clone())
                .chain((2..).map(|j| format!("{base}#{j}")))
                .find(|x| !taken.contains(x))?;
            to.clone_from(&name);
            named = Some(name);
        }
        if to.is_empty() {
            return Some(Err(tr(
                "This surface list has spacings for states, and the spacing before it cannot hold them, so it cannot be removed",
            )
            .into()));
        }
        let base = before.map_or(0.0, air_t);
        let mine: f64 = airs.iter().map(|a| state_t(s, a).unwrap_or(air_t(a))).sum();
        sets.push(DocOp::SetState {
            state: s.name.clone(),
            block: Some(to.clone()),
            fields: Map::from_iter([(
                "t".to_string(),
                Value::from(at.unwrap_or(base) + rows_t + mine),
            )]),
        });
    }
    let mut ops = crate::row_list::remove_ops(p, id, |r, k| {
        let add = |b: &mut Block| {
            if let Block::Air { t, .. } = b {
                *t += gap;
            }
        };
        match k.checked_sub(1) {
            Some(j) => {
                if r.items[j].airs.is_empty() {
                    r.items[j].airs.push(crate::combo::Air::new(0.0).block());
                }
                let a = &mut r.items[j].airs[0];
                add(a);
                if let (Some(n), Block::Air { id, .. }) = (named, a) {
                    *id = n;
                }
            }
            None => match r.lead.iter_mut().find(|b| matches!(b, Block::Air { .. })) {
                Some(a) => add(a),
                None => r.lead.push(crate::combo::Air::new(gap).block()),
            },
        }
    })?;
    ops.extend(sets);
    Some(Ok(ops))
}

/// 系の絞りを要素 id の面 i にする（None なら面の絞りをやめる）操作: 絞りの面を持つブロックの `stop` を消し、id に
/// `stop` を書く。前の絞り（先頭の id の無い絞り）が出入りするとき（前の絞りがあるのに面を絞りにする、面の絞りを
/// やめると絞りが無くなる）は `set_lead` で外す・置く（後の空気は先頭の空気と入れ替わるので、物体から最初の要素までの
/// 長さは変わらない。置く絞りの半径は開口が EPD なら入射瞳の半径、ほかは既定）。id の無いブロックの面が絞りなら None
pub fn stop_ops(p: &Project, at: Option<(&str, usize)>) -> Option<Vec<DocOp>> {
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
    let lead = matches!(p.blocks.first(), Some(Block::Stop { id, .. }) if id.is_empty());
    let mut stops = Vec::new();
    let mut elem_stop = false;
    walk(&p.blocks, &mut |b| {
        if b.faces().and_then(|f| f.stop).is_some() {
            stops.push(b.id().to_string());
        }
        elem_stop |= matches!(b, Block::Stop { id, .. } if !id.is_empty());
    });
    if stops.iter().any(String::is_empty) {
        return None;
    }
    let set = |v: Value| Map::from_iter([("stop".to_string(), v)]);
    let mut ops: Vec<DocOp> = stops
        .into_iter()
        .filter(|id| at.is_none_or(|(a, _)| a != id))
        .map(|id| DocOp::SetBlock {
            block: id,
            fields: set(Value::Null),
        })
        .collect();
    if let Some((id, i)) = at {
        find_block(&p.blocks, id)?.faces()?;
        ops.push(DocOp::SetBlock {
            block: id.to_string(),
            fields: set(Value::from(i)),
        });
        if lead {
            ops.push(DocOp::SetLead { stop: None });
        }
    } else if !elem_stop && !lead {
        let semi = match p.aperture.kind {
            crate::sysset::ApertureKind::Epd => p.aperture.value / 2.0,
            _ => crate::combo::STOP_SEMI,
        };
        let stop =
            serde_json::from_value(serde_json::json!({ "type": "stop", "semi": semi })).ok()?;
        ops.push(DocOp::SetLead {
            stop: Some(Box::new(stop)),
        });
    }
    Some(ops)
}

/// serve の write_back の返事（`blocks` の各ブロックの `faces` の `surface_edits`・`surface_ops`）を、同じ id の
/// 要素の面の上書き・操作にする操作（中身に書ける値は中身へ）。固定した要素は変えず、返す真偽値を true に
pub fn write_back_ops(p: &Project, v: &Value) -> Result<(Vec<DocOp>, bool), String> {
    let locked: Vec<&str> = p
        .gui
        .as_ref()
        .and_then(|g| g.pointer("/view/locked"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut ed = Edited::new();
    let mut hit_locked = false;
    for b in v["blocks"].as_array().into_iter().flatten() {
        let Some(id) = b["id"].as_str().filter(|id| !id.is_empty()) else {
            continue;
        };
        let Some(pk) = ed.pick(p, id) else { continue };
        if locked.contains(&id) {
            hit_locked = true;
            continue;
        }
        let f = &b["faces"];
        let ops: Vec<lensbench_project::SurfaceOp> = match f.get("surface_ops") {
            Some(x) => serde_json::from_value(x.clone()).map_err(|e| e.to_string())?,
            None => Vec::new(),
        };
        let mut edits = Vec::new();
        for e in f["surface_edits"].as_array().into_iter().flatten() {
            for (surface, field, value) in crate::combo_tree::edit_items(e)? {
                edits.push(crate::combo::SurfEdit {
                    surface,
                    field,
                    value,
                });
            }
        }
        // 上書きは面ごとにまとめて返るので、並びだけ違うなら今のままに
        let key = |e: &crate::combo::SurfEdit| (e.surface, e.field.clone(), e.value.to_string());
        let mut a: Vec<_> = pk.edits().iter().map(key).collect();
        let mut bb: Vec<_> = edits.iter().map(key).collect();
        a.sort();
        bb.sort();
        let mut moved = false;
        if a != bb {
            pk.set_edits(&edits);
            moved = true;
        }
        if let Some(o) = pk.ops_mut().filter(|o| **o != ops) {
            *o = ops;
            moved = true;
        }
        if moved {
            pk.bake_edits();
        }
    }
    let ops = ed
        .ops()
        .ok_or_else(|| crate::i18n::tr("The element can't be written back").to_string())?;
    Ok((ops, hit_locked))
}

/// 要素 id を後の空気ごと外す操作（組合せの `remove_chain` と同じ。分岐した BS は分岐ごと）。id が無いときは None。
/// 外すと系の絞りが無くなるときは前の絞りを置く（[`stop_ops`] と同じ既定の値）
pub fn remove_elem_ops(p: &Project, id: &str) -> Option<Vec<DocOp>> {
    let b = find_block(&p.blocks, id)?;
    // 群の端の要素: 組合せでは群は行の範囲で、群の後の空気は群の最後の要素の後の空気なので、組合せに当てる
    let path = path_to(&p.blocks, id)?;
    let (at, _, first, last) = path.last()?;
    let edge = !at.is_empty() && !at.contains('/') && (*first || *last);
    let remove = || match edge {
        true => crate::row_list::remove_ops(p, id, |_, _| {}),
        false => Some(vec![DocOp::RemoveBlock {
            block: id.to_string(),
            air: true,
        }]),
    };
    let holds_stop =
        |x: &Block| matches!(x, Block::Stop { .. }) || x.faces().and_then(|f| f.stop).is_some();
    if holds_stop(b) {
        let mut others = false;
        let mut stack: Vec<&Block> = p.blocks.iter().collect();
        while let Some(x) = stack.pop() {
            if x.id() == id {
                continue;
            }
            others |= holds_stop(x);
            match x {
                Block::Group { blocks, .. } => stack.extend(blocks),
                Block::Splitter { spec, .. } => stack.extend(
                    spec.ports
                        .b
                        .iter()
                        .chain(&spec.ports.c)
                        .chain(&spec.ports.d),
                ),
                _ => {}
            }
        }
        if !others {
            let mut ops = remove()?;
            let q = lensbench_project::doc_ops::apply(p, &ops).ok()?;
            ops.extend(stop_ops(&q, None)?);
            return Some(ops);
        }
    }
    remove()
}

/// 要素 id を同じ並びの前（dir < 0）・後の要素と、後の空気ごと入れ替える操作（組合せの `swap_chain` と同じ）。
/// 群は組合せでは行の範囲なので、群の中の要素・群と隣り合う要素は行の並びで入れ替える（群の端の要素は隣の行と群を
/// 入れ替わる、[`crate::row_list`]）。入れ替えられなければ（並びの端、分岐した BS）None
pub fn swap_ops(p: &Project, id: &str, dir: i32) -> Option<Vec<DocOp>> {
    let in_group = path_to(&p.blocks, id)
        .and_then(|q| q.last().cloned())
        .is_some_and(|(at, ..)| !at.is_empty() && !at.contains('/'));
    let list = list_of(&p.blocks, id)?;
    let elems: Vec<&Block> = list
        .iter()
        .filter(|b| !matches!(b, Block::Air { .. }))
        .collect();
    let i = elems.iter().position(|b| b.id() == id)?;
    let j = if dir < 0 {
        i.checked_sub(1)
    } else {
        Some(i + 1)
    };
    let next = j.and_then(|j| elems.get(j));
    let group = |x: &Block| matches!(x, Block::Group { .. });
    if in_group || next.is_some_and(|b| group(b)) {
        return crate::row_list::swap_rows_ops(p, id, dir);
    }
    let j = j?;
    let (a, b) = (elems[i.min(j)], *elems.get(i.max(j))?);
    // id の無いブロック（前の絞り）とは入れ替えない
    if nested_bs(a) || nested_bs(b) || a.id().is_empty() || b.id().is_empty() {
        return None;
    }
    // 後ろの要素を前の要素の前へ
    Some(vec![DocOp::MoveBlock {
        block: b.id().to_string(),
        after: None,
        before: Some(a.id().to_string()),
        into: None,
        air: true,
    }])
}

/// 要素 id を裏返す・戻す操作（変わらなければ空）。操作にできなければ None
pub fn reverse_ops(p: &Project, id: &str, on: bool) -> Option<Vec<DocOp>> {
    let mut ed = Edited::new();
    ed.pick(p, id)?.set_reversed(on);
    ed.ops()
}

/// 要素 id の ON/OFF を on にする操作。state を選んでいれば状態の値（None はやめる）、でなければ基本の値（None は
/// 何もしない）。ON/OFF の無い種類・操作にできなければ None
pub fn on_ops(p: &Project, id: &str, state: Option<&str>, on: Option<bool>) -> Option<Vec<DocOp>> {
    let b = find_block(&p.blocks, id)?;
    if !crate::row_view::kind(b).has_on() {
        return None;
    }
    // 状態の値はブロックの id に書く（口の先に要素を持つ BS も）。基本の値は要素の写しに書く
    let Some(n) = state else {
        if nested(b) {
            return None;
        }
        let mut ed = Edited::new();
        ed.pick(p, id)?.set_on(on?);
        return ed.ops();
    };
    let mut f = Map::new();
    f.insert("on".into(), on.map_or(Value::Null, Value::from));
    Some(vec![DocOp::SetState {
        state: n.to_string(),
        block: Some(id.to_string()),
        fields: f,
    }])
}
