//! フォーカスカーブ（serve の `focus_curve`、CLI の `focus-curve`）と、ズームの動きがある文書のフォーカスの動き

use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// 群の移動（G2・G3）を基本の値にした P17。どちらも無限遠でほぼピントが合う（焦点距離 105・175 mm）
const WIDE: (f64, f64) = (1.6029193189514606, 5.38753444227165);
const TELE: (f64, f64) = (4.771929485724702, 24.575749478329808);

fn p17((g2, g3): (f64, f64)) -> Value {
    let f = Path::new(ROOT).join("examples/projects/P17_zoom_three_groups.json");
    let mut p: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    p["states"] = json!([]);
    for b in p["blocks"].as_array_mut().unwrap() {
        match b["id"].as_str() {
            Some("G2") => b["shift"] = json!(g2),
            Some("G3") => b["shift"] = json!(g3),
            _ => {}
        }
    }
    p
}

/// ズームの動き（焦点距離 105〜175 mm）を入れた P17
fn zoomed() -> Value {
    let mut p = p17(WIDE);
    p["states"] = [
        ("wide", WIDE),
        ("mid", (3.8496572532450473, 14.595823247331557)),
        ("tele", TELE),
    ]
    .iter()
    .map(|(n, (a, b))| json!({"name": n, "set": {"G2": {"shift": a}, "G3": {"shift": b}}}))
    .collect();
    let v = call(&p, "motion_from_states", &json!({}));
    p["motions"] = json!([v["motion"]]);
    p
}

fn open(p: &Value) -> Session {
    let sv = Session::default();
    sv.call("doc_set", &json!({"project": p, "state": null}), None)
        .unwrap_or_else(|e| panic!("{}", e.message));
    sv
}

fn call(p: &Value, method: &str, a: &Value) -> Value {
    let r = open(p).call(method, a, None);
    r.unwrap_or_else(|e| panic!("{}", e.message))
}

fn solve(p: &Value, a: Value) -> Value {
    call(p, "focus_curve", &a)
}

