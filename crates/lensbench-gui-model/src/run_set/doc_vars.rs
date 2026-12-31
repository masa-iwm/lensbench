//! 組合せの変数を文書から読む・文書に当てる: 空気に付ける名前、動かせる要素と群、玉・群の動きを足した文書

use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::{prelude::*, ElemKind};
use lensbench_docedit::runs::RunKind;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;

use super::names::{auto_lenses, Sys};
use super::refs::{named, At};
use super::sets::SetMuts;
use super::var_names;
use crate::lens_data::{elem_spans, Built, MatKind, Row, Unit};
use crate::state_table::SysFaces;

/// 名前の候補を作るための、今の系の面 rows・玉と群 units・波長の数 waves と、文書 t（見え方 view）の対応
pub fn doc_sys(
    t: &Project,
    view: &DocView,
    rows: &[Row],
    built: Built,
    units: &[Unit],
    waves: usize,
) -> Sys {
    let autos = auto_lenses(units);
    let units: Vec<String> = units.iter().map(|u| u.name.clone()).collect();
    let n = rows.len();
    let mut faces = vec![None; n];
    for ((id, i), j) in SysFaces::new(rows, built, view).faces {
        if let Some(f) = faces.get_mut(j) {
            *f = Some((id, i));
        }
    }
    // 要素の後の空気の厚さは、要素の面の範囲の最後の面（置き方の戻りの座標ブレークを含む）の厚さ
    let (mut airs, mut rests) = (vec![None; n], vec![0.0; n]);
    let spans = elem_spans(&view.span_ids(), built.fwd, view.lead_stop, rows);
    for ((a, span), r) in air_names(t, &view.rows)
        .into_iter()
        .zip(spans)
        .zip(&view.rows)
    {
        if let (Some([_, b]), Some(a)) = (span, a) {
            if b + 1 < n {
                airs[b] = Some(a);
                rests[b] = r.air.as_ref().map_or(0.0, |x| r.after - x.t);
            }
        }
    }
    let surf = |r: &Row| {
        let mirror = r.material.eq_ignore_ascii_case("MIRROR") && !r.ignore;
        (r.typ.clone(), r.comment.clone(), mirror)
    };
    Sys {
        surfs: rows.iter().map(surf).collect(),
        terms: rows
            .iter()
            .map(|r| match (&r.bic, &r.phase) {
                (Some(b), _) => b.coef.len(),
                (_, Some(p)) => p.coef.len(),
                _ => r.asph.len(),
            })
            .collect(),
        errs: (rows.iter().enumerate())
            .filter_map(|(j, r)| {
                let sized = r.err.as_ref()?.size.is_some();
                Some((j, if sized { "errsize" } else { "errscale" }))
            })
            .collect(),
        models: (rows.iter().enumerate())
            .filter(|(_, r)| MatKind::of(&r.material) == MatKind::Model)
            .map(|(j, _)| j)
            .collect(),
        moves: doc_moves(t, view.groups(), &units),
        units,
        waves,
        faces,
        airs,
        rests,
        points: rows.iter().map(|r| r.name.clone()).collect(),
        known: super::follow::known(t),
        gaps: super::swap::doc::gap_names(t),
        autos,
        states: t.states.iter().map(|s| s.name.clone()).collect(),
        shown: view.state.clone(),
    }
}

/// 種類 k の設定 sets の面の番号の名前をブロックの住所の名前に直し、名前が指す id の無い空気に id を付ける操作を返す
/// （文書 t、経路の行 rows。付けられない空気があれば理由）
pub fn settle_names(
    t: &Project,
    rows: &[lensbench_project::rows::Row],
    sys: &Sys,
    sets: &mut SetMuts<'_>,
    k: RunKind,
) -> Result<Vec<DocOp>, String> {
    let mut wanted = Vec::new();
    sets.refs(k, &mut |at, s| {
        let new = named(sys, at, s);
        if at == At::Param {
            let n = new.as_deref().unwrap_or(s);
            wanted.extend(n.strip_suffix(".t").map(str::to_string));
        }
        new
    });
    // 経路の要素の後の id の無い空気のうち、変数の名前（「要素の id_air」）のものに id を付ける
    let mut ops = Vec::new();
    for r in rows {
        if r.air.as_ref().is_some_and(|a| !a.id.is_empty()) {
            continue;
        }
        match lensbench_docedit::doc_edit::name_air_ops(t, &r.id) {
            Some((o, name)) if wanted.contains(&name) => ops.extend(o),
            Some(_) => {}
            None if wanted.contains(&air_name_of(t, &r.id)) => {
                return Err(tr("This value cannot be changed here").into());
            }
            None => {}
        }
    }
    Ok(ops)
}

