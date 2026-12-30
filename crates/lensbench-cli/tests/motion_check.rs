//! 動きに沿った検査（motion-check）とカムの表（cam-table）: わざと作った当たり・範囲の外・折り返し・とびを見つけ、
//! 問題の無い動きでは出さない。表の値は、位置を当てた系の値と同じ

use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// ズームの動き at・G2・G3 の移動を足した P17（面は 1 絞り、2-3 G1、4-5 G2、6-7 G3、8 像面）
fn zoom(at: &[f64], g2: &[f64], g3: &[f64]) -> Value {
    let f = Path::new(ROOT).join("examples/projects/P17_zoom_three_groups.json");
    let mut p: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    p.as_object_mut().unwrap().remove("states");
    p["motions"] = json!([{ "name": "zoom", "role": "zoom", "axis": "efl", "at": at,
        "values": { "G2.shift": g2, "G3.shift": g3 } }]);
    p
}

fn plain() -> Value {
    zoom(&[10.0, 20.0, 40.0], &[0.0, 2.0, 5.0], &[0.0, 6.0, 14.0])
}

fn ask(p: &Value, q: Value) -> Result<Value, String> {
    let sv = Session::default();
    (sv.call("doc_set", &json!({ "project": p }), None)).map_err(|e| e.message)?;
    sv.call("analyze", &q, None).map_err(|e| e.message)
}

fn check(p: &Value) -> Value {
    ask(p, json!({ "cmd": "motion-check", "points": 21 })).unwrap()
}

fn is(a: &Value, b: f64, tol: f64) {
    let x = a.as_f64().unwrap_or(f64::NAN);
    assert!((x - b).abs() <= tol, "{a} と {b}");
}

/// 曲率半径 r の球面の、高さ 4 mm の矢高
fn sag(r: f64) -> f64 {
    r - (r * r - 16.0).sqrt()
}

#[test]
fn a_sound_motion_has_no_problem() {
    let mut p = plain();
    p["ranges"] = json!([{ "value": "G2.shift", "min": 0, "max": 5 }]);
    let v = check(&p);
    assert_eq!(v["ok"], true, "{v}");
    let gaps: Vec<_> = (v["gaps"].as_array().unwrap().iter())
        .map(|g| (g["from"].as_u64().unwrap(), g["to"].as_u64().unwrap()))
        .collect();
    assert_eq!(gaps, [(3, 4), (5, 6), (7, 8)]);
    // 縁（半直径 4 mm）では、曲率の差の分だけ中心より狭い
    let g = &v["gaps"][1];
    is(&g["axis"][0], 20.0, 1e-9);
    is(&g["clearance"][0], 20.0 + sag(31.0) - sag(20.67), 1e-9);
    is(&g["height"], 4.0, 1e-12);
    // 最後の間隔は像面までで、中心で見る
    is(&v["gaps"][2]["min"], 13.0, 1e-9);
    is(&v["gaps"][2]["at"], 40.0, 1e-9);
    assert_eq!(v["fit"], json!([]));
    assert_eq!(
        (&v["ranges"][0]["out"], &v["ranges"][0]["high"]),
        (&json!(0), &json!(5.0))
    );
    for m in v["moves"].as_array().unwrap() {
        assert_eq!(m["turns"], json!([]), "{m}");
        assert!(m.get("jump").is_none(), "{m}");
    }
}

/// 中心は 0.1 mm あいていても、縁で重なる
#[test]
fn elements_that_meet_between_the_ends_are_found() {
    let v = check(&zoom(
        &[10.0, 20.0, 40.0],
        &[0.0, 25.9, 5.0],
        &[0.0, 6.0, 14.0],
    ));
    assert_eq!(v["ok"], false);
    let bad: Vec<_> = (v["gaps"].as_array().unwrap().iter())
        .filter(|g| g["ok"] == false)
        .collect();
    assert_eq!(bad.len(), 1, "{v}");
    assert_eq!((&bad[0]["from"], &bad[0]["to"]), (&json!(5), &json!(6)));
    let k = (v["at"].as_array().unwrap().iter())
        .position(|x| (x.as_f64().unwrap() - 20.0).abs() < 1e-9)
        .unwrap();
    is(&bad[0]["axis"][k], 0.1, 1e-9);
    is(&bad[0]["clearance"][k], 0.1 + sag(31.0) - sag(20.67), 1e-9);
    // いちばん狭いのは、表の点の間のこともある
    assert!(bad[0]["min"].as_f64() <= bad[0]["clearance"][k].as_f64());
    let at = bad[0]["at"].as_f64().unwrap();
    assert!((15.0..=20.0001).contains(&at), "{at}");
    // 許す間隔を広げると、残りの間隔も引っかかる
    let q = json!({ "cmd": "motion-check", "points": 21, "min_gap": 14.0 });
    let v = ask(&plain(), q).unwrap();
    assert_eq!(
        (&v["ok"], &v["gaps"][2]["ok"]),
        (&json!(false), &json!(false))
    );
}

