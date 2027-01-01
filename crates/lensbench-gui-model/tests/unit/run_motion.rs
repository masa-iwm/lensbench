//! 状態から動きを作る頼みと、できた動きの入れ方

use lensbench_gui_model::run_apply::motion::{enough, from_states, from_zoom, take};
use lensbench_gui_model::state_table::View;
use lensbench_project::motions::MotionRole;
use lensbench_project::Project;
use serde_json::{json, Value};

fn motion(name: &str, item: &str) -> Value {
    json!({"name": name, "role": "zoom", "axis": "efl", "at": [50.0, 60.0],
        "values": {item: [1.0, 2.0]}, "marks": [{"at": 50.0, "state": "a"}, {"at": 60.0, "state": "b"}]})
}

fn doc(motions: Value) -> Project {
    let p = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [{"type": "air", "id": "d1", "t": 1.0},
            {"type": "surfaces", "id": "L", "surfaces": [{"action": {"paraxial": {"f": 50}}}]},
            {"type": "air", "id": "d2", "t": 40.0}],
        "states": [{"name": "a"}, {"name": "b"}, {"name": "c"}],
        "motions": motions,
    });
    Project::from_json(&p.to_string()).unwrap()
}

/// 外した状態は頼まない。名前は、同じ役の動きがあればそのまま
#[test]
fn asks_with_the_chosen_states() {
    let mut v = View::default();
    let names = ["a", "b", "c"].map(String::from);
    v.toggle_used("c");
    assert!(enough(&names, &v));
    let p = from_states(&doc(json!([motion("cam", "d1.t")])), MotionRole::Zoom, &v);
    assert_eq!(
        p,
        json!({"role": "zoom", "name": "cam", "states": ["a", "b"], "solve": true, "min_gap": 0.0})
    );
    v.toggle_used("b");
    (v.interpolate, v.min_gap) = (true, 0.5);
    assert!(!enough(&names, &v));
    v.toggle_used("b");
    v.toggle_used("c");
    let p = from_states(&doc(json!([])), MotionRole::Focus, &v);
    assert_eq!((&p["name"], &p["solve"]), (&Value::Null, &json!(false)));
    assert_eq!(p["min_gap"], 0.5);
    assert_eq!(p["states"], json!(["a", "b", "c"]));
}

/// ズームカーブの設定から。間の点が無い実行でも、動きには間の点を足す
#[test]
fn asks_from_a_zoom_run() {
    let t = doc(json!([]));
    let run = json!({"configs": ["a", "b"], "vars": [{"name": "d1.t"}], "steps": 0, "min_gap": 2.0, "merit": "spot",
        "efl": [50, 60], "iters": 5});
    let p = from_zoom(&t, &run);
    assert_eq!(
        p,
        json!({"role": "zoom", "name": null, "states": ["a", "b"], "vars": [{"name": "d1.t"}], "min_gap": 2.0, "merit": "spot"})
    );
    assert_eq!(from_zoom(&t, &json!({"steps": 4}))["steps"], 4);
}

/// できた動きは同じ役の動きと置き換わり、注意は文に続ける
#[test]
fn puts_the_made_motion() {
    let t = doc(json!([motion("old", "d1.t")]));
    let v = json!({"motion": motion("zoom", "d2.t"), "notes": ["mind the gap"]});
    let (ops, said) = take(&t, &v).unwrap();
    let t = lensbench_project::doc_ops::apply(&t, &ops).unwrap();
    assert_eq!((t.motions.len(), t.motions[0].name.as_str()), (1, "zoom"));
    assert!(
        said.contains("2 states (2 points) / mind the gap"),
        "{said}"
    );
    assert!(take(&t, &json!({})).is_err());
}
