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
    let ix = SpanIndex::new(blocks, ids);
    for id in ids {
        // 空の id（OFF の要素）は系に無い
        let s = (!id.is_empty()).then(|| ix.after(id, prev)).flatten();
        if let Some(s) = s {
            prev = Some(s[1]);
        }
        v.push(s);
    }
    v
}

/// 要素の面の範囲を引く表（[`block_after`] を要素ごとに呼ぶと、ブロックを毎回回し id を文字列で比べるので要素の数の
/// 3 乗になる。数百面の系でレイアウト図のフレームの 3 割を占めていた）: id → ブロックの番号と、要素（ids）のブロックの
/// 通りの始めの面（昇順、ブロックの番号つき）
struct SpanIndex<'a> {
    blocks: &'a [(String, Vec<[usize; 2]>)],
    by_id: std::collections::HashMap<&'a str, usize>,
    starts: Vec<(usize, usize)>,
}

impl<'a> SpanIndex<'a> {
    fn new(blocks: &'a [(String, Vec<[usize; 2]>)], ids: &[String]) -> Self {
        let mut by_id = std::collections::HashMap::with_capacity(blocks.len());
        for (k, (n, _)) in blocks.iter().enumerate() {
            // 同じ id のブロックが重なれば最初のもの（[`block_after`] の find と同じ）
            by_id.entry(n.as_str()).or_insert(k);
        }
        let used: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
        let mut starts: Vec<(usize, usize)> = (blocks.iter().enumerate())
            .filter(|(_, (n, _))| used.contains(n.as_str()))
            .flat_map(|(k, (_, s))| s.iter().map(move |x| (x[0], k)))
            .collect();
        starts.sort_unstable();
        SpanIndex {
            blocks,
            by_id,
            starts,
        }
    }

    /// [`block_after`] と同じ
    fn after(&self, id: &str, after: Option<usize>) -> Option<[usize; 2]> {
        let &k = self.by_id.get(id)?;
        let mut sp: Vec<[usize; 2]> = self.blocks[k].1.clone();
        sp.sort();
        let first = sp
            .iter()
            .copied()
            .find(|s| after.is_none_or(|a| s[0] > a))
            .or_else(|| sp.first().copied())?;
        // ほかの要素のブロック（同じ id でないもの）の通りの始めで、first より後の最初のもの
        let from = self.starts.partition_point(|&(x, _)| x <= first[0]);
        let limit = self.starts[from..]
            .iter()
            .find(|&&(_, j)| self.blocks[j].0 != id)
            .map_or(usize::MAX, |&(x, _)| x);
        let end = sp
            .iter()
            .filter(|s| s[0] >= first[0] && s[0] < limit)
            .map(|s| s[1])
            .max()
            .unwrap_or(first[1]);
        Some([first[0], end])
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 表で引く範囲は、要素ごとに [`block_after`] で引くのと同じ（ブロックが行き来する系・同じ id・OFF の要素も）
    #[test]
    fn spans_in_matches_block_after() {
        let b = |n: &str, s: &[[usize; 2]]| (n.to_string(), s.to_vec());
        let blocks = vec![
            b("a", &[[1, 3], [20, 22]]),
            b("b", &[[4, 6], [16, 19]]),
            b("c", &[[7, 9], [10, 15]]),
            b("x", &[[9, 10]]),
            b("a", &[[30, 31]]),
            b("d", &[[23, 29]]),
        ];
        let ids: Vec<String> = ["a", "b", "", "c", "b", "a", "d", "z"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        for lead in [false, true] {
            let mut want = Vec::new();
            let mut prev = if lead { Some(0) } else { None };
            for id in &ids {
                let s = (!id.is_empty())
                    .then(|| block_after(&blocks, id, prev, &ids))
                    .flatten();
                if let Some(s) = s {
                    prev = Some(s[1]);
                }
                want.push(s);
            }
            assert_eq!(spans_in(&blocks, Some(0), &ids, lead), want);
        }
    }
}
