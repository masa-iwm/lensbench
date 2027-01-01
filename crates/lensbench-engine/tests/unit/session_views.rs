//! `lensbench_engine::session::views` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::configs::ConfigPick;

use lensbench_design::views::*;
use lensbench_engine::session::views::*;
use lensbench_project::surface_view::{PickupView, SolveView, SurfaceView, UnitView};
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

/// 熱の構成の作動 F 値は、系のまとめと同じ実光線の値（近軸の値と差の出る見本 P6 で）
#[test]
fn thermal_working_fnumber_is_that_of_the_system_data() {
    use lensbench_engine::session::Session;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sess = Session::new();
    let call = |m: &str, p: serde_json::Value| {
        sess.call(m, &p, None)
            .unwrap_or_else(|e| panic!("{m}: {e:?}"))
    };
    call(
        "load",
        json!({ "file": root.join("examples/projects/P6_states_focus_group.json"), "glass_dirs": [root.join("tests/glass")] }),
    );
    let info = call("analyze", json!({ "cmd": "info" }));
    let (w, p) = (
        info["wfno"].as_f64().unwrap(),
        info["paraxial_wfno"].as_f64().unwrap(),
    );
    assert!((w - p).abs() > 0.01, "{w} {p}");
    let t: ThermalView = read(&call("thermal", json!({ "temps": [60] }))).unwrap();
    assert_eq!(t.configs[0].wfno, w);
}

/// `info` の像面から近軸の焦点までの距離は、光の進む向きに正（鏡 1 枚の折り返しでも。局所の z とは向きが逆になる）
#[test]
fn info_tells_how_far_the_paraxial_focus_is() {
    use lensbench_engine::session::Session;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for f in ["P5_triplet_blocks", "P3_fold"] {
        let sess = Session::new();
        let call = |m: &str, p: serde_json::Value| {
            sess.call(m, &p, None)
                .unwrap_or_else(|e| panic!("{f} {m}: {e:?}"))
        };
        let file = root.join(format!("examples/projects/{f}.json"));
        call(
            "load",
            json!({ "file": file, "glass_dirs": [root.join("tests/glass")] }),
        );
        let info = || call("analyze", json!({ "cmd": "info" }));
        let z = || info()["paraxial_defocus"].as_f64().unwrap();
        let c = call("analyze", json!({ "cmd": "cardinal" }));
        let n = c["index"]["image"].as_f64().unwrap();
        let local = c["paraxial_image"].as_f64().unwrap();
        assert!(
            (z() - local * n.signum()).abs() < 1e-9,
            "{f}: {} {local} {n}",
            z()
        );
        assert!(z().abs() > 1e-6, "{f}: nothing to tell");
    }
}

