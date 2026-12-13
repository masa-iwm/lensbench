//! 組合せの窓の図とキーの編集（寸法・光軸に沿って動かす・偏心と傾き・反転・BS の反射の向き・消す・ドラッグ）を、文書
//! （[`Project`]）の操作にする。要素は経路に沿った行の番号（[`lensbench_project::rows`]、組合せの経路と同じ）で指す

use lensbench_project::doc_ops::{apply, DocOp};
use lensbench_project::rows::{self, Row};
use lensbench_project::{Block, Project};
use serde_json::Map;

use crate::combo::{Combo, ElemKind, Pick};
use crate::combo_tree::Gap;
use crate::doc_edit::{air_ops, nested, path_to, remove_elem_ops, reverse_ops, swap_ops};
use crate::elem_doc::ElemDoc;

/// 図・キーの編集 1 つ
#[derive(Debug, Clone, PartialEq)]
pub enum FigEdit {
    /// 行 k の後の間隔を t に（None は前の絞りから最初の要素まで）
    Gap { k: Option<usize>, t: f64 },
    /// 行 k を光軸に沿って d mm 動かす（前の間隔に足し、後の間隔から引く）
    Shift { k: usize, d: f64 },
    /// 行 k の図の縦の偏心 d mm と傾き a°（vert は縦の偏心の番号、xz は xz 面の図）
    Nudge {
        k: usize,
        vert: usize,
        xz: bool,
        d: f64,
        a: f64,
    },
    /// 行 k の反転を変える
    Reverse(usize),
    /// 行 k の BS の反射の向きを変える
    Flip(usize),
    /// 行 k を消す
    Remove(usize),
    /// 行 k を、前の間隔が from.0・後の間隔が from.1 だった所から光軸に沿って d mm 動かした所に置く（図の
    /// ドラッグ。始めの値から毎回置き直す。前の絞りの後の間隔は 0 で止める）
    Drag { k: usize, from: Gaps, d: f64 },
    /// 行 k の偏心 vert を、始めの値 from から d mm 動かした所に置く（図の Shift＋ドラッグ。開口・遮蔽は面の
    /// 開口の偏心）
    Decenter {
        k: usize,
        vert: usize,
        from: f64,
        d: f64,
    },
    /// 行 k を同じ並びの前（dir < 0）・後の要素と、後の空気ごと入れ替える（図の下の ◀ ▶）
    Swap { k: usize, dir: i32 },
    /// 行 at の前（at が行の数以上なら最後の行の後）に要素 pick を後の空気 air で差し込む。split なら前の空気を
    /// 半分ずつ分ける（＋足す・カタログの行を落とす）
    Insert {
        at: usize,
        pick: Box<Pick>,
        air: f64,
        split: bool,
    },
    /// 前の絞り（先頭の id の無い絞り）を、後の空気ごと先頭の要素にする
    MakeStop,
}

/// 行の前と後の間隔（無い側は None）
pub type Gaps = (Option<f64>, Option<f64>);

/// 間隔の当て先: 行の後の空気か前の絞りの後の空気
enum At {
    Row(usize),
    Stop,
}

