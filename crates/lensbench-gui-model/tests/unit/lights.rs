//! 光源の欄の決まり（[`lensbench_gui_model::lights`]）

use lensbench_gui_model::lights::{fiber_mfd, fiber_na, EmKind, Lights, SpecKind};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::light::{Emission, Fiber, Spectrum};
use lensbench_project::Project;
use serde_json::{json, Value};

fn project() -> Project {
    let f = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/projects/P6_states_focus_group.json"
    );
    let mut v: Value = std::fs::read_to_string(f)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    v["sources"] = json!([{"id": "a", "power_w": 0.01}]);
    v["beams"] = json!([{"name": "s", "source": "a"}, {"name": "r"}]);
    serde_json::from_value(v).unwrap_or_else(|e| panic!("{e}"))
}

fn lights() -> Lights {
    Lights::of(&project())
}

#[test]
fn rename_follows_the_beams() {
    let mut l = lights();
    l.rename(0, "laser");
    assert_eq!(l.beams[0].source.as_deref(), Some("laser"));
    l.add();
    assert_eq!(l.sources[1].id, "S1");
}

#[test]
fn linking_a_beam_makes_a_fiber_without_its_own_spectrum() {
    let mut l = lights();
    l.sources[0].spectrum = Some(Spectrum::Gaussian {
        center_um: 0.84,
        fwhm_um: 0.02,
    });
    l.add();
    l.set_from_beam(1, true);
    let s = &l.sources[1];
    assert_eq!(
        (s.power_w, s.from_beam.as_ref().map(|f| f.beam.as_str())),
        (None, Some("s"))
    );
    assert!(matches!(s.emission, Some(Emission::Fiber(_))));
    // 元の光束 s の光源 a がファイバーでないので、検査が誤りにする
    let p = project();
    assert!(l.checked(&p).is_err());
    l.sources[0].emission = EmKind::Fiber.emission();
    assert!(l.checked(&p).is_ok(), "{:?}", l.checked(&p));
    // 空の並びは項目を消す
    let ops = Lights {
        sources: vec![],
        beams: vec![],
    }
    .ops();
    let DocOp::SetProject { fields, .. } = &ops[0] else {
        panic!("{ops:?}")
    };
    assert_eq!(
        (&fields["sources"], &fields["beams"]),
        (&Value::Null, &Value::Null)
    );
}

/// NA と MFD は片方だけ。空にするともう片方は残る
#[test]
fn a_fiber_has_na_or_mfd() {
    let f = Fiber {
        na: Some(0.1),
        mfd_um: None,
    };
    let g = fiber_mfd(&f, Some(5.0));
    assert_eq!((g.na, g.mfd_um), (None, Some(5.0)));
    let g = fiber_na(&g, None);
    assert_eq!((g.na, g.mfd_um), (None, Some(5.0)));
}

/// 表・公称の波長は、持っている光源の選びにだけ出る。光束をつないだ光源の出方はファイバーだけ
#[test]
fn choices_follow_what_the_source_has() {
    let mut l = lights();
    let (now, all) = SpecKind::of(&l.sources[0]);
    assert_eq!((now, all.len()), (SpecKind::System, 2));
    l.sources[0].spectrum = Some(Spectrum::Table(vec![[0.5, 1.0], [0.6, 1.0]]));
    let (now, all) = SpecKind::of(&l.sources[0]);
    assert_eq!((now, all.len()), (SpecKind::Table, 3));
    assert_eq!(EmKind::choices(&l.sources[0]).len(), 4);
    l.set_from_beam(0, true);
    assert_eq!(EmKind::choices(&l.sources[0]).len(), 1);
    assert_eq!((l.powers(0).len(), l.choices().len()), (2, 2));
    assert!(!l.must_choose(1));
    l.add();
    assert!(l.must_choose(1) && !l.must_choose(0));
}