/// 熱の構成の表: 構成 1 は今の系、近軸の像の位置は後側焦点と同じ、write の thermal と同じ表で、読み込んだ系は変わらない
#[test]
fn thermal_lists_the_configurations_and_keeps_the_system() {
    use lensbench_core::param::{Kind, Param};
    use lensbench_engine::session::Session;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sess = Session::new();
    let call = |m: &str, p: serde_json::Value| {
        sess.call(m, &p, None)
            .unwrap_or_else(|e| panic!("{m}: {e:?}"))
    };
    call(
        "load",
        json!({ "file": root.join("tests/refs/A0/system.zmx"), "glass_dirs": [root.join("tests/glass")] }),
    );
    let before = call("surface", json!({}));
    let v = call(
        "thermal",
        json!({ "temps": [-20, 60], "pressures": [1, 0.5] }),
    );
    let t: ThermalView = read(&v).unwrap();
    assert_eq!(t.configs.len(), 3);
    assert_eq!(
        (t.configs[1].temperature, t.configs[2].pressure),
        (-20.0, 0.5)
    );
    assert!(t.configs[1].efl != t.configs[0].efl && t.configs[1].focus != t.configs[0].focus);
    let dir = std::env::temp_dir().join(format!("lb-thermal-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("t.zmx");
    call(
        "write",
        json!({ "path": out, "thermal": { "temps": [-20, 60], "pressures": [1, 0.5] } }),
    );
    assert_eq!(call("surface", json!({})), before);
    // 構成の題名は温度（読み戻すと状態の名前になる）
    let u: Vec<u16> = (std::fs::read(&out).unwrap().as_chunks::<2>().0.iter())
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let txt = String::from_utf16(&u).unwrap();
    let titles: Vec<&str> = (txt.lines())
        .filter(|l| l.starts_with("LTTL "))
        .filter_map(|l| l.split('"').nth(1))
        .collect();
    assert_eq!(titles, ["20 °C", "-20 °C", "60 °C, 0.5 atm"]);
    for (k, c) in t.configs.iter().enumerate() {
        let opt = lensbench_formats::zmx::LoadOptions {
            cfg: k + 1,
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        };
        let s = lensbench_formats::zmx::load_with(&out, &opt).unwrap();
        assert_eq!(
            s.get_param(Param::system(Kind::Temp)).unwrap(),
            c.temperature
        );
        let q = lensbench_core::report::cardinal(&s, s.primary);
        assert!(
            (q.focal_image - c.focus).abs() < 1e-9,
            "{k}: {} {}",
            q.focal_image,
            c.focus
        );
        assert!((s.paraxial().efl - c.efl).abs() < 1e-9, "{k}");
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(sess.call("thermal", &json!({ "temps": [] }), None).is_err());
    assert!(sess.call("thermal", &json!({ "temp": [1] }), None).is_err());
}

/// `info` の、物体空間の傾き 1 の主光線の物体の高さ・像高は、物体距離・入射瞳の位置・近軸の像高と合う
#[test]
fn info_tells_the_heights_of_the_chief_ray() {
    use lensbench_engine::session::Session;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (f, obj) in [("P5_triplet_blocks", None), ("P4_double_pass", Some(100.0))] {
        let file = root.join(format!("examples/projects/{f}.json"));
        let sess = Session::new();
        let glass = [root.join("tests/glass")];
        let load = json!({ "file": file, "glass_dirs": glass });
        sess.call("load", &load, None).unwrap();
        let v = sess
            .call("analyze", &json!({ "cmd": "info" }), None)
            .unwrap();
        let of = |k: &str| v["heights_per_slope"][k].as_f64();
        let (x, y) = (v["fields"].as_array().unwrap().iter())
            .map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()))
            .max_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)))
            .unwrap();
        let size = x.hypot(y);
        let slope = match obj {
            None => size.to_radians().tan(),
            Some(d) => {
                let h = of("object").unwrap();
                let enpp = v["enpp"].as_f64().unwrap();
                assert!((h + d + enpp).abs() < 1e-9, "{f}: {h} {enpp}");
                size / h
            }
        };
        assert_eq!(of("object").is_some(), obj.is_some(), "{f}");
        let want = v["paraxial_image_height"].as_f64().unwrap();
        let got = (of("image").unwrap() * slope).abs();
        assert!((got - want).abs() < 1e-9, "{f}: {got} {want}");
        // 視野ごとの種類ごとの値も同じ換算（符号つき）
        let rows = v["field_values"].as_array().unwrap();
        for (p, r) in v["fields"].as_array().unwrap().iter().zip(rows) {
            let own = if obj.is_some() {
                "object_height"
            } else {
                "angle"
            };
            assert_eq!(&r[own], p, "{f}");
            assert_eq!(r["object_height"].is_null(), obj.is_none(), "{f}");
            let n = |k: &str| r[k][1].as_f64().unwrap();
            let slope = n("angle").to_radians().tan();
            let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{f}: {a} {b}");
            near(n("paraxial_image_height"), slope * of("image").unwrap());
            if obj.is_some() {
                near(n("object_height"), slope * of("object").unwrap());
            }
            if obj.is_some() {
                continue;
            }
            // 歪みは小さい系（P5 は偏心があり、軸上の像も 0.01 mm ずれる）
            let (a, b) = (n("real_image_height"), n("paraxial_image_height"));
            assert!((a - b).abs() <= 0.02 * b.abs() + 0.011, "{f}: {a} {b}");
        }
    }
}

