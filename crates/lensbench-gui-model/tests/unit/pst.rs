//! 迷光の PST の結果の見せ方（[`lensbench_gui_model::pst`]）

use lensbench_gui_model::pst::{figure, log_tick, points};
use serde_json::json;

/// PST の点は log10 で、何も届かない角度は抜く。カードの図は角度ごとの見方で、その角度に印
#[test]
fn pst_points_skip_dark_angles() {
    let path = json!({"rank": 1, "reflections": 2, "power_w": 1e-3, "fraction": 1e-3, "rays": 7, "events": "e"});
    let v = json!({"angles": [
        {"angle_deg": 0.0, "pst": 1.0, "paths": [path]},
        {"angle_deg": 5.0, "pst": 1e-3},
        {"angle_deg": 10.0, "pst": 0.0},
    ]});
    assert_eq!(points(&v), vec![[0.0, 0.0], [5.0, -3.0]]);
    assert!(points(&json!({})).is_empty());
    assert_eq!(log_tick(-3.0), "1e-3");
    assert_ne!(log_tick(-2.5), log_tick(-2.4));
    let f = figure(&v).unwrap();
    assert_eq!(f.views.len(), 3);
    let marked = |i: usize| f.views[i].panels[0].series[2].points.clone();
    assert_eq!((marked(1), marked(2)), (vec![[5.0, -3.0]], vec![]));
    assert_eq!(f.views[0].panels[1].table.len(), 1);
    assert_eq!(f.notes.len(), 2);
    assert!(figure(&json!({})).is_none());
}