/// 編集 e を文書 p の操作にする（状態 state を選んでいればその状態の値）。操作にできない形（BS の口の先の頭の
/// 空気など）は None
pub fn fig_ops(
    p: &Project,
    state: Option<&str>,
    e: &FigEdit,
) -> Option<Result<Vec<DocOp>, String>> {
    let rs = rows::rows(p);
    let id = |k: usize| rs.get(k).map(|r| r.id.as_str()).filter(|x| !x.is_empty());
    match e {
        FigEdit::Gap { k: None, t } => stop_gap(p, *t),
        FigEdit::Gap { k: Some(k), t } => gap(p, &rs, state, &At::Row(*k), *t),
        FigEdit::Shift { k, d } => {
            let before = before_of(p, &rs, *k)?;
            let after = after_of(&rs, *k)?;
            let mut q = p.clone();
            let mut ops = Vec::new();
            if let Some(b) = before {
                let v = gap_val(&q, &rs, state, &b)?;
                let v = match b {
                    At::Stop => (v + d).max(0.0),
                    At::Row(_) => v + d,
                };
                let more = match gap(&q, &rs, state, &b, v)? {
                    Ok(o) => o,
                    Err(e) => return Some(Err(e)),
                };
                q = apply(&q, &more).ok()?;
                ops.extend(more);
            }
            if let Some(a) = after {
                let v = gap_val(&q, &rs, state, &a)? - d;
                let more = match gap(&q, &rs, state, &a, v)? {
                    Ok(o) => o,
                    Err(e) => return Some(Err(e)),
                };
                ops.extend(more);
            }
            Some(Ok(ops))
        }
        FigEdit::Nudge { k, vert, xz, d, a } => {
            let d0 = ElemDoc::read(p, state, id(*k)?)?;
            let mut x = d0.clone();
            if x.pick.kind() == ElemKind::Aperture {
                // 開口・遮蔽の偏心は面の開口の値（状態ごとには変えない。傾きは無い）
                let mut dec = x.pick.ap_dec();
                dec[*vert] += d;
                let (ap, semi) = (x.pick.ap(), x.pick.ap_semi());
                x.pick.set_ap(ap, semi, dec);
                return Some(x.ops(&d0, p, None));
            }
            let pl = &mut x.es.place;
            if *a != 0.0 {
                if *xz {
                    pl.tilt[1] -= a;
                } else {
                    pl.tilt[0] += a;
                }
            }
            if *d != 0.0 {
                pl.decenter[*vert] += d;
            }
            Some(x.ops(&d0, p, state))
        }
        FigEdit::Reverse(k) => {
            let d0 = ElemDoc::read(p, state, id(*k)?)?;
            reverse_ops(p, &d0.id, !d0.pick.reversed()).map(Ok)
        }
        FigEdit::Flip(k) => {
            let d0 = ElemDoc::read(p, state, id(*k)?)?;
            let mut x = d0.clone();
            x.pick.edit_bs(|b| b.bs_flip = !b.bs_flip);
            Some(x.ops(&d0, p, state))
        }
        FigEdit::Remove(k) => remove_elem_ops(p, id(*k)?).map(Ok),
        FigEdit::Drag { k, from, d } => {
            let mut q = p.clone();
            let mut ops = Vec::new();
            if let (Some(b), Some(v)) = (before_of(p, &rs, *k)?, from.0) {
                let v = match b {
                    At::Stop => (v + d).max(0.0),
                    At::Row(_) => v + d,
                };
                let more = match gap(&q, &rs, state, &b, v)? {
                    Ok(o) => o,
                    Err(e) => return Some(Err(e)),
                };
                q = apply(&q, &more).ok()?;
                ops.extend(more);
            }
            if let (Some(a), Some(v)) = (after_of(&rs, *k)?, from.1) {
                let more = match gap(&q, &rs, state, &a, v - d)? {
                    Ok(o) => o,
                    Err(e) => return Some(Err(e)),
                };
                ops.extend(more);
            }
            Some(Ok(ops))
        }
        FigEdit::Decenter { k, vert, from, d } => {
            let d0 = ElemDoc::read(p, state, id(*k)?)?;
            let mut x = d0.clone();
            if x.pick.kind() == ElemKind::Aperture {
                let mut dec = x.pick.ap_dec();
                dec[*vert] = from + d;
                let (ap, semi) = (x.pick.ap(), x.pick.ap_semi());
                x.pick.set_ap(ap, semi, dec);
                return Some(x.ops(&d0, p, None));
            }
            x.es.place.decenter[*vert] = from + d;
            Some(x.ops(&d0, p, state))
        }
        FigEdit::Swap { k, dir } => swap_ops(p, id(*k)?, *dir).map(Ok),
        FigEdit::Insert {
            at,
            pick,
            air,
            split,
        } => insert_ops(p, &rs, state, *at, pick, *air, *split),
        FigEdit::MakeStop => make_stop_ops(p).map(Ok),
    }
}

