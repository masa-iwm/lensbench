//! 差し替え探索に渡すプロジェクト（空気に id を付けた写し）と、文書から選べる玉・間隔・状態

use lensbench_docedit::elem::ElemKind;
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::Value;

/// 候補（差し替えられる玉・間隔）
#[derive(Default)]
pub struct Cands {
    /// 玉のブロック (id, 説明)
    pub blocks: Vec<(String, String)>,
    /// id のある空気 (id, 説明)
    pub gaps: Vec<(String, String)>,
    /// プロジェクトの状態の名前（複数の状態で同時に評価するときに選ぶ）
    pub states: Vec<String>,
    /// 名前の欄の補完の候補
    pub sys: std::rc::Rc<crate::run_set::names::Sys>,
    /// 変数のプロジェクトの値（出発点の表の空のセルに薄く出す。間隔 `dk.t` の厚さ）
    pub base: Vec<(String, f64)>,
}

/// 最上位の並びの、id の空気の厚さ
fn air_t(p: &Value, id: &str) -> Option<f64> {
    p["blocks"].as_array()?.iter().find(|b| b["id"] == id)?["t"].as_f64()
}

/// 文書の正 t の JSON の空気に id（d0・d1…）を付けたもの、玉の候補（最上位の並びのカタログの玉と理想レンズ）、
/// 間隔の候補、状態の名前
pub fn doc_project(t: &lensbench_project::Project) -> (Value, Cands) {
    use lensbench_docedit::row_view;
    let mut p = serde_json::to_value(t).unwrap_or_default();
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
    let n = rows.len();
    for (k, id) in lensbench_project::swap_gaps(&mut p) {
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
