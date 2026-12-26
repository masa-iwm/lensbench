//! 差し替え探索に渡すプロジェクト（空気に id を付けた写し）と、文書から選べる玉・間隔・状態

use lensbench_docedit::elem::ElemKind;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::air_name;
use serde_json::Value;

use super::insert::OBJECT_GAP;

/// 候補（差し替えられる玉・間隔）
#[derive(Default)]
pub struct Cands {
    /// 玉のブロック (id, 説明)
    pub blocks: Vec<(String, String)>,
    /// id のある空気 (id, 説明)。有限の物体なら、先頭に物体面の厚さ (`0`, 説明)
    pub gaps: Vec<(String, String)>,
    /// プロジェクトの状態の名前（複数の状態で同時に評価するときに選ぶ）
    pub states: Vec<String>,
    /// 名前の欄の補完の候補
    pub sys: std::rc::Rc<crate::run_set::names::Sys>,
    /// 変数のプロジェクトの値（出発点の表の空のセルに薄く出す。間隔 `L1_air.t` の厚さ）
    pub base: Vec<(String, f64)>,
}

/// 最上位の並びの、id の空気の厚さ
fn air_t(p: &Value, id: &str) -> Option<f64> {
    p["blocks"].as_array()?.iter().find(|b| b["id"] == id)?["t"].as_f64()
}

/// 文書の正 t の JSON の最上位の並びの空気に id を付けたものと、間隔の (要素の番号, 名前)。id の無い空気は前の要素の名前から
/// （`L1_air`。[`crate::run_set::doc_vars::air_names`] と同じ）。並びの順の `d1` は、並べ替えると別の間隔になるので付けない。
/// 前の絞りの後の間隔だけは `d0`
pub fn named_gaps(t: &lensbench_project::Project) -> (Value, Vec<(usize, String)>) {
    let mut p = serde_json::to_value(t).unwrap_or_default();
    let taken = lensbench_project::refs::ids(&p);
    let mut prev = String::new();
    for b in p["blocks"].as_array_mut().into_iter().flatten() {
        let id = b["id"].as_str().unwrap_or_default().to_string();
        if b["type"] == "air" && id.is_empty() && !prev.is_empty() {
            b["id"] = air_name(&taken, &prev).into();
        }
        prev = if b["type"] == "air" {
            String::new()
        } else {
            id
        };
    }
    let gaps = lensbench_project::swap_gaps(&mut p);
    (p, gaps)
}

/// 並びの順の間隔の名前（`d1`。CLI で書く形）と、同じ間隔の名前（[`named_gaps`]）
pub fn gap_names(t: &lensbench_project::Project) -> Vec<(String, String)> {
    let mut p = serde_json::to_value(t).unwrap_or_default();
    let own = lensbench_project::refs::ids(&p);
    let old = lensbench_project::swap_gaps(&mut p);
    let new = named_gaps(t).1;
    (old.into_iter())
        .filter(|(_, id)| !own.contains(id))
        .filter_map(|(k, id)| Some((id, new.iter().find(|x| x.0 == k)?.1.clone())))
        .collect()
}

/// 文書の正 t の JSON の空気に id を付けたもの（[`named_gaps`]）、玉の候補（最上位の並びのカタログの玉と理想レンズ）、
/// 間隔の候補、状態の名前
pub fn doc_project(t: &lensbench_project::Project) -> (Value, Cands) {
    use lensbench_docedit::row_view;
    let (p, gaps) = named_gaps(t);
    // 最上位の並び（BS の口の先でない）の経路の行
    let rows: Vec<_> = lensbench_project::rows::rows(t)
        .into_iter()
        .take_while(|r| {
            !r.node
                .0
                .iter()
                .any(|s| matches!(s, lensbench_project::NodeStep::Arm(..)))
        })
        .collect();
    let mut cands = Cands {
        states: t.states.iter().map(|s| s.name.clone()).collect(),
        ..Default::default()
    };
    // 有限の物体なら、物体面から最初の面までも間隔（面の番号 0 の厚さ `0.t`）
    let front = lensbench_project::rows::front(t);
    if let (Some(d), Some(front)) = (t.object_distance, front) {
        cands.base.push((OBJECT_GAP.into(), d + front));
        let id = OBJECT_GAP.trim_end_matches(".t");
        cands
            .gaps
            .push((id.into(), tr("Object → first surface").into()));
    }
    let n = rows.len();
    for (k, id) in gaps {
        if k > n {
            continue;
        }
        if let Some(x) = air_t(&p, &id) {
            cands.base.push((format!("{id}.t"), x));
        }
        let desc = if k == 0 {
            tr("Stop → first element").to_string()
        } else if k == n {
            trf("{} → image", &[&rows[k - 1].id])
        } else {
            trf("after {}", &[&rows[k - 1].id])
        };
        cands.gaps.push((id, desc));
    }
    for r in &rows {
        let kind = row_view::kind(&r.block);
        let ideal = kind == ElemKind::Surfaces && lensbench_design::swap::is_ideal_lens(&r.block);
        if (kind == ElemKind::Catalog && r.block.item_source().is_none()) || ideal {
            cands.blocks.push((r.id.clone(), row_view::label(r)));
        }
    }
    (p, cands)
}
