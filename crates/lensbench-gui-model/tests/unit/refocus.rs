//! 像面を近軸の焦点へ動かす決まりの試験

use lensbench_gui_model::refocus::*;
use serde_json::{json, Value};

#[test]
fn the_point_follows_the_light_and_only_near_real_images_move_by_themselves() {
    let at = |z: Value, n: f64| {
        FocusPoint::of(&json!({"paraxial_image": z, "efl": 10.0, "bfl": 9.0,
            "index": {"object": 1.0, "image": n}}))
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
