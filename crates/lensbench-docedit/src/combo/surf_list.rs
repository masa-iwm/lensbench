//! 面の並びの要素（[`ElemKind::Surfaces`]）: surfaces のブロックをそのまま持つ（文書モデル 3 段目）。面の表の行は
//! ブロックの面から読み、変えたら面に書き戻す（ブロックのほかの項目は残す）

use crate::combo::prelude::*;
use lensbench_project::Block;
use serde_json::Value;

use super::{ElemKind, SurfRow};

/// 面の並びの要素の欄（要素のブロック [`lensbench_project::Block`] に）
pub trait SurfListEdit {
    /// 面の並びの行（面の並びでなければ空）
    fn surf_rows(&self) -> Vec<SurfRow>;
    /// 面の並びの行の数
    fn surf_count(&self) -> usize;
    /// 面の並びの行をブロックの面に書く
    fn set_surf_rows(&mut self, rows: &[SurfRow]);
}

impl SurfListEdit for Block {
    fn surf_rows(&self) -> Vec<SurfRow> {
        if self.kind() != ElemKind::Surfaces {
            return Vec::new();
        }
        match self {
            Block::Surfaces { surfaces, .. } => surfaces
                .iter()
                .map(|q| crate::combo_from::row(&serde_json::to_value(q).unwrap_or_default()))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn surf_count(&self) -> usize {
        match self {
            Block::Surfaces { surfaces, .. } => surfaces.len(),
            _ => 0,
        }
    }

    fn set_surf_rows(&mut self, rows: &[SurfRow]) {
        let Ok(ss) = serde_json::from_value::<Vec<lensbench_project::SurfSpec>>(Value::Array(
            rows.iter().map(compact).collect(),
        )) else {
            return;
        };
        match self {
            Block::Surfaces { surfaces, .. } => *surfaces = ss,
            b => {
                *b = Block::Surfaces {
                    id: String::new(),
                    surfaces: ss,
                    place: Default::default(),
                    faces: Default::default(),
                }
            }
        }
    }
}

/// 面の並び ss を欄の行にして書き戻した形（既定の値の項目は書かない。平面は半径を書かない）。書けなければ None
pub(crate) fn rows_written(
    ss: &[lensbench_project::SurfSpec],
) -> Option<Vec<lensbench_project::SurfSpec>> {
    let rows: Vec<Value> = ss
        .iter()
        .map(|s| {
            let v = serde_json::to_value(s).ok()?;
            Some(compact(&crate::combo_from::row(&v)))
        })
        .collect::<Option<_>>()?;
    serde_json::from_value(Value::Array(rows)).ok()
}

/// 面の JSON（既定の値の項目は書かない。読んだプロジェクトの面と同じ形）
fn compact(r: &SurfRow) -> Value {
    let mut v = r.json();
    if let Some(o) = v.as_object_mut() {
        o.retain(|k, x| match k.as_str() {
            "conic" => x.as_f64() != Some(0.0),
            "asph" => x.as_array().is_none_or(|a| !a.is_empty()),
            "medium" | "coating" | "comment" => !x.is_null() && x.as_str() != Some(""),
            _ => true,
        });
    }
    v
}
