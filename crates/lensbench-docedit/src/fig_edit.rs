//! 組合せの窓の図とキーの編集（寸法・光軸に沿って動かす・偏心と傾き・反転・BS の反射の向き・消す・ドラッグ）を、文書
//! （[`Project`]）の操作にする。要素は経路に沿った行の番号（[`lensbench_project::rows`]、組合せの経路と同じ）で指す

use crate::elem::prelude::*;
use lensbench_project::doc_ops::{apply, DocOp};
use lensbench_project::rows::{self, Row};
use lensbench_project::{Block, Project};
use serde_json::Map;
use std::collections::BTreeSet;

use crate::doc_edit::{air_ops, nested, path_to, remove_elem_ops, swap_ops};
use crate::doc_view::object_t;
use crate::elem::end_face::end_fields;
use crate::elem::ElemKind;
use crate::elem_doc::ElemDoc;
use crate::gui_view::GuiView;
use crate::i18n::{tr, trf};
use crate::port_edit::{port_ops, PortEdit};
use crate::selection::{after_elem, OBJECT_GAP};
use crate::sys_doc::SysDoc;

/// 図・キーの編集 1 つ
#[derive(Debug, Clone, PartialEq)]
pub enum FigEdit {
    /// 行 k の後の空気を t に（None は前の絞りの後）
    Gap { k: Option<usize>, t: f64 },
    /// 図の寸法: 行 k の後（None は前の絞りから最初の要素まで）の面の間の長さを t に。群の移動と、両側のインポートの中の長さ inside
    /// （[`crate::doc_view::DocView::inside_gap`]）はそのままで、空気を変える
    Span {
        k: Option<usize>,
        t: f64,
        inside: f64,
    },
    /// 有限の物体面から最初の面までを t に（物体距離で合わせる）。own は、選んでいる状態が自分の系の値を使うと選んだか
    /// （`gui.view.sys_own`。値を持つ状態は、選んでいなくてもその状態の値を変える）。inside は [`FigEdit::Span`] と同じ
    Object { t: f64, own: bool, inside: f64 },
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
    Reverse {
        k: usize,
        /// 見ている系での要素の面の係数の並び（面の数が読まないと分からない玉の、面の上書きを裏返すのに使う。
        /// [`lensbench_project::turn_edits::turn_base`]）
        faces: Option<Vec<lensbench_project::turn_edits::FaceCoefs>>,
    },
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
    /// 半分ずつ分ける（＋足す・カタログの行を落とす）。lock なら足した要素をロックする（カタログの玉。ロックは
    /// 見え方の `gui.view.locked` なので [`fig_ops`] の操作には出ず、当てる側が見え方に置く）
    Insert {
        at: usize,
        pick: Box<Block>,
        air: f64,
        split: bool,
        lock: bool,
    },
    /// 並びの最後に足した要素（最後の行）の前の間隔を [`END_GAP`] に。基本と全部の状態で変え、状態ごとの違いは最後の行の後の
    /// 間隔へ移す
    EndGap,
    /// 前の絞り（先頭の id の無い絞り）を、後の空気ごと先頭の要素にする
    MakeStop,
}

impl FigEdit {
    /// 図の寸法 g（[`crate::selection::Gap::index`]）を t にする編集（view は文書の見え方、rows はその行）
    pub fn gap(view: &GuiView, rows: &crate::doc_view::DocView, g: usize, t: f64) -> FigEdit {
        let inside = rows.inside_gap(g);
        match g {
            OBJECT_GAP => FigEdit::Object {
                t,
                inside,
                own: (view.state.as_ref()).is_some_and(|n| view.sys_own.contains(n)),
            },
            g => FigEdit::Span {
                k: after_elem(g),
                t,
                inside,
            },
        }
    }
}

/// 並びの最後に要素を足すとき、前の最後の要素の後に置く間隔 [mm]
pub const END_GAP: f64 = 5.0;

