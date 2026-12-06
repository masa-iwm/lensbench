//! `lensbench_core::history` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::history::*;

#[test]
fn record_step_and_depth() {
    let mut h: History<i32> = History::new(3);
    for i in 0..5 {
        h.record(i, format!("to {}", i + 1));
    }
    // 深さ 3: 古い段 0・1 は捨てる
    assert_eq!(h.len(true), 3);
    assert_eq!(
        h.labels(true).cloned().collect::<Vec<_>>(),
        ["to 5", "to 4", "to 3"]
    );
    // 今は 5。戻すと 4、3。やり直すと 4
    assert_eq!(h.step(5, true), Some(4));
    assert_eq!(h.step(4, true), Some(3));
    assert_eq!(
        h.labels(false).cloned().collect::<Vec<_>>(),
        ["to 4", "to 5"]
    );
    assert_eq!(h.step(3, false), Some(4));
    assert_eq!(h.len(false), 1);
    // 新しい変更でやり直す段は捨てる
    h.record(4, "x".into());
    assert!(h.is_empty(false));
    assert_eq!(h.step(9, false), None);
    // まとめる: 段は増えず、やり直す段は捨てる
    h.step(5, true);
    h.record_or_merge(4, "y".into(), true);
    assert_eq!(h.len(true), 2);
    assert!(h.is_empty(false));
}
