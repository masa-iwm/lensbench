//! `lensbench_engine::session::request` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_engine::session::request::*;
use serde_json::json;

/// serve の params から読んだ要求は、serde で書いて読み直しても同じ（Web 版の Worker へ渡す道）
#[test]
fn parsed_requests_survive_serde() {
    let cases = [
        ("glasses", json!({ "glass_dirs": "g" })),
        (
            "lenses",
            json!({ "glass_dirs": ["g"], "lens_catalogs": ["c"] }),
        ),
        (
            "catalog_search",
            json!({ "kinds": ["splitter"], "specs": ["efl>=10"], "fits": 25.4 }),
        ),
        (
            "catalog_add",
            json!({ "catalog": "u.json", "name": " A ", "block": "L1", "replace": true }),
        ),
        (
            "catalog_add",
            json!({ "catalog": "u.json", "name": "M", "mech": "tube", "kind": "cage_plate" }),
        ),
        ("catalog_items", json!({ "catalog": "u.json" })),
        (
            "catalog_edit",
            json!({ "catalog": "u.json", "name": "A", "rename": " B ", "delete": false }),
        ),
        (
            "catalog_fill",
            json!({ "catalog": "c.json", "out": "o.json", "item": "X", "thickness": 3.0,
                    "diameter": [10, 20], "spec": { "thickness": 3.0 } }),
        ),
        ("cad_step", json!({ "catalog": "c.json", "item": "X" })),
        (
            "catalog_step",
            json!({ "files": ["a.step"], "hold": 25.4, "fold": true }),
        ),
        ("surface", json!({ "surface": 3 })),
        ("analysis_args", json!({ "cmd": "spot" })),
        ("save_project", json!({ "path": "p.json" })),
        (
            "layout",
            json!({ "plane": "3d", "fields": "all", "waves": [1, 2], "fan": "ring",
                    "color": "CFG", "cfgs": [1, 3], "offset": [0, 1, 2] }),
        ),
        (
            "layout_export",
            json!({ "file": "a.svg", "width": 800, "tube": 0.1 }),
        ),
        (
            "drawing",
            json!({ "file": "d.html", "tolerance": { "preset": "precision" }, "elements": ["L1"] }),
        ),
        (
            "report",
            json!({ "file": "r.html", "title": "T", "no_analyses": true }),
        ),
        (
            "trace",
            json!({ "px": [0.0, 0.5], "py": [0.0, 0.0], "field": 2, "global": true }),
        ),
        (
            "plugin",
            json!({ "name": "p", "config": { "a": 1, "b": "x", "c": [1, 2], "d": true },
                    "inputs": { "m": [[1, 2], [3, 4]] } }),
        ),
        ("analyze", json!({ "cmd": "spot", "field": 1 })),
        (
            "optimize",
            json!({ "vars": ["8.t", "7.t=0.5:3"], "merit": "spot", "configs": [1, "B"] }),
        ),
        ("zoom", json!({ "vars": ["G2.shift"], "efl": [50, null] })),
        ("thermal", json!({ "temps": [-20, 60] })),
        ("swap", json!({ "slots": [{ "block": "A" }], "top": 3 })),
        ("tolerance", json!({ "configs": [1], "trials": 10 })),
        (
            "load",
            json!({ "file": "a.zmx", "glass_dirs": ["g"], "cfg": 2, "strict_macros": true }),
        ),
        ("reload", json!({})),
        ("undo", json!({ "steps": 2 })),
        ("get", json!({ "param": "3.t" })),
        ("get", json!({ "params": ["3.t", "4.c"] })),
        ("set", json!({ "values": { "3.t": 10.0 } })),
        ("write", json!({ "path": "a.zmx" })),
        (
            "write",
            json!({ "path": "a.zmx", "thermal": { "temps": [-20, 60], "pressures": [1, 0.5] } }),
        ),
        (
            "edit",
            json!({ "ops": [{ "op": "set_stop", "surface": 1 }] }),
        ),
        (
            "write_back",
            json!({ "ops": [{ "op": "set_stop", "surface": 1 }] }),
        ),
        ("save", json!({ "path": "a.json" })),
        (
            "save_range",
            json!({ "path": "a.json", "from": 1, "to": 3 }),
        ),
        ("surface_data", json!({ "surface": 2 })),
    ];
    for (m, p) in cases {
        let r = Request::parse(m, &p).unwrap_or_else(|e| panic!("{m}: {}", e.msg));
        assert_eq!(r.method(), m);
        assert!(!matches!(r, Request::Json { .. }), "{m}");
        let back: Request = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r, "{m}");
    }
    match Request::parse(
        "catalog_add",
        &json!({ "catalog": "u.json", "name": " A ", "block": "L1" }),
    ) {
        Ok(Request::CatalogAdd(r)) => {
            assert_eq!(
                (r.name.as_str(), r.blocks.as_slice()),
                ("A", &["L1".to_string()][..])
            )
        }
        r => panic!("{:?}", r.map_err(|e| e.msg)),
    }
    match Request::parse("layout", &json!({ "color": "CFG", "cfgs": [1, 3] })) {
        Ok(Request::Layout(r)) => {
            assert_eq!(
                (r.color.as_deref(), r.cfgs.as_deref()),
                (Some("cfg"), Some("1,3"))
            )
        }
        r => panic!("{:?}", r.map_err(|e| e.msg)),
    }
    match Request::parse(
        "plugin",
        &json!({ "name": "p", "inputs": { "m": [[1, 2], [3, 4]] } }),
    ) {
        Ok(Request::Plugin(r)) => {
            assert_eq!(
                (r.inputs[0].shape.as_slice(), r.inputs[0].data.len()),
                (&[2, 2][..], 4)
            )
        }
        r => panic!("{:?}", r.map_err(|e| e.msg)),
    }
    // 前と同じ誤りの文
    let e = Request::parse("layout", &json!({ "fields": [0.5] })).unwrap_err();
    assert_eq!(e.msg, "fields must be numbers from 1 or \"all\"");
    let e = Request::parse("layout_export", &json!({})).unwrap_err();
    assert_eq!(e.msg, "layout_export needs file");
    let e = Request::parse("analyze", &json!({})).unwrap_err();
    assert_eq!(e.msg, "cmd (the analysis name) is needed");
    let e = Request::parse("catalog_search", &json!({ "kinds": ["nope"] })).unwrap_err();
    assert_eq!(e.msg, "kinds: unknown kind nope");
    let e = Request::parse("catalog_items", &json!({})).unwrap_err();
    assert_eq!(e.msg, "catalog_items needs catalog (the user catalog file)");
    let e = Request::parse("glasses", &json!({ "lens_catalogs": [] })).unwrap_err();
    assert!(e.msg.starts_with("unknown key lens_catalogs"), "{}", e.msg);
    let e =
        Request::parse("report", &json!({ "file": "r.html", "analyses": ["info"] })).unwrap_err();
    assert_eq!(e.msg, "info has no figure for the report");
    let e = Request::parse("report", &json!({ "file": "r.html", "analyses": "mtf" })).unwrap_err();
    assert_eq!(e.msg, "report analyses must be a list of analysis names");
}
