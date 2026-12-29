//! 状態から動きの表を作る（serve の `motion_from_states`、CLI の `motion`）と、状態とずれたときの注意

use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// P17 の状態を、群の移動 shifts（G2・G3）と物体距離のものに替えたもの
fn p17(states: &[(&str, f64, f64, Option<f64>)]) -> Value {
    let f = Path::new(ROOT).join("examples/projects/P17_zoom_three_groups.json");
    let mut p: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    p["states"] = (states.iter())
        .map(|(n, a, b, d)| {
            let mut s = json!({"name": n, "set": {"G2": {"shift": a}, "G3": {"shift": b}}});
            if let Some(d) = d {
                s["system"] = json!({"object_distance": d});
            }
            s
        })
        .collect();
    p
}

/// 焦点距離 105・130・175 mm でピントを合わせた状態
const SHARP: [(&str, f64, f64, Option<f64>); 3] = [
    ("tele", 4.771929485724702, 24.575749478329808, None),
    ("wide", 1.6029193189514606, 5.38753444227165, None),
    ("mid", 3.8496572532450473, 14.595823247331557, None),
];

fn open(p: &Value) -> Session {
    let sv = Session::default();
    sv.call("doc_set", &json!({"project": p, "state": null}), None)
        .unwrap_or_else(|e| panic!("{}", e.message));
    sv
}

fn make(p: &Value, a: Value) -> Value {
    open(p)
        .call("motion_from_states", &a, None)
        .unwrap_or_else(|e| panic!("{}", e.message))
}

fn fails(p: &Value, a: Value) -> String {
    open(p)
        .call("motion_from_states", &a, None)
        .unwrap_err()
        .message
        .clone()
}

