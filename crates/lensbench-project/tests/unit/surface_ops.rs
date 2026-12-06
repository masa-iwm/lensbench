//! `lensbench_project::surface_ops` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_project::edit_spec::{BlockRef, PickupOp, Ref, SolveOp, SolveWhat, SurfaceOp};

use lensbench_project::surface_ops::*;

fn solve(i: usize) -> SolveOp<BlockRef> {
    SolveOp {
        surface: BlockRef::Sys(Ref::Index(i)),
        other: None,
        kind: Some("marginal_height".into()),
        value: None,
        param: None,
        macro_ref: None,
    }
}

fn pickup(i: usize) -> PickupOp<BlockRef> {
    PickupOp {
        dst: BlockRef::Sys(Ref::Index(i)),
        src: BlockRef::Sys(Ref::Index(1)),
        what: "t".into(),
        scale: None,
        offset: None,
        from: None,
    }
}

/// 同じ面・量のソルブは 1 つ。元のソルブを置き換えると外す操作も置き、置いたものを外しても元に戻らない
#[test]
fn solves_replace_and_remove_the_source() {
    let mut ops = Vec::new();
    put_solve(&mut ops, solve(2), false);
    put_solve(&mut ops, solve(2), true);
    assert_eq!(ops.len(), 1);
    drop_solve(&mut ops, 2, SolveWhat::T);
    assert!(ops.is_empty());
    // 元のソルブ（表に出ている）を置き換える
    put_solve(&mut ops, solve(3), true);
    assert!(matches!(ops[0], SurfaceOp::RemoveSolve { .. }));
    assert_eq!(ops.len(), 2);
    drop_solve(&mut ops, 3, SolveWhat::T);
    assert_eq!(ops.len(), 1);
    assert!(matches!(ops[0], SurfaceOp::RemoveSolve { .. }));
    // 元のソルブを外すのは 1 回だけ（曲率のソルブは別）
    drop_solve(&mut ops, 3, SolveWhat::T);
    drop_solve(&mut ops, 3, SolveWhat::C);
    assert_eq!(ops.len(), 2);
}

/// ピックアップもソルブと同じ
#[test]
fn pickups_replace_and_remove_the_source() {
    let mut ops = Vec::new();
    put_pickup(&mut ops, pickup(2), true);
    put_pickup(&mut ops, pickup(2), true);
    assert_eq!(ops.len(), 2);
    drop_pickup(&mut ops, 2, "t".into());
    assert_eq!(ops.len(), 1);
    assert!(matches!(ops[0], SurfaceOp::RemovePickup { .. }));
}