/// 並び v の所 place に要素 pick を後の空気 air で足す編集と、像面を近軸の焦点へ動かすか。並びの最後に足すときは、前の
/// 最後の要素の後（像面までだった空気）を小さな間隔にし、足した要素の後の空気は系ができたら近軸の焦点までにする（2 枚目で
/// 像面が遠くに残って像が崩れない）。間に入れるときは前の空気を半分ずつ分ける
pub fn add_edits(
    v: &crate::doc_view::DocView,
    place: crate::selection::Place,
    pick: Block,
    air: f64,
    lock: bool,
) -> (Vec<FigEdit>, bool) {
    use crate::selection::Place;
    let n = v.len();
    let at = match place {
        Place::End => n,
        Place::Front => 0,
        Place::After(k) => (k + 1).min(n),
    };
    let last = at >= n && n > 0;
    let mut edits = Vec::new();
    edits.push(FigEdit::Insert {
        at,
        pick: Box::new(pick),
        air,
        split: !last,
        lock,
    });
    if last && v.air(n - 1).is_some() {
        edits.push(FigEdit::EndGap);
    }
    (edits, last || n == 0)
}

/// 並び v（文書 p の今の経路）の要素 k の写しをその後ろに足す編集（[`add_edits`] と同じ間隔）。写すのは基本の値と中身の
/// ロックで、状態だけの値は写さない。写しは絞りにしない（絞りは系に 1 つ）。写せないもの（口の先に並びのある BS・合流・
/// 往路を戻る鏡・絞りだけの要素・絞りか群を持つ .zmx の並び）は None
pub fn duplicate_edits(
    p: &Project,
    v: &crate::doc_view::DocView,
    k: usize,
) -> Option<(Vec<FigEdit>, bool)> {
    let air = v.air(k)?;
    let ids = v.ids();
    let id = ids.get(k).filter(|x| !x.is_empty())?;
    if let Block::Splitter { spec, .. } = crate::doc_edit::find_block(&p.blocks, id)? {
        let ports = [&spec.ports.b, &spec.ports.c, &spec.ports.d];
        if ports.iter().any(|l| !l.is_empty()) {
            return None;
        }
    }
    let mut pick = crate::doc_edit::pick_in(p, id).filter(|b| !b.is_join())?;
    // .zmx の並びは、絞りか群を持つものを写さない（絞りも群の id も系に 1 つ）
    if matches!(&pick, Block::Import { groups, .. } if !groups.is_empty() || pick.is_stop()) {
        return None;
    }
    if let Some(f) = pick.faces_mut() {
        f.stop = None;
    }
    if pick.is_stop() {
        return None;
    }
    let place = crate::selection::Place::After(k);
    Some(add_edits(v, place, pick, air, v.locked(k)))
}

/// 並び v（文書 p の今の経路）の最後の要素の後の間隔を、基本と全部の状態で d だけ延ばす操作（足した要素に像面を合わせる）。
/// 後ろに間隔の無い要素が最後なら None
pub fn lengthen_last(
    p: &Project,
    v: &crate::doc_view::DocView,
    d: f64,
) -> Option<Result<Vec<DocOp>, String>> {
    let k = v.len().checked_sub(1)?;
    v.air(k)?;
    Some(crate::gap_keep::lengthen(p, &v.rows[k].id, d))
}

/// 並び v（文書 p の今の経路）の最後の要素の後の間隔が、状態で違うか
pub fn last_gap_differs(p: &Project, v: &crate::doc_view::DocView) -> bool {
    (v.rows.last()).is_some_and(|r| crate::gap_keep::differs(p, &r.id))
}

/// 行の前と後の間隔（無い側は None）
pub type Gaps = (Option<f64>, Option<f64>);

/// 間隔の当て先: 行の後の空気か前の絞りの後の空気、BS（id）の口の先の頭の空気（口の番号）
enum At {
    Row(usize),
    Stop,
    Port(String, usize),
}

