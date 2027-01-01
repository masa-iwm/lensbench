//! 絞りの位置（CLI の `--at iris=…`、serve の `load` の `at`・`motion_at`）: 開口だけを書き換えた系と結果が一致し、
//! 読み込んだ系・文書・元に戻す段は変わらない

use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn call(sv: &Session, m: &str, p: Value) -> Value {
    sv.call(m, &p, None)
        .unwrap_or_else(|e| panic!("{m}: {}", e.message))
}

fn p17() -> Value {
    let f = Path::new(ROOT).join("examples/projects/P17_zoom_three_groups.json");
    serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap()
}

fn doc(p: &Value, state: Option<&str>) -> Session {
    let sv = Session::default();
    call(&sv, "doc_set", json!({ "project": p, "state": state }));
    sv
}

fn analyze(sv: &Session, cmd: &str) -> Value {
    call(sv, "analyze", json!({ "cmd": cmd }))
}

/// 数を全部比べる（相対 1e-9）
fn near(a: &Value, b: &Value, at: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            assert!((x - y).abs() <= 1e-9 * (1.0 + y.abs()), "{at}: {x} と {y}");
        }
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{at}");
            for (i, (x, y)) in x.iter().zip(y).enumerate() {
                near(x, y, &format!("{at}/{i}"));
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            assert!(x.keys().eq(y.keys()), "{at}");
            for (k, v) in x {
                near(v, &y[k], &format!("{at}/{k}"));
            }
        }
        _ => assert_eq!(a, b, "{at}"),
    }
}

#[test]
fn the_same_f_number_written_in_the_document_gives_the_same_results() {
    let p = p17();
    for state in ["wide", "tele"] {
        let mut q = p.clone();
        q["aperture"] = json!({ "type": "fnum", "value": 60.0 });
        let want = doc(&q, Some(state));
        let sv = doc(&p, Some(state));
        let r = call(&sv, "motion_at", json!({ "at": { "iris": 60.0 } }));
        assert_eq!(r["at"], json!({ "iris": 60.0 }));
        assert_eq!(r["iris"]["clamped"], false);
        for cmd in ["spot", "wavefront", "mtf"] {
            near(&analyze(&sv, cmd), &analyze(&want, cmd), cmd);
        }
    }
}

#[test]
fn the_loaded_system_and_its_history_do_not_change() {
    let sv = doc(&p17(), Some("wide"));
    let open = analyze(&sv, "spot");
    let before = (
        call(&sv, "doc_get", json!({})),
        call(&sv, "system_data", json!({})),
    );
    let r = call(&sv, "motion_at", json!({ "at": { "iris": 80.0 } }));
    let f0 = r["iris"]["open"].as_f64().unwrap();
    assert!(f0 < 80.0 && r["iris"]["f_number"] == 80.0);
    let after = call(&sv, "doc_get", json!({}));
    for k in ["project", "undo", "undo_list", "notes"] {
        assert_eq!(before.0[k], after[k], "{k}");
    }
    assert_eq!(before.1, call(&sv, "system_data", json!({})));
    // 編集・元に戻すの後も同じ位置
    let stopped = analyze(&sv, "spot");
    assert_ne!(stopped, open);
    let r = call(&sv, "set", json!({ "values": { "aper": 5.0 } }));
    assert_eq!(r["at"], json!({ "iris": 80.0 }));
    let info = analyze(&sv, "info");
    near(&info["image_fno"], &json!(80.0), "image_fno");
    let r = call(&sv, "undo", json!({}));
    assert_eq!(r["at"], json!({ "iris": 80.0 }));
    near(&analyze(&sv, "spot"), &stopped, "undo");
    // 外せば元のまま
    let r = call(&sv, "motion_at", json!({ "at": {} }));
    assert_eq!((&r["at"], &r["iris"]["f_number"]), (&json!({}), &json!(f0)));
    assert_eq!(analyze(&sv, "spot"), open);
}