/// 要素 pick に付ける id（文書に無い最初の `L1`・`L2`…、カタログの品は型番・`型番#2`…。組合せの `ids_all` と同じ）
pub fn new_id(p: &Project, pick: &Pick) -> String {
    let mut taken = std::collections::BTreeSet::new();
    fn walk<'x>(bs: &'x [Block], out: &mut std::collections::BTreeSet<&'x str>) {
        for b in bs {
            out.insert(b.id());
            match b {
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, out);
                    }
                }
                _ => {}
            }
        }
    }
    walk(&p.blocks, &mut taken);
    let catalog = pick.kind() == ElemKind::Catalog;
    let base = if catalog && !pick.part_no().is_empty() {
        pick.part_no().to_string()
    } else {
        pick.kind().prefix().to_string()
    };
    let at = |k: usize| match (catalog, k) {
        (false, _) => format!("{base}{k}"),
        (true, 1) => base.clone(),
        (true, _) => format!("{base}#{k}"),
    };
    (1..)
        .map(at)
        .find(|id| !taken.contains(id.as_str()))
        .expect("id")
}

/// 行 at の前に pick を差し込む操作（[`FigEdit::Insert`]、組合せの `insert_chain_with` と同じ）。足した要素は群の
/// 外（群の頭の前・群の後ろ）。群の途中・BS の口の先の頭・口の先の並びの最後は操作にしない（None）
fn insert_ops(
    p: &Project,
    rs: &[Row],
    state: Option<&str>,
    at: usize,
    pick: &Pick,
    air: f64,
    split: bool,
) -> Option<Result<Vec<DocOp>, String>> {
    let n = rs.len();
    let mut at = at.min(n);
    // 往路を戻る鏡の後ろには置けない（鏡の前、腕の中へ）
    if at == n && n > 0 && after_of(rs, n - 1)?.is_none() {
        at -= 1;
    }
    let id = new_id(p, pick);
    let block = Box::new(pick.out_block(&id));
    let mut ops = Vec::new();
    let mut new_air = air;
    let before = if at < n {
        // 前の空気を分ける（前の絞りの後の空気は分けない。BS の口の先の頭の空気は操作にしない）
        if split && at > 0 {
            if let Some(b) = before_of(p, rs, at)? {
                let half = gap_val(p, rs, state, &b)? / 2.0;
                match gap(p, rs, state, &b, half)? {
                    Ok(o) => ops.extend(o),
                    Err(e) => return Some(Err(e)),
                }
                new_air = half;
            }
        }
        // 群の頭なら群の前へ（群の途中は操作にしない）。道の段は（入っている並び, id, 並びの頭か, 最後か）
        let path = path_to(&p.blocks, &rs[at].id)?;
        let mut cur = path.len() - 1;
        while !path[cur].0.is_empty() && !path[cur].0.contains('/') {
            if !path[cur].2 {
                return None;
            }
            cur -= 1;
        }
        Some(path[cur].1.clone())
    } else if n == 0 {
        before_detector(p)?
    } else {
        // 最後の行の後: 最上位の並びの最後（群の最後なら群の後ろ、検出器の前）。分岐した BS の後・口の先の並びの最後は操作に
        // しない
        let last = &rs[n - 1];
        if nested(&last.block) {
            return None;
        }
        let path = path_to(&p.blocks, &last.id)?;
        if path.iter().any(|x| x.0.contains('/')) || !path.iter().skip(1).all(|x| x.3) {
            return None;
        }
        before_detector(p)?
    };
    ops.push(DocOp::InsertBlock {
        block,
        after: None,
        before,
        into: None,
    });
    let mut f = Map::new();
    f.insert("t".into(), new_air.into());
    ops.push(DocOp::SetAir {
        after: Some(id),
        fields: f,
    });
    Some(Ok(ops))
}

