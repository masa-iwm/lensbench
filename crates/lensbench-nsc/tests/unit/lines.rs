//! `lensbench_nsc::lines` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_nsc::lines::spread;

#[test]
fn spread_picks_evenly_and_keeps_pairs() {
    assert!(spread(10, 0).is_empty());
    assert_eq!(spread(4, 10), vec![0, 1, 2, 3]);
    assert_eq!(spread(100, 10), (0..100).step_by(10).collect::<Vec<_>>());
    assert_eq!(spread(90, 10), (0..90).step_by(10).collect::<Vec<_>>());
    assert!(spread(882, 100).iter().all(|i| i % 2 == 0));
}
