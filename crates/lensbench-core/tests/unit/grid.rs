//! `lensbench_core::grid` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::grid::*;

#[test]
fn rows_and_flat_agree() {
    let g = Grid2::from_rows(
        vec![0.0, 1.0, 2.0],
        vec![10.0, 20.0],
        vec![vec![1, 2, 3], vec![4, 5, 6]],
    );
    assert_eq!((g.nx(), g.ny()), (3, 2));
    assert_eq!(g.data(), &[1, 2, 3, 4, 5, 6]);
    assert_eq!(*g.get(2, 1), 6);
    assert_eq!(g.row(1), &[4, 5, 6]);
    assert_eq!(g[1][2], 6);
    assert_eq!(g.to_rows(), vec![vec![1, 2, 3], vec![4, 5, 6]]);
    assert_eq!(g.map(|v| v * 2).data(), &[2, 4, 6, 8, 10, 12]);
    let e: Grid2<f64> = Grid2::new(Vec::new(), vec![0.0, 1.0], Vec::new());
    assert_eq!(e.rows().len(), 2);
}

#[test]
#[should_panic]
fn wrong_length_panics() {
    Grid2::new(vec![0.0], vec![0.0, 1.0], vec![1.0]);
}
