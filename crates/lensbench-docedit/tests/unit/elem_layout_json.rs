//! `lensbench_docedit::elem::layout_json` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_docedit::elem::layout_json::*;

/// 要素ごとの範囲は、前の要素より後の 1 続きの通り（ブロックが行き来する系・同じ id・OFF の要素・玉の中の折り返し）
#[test]
fn spans_are_the_next_run_of_each_element() {
    let b = |n: &str, s: &[[usize; 2]]| (n.to_string(), s.to_vec());
    let blocks = vec![
        b("a", &[[1, 3], [20, 22]]),
        b("b", &[[4, 6], [16, 19]]),
        // 面 9 で折り返し、復路の面 10 でもう一度折り返す
        b("c", &[[7, 9], [11, 15]]),
        b("a", &[[30, 31]]),
        b("d", &[[23, 29]]),
    ];
    let ids = ["a", "b", "", "c", "b", "a", "d", "z"].map(String::from);
    let got = spans_in(&blocks, None, &ids, false);
    let want = [
        Some([1, 3]),
        Some([4, 6]),
        None,
        Some([7, 9]),
        Some([16, 19]),
        Some([20, 22]),
        Some([23, 29]),
        None,
    ];
    assert_eq!(got, want);
    // 前の絞り（面 2）より後から
    assert_eq!(
        spans_in(&blocks, Some(2), &ids[..1], true),
        [Some([20, 22])]
    );
}
