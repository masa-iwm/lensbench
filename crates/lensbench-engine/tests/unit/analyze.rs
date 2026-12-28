//! `lensbench_engine::analyze` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_engine::session::Session;
use serde_json::{json, Value};

#[test]
fn analyze_adds_the_figure_when_asked() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = Session::new();
    s.call(
        "load",
        &json!({
            "file": root.join("tests/refs/A0/system.zmx").display().to_string(),
            "glass_dirs": [root.join("tests/glass").display().to_string()],
        }),
        Some(1),
    )
    .unwrap();
    let plain = s
        .call("analyze", &json!({ "cmd": "mtf", "field": 1 }), Some(1))
        .unwrap();
    assert!(plain.get("figure").is_none());
    let r = s
        .call(
            "analyze",
            &json!({ "cmd": "wavefront", "field": 1, "figure": true }),
            Some(1),
        )
        .unwrap();
    // 波面の図に要る格子（map）は足す
    let im = &r["figure"]["views"][0]["panels"][0]["image"];
    assert!(im["w"].as_u64().unwrap() > 1, "{im}");
    let info = s
        .call(
            "analyze",
            &json!({ "cmd": "info", "figure": true }),
            Some(1),
        )
        .unwrap();
    assert_eq!(info["figure"], Value::Null);
    let e = s
        .call("analyze", &json!({ "cmd": "mtf", "figure": 1 }), Some(1))
        .unwrap_err();
    assert!(format!("{e:?}").contains("figure"), "{e:?}");
}

/// 同じ光どうしの干渉縞には注意が付く（値は出す）。違う腕どうしには付かない
#[test]
fn fringes_of_the_same_light_have_a_warning() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = Session::new();
    s.call(
        "load",
        &json!({
            "file": root.join("examples/projects/P16_twyman_green.json").display().to_string(),
            "glass_dirs": [root.join("tests/glass").display().to_string()],
        }),
        Some(1),
    )
    .unwrap();
    let warned = |b1: &str, b2: &str, mode: &str| {
        let q = json!({ "cmd": "interference", "beam1": b1, "beam2": b2, "mode": mode });
        let v = s.call("analyze", &q, Some(1)).unwrap();
        v.to_string().contains("are the same light")
    };
    for mode in ["pupil", "detector"] {
        assert!(!warned("test arm", "reference arm", mode));
        assert!(warned("test arm", "test arm", mode));
    }
    assert!(!warned("test arm", "ref", "pupil"));
}

/// 干渉計の見本 P16 の参照の腕（玉を通らない）の鏡に傾き tilt [°]、同じ腕に長さ add [mm] を足したもの
fn twyman(tilt: f64, add: f64, more: serde_json::Value) -> std::path::PathBuf {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text =
        std::fs::read_to_string(root.join("examples/projects/P16_twyman_green.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let ports = &mut v["blocks"][2]["ports"];
    ports["c"][1]["tilt"] = json!([tilt, 0.0, 0.0]);
    let t = ports["c"][0]["t"].as_f64().unwrap();
    ports["c"][0]["t"] = json!(t + add);
    for (k, x) in more.as_object().unwrap() {
        v[k] = x.clone();
    }
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let f = std::env::temp_dir().join(format!("lb-twyman-{}-{n}.json", std::process::id()));
    std::fs::write(&f, v.to_string()).unwrap();
    f
}

fn fringes(f: &std::path::Path, more: serde_json::Value) -> Result<serde_json::Value, String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = Session::new();
    let load = json!({ "file": f.display().to_string(), "glass_dirs": [root.join("tests/glass").display().to_string()] });
    s.call("load", &load, Some(1)).unwrap();
    let mut q = json!({ "cmd": "interference" });
    q.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    let r = s.call("analyze", &q, Some(1)).map_err(|e| e.to_string());
    std::fs::remove_file(f).ok();
    r
}

/// 参照球との縞は光束が 1 本で足りる: 光束の無いプロジェクトは今のシステム（選んだ状態）、1 本ならその光束。
/// 波面の RMS は `wavefront` と同じ
#[test]
fn fringes_with_the_reference_sphere_need_one_beam() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let glass = root.join("tests/glass").display().to_string();
    let run = |file: &str, state: Option<&str>| {
        let s = Session::new();
        let file = root.join("examples/projects").join(file);
        let load =
            json!({ "file": file.display().to_string(), "glass_dirs": [glass], "state": state });
        s.call("load", &load, Some(1)).unwrap();
        let ask = |q| s.call("analyze", &q, Some(1)).unwrap();
        let f = ask(json!({ "cmd": "interference", "beam2": "ref" }));
        let w = ask(json!({ "cmd": "wavefront", "field": 1 })).to_string();
        let rms = f["rms_waves"].as_f64().unwrap();
        assert!(
            rms > 0.0 && w.contains(&format!("\"rms\":{rms}")),
            "{rms}: {w}"
        );
        assert!(f["beam1"].is_null() && f["beam2"].is_null());
        rms
    };
    run("P1_tilted.json", None);
    let p: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("examples/projects/P6_states_focus_group.json"))
            .unwrap(),
    )
    .unwrap();
    let last = p["states"].as_array().unwrap().last().unwrap()["name"].clone();
    let (base, state) = (
        run("P6_states_focus_group.json", None),
        run("P6_states_focus_group.json", last.as_str()),
    );
    assert_ne!(base, state);
    // 光束が 1 本ならその光束
    let one = json!({ "states": [], "beams": [{ "name": "a", "path": "RT" }] });
    let v = fringes(&twyman(0.0, 0.0, one), json!({ "beam2": "ref" })).unwrap();
    assert_eq!(v["beam1"], "a");
}

