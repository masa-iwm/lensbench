//! 差し替え探索の結果の行を組合せ（文書）に入れる（swap_panel.rs から分けた）

use serde_json::json;

use lensbench_design::swap::SwapResult;

#[cfg(test)]
use crate::combo::Combo;
use crate::combo::{ElemKind, Pick};
use crate::i18n::trf;

/// 結果の行の組を文書に入れる操作（組合せに入れる前の当て方と同じ: 玉をカタログの玉のブロックに置き換え
/// （`replace_block`）、変数の間隔 dK.t を空気に書く）。入れられなければ理由。置く先の空気を指せない形（id の無い
/// ブロックの後の id の無い空気）なら None
pub(crate) fn insert_row_ops(
    t: &lensbench_project::Project,
    row: &SwapResult,
) -> Option<Result<Vec<lensbench_project::doc_ops::DocOp>, String>> {
    use lensbench_design::swap::{pair_gap_var, placed_blocks};
    use lensbench_project::doc_ops::DocOp;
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
                "{} is not in the combination (run again after changing the combination)",
                &[&b],
            )));
        }
        // 理想レンズの所・2 枚組は、置くブロックの並びに置き換える（swap --write と同じ形）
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
            Ok(Some(new)) => {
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
                continue;
            }
            Ok(None) => {}
        }
        let old = lensbench_project::doc_ops::find_block(&t.blocks, b)?;
        let old = Pick::of_block(&serde_json::to_value(old).ok()?).ok()?;
        let cat = Pick::new_catalog(&l.vendor, &l.part);
        let mut pk = old.retyped(ElemKind::Catalog);
        pk.set_block(cat.typed_block().clone());
        pk.keep_place(&old);
        pk.set_reversed(l.reversed);
        pk.set_stop_front(old.stop_front());
        lens_ops.push(DocOp::ReplaceBlock {
            block: b.clone(),
            with: Box::new(pk.out_block(b)),
        });
    }
    // 間隔は置き換える前の文書に当てる（理想レンズの後ろに足す空気より先に、元の空気へ書く）
    let mut ops = Vec::new();
    // 間隔の名前（回したときと同じ付け方）と、その空気の前のブロック
    let mut v = serde_json::to_value(t).ok()?;
    let gaps = lensbench_project::swap_gaps(&mut v);
    let lead = lensbench_project::rows::lead_stop(t);
    for x in vars.iter().filter(|x| !pair_gaps.contains(&x.name)) {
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
    Some(Ok(ops))
}

/// 結果の行の組を組合せに入れる（玉の型番・向き、変数の間隔 dK.t）。`ids` は回したときの組合せの id。
/// 入れられなければ理由（前の当て方。試験で [`insert_row_ops`] と比べる）
#[cfg(test)]
pub(crate) fn insert_row(c: &mut Combo, ids: &[String], row: &SwapResult) -> Result<(), String> {
    let mut n = c.clone();
    for l in &row.lenses {
        let b = &l.block;
        if l.second.is_some() {
            return Err(trf(
                "{} is a pair of lenses, which can only be put into a combination of blocks (use swap --write)",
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
        if lensbench_design::swap::is_ideal_lens(&n.elems()[k].out_block(b)) {
            return Err(trf(
                "{} is an ideal lens, which can only be put into a combination of blocks (use swap --write)",
                &[&b],
            ));
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_core::catalog::{LensCatalog, ZmxFileSource};
    use lensbench_design::swap::{SwapSearch, SwapSpec};
    use lensbench_project::{Env, Project};
    use std::path::PathBuf;

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// 理想レンズの所に 2 枚組を置く見本（P22）を回し、結果を文書の操作で入れた文書が `swap --write`
    /// （[`SwapSearch::fitted_project`]）と同じ。理想レンズに面の厚さがあれば後ろの空気も同じ
    #[test]
    fn ideal_and_pair_rows_go_in_like_swap_write() {
        let cat =
            LensCatalog::load(&[root().join("examples/lenses/LB")], &[&ZmxFileSource]).unwrap();
        let env = Env {
            step_files: None,
            base: root().join("examples/projects"),
            glass_dirs: vec![root().join("tests/glass")],
            catalog: None,
        };
        let text =
            std::fs::read_to_string(root().join("examples/projects/P22_swap_ideal_pair.json"))
                .unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
        for (thick, pair) in [(0.0, true), (2.5, true), (2.5, false)] {
            v["blocks"][2]["surfaces"][0]["t"] = json!(thick);
            let mut sp = v["design"]["swap"].clone();
            if !pair {
                sp["slots"][0].as_object_mut().unwrap().remove("pair");
            }
            let p = Project::from_json(&v.to_string()).unwrap();
            let spec = SwapSpec::from_json(&sp.to_string()).unwrap();
            let s = SwapSearch::new(&p, &env, &cat, spec).unwrap();
            let mut rows = s.run(Some(2));
            lensbench_design::swap::sort_results(&mut rows);
            assert!(!rows.is_empty());
            for r in rows.iter().take(3) {
                let (want, notes) = s.fitted_project(r).unwrap();
                assert!(notes.is_empty(), "{notes:?}");
                let ops = insert_row_ops(&p, r)
                    .expect("the document is in the combination's shape")
                    .unwrap();
                let got = lensbench_project::doc_ops::apply(&p, &ops).unwrap();
                assert_eq!(
                    serde_json::to_value(&got.blocks).unwrap(),
                    serde_json::to_value(&want.blocks).unwrap(),
                    "thickness {thick}, pair {pair}"
                );
                assert_eq!(r.lenses[0].second.is_some(), pair);
            }
        }
    }
}