#[test]
fn values_out_of_range_turns_and_jumps_are_found() {
    let mut p = plain();
    p["ranges"] =
        json!([{ "value": "G2.shift", "min": 0, "max": 3 }, { "value": "G3.shift", "max": 14 }]);
    let v = check(&p);
    assert_eq!(v["ok"], false);
    assert_eq!(v["ranges"][0]["worst"], json!({ "at": 40.0 }));
    assert!(v["ranges"][0]["out"].as_u64().unwrap() > 1);
    assert_eq!(v["ranges"][1]["out"], 0);

    // 折り返しは位置を出すが、誤りにはしない
    let v = check(&zoom(
        &[10.0, 20.0, 40.0],
        &[0.0, 4.0, 1.0],
        &[0.0, 6.0, 14.0],
    ));
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(
        v["moves"][0]["turns"],
        json!([{ "at": 20.0, "value": 4.0 }])
    );
    assert_eq!(v["moves"][1]["turns"], json!([]));

    // 1 か所だけ前後の 10 倍動く
    let at = [10.0, 12.0, 14.0, 17.0, 20.0, 24.0, 29.0, 35.0];
    let g3 = [0.0, 0.5, 1.0, 1.5, 6.5, 7.0, 7.5, 8.0];
    let v = check(&zoom(&at, &[0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5], &g3));
    assert_eq!(v["ok"], false);
    assert!(v["moves"][0].get("jump").is_none(), "{v}");
    assert_eq!(v["moves"][1]["jump"], json!({ "from": 17.0, "to": 20.0 }));
}

/// 動かない輪（内径 6 mm）に、半直径 4 mm の G2 が後ろへ動いて当たる
#[test]
fn a_part_that_collides_on_the_way_is_found() {
    let mut p = plain();
    p["mechanics"] = json!([{ "name": "ring", "offset": [0, 0, 49.5],
        "mech": { "bores": [{ "z0": 0, "z1": 2, "diameter": 6 }], "length": 2, "outer_diameter": 30 } }]);
    let v = check(&p);
    assert_eq!(v["ok"], false, "{v}");
    let f = &v["fit"][0];
    assert_eq!(
        (&f["kind"], &f["part"]),
        (&json!("collision"), &json!("ring"))
    );
    let n = f["positions"].as_u64().unwrap();
    assert!(n > 0 && n < v["at"].as_array().unwrap().len() as u64, "{f}");
    assert!(f["at"].as_f64().unwrap() > 20.0, "{f}");
}

#[test]
fn the_cam_table_holds_the_moved_values_and_the_travel_of_each_group() {
    let q = json!({ "cmd": "cam-table", "points": 3, "angle": 120 });
    let v = ask(&plain(), q).unwrap();
    assert_eq!(v["table"]["angle [deg]"], json!([0.0, 60.0, 120.0]));
    // 列は、見出しを結果のほかの所から引く
    let col = |v: &Value, key: &Value| v["table"][key.as_str().unwrap()].clone();
    for (i, (z, a, b)) in [(10.0, 0.0, 0.0), (20.0, 2.0, 6.0), (40.0, 5.0, 14.0)]
        .into_iter()
        .enumerate()
    {
        is(&col(&v, &v["position"])[i], z, 1e-9);
        is(&col(&v, &v["moved"][0]["column"])[i], a, 1e-9);
        is(&col(&v, &v["moved"][1]["column"])[i], b, 1e-9);
        // 群は像面に対して、書いた移動のとおりに動く
        for (g, t) in [0.0, a, b].into_iter().enumerate() {
            is(&col(&v, &v["groups"][g]["column"])[i], t, 1e-9);
        }
    }
    let ends: Vec<_> = (v["groups"].as_array().unwrap().iter())
        .map(|g| (g["first"].as_u64().unwrap(), g["last"].as_u64().unwrap()))
        .collect();
    assert_eq!(ends, [(2, 3), (4, 5), (6, 7)]);

    // 角度を群の移動に比例させると、その群は等間隔に動く
    let by = |p: &Value, by: &str| ask(p, json!({ "cmd": "cam-table", "points": 5, "by": by }));
    let v = by(&plain(), "G2.shift").unwrap();
    for i in 0..5 {
        is(&v["table"]["G2.shift [mm]"][i], 1.25 * i as f64, 1e-9);
    }
    let v = by(&plain(), "position").unwrap();
    is(&v["table"]["focal length [mm]"][1], 17.5, 1e-9);
    // 動かない群の移動は、間の点でも丸めの差を残さず 0
    assert_eq!(v["table"]["travel S2-S3 [mm]"], json!(vec![0.0; 5]));
    // 折り返す量・動かない量は断る
    let back = zoom(&[10.0, 20.0, 40.0], &[0.0, 4.0, 1.0], &[0.0, 6.0, 14.0]);
    assert!(by(&back, "G2.shift").unwrap_err().contains("turns back"));
    assert!(by(&back, "G3.shift").is_ok());
    assert!(by(&back, "d1.t").unwrap_err().contains("G2.shift"));
}

