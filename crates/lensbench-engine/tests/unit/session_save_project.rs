//! `lensbench_engine::session::save_project` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_project::edit_ops::EditOp;
use lensbench_project::edit_spec::Ref;

use lensbench_engine::session::save_project::*;

#[test]
fn set_names_take_the_param_aliases() {
    for (n, k) in [
        ("3.radius", "r"),
        ("surf:3.thickness", "t"),
        ("3.curv", "c"),
        ("3.K", "k"),
    ] {
        match set_op(n, 1.0) {
            EditOp::SetSurface {
                surface: Ref::Index(3),
                fields,
            } => {
                assert!(fields.contains_key(k), "{n}")
            }
            o => panic!("{n}: {o:?}"),
        }
    }
    assert!(matches!(set_op("3.dx", 1.0), EditOp::SetParam { .. }));
}
