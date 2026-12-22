//! `lensbench_engine::session::views` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::configs::ConfigPick;

use lensbench_engine::session::views::*;
use serde_json::json;

#[test]
fn config_table_round_trips_nan() {
    let t = ConfigTable {
        n: 2,
        active: 1,
        rows: vec![ConfigRow {
            param: "3.t".into(),
            values: vec![1.0, f64::NAN],
            names: Vec::new(),
            picks: vec![ConfigPick {
                k: 2,
                from: 1,
                scale: 1.0,
                offset: 0.5,
                row: None,
            }],
        }],
        zmx_cfgs: 1,
        zmx_cfg: 1,
    };
    let v = serde_json::to_value(&t).unwrap();
    assert_eq!(v["rows"][0]["values"], json!([1.0, null]));
    let back: ConfigTable = read(&v).unwrap();
    assert!(back.rows[0].values[1].is_nan());
    assert_eq!(back.rows[0].picks, t.rows[0].picks);
}

#[test]
fn unit_round_trips_nan() {
    let u = UnitView {
        name: "G".into(),
        spans: vec![[1, 2]],
        motion: [0.0, f64::NAN, 0.0, 0.0, 0.0],
        shift: f64::INFINITY,
        ..Default::default()
    };
    let v = serde_json::to_value(&u).unwrap();
    assert_eq!(v["shift"], json!(null));
    let back: UnitView = read(&v).unwrap();
    assert!(back.motion[1].is_nan() && back.shift.is_nan());
}

/// 公開の系の全部の面で、面の値の JSON（edit_ops）を型に読んで書き戻すと同じ JSON になる（鍵の抜け・増え・inf の形）
#[test]
fn surface_view_round_trips_every_reference_surface() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let mut n = 0;
    for e in std::fs::read_dir(root.join("tests/refs")).unwrap() {
        let f = e.unwrap().path().join("system.zmx");
        let Ok(s) = lensbench_formats::zmx::load_with(&f, &opt) else {
            continue;
        };
        for j in 0..s.surfaces.len() {
            let mut v = lensbench_project::edit_ops::surf_fields_json(&s, j).unwrap();
            let sp = lensbench_project::edit_ops::surface_solves(&s, j);
            v.as_object_mut()
                .unwrap()
                .extend(sp.as_object().unwrap().clone());
            let t: SurfaceView = read(&v).unwrap_or_else(|e| panic!("{f:?} {j}: {e}"));
            assert_eq!(serde_json::to_value(&t).unwrap(), v, "{f:?} {j}");
            n += 1;
        }
    }
    assert!(n > 100, "{n}");
    assert!(read::<SurfaceView>(&json!({ "type": "STANDARD" })).is_err());
}

/// 有限でない値（JSON の null）があっても読める（ソルブ・ピックアップの値、公差の公称の評価関数）
#[test]
fn null_numbers_read_as_nan() {
    let q: SolveView = read(&json!({
        "what": "t", "kind": "marginal_height", "value": null, "param": 0.0, "other": null
    }))
    .unwrap();
    assert!(q.value.is_nan());
    let p: PickupView =
        read(&json!({ "what": "c", "src": 1, "scale": null, "offset": 0.0, "from": null }))
            .unwrap();
    assert!(p.scale.is_nan());
    let e: lensbench_design::montecarlo::Eval =
        read(&json!({ "merit": null, "terms": [null], "comp": [] })).unwrap();
    assert!(e.merit.is_nan() && e.terms[0].is_nan());
}

#[test]
fn history_needs_its_keys() {
    assert!(read::<HistoryView>(&json!({ "surfaces": [] })).is_err());
    let h: HistoryView = read(&json!({
        "undo": 1, "redo": 0, "undo_list": [{ "set": ["3.t"] }], "redo_list": [], "loaded": {}
    }))
    .unwrap();
    assert_eq!((h.undo, h.undo_list.len()), (1, 1));
}

/// 断面図と 3D の答えの `units` は同じ（3D にも、読込で作った名前かの `auto` と動きが入る）
#[test]
fn layout_units_are_the_same_in_every_plane() {
    use lensbench_engine::session::{Files, Scope, Session};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = Session::with_scope(
        Files::Any,
        Scope {
            glass_dirs: Some(vec![root.join("tests/glass")]),
            ..Default::default()
        },
    );
    let load = json!({ "file": root.join("examples/projects/P5_triplet_blocks.json") });
    s.call("load", &load, Some(1)).unwrap();
    let units = |plane: &str| {
        let v = s
            .call("layout", &json!({ "plane": plane }), Some(1))
            .unwrap();
        v["units"].clone()
    };
    let d3 = units("3d");
    let a = d3.as_array().unwrap();
    assert!(a.iter().any(|u| u["auto"] == json!(true)), "{d3}");
    assert!(a.iter().all(|u| u["motion"].is_array()), "{d3}");
    assert_eq!(d3, units("yz"));
    assert_eq!(d3, units("xz"));
}