fn fails(p: &Value, a: Value) -> String {
    let r = open(p).call("focus_curve", &a, None);
    r.unwrap_err().message.clone()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn points(v: &Value, curve: usize) -> &Vec<Value> {
    v["curves"][curve]["points"].as_array().unwrap()
}

/// 開口で光線がけられるトリプレット。L1 の後ろの間隔 `a1` か L2 の後ろの間隔 `a2` でピントを合わせると、けられる光線の数が
/// 途中で変わる
fn clipped_triplet(fields: Value) -> Value {
    let face = |r: f64, semi: f64| json!({"radius": r, "semi": semi, "aperture": {"type": "circular", "max": semi}});
    let lens = |(r1, r2, t): (f64, f64, f64), (n, v): (f64, f64), (s1, s2): (f64, f64)| {
        let mut a = face(r1, s1);
        a["t"] = json!(t);
        a["medium"] = json!({"n": n, "v": v});
        json!({"type": "lens", "source": {"surfaces": [a, face(r2, s2)]}})
    };
    let air = |id: &str, t: f64| json!({"type": "air", "id": id, "t": t});
    json!({
        "format": "lensbench-project", "format_version": 2, "name": "clipped",
        "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}],
        "primary": 2,
        "aperture": {"type": "float"},
        "aiming": "real",
        "fields": fields,
        "blocks": [
            lens((22.01359, -435.76044, 3.258956), (1.62041, 60.32), (7.5, 7.0)),
            air("a1", 5.8),
            lens((-22.21328, 20.29192, 0.999975), (1.62, 36.37), (5.0, 4.4)),
            air("a2", 2.0),
            {"type": "stop", "id": "S", "semi": 4.2},
            air("a3", 2.750409),
            lens((79.6836, -18.39533, 2.952076), (1.62041, 60.32), (5.5, 6.0)),
            air("a4", 42.2),
        ],
    })
}

/// 動かすと光線がけられたり戻ったりする系でも、どの物体距離も解ける（評価の値が跳ぶ所で振れない）。視野を像高で
/// 書いた系は、像面のずれを測るときにも光線が動く
#[test]
fn clipped_rays_do_not_stop_the_curve() {
    let angle = json!({"type": "angle", "points": [[0, 0], [0, 10], [0, 14], [0, 20]]});
    let height =
        json!({"type": "real_image_height", "points": [[0, 0], [0, 9], [0, 12.6], [0, 18]]});
    for (fields, var, n) in [(angle, "a2.t", 41), (height, "a1.t", 11)] {
        let p = clipped_triplet(fields);
        let v = solve(&p, json!({"vars": [var], "near": 500, "points": n}));
        let on: Vec<&Value> = (points(&v, 0).iter())
            .filter(|p| p["in_table"] == true)
            .collect();
        assert_eq!(on.len(), n, "{var}: {}", v["notes"]);
        for p in on {
            // 跳ぶ所では、ピントのずれが跳びの大きさだけ残る
            assert!(num(&p["defocus"]).abs() < 5e-3, "{var}: {p}");
        }
    }
}

/// 像面を動かす理想レンズ f = 50: 像の距離・倍率・画の大きさは薄いレンズの式のとおり
#[test]
fn an_ideal_lens_follows_the_thin_lens_formula() {
    let f = 50.0;
    let p = json!({
        "format": "lensbench-project", "format_version": 2, "name": "thin",
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "float"},
        "fields": {"type": "angle", "points": [[0, 0], [0, 10]]},
        "blocks": [
            {"type": "stop", "id": "S", "semi": 5.0},
            {"type": "surfaces", "surfaces": [{"action": {"paraxial": {"f": f}}, "semi": 9}]},
            {"type": "air", "id": "b", "t": 48.0},
        ],
    });
    for focus in ["image", "paraxial"] {
        let v = solve(
            &p,
            json!({"vars": ["b.t"], "near": 200, "points": 5, "focus": focus}),
        );
        assert_eq!(v["notes"], json!([]), "{focus}");
        let m = &v["motion"];
        assert_eq!((&m["name"], &m["role"]), (&json!("focus"), &json!("focus")));
        assert_eq!(m["at"], json!([null, 800.0, 400.0, 266.66666667, 200.0]));
        let h = f * 10f64.to_radians().tan();
        for (k, p) in points(&v, 0)
            .iter()
            .filter(|p| p["in_table"] == true)
            .enumerate()
        {
            let s = p["at"].as_f64().unwrap_or(f64::INFINITY);
            let image = 1.0 / (1.0 / f - 1.0 / s);
            assert!((num(&p["values"][0]) - image).abs() < 1e-5, "{p}");
            assert_eq!(p["values"][0], m["values"]["b.t"][k]);
            assert!(
                (num(&p["breathing"]) - (image / f - 1.0)).abs() < 1e-6,
                "{p}"
            );
            let angle = (h / image).atan().to_degrees();
            assert!((num(&p["half_angle"]) - angle).abs() < 1e-6, "{p}");
            match k {
                0 => assert!(p["pmag"].is_null()),
                _ => assert!((num(&p["pmag"]) + image / s).abs() < 1e-6, "{p}"),
            }
        }
    }
}

/// 解いた表の点の間でも、その物体距離で解いた像の RMS から 1 µm も悪くならない
#[test]
fn the_table_stays_in_focus_between_its_points() {
    let p = p17(WIDE);
    let a = |x: Value| {
        let mut a = json!({"vars": ["G3.shift"]});
        a.as_object_mut()
            .unwrap()
            .extend(x.as_object().unwrap().clone());
        a
    };
    let v = solve(&p, a(json!({"near": 1000})));
    assert_eq!(v["notes"], json!([]));
    let all = points(&v, 0);
    assert_eq!(all.len(), 21);
    let mids: Vec<&Value> = all.iter().filter(|p| p["in_table"] == false).collect();
    let at: Vec<&Value> = mids.iter().map(|p| &p["at"]).collect();
    let exact = solve(&p, a(json!({"distances": at})));
    let exact = points(&exact, 0).iter().filter(|p| p["in_table"] == true);
    for (m, e) in mids.iter().zip(exact) {
        assert!((num(&m["at"]) / num(&e["at"]) - 1.0).abs() < 1e-12);
        assert!(num(&m["merit"]) < num(&e["merit"]) + 1e-5, "{m} {e}");
        assert!(
            (num(&m["values"][0]) - num(&e["values"][0])).abs() < 0.01,
            "{m} {e}"
        );
    }
    for p in all.iter().filter(|p| p["in_table"] == true) {
        assert!(num(&p["defocus"]).abs() < 2e-6, "{p}");
        assert!(
            num(&p["wfno"]) > 20.0 && num(&p["illumination"]) > 0.5,
            "{p}"
        );
    }
}