/// 重ねた図の立体の番号は今の系の面の番号: 別の腕の経路だけにある参照のミラーは番号なし（直す前は、その経路の番号のままで、
/// 今の経路の別の要素のものに見えた）。共有する BS は同じ番号
#[test]
fn overlaid_solids_are_numbered_by_the_loaded_system() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = lensbench_engine::session::Session::new();
    let f = root.join("examples/projects/P16_twyman_green.json");
    s.call("load", &json!({ "file": f, "beam_path": "TR" }), None)
        .unwrap();
    let solids = |over: serde_json::Value| -> Vec<(String, serde_json::Value)> {
        let mut p = json!({ "rays": 3 });
        if !over.is_null() {
            p["beam_paths"] = over;
        }
        let v = s.call("layout", &p, None).unwrap();
        let l = v["solids"].as_array().unwrap().iter();
        l.map(|x| (x["kind"].to_string(), x["surfaces"].clone()))
            .collect()
    };
    let now = solids(json!(null));
    let mirrors = |v: &[(String, serde_json::Value)]| -> Vec<serde_json::Value> {
        let l = v.iter().filter(|x| x.0.contains("mirror"));
        l.map(|x| x.1.clone()).collect()
    };
    assert_eq!(mirrors(&now).len(), 1);
    for order in [json!(["TR", "RT"]), json!(["RT", "TR"])] {
        let both = solids(order);
        let mut m = mirrors(&both);
        m.sort_by_key(|x| x[0].is_null());
        assert_eq!(m, [mirrors(&now)[0].clone(), json!([null, null])]);
        for x in both.iter().filter(|x| !x.1[0].is_null()) {
            assert!(now.contains(x), "{x:?} {now:?}");
        }
    }
}

/// 途中の面での評価の像面の印: 指した面の頂点から、光の進む向きに `offset` だけ離れて、その向きに垂直に立つ（ミラーの後も、絞りの前でも）。
/// 光線は変わらず、置けない面は描かずに `notes` に書く
#[test]
fn the_layout_shows_where_the_evaluation_plane_is() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for f in ["examples/projects/P3_fold.json", "tests/refs/A0/system.zmx"] {
        let s = lensbench_engine::session::Session::new();
        let p = json!({ "file": root.join(f), "glass_dirs": [root.join("tests/glass")] });
        s.call("load", &p, None).unwrap();
        let plain = s.call("layout", &json!({}), None).unwrap();
        let n = plain["surfaces"].as_array().unwrap().len();
        let marks = |v: &serde_json::Value| -> Vec<serde_json::Value> {
            let l = v["plates"].as_array().unwrap().iter();
            l.filter(|x| x["kind"] == "evaluation").cloned().collect()
        };
        assert!(marks(&plain).is_empty());
        let xy = |v: &serde_json::Value| [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()];
        let breaks = |k: usize| {
            let v = s.call("surface", &json!({ "surface": k }), None).unwrap();
            v.to_string().contains("COORDBRK")
        };
        let mut seen = 0;
        for k in 1..n - 1 {
            let step = &plain["surfaces"][k]["axis"];
            if step.is_null() || breaks(k) {
                continue;
            }
            let at = json!({ "surface": k, "offset": 2.5 });
            let v = s.call("layout", &json!({ "image_at": at }), None).unwrap();
            assert_eq!(v["rays"], plain["rays"]);
            let m = marks(&v);
            assert_eq!((m.len(), &m[0]["name"]), (1, &json!("EVAL")), "{f} {k}");
            let pts = m[0]["pts"].as_array().unwrap();
            let (a, b) = (xy(&pts[0]), xy(pts.last().unwrap()));
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let at = xy(&plain["surfaces"][k]["vertex"]);
            let d = [mid[0] - at[0], mid[1] - at[1]];
            // 折ったミラーのすぐ後ろの座標ブレークまで進んだ向き
            let mut e = k;
            while plain["surfaces"][e]["t"] == 0.0 && breaks(e + 1) {
                e += 1;
            }
            let dir = xy(&plain["surfaces"][e]["axis"]);
            let along = d[0] * dir[0] + d[1] * dir[1];
            assert!((along - 2.5).abs() < 1e-6, "{f} {k}: {along}");
            assert!((d[0].hypot(d[1]) - 2.5).abs() < 1e-6, "{f} {k}: {d:?}");
            let up = [b[0] - a[0], b[1] - a[1]];
            assert!((up[0] * d[0] + up[1] * d[1]).abs() < 1e-6, "{f} {k}");
            seen += 1;
        }
        assert!(seen >= 3, "{f}: {seen}");
        let bad = json!({ "image_at": { "surface": "no such" } });
        let v = s.call("layout", &bad, None).unwrap();
        assert!(marks(&v).is_empty());
        assert!(v["notes"].to_string().contains("evaluation plane"), "{v}");
        // 3D も同じ印
        let p3 = json!({ "plane": "3d", "image_at": { "surface": n - 2, "offset": 2.5 } });
        let v = s.call("layout", &p3, None).unwrap().to_string();
        assert!(v.contains("\"evaluation\""));
    }
}
