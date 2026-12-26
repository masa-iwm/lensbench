//! 差し替え探索の結果の行を組合せ（文書）に入れる

use serde_json::json;

use lensbench_design::swap::SwapResult;

use lensbench_gui_base::i18n::trf;
use lensbench_project::doc_ops::DocOp;

/// 物体面から最初の面までの長さの変数の名前（物体面の厚さ。最適化の変数と同じ）
pub(super) const OBJECT_GAP: &str = "0.t";

/// 結果の行の組を文書に入れる操作（組合せに入れる前の当て方と同じ: 玉をカタログの玉のブロックに置き換え
/// （`replace_block`）、変数の間隔 `L1_air.t` を空気に、`0.t` を物体距離に書く）。入れられなければ理由。置く先の空気を指せない形（id の無い
/// ブロックの後の id の無い空気）なら None。前の型番から付けた id は、最後に新しい型番へ付け直す
pub fn insert_row_ops(
    t: &lensbench_project::Project,
    row: &SwapResult,
) -> Option<Result<Vec<lensbench_project::doc_ops::DocOp>, String>> {
    use lensbench_design::swap::{pair_gap_var, placed_blocks};
    use lensbench_project::doc_ops::apply;
    use lensbench_project::Block;
    let vars: Vec<_> = row.fit.iter().flat_map(|f| &f.vars).collect();
    // 2 枚組の間の空気の変数（置くブロックの中の空気に入れる）
    let pair_gaps: Vec<String> = row
        .lenses
        .iter()
        .filter(|l| l.second.is_some())
        .map(|l| pair_gap_var(&l.block))
        .collect();
    let mut lens_ops = Vec::new();
    // 理想レンズの面の厚さ（所の id、置いた後に足す空気の厚さ）
    let mut thick: Vec<(String, f64)> = Vec::new();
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
                // 理想レンズの面の厚さは後ろの空気
                for x in new.rev() {
                    if let Block::Air { t: a, .. } = &x {
                        thick.push((b.clone(), *a));
                    }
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
    let mut object = None;
    for x in vars.iter().filter(|x| !pair_gaps.contains(&x.name)) {
        let name = &x.name;
        let val = x.x.unwrap_or(f64::NAN);
        if name == OBJECT_GAP && x.state.is_none() && val.is_finite() {
            object = Some(val);
            continue;
        }
        let Some(k) = name
            .strip_suffix(".t")
            .and_then(|s| gaps.iter().find(|(_, id)| id == s))
            .map(|(k, _)| *k)
            .filter(|_| val.is_finite())
        else {
            return Some(Err(trf(
                "Variable {} cannot be put into the system (only gaps between top-level elements)",
                &[&name],
            )));
        };
        if k == 0 {
            let fields = serde_json::Map::from_iter([("t".to_string(), json!(val))]);
            ops.push(DocOp::SetAir {
                after: None,
                fields,
            });
            continue;
        }
        // swap_gaps と同じ数え方: 前の絞りの後から、要素と空気が交互
        let at = if lead { 2 } else { 0 } + 2 * k - 1;
        let (Some(prev), Some(Block::Air { id, .. })) = (t.blocks.get(at - 1), t.blocks.get(at))
        else {
            return None;
        };
        // 面の厚さのある理想レンズの後ろの間隔: 追跡では理想レンズの厚さとつながった 1 つの厚さなので、
        // 置いた後に足す空気の分を引く（swap --write と同じ）
        let after = thick.iter().find(|x| x.0 == prev.id()).map_or(0.0, |x| x.1);
        let fields = serde_json::Map::from_iter([("t".to_string(), json!(val - after))]);
        ops.push(if id.is_empty() {
            if prev.id().is_empty() {
                return None;
            }
            DocOp::SetAir {
                after: Some(prev.id().to_string()),
                fields,
            }
        } else {
            DocOp::SetBlock {
                block: id.clone(),
                fields,
            }
        });
    }
    ops.extend(lens_ops);
    if let Some(val) = object {
        let front = match apply(t, &ops) {
            Ok(p) => lensbench_project::rows::front(&p),
            Err(e) => return Some(Err(e)),
        };
        let Some(front) = front else {
            return Some(Err(trf(
                "Variable {} cannot be put into the system (the length before the first surface is not known)",
                &[&OBJECT_GAP],
            )));
        };
        let fields =
            serde_json::Map::from_iter([("object_distance".to_string(), json!(val - front))]);
        ops.push(DocOp::SetProject { fields, rows: None });
    }
    match part_names(t, row, ops) {
        Ok(ops) => Some(Ok(ops)),
        Err(e) => Some(Err(e)),
    }
}

/// 組を入れる操作 ops の後に、前の型番から付けた id を新しい型番へ付け直す操作を足す
fn part_names(
    t: &lensbench_project::Project,
    row: &SwapResult,
    mut ops: Vec<DocOp>,
) -> Result<Vec<DocOp>, String> {
    use lensbench_project::doc_ops::{apply, find_block};
    let read = |p: &lensbench_project::Project, id: &str| {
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