/// 変数の値 vals（要素の値。[`lensbench_design::views::OptimizeView::own`]）を、文書 t の要素・群・空気に書く物（玉・群の動き
/// `L1.decenter/0`・`G1.shift` … と、空気の厚さ）と、今の系の面に書く値（面の番号の名前にし、今の系の光の向きの符号を
/// 掛ける）に分ける
pub fn split_motions(
    t: &Project,
    sys: &Sys,
    vals: &[(String, f64)],
) -> (Motions, Vec<(String, f64)>) {
    let rows = lensbench_project::rows::rows(t);
    let airs = air_names(t, &rows);
    let air = |n: &str| {
        let n = n.strip_suffix(".t")?;
        let k = airs.iter().position(|a| a.as_deref() == Some(n))?;
        rows[k].air.as_ref().map(|_| rows[k].id.clone())
    };
    let mut moves = Motions::default();
    let mut rest = Vec::new();
    for (n, x) in vals {
        match var_names::motion(n) {
            Some((id, i)) => moves.units.entry(id.to_string()).or_default()[i] = Some(*x),
            None => {
                // 空気は、面の厚さに合わさったほかの間隔を混ぜないよう、その空気に書く
                if let Some(id) = air(n) {
                    moves.airs.push((id, *x));
                    continue;
                }
                let n = var_names::to_system(sys, n).unwrap_or_else(|| n.clone());
                let x = *x * var_names::light(sys, &n);
                rest.push((n, x))
            }
        }
    }
    (moves, rest)
}

/// 要素 id の後の id の無い空気に付ける名前（「要素の id_air」、ほかの id と重なれば `#2`…）
pub fn air_name_of(t: &Project, id: &str) -> String {
    let taken = serde_json::to_value(t)
        .map(|v| lensbench_project::refs::ids(&v))
        .unwrap_or_default();
    lensbench_project::air_name(&taken, id)
}

/// 文書 t の行 rows（経路の順）の後の空気の名前: id があればその id、無ければ付ける名前（[`lensbench_project::air_name`]。付けられない
/// 所は None）
pub fn air_names(t: &Project, rows: &[lensbench_project::rows::Row]) -> Vec<Option<String>> {
    let taken = serde_json::to_value(t)
        .map(|v| lensbench_project::refs::ids(&v))
        .unwrap_or_default();
    rows.iter()
        .map(|r| match &r.air {
            Some(a) if !a.id.is_empty() => Some(a.id.clone()),
            _ => lensbench_docedit::doc_edit::can_name_air(t, &r.id)
                .then(|| lensbench_project::air_name(&taken, &r.id)),
        })
        .collect()
}

/// 最適化で動かせる要素と群（units の名前のもの）: (名前, 置き方を動かせる, 群の移動を動かせる)。状態が
/// 変えている偏心・傾きは候補に出さない（当てるときに断る値。群の移動は状態ごとの値に入れられる）。要素は名前の順、群は木の順（groups）
pub fn doc_moves(
    t: &Project,
    groups: &[lensbench_docedit::doc_view::DocGroup],
    units: &[String],
) -> Vec<(String, bool, bool)> {
    use lensbench_project::Block;
    // ブロック id の項目 k を値に持つ状態の数
    let count = |id: &str, k: &str| {
        (t.states.iter())
            .filter(|s| s.set.get(id).is_some_and(|m| m.contains_key(k)))
            .count()
    };
    fn walk<'a>(bs: &'a [Block], out: &mut Vec<&'a Block>) {
        for b in bs {
            match b {
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Air { .. } => {}
                Block::Splitter { spec, .. } => {
                    out.push(b);
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, out);
                    }
                }
                // 検出器は要素でない（系の検出器）
                _ if lensbench_docedit::beam_doc::ELEMS.contains(&b.type_name()) => out.push(b),
                _ => {}
            }
        }
    }
    let mut elems = Vec::new();
    walk(&t.blocks, &mut elems);
    let mut moves: Vec<(String, bool, bool)> = elems
        .into_iter()
        .filter(|b| units.iter().any(|u| u == b.id()))
        .filter(|b| {
            // 状態の置き方の項目（鏡の傾きは fold、往路を戻る鏡は置き方の tilt。ほかは decenter・tilt）
            let keys: &[&str] = match b {
                Block::Mirror { .. } => &["fold", "tilt"],
                _ => &["decenter", "tilt"],
            };
            keys.iter().all(|k| count(b.id(), k) == 0)
        })
        .map(|b| (b.id().to_string(), true, false))
        .collect();
    moves.sort();
    moves.extend(groups.iter().filter(|g| units.contains(&g.id)).map(|g| {
        let place = count(&g.id, "decenter") + count(&g.id, "tilt") == 0;
        (g.id.clone(), place, true)
    }));
    moves
}