/// 2 つの群を別々に動かせば、同じ所から 1 つの群だけを動かすより像がよい。比で動かす量は、いつもその比
#[test]
fn floating_and_linked_groups() {
    let p = p17(WIDE);
    let run = |x: Value| solve(&p, x);
    let two = run(json!({"vars": ["G3.shift", "G2.shift=-3:6"], "near": 1000, "points": 4}));
    let first = &points(&two, 0)[0]["values"];
    let start = p17((num(&first[1]), num(&first[0])));
    let one = solve(
        &start,
        json!({"vars": ["G3.shift"], "near": 1000, "points": 4}),
    );
    let mut gain: f64 = 0.0;
    for (a, b) in points(&one, 0).iter().zip(points(&two, 0)) {
        if a["in_table"] == true {
            assert!(num(&b["merit"]) < num(&a["merit"]) + 1e-6, "{a} {b}");
            assert!(num(&b["defocus"]).abs() < 2e-6, "{b}");
            assert!((-3.0..=6.0).contains(&num(&b["values"][1])), "{b}");
            gain = gain.max(num(&a["merit"]) - num(&b["merit"]));
        }
    }
    assert!(gain > 1e-5, "{gain}");
    let tied = run(
        json!({"vars": ["G3.shift"], "linked": [{"name": "G2.shift", "ratio": 0.25}], "near": 1000, "points": 4}),
    );
    assert_eq!(tied["moved"], json!(["G3.shift", "G2.shift"]));
    for p in points(&tied, 0).iter().filter(|p| p["in_table"] == true) {
        let (a, b) = (num(&p["values"][0]) - WIDE.1, num(&p["values"][1]) - WIDE.0);
        assert!((b - 0.25 * a).abs() < 1e-8, "{p}");
        assert!(num(&p["defocus"]).abs() < 2e-6, "{p}");
    }
}

/// 比で動かす量も、プロジェクトに書いた範囲で止まる。届かない物体距離は、その量の名前を出して表から外す
#[test]
fn linked_values_keep_their_ranges() {
    let mut p = p17(WIDE);
    let ask = json!({"vars": ["G3.shift"], "linked": [{"name": "G2.shift", "ratio": 0.25}], "near": 2000, "points": 6});
    let moved = |v: &Value| -> Vec<f64> {
        let rows = points(v, 0).iter().filter(|p| p["in_table"] == true);
        rows.map(|p| num(&p["values"][1])).collect()
    };
    let v = solve(&p, ask.clone());
    let free = moved(&v);
    assert_eq!(free.len(), 6, "{}", v["notes"]);
    // 動く向きの側を、途中で止める
    let (first, last) = (free[0], free[5]);
    let mid = 0.5 * (first + last);
    let (lo, hi) = (
        first.min(last).min(WIDE.0) - 1.0,
        first.max(last).max(WIDE.0) + 1.0,
    );
    let (lo, hi) = if last > first { (lo, mid) } else { (mid, hi) };
    p["ranges"] = json!([{"value": "G2.shift", "min": lo, "max": hi}]);
    let v = solve(&p, ask);
    let kept = moved(&v);
    assert!((2..6).contains(&kept.len()), "{kept:?}");
    assert!(kept.iter().all(|x| (lo..=hi).contains(x)), "{kept:?}");
    let note = v["notes"].to_string();
    assert!(note.contains("G2.shift reaches the end"), "{note}");
}