/// 最上位の並びの最後に足すときの置き場: 検出器（最後のブロック）があればその前（id の無い検出器は None）
fn before_detector(p: &Project) -> Option<Option<String>> {
    match p.blocks.last() {
        Some(Block::Detector(d)) if d.id.is_empty() => None,
        Some(Block::Detector(d)) => Some(Some(d.id.clone())),
        _ => Some(None),
    }
}

/// 前の絞りを、後の空気ごと先頭の要素にする操作（[`FigEdit::MakeStop`]）。前の絞りが無ければ None
fn make_stop_ops(p: &Project) -> Option<Vec<DocOp>> {
    if !rows::lead_stop(p) {
        return None;
    }
    let mut blocks = p.blocks.clone();
    let id = new_id(p, &Pick::new(ElemKind::Stop));
    *blocks[0].id_mut() = id;
    Some(vec![DocOp::ReplaceBlocks { blocks }])
}

/// 行の後の間隔が要素の後の空気（往路を戻る鏡・合流は None で間隔なし、分岐した BS の口の先の頭の空気は操作に
/// しない）
fn after_of(rs: &[Row], k: usize) -> Option<Option<At>> {
    let r = rs.get(k)?;
    match &r.block {
        b if nested(b) => None,
        Block::Mirror { back: true, .. } | Block::Join { .. } => Some(None),
        _ => Some(Some(At::Row(k))),
    }
}

/// 行の前の間隔（最初の行は前の絞りの後、BS の口 D の先の頭は操作にしない）
fn before_of(p: &Project, rs: &[Row], k: usize) -> Option<Option<At>> {
    if k == 0 {
        return Some(rows::lead_stop(p).then_some(At::Stop));
    }
    if rs.get(k)?.lead.is_some() {
        return None;
    }
    after_of(rs, k - 1)
}

/// 間隔の今の値（状態の値）
fn gap_val(p: &Project, rs: &[Row], state: Option<&str>, at: &At) -> Option<f64> {
    match at {
        At::Stop => match p.blocks.get(1) {
            Some(Block::Air { t, .. }) => Some(*t),
            _ => None,
        },
        At::Row(k) => {
            let id = rs.get(*k).map(|r| r.id.as_str())?;
            Some(ElemDoc::read(p, state, id)?.air)
        }
    }
}

/// 間隔を t にする操作
fn gap(
    p: &Project,
    rs: &[Row],
    state: Option<&str>,
    at: &At,
    t: f64,
) -> Option<Result<Vec<DocOp>, String>> {
    match at {
        At::Stop => stop_gap(p, t),
        At::Row(k) => {
            let r = rs.get(*k)?;
            if r.id.is_empty() || after_of(rs, *k)?.is_none() {
                return None;
            }
            air_ops(p, &r.id, state, Some(t)).map(Ok)
        }
    }
}

/// 前の絞りの後の空気を t にする操作
fn stop_gap(p: &Project, t: f64) -> Option<Result<Vec<DocOp>, String>> {
    if !rows::lead_stop(p) || !matches!(p.blocks.get(1), Some(Block::Air { .. })) {
        return None;
    }
    let mut f = Map::new();
    f.insert("t".into(), t.into());
    Some(Ok(vec![DocOp::SetAir {
        after: None,
        fields: f,
    }]))
}

/// 図の縦の偏心 d と傾き a を組合せに足す（GUI の `View::nudge` と同じ）
fn nudge(c: &mut Combo, k: usize, vert: usize, xz: bool, d: f64, a: f64) {
    let Some(l) = c.chain().get(k).map(|s| s.loc.clone()) else {
        return;
    };
    let st = c.active_state().map(str::to_string);
    let Some(p) = c.get_mut(&l) else {
        return;
    };
    if p.kind() == ElemKind::Aperture {
        let mut dec = p.ap_dec();
        dec[vert] += d;
        p.set_ap(p.ap(), p.ap_semi(), dec);
        return;
    }
    let mut pl = c.place_in(&l, st.as_deref());
    if a != 0.0 {
        if xz {
            pl.tilt[1] -= a;
        } else {
            pl.tilt[0] += a;
        }
    }
    if d != 0.0 {
        pl.decenter[vert] += d;
    }
    c.set_place(&l, st.as_deref(), pl);
}

