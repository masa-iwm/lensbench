//! 差し替え探索の結果の行を組合せ（文書）に入れる

use std::collections::BTreeMap;

use serde_json::{json, Map};

use lensbench_design::swap::SwapResult;
use lensbench_design::swap_write::{holds, object_length, object_writes, Written};

use lensbench_gui_base::i18n::trf;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::value_at::{ItemAt, ValueAt};
use lensbench_project::{Block, Project};

/// 物体面から最初の面までの長さの変数の名前（物体面の厚さ。最適化の変数と同じ）
pub(super) const OBJECT_GAP: &str = "0.t";

/// 間隔 1 つに書く (基本の値, 状態ごとの値)
type GapPut = (Option<f64>, Vec<(String, f64)>);

/// 結果の行の組を文書に入れる操作（組合せに入れる前の当て方と同じ: 玉をカタログの玉のブロックに置き換え
/// （`replace_block`）、変数の間隔 `L1_air.t` を空気に、`0.t` を物体距離に書く。状態ごとの変数は、その状態の値にする。共通の変数は、
/// 値を変えている状態（回した状態だけ）の値にも書く）。state は回したときに見ていた状態。入れられなければ理由。置く先の空気を指せない形（id の無い
/// ブロックの後の id の無い空気）なら None。前の型番から付けた id は、最後に新しい型番へ付け直す
pub fn insert_row_ops(
    t: &Project,
    row: &SwapResult,
    state: Option<&str>,
) -> Option<Result<Vec<DocOp>, String>> {
    use lensbench_design::swap::{pair_gap_var, placed_blocks};
    use lensbench_project::doc_ops::apply;
    let vars: Vec<_> = row.fit.iter().flat_map(|f| &f.vars).collect();
    let used = (row.fit.as_ref()).map_or_else(Vec::new, |f| f.states_run(state));
    // 2 枚組の間の空気の変数（置くブロックの中の空気に入れる）
    let pair_gaps: Vec<String> = row
        .lenses
        .iter()
        .filter(|l| l.second.is_some())
        .map(|l| pair_gap_var(&l.block))
        .collect();
    let mut lens_ops = Vec::new();
    for l in &row.lenses {
        let b = &l.block;
        if lensbench_project::doc_ops::find_block(&t.blocks, b).is_none() {
            return Some(Err(trf(
                "{} is not in the system (run again after changing the system)",
                &[&b],
            )));
        }
        // 置くブロックは swap --write と同じ形
        let gap = if l.second.is_some() {
            let name = pair_gap_var(b);
            match vars.iter().find(|v| v.name == name).and_then(|v| v.x) {
                Some(g) if g.is_finite() => g,
                _ => {
                    return Some(Err(trf(
                        "The gap {} of the pair has no value (the set was not optimized)",
                        &[&name],
                    )))
                }
            }
        } else {
            0.0
        };
        match placed_blocks(t, l, gap) {
            Err(e) => return Some(Err(e.to_string())),
            Ok(new) => {
                let mut new = new.into_iter();
                let first = new.next()?;
                lens_ops.push(DocOp::ReplaceBlock {
                    block: b.clone(),
                    with: Box::new(first),
                });
                for x in new.rev() {
                    lens_ops.push(DocOp::InsertBlock {
                        block: Box::new(x),
                        after: Some(b.clone()),
                        before: None,
                        into: None,
                    });
                }
            }
        }
    }
    // 間隔は置き換える前の文書に当てる（理想レンズの後ろに足す空気より先に、元の空気へ書く）
    let mut ops = Vec::new();
    // 間隔の名前（回したときと同じ付け方）と、その空気の前のブロック
    let (_, gaps) = super::doc::named_gaps(t);
    let lead = lensbench_project::rows::lead_stop(t);
    // 物体面から最初の面までの長さ（空気を入れた後の文書で、前の空気の分を引いて物体距離に書く）
    let mut object = Vec::new();
    let mut puts: BTreeMap<usize, GapPut> = BTreeMap::new();
    let mut gap_vars = Vec::new();
    for x in vars.iter().filter(|x| !pair_gaps.contains(&x.name)) {
        let name = &x.name;
        if name == OBJECT_GAP && x.x.is_some_and(f64::is_finite) {
            object.push(*x);
            continue;
        }
        let gap = name
            .strip_suffix(".t")
            .and_then(|s| gaps.iter().find(|(_, id)| id == s));
        let (Some((k, id)), Some(val)) = (gap, x.own()) else {
            return Some(Err(trf(
                "Variable {} cannot be put into the system (only gaps between top-level elements)",
                &[&name],
            )));
        };
        let at = ValueAt::Item(ItemAt {
            block: id.clone(),
            item: "t".into(),
        });
        let to = Written::of(t, &used, x.state.as_deref(), &at);
        let put = puts.entry(*k).or_default();
        if to.base {
            put.0 = Some(val);
        }
        put.1.extend(to.states.into_iter().map(|s| (s, val)));
        gap_vars.push((*x, air_at(lead, *k)));
    }
    for (k, (base, states)) in puts {
        let at = air_at(lead, k);
        // 間隔の前の要素（前の絞りの後の間隔は無し）
        let prev = (k > 0).then(|| t.blocks.get(at - 1)).flatten();
        let Some(Block::Air { id, .. }) = t.blocks.get(at) else {
            return None;
        };
        let mut fields = Map::new();
        if let Some(x) = base {
            fields.insert("t".into(), json!(x));
        }
        // 状態の値は名前で指すので、無名の空気には名前を付ける
        let name = match gaps.iter().find(|g| g.0 == k) {
            Some((_, name)) if id.is_empty() && !states.is_empty() => {
                fields.insert("id".into(), json!(name));
                name
            }
            _ => id,
        };
        if !fields.is_empty() {
            ops.push(match prev {
                _ if !id.is_empty() => DocOp::SetBlock {
                    block: id.clone(),
                    fields,
                },
                Some(b) if b.id().is_empty() => return None,
                b => DocOp::SetAir {
                    after: b.map(|b| b.id().to_string()),
                    fields,
                },
            });
        }
        ops.extend(states.into_iter().map(|(state, x)| DocOp::SetState {
            state,
            block: Some(name.clone()),
            fields: Map::from_iter([("t".to_string(), json!(x))]),
            rows: None,
        }));
    }
    // 状態がほかの行から写している間隔には届かないことがある
    let put = match apply(t, &ops) {
        Ok(p) => p,
        Err(e) => return Some(Err(e)),
    };
    for (v, at) in gap_vars {
        let read = |q: &Project| match q.blocks.get(at) {
            Some(Block::Air { t, .. }) => Some(*t),
            _ => None,
        };
        if !holds(&put, &used, v, read) {
            return Some(Err(picked(&v.name)));
        }
    }
    ops.extend(lens_ops);
    for v in object {
        let now = match apply(t, &ops) {
            Ok(p) => p,
            Err(e) => return Some(Err(e)),
        };
        let x = v.x.unwrap_or(f64::NAN);
        let Some((base, states)) = object_writes(&now, &used, v.state.as_deref(), x) else {
            return Some(Err(trf(
                "Variable {} cannot be put into the system (the length before the first surface is not known)",
                &[&OBJECT_GAP],
            )));
        };
        let fields = |d: f64| Map::from_iter([("object_distance".to_string(), json!(d))]);
        ops.extend(base.map(|d| DocOp::SetProject {
            fields: fields(d),
            rows: None,
        }));
        ops.extend(states.into_iter().map(|(state, d)| DocOp::SetState {
            state,
            block: None,
            fields: fields(d),
            rows: None,
        }));
        match apply(t, &ops) {
            Ok(p) if holds(&p, &used, v, object_length) => {}
            Ok(_) => return Some(Err(picked(&v.name))),
            Err(e) => return Some(Err(e)),
        }
    }
    match part_names(t, row, ops) {
        Ok(ops) => Some(Ok(ops)),
        Err(e) => Some(Err(e)),
    }
}

