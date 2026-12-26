//! serve の `layout`・`load` の返事の `blocks`（id のあるブロック・群が通る面の範囲）と点の並び

use serde_json::Value;

/// serve の `blocks`（load・layout の返事）: id のあるブロック・群と、その往路の面の範囲
pub fn block_spans(v: &Value) -> Vec<(String, Vec<[usize; 2]>)> {
    runs_of(v, "forward")
}

/// serve の `blocks` の、鏡の `back`・光束の `turn` で戻る復路の面の範囲
pub fn block_back_spans(v: &Value) -> Vec<(String, Vec<[usize; 2]>)> {
    runs_of(v, "back")
}

/// serve の `blocks` の、光束の `turn` で折り返しながらたどった面: [系の面, 要素の面の番号（座標ブレークを除く）]
pub fn block_turned(v: &Value) -> Vec<(String, Vec<[usize; 2]>)> {
    let mut out = runs_of(v, "turned");
    out.retain(|b| !b.1.is_empty());
    out
}

/// インポートの中にある前後の長さ [mm]（文書のブロックからは分からない）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inside {
    /// インポートのブロックの id
    pub id: String,
    /// 最初の面の前
    pub head: f64,
    /// 最後の面の後ろ
    pub tail: f64,
}

/// serve の `blocks` の、インポートの中にある前後の長さ（どちらも 0 なら入れない）
pub fn block_inside(v: &Value) -> Vec<Inside> {
    let of = |b: &Value| {
        let (head, tail) = (b["head"].as_f64(), b["tail"].as_f64());
        let id = b["id"].as_str().filter(|_| head.or(tail).is_some())?;
        Some(Inside {
            id: id.to_string(),
            head: head.unwrap_or(0.0),
            tail: tail.unwrap_or(0.0),
        })
    };
    (v["blocks"].as_array().into_iter().flatten())
        .filter_map(of)
        .collect()
}

fn runs_of(v: &Value, key: &str) -> Vec<(String, Vec<[usize; 2]>)> {
    let us = |x: &Value| x.as_u64().unwrap_or(0) as usize;
    v["blocks"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|b| {
                    (
                        b["id"].as_str().unwrap_or_default().to_string(),
                        b[key]
                            .as_array()
                            .map(|a| a.iter().map(|x| [us(&x[0]), us(&x[1])]).collect())
                            .unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn pts(v: &Value) -> Vec<[f64; 2]> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?]))
                .collect()
        })
        .unwrap_or_default()
}

/// 要素ごとの面の範囲（[`crate::layout::LayoutData::spans_for`]）。blocks は serve の `blocks`、stop は絞りの面（表の行から
/// 引けるので、レイアウト図の結果を作らずに引ける）。範囲は前の要素より後の、往路の 1 続きの通り（光束の `turn` で
/// 玉の中で折り返すと、折り返す面まで）
pub fn spans_in(
    blocks: &[(String, Vec<[usize; 2]>)],
    stop: Option<usize>,
    ids: &[String],
    lead_stop: bool,
) -> Vec<Option<[usize; 2]>> {
    // id → 通りの範囲（要素ごとにブロックを回して id を比べない）。同じ id のブロックが重なれば最初のもの
    let mut by_id: std::collections::HashMap<&str, &[[usize; 2]]> =
        std::collections::HashMap::with_capacity(blocks.len());
    for (n, s) in blocks {
        by_id.entry(n.as_str()).or_insert(s);
    }
    let mut prev = if lead_stop { stop } else { None };
    let mut span = |id: &String| {
        // 空の id（OFF の要素）は系に無い
        let sp = by_id.get(id.as_str()).filter(|_| !id.is_empty())?;
        let next = sp.iter().filter(|s| prev.is_none_or(|a| s[0] > a)).min();
        let s = *next.or_else(|| sp.iter().min())?;
        prev = Some(s[1]);
        Some(s)
    };
    ids.iter().map(&mut span).collect()
}

#[cfg(test)]
#[path = "blocks_tests.rs"]
mod tests;
