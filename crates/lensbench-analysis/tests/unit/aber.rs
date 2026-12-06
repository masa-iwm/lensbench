//! `lensbench_analysis::aber` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::aber::*;

#[test]
fn fan_points_are_symmetric() {
    assert_eq!(fan_points(2), vec![-1.0, -0.5, 0.0, 0.5, 1.0]);
    assert_eq!(fan_points(0), vec![-1.0, 0.0, 1.0]);
}