#[test]
fn the_f_number_is_kept_when_the_state_changes_and_stops_at_fully_open() {
    // テレの開放（F/34.3）より明るく、ワイド（F/24.3）より暗い値
    let p = p17();
    let sv = doc(&p, Some("wide"));
    let r = call(&sv, "motion_at", json!({ "at": { "iris": 30.0 } }));
    assert_eq!(r["iris"]["clamped"], false);
    let r = call(&sv, "doc_set", json!({ "project": p, "state": "tele" }));
    assert_eq!(r["at"], json!({ "iris": 30.0 }));
    assert_eq!(r["iris"]["clamped"], true);
    assert_eq!(r["iris"]["f_number"], r["iris"]["open"]);
    assert!(r["at_notes"][0].as_str().unwrap().contains("fully open"));
    // 戻れば選んだ値に
    let r = call(&sv, "doc_set", json!({ "project": p, "state": "wide" }));
    assert_eq!(r["iris"]["f_number"], 30.0);
}

#[test]
fn other_states_are_stopped_down_too() {
    let p = p17();
    let sv = doc(&p, Some("wide"));
    call(&sv, "motion_at", json!({ "at": { "iris": 60.0 } }));
    let mut q = p.clone();
    q["aperture"] = json!({ "type": "fnum", "value": 60.0 });
    let want = doc(&q, Some("wide"));
    let o = json!({ "states": ["wide", "tele"], "rays": 3 });
    let (a, b) = (call(&sv, "layout", o.clone()), call(&want, "layout", o));
    near(&a["rays"], &b["rays"], "rays");
}

#[test]
fn a_bad_position_is_refused_and_the_old_one_stays() {
    let sv = doc(&p17(), None);
    call(&sv, "motion_at", json!({ "at": { "iris": 60.0 } }));
    for at in [
        json!({ "iris": null }),
        json!({ "iris": 0 }),
        json!({ "iris": "8" }),
        json!({ "zoom": 3.0 }),
        json!([8]),
    ] {
        assert!(
            sv.call("motion_at", &json!({ "at": at }), None).is_err(),
            "{at}"
        );
    }
    assert_eq!(
        call(&sv, "system", json!({}))["at"],
        json!({ "iris": 60.0 })
    );
}

#[test]
fn load_takes_a_position_and_without_one_clears_it() {
    let f = Path::new(ROOT).join("examples/projects/P17_zoom_three_groups.json");
    let sv = Session::default();
    let r = call(&sv, "load", json!({ "file": f, "at": { "iris": 60.0 } }));
    assert_eq!(r["iris"]["f_number"], 60.0);
    assert_eq!(r["iris"]["aperture"]["type"], "epd");
    let r = call(&sv, "reload", json!({}));
    assert_eq!(r["at"], json!({ "iris": 60.0 }));
    // 当てられない位置では読み込まない
    let rev = call(&sv, "system", json!({}));
    assert!(sv
        .call(
            "load",
            &json!({ "file": f, "state": "tele", "at": { "x": 1.0 } }),
            None
        )
        .is_err());
    assert_eq!(rev, call(&sv, "system", json!({})));
    // 段を残す読み方は同じ文書の続きなので、省けば今の位置を当て直す
    let r = call(&sv, "load", json!({ "file": f, "history": "push" }));
    assert_eq!(r["at"], json!({ "iris": 60.0 }));
    let r = call(
        &sv,
        "load",
        json!({ "file": f, "history": "push", "at": {} }),
    );
    assert_eq!(r["at"], json!({}));
    call(&sv, "motion_at", json!({ "at": { "iris": 60.0 } }));
    let r = call(&sv, "load", json!({ "file": f }));
    assert_eq!(r["at"], json!({}));
}

