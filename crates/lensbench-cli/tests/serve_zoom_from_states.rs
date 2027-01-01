//! serve の `zoom_from_states`: ズーム軌跡の設定の初めの値を状態の今の値から作る

use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn p17() -> Value {
    let f = Path::new(ROOT).join("examples/projects/P17_zoom_three_groups.json");
    serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap()
}

fn call(sv: &Session, m: &str, p: Value) -> Value {
    sv.call(m, &p, None)
        .unwrap_or_else(|e| panic!("{m}: {}", e.message))
}

fn from_states(p: Value, state: Option<&str>) -> (Session, Value) {
    let sv = Session::default();
    call(&sv, "doc_set", json!({ "project": p, "state": state }));
    let v = call(&sv, "zoom_from_states", json!({}));
    (sv, v)
}

fn efl(p: &Value, state: &str) -> f64 {
    let sv = Session::default();
    call(&sv, "doc_set", json!({ "project": p, "state": state }));
    let v = call(&sv, "analyze", json!({ "cmd": "cardinal" }));
    let v = v.get("result").unwrap_or(&v);
    v["efl"].as_f64().unwrap()
}

/// 目標は状態ごとに読んだ系の焦点距離で、今の状態によらない。解くパラメータは状態で違う群の移動
#[test]
fn states_give_targets_and_parameters() {
    let p = p17();
    for at in [None, Some("mid")] {
        let (_, v) = from_states(p.clone(), at);
        assert_eq!(v["quantity"], "efl");
        for (s, n) in v["states"]
            .as_array()
            .unwrap()
            .iter()
            .zip(["wide", "mid", "tele"])
        {
            assert_eq!(s["name"], n);
            let (a, b) = (s["value"].as_f64().unwrap(), efl(&p, n));
            assert!((a - b).abs() < 1e-9 * b.abs(), "{n}: {a} {b}");
        }
        assert_eq!(
            v["vars"],
            json!([
                { "name": "G2.shift", "values": [0.0, 2.0, 5.0] },
                { "name": "G3.shift", "values": [0.0, 6.0, 14.0] },
            ])
        );
        assert_eq!(v["notes"], json!([]));
    }
}

/// 群の移動が違えば間隔は入れずに知らせ、群の移動が同じなら間隔を入れる。間隔だけの結果はそのまま解ける
#[test]
fn gaps_are_taken_only_without_moved_groups() {
    let mut p = p17();
    p["states"][2]["set"]["bfl"] = json!({ "t": 30.0 });
    let (_, v) = from_states(p.clone(), None);
    assert_eq!(v["vars"].as_array().unwrap().len(), 2);
    assert!(v["notes"][0]
        .as_str()
        .unwrap()
        .starts_with("bfl.t also differ"));
    p["states"] = json!([
        { "name": "a" },
        { "name": "b", "set": { "d1": { "t": 42.0 }, "d2": { "t": 18.0 } } },
    ]);
    let (sv, v) = from_states(p, None);
    let vars = v["vars"].as_array().unwrap();
    assert_eq!(vars[0], json!({ "name": "d1.t", "values": [40.0, 42.0] }));
    assert_eq!(vars[1], json!({ "name": "d2.t", "values": [20.0, 18.0] }));
    let names: Vec<&Value> = vars.iter().map(|x| &x["name"]).collect();
    let r = call(&sv, "zoom", json!({ "vars": names }));
    assert_eq!(r["path"].as_array().unwrap().len(), 2);
}

/// 物体が全部の状態で有限なら目標は近軸倍率。状態の無い系は誤り
#[test]
fn finite_objects_use_the_magnification() {
    let mut p = p17();
    p["object_distance"] = json!(500.0);
    let (_, v) = from_states(p.clone(), None);
    assert_eq!(v["quantity"], "pmag");
    assert!(v["states"][0]["value"].as_f64().unwrap().is_finite());
    p["states"] = json!([]);
    let sv = Session::default();
    call(&sv, "doc_set", json!({ "project": p }));
    let e = sv.call("zoom_from_states", &json!({}), None).unwrap_err();
    assert_eq!(e.message, "the system has no states");
}

/// 近軸レンズ 2 枚（f = 60・-60）の 3 構成。間隔 1.t が構成で違い、2.t は近軸の像までのソルブで決まる
const SOLVED: &str = "VERS 260327 42
MODE SEQ
UNIT MM X W X CM MR CPMM
ENPD 10
FTYP 0 0 1 1 0 0 0
YFLN 0
FWGN 1
WAVM 1 0.55 1
PWAV 1
SURF 0
  TYPE STANDARD
  CURV 0.0
  DISZ INFINITY
SURF 1
  STOP
  TYPE PARAXIAL
  PARM 1 60
  PARM 2 1
  DISZ 20
SURF 2
  TYPE PARAXIAL
  PARM 1 -60
  PARM 2 1
  DISZ 120
  MAZH 0 0
SURF 3
  TYPE STANDARD
  CURV 0.0
  DISZ 0
MNUM 3 1
THIC 1 1 20 0 0 0 1 1 0
THIC 1 2 25 0 0 0 1 1 0
THIC 1 3 30 0 0 0 1 1 0
";

fn from_zmx(name: &str, text: &str) -> (Session, Value) {
    let f = std::env::temp_dir().join(format!("lb-zoom-start-{}-{name}.zmx", std::process::id()));
    std::fs::write(&f, text).unwrap();
    let sv = Session::default();
    call(&sv, "load", json!({ "file": f.to_str().unwrap() }));
    let v = call(&sv, "zoom_from_states", json!({}));
    std::fs::remove_file(&f).unwrap();
    (sv, v)
}