/// ズームの動きと同じ名前は付けられない
#[test]
fn the_zoom_motion_is_not_replaced() {
    let ask = json!({"vars": ["G3.shift"], "near": 2000, "points": 3, "name": "zoom"});
    let e = fails(&zoomed(), ask);
    assert!(e.contains("motion zoom is a zoom motion"), "{e}");
}

/// ズームの動きがあれば、ズームの位置ごとに解いて、ズームの値に足す表にする。両端は書かなくても入る
#[test]
fn a_zoom_gets_a_table_over_its_positions() {
    let p = zoomed();
    let v = solve(&p, json!({"vars": ["G3.shift"], "near": 2000, "points": 6}));
    let zoom = &p["motions"][0]["at"];
    assert_eq!(v["zoom"], json!("zoom"));
    assert_eq!(v["motion"]["over"], json!({"motion": "zoom", "at": zoom}));
    assert!(v["motion"].get("values").is_none());
    let rows = v["motion"]["add"]["G3.shift"].as_array().unwrap();
    assert_eq!((rows.len(), rows[0].as_array().unwrap().len()), (23, 6));
    // 望遠ほど大きく動く
    let near = |r: &Value| num(&r[5]) - num(&r[0]);
    assert!(near(&rows[22]).abs() > 1.5 * near(&rows[0]).abs());
    assert!(num(&v["zoom_spread"]["G3.shift"]) > 1.0);
    for c in 0..23 {
        for p in points(&v, c).iter().filter(|p| p["in_table"] == true) {
            assert!(num(&p["defocus"]).abs() < 2e-6, "{p}");
        }
    }
    let v = solve(
        &p,
        json!({"vars": ["G3.shift"], "near": 2000, "points": 3, "zoom": [150]}),
    );
    let at = v["motion"]["over"]["at"].as_array().unwrap();
    assert_eq!((at.len(), &at[1]), (3, &json!(150.0)));
}

/// ズームの動きが持つ群は同じ位置のまま、物体距離だけが違う状態からも、フォーカスの動きを作れる
#[test]
fn a_focus_motion_leaves_the_groups_of_the_zoom_motion() {
    let mut p = zoomed();
    let mut near = p["states"][2].clone();
    near["name"] = json!("near");
    near["system"] = json!({"object_distance": 2000.0});
    p["states"].as_array_mut().unwrap().push(near);
    let v = call(
        &p,
        "motion_from_states",
        &json!({"states": ["tele", "near"], "steps": 1}),
    );
    assert_eq!(v["motion"]["role"], json!("focus"));
    assert!(v["motion"].get("values").is_none(), "{}", v["motion"]);
    // 点は、その状態の群の位置の系で見る
    for p in v["points"].as_array().unwrap() {
        assert!((num(&p["efl"]) - 175.0).abs() < 1e-3, "{p}");
    }
    assert!(v["notes"][0]
        .as_str()
        .unwrap()
        .starts_with("G2.shift, G3.shift are the same"));
}