/// 動きの注意の文
fn drift(p: &Value) -> Vec<String> {
    let v = open(p).call("notices", &json!({}), None).unwrap();
    let all = v["notices"].as_array().unwrap();
    (all.iter().filter(|n| n["kind"] == "motion"))
        .map(|n| n["text"].as_str().unwrap().to_string())
        .collect()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// 状態は焦点距離の順に並び、点は状態の値そのまま。間は焦点距離もピントも途切れない
#[test]
fn a_zoom_stays_sharp_between_the_states() {
    let v = make(&p17(&SHARP), json!({}));
    let m = &v["motion"];
    assert_eq!(
        (&m["name"], &m["role"], &m["axis"]),
        (&json!("zoom"), &json!("zoom"), &json!("efl"))
    );
    assert_eq!(v["solved"], json!(["G2.shift", "G3.shift"]));
    assert_eq!(v["notes"], json!([]));
    let at = m["at"].as_array().unwrap();
    assert_eq!(at.len(), 23);
    for (i, (name, g2, g3, _)) in [(0, SHARP[1]), (11, SHARP[2]), (22, SHARP[0])] {
        assert_eq!(m["marks"][i / 11], json!({"at": at[i], "state": name}));
        assert_eq!(m["values"]["G2.shift"][i], json!(g2));
        assert_eq!(m["values"]["G3.shift"][i], json!(g3));
    }
    // 表の点と、点の真ん中（補間）で
    let points = v["points"].as_array().unwrap();
    assert_eq!(points.len(), 45);
    for w in points.windows(3).filter(|w| w[1]["in_table"] == false) {
        let p = &w[1];
        assert!((num(&p["efl"]) / num(&p["at"]) - 1.0).abs() < 2e-5, "{p}");
        // 像の RMS は両隣から 0.05 µm も悪くならない
        let side = num(&w[0]["merit"]).max(num(&w[2]["merit"]));
        assert!(num(&p["merit"]) < side + 5e-5, "{p} {side}");
    }
    for p in points.iter().filter(|p| p["in_table"] == true) {
        assert!((num(&p["efl"]) / num(&p["at"]) - 1.0).abs() < 1e-6, "{p}");
        assert!(num(&p["defocus"]).abs() < 0.06, "{p}");
    }
    // 状態の値の補間だけでは、間で焦点距離が位置とずれる
    let v = make(&p17(&SHARP), json!({"solve": false}));
    assert_eq!(v["motion"]["at"].as_array().unwrap().len(), 3);
    let off = (v["points"].as_array().unwrap().iter())
        .map(|p| (num(&p["efl"]) / num(&p["at"]) - 1.0).abs())
        .fold(0.0, f64::max);
    assert!(off > 3e-3, "{off}");
}

/// 動かす量が条件より多くても、状態の値から離れず、滑らかに動く。範囲を書いた量はその中に留まる
#[test]
fn more_groups_than_conditions() {
    let v = make(
        &p17(&SHARP),
        json!({"vars": ["G2.shift", "G3.shift=:24.6", "bfl.t"], "steps": 6}),
    );
    let m = &v["motion"]["values"];
    let row = |k: &str| -> Vec<f64> { m[k].as_array().unwrap().iter().map(num).collect() };
    let bfl = row("bfl.t");
    // 状態で同じ間隔は、状態の点では同じまま
    assert!(bfl[0] == bfl[7] && bfl[0] == bfl[14], "{bfl:?}");
    assert!(bfl.iter().all(|x| (x - bfl[0]).abs() < 0.2), "{bfl:?}");
    for k in ["G2.shift", "G3.shift"] {
        let r = row(k);
        assert!(r.windows(2).all(|w| w[1] > w[0]), "{k} {r:?}");
        assert!(k == "G2.shift" || r.iter().all(|x| *x <= 24.6), "{r:?}");
    }
    assert_eq!(v["notes"], json!([]));
}

/// 物体距離だけ違う状態はフォーカスになる。点は逆数で等間隔、1 つの量でピントを保つ
#[test]
fn states_at_several_distances_make_a_focus_motion() {
    let p = p17(&[
        ("near", 4.7719, 2.98733, Some(1000.0)),
        ("far", 4.7719, 24.44962, None),
        ("mid", 4.7719, 9.52412, Some(2000.0)),
    ]);
    let v = make(&p, json!({"steps": 5}));
    let m = &v["motion"];
    assert_eq!(
        (&m["name"], &m["axis"]),
        (&json!("focus"), &json!("object_distance"))
    );
    assert_eq!(v["solved"], json!(["G3.shift"]));
    let at = m["at"].as_array().unwrap();
    assert!(
        at[0].is_null() && num(&at[6]) == 2000.0 && num(&at[12]) == 1000.0,
        "{at:?}"
    );
    assert!((num(&at[3]) - 4000.0).abs() < 1e-5, "{}", at[3]);
    assert!(m["values"].get("object_distance").is_none());
    // どの状態でも同じで基本とだけ違う量も、表に入る
    assert_eq!(m["values"]["G2.shift"][4], json!(4.7719));
    for p in v["points"].as_array().unwrap() {
        assert!(num(&p["merit"]) < 0.0085, "{p}");
    }
}

/// 光線が通らない視野があれば、通る視野だけでピントを保ち、注意に書く
#[test]
fn fields_that_cant_be_traced_are_left_out() {
    let mut p = p17(&SHARP);
    p["fields"]["points"] = json!([[0, 0], [0, 85]]);
    let v = make(&p, json!({"steps": 2}));
    let n = v["notes"][0].as_str().unwrap();
    assert!(n.starts_with("only the fields 1 are used"), "{n}");
    assert_eq!(v["motion"]["at"].as_array().unwrap().len(), 7);
}

#[test]
fn what_is_refused() {
    let p = p17(&SHARP);
    let e = fails(&p, json!({"states": ["wide"]}));
    assert!(e.contains("2 or more states"), "{e}");
    let e = fails(&p, json!({"states": ["wide", "wide"]}));
    assert!(e.contains("written twice"), "{e}");
    let e = fails(&p, json!({"role": "focus"}));
    assert!(e.contains("at the same position"), "{e}");
    let e = fails(&p, json!({"vars": ["9.t"]}));
    assert!(e.contains('9'), "{e}");
    let e = fails(&p, json!({"vars": ["G9.shift"]}));
    assert!(e.contains("G9.shift is not a value"), "{e}");
    let e = fails(&p, json!({"rings": 0}));
    assert!(e.contains("rings"), "{e}");
    let e = fails(&p, json!({"step": 3}));
    assert!(e.contains("step"), "{e}");
    let mut q = p.clone();
    q["states"][0]["set"]["G2"]["on"] = json!(false);
    let e = fails(&q, json!({}));
    assert!(e.contains("G2.on"), "{e}");
}

/// CLI は表を文書に入れて書く。その後で状態やレンズを変えると、注意の一覧に出る
#[test]
fn a_written_motion_warns_when_the_states_change() {
    let dir = std::env::temp_dir().join(format!("lb-motion-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("z.json");
    std::fs::write(&f, p17(&SHARP).to_string()).unwrap();
    let run = |a: &[&str]| {
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_lensbench"))
            .args(["motion", f.to_str().unwrap(), "--json"])
            .args(a)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<Value>(&o.stdout).unwrap()
    };
    let v = run(&["--steps", "3", "--write", f.to_str().unwrap()]);
    assert_eq!(
        v["motion"],
        make(&p17(&SHARP), json!({"steps": 3}))["motion"]
    );
    // もう一度作れば置き換わる
    run(&["--steps", "2", "--write", f.to_str().unwrap()]);
    let p: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!(p["motions"].as_array().unwrap().len(), 1);
    assert_eq!(p["motions"][0]["at"].as_array().unwrap().len(), 7);

    assert_eq!(drift(&p), Vec::<String>::new());
    let mut q = p.clone();
    q["states"][0]["set"]["G3"]["shift"] = json!(24.0);
    let n = drift(&q);
    assert!(
        n.len() == 1
            && n[0].contains("state tele")
            && n[0].contains("G3.shift 24.575749 / 24.000000"),
        "{n:?}"
    );
    // レンズの形を変えると、表の値は同じでも焦点距離が違う
    let mut q = p.clone();
    q["blocks"][2]["source"]["surfaces"][0]["radius"] = json!(60.0);
    let n = drift(&q);
    assert!(
        n.len() == 3 && n[0].contains("(focal length, table / state: 1"),
        "{n:?}"
    );
    // 位置を当てた返事に、その位置での実際の焦点距離と注意。合っている動きでは出ない
    let placed = |p: &Value| {
        let r = open(p).call("motion_at", &json!({"at": {"zoom": 120.0}}), None);
        r.unwrap_or_else(|e| panic!("{}", e.message))
    };
    let (good, off) = (placed(&p), placed(&q));
    assert_eq!(
        (&good["actual"], &good["at_notes"]),
        (&json!({}), &json!([]))
    );
    let v = num(&off["actual"]["zoom"]);
    assert!((v / 120.0 - 1.0).abs() > 2e-3, "{v}");
    assert!(off["at_notes"][0]
        .as_str()
        .unwrap()
        .contains("the focal length is"));
}

/// 補間だけの動きでは、レンズを変えていなくても、状態の間で焦点距離が位置の数とずれる。注意はその場合にも合う文にし、
/// 状態の位置では出さない
#[test]
fn an_interpolated_motion_is_not_blamed_on_the_lens() {
    let p = with_motion(&p17(&SHARP), json!({"solve": false}));
    let placed = |at: f64| {
        let r = open(&p).call("motion_at", &json!({"at": {"zoom": at}}), None);
        r.unwrap_or_else(|e| panic!("{}", e.message))
    };
    let r = placed(150.0);
    let v = num(&r["actual"]["zoom"]);
    assert!((v / 150.0 - 1.0).abs() > 2e-3, "{v}");
    let n = r["at_notes"][0].as_str().unwrap();
    assert!(
        n.contains("Either the motion only interpolates between the states"),
        "{n}"
    );
    assert_eq!(placed(130.0)["at_notes"], json!([]));
}

/// 動き v を入れた文書
fn with_motion(p: &Value, a: Value) -> Value {
    let mut q = p.clone();
    q["motions"] = json!([make(p, a)["motion"]]);
    assert_eq!(drift(&q), Vec::<String>::new());
    q
}

/// 表に無い量を後から状態で変えると、位置を選んだ系は状態と違うので注意に出る
#[test]
fn values_the_table_lacks_are_reported() {
    let p = with_motion(&p17(&SHARP), json!({"steps": 2}));
    let mut q = p.clone();
    q["states"][0]["set"]["bfl"] = json!({"t": 25.0});
    let n = drift(&q);
    assert!(
        n.iter()
            .any(|n| n.contains("motion zoom doesn't have bfl.t,")),
        "{n:?}"
    );
    let mut q = p.clone();
    q["states"][0]["system"] = json!({"aperture": {"type": "epd", "value": 3.0}});
    let n = drift(&q);
    assert!(
        n.len() == 1 && n[0].contains("doesn't have aperture/value,"),
        "{n:?}"
    );
    // 連続に変えられない違いも
    let mut q = p;
    q["states"][0]["set"]["G2"]["on"] = json!(false);
    let n = drift(&q);
    assert!(n.iter().any(|n| n.contains("doesn't have G2.on,")), "{n:?}");

    let p = with_motion(
        &p17(&[
            ("near", 4.7719, 2.98733, Some(1000.0)),
            ("far", 4.7719, 24.44962, None),
        ]),
        json!({"steps": 2}),
    );
    let mut q = p;
    q["states"][0]["set"]["d1"] = json!({"t": 45.0});
    let n = drift(&q);
    assert!(
        n.len() == 1 && n[0].contains("motion focus doesn't have d1.t,"),
        "{n:?}"
    );
}

/// 小さい値の量は、その量の大きさで比べる
#[test]
fn small_values_are_compared_in_their_own_scale() {
    let mut p = p17(&SHARP);
    for (i, v) in [1e-8, 2e-8, 3e-8].into_iter().enumerate() {
        p["states"][i]["set"]["G1"] =
            json!({"surface_edits": [{"surface": 0, "set": {"asph": [0.0, v]}}]});
    }
    let mut q = with_motion(&p, json!({"steps": 2}));
    q["states"][2]["set"]["G1"]["surface_edits"][0]["set"]["asph"][1] = json!(9e-8);
    let n = drift(&q);
    assert!(
        n.len() == 1 && n[0].contains("G1:0.asph/1 3.000000e-8 / 9.000000e-8"),
        "{n:?}"
    );
}

/// どの状態でも正の間隔が間で負になれば、注意に書く
#[test]
fn elements_that_overlap_between_the_states_are_reported() {
    let p = p17(&[
        ("a", 0.0, -19.9, None),
        ("b", 18.0, -1.5, None),
        ("c", 25.0, 5.1, None),
    ]);
    let v = make(&p, json!({}));
    let m = &v["motion"]["values"];
    let row = |k: &str| -> Vec<f64> { m[k].as_array().unwrap().iter().map(num).collect() };
    let least = (row("G2.shift").iter().zip(row("G3.shift")))
        .map(|(a, b)| 20.0 - a + b)
        .fold(f64::MAX, f64::min);
    assert!(least < -0.1, "{least}");
    let n = v["notes"].to_string();
    assert!(n.contains("is negative (-") && n.contains("overlap"), "{n}");
}

/// ソルブ・ピックアップで決まる値は、動きが書いても動かない。注意を出す（像面の前のソルブと、群の移動は動く）
#[test]
fn a_value_set_by_a_solve_or_a_pickup_is_noted() {
    let solve = json!([{"op": "add_solve", "surface": 1, "kind": "marginal_height"}]);
    let pick = |dst: u32, what: &str| json!([{"op": "add_pickup", "dst": dst, "src": {"block": "L2", "surface": 0}, "what": what}]);
    let after = json!([{"op": "add_pickup", "dst": 1, "src": {"block": "L3", "surface": 1}, "what": "t", "scale": 0.5}]);
    // (L1 の操作, L3 の操作, 動かす量, 両端の値, 効かないか)
    let cases = [
        (json!([]), json!([]), "A2.t", [10.0, 30.0], false),
        (json!([]), solve.clone(), "A2.t", [10.0, 30.0], true),
        (json!([]), solve.clone(), "Z.shift", [0.0, 5.0], false),
        (pick(1, "t"), json!([]), "A1.t", [10.0, 30.0], true),
        (pick(1, "t"), json!([]), "Z.shift", [0.0, 5.0], true),
        // 群の前の間隔の元が、群の後ろの間隔（ソルブなし・あり）
        (after.clone(), json!([]), "Z.shift", [0.0, 5.0], false),
        (after, solve, "Z.shift", [0.0, 5.0], true),
        (pick(0, "c"), json!([]), "L1:0.c", [0.01, 0.03], true),
        (pick(0, "c"), json!([]), "L2:0.c", [0.01, 0.03], false),
    ];
    for (one, three, name, v, held) in cases {
        let lens = |id: &str, ops: &Value| {
            json!({"type": "lens", "id": id, "surface_ops": ops, "source": {"surfaces": [
                {"radius": 50.0, "t": 4.0, "medium": 1.5, "semi": 6.0}, {"radius": -80.0, "semi": 6.0}]}})
        };
        let p = json!({
            "format": "lensbench-project", "format_version": 2,
            "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4.0},
            "blocks": [{"type": "stop", "id": "S", "semi": 2.0}, {"type": "air", "id": "A0", "t": 1.0},
                lens("L1", &one), {"type": "air", "id": "A1", "t": 20.0},
                {"type": "group", "id": "Z", "blocks": [lens("L2", &json!([])), {"type": "air", "id": "A9", "t": 3.0}, lens("L3", &three)]},
                {"type": "air", "id": "A2", "t": 40.0}],
            "motions": [{"name": "zoom", "role": "zoom", "axis": "free", "at": [0.0, 1.0], "values": {name: v}}],
        });
        let n = drift(&p);
        assert_eq!(n.len(), usize::from(held), "{one} {three} {name}: {n:?}");
        assert!(
            n.iter()
                .all(|t| t.contains(&format!("motion zoom can't move {name} "))),
            "{n:?}"
        );
        // 注意のとおり、両端で値が同じか（群は前の間隔）
        let ends = [0.0, 1.0].map(|at| {
            let at = lensbench_project::motions::MotionPos {
                name: "zoom".into(),
                at: Some(at),
            };
            let q = lensbench_project::Project::from_json(&p.to_string()).unwrap();
            let q = q.with_motions(&[at], None).unwrap();
            let x = lensbench_project::expand(&q, &Default::default(), &Default::default());
            let s = x.unwrap().system;
            // 決まる値を変数にすると、名前が無いのではなく、決まっていると断る。名前の一覧には出ない
            if held && name != "Z.shift" {
                let p = s.param(name).unwrap();
                let e = s.with_params(&[(p, 1.0)]).unwrap_err().to_string();
                assert!(
                    e.contains("is set by a solve") || e.contains("is a pickup"),
                    "{e}"
                );
                assert_ne!(s.param_name(p), name);
            }
            let read = if name == "Z.shift" { "3.t" } else { name };
            s.get_param(s.param(read).unwrap()).unwrap()
        });
        assert_eq!(ends[0] == ends[1], held, "{name}: {ends:?}");
    }
}

/// 平面ミラーで折り返す系。turned なら、ミラーの後に 180° の座標変換を置き、後の長さの符号を変えて同じ系にする
fn folded(turned: bool) -> Value {
    let back = if turned { -1.0 } else { 1.0 };
    let lens = |id: &str, r: f64| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": r, "semi": 8, "t": 3, "medium": 1.5168}, {"radius": -r, "semi": 8}]}})
    };
    let air = |t: f64| json!({"type": "air", "t": t});
    let dummy = |id: &str| {
        json!({"type": "group", "id": id, "shift": 0, "blocks": [
            {"type": "surfaces", "id": format!("{id}s"), "surfaces": [{"semi": 9}]}]})
    };
    let mut blocks = vec![
        json!({"type": "stop", "id": "S", "semi": 4}),
        air(2.0),
        lens("L1", 100.0),
        air(10.0),
        json!({"type": "group", "id": "G", "shift": 0, "blocks": [lens("L2", 150.0)]}),
        air(20.0),
        json!({"type": "mirror", "id": "M", "surface": {"semi": 12}}),
    ];
    if turned {
        blocks.push(json!({"type": "surfaces", "id": "T", "surfaces": [
            {"coordinate_break": {"decenter": [0, 0], "tilt": [180, 0, 0]}}]}));
    }
    // D と E は状態の間で、D が E より先に動いて重なる
    blocks.extend([
        air(5.0 * back),
        dummy("D"),
        air(0.0),
        dummy("E"),
        air(20.0 * back),
    ]);
    let states = [
        ("a", 0.0, 0.0, 0.0),
        ("b", 1.3, 4.0, 4.0),
        ("c", 2.6, 8.0, 8.0),
        ("d", 4.0, 8.0, 16.0),
    ];
    let states = states.map(|(n, g, d, e)| {
        json!({"name": n, "set": {"G": {"shift": g}, "D": {"shift": d * back}, "E": {"shift": e * back}}})
    });
    json!({
        "format": "lensbench-project", "format_version": 2, "name": "folded",
        "wavelengths": [{"um": 0.5876}], "primary": 1,
        "aperture": {"type": "epd", "value": 6},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": blocks, "states": states,
    })
}

/// ミラーの後に 180° の座標変換があっても、像面までのずれは光の進む向きに正で、間の重なりも見つける
#[test]
fn a_turned_frame_after_a_mirror_changes_no_sign() {
    let [plain, turned] = [false, true].map(|t| make(&folded(t), json!({"solve": false})));
    let shifts = |v: &Value| -> Vec<f64> {
        let p = v["points"].as_array().unwrap();
        p.iter().map(|p| num(&p["defocus"])).collect()
    };
    let (a, b) = (shifts(&plain), shifts(&turned));
    assert!(a.len() == b.len() && a[0] > 5.0, "{a:?}");
    for (x, y) in a.iter().zip(&b) {
        assert!((x - y).abs() < 1e-9, "{a:?} {b:?}");
    }
    for v in [&plain, &turned] {
        let n = v["notes"].to_string();
        assert!(
            n.contains("moved by 7.") && !n.contains("moved by -"),
            "{n}"
        );
        assert!(n.contains("overlap between the states"), "{n}");
    }
}
