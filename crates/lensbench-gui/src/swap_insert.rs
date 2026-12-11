//! 差し替え探索の結果の行を組合せ（文書）に入れる（swap_panel.rs から分けた）

use serde_json::json;

use lensbench_design::swap::SwapResult;

use crate::combo::{Combo, ElemKind, Pick};
use crate::i18n::trf;

/// 結果の行の組を文書に入れる操作（[`insert_row`] と同じ: 玉をカタログの玉のブロックに置き換え（`replace_block`）、
/// 変数の間隔 dK.t を空気に書く）。入れられなければ理由。文書の並びが組合せの形（要素と空気が交互）でなければ None
pub(crate) fn insert_row_ops(
    t: &lensbench_project::Project,
    row: &SwapResult,
) -> Option<Result<Vec<lensbench_project::doc_ops::DocOp>, String>> {
    use lensbench_project::doc_ops::DocOp;
    use lensbench_project::Block;
    let mut ops = Vec::new();
    for l in &row.lenses {
        let b = &l.block;
        if l.second.is_some() {
            return Some(Err(trf(
                "{} is a pair of lenses, which can't be put into the combination yet (use swap --write)",
                &[&b],
            )));
        }
        let Some(old) = lensbench_project::doc_ops::find_block(&t.blocks, b) else {
            return Some(Err(trf(
                "{} is not in the combination (run again after changing the combination)",
                &[&b],
            )));
        };
        let old = Pick::of_block(&serde_json::to_value(old).ok()?).ok()?;
        let cat = Pick::new_catalog(&l.vendor, &l.part);
        let mut pk = old.retyped(ElemKind::Catalog);
        pk.set_block(cat.typed_block().clone());
        pk.keep_place(&old);
        pk.set_reversed(l.reversed);
        pk.set_stop_front(old.stop_front());
        ops.push(DocOp::ReplaceBlock {
            block: b.clone(),
            with: Box::new(pk.out_block(b)),
        });
    }
    // 間隔の名前（回したときと同じ付け方）と、その空気の前のブロック
    let mut v = serde_json::to_value(t).ok()?;
    let gaps = lensbench_project::swap_gaps(&mut v);
    let lead = lensbench_project::rows::lead_stop(t);
    for x in row.fit.iter().flat_map(|f| &f.vars) {
        let name = &x.name;
        let val = x.x.unwrap_or(f64::NAN);
        let Some(k) = name
            .strip_suffix(".t")
            .and_then(|s| gaps.iter().find(|(_, id)| id == s))
            .map(|(k, _)| *k)
            .filter(|_| val.is_finite())
        else {
            return Some(Err(trf(
                "Variable {} cannot be put into the combination (only gaps dK.t)",
                &[&name],
            )));
        };
        let fields = serde_json::Map::from_iter([("t".to_string(), json!(val))]);
        if k == 0 {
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
    Some(Ok(ops))
}

/// 結果の行の組を組合せに入れる（玉の型番・向き、変数の間隔 dK.t）。`ids` は回したときの組合せの id。
/// 入れられなければ理由
pub(crate) fn insert_row(c: &mut Combo, ids: &[String], row: &SwapResult) -> Result<(), String> {
    let mut n = c.clone();
    for l in &row.lenses {
        let b = &l.block;
        if l.second.is_some() {
            return Err(trf(
                "{} is a pair of lenses, which can't be put into the combination yet (use swap --write)",
                &[&b],
            ));
        }
        let k = ids
            .iter()
            .position(|x| x == b)
            .filter(|&k| k < n.elems().len())
            .ok_or_else(|| {
                trf(
                    "{} is not in the combination (run again after changing the combination)",
                    &[&b],
                )
            })?;
        // カタログの玉に替える。前の玉のファイル（.zmx・ユーザーカタログ）・面の上書き・面の操作は持ち越さない
        let pk = n.elem_mut(k);
        let cat = Pick::new_catalog(&l.vendor, &l.part);
        let old = pk.clone();
        *pk = pk.retyped(ElemKind::Catalog);
        pk.set_block(cat.typed_block().clone());
        // 置き方・ON/OFF・前面の絞りはブロックの中なので、新しいブロックへ移す
        pk.keep_place(&old);
        pk.set_reversed(l.reversed);
        pk.set_stop_front(old.stop_front());
    }
    // 間隔の名前（回したときと同じ付け方）
    let gaps = lensbench_project::swap_gaps(&mut c.project());
    for v in row.fit.iter().flat_map(|f| &f.vars) {
        let name = &v.name;
        let x = v.x.unwrap_or(f64::NAN);
        let k = name
            .strip_suffix(".t")
            .and_then(|s| gaps.iter().find(|(_, id)| id == s))
            .map(|(k, _)| *k)
            .filter(|&k| k <= n.elems().len() && x.is_finite())
            .ok_or_else(|| {
                trf(
                    "Variable {} cannot be put into the combination (only gaps dK.t)",
                    &[&name],
                )
            })?;
        if k == 0 {
            *n.stop_gap_mut() = x;
        } else {
            n.set_air_after(k - 1, x);
        }
    }
    *c = n;
    Ok(())
}
