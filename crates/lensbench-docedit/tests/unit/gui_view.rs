//! `lensbench_docedit::gui_view` の試験

use lensbench_docedit::gui_view::GuiView;

/// 保存の形を通しても同じ見え方。空の項目は書かない
#[test]
fn the_view_round_trips_through_the_saved_form() {
    let v = GuiView {
        locked: vec!["L1".to_string()],
        state: Some("S".into()),
        mc_order: vec![(None, "comment 0".into()), (Some("L1".into()), "on".into())],
        sys_own: ["S".to_string()].into(),
        ..Default::default()
    };
    let m = v.to_map();
    assert_eq!(
        m.keys().map(String::as_str).collect::<Vec<_>>(),
        ["locked", "state", "mc_order", "sys_own"]
    );
    assert_eq!(GuiView::from_map(&m), v);
    assert!(GuiView::default().to_map().is_empty());
}

/// 光束の選び: 状態は光束の状態になり、光束の状態・名前を変えると付いていく。状態を選ぶか光束を消すと外れる
#[test]
fn the_chosen_beam_brings_its_state() {
    use lensbench_docedit::beam_doc::{beam_ops, rename_beam_ops};
    let mut p: lensbench_project::Project = serde_json::from_value(serde_json::json!({
        "name": "t", "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 1.0}, "blocks": [],
        "states": [{"name": "A"}, {"name": "B"}],
        "beams": [{"name": "x", "path": "TR", "state": "A"}, {"name": "y"}],
    }))
    .unwrap();
    let mut v = GuiView::default();
    v.set_beam(&p, "x");
    assert_eq!((v.shown(), v.state.as_deref()), (Some("x"), Some("A")));
    assert_eq!(GuiView::from_map(&v.to_map()), v);
    assert_eq!(v.on_path(&p).path.as_deref(), Some("TR"));
    let mut apply = |v: &GuiView, ops: Vec<_>| {
        let (q, v) = v.apply_with(p.clone(), &ops, true).unwrap();
        p = q;
        (p.clone(), v)
    };
    let mut b = apply(&v, Vec::new()).0.beams;
    b[0].state = Some("B".into());
    let ops = beam_ops(&apply(&v, Vec::new()).0, &b).unwrap();
    let (q, v) = apply(&v, ops);
    assert_eq!((v.shown(), v.state.as_deref()), (Some("x"), Some("B")));
    let (q, v) = apply(&v, rename_beam_ops(&q, 0, "z").unwrap());
    assert_eq!((v.shown(), v.state.as_deref()), (Some("z"), Some("B")));
    let mut w = v.clone();
    w.set_state(Some("A".into()));
    assert_eq!((w.shown(), w.beam.as_deref()), (Some("A"), None));
    let (_, v) = apply(&v, beam_ops(&q, &q.beams[1..]).unwrap());
    assert_eq!((v.beam.as_deref(), v.state.as_deref()), (None, Some("B")));
}

/// 比べる相手の名前には、状態か光束のある文書だけ、見せている物を付ける。見せている物だけが違う文書は変更ではない
#[test]
fn a_compared_document_is_named_with_what_it_shows() {
    use lensbench_docedit::doc::Doc;
    let p = |states: serde_json::Value| -> lensbench_project::Project {
        serde_json::from_value(serde_json::json!({
            "name": "t", "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 1.0},
            "blocks": [], "states": states,
        }))
        .unwrap()
    };
    let (one, two) = (
        p(serde_json::json!([])),
        p(serde_json::json!([{"name": "wide"}, {"name": "tele"}])),
    );
    let mut v = GuiView::default();
    assert_eq!(v.label(&one, "B.zmx"), "B.zmx");
    assert_eq!(v.label(&two, "B.zmx"), "B.zmx [Base]");
    v.set_state(Some("tele".into()));
    assert_eq!(v.label(&two, "B.zmx"), "B.zmx [tele]");

    let base = Doc::new(two.clone(), &GuiView::default()).unwrap();
    let tele = base.viewed(|w| w.set_state(Some("tele".into())));
    assert!(tele.differs_only_in_shown(&base) && base.differs_only_in_shown(&tele));
    assert!(!base.differs_only_in_shown(&base.clone()));
    let locked = tele.viewed(|w| w.locked = vec!["L1".into()]);
    assert!(!locked.differs_only_in_shown(&base));
    let other = Doc::new(one, &GuiView::default()).unwrap();
    assert!(!tele.differs_only_in_shown(&other));
}