/// 要素の番号 k（[`super::doc::named_gaps`]）の後の空気の、最上位の並びの中の位置。前の絞りの後から、要素と空気が交互
fn air_at(lead: bool, k: usize) -> usize {
    match k {
        0 => 1,
        _ => (if lead { 2 } else { 0 }) + 2 * k - 1,
    }
}

fn picked(name: &str) -> String {
    trf(
        "Variable {} cannot be put into the system (a state picks this value up from another state)",
        &[&name],
    )
}

/// 組を入れる操作 ops の後に、前の型番から付けた id を新しい型番へ付け直す操作を足す
fn part_names(t: &Project, row: &SwapResult, mut ops: Vec<DocOp>) -> Result<Vec<DocOp>, String> {
    use lensbench_project::doc_ops::{apply, find_block};
    let read = |p: &Project, id: &str| {
        let b = find_block(&p.blocks, id)?;
        lensbench_docedit::doc_from::block_of(&serde_json::to_value(b).ok()?).ok()
    };
    let mut now = apply(t, &ops)?;
    for l in &row.lenses {
        let (Some(old), Some(new)) = (read(t, &l.block), read(&now, &l.block)) else {
            continue;
        };
        if let Some(op) = lensbench_docedit::fig_edit::part_rename_op(&now, &old, &new) {
            now = apply(&now, std::slice::from_ref(&op))?;
            ops.push(op);
        }
    }
    Ok(ops)
}