/// 編集 e を文書 p の操作にする（状態 state を選んでいればその状態の値）。行・要素が無いなど当てる先が無ければ
/// None。p は見ている経路の写しでない文書（写しなら [`fig_ops_of`]）
pub fn fig_ops(
    p: &Project,
    state: Option<&str>,
    e: &FigEdit,
) -> Option<Result<Vec<DocOp>, String>> {
    fig_ops_of(p, p, state, e)
}

/// 文書 doc を今の経路で見た写し p（[`crate::beam_doc::on_path`]。前の編集を当てた後でもよい）での [`fig_ops`]。写しは状態の
/// 経路を持たないので、文書の光路の全部を見る編集（絞りを足す）は、経路を doc から読む
pub fn fig_ops_of(
    doc: &Project,
    p: &Project,
    state: Option<&str>,
    e: &FigEdit,
) -> Option<Result<Vec<DocOp>, String>> {
    let rs = rows::rows(p);
    let id = |k: usize| rs.get(k).map(|r| r.id.as_str()).filter(|x| !x.is_empty());
    match e {
        // 前の絞りが無ければ当てる間隔は無い（組合せは文書に出ない覚えた値に書いていた）
        FigEdit::Gap { k: None, t } => Some(stop_gap(p, state, *t).unwrap_or(Ok(Vec::new()))),
        FigEdit::Gap { k: Some(k), t } => gap(p, &rs, state, &after_of(&rs, *k)??, *t),
        FigEdit::Span { k, t, inside } => span(p, &rs, state, *k, (*t, *inside)),
        FigEdit::Object { t, own, inside } => object_ops(p, state, (*t, *inside), *own),
        FigEdit::Shift { k, d } => {
            let before = before_of(p, &rs, *k)?;
            let after = after_of(&rs, *k)?;
            let mut q = p.clone();
            let mut ops = Vec::new();
            if let Some(b) = before {
                let v = gap_val(&q, &rs, state, &b)?;
                let more = match gap(&q, &rs, state, &b, v + d)? {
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
        FigEdit::Reverse { k, faces } => {
            crate::elem_doc::reverse_ops(p, state, id(*k)?, faces.as_deref())
        }
        FigEdit::Flip(k) => {
            let d0 = ElemDoc::read(p, state, id(*k)?)?;
            let mut x = d0.clone();
            x.pick.edit_bs(|b| b.bs_flip = !b.bs_flip);
            Some(x.ops(&d0, p, state))
        }
        FigEdit::Remove(k) => remove_elem_ops(p, id(*k)?),
        FigEdit::Drag { k, from, d } => {
            let mut q = p.clone();
            let mut ops = Vec::new();
            if let (Some(b), Some(v)) = (before_of(p, &rs, *k)?, from.0) {
                let more = match gap(&q, &rs, state, &b, v + d)? {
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
        FigEdit::Swap { k, dir } => swap_ops(p, id(*k)?, *dir),
        FigEdit::Insert {
            at,
            pick,
            air,
            split,
            ..
        } => match pick.kind() {
            ElemKind::Stop => {
                let pick = sized_stop(p, &rs, pick);
                let ops = insert_ops(p, &rs, *at, &pick, *air, *split)?;
                Some(ops.and_then(|ops| only_stop(doc, p, &new_id(p, &pick), ops)))
            }
            _ => insert_ops(p, &rs, *at, pick, *air, *split),
        },
        FigEdit::EndGap => {
            let id = id(rs.len().checked_sub(1)?)?;
            Some(crate::gap_keep::end_gap(p, state, id, END_GAP))
        }
        FigEdit::MakeStop => Some(Ok(make_stop_ops(p).unwrap_or_default())),
    }
}

/// 型番 part から作る id の元（[`new_id`] がカタログの品に付ける id の頭）。型番の `/`・`:` は id に使えない
/// （`project.bad_id`）ので `-` に、前後の空白は外す。差し替えで id を付け直すかの判定もこれと比べる
pub fn part_id(part: &str) -> String {
    let id = part.trim().replace(['/', ':'], "-");
    // 数字だけの名前は面の番号と紛れてレンズ・群の名前にできない
    if id.parse::<usize>().is_ok() {
        format!("P{id}")
    } else {
        id
    }
}

/// id が型番 part から付けたもの（[`new_id`] の `型番`・`型番#2`…）か。差し替えたら新しい型番に付け直す
pub fn is_part_id(id: &str, part: &str) -> bool {
    let base = part_id(part);
    let numbered = |rest: &str| {
        (rest.strip_prefix('#'))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
    };
    !base.is_empty()
        && id
            .strip_prefix(base.as_str())
            .is_some_and(|r| r.is_empty() || numbered(r))
}

/// 要素 old を品 new に差し替えた文書 p（ブロックの id はまだ前の id のまま）で、前の型番から付けた id を新しい型番に
/// 付け直す操作（使われていれば `型番#2`…。状態・変数などの参照も付いていく）。人が付けた名前・同じ品なら None
pub fn part_rename_op(p: &Project, old: &Block, new: &Block) -> Option<DocOp> {
    let part = new.part_no();
    if !is_part_id(old.id(), &old.part_no()) || is_part_id(old.id(), &part) {
        return None;
    }
    Some(DocOp::RenameBlock {
        block: old.id().to_string(),
        to: new_id(p, new),
    })
}

/// 文書のブロックの id（群の中・口の先も）
pub(crate) fn block_ids(p: &Project) -> std::collections::BTreeSet<&str> {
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
    let mut out = std::collections::BTreeSet::new();
    walk(&p.blocks, &mut out);
    out
}

/// 要素 pick に付ける id（文書に無い最初の `L1`・`L2`…、カタログの品は型番・`型番#2`…。型番の `/`・`:` は `-` に）
pub fn new_id(p: &Project, pick: &Block) -> String {
    let taken = block_ids(p);
    let part = part_id(&pick.part_no());
    let catalog = pick.kind() == ElemKind::Catalog && !part.is_empty();
    let base = if catalog {
        part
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
/// 外（群の頭の前・群の後ろ）、群の途中は群の中（その要素の前）。BS の口の先の頭は頭の空気の後、口の先の並びの最後は
/// 並びの最後（合流の前）
fn insert_ops(
    p: &Project,
    rs: &[Row],
    at: usize,
    pick: &Block,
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
    let mut ops = Vec::new();
    // 前の間隔を、差し込んだ後に基本と全部の状態で分ける（空気が 2 つ以上続く所も、その和を分ける）。前の絞りの後の空気は
    // 分けない。最後の行の後で分けるのは、分岐した BS の出る口の先の頭の空気だけ
    let parted = split
        && match at < n {
            true => at > 0,
            false => (rs.last()).is_some_and(|r| nested(&r.block) && r.port.is_some()),
        };
    let whole = |ops: Vec<DocOp>| match parted {
        true => crate::gap_keep::halve(p, ops, &id),
        false => Ok(ops),
    };
    let block = Box::new(pick.out_block(&id));
    let before = if at < n {
        // 群の頭なら群の前へ（群の途中は群の中へ）。道の段は（入っている並び, id, 並びの頭か, 最後か）
        let path = path_to(&p.blocks, &rs[at].id)?;
        let mut cur = path.len() - 1;
        while !path[cur].0.is_empty() && !path[cur].0.contains('/') {
            if !path[cur].2 {
                break;
            }
            cur -= 1;
        }
        Some(path[cur].1.clone())
    } else if n == 0 {
        None
    } else {
        // 最後の行の後: 分岐した BS なら出る口の先の頭、口の先の並びの中なら並びの最後（合流の前）へ。最上位の並びなら
        // 最後（群の最後なら群の後ろ、検出器の前）
        let last = &rs[n - 1];
        let port = if nested(&last.block) {
            Some((last.id.clone(), last.port?))
        } else {
            let path = path_to(&p.blocks, &last.id)?;
            let inner = path.iter().rposition(|x| x.0.contains('/'));
            let from = inner.map_or(1, |i| i + 1);
            if !path.iter().skip(from).all(|x| x.3) {
                return None;
            }
            inner.and_then(|i| port_of(p, &path[i].1))
        };
        if let Some((bs, port)) = port {
            return Some(
                port_ops(
                    p,
                    &PortEdit::Add {
                        bs,
                        port,
                        pick: Box::new(pick.clone()),
                        air,
                    },
                )?
                .and_then(|o| {
                    ops.extend(o);
                    whole(ops)
                }),
            );
        }
        // 最後の要素に後の空気が無ければ空気 0 を置く（要素の間には必ず空気を置く。開くときと同じ形）
        let end = p.blocks.iter().rfind(|b| !matches!(b, Block::Detector(_)));
        if let Some(b) = end.filter(|b| !matches!(b, Block::Air { .. })) {
            let mut f = Map::new();
            f.insert("t".into(), 0.0.into());
            ops.push(DocOp::SetAir {
                after: Some(b.id().to_string()),
                fields: f,
            });
        }
        None
    };
    ops.push(DocOp::InsertBlock {
        block,
        after: None,
        before,
        into: None,
    });
    let mut f = Map::new();
    f.insert("t".into(), air.into());
    ops.push(DocOp::SetAir {
        after: Some(id.clone()),
        fields: f,
    });
    Some(whole(ops))
}

/// 並び rs の絞りの要素の id
fn stop_rows(rs: &[Row]) -> impl Iterator<Item = &str> {
    let stop = |r: &&Row| r.block.kind() == ElemKind::Stop && !r.id.is_empty();
    rs.iter().filter(stop).map(|r| r.id.as_str())
}

/// 足す絞り pick を、今の絞り（前の絞りか、並び rs の絞りの要素）と同じ半径にしたもの。今の絞りが面なら pick のまま
fn sized_stop(p: &Project, rs: &[Row], pick: &Block) -> Block {
    let lead = p.blocks.first().filter(|_| rows::lead_stop(p));
    let was = lead.or_else(|| {
        let id = stop_rows(rs).next()?;
        crate::doc_edit::find_block(&p.blocks, id)
    });
    let mut new = pick.clone();
    if let (Some(Block::Stop { semi: was, .. }), Block::Stop { semi, .. }) = (was, &mut new) {
        *semi = *was;
    }
    new
}

/// 文書の光路 1 本と、通る絞り
struct LightPath {
    /// 利用者に見せる名前（状態・光束の名前、基本、名前の無い光路は経路の文字）
    name: String,
    /// 通る要素の id
    ids: BTreeSet<String>,
    stops: BTreeSet<StopAt>,
}

/// 絞りの場所
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum StopAt {
    /// 要素 id の面
    Face(String),
    /// 前の絞り
    Lead,
    /// 絞りの要素 id
    Elem(String),
}

impl LightPath {
    /// 経路・状態を当てたプロジェクト p の光路
    fn new(name: String, p: &Project) -> LightPath {
        let rows = rows::light_rows(p);
        let on = || rows.iter().filter(|r| r.on() && !r.id.is_empty());
        let mut stops: BTreeSet<StopAt> = on()
            .filter_map(|r| match &r.block {
                Block::Stop { .. } => Some(StopAt::Elem(r.id.clone())),
                b => (b.faces()?.stop).map(|_| StopAt::Face(r.id.clone())),
            })
            .collect();
        if rows::lead_stop(p) {
            stops.insert(StopAt::Lead);
        }
        LightPath {
            name,
            ids: on().map(|r| r.id.clone()).collect(),
            stops,
        }
    }
}

/// ブロックの並びが p の文書の光路: 文書 doc の基本・状態・光束の経路と、そのどれも通らない要素を通る経路（片方の腕しか
/// 経路に書いていない干渉計のもう片方の腕など。何も置いていない口へ抜けるだけの経路は、使っていないとみて入れない）
fn light_paths(doc: &Project, p: &Project) -> Vec<LightPath> {
    let mut base = p.clone();
    base.path.clone_from(&doc.path);
    let mut out = vec![LightPath::new(tr("Base").to_string(), &base)];
    let beams = doc.beams.iter().map(|b| b.name.as_str());
    for n in doc.state_names().into_iter().chain(beams) {
        // 経路は文書から、ほかの値は編集した並びから
        if let (Ok(from), Ok(mut q)) = (doc.with_state(n), p.with_state(n)) {
            q.path = from.path;
            out.push(LightPath::new(n.to_string(), &q));
        }
    }
    let named: BTreeSet<String> = out.iter().flat_map(|l| l.ids.iter().cloned()).collect();
    for path in rows::light_paths(p) {
        base.path = Some(path.clone());
        let l = LightPath::new(path, &base);
        if !l.ids.is_subset(&named) {
            out.push(l);
        }
    }
    out
}

/// 絞り id を足す操作 ops（見ている写し p に当てる）の続きに、前からの絞りを外す: 光路の絞りは 1 つなので、足した絞りを通る
/// 光路の、ほかの絞り（面の絞り・前の絞り・絞りの要素）を外す。外した要素の前後の間隔は足して残す。足した絞りを通らない
/// 光路（文書 doc のほかの腕）の絞りが無くなるときは、理由を出して断る
fn only_stop(
    doc: &Project,
    p: &Project,
    id: &str,
    mut ops: Vec<DocOp>,
) -> Result<Vec<DocOp>, String> {
    let mut q = apply(p, &ops)?;
    let (through, others): (Vec<_>, Vec<_>) =
        (light_paths(doc, &q).into_iter()).partition(|l| l.ids.contains(id));
    let mut old: BTreeSet<StopAt> = through.into_iter().flat_map(|l| l.stops).collect();
    old.remove(&StopAt::Elem(id.to_string()));
    if let Some(l) = (others.iter()).find(|l| !l.stops.is_empty() && l.stops.is_subset(&old)) {
        return Err(trf(
            "A stop here would leave the light path {} without a stop. Put it where every light path passes, such as before the beam splitter",
            &[&l.name],
        ));
    }
    for s in old {
        let more = match s {
            StopAt::Face(block) => vec![DocOp::SetBlock {
                block,
                fields: Map::from_iter([("stop".to_string(), serde_json::Value::Null)]),
            }],
            StopAt::Lead => vec![DocOp::SetLead { stop: None }],
            StopAt::Elem(id) => remove_elem_ops(&q, &id).ok_or("no stop")??,
        };
        q = apply(&q, &more)?;
        ops.extend(more);
    }
    Ok(ops)
}

/// 前の絞りを、後の空気ごと先頭の要素にする操作（[`FigEdit::MakeStop`]）。前の絞りが無ければ None
fn make_stop_ops(p: &Project) -> Option<Vec<DocOp>> {
    if !rows::lead_stop(p) {
        return None;
    }
    let mut blocks = p.blocks.clone();
    let id = new_id(p, &Block::new(ElemKind::Stop));
    *blocks[0].id_mut() = id;
    Some(vec![DocOp::ReplaceBlocks { blocks }])
}

/// 行の後の間隔: 要素の後の空気（往路を戻る鏡・合流は None で間隔なし）。分岐した BS は出る口の先の頭の空気
fn after_of(rs: &[Row], k: usize) -> Option<Option<At>> {
    let r = rs.get(k)?;
    match &r.block {
        b @ Block::Splitter { .. } if nested(b) => Some(Some(At::Port(r.id.clone(), r.port?))),
        b if nested(b) => None,
        Block::Mirror { back: true, .. } | Block::Join { .. } => Some(None),
        _ => Some(Some(At::Row(k))),
    }
}

/// 行の前の間隔（最初の行は前の絞りの後、BS の口 D の先の頭は口の先の頭の空気）
fn before_of(p: &Project, rs: &[Row], k: usize) -> Option<Option<At>> {
    if k == 0 {
        return Some(rows::lead_stop(p).then_some(At::Stop));
    }
    let r = rs.get(k)?;
    if r.lead.is_some() {
        let at = port_of(p, &r.id)?;
        // 口の先でも、頭の要素でなければ空気が 2 つ続く所（頭の空気を変えると手前の要素も動く）
        if port_of(p, &rs[k - 1].id).as_ref() == Some(&at) {
            return None;
        }
        let (bs, port) = at;
        return Some(Some(At::Port(bs, port)));
    }
    after_of(rs, k - 1)
}

/// id のブロックが入っている、いちばん内の BS の口の先の並び（BS の id と口の番号）。口の先に無ければ None
fn port_of(p: &Project, id: &str) -> Option<(String, usize)> {
    let path = path_to(&p.blocks, id)?;
    let at = &path.iter().rev().find(|x| x.0.contains('/'))?.0;
    let (bs, port) = at.rsplit_once('/')?;
    let port = ["b", "c", "d"].iter().position(|x| *x == port)?;
    Some((bs.to_string(), port))
}

/// 間隔の今の値（状態の値）
fn gap_val(p: &Project, rs: &[Row], state: Option<&str>, at: &At) -> Option<f64> {
    match at {
        At::Stop => stop_air(p)
            .then(|| front_gap(p, state))
            .flatten()
            .map(|g| g.air),
        At::Row(k) => {
            let id = rs.get(*k).map(|r| r.id.as_str())?;
            Some(ElemDoc::read(p, state, id)?.air)
        }
        At::Port(bs, port) => crate::port_edit::lead_air(p, bs, *port),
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
        At::Stop => stop_gap(p, state, t),
        At::Row(k) => {
            let r = rs.get(*k)?;
            if r.id.is_empty() || after_of(rs, *k)?.is_none() {
                return None;
            }
            air_ops(p, &r.id, state, Some(t)).map(Ok)
        }
        At::Port(bs, port) => port_ops(
            p,
            &PortEdit::Air {
                bs: bs.clone(),
                port: *port,
                t,
            },
        ),
    }
}

/// 前の絞りのすぐ後に空気がある
fn stop_air(p: &Project) -> bool {
    rows::lead_stop(p) && matches!(p.blocks.get(1), Some(Block::Air { .. }))
}

/// 前の絞りの後の空気を t にする操作（状態 state が自分の値を持つ空気なら、その値）
fn stop_gap(p: &Project, state: Option<&str>, t: f64) -> Option<Result<Vec<DocOp>, String>> {
    let g = stop_air(p).then(|| front_gap(p, state)).flatten()?;
    Some(Ok(vec![g.set_air(p, state, t)]))
}

/// 前の絞りから最初の要素までの間隔（[`front_gap`]）
pub(crate) struct FrontGap {
    /// 面の間の長さ（空気のほかに群の移動なども入る）
    pub(crate) t: f64,
    /// 変える空気の今の値（無ければ 0）
    pub(crate) air: f64,
    /// 変える空気の id（無ければ、絞りの後の id の無い空気か、絞りの後に足す空気）
    id: Option<String>,
}

/// 文書 p（状態 state）の、前の絞りから最初の要素までの間隔。前の絞りが無ければ None
pub(crate) fn front_gap(p: &Project, state: Option<&str>) -> Option<FrontGap> {
    if !rows::lead_stop(p) {
        return None;
    }
    let shown = state.and_then(|n| p.with_state(n).ok());
    let q = shown.as_ref().unwrap_or(p);
    let first = rows::rows(q).into_iter().next();
    let lead = first.as_ref().and_then(|r| r.lead.as_ref());
    // 変える空気: 絞りの後の空気。無ければ、群の中の頭の空気（名前で指せるとき）か、絞りの後に足す空気
    let named = |id: &str| (!id.is_empty()).then(|| id.to_string());
    let (id, air) = match (q.blocks.get(1), lead) {
        (Some(Block::Air { id, t, .. }), _) => (named(id), *t),
        (_, Some(a)) if !a.id.is_empty() => (named(&a.id), a.t),
        _ => (None, 0.0),
    };
    Some(FrontGap {
        t: first.map_or(air, |r| r.before),
        air,
        id,
    })
}

impl FrontGap {
    /// 変える空気を x にする操作（状態 state が自分の値を持つ空気なら、その値）
    pub(crate) fn set_air(self, p: &Project, state: Option<&str>, x: f64) -> DocOp {
        let mut fields = Map::new();
        fields.insert("t".into(), x.into());
        match (self.id, state) {
            (Some(block), Some(n)) if own_t(p, n, &block) => DocOp::SetState {
                state: n.to_string(),
                block: Some(block),
                fields,
                rows: None,
            },
            (Some(block), _) => DocOp::SetBlock { block, fields },
            (None, _) => DocOp::SetAir {
                after: None,
                fields,
            },
        }
    }
}

/// 寸法（行 k の後、None は前の絞りから最初の要素まで）を t にする操作。寸法には空気のほかに群の移動と、両側の
/// インポートの中の長さ inside も入るので、変えた分だけ空気を動かす（レンズデータの表の厚さと同じ。
/// [`crate::face_edit::air_part`]）
fn span(
    p: &Project,
    rs: &[Row],
    state: Option<&str>,
    k: Option<usize>,
    (t, inside): (f64, f64),
) -> Option<Result<Vec<DocOp>, String>> {
    let Some(k) = k else {
        let Some(g) = front_gap(p, state) else {
            return Some(Ok(Vec::new()));
        };
        let x = crate::face_edit::air_part(t, g.t + inside, g.air);
        return Some(Ok(vec![g.set_air(p, state, x)]));
    };
    let shown = state.and_then(|n| p.with_state(n).ok());
    let now = shown.as_ref().map_or_else(|| rs.to_vec(), rows::rows);
    let r = now.get(k)?;
    let air = r.air_t().unwrap_or(0.0);
    let x = crate::face_edit::air_part(t, r.after + inside, air);
    gap(p, rs, state, &after_of(rs, k)??, x)
}

/// 状態 n が空気 id の厚さを自分で持つか
fn own_t(p: &Project, n: &str, id: &str) -> bool {
    let st = p.states.iter().find(|s| s.name == n);
    st.and_then(|s| s.set.get(id))
        .is_some_and(|m| m.contains_key("t"))
}

/// 有限の物体面から最初の面までを t にする操作（レンズデータの表の物体面の厚さと同じ書き方）
fn object_ops(
    p: &Project,
    state: Option<&str>,
    (t, inside): (f64, f64),
    own: bool,
) -> Option<Result<Vec<DocOp>, String>> {
    let shown = state.and_then(|n| p.with_state(n).ok());
    let now = object_t(shown.as_ref().unwrap_or(p))? + inside;
    let own = (state.filter(|_| own).map(str::to_string))
        .into_iter()
        .collect();
    let mut sd = SysDoc::new(p, state, &own);
    let mut f = Map::new();
    f.insert("t".into(), t.into());
    Some(
        end_fields(&mut sd, false, 0, now, f)
            .and_then(|()| lensbench_project::doc_ops::diff(p, &sd.doc())),
    )
}

/// 図のドラッグの始めの値: 行 k の前と後の間隔（[`FigEdit::Drag`] の from）と、偏心 vert（[`FigEdit::Decenter`]
/// の from。開口・遮蔽は面の開口の偏心）。文書 p の状態 state の値（[`fig_ops`] が当てる所と同じ所を読む）
pub fn drag_from_doc(
    p: &Project,
    state: Option<&str>,
    k: usize,
    vert: usize,
) -> Option<(Gaps, f64)> {
    let rs = rows::rows(p);
    let val = |at: Option<At>| at.and_then(|a| gap_val(p, &rs, state, &a));
    let gaps = (val(before_of(p, &rs, k)?), val(after_of(&rs, k)?));
    let d = ElemDoc::read(p, state, rs.get(k).map(|r| r.id.as_str())?)?;
    let dec = if d.pick.kind() == ElemKind::Aperture {
        d.pick.ap_dec()[vert]
    } else {
        d.es.place.decenter[vert]
    };
    Some((gaps, dec))
}