/// 群の移動を、面の並びと移動の組で
fn travels(p: &Value) -> Vec<(u64, u64, Vec<f64>)> {
    let v = ask(p, json!({ "cmd": "cam-table", "points": 2 })).unwrap();
    (v["groups"].as_array().unwrap().iter())
        .map(|g| {
            let t = v["table"][g["column"].as_str().unwrap()].as_array();
            let t = t.unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            let at = |k: &str| g[k].as_u64().unwrap();
            (at("first"), at("last"), t)
        })
        .collect()
}

/// 光がミラーで戻る系でも、群の移動は実際に動いた量になる（間隔の和では、戻る区間の符号が逆になる）
#[test]
fn the_travel_is_the_real_one_when_mirrors_send_the_light_back() {
    let air = |id: &str, t: f64| json!({ "type": "air", "id": id, "t": t });
    let mut p = plain();
    let o = p.as_object_mut().unwrap();
    o.remove("ranges");
    let mirror = |r: f64| json!({ "type": "mirror", "surface": { "radius": r, "semi": 10 } });
    let lens = json!({ "type": "lens", "id": "L", "source": { "surfaces": [
        { "radius": 40.0, "semi": 6.0, "t": 4.0, "medium": "N-BK7" }, { "radius": -60.0, "semi": 6.0 }] } });
    let stop = json!({ "type": "stop", "semi": 4 });
    let motion = |values: Value| json!([{ "name": "zoom", "role": "zoom", "axis": "free", "at": [0, 1], "values": values }]);
    // 2 枚ミラー: 間隔を両方 1 mm 広げると、動くのは 2 枚目だけで、像と反対の側へ 1 mm
    p["blocks"] = json!([
        stop,
        air("Z", 60.0),
        mirror(-200.0),
        air("A", 70.0),
        mirror(-100.0),
        air("B", 90.0)
    ]);
    p["motions"] = motion(json!({ "A.t": [70, 71], "B.t": [90, 91] }));
    let t = travels(&p);
    assert_eq!(t.len(), 2, "{t:?}");
    assert_eq!(t[0].2, [0.0, 0.0], "{t:?}");
    assert!((t[1].2[1] + 1.0).abs() < 1e-9, "{t:?}");

    // 45° の折り返しミラーの前の玉と後の玉: どちらも、入る光軸に沿って動いた量
    let mut fold = mirror(0.0);
    fold["surface"] = json!({ "semi": 10 });
    fold["fold"] = json!([45, 0]);
    let mut second = lens.clone();
    second["id"] = json!("M");
    p["blocks"] = json!([
        stop,
        air("Z", 10.0),
        lens,
        air("A", 40.0),
        fold,
        air("B", 30.0),
        second,
        air("C", 50.0)
    ]);
    p["motions"] = motion(json!({ "A.t": [40, 38], "B.t": [30, 33], "C.t": [50, 47] }));
    let t = travels(&p);
    let ends: Vec<f64> = t.iter().map(|x| x.2[1]).collect();
    assert_eq!(ends.len(), 3, "{t:?}");
    for (a, b) in ends.iter().zip([2.0, 0.0, 3.0]) {
        assert!((a - b).abs() < 1e-9, "{t:?}");
    }
}

/// 同じ玉を往復で 2 回通る系では、行きと帰りの面に同じ移動が出る
#[test]
fn a_lens_passed_twice_has_one_travel() {
    let f = Path::new(ROOT).join("examples/projects/P4_double_pass.json");
    let mut p: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    p["blocks"][3]["id"] = json!("B");
    p["motions"] = json!([{ "name": "zoom", "role": "zoom", "axis": "free", "at": [0, 1],
        "values": { "B.t": [30, 20] } }]);
    let t = travels(&p);
    let (go, back) = (&t[0], &t[t.len() - 1]);
    assert!(go.0 < back.0, "{t:?}");
    assert!((go.2[1] - back.2[1]).abs() < 1e-9, "{t:?}");
}

/// コマンドラインで csv と xlsx に書ける
#[test]
fn the_cam_table_is_written_as_csv_and_xlsx() {
    let dir = std::env::temp_dir().join(format!("lb-cam-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = dir.join("zoom.json");
    std::fs::write(&doc, plain().to_string()).unwrap();
    let write = |name: &str| {
        let to = dir.join(name);
        let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
            .args([
                "cam-table",
                doc.to_str().unwrap(),
                "--points",
                "3",
                "--angle",
                "90",
            ])
            .args(["--save", to.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        std::fs::read(to).unwrap()
    };
    let csv = String::from_utf8(write("cam.csv")).unwrap();
    let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').lines().collect();
    assert_eq!(
        lines[0],
        "angle [deg],focal length [mm],G2.shift [mm],G3.shift [mm],travel S2-S3 [mm],travel S4-S5 [mm],travel S6-S7 [mm]"
    );
    assert_eq!(lines.len(), 4);
    assert!(lines[3].starts_with("90.0,40.0,5.0,14.0,"), "{}", lines[3]);
    assert!(write("cam.xlsx").starts_with(b"PK"));
    std::fs::remove_dir_all(&dir).ok();
}
