//! 表面の仕上げの欄の決まり（[`lensbench_gui_model::finish`]）

use lensbench_core::scatter::{ScatterModel, ScatterSide};
use lensbench_docedit::beam_doc::{lens_ids, put_finish};
use lensbench_docedit::selection::FinishAt;
use lensbench_gui_model::finish::{
    can_choose, can_drop_reflectance, find, fresh, move_to, set_depolarizes, set_model,
    set_reflectance, takes_reflectance, Kinds,
};
use lensbench_project::doc_ops::apply;
use lensbench_project::Project;

fn project() -> Project {
    let f = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/projects/P19_tube_cage.json"
    );
    serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap()
}

/// 付ける所を替えると要素は残り、反射率は光を通さない所だけに残る
#[test]
fn a_finish_moves_between_places() {
    let p = project();
    let id = lens_ids(&p).pop().unwrap();
    let face = FinishAt::Face(id.clone(), 0);
    let edge = Kinds::Edge.at(&p, &face).unwrap();
    assert_eq!(edge, FinishAt::Edge(id));
    assert!(takes_reflectance(&p, &edge) && !takes_reflectance(&p, &face));
    let mut f = fresh(&edge);
    set_reflectance(&mut f, true);
    set_model(&mut f, None);
    assert_eq!((f.reflect, f.scatter.is_some()), (Some(0.04), false));
    assert!(!can_drop_reflectance(&f));
    // 面へ移すと反射率は外れ、何も無い仕上げにならないように散乱が入る
    move_to(&p, &mut f, &face);
    assert_eq!((f.reflect, f.scatter.is_some()), (None, true));
    assert!(!can_choose(&f, None));
    let q = apply(&p, &put_finish(&p, None, Some(f.clone())).unwrap()).unwrap();
    assert_eq!(find(&q, &face).unwrap().scatter, f.scatter);
}

/// モデルを替えると初めの値になり、向きは残る。既定と同じ偏光の扱いは書かない
#[test]
fn the_model_keeps_the_side() {
    let p = project();
    let mut f = fresh(&FinishAt::Face(lens_ids(&p)[0].clone(), 0));
    f.scatter.as_mut().unwrap().on = ScatterSide::Reflect;
    set_model(&mut f, Some(ScatterModel::Gauss));
    let s = f.scatter.as_mut().unwrap();
    assert_eq!((s.on, s.sigma), (ScatterSide::Reflect, 0.05));
    let def = s.depolarizes();
    set_depolarizes(s, !def);
    assert_eq!((s.depolarize, s.depolarizes()), (Some(!def), !def));
    set_depolarizes(s, def);
    assert_eq!(s.depolarize, None);
}