/// 組合せの写しに同じ編集を当てる（操作にできない形の前の当て方。5d-3 で消す）
pub fn fig_on_combo(c: &mut Combo, e: &FigEdit) {
    match e {
        FigEdit::Gap { k: None, t } => *c.stop_gap_mut() = *t,
        FigEdit::Gap { k: Some(k), t } => {
            if let Some(mut v) = c.gap_after(*k) {
                *v = *t;
            }
        }
        FigEdit::Shift { k, d } => c.shift(*k, *d),
        FigEdit::Nudge { k, vert, xz, d, a } => nudge(c, *k, *vert, *xz, *d, *a),
        FigEdit::Reverse(k) => {
            if let Some(p) = c.el_mut(*k) {
                let r = p.reversed();
                p.set_reversed(!r);
            }
        }
        FigEdit::Flip(k) => {
            if let Some(p) = c.el_mut(*k) {
                p.edit_bs(|b| b.bs_flip = !b.bs_flip);
            }
        }
        FigEdit::Remove(k) => c.remove_chain(*k),
        FigEdit::Drag { k, from, d } => {
            let Some(s) = c.chain().get(*k).cloned() else {
                return;
            };
            if let (Some(g), Some(v0)) = (&s.before, from.0) {
                if let Some(mut v) = c.gap(g) {
                    *v = if *g == Gap::Stop {
                        (v0 + d).max(0.0)
                    } else {
                        v0 + d
                    };
                }
            }
            if let (Some(g), Some(v0)) = (&s.after, from.1) {
                if let Some(mut v) = c.gap(g) {
                    *v = v0 - d;
                }
            }
        }
        FigEdit::Swap { k, dir } => {
            c.swap_chain(*k, *dir);
        }
        FigEdit::Insert {
            at,
            pick,
            air,
            split,
        } => {
            c.insert_chain_with(*at, (**pick).clone(), *air, *split);
        }
        FigEdit::MakeStop => {
            c.make_stop_element();
        }
        FigEdit::Decenter { k, vert, from, d } => {
            let Some(l) = c.chain().get(*k).map(|s| s.loc.clone()) else {
                return;
            };
            let st = c.active_state().map(str::to_string);
            let Some(p) = c.get_mut(&l) else {
                return;
            };
            if p.kind() == ElemKind::Aperture {
                let mut dec = p.ap_dec();
                dec[*vert] = from + d;
                p.set_ap(p.ap(), p.ap_semi(), dec);
                return;
            }
            let mut pl = c.place_in(&l, st.as_deref());
            pl.decenter[*vert] = from + d;
            c.set_place(&l, st.as_deref(), pl);
        }
    }
}

/// 図のドラッグの始めの値: 行 k の前と後の間隔（[`FigEdit::Drag`] の from）と、偏心 vert（[`FigEdit::Decenter`]
/// の from。開口・遮蔽は面の開口の偏心）
pub fn drag_from(c: &Combo, k: usize, vert: usize) -> Option<(Gaps, f64)> {
    let s = c.chain().get(k)?.clone();
    let gaps = (
        s.before.as_ref().and_then(|g| c.gap_val(g)),
        s.after.as_ref().and_then(|g| c.gap_val(g)),
    );
    let p = c.get(&s.loc)?;
    let dec = if p.kind() == ElemKind::Aperture {
        p.ap_dec()[vert]
    } else {
        c.place_in(&s.loc, c.active_state()).decenter[vert]
    };
    Some((gaps, dec))
}
