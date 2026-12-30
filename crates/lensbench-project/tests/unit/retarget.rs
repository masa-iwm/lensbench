//! `lensbench_project::retarget` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_project::edit_spec::{EditOp, Ref};
use lensbench_project::FaceId;

use lensbench_project::retarget::*;
use lensbench_project::{NodePath, NodeStep};

fn f(block: usize, index: usize) -> Option<FaceId> {
    Some(FaceId {
        node: NodePath(vec![NodeStep::Block(block)]),
        back: false,
        pass: 0,
        cb: false,
        ret: false,
        enter: false,
        index,
    })
}

fn set(j: usize) -> EditOp {
    EditOp::SetSurface {
        surface: Ref::Index(j),
        fields: Default::default(),
    }
}

fn at(o: &EditOp) -> usize {
    match o {
        EditOp::SetSurface {
            surface: Ref::Index(j),
            ..
        }
        | EditOp::DeleteSurface {
            surface: Ref::Index(j),
        } => *j,
        EditOp::InsertSurface { at, .. } => *at,
        _ => unreachable!(),
    }
}

/// 先の系に無いブロック 1 の面は当てない。面を入れる・消すと両方の番号を合わせる
#[test]
fn follows_inserts_and_deletes() {
    let from = [None, f(0, 0), f(1, 0), f(1, 1), f(2, 0), f(2, 1), None];
    let to = [None, f(0, 0), f(2, 0), f(2, 1), None];
    let mut r = Retarget::new(&from, &to);
    assert!(!r.is_same());
    assert_eq!(at(&r.op(&set(4)).unwrap()), 2);
    assert_eq!(at(&r.op(&set(6)).unwrap()), 4, "像面");
    assert!(r.op(&set(2)).is_err());
    assert_eq!(r.param("5.t").unwrap(), "3.t");
    assert_eq!(r.param("surf:5.t").unwrap(), "surf:3.t");
    assert_eq!(r.param("L2.shift").unwrap(), "L2.shift");
    // 面 4 の前に 1 面: 元の 5 は 6、先の 3 は 4
    let ins = EditOp::InsertSurface {
        at: 4,
        surface: Default::default(),
    };
    assert_eq!(at(&r.op(&ins).unwrap()), 2);
    assert_eq!(at(&r.op(&set(4)).unwrap()), 2, "入れた面");
    assert_eq!(at(&r.op(&set(6)).unwrap()), 4);
    // 元の面 1 を消す: 元の 6 は 5、先の 4 は 3
    let del = EditOp::DeleteSurface {
        surface: Ref::Index(1),
    };
    assert_eq!(at(&r.op(&del).unwrap()), 1);
    assert_eq!(at(&r.op(&set(5)).unwrap()), 3);
    // 先に無い面を消すと、後の面の編集は当てない
    assert!(r
        .op(&EditOp::DeleteSurface {
            surface: Ref::Index(1)
        })
        .is_err());
    assert!(r.op(&set(4)).is_err());
}

/// 並びが同じなら番号のまま
#[test]
fn same_layout_keeps_numbers() {
    let v = [None, f(0, 0), f(1, 0), None];
    let mut r = Retarget::new(&v, &v);
    assert!(r.is_same());
    assert_eq!(at(&r.op(&set(9)).unwrap()), 9);
}