/// 光束を省くと、2 つの状態・役割のある光束・2 本の光束から選ぶ。決まらなければ選べる名前を言う
#[test]
fn fringes_choose_the_two_arms() {
    let arms = |more: serde_json::Value, args: serde_json::Value| {
        let v = fringes(&twyman(0.0, 0.0, more), args)?;
        Ok::<_, String>([v["beam1"].clone(), v["beam2"].clone()])
    };
    let none = json!({});
    assert_eq!(
        arms(none.clone(), none.clone()).unwrap(),
        ["test arm", "reference arm"]
    );
    let one = |k: &str, n: &str| arms(json!({}), json!({ k: n })).unwrap();
    assert_eq!(one("beam1", "reference arm"), ["reference arm", "test arm"]);
    assert_eq!(one("beam2", "test arm"), ["reference arm", "test arm"]);
    let beams = |r: serde_json::Value| json!({ "states": [], "beams": r });
    let (a, b) = (
        json!({"name": "a", "path": "RT", "role": "reference"}),
        json!({"name": "b", "path": "TR"}),
    );
    let ghost = json!({"name": "g", "path": "TR", "role": "stray"});
    assert_eq!(
        arms(beams(json!([a, ghost, b])), json!({})).unwrap(),
        ["b", "a"]
    );
    let c = json!({"name": "c", "path": "TR"});
    let e = arms(beams(json!([a, b, c])), json!({})).unwrap_err();
    assert!(e.contains("a, b, c"), "{e}");
    assert!(arms(beams(json!([])), json!({})).is_err());
}

/// 腕の傾きと長さの差が結果に出る。鏡を θ 傾けると光は 2θ 振れ、鏡を d 遠ざけると光路長は 2d 長い
#[test]
fn fringes_tell_the_tilt_and_the_path_difference() {
    let of = |tilt: f64, add: f64, mode: &str| {
        let v = fringes(&twyman(tilt, add, json!({})), json!({ "mode": mode })).unwrap();
        let t: Vec<f64> = serde_json::from_value(v["tilt_difference_deg"].clone()).unwrap();
        (
            v["path_difference_mm"].as_f64().unwrap(),
            t[0].hypot(t[1]),
            v["warnings"].to_string(),
        )
    };
    for mode in ["pupil", "detector"] {
        let (p0, t0, w0) = of(0.0, 0.0, mode);
        assert!(t0 < 1e-9 && !w0.contains("angle"), "{t0} {w0}");
        let (p1, _, _) = of(0.0, 45.0, mode);
        assert!((p0 - p1 - 90.0).abs() < 1e-9, "{p0} {p1}");
        let (_, t, w) = of(0.01, 0.0, mode);
        assert!((t - 0.02).abs() < 1e-6, "{t}");
        // 瞳の上では傾きが縞に出ないので、注意に書く
        assert_eq!(w.contains("angle"), mode == "pupil", "{w}");
    }
}

/// 回折の点像の格子に光が入りきらない波長がある視野は、全部の波長を光線の密度にする（格子の大きさは波長で違うので、
/// 切れたまま重ねると、外側に長い波長だけが残って実物に無い色が付く）
#[test]
fn colored_point_images_are_not_cut_by_the_wavelength() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let glass = root.join("tests/glass").display().to_string();
    // (見本, 視野, 光線の密度になるか)
    for (file, field, rays) in [
        ("P2_off_air.json", 1, true),
        ("P5_triplet_blocks.json", 3, true),
        // 青だけ、裾の端のわずか（5 % 足らず）が切れる
        ("P5_triplet_blocks.json", 2, true),
        ("P5_triplet_blocks.json", 1, false),
    ] {
        let s = Session::new();
        let path = root.join("examples/projects").join(file);
        let load = json!({ "file": path.display().to_string(), "glass_dirs": [glass] });
        s.call("load", &load, Some(1)).unwrap();
        let run = |q: Value| {
            let mut q = q;
            q["field"] = json!(field);
            q["half"] = json!(0.05);
            q["cells"] = json!(24);
            s.call("analyze", &q, Some(1)).unwrap()
        };
        let a = run(json!({ "cmd": "color-psf" }));
        let b = run(json!({ "cmd": "color-psf", "method": "geometric", "rays": 20_000 }));
        let same = a["rows"][0]["image"] == b["rows"][0]["image"];
        let said = a["warnings"]
            .to_string()
            .contains("the ray density is used for them");
        assert_eq!(
            (same, said),
            (rays, rays),
            "{file} {field}: {}",
            a["warnings"]
        );
    }
}
