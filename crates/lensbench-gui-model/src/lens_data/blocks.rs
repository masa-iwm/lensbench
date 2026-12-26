//! 玉・群の木とロック

use std::collections::BTreeSet;

use super::{Col, Row, Unit};

/// 表のブロック（木の節）
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub name: String,
    /// 面（光の通る順、重なりなし）
    pub surfs: Vec<usize>,
    /// 親のブロック（None は最上位）
    pub parent: Option<usize>,
}

/// 玉・群を面の範囲の入れ子で木にする。読込で作った玉は、名前のあるブロックの中にあれば外す。同じ面の組は最初の 1 つ。
/// ただし名前のあるブロック同士（1 つの要素だけの群と、その要素など）は両方残し、後に出てきた方を外にする（系の玉・群は
/// 内側から定義する）
pub fn tree(units: &[Unit]) -> Vec<Block> {
    let sets: Vec<BTreeSet<usize>> = units
        .iter()
        .map(|u| u.spans.iter().flat_map(|s| s[0]..=s[1]).collect())
        .collect();
    let mut keep: Vec<usize> = Vec::new();
    for (i, u) in units.iter().enumerate() {
        let same =
            |j: usize| sets[j] == sets[i] && (u.auto || units[j].auto || units[j].name == u.name);
        if sets[i].is_empty() || keep.iter().any(|&j| same(j)) {
            continue;
        }
        if u.auto
            && units
                .iter()
                .enumerate()
                .any(|(j, w)| !w.auto && sets[i].is_subset(&sets[j]))
        {
            continue;
        }
        keep.push(i);
    }
    keep.sort_by_key(|&i| {
        (
            sets[i].first().copied(),
            std::cmp::Reverse(sets[i].len()),
            std::cmp::Reverse(i),
        )
    });
    // 外のブロック: 面の組をすっかり含む、より大きいか、同じ大きさで後に出てきたブロックのうち一番内側
    let parent = |i: usize| {
        keep.iter()
            .enumerate()
            .filter(|(_, &j)| {
                j != i && sets[i].is_subset(&sets[j]) && (sets[j].len() > sets[i].len() || j > i)
            })
            .min_by_key(|(_, &j)| (sets[j].len(), j))
            .map(|(b, _)| b)
    };
    keep.iter()
        .map(|&i| Block {
            name: units[i].name.clone(),
            surfs: sets[i].iter().copied().collect(),
            parent: parent(i),
        })
        .collect()
}

/// 面 after の後に落とした品を差し込む番号（spans は要素ごとの面の範囲）: 面 after を持つ要素の後ろ。要素の外の面なら、
/// その面より前の要素の後ろ
pub fn insert_after_face(spans: &[Option<[usize; 2]>], after: usize) -> usize {
    spans
        .iter()
        .rposition(|s| s.is_some_and(|s| s[0] <= after))
        .map_or(0, |k| k + 1)
}

/// 面 after の後に落とした品が入る所の、すぐ上の面（落とす前に線を引く行）。1 つの要素の面の間には入らないので、面 after を
/// 持つ要素の最後の面
pub fn insert_line(spans: &[Option<[usize; 2]>], after: usize) -> usize {
    let at = spans
        .iter()
        .flatten()
        .find(|s| s[0] <= after && after <= s[1]);
    at.map_or(after, |s| s[1])
}

/// 組合せの要素ごとの面の範囲（最初・最後）。要素のブロックの id で serve の `blocks` から引く（組合せの図と同じ、
/// [`lensbench_draw::blocks::spans_in`]）
pub fn elem_spans(
    ids: &[String],
    blocks: &[(String, Vec<[usize; 2]>)],
    lead_stop: bool,
    rows: &[Row],
) -> Vec<Option<[usize; 2]>> {
    // ブロックの表は写さない（画面ごとに呼ぶ）
    lensbench_draw::blocks::spans_in(blocks, rows.iter().position(|r| r.stop), ids, lead_stop)
}

/// 最上位から name までのブロックの名前
pub fn path_to(blocks: &[Block], name: &str) -> Option<Vec<String>> {
    let mut i = blocks.iter().position(|b| b.name == name)?;
    let mut v = vec![blocks[i].name.clone()];
    while let Some(p) = blocks[i].parent {
        v.push(blocks[p].name.clone());
        i = p;
    }
    v.reverse();
    Some(v)
}

/// 面 j がロックしたブロックの中か
pub fn locked_at(blocks: &[Block], locked: &BTreeSet<String>, j: usize) -> Option<String> {
    blocks
        .iter()
        .find(|b| locked.contains(&b.name) && b.surfs.contains(&j))
        .map(|b| b.name.clone())
}

/// 面 j の欄 col を書き換えられないロックのブロック。ロックは中身（面・ガラス）だけを止め、
/// ブロックの最後の面の厚さ（= ブロックの後の間隔）は変えられる
pub fn locked_cell(
    blocks: &[Block],
    locked: &BTreeSet<String>,
    j: usize,
    col: Col,
) -> Option<String> {
    blocks
        .iter()
        .find(|b| {
            locked.contains(&b.name)
                && b.surfs.contains(&j)
                && !(col == Col::T && b.surfs.iter().max() == Some(&j))
        })
        .map(|b| b.name.clone())
}

/// ブロック i がロックされているか（親がロックされていても）
pub fn block_locked(blocks: &[Block], locked: &BTreeSet<String>, mut i: usize) -> bool {
    loop {
        if locked.contains(&blocks[i].name) {
            return true;
        }
        match blocks[i].parent {
            Some(p) => i = p,
            None => return false,
        }
    }
}
