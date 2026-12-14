//! `lensbench_docedit::combo::layout_json` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_docedit::combo::layout_json::*;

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