fn cli(args: &[&str]) -> (bool, Value, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(ROOT)
        .args(args)
        .args(["--json", "--glass-dir", "tests/glass"])
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    (
        o.status.success(),
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

/// 絞りごとの性能の表は、絞りの位置や状態の開口を開放とみなしたことを言う。開放を丸めて書いた F 値は開放のまま
#[test]
fn the_iris_table_says_what_it_takes_as_fully_open() {
    let mut p = p17();
    let sv = doc(&p, None);
    let table = |sv: &Session| {
        let q = json!({ "cmd": "iris-table", "quantity": "spot", "points": 2, "figure": true });
        call(sv, "analyze", q)
    };
    let said = |v: &Value| v["warnings"].to_string().contains("iris position is set");
    let v = table(&sv);
    let open = v["open"].as_f64().unwrap();
    assert!(!said(&v) && v.get("state").is_none(), "{v}");
    call(&sv, "motion_at", json!({ "at": { "iris": open * 2.0 } }));
    let v = table(&sv);
    assert!(said(&v), "{}", v["warnings"]);
    near(&v["open"], &json!(open * 2.0), "open");

    // 絞った開口を書いた状態。開口を書かない状態では言わない
    let wide = doc(&p, Some("wide"));
    let v = table(&wide);
    assert!(v.get("state").is_none(), "{v}");
    let states = p["states"].as_array_mut().unwrap();
    let mut s = states[0].clone();
    s["name"] = json!("stopped");
    s["system"]["aperture"] = json!({ "type": "fnum", "value": open * 3.0 });
    states.push(s);
    let v = table(&doc(&p, Some("stopped")));
    assert_eq!(v["state"], "stopped", "{v}");
    near(&v["open_without_state"], &json!(open), "without");
    assert!(v["figure"].to_string().contains("stopped"), "{v}");
}

#[test]
fn the_command_line_takes_the_iris_for_every_kind_of_file() {
    // .zmx（像側 F 値 5）
    let zmx = "tests/refs/A7/system.zmx";
    let (ok, v, e) = cli(&["info", zmx, "--at", "iris=8"]);
    assert!(ok, "{e}");
    near(&v["image_fno"], &json!(8.0), "image_fno");
    let (ok, _, e) = cli(&["cardinal", zmx, "--at", "iris=2"]);
    assert!(ok && e.contains("fully open at F/5.0000"), "{e}");
    for (bad, why) in [
        ("zoom=2", "only project files have motions"),
        ("iris", "NAME=VALUE"),
        ("iris=inf", "must be an F-number"),
    ] {
        let (ok, _, e) = cli(&["cardinal", zmx, "--at", bad]);
        assert!(!ok && e.contains(why), "{bad}: {e}");
    }
    // 文書の値で回すコマンドは、絞らない結果を黙って出さずに断る
    for (cmd, rest) in [
        ("optimize", &["--var", "2.t"][..]),
        ("tolerance", &[]),
        ("drawing", &["--out", "never.html"]),
        ("make-thermal", &["--temps", "40", "--out", "never.json"]),
        ("zmx-beams", &["--out", "never.json"]),
    ] {
        let (ok, _, e) = cli(&[&[cmd, zmx, "--at", "iris=8"], rest].concat());
        let why = format!("can't be used with {cmd}:");
        assert!(!ok && e.contains(&why), "{cmd}: {e}");
    }
}

/// P17 に動きの表を足した文書: ズーム（焦点距離 10・20・40。G1 の 1 面の曲率も動く）と、ズームで量の変わるフォーカス。
/// 状態 wide・tele はズームの両端
fn moving() -> Value {
    let mut p = p17();
    p["motions"] = json!([
        {"name": "zoom", "role": "zoom", "axis": "efl", "at": [10.0, 20.0, 40.0],
         "values": {"G2.shift": [0.0, 2.0, 5.0], "G3.shift": [0.0, 6.0, 14.0], "G1:0.c": [0.0161, 0.0162, 0.0164]},
         "marks": [{"at": 10.0, "state": "wide"}, {"at": 40.0, "state": "tele"}]},
        {"name": "focus", "role": "focus", "axis": "object_distance", "at": [null, 2000.0],
         "over": {"motion": "zoom", "at": [10.0, 40.0]},
         "add": {"bfl.t": [[0.0, 0.5], [0.0, 1.5]]}}
    ]);
    p
}

/// [`moving`] の位置の値を文書に書いたもの（動き・状態なし）。c は G1 の 1 面の曲率（None なら元のまま）、object は物体距離
fn still(g2: f64, g3: f64, c: Option<f64>, bfl: f64, object: Option<f64>) -> Value {
    let mut p = p17();
    p.as_object_mut().unwrap().remove("states");
    if let Some(d) = object {
        p["object_distance"] = json!(d);
    }
    for b in p["blocks"].as_array_mut().unwrap() {
        match b["id"].as_str() {
            Some("G1") => {
                if let Some(c) = c {
                    b["surface_edits"] = json!([{ "surface": 0, "set": { "c": c } }]);
                }
            }
            Some("G2") => b["shift"] = json!(g2),
            Some("G3") => b["shift"] = json!(g3),
            Some("bfl") => b["t"] = json!(bfl),
            _ => {}
        }
    }
    p
}

/// 動きの位置を当てた系は、同じ値を文書に書いた系と同じ。フォーカスだけを当てたときのズームの位置は、状態の印から決まる
#[test]
fn a_motion_position_gives_the_same_results_as_the_values_written_in_the_document() {
    let cases = [
        (
            None,
            json!({ "zoom": 20.0 }),
            still(2.0, 6.0, Some(0.0162), 27.0, None),
        ),
        (
            Some("wide"),
            json!({ "focus": 2000.0, "zoom": 40.0 }),
            still(5.0, 14.0, Some(0.0164), 28.5, Some(2000.0)),
        ),
        (
            Some("wide"),
            json!({ "focus": 2000.0 }),
            still(0.0, 0.0, None, 27.5, Some(2000.0)),
        ),
        (
            Some("tele"),
            json!({ "focus": 2000.0 }),
            still(5.0, 14.0, None, 28.5, Some(2000.0)),
        ),
    ];
    for (state, at, want) in cases {
        for iris in [None, Some(60.0)] {
            let (mut at, sv) = (at.clone(), doc(&moving(), state));
            let mut want = want.clone();
            if let Some(f) = iris {
                at["iris"] = json!(f);
                want["aperture"] = json!({ "type": "fnum", "value": f });
            }
            let want = doc(&want, None);
            let r = call(&sv, "motion_at", json!({ "at": at }));
            assert_eq!(r["at"], at);
            for cmd in ["cardinal", "spot"] {
                let what = format!("{state:?} {at} {cmd}");
                near(&analyze(&sv, cmd), &analyze(&want, cmd), &what);
            }
        }
    }
    // 印の無い状態では、ズームの位置も要る
    let sv = doc(&moving(), Some("mid"));
    let e = sv
        .call("motion_at", &json!({ "at": { "focus": 2000.0 } }), None)
        .unwrap_err();
    assert!(e.message.contains("a position of zoom is needed"), "{e:?}");
}

/// 読み込んだ後の変更は、位置を動かしても残る。位置は文書を変えず、状態を替えると印の位置で当て直す
#[test]
fn a_motion_position_keeps_the_edits_and_follows_the_state() {
    let sv = doc(&moving(), Some("wide"));
    let before = call(&sv, "doc_get", json!({}))["project"].clone();
    call(&sv, "motion_at", json!({ "at": { "focus": 2000.0 } }));
    assert_eq!(call(&sv, "doc_get", json!({}))["project"], before);
    let at = |v: &Value| v["at"].clone();
    let r = call(
        &sv,
        "doc_set",
        json!({ "project": moving(), "state": "tele", "history": "keep" }),
    );
    assert_eq!(at(&r), json!({ "focus": 2000.0 }));
    let want = doc(&still(5.0, 14.0, None, 28.5, Some(2000.0)), None);
    near(&analyze(&sv, "spot"), &analyze(&want, "spot"), "tele");
}

/// 返事の `moved` は動きが決める量、面の表の `moved` は動きが決める面の値。表の値と `get` は文書のまま
#[test]
fn the_values_a_motion_decides_are_told_apart_from_the_document() {
    let sv = doc(&moving(), Some("wide"));
    let before = call(&sv, "surface", json!({}));
    assert!(before["surfaces"][1]["moved"].is_null());
    for (at, z, bfl, g3) in [
        (json!({ "zoom": 20.0 }), 20.0, None, 6.0),
        (
            json!({ "zoom": 40.0, "focus": 2000.0 }),
            40.0,
            Some(28.5),
            14.0,
        ),
    ] {
        let r = call(&sv, "motion_at", json!({ "at": at }));
        let m = |k: &str| r["moved"][k].clone();
        assert_eq!(m("G3.shift"), json!({ "motion": "zoom", "value": g3 }));
        let want = bfl.map(|t| json!({ "motion": "focus", "value": t }));
        assert_eq!(m("bfl.t"), want.clone().unwrap_or_default());
        let d = want.map(|_| json!({ "motion": "focus", "value": 2000.0 }));
        assert_eq!(m("object_distance"), d.unwrap_or_default());

        let now = call(&sv, "surface", json!({}));
        let placed = doc(
            &still(
                if z == 20.0 { 2.0 } else { 5.0 },
                g3,
                Some(if z == 20.0 { 0.0162 } else { 0.0164 }),
                bfl.unwrap_or(27.0),
                bfl.map(|_| 2000.0),
            ),
            None,
        );
        let placed = call(&placed, "surface", json!({}));
        let rows = |v: &Value| v["surfaces"].as_array().unwrap().clone();
        let mut keys = Vec::new();
        for ((a, b), p) in rows(&now).iter().zip(rows(&before)).zip(rows(&placed)) {
            let mut a = a.clone();
            let moved = a.as_object_mut().unwrap().remove("moved");
            assert_eq!(a, b);
            for (k, v) in moved.iter().flat_map(|m| m.as_object().unwrap()) {
                near(v, &p[k], k);
                keys.push(k.clone());
            }
            // 印の無い間隔・曲率は、位置を当てても変わらない
            for k in ["t", "c"] {
                if moved.as_ref().is_none_or(|m| m.get(k).is_none()) {
                    near(&a[k], &p[k], k);
                }
            }
        }
        assert!(keys.contains(&"c".into()) && keys.contains(&"t".into()));
        let v = call(&sv, "get", json!({ "param": "G3.shift" }));
        assert_eq!(v["value"], 0.0);
    }
    call(&sv, "motion_at", json!({ "at": {} }));
    assert_eq!(call(&sv, "surface", json!({})), before);
}

/// 重ね描きの状態にも同じ位置を当て、フォーカスの量は状態ごとのズームの位置で決まる
#[test]
fn overlaid_states_take_the_motion_position_of_their_own_mark() {
    let sv = doc(&moving(), Some("wide"));
    call(&sv, "motion_at", json!({ "at": { "focus": 2000.0 } }));
    let mut p = p17();
    p["object_distance"] = json!(2000.0);
    p["states"] = json!([
        {"name": "wide", "set": {"G2": {"shift": 0}, "G3": {"shift": 0}, "bfl": {"t": 27.5}}},
        {"name": "tele", "set": {"G2": {"shift": 5}, "G3": {"shift": 14}, "bfl": {"t": 28.5}}}
    ]);
    let want = doc(&p, Some("wide"));
    let o = json!({ "states": ["wide", "tele"], "rays": 3 });
    let (a, b) = (call(&sv, "layout", o.clone()), call(&want, "layout", o));
    near(&a["rays"], &b["rays"], "rays");

    // コマンドラインも同じ
    let dir = std::env::temp_dir().join(format!("lb-motion-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str, v: &Value| {
        let f = dir.join(name);
        std::fs::write(&f, v.to_string()).unwrap();
        f.display().to_string()
    };
    let (m, w) = (file("m.json", &moving()), file("w.json", &p));
    let run = |f: &str, more: &[&str]| {
        let svg = dir.join("out.svg").display().to_string();
        let given = ["layout", f, "--states", "wide,tele", "--out", &svg];
        let (ok, _, e) = cli(&[&given, more].concat());
        assert!(ok, "{e}");
        std::fs::read_to_string(&svg).unwrap()
    };
    let moved = run(&m, &["--at", "focus=2000"]);
    assert_eq!(moved, run(&w, &[]));
    assert_ne!(moved, run(&m, &[]));
    let s = file("s.json", &still(2.0, 6.0, Some(0.0162), 27.0, None));
    let (ok, a, e) = cli(&["spot", &m, "--at", "zoom=20"]);
    assert!(ok, "{e}");
    near(&a, &cli(&["spot", &s]).1, "spot");
    let (ok, _, e) = cli(&["spot", &m, "--at", "zom=20"]);
    assert!(!ok && e.contains("no motion zom (zoom, focus)"), "{e}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 状態の比較: 列の値は、その状態を選んだときの prescription・spot と同じ。ズームの位置を当てても状態の列は変わらず、
/// 今の位置の列が足される
#[test]
fn the_state_table_shows_each_state_as_it_is_and_the_current_position() {
    let table = |sv: &Session, mut p: Value| {
        p["cmd"] = json!("state-compare");
        call(sv, "analyze", p)["states"].clone()
    };
    let check = |c: &Value, sv: &Session, what: &str| {
        let (g, s) = (analyze(sv, "prescription"), analyze(sv, "spot"));
        for (k, w) in [
            ("effl", "effl"),
            ("total_track", "total_track"),
            ("bfl", "bfl"),
            ("image_fno", "image_fno"),
            ("working_fno", "wfno"),
            ("max_field", "max_field"),
            ("image_height", "paraxial_image_height"),
        ] {
            near(&c[k], &g["general"][w], &format!("{what} {k}"));
        }
        let rms = s["spot"].as_array().unwrap().iter();
        let rms: Vec<&Value> = rms.map(|r| &r["rms_centroid"]).collect();
        near(&c["rms_spot"], &json!(rms), what);
    };
    let sv = doc(&moving(), Some("mid"));
    let plain = table(&sv, json!({}));
    let names: Vec<&Value> = plain
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["name"])
        .collect();
    assert_eq!(names, ["wide", "mid", "tele"]);
    for c in plain.as_array().unwrap() {
        let n = c["name"].as_str().unwrap();
        check(c, &doc(&moving(), Some(n)), n);
    }
    call(&sv, "motion_at", json!({ "at": { "zoom": 20.0 } }));
    let moved = table(&sv, json!({}));
    near(&json!(moved.as_array().unwrap()[..3]), &plain, "states");
    assert_eq!(moved[3]["name"], "zoom=20");
    assert_eq!(moved[3]["position"], true);
    let at_20 = doc(&still(2.0, 6.0, Some(0.0162), 27.0, None), None);
    check(&moved[3], &at_20, "zoom=20");

    // 状態に印の無いフォーカスは、どの状態にも当てたまま（表の並びは頼んだ順）
    let far = json!({ "focus": 2000.0, "zoom": 20.0 });
    call(&sv, "motion_at", json!({ "at": far }));
    let focused = table(&sv, json!({ "states": "tele, wide" }));
    let tele = doc(&still(5.0, 14.0, None, 28.5, Some(2000.0)), None);
    check(&focused[0], &tele, "tele");
    assert_eq!(focused[0]["object_distance"], 2000.0);
    assert_eq!(focused[1]["name"], "wide");

    let bad = json!({ "cmd": "state-compare", "states": "wde" });
    let e = sv.call("analyze", &bad, None).unwrap_err();
    assert!(e.message.contains("wide, mid, tele"), "{}", e.message);
}

/// .zmx はコンフィグを番号で並べる。組めない状態があっても、ほかの状態は出る
#[test]
fn the_state_table_takes_the_configurations_of_a_zmx_and_skips_what_cannot_be_built() {
    let zmx = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/bs_configs/p7.zmx");
    // ガラスのカタログは LBSCH（試験の SCHOTT.AGF と同じもの）
    let dir = std::env::temp_dir().join(format!("lb_state_compare_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let agf = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/glass/SCHOTT.AGF");
    std::fs::copy(agf, dir.join("LBSCH.AGF")).unwrap();
    let glass = dir.to_str().unwrap();
    let (ok, out, e) = cli(&["state-compare", zmx, "--glass-dir", glass]);
    assert!(ok, "{e}");
    let v = out;
    assert_eq!(
        (&v["states"][0]["name"], &v["states"][1]["name"]),
        (&json!("1"), &json!("2"))
    );
    let one = ["state-compare", zmx, "--states", "2", "--glass-dir", glass];
    let (ok, one, e) = cli(&one);
    assert!(ok, "{e}");
    assert_eq!(one["states"], json!([v["states"][1]]));
    let (ok, out, e) = cli(&["spot", zmx, "--cfg", "2", "--glass-dir", glass]);
    std::fs::remove_dir_all(&dir).ok();
    assert!(ok, "{e}");
    let s = out;
    near(
        &v["states"][1]["rms_spot"][0],
        &s["spot"][0]["rms_centroid"],
        "spot",
    );

    let mut p = p17();
    p["states"][1]["set"]["G1"] =
        json!({ "surface_edits": [{ "surface": 0, "set": { "medium": "NOGLASS" } }] });
    let sv = doc(&p, Some("wide"));
    let v = analyze(&sv, "state-compare");
    assert_eq!(v["states"][1]["effl"], Value::Null);
    assert!(v["states"][2]["effl"].is_number());
    let w = v["warnings"].to_string();
    assert!(w.contains("mid: ") && w.contains("NOGLASS"), "{w}");
}

/// 図の `at`: 当てている位置を変えずに、その位置の図を返す（GUI の、両端の位置の外形）
#[test]
fn a_layout_takes_its_own_position() {
    let sv = doc(&moving(), Some("wide"));
    let draw = |at: Value| call(&sv, "layout", json!({ "at": at }))["solids"].clone();
    let own = draw(json!({ "zoom": 20.0 }));
    assert_ne!(own, call(&sv, "layout", json!({}))["solids"]);
    let at = json!({ "at": { "zoom": 20.0 } });
    assert_eq!(call(&sv, "system", json!({}))["at"], json!({}));
    call(&sv, "motion_at", at.clone());
    assert_eq!(call(&sv, "layout", json!({}))["solids"], own);
    assert_ne!(draw(json!({})), own);
    assert_eq!(call(&sv, "system", json!({}))["at"], at["at"]);
}

/// 隣り合う群の移動がどちらも 0 の位置（表の始め）でも、間の間隔は動きが決めている
#[test]
fn the_space_between_two_groups_is_moved_at_the_start_too() {
    let sv = doc(&moving(), Some("wide"));
    for zoom in [10.0, 25.0] {
        call(&sv, "motion_at", json!({ "at": { "zoom": zoom } }));
        let s = call(&sv, "surface", json!({}));
        let moved: Vec<usize> = (s["surfaces"].as_array().unwrap().iter().enumerate())
            .filter(|(_, s)| s["moved"].get("t").is_some())
            .map(|(j, _)| j)
            .collect();
        assert_eq!(moved, [3, 5, 7], "{zoom}");
    }
}

/// 動きに沿った性能: 1 つの位置の値は、同じ値を文書に書いた系の prescription・spot・mtf・field-curvature・
/// relative-illumination の値。始めに当てていた位置と文書は変わらず、いちばん悪い位置は並べた値の最大・最小
#[test]
fn the_motion_curve_holds_the_results_of_the_same_values_written_in_the_document() {
    let sv = doc(&moving(), Some("wide"));
    let ask = json!({ "cmd": "motion-curve", "points": 3, "freq": 20.0 });
    let plain = call(&sv, "analyze", ask.clone());
    assert_eq!(plain["motion"], "zoom");
    near(&plain["at"], &json!([10.0, 20.0, 40.0]), "at");
    assert_eq!(plain["state"], json!(["wide", null, "tele"]));
    assert!(plain.get("now").is_none());
    call(
        &sv,
        "motion_at",
        json!({ "at": { "zoom": 15.0, "focus": 2000.0 } }),
    );
    let moved = call(&sv, "analyze", ask);
    assert_eq!(moved["now"], json!({ "at": 15.0 }));
    assert_eq!(moved["others"], json!(["focus=2000"]));

    // (結果, 並びの番号, 同じ値を書いた文書)
    let far = Some(2000.0);
    for (o, k, want) in [
        (&plain, 1, still(2.0, 6.0, Some(0.0162), 27.0, None)),
        (&moved, 1, still(2.0, 6.0, Some(0.0162), 28.0, far)),
        (&moved, 2, still(5.0, 14.0, Some(0.0164), 28.5, far)),
    ] {
        let w = doc(&want, None);
        let g = analyze(&w, "prescription")["general"].clone();
        for (a, b) in [
            ("effl", "effl"),
            ("image_fno", "image_fno"),
            ("working_fno", "wfno"),
            ("total_track", "total_track"),
            ("bfl", "bfl"),
        ] {
            near(&o[a][k], &g[b], a);
        }
        let spot = analyze(&w, "spot");
        let mtf = call(&w, "analyze", json!({ "cmd": "mtf", "freqs": [20.0] }));
        let h = json!({ "cmd": "field-curvature", "points": 3, "wave": 1 });
        let dist = call(&w, "analyze", h)["waves"][0]["distortion"].clone();
        let h = json!({ "cmd": "relative-illumination", "points": 3 });
        let ri = call(&w, "analyze", h)["relative"].clone();
        // 視野は 0・1.5・3 度なので、正規化視野の 0・0.5・1
        for f in 0..3 {
            near(
                &o["rms_spot"][f][k],
                &spot["spot"][f]["rms_centroid"],
                "spot",
            );
            near(
                &o["tangential"][f][k],
                &mtf["mtf"][f]["tangential"][0],
                "mtf",
            );
            near(&o["sagittal"][f][k], &mtf["mtf"][f]["sagittal"][0], "mtf");
            near(&o["distortion"][f][k], &dist[f], "distortion");
            near(&o["illumination"][f][k], &ri[f], "illumination");
        }
        // 平らな像面なので、主光線の方向余弦 n の角
        let rays = call(
            &w,
            "analyze",
            json!({ "cmd": "rays", "fields": [3], "pupil": [0.0, 0.0] }),
        );
        let n = rays["columns"]["n"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone();
        let n = n.as_f64().unwrap();
        near(
            &o["chief_angle"][2][k],
            &json!(n.acos().to_degrees()),
            "chief",
        );
    }

    let spots: Vec<f64> = (plain["rms_spot"].as_array().unwrap().iter())
        .flat_map(|r| r.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()))
        .collect();
    let worst = &plain["worst"][0];
    assert_eq!(worst["quantity"], "spot");
    let max = spots.iter().copied().fold(0.0, f64::max);
    near(&worst["value"], &json!(max), "worst");
    let k = spots.iter().position(|x| *x == max).unwrap();
    assert_eq!(worst["field"], k / 3 + 1);
    assert_eq!(worst["at"], plain["at"][k % 3]);
}

/// 動画: CLI と serve が同じ画像を書き、端のコマはその位置の図のとおりに動く。ほかの動きは今の位置のまま
#[test]
fn a_movie_follows_a_motion() {
    let dir = std::env::temp_dir().join(format!("lb-movie-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = |n: &str| dir.join(n).display().to_string();
    std::fs::write(dir.join("m.json"), moving().to_string()).unwrap();
    let read = |n: &str| std::fs::read(dir.join(n)).unwrap();
    let make = |out: &str, more: &[&str]| {
        let (m, out) = (path("m.json"), path(out));
        let given = [
            "layout", &m, "--state", "wide", "--width", "300", "-o", &out,
        ];
        cli(&[&given, more].concat())
    };
    let zoom = ["--motion", "zoom", "--frames", "3"];
    let (ok, v, e) = make("c.png", &zoom);
    assert!(ok, "{e}");
    assert_eq!(
        v["written"],
        json!([path("c_001.png"), path("c_002.png"), path("c_003.png")])
    );
    assert!(make("c.gif", &zoom).0 && read("c.gif").starts_with(b"GIF89a"));
    let near = [&zoom[..], &["--at", "focus=2000"]].concat();
    assert!(make("n.png", &near).0);
    assert_ne!(read("n_001.png"), read("c_001.png"));

    let sv = doc(&moving(), Some("wide"));
    let ask = |out: &str| json!({ "file": path(out), "motion": "zoom", "frames": 3, "width": 300 });
    let v = call(&sv, "layout_export", ask("s.gif"));
    assert_eq!((&v["frames"], &v["format"]), (&json!(3), &json!("gif")));
    assert_eq!(read("s.gif"), read("c.gif"));
    call(
        &sv,
        "motion_at",
        json!({ "at": { "focus": 2000.0, "zoom": 20.0 } }),
    );
    call(&sv, "layout_export", ask("s.png"));
    assert_eq!(read("s_003.png"), read("n_003.png"));
    assert_eq!(call(&sv, "system", json!({}))["at"]["zoom"], json!(20.0));

    for (more, want) in [
        (vec!["--motion", "zom"], "no motion zom (zoom, focus)"),
        (
            vec!["--motion", "zoom", "--frames", "1"],
            "frames must be 2..1000",
        ),
        (
            vec!["--motion", "zoom", "--fps", "99"],
            "fps must be 0.1..50",
        ),
        (
            vec!["--motion", "zoom", "--states", "all"],
            "a movie can't be made",
        ),
        (vec!["--fps", "9"], "--motion"),
    ] {
        let (ok, _, e) = make("x.gif", &more);
        assert!(!ok && e.contains(want), "{more:?}: {e}");
    }
    let (ok, _, e) = make("x.svg", &zoom);
    assert!(!ok && e.contains("must be gif or png"), "{e}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 日本語では、F 値ごとの注意の理由も日本語で出る（外の文だけ訳し、中の理由を英語のまま残さない）
#[test]
fn the_notes_of_each_f_number_are_translated() {
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args([
            "iris-table",
            "tests/refs/A0/system.zmx",
            "--f-numbers",
            "1,8",
        ])
        .args(["--glass-dir", "tests/glass"])
        .env("LENSBENCH_LANG", "ja")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&o.stderr) + String::from_utf8_lossy(&o.stdout);
    let note = said.lines().find(|l| l.contains("F/1.00: ")).unwrap();
    assert!(
        note.contains("開放") && !note.contains("fully open"),
        "{note}"
    );
}
