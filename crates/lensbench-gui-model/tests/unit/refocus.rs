//! 像面を近軸の焦点へ動かす決まりの試験

use lensbench_gui_model::refocus::*;
use serde_json::{json, Value};

#[test]
fn the_point_follows_the_light_and_only_near_real_images_move_by_themselves() {
    let at = |z: Value, n: f64| {
        FocusPoint::of(
            Refocus::Asked,
            &json!({"paraxial_image": z, "efl": 10.0, "bfl": 9.0,
            "index": {"object": 1.0, "image": n}}),
        )
    };
    let gap = |z: f64, n: f64| at(json!(z), n).unwrap();
    assert_eq!((gap(-3.5, -1.0).z, gap(-3.5, -1.0).gap), (-3.5, 3.5));
    assert_eq!(gap(12.0, 1.0).gap, 12.0);
    assert_eq!(at(json!(null), 1.0), None);
    for (z, near) in [(12.0, true), (-12.0, false), (1e6, false)] {
        assert_eq!(gap(z, 1.0).allows(Refocus::Added), near, "{z}");
        assert!(gap(z, 1.0).allows(Refocus::Asked));
    }
}

/// 最後に要素を足すと、前の最後の間隔（打った値かもしれない）が 5 mm に変わったことを言う
#[test]
fn adding_at_the_end_tells_the_changed_gap() {
    let note = "The gap before the added element is 5 mm (was 600 mm)";
    let at = "Image at paraxial focus (last air 90 mm)";
    let was = |t, differs| Some(LastGap { t, differs });
    let moved = |was| Refocus::added(was, Some(90.0));
    assert_eq!(moved(was(600.0, false)), format!("{note} / {at}"));
    assert_eq!(
        (moved(was(5.0, false)), moved(None)),
        (at.into(), at.into())
    );
    let states = "The differences between the states are now in the gap after the added element";
    let all = format!("{note} / {states} / {at}");
    assert_eq!(moved(was(600.0, true)), all);
    assert!(Refocus::added(was(600.0, false), None).starts_with(note));
    assert!(Refocus::added(None, None).starts_with("The image was not moved"));
}

/// 最小スポットは spot の結果から（鏡が奇数枚なら面の表の厚みは負）。求めていない結果からは決めない
#[test]
fn the_smallest_spot_comes_from_the_spot_analysis() {
    let (cmd, args) = Refocus::Spot.analysis(5);
    assert_eq!((cmd, json!(args)), ("spot", json!({"best_focus": true})));
    let v =
        json!({"best_focus": {"shift": 0.1, "distance": 30.0, "thickness": -30.0, "rms": 0.002}});
    let p = FocusPoint::of(Refocus::Spot, &v).unwrap();
    assert_eq!((p.gap, p.z), (30.0, -30.0));
    assert!(p.allows(Refocus::Spot));
    assert_eq!(FocusPoint::of(Refocus::Spot, &json!({"spot": []})), None);
}
