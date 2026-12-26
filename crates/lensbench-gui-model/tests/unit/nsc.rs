//! 非順次の追跡の結果の見せ方（[`lensbench_gui_model::nsc`]）

use lensbench_gui_model::nsc::{figure, nsc_grid, path_grid, sequential, sequential_act, NscAct};
use serde_json::{json, Value};

fn result() -> Value {
    json!({
        "detectors": [{"label": "IMA", "half_mm": [1.0, 1.0], "nx": 2, "ny": 2,
            "x": [-0.5, 0.5], "y": [-0.5, 0.5], "irradiance": [1.0, 2.0, 3.0, 4.0]}],
        "paths": [
            {"rank": 1, "detector": "IMA", "pixels": [[0, 1.0], [3, 4.0]]},
            {"rank": 2, "detector": "IMA", "pixels": [[2, 3.0]]},
        ],
    })
}

/// 経路の画素の疎な並びは、全体の照度と同じ並べ方（上の行から）の格子になる
#[test]
fn path_grid_matches_the_detector_layout() {
    let v = result();
    let d = &v["detectors"][0];
    assert_eq!(nsc_grid(d).unwrap().v, [3.0, 4.0, 1.0, 2.0]);
    let g = path_grid(d, &v["paths"][0]).unwrap();
    assert_eq!(g.v, [0.0, 4.0, 1.0, 0.0]);
    assert_eq!(g.extent, [-1.0, 1.0, -1.0, 1.0]);
}

/// 経路の表の「順次」の欄: 光束に書ける行は足す、ゴーストは書いた系を開く、ほかは何もしない
#[test]
fn sequential_rows_ask_for_actions() {
    let beam = json!({"kind": "beam", "path": "TT", "turn": {"block": "L1", "surface": 1}});
    let Some(NscAct::AddBeam { path, turn }) = sequential_act(&beam) else {
        panic!("{beam}");
    };
    assert_eq!(path.as_deref(), Some("TT"));
    assert_eq!(turn.len(), 1);
    assert_eq!(
        (turn[0].block.as_str(), turn[0].surface, turn[0].pass),
        ("L1", Some(1), 0)
    );
    // 2 回以上の折り返しは並び
    let two = json!({"kind": "beam", "path": null,
        "turn": [{"block": "L1", "surface": 1}, {"block": "L1", "surface": 0}]});
    let Some(NscAct::AddBeam { path, turn }) = sequential_act(&two) else {
        panic!("{two}");
    };
    assert_eq!(path, None);
    assert_eq!(
        turn.iter().map(|t| t.surface).collect::<Vec<_>>(),
        [Some(1), Some(0)]
    );
    let g =
        json!({"kind": "ghost", "system": "system", "a": 5, "b": 3, "file": "/tmp/ghost_5_3.zmx"});
    assert_eq!(
        sequential_act(&g),
        Some(NscAct::Open("/tmp/ghost_5_3.zmx".into()))
    );
    // 書いていない（Web 版）ゴースト・系そのもの・戻せない行は頼まない
    assert_eq!(
        sequential_act(&json!({"kind": "ghost", "a": 5, "b": 3})),
        None
    );
    assert_eq!(
        sequential_act(&json!({"kind": "system", "name": "system"})),
        None
    );
    assert_eq!(
        sequential_act(&json!({"kind": "none", "reason": "x"})),
        None
    );
    assert_eq!(sequential_act(&Value::Null), None);
}

/// カードの図: 全部の経路は検出器ごとの図と経路の表、経路 1 つの見方はその経路の照度
#[test]
fn the_card_shows_every_path_and_each_path() {
    let f = figure(&result()).unwrap();
    assert_eq!(f.views.len(), 3);
    let all = &f.views[0].panels;
    assert_eq!(all[0].image.as_ref().unwrap().values, [3.0, 4.0, 1.0, 2.0]);
    assert_eq!(all[1].table.len(), 2);
    assert_eq!(all[1].head.len(), all[1].table[0].more.len() + 2);
    let one = f.views[2].panels[0].image.as_ref().unwrap();
    assert_eq!(one.values, [3.0, 0.0, 0.0, 0.0]);
    assert!(figure(&json!({})).is_none());
}

/// 「順次」の欄: 押せるのは、することのある行だけ
#[test]
fn sequential_cells_offer_only_what_can_be_done() {
    let c = sequential(&json!({"kind": "ghost", "a": 5, "b": 3}));
    assert!(c.button && c.act.is_none() && c.text.contains('5'));
    let c = sequential(&json!({"kind": "none", "reason": "x"}));
    assert_eq!(
        (c.text.as_str(), c.tip.as_str(), c.button),
        ("—", "x", false)
    );
    assert_eq!(sequential(&Value::Null), Default::default());
}