/// 文書の要素・群・空気に書く値
#[derive(Debug, Default, PartialEq)]
pub struct Motions {
    /// 玉・群の動き（偏心 x・y、傾き x・y・z と群の移動）
    pub units: std::collections::BTreeMap<String, [Option<f64>; 6]>,
    /// (前の要素の id, 後の空気の厚さ)
    pub airs: Vec<(String, f64)>,
}

impl Motions {
    pub fn is_empty(&self) -> bool {
        self.units.is_empty() && self.airs.is_empty()
    }
}

/// 文書 t の要素・群に動き moves を足し、空気の厚さを書いた写し。開いている状態 state があれば、空気はその状態の値に
/// （面の表と同じ）（規則は組合せのときと同じ: 動くのは
/// 置き方を持つ玉など（鏡を除く）と群、状態が置き方・移動を変えていれば断る）
pub fn motion_doc(t: &Project, state: Option<&str>, moves: &Motions) -> Result<Project, String> {
    let mut q = t.clone();
    for (id, x) in &moves.airs {
        let ops = lensbench_docedit::doc_edit::air_ops(&q, id, state, Some(*x));
        let ops = ops.ok_or_else(|| tr("This value cannot be changed here").to_string())?;
        q = lensbench_project::doc_ops::apply(&q, &ops)?;
    }
    let in_state = |id: &str, k: &str| {
        t.states
            .iter()
            .any(|s| s.set.get(id).is_some_and(|m| m.contains_key(k)))
    };
    for (id, m) in &moves.units {
        let d: [f64; 5] = std::array::from_fn(|i| m[i].unwrap_or(0.0));
        let moved = d.iter().any(|x| *x != 0.0);
        let cant = |why: &str| trf("{}: the motion can't be applied ({})", &[&id, &why]);
        let b = lensbench_project::find_block_mut(&mut q.blocks, id)
            .ok_or_else(|| cant(tr("no element or group with this id")))?;
        if let lensbench_project::Block::Group { shift, place, .. } = b {
            if let Some(x) = m[5] {
                if in_state(id, "shift") {
                    return Err(cant(tr("states change its shift")));
                }
                *shift = x;
            }
            if moved {
                if in_state(id, "decenter") || in_state(id, "tilt") {
                    return Err(cant(tr("states change its decenter or tilt")));
                }
                let old = place.clone();
                *place = old
                    .moved_by(d)
                    .ok_or_else(|| cant(tr("a tilt of a decentered element; change it by hand")))?;
            }
            continue;
        }
        let (pk, raw) = serde_json::to_value(&*b)
            .ok()
            .and_then(|v| lensbench_docedit::doc_from::draft_of(&v).ok())
            .ok_or_else(|| cant("no element"))?;
        // 欄で書けないブロックは置き方の欄を持たない
        if m[5].is_some() || raw || !pk.has_state_place() || pk.kind() == ElemKind::Mirror {
            return Err(cant(tr("only lenses and other placed elements move")));
        }
        if !moved {
            continue;
        }
        if in_state(id, "decenter") || in_state(id, "tilt") {
            return Err(cant(tr("states change its decenter or tilt")));
        }
        let p = b.place_mut().ok_or_else(|| cant("no element"))?;
        let base = lensbench_project::Place {
            decenter: p.decenter,
            tilt: p.tilt,
            ..Default::default()
        };
        let new = base
            .moved_by(d)
            .ok_or_else(|| cant(tr("a tilt of a decentered element; change it by hand")))?;
        p.decenter = new.decenter;
        p.tilt = new.tilt;
    }
    Ok(q)
}
