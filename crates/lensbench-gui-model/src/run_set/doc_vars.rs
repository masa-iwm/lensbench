//! 組合せの変数を文書から読む・文書に当てる: 空気に付ける名前、動かせる要素と群、玉・群の動きを足した文書

use lensbench_docedit::elem::{prelude::*, ElemKind};
use lensbench_gui_base::i18n::{tr, trf};

/// 要素 id の後の id の無い空気に付ける名前（「要素の id_air」、ほかの id と重なれば `#2`…）
pub fn air_name_of(t: &lensbench_project::Project, id: &str) -> String {
    let taken = serde_json::to_value(t)
        .map(|v| lensbench_project::refs::ids(&v))
        .unwrap_or_default();
    next_air_name(&taken, id)
}

/// 要素 id の後の空気の名前の候補のうち、taken に無い最初のもの（[`lensbench_docedit::doc_edit::name_air_ops`] と同じ）
fn next_air_name(taken: &std::collections::BTreeSet<String>, id: &str) -> String {
    let base = format!("{id}_air");
    std::iter::once(base.clone())
        .chain((2..).map(|j| format!("{base}#{j}")))
        .find(|x| !taken.contains(x))
        .unwrap_or(base)
}

/// 文書 t の行 rows（経路の順）の後の空気の名前: id があればその id、無ければ付ける名前（[`next_air_name`]）
pub fn air_names(
    t: &lensbench_project::Project,
    rows: &[lensbench_project::rows::Row],
) -> Vec<Option<String>> {
    let taken = serde_json::to_value(t)
        .map(|v| lensbench_project::refs::ids(&v))
        .unwrap_or_default();
    rows.iter()
        .map(|r| match &r.air {
            Some(a) if !a.id.is_empty() => Some(a.id.clone()),
            _ => Some(next_air_name(&taken, &r.id)),
        })
        .collect()
}

/// 最適化で動かせる要素と群（units の名前のもの）: (名前, 置き方を動かせる, 群の移動を動かせる)。構成で値が
/// 変わる動きは候補に出さない（当てるときに断る値）。要素は名前の順、群は木の順（groups）
pub fn doc_moves(
    t: &lensbench_project::Project,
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
    moves.extend(
        groups
            .iter()
            .filter(|g| units.contains(&g.id))
            .map(|g| {
                let place = count(&g.id, "decenter") + count(&g.id, "tilt") == 0;
                (g.id.clone(), place, count(&g.id, "shift") == 0)
            })
            .filter(|(_, place, shift)| *place || *shift),
    );
    moves
}

/// 玉・群の動き（偏心 x・y、傾き x・y・z と群の移動）
pub type Motions = std::collections::BTreeMap<String, [Option<f64>; 6]>;

/// 文書 t の要素・群に動き moves を足した写し（規則は組合せのときと同じ: 動くのは
/// 置き方を持つ玉など（鏡を除く）と群、状態が置き方・移動を変えていれば断る）
pub fn motion_doc(
    t: &lensbench_project::Project,
    moves: &Motions,
) -> Result<lensbench_project::Project, String> {
    let mut q = t.clone();
    let in_state = |id: &str, k: &str| {
        t.states
            .iter()
            .any(|s| s.set.get(id).is_some_and(|m| m.contains_key(k)))
    };
    for (id, m) in moves {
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
