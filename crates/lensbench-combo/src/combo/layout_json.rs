//! serve の layout・load の返事から読む小さな部品

use serde_json::Value;

/// serve の `blocks`（load・layout の返事）: id のあるブロック・群と、その往路の面の範囲
pub fn block_spans(v: &Value) -> Vec<(String, Vec<[usize; 2]>)> {
    runs_of(v, "forward")
}

/// serve の `blocks` の、鏡の `back`・光束の `turn` で戻る復路の面の範囲
pub fn block_back_spans(v: &Value) -> Vec<(String, Vec<[usize; 2]>)> {
    runs_of(v, "back")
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

/// 要素ごとの面の範囲（[`super::LayoutData::spans_for`]）。blocks は serve の `blocks`、stop は絞りの面（表の行から
/// 引けるので、レイアウト図の結果を作らずに引ける）
pub fn spans_in(
    blocks: &[(String, Vec<[usize; 2]>)],
    stop: Option<usize>,
    ids: &[String],
    lead_stop: bool,
) -> Vec<Option<[usize; 2]>> {
    let mut v: Vec<Option<[usize; 2]>> = Vec::with_capacity(ids.len());
    let mut prev = if lead_stop { stop } else { None };
    for id in ids {
        // 空の id（OFF の要素）は系に無い
        let s = (!id.is_empty())
            .then(|| block_after(blocks, id, prev, ids))
            .flatten();
        if let Some(s) = s {
            prev = Some(s[1]);
        }
        v.push(s);
    }
    v
}

/// id のブロックの、面 after より後の往路の通りの範囲。続く通りは、ほかの要素（ids）の面が間に入るまでつなぐ
pub fn block_after(
    blocks: &[(String, Vec<[usize; 2]>)],
    id: &str,
    after: Option<usize>,
    ids: &[String],
) -> Option<[usize; 2]> {
    let (_, all) = blocks.iter().find(|(n, _)| n == id)?;
    let mut sp: Vec<[usize; 2]> = all.clone();
    sp.sort();
    let first = sp
        .iter()
        .copied()
        .find(|s| after.is_none_or(|a| s[0] > a))
        .or_else(|| sp.first().copied())?;
    let limit = blocks
        .iter()
        .filter(|(n, _)| n != id && ids.contains(n))
        .flat_map(|(_, s)| s.iter().map(|x| x[0]))
        .filter(|&x| x > first[0])
        .min()
        .unwrap_or(usize::MAX);
    let end = sp
        .iter()
        .filter(|s| s[0] >= first[0] && s[0] < limit)
        .map(|s| s[1])
        .max()
        .unwrap_or(first[1]);
    Some([first[0], end])
}