/// .zmx の構成: ソルブで決まる間隔は入れずに知らせ、入れた物でそのまま軌跡が解ける
#[test]
fn solved_gaps_of_a_zmx_are_left_out() {
    let (sv, v) = from_zmx("solved", SOLVED);
    assert_eq!(
        v["vars"],
        json!([{ "name": "1.t", "values": [20.0, 25.0, 30.0] }])
    );
    let note = v["notes"][0].as_str().unwrap();
    assert!(note.starts_with("2.t ") && note.contains("solve"), "{note}");
    let states = v["states"].as_array().unwrap();
    let mut targets = Vec::new();
    // 2 枚の薄いレンズの焦点距離 f1 f2 / (f1 + f2 - d)
    for (s, want) in states.iter().zip([180.0, 144.0, 120.0]) {
        let got = s["value"].as_f64().unwrap();
        assert!((got - want).abs() < 1e-9 * want, "{got} {want}");
        targets.push(got * 1.01);
    }
    let r = call(
        &sv,
        "zoom",
        json!({ "configs": [1, 2, 3], "efl": targets, "vars": ["1.t"] }),
    );
    let path = r["path"].as_array().unwrap();
    assert_eq!(path.len(), 3);
    for (s, t) in path.iter().zip(&targets) {
        assert_eq!(s["error"], Value::Null, "{s}");
        assert!((s["efl"].as_f64().unwrap() - t).abs() < 1e-6 * t, "{s}");
    }
}

/// 像空間がアフォーカルなら、焦点距離を目標に入れずに知らせる
#[test]
fn an_afocal_system_gets_no_targets() {
    let mut p = p17();
    p["afocal"] = json!(true);
    let (_, v) = from_states(p, None);
    assert_eq!(v["vars"].as_array().unwrap().len(), 2);
    for s in v["states"].as_array().unwrap() {
        assert_eq!(s["value"], Value::Null, "{s}");
    }
    assert!(v["notes"].to_string().contains("afocal"), "{}", v["notes"]);
}

fn zoom(p: &Value, a: Value) -> Value {
    let sv = Session::default();
    call(&sv, "doc_set", json!({ "project": p, "state": null }));
    call(&sv, "zoom", a)
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// 群の移動のある状態で `bfl.t` を動かしても、像面は最後の玉より前に来ない（書いていない下限を、負の下限と取り違えない）。
/// 負の下限を書いたときだけ、前に来てよい
#[test]
fn the_image_stays_behind_the_lens_when_the_group_is_moved() {
    let tele = |bfl: &str, min: f64| {
        let v = zoom(
            &p17(),
            json!({"vars": ["d1.t", "d2.t", bfl], "efl": [100.0, 187.2, 218.1], "min_gap": min}),
        );
        num(&v["path"][2]["bfl.t"])
    };
    assert!(tele("bfl.t", 0.0) > -1e-6, "{}", tele("bfl.t", 0.0));
    assert!(tele("bfl.t", 10.0) > 10.0 - 1e-6, "{}", tele("bfl.t", 10.0));
    assert!(tele("bfl.t=-500:", 0.0) < -1.0);
}

/// 下限に触れた間隔も、広げた方が像がよくなるなら離れる。下限を変数の範囲に書いた同じ問題と、同じ答えになる
#[test]
fn a_gap_leaves_the_limit_when_wider_is_better() {
    let run = |(d1, d2, bfl): (f64, f64, f64), vars: [&str; 3], min: f64| {
        let mut p = p17();
        let set = |x: f64| json!({"d1": {"t": d1 + x}, "d2": {"t": d2}, "bfl": {"t": bfl}});
        p["states"] = json!([{"name": "a", "set": set(0.0)}, {"name": "b", "set": set(0.1)}]);
        let v = zoom(
            &p,
            json!({"vars": vars, "efl": [104.1, 104.1], "min_gap": min}),
        );
        assert_eq!(v["warnings"], json!([]));
        v["path"].as_array().unwrap().clone()
    };
    // G2 と G3 の縁の間隔は、中心より 0.1316 mm 狭い
    let bounds = ["d1.t", "d2.t=18.13158:", "bfl.t=18:"];
    for start in [(40.0, 20.0, 27.0), (42.0, 24.0, 21.0), (45.0, 29.0, 13.0)] {
        let held = run(start, ["d1.t", "d2.t", "bfl.t"], 18.0);
        let same = run(start, bounds, 0.0);
        for (a, b) in held.iter().zip(&same) {
            assert!((num(&a["d2.t"]) - 18.13158).abs() < 1e-4, "{a}");
            assert!(num(&a["bfl.t"]) > 18.1, "{a}");
            assert!(num(&a["merit"]) < 1.001 * num(&b["merit"]), "{a} {b}");
        }
        // 群の移動で動かすと、1 つの間隔が 2 つの変数で決まる
        let held = run(start, ["G1.shift", "G2.shift", "G3.shift"], 18.0);
        let x = |k: &str| num(&held[0][k]);
        let d2 = start.1 + x("G3.shift") - x("G2.shift");
        assert!((d2 - 18.13158).abs() < 1e-4, "{d2}");
        let bfl = start.2 - x("G3.shift");
        assert!((bfl - 18.5578).abs() < 1e-3, "{bfl}");
    }
}