/// 範囲の端で届かない物体距離は表から外して知らせる。動かす量・物体距離・像面の決め方の誤り
#[test]
fn what_cannot_be_solved_is_told() {
    let p = p17(WIDE);
    let v = solve(
        &p,
        json!({"vars": ["G3.shift=0:9"], "near": 1000, "points": 11}),
    );
    let n = v["motion"]["at"].as_array().unwrap().len();
    assert!((3..10).contains(&n), "{n}");
    assert_eq!(v["skipped"], 11 - n);
    let note = v["notes"][0].as_str().unwrap();
    assert!(
        note.contains("were left out") && note.contains("G3.shift reaches the end"),
        "{note}"
    );

    for (a, want) in [
        (json!({"near": 1000}), "G2.shift, G3.shift"),
        (json!({"vars": ["G3.shift"]}), "nearest object distance"),
        (json!({"vars": ["G3.shift"], "near": -5}), "positive"),
        (
            json!({"vars": ["G3.shift"], "near": 500, "far": 500}),
            "without repeats",
        ),
        (
            json!({"vars": ["G3.shift"], "near": 500, "zoom": [120]}),
            "no zoom motion",
        ),
        (
            json!({"vars": ["G3.shift", "G2.shift"], "near": 500, "focus": "paraxial"}),
            "only one value",
        ),
        (
            json!({"vars": ["G3.shift", "G3.shift"], "near": 500}),
            "written twice",
        ),
        (json!({"vars": ["G9.shift"], "near": 500}), "G9"),
        (
            json!({"vars": ["G3.shift=5:5.1"], "near": 500}),
            "not solved at object distance",
        ),
    ] {
        let e = fails(&p, a.clone());
        assert!(e.contains(want), "{a}: {e}");
    }
    assert!(fails(
        &zoomed(),
        json!({"vars": ["G3.shift"], "near": 900, "zoom": [300]})
    )
    .contains("300"));
}

/// CLI の結果は serve と同じで、`--write` は前のフォーカスの動きを置き換える
#[test]
fn the_command_writes_the_motion() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("focus_curve");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("z.json");
    let f = f.to_str().unwrap();
    std::fs::write(f, p17(WIDE).to_string()).unwrap();
    let run = |a: &[&str]| {
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_lensbench"))
            .args(["focus-curve", f, "--json", "--write", f])
            .args(a)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<Value>(&o.stdout).unwrap()
    };
    let v = run(&[
        "--var",
        "G3.shift",
        "--linked",
        "G2.shift=0.1",
        "--distances",
        "inf,3000,1000",
        "--name",
        "F",
    ]);
    let want = json!({"vars": ["G3.shift"], "linked": [{"name": "G2.shift", "ratio": 0.1}],
        "distances": [null, 3000, 1000], "name": "F"});
    assert_eq!(v["motion"], solve(&p17(WIDE), want)["motion"]);
    // 名前を書かなければ、文書にあるフォーカスの動きを作り直す
    run(&["--var", "G3.shift", "--near", "1000", "--points", "4"]);
    let p: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    let m = p["motions"].as_array().unwrap();
    assert_eq!((m.len(), &m[0]["name"]), (1, &json!("F")));
    assert_eq!(m[0]["at"].as_array().unwrap().len(), 4);
}

