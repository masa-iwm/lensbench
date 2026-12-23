//! 組んだ系の面と、要素の面の番号の対応（面の行の基本の値・絞りの候補・系の通しの面番号）

use std::collections::HashMap;

use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::{place_fields, ElemKind};
use lensbench_docedit::face_items::CB_FIELD;
use serde_json::Value;

use super::{Face, Id};
use crate::lens_data::{elem_spans, face_value, BlockSpans, Row};

/// 要素の id・要素の中の番号 → 系の面
pub type FaceIndex = HashMap<(Id, usize), usize>;

/// 今の系の要素の面（今の経路の要素だけ）
#[derive(Debug, Clone, Default)]
pub struct SysFaces {
    /// 座標ブレークを除いた番号で
    pub faces: FaceIndex,
    /// 座標ブレークだけを数えた番号で
    pub breaks: FaceIndex,
}

impl SysFaces {
    /// 組んだ系の行 rows・ブロックの面の範囲 blocks（往路）と、今の状態の要素 view から
    pub fn new(rows: &[Row], blocks: &BlockSpans, view: &DocView) -> SysFaces {
        let mut out = SysFaces::default();
        if rows.is_empty() {
            return out;
        }
        let ids = view.span_ids();
        for (k, span) in elem_spans(&ids, blocks, view.lead_stop, rows)
            .into_iter()
            .enumerate()
        {
            let Some([a, b]) = span else { continue };
            let Some(id) = ids.get(k).filter(|id| !id.is_empty()) else {
                continue;
            };
            let of = |cb: bool| -> Vec<usize> {
                (a..=b)
                    .filter(|&j| rows.get(j).is_some_and(|r| r.is_cb() == cb))
                    .collect()
            };
            for (i, j) in of(false).into_iter().enumerate() {
                out.faces.insert((id.clone(), i), j);
            }
            for (i, j) in own_breaks(view, k, of(true)).iter().enumerate() {
                out.breaks.insert((id.clone(), i), *j);
            }
        }
        out
    }

    /// 要素 id の面 i（cb なら座標ブレークだけを数えた番号）の、系の通しの面番号（物体面が 0）
    pub fn surf_no(&self, id: &str, i: usize, cb: bool) -> Option<usize> {
        let map = if cb { &self.breaks } else { &self.faces };
        map.get(&(id.to_string(), i)).copied()
    }

    /// 絞りにできる面（経路の順、面の順）
    pub fn stops(&self) -> Vec<(Id, usize)> {
        let mut v: Vec<(Id, usize)> = self.faces.keys().cloned().collect();
        v.sort_by_key(|k| self.faces[k]);
        v
    }

    /// 面の行 f の、今の系の値（座標ブレークの項目は座標ブレークの番号で引く）
    pub fn now(&self, rows: &[Row], f: &Face) -> Option<Value> {
        let (cb, field) = match f.field.strip_prefix(CB_FIELD) {
            Some(k) => (true, k),
            None => (false, f.field.as_str()),
        };
        face_value(rows.get(self.surf_no(&f.id, f.surf, cb)?)?, field)
    }
}

/// 要素 k の範囲の座標ブレークの行 js のうち、要素の面のもの。偏心・傾きを付けた要素の入口・戻りの座標ブレークは要素の
/// 面ではなく、鏡の座標ブレークは傾きのものだけ
fn own_breaks(view: &DocView, k: usize, mut js: Vec<usize>) -> Vec<usize> {
    if view.kind(k) == ElemKind::Mirror {
        return Vec::new();
    }
    // 行のブロックは今の状態を当てたもの
    let moved = (view.rows.get(k).and_then(|r| r.block.place()))
        .filter(|_| place_fields(view.kind(k)))
        .is_some_and(|pl| pl.decenter.iter().chain(&pl.tilt).any(|v| *v != 0.0));
    if moved {
        if js.len() < 2 {
            return Vec::new();
        }
        js.pop();
        js.remove(0);
    }
    js
}
