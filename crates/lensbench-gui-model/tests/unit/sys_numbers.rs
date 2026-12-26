//! 下の行に出すシステムの数値

use lensbench_gui_model::sys_numbers::numbers;
use serde_json::{json, Value};

/// 物体から像までは、有限の物体のときだけ「全長」の次に出る。値の無い項目は「—」
#[test]
fn object_to_image_is_shown_for_a_finite_object() {
    let of = |x: Value| {
        numbers(&json!({"effl": 50.12345, "wfno": 4.0, "total_track": 60.0, "object_to_image": x}))
    };
    let names = |v: &[(&'static str, String)]| v.iter().map(|x| x.0).collect::<Vec<_>>();
    let (far, near) = (of(Value::Null), of(json!(260.004)));
    assert_eq!(far[0], ("Focal length", "50.123 mm".to_string()));
    assert_eq!(far[2].1, "—");
    assert!(!names(&far).contains(&"Object to image"));
    assert_eq!(near[3], ("Total track", "60 mm".to_string()));
    assert_eq!(near[4], ("Object to image", "260 mm".to_string()));
}