/// CLI は、プロジェクトの `design.focus_curve`（GUI の設定）を土台にし、書いた引数だけを替える
#[test]
fn the_command_starts_from_the_saved_settings() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("focus_curve_design");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("z.json");
    let mut p = p17(WIDE);
    p["design"] = json!({"focus_curve": {"points": 3, "near": "2000", "vars": [
        {"name": "G3.shift", "hi": "30"}, {"name": "G2.shift", "ratio": "0.1"}]}});
    std::fs::write(&f, p.to_string()).unwrap();
    let run = |a: &[&str]| {
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_lensbench"))
            .args(["focus-curve", f.to_str().unwrap(), "--json"])
            .args(a)
            .output()
            .unwrap();
        (o.status.success())
            .then(|| serde_json::from_slice::<Value>(&o.stdout).unwrap()["motion"].take())
            .ok_or(String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let vars = json!([{"name": "G3.shift", "hi": 30.0}]);
    let mut want = json!({"vars": vars, "linked": [{"name": "G2.shift", "ratio": 0.1}],
        "near": 2000, "points": 3});
    assert_eq!(run(&[]).unwrap(), solve(&p, want.clone())["motion"]);
    want["near"] = json!(1000);
    assert_eq!(run(&["--near", "1000"]).unwrap(), solve(&p, want)["motion"]);
    // 動かす量は、書いた分で全部を替える
    let want = json!({"vars": ["G3.shift"], "near": 2000, "points": 3});
    let got = run(&["--var", "G3.shift"]).unwrap();
    assert_eq!(got, solve(&p, want)["motion"]);
    p["design"]["focus_curve"]["near"] = json!("2 m");
    std::fs::write(&f, p.to_string()).unwrap();
    assert!(run(&[]).unwrap_err().contains("near"));
}

/// `design.focus_curve` の既定は計算の設定の既定と同じ
#[test]
fn saved_defaults_match_the_settings() {
    use lensbench_engine::focus_curve::FocusParams;
    let s = lensbench_project::FocusSaved::default();
    let p: FocusParams = serde_json::from_value(s.params().unwrap()).unwrap();
    assert_eq!(p, FocusParams::default());
}

/// 2 つの群を別々に動かすとき、動く要素の間隔は縁まで見て下限を割らず、ピントは合ったまま。動かす前から狭い所は、そこより
/// 狭くしない
#[test]
fn floating_groups_keep_a_gap() {
    // 遠い方では G3 と像面、近い方では G2 と G3 の前の平行平板が近づく
    let mut p = p17((4.6646819089, 22.168393683));
    for b in p["blocks"].as_array_mut().unwrap() {
        match b["id"].as_str() {
            Some("d2") => b["t"] = json!(-8.0),
            Some("G3") => {
                let face = |t: f64| json!({"radius": 0.0, "semi": 10.5, "t": t, "medium": 1.5168});
                let plate = json!({"type": "lens", "source": {"surfaces": [face(1.0), {"radius": 0.0, "semi": 10.5}]}});
                let lens = b["blocks"][0].clone();
                b["blocks"] = json!([plate, {"type": "air", "t": 27.0}, lens]);
            }
            _ => {}
        }
    }
    let run = |min: f64| {
        let v = solve(
            &p,
            json!({"vars": ["G3.shift", "G2.shift"], "near": 1250, "points": 11, "min_gap": min}),
        );
        let mut q = p.clone();
        q["motions"] = json!([v["motion"]]);
        let ask = json!({"cmd": "motion-check", "motion": "focus", "points": 41});
        let r = open(&q).call("analyze", &ask, None);
        let r = r.unwrap_or_else(|e| panic!("{}", e.message));
        let g: Vec<f64> = (r["gaps"].as_array().unwrap().iter())
            .map(|g| num(&g["min"]))
            .collect();
        (v, g)
    };
    let (_, free) = run(0.0);
    assert!(free[1] < 4.5, "{free:?}");
    let (v, held) = run(5.0);
    // 下限に当たっている。表の点の間の補間で割る分は知らせる
    assert!(held[1] > 5.0 - 0.05 && held[1] < 5.0, "{held:?}");
    let n = v["notes"].to_string();
    assert!(
        n.contains("less than the limit 5 mm (add more points to the table)"),
        "{n}"
    );
    // 動かす前の像面の前は 5 mm より狭いので、そこまで
    assert!(held[2] > 4.8316 - 1e-2, "{held:?}");
    for p in points(&v, 0).iter().filter(|p| p["in_table"] == true) {
        assert!(num(&p["defocus"]).abs() < 2e-6, "{p}");
    }
    // ズームの位置ごと: 広角では下限の 21 mm に、動かす前から狭い中間と望遠では、動かす前の値に当たる
    let p = zoomed();
    let v = solve(
        &p,
        json!({"vars": ["G3.shift", "G2.shift"], "near": 1000, "points": 4, "min_gap": 21.0, "zoom": [140.0]}),
    );
    for (c, touches) in [(0, true), (1, true), (2, false)] {
        let all = points(&v, c);
        // 像面の前の間隔
        let gap = |p: &Value| 27.0 - num(&p["values"][0]);
        let least = gap(&all[0]).min(21.0);
        for p in all.iter().filter(|p| p["in_table"] == true) {
            assert!(!touches || (gap(p) - least).abs() < 1e-5, "{c}: {p}");
            assert!(num(&p["defocus"]).abs() < 2e-6, "{p}");
        }
    }
    let e = fails(
        &p,
        json!({"vars": ["G3.shift"], "near": 1000, "min_gap": -1.0}),
    );
    assert!(e.contains("min_gap -1 (0 or more)"), "{e}");
}
