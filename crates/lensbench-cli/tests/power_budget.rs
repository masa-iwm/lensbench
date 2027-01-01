//! 光量の通し計算（`power-budget`）: 手で追える系（ファイバー → ND → BS → 理想レンズ → カメラ）で式の値と合う、
//! BS の口の先の検出器に落ちる 2 本の光束の干渉の山、出方と物体の食い違い

use serde_json::{json, Value};
use std::process::Command;

fn run(args: &[&str]) -> (bool, Value, String) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(args)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    (
        o.status.success(),
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

/// プロジェクト v を一時のフォルダに書いて power-budget を回す
fn budget(name: &str, v: &Value, extra: &[&str]) -> (bool, Value, String) {
    let dir = std::env::temp_dir().join(format!("lensbench-power-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(format!("{name}.json"));
    std::fs::write(&f, v.to_string()).unwrap();
    let p = f.to_str().unwrap();
    let mut a = vec!["power-budget", p, "--glass-dir", "tests/glass", "--json"];
    a.extend(extra);
    run(&a)
}

/// 波長 λ [µm] の光 1 W の光子の数 [1/s]
fn photons_per_joule(l: f64) -> f64 {
    l * 1e-6 / (6.626_070_15e-34 * 299_792_458.0)
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs()
}

/// 物点の NA 0.1 のファイバー（10 mW）→ ND（OD 1）→ 理想 BS（0.5）→ f 25 mm の理想レンズ → 像面のカメラ。
/// 物体側の開口 NA 0.05、レンズの前後 50 mm で等倍の結像（点に集まる）
fn hand_system() -> Value {
    json!({
        "wavelengths": [{"um": 0.6328}],
        "aperture": {"type": "na", "value": 0.05},
        "fields": {"type": "object_height", "points": [[0, 0]]},
        "object_distance": 35,
        "coatings": {"ND1": {"type": "nd", "od": 1}},
        "sources": [{"id": "fib", "power_w": 0.01, "emission": {"fiber": {"na": 0.1}}}],
        "blocks": [
            {"type": "stop", "semi": 10},
            {"type": "air", "t": 5},
            {"type": "surfaces", "id": "ND", "surfaces": [{"coating": "ND1", "t": 5}]},
            {"type": "splitter", "id": "BS", "form": "ideal", "ratio": 0.5},
            {"type": "air", "t": 5},
            {"type": "surfaces", "id": "L", "surfaces": [{"action": {"paraxial": {"f": 25}}}]},
            {"type": "air", "t": 50},
            {"type": "camera", "id": "cam",
             "sensor": {"pixel_um": 5, "pixels": [101, 101], "qe": 0.5, "full_well": 10000},
             "exposure_s": 1e-12}
        ]
    })
}

#[test]
fn hand_traceable_chain() {
    let (ok, v, err) = budget("hand", &hand_system(), &[]);
    assert!(ok, "{err}");
    let b = &v["beams"][0];
    // ガウスの遠視野（1/e² の半角の sin 0.1）の NA 0.05 の円錐に入る割合 1 − exp(−2 (0.05/0.1)²)
    let coupled = 1.0 - (-0.5f64).exp();
    assert!(close(b["coupled"].as_f64().unwrap(), coupled, 1e-12), "{b}");
    let rows = b["rows"].as_array().unwrap();
    let at: Vec<&str> = rows.iter().map(|r| r["at"].as_str().unwrap()).collect();
    assert_eq!(at, ["source", "aperture", "ND", "BS", "L", "image"]);
    let p0 = 0.01 * coupled;
    for (i, want) in [(1, p0), (2, p0 * 0.1), (3, p0 * 0.05), (5, p0 * 0.05)] {
        let p = rows[i]["power_w"].as_f64().unwrap();
        assert!(close(p, want, 1e-12), "{}: {p} {want}", at[i]);
    }
    // ND で減った分は膜（けられではない）。偏光なしの x・y は同じで、和は斜めの光線の z の成分（NA 0.05 で
    // sin² の平均ほど）だけ全体より小さい
    assert!(close(
        rows[2]["attenuated_w"].as_f64().unwrap(),
        p0 * 0.9,
        1e-12
    ));
    assert_eq!(rows[2]["vignetted_w"].as_f64().unwrap(), 0.0);
    let (px, py) = (
        rows[2]["power_x_w"].as_f64().unwrap(),
        rows[2]["power_y_w"].as_f64().unwrap(),
    );
    assert!(close(px, py, 1e-12), "{px} {py}");
    let xy = (px + py) / (p0 * 0.1);
    assert!(xy < 1.0 && xy > 1.0 - 0.05f64.powi(2), "{xy}");
    // 像は点で、101 画素の中央の 1 画素に全部落ちる。電子数 = P × QE × λ / (h c)
    let d = &b["detector"];
    assert_eq!(d["id"], "cam");
    let p_img = p0 * 0.05;
    assert!(
        close(d["on_sensor_w"].as_f64().unwrap(), p_img, 1e-12),
        "{d}"
    );
    let rate = p_img * 0.5 * photons_per_joule(0.6328);
    let peak = d["peak_pixel_e_per_s"].as_f64().unwrap();
    assert!(close(peak, rate, 1e-9), "{peak} {rate}");
    assert!(close(
        d["saturation_s"].as_f64().unwrap(),
        10000.0 / rate,
        1e-9
    ));
    // 露光時間はカメラの exposure_s、--exposure で変えられる
    assert!(close(
        d["peak_pixel_e"].as_f64().unwrap(),
        rate * 1e-12,
        1e-9
    ));
    assert_eq!(d["saturated"], false);
    let (ok, v, err) = budget("hand", &hand_system(), &["--exposure", "1e-6"]);
    assert!(ok, "{err}");
    assert_eq!(v["beams"][0]["detector"]["saturated"], true);
    // 飽和と、開口の外にある光源の光は注意に
    let notes = v["notes"].to_string();
    let times = rate * 1e-6 / 10000.0;
    assert!(
        notes.contains(&format!(
            "brightest pixel saturates; it would collect {} e⁻, {times:.1} times its full well",
            lensbench_core::text::fmt_sig(rate * 1e-6, 4)
        )) && notes.contains("60.7 % of its power is outside the aperture"),
        "{notes}"
    );
    assert_eq!(v["beams"][0]["detector"]["exposure_from"], "time");
    // 露光の目標: 最も明るい画素の 1 露光の電子数から要る露光時間。飽和を超える目標は注意
    let mut s = hand_system();
    let cam = s["blocks"].as_array_mut().unwrap().last_mut().unwrap();
    cam.as_object_mut().unwrap().remove("exposure_s");
    cam["exposure_target_e"] = json!(12000.0);
    let (ok, v, err) = budget("hand", &s, &[]);
    assert!(ok, "{err}");
    let d = &v["beams"][0]["detector"];
    assert_eq!(d["exposure_from"], "target");
    assert!(
        close(d["exposure_s"].as_f64().unwrap(), 12000.0 / rate, 1e-9),
        "{d}"
    );
    assert!(
        close(d["peak_pixel_e"].as_f64().unwrap(), 12000.0, 1e-12),
        "{d}"
    );
    assert_eq!(d["saturated"], true);
    let notes = v["notes"].as_array().unwrap();
    assert!(
        notes
            .iter()
            .any(|n| n.as_str().unwrap().contains("above the full well")),
        "{notes:?}"
    );
}

#[test]
fn collimated_source_and_mismatch() {
    // 無限遠の物体（入射瞳の径 10 mm）に径 20 mm の平らな平行光: 開口に入る割合 (10/20)²
    let v = json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 10},
        "sources": [{"id": "c", "power_w": 2, "emission": {"collimated": {"diameter_mm": 20, "profile": "flat"}}}],
        "blocks": [
            {"type": "stop", "semi": 5},
            {"type": "air", "t": 5},
            {"type": "surfaces", "id": "L", "surfaces": [{"action": {"paraxial": {"f": 50}}}]},
            {"type": "air", "t": 50}
        ]
    });
    let (ok, r, err) = budget("coll", &v, &[]);
    assert!(ok, "{err}");
    let b = &r["beams"][0];
    assert!(close(b["coupled"].as_f64().unwrap(), 0.25, 1e-12), "{b}");
    let last = b["rows"].as_array().unwrap().last().unwrap();
    assert!(
        close(last["power_w"].as_f64().unwrap(), 0.5, 1e-12),
        "{last}"
    );
    // 検出器の無い系は detector を出さない
    assert!(b.get("detector").is_none());
    // 点光源は有限の物体だけ
    let mut pt = v.clone();
    pt["sources"][0]["emission"] = json!({"point": "lambertian"});
    let (ok, _, err) = budget("pt", &pt, &[]);
    assert!(!ok && err.contains("finite object distance"), "{err}");
    // 光源の無いプロジェクト
    let mut none = v.clone();
    none.as_object_mut().unwrap().remove("sources");
    let (ok, _, err) = budget("none", &none, &[]);
    assert!(!ok && err.contains("no sources"), "{err}");
}

#[test]
fn two_beams_on_a_port_detector() {
    // Twyman-Green（P16）の D の口の先にカメラ。参照の腕は分岐 0.5 の往復で 0.25（キューブの面は AR で 1）
    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/projects/P16_twyman_green.json"
    ))
    .unwrap();
    let mut v: Value = serde_json::from_str(&src).unwrap();
    v["blocks"][2]["ports"]["d"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "type": "camera", "id": "cam",
            "sensor": {"pixel_um": 5, "pixels": [101, 101], "qe": 0.5}
        }));
    v["sources"] = json!([{"id": "laser", "power_w": 0.001}]);
    v["beams"] = json!([
        {"name": "test", "path": "TR", "role": "sample"},
        {"name": "refb", "path": "RT", "role": "reference"}
    ]);
    v.as_object_mut().unwrap().remove("path");
    let (ok, r, err) = budget("tg", &v, &[]);
    assert!(ok, "{err}");
    let beams = r["beams"].as_array().unwrap();
    let refb = beams.iter().find(|b| b["name"] == "refb").unwrap();
    let rows = refb["rows"].as_array().unwrap();
    let at: Vec<&str> = rows.iter().map(|r| r["at"].as_str().unwrap()).collect();
    assert_eq!(at, ["source", "aperture", "BS", "M_REF", "BS", "image"]);
    let p = rows.last().unwrap()["power_w"].as_f64().unwrap();
    assert!(close(p, 0.00025, 1e-3), "{p}");
    // 被検の腕は玉（膜なし）を往復: 復路の玉の行は back
    let test = beams.iter().find(|b| b["name"] == "test").unwrap();
    assert!(test["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["at"] == "TEST" && r["back"] == true));
    // 同じ検出器の 2 本: 干渉の山の上限は (√a + √b)²
    let d = &r["detectors"][0];
    assert_eq!(d["id"], "cam");
    assert_eq!(d["beams"], json!(["test", "refb"]));
    let a = test["detector"]["peak_pixel_e_per_s"].as_f64().unwrap();
    let b = refb["detector"]["peak_pixel_e_per_s"].as_f64().unwrap();
    let coh = d["peak_pixel_e_per_s_interference"].as_f64().unwrap();
    assert!(close(coh, (a.sqrt() + b.sqrt()).powi(2), 1e-12), "{d}");
    assert!(close(
        d["peak_pixel_e_per_s_sum"].as_f64().unwrap(),
        a + b,
        1e-12
    ));
}

/// 手で追える系から ids のブロックとカメラを外したプロジェクトのファイル（name.json）
fn nsc_file(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("lensbench-power-{}", std::process::id()));
    dir.join(format!("{name}.json"))
        .to_str()
        .unwrap()
        .to_string()
}

/// 手で追える系から ids のブロックとカメラを外して nsc を回す
fn nsc_without(name: &str, ids: &[&str]) -> (bool, Value, String) {
    nsc_of(name, hand_system(), ids)
}

/// プロジェクト v から ids のブロックとカメラを外して nsc を回す
fn nsc_of(name: &str, mut v: Value, ids: &[&str]) -> (bool, Value, String) {
    let blocks = v["blocks"].as_array_mut().unwrap();
    blocks.retain(|b| !ids.iter().any(|i| b["id"] == *i) && b["type"] != "camera");
    let f = nsc_file(name);
    std::fs::create_dir_all(std::path::Path::new(&f).parent().unwrap()).unwrap();
    std::fs::write(&f, v.to_string()).unwrap();
    run(&["nsc", &f, "--glass-dir", "tests/glass", "--json"])
}

#[test]
fn nsc_counts_coatings_between_air() {
    // 空気と空気の間の膜（ND）と理想の BS の分ける面は、厚さ 0 の板として非順次の場面に入り、膜の R・T で分かれる。
    // 前は場面の物にならず、黙って全部通した（検出が power-budget の 10・2・20 倍）。BS の通る経路の検出器のパワーは
    // power-budget の像面の値と同じ（膜の無い系は開口に入る分）。BS の反射の経路の像面も同じだけ受ける
    let p0 = 0.01 * (1.0 - (-0.5f64).exp());
    for (name, out, k, n) in [
        ("nsc-air", &["L", "ND", "BS"][..], 1.0, 1),
        ("nsc-nd", &["L", "BS"][..], 0.1, 1),
        ("nsc-bs", &["L", "ND"][..], 0.5, 2),
        ("nsc-ndbs", &["L"][..], 0.05, 2),
    ] {
        let (ok, r, err) = nsc_without(name, out);
        assert!(ok, "{name}: {err}");
        assert_eq!(r["warnings"], json!([]), "{name}");
        let dets = r["detectors"].as_array().unwrap();
        assert_eq!(dets.len(), n, "{name}");
        for d in dets {
            let p = d["power_w"].as_f64().unwrap();
            assert!(close(p, p0 * k, 1e-9), "{name}: {p} {}", p0 * k);
        }
        // 収支は閉じる（ND の反射は外へ出る）
        let b = &r["budget"];
        let sum: f64 = [
            "detected_w",
            "absorbed_w",
            "escaped_w",
            "discarded_w",
            "truncated_w",
        ]
        .iter()
        .map(|x| b[x].as_f64().unwrap())
        .sum();
        assert!(close(sum, p0, 1e-9), "{name}: {b}");
        let (ok, v, err) = run(&[
            "power-budget",
            &nsc_file(name),
            "--glass-dir",
            "tests/glass",
            "--json",
        ]);
        assert!(ok, "{name}: {err}");
        let rows = v["beams"][0]["rows"].as_array().unwrap();
        let img = rows.iter().find(|x| x["at"] == "image").unwrap();
        let pb = img["power_w"].as_f64().unwrap();
        let det = dets[0]["power_w"].as_f64().unwrap();
        assert!(close(det, pb, 1e-9), "{name}: nsc {det}, power-budget {pb}");
    }
    // 開口を書いた ND の面（場面では絞り）は、開口の中で膜が効く
    let mut v = hand_system();
    v["blocks"][2]["surfaces"][0]["aperture"] = json!({"type": "circular", "max": 5});
    let (ok, r, err) = nsc_of("nsc-nd-ap", v, &["L", "BS"]);
    assert!(ok, "{err}");
    let p = r["detectors"][0]["power_w"].as_f64().unwrap();
    assert!(close(p, p0 * 0.1, 1e-9), "{p}");
}

#[test]
fn nsc_takes_the_source_power() {
    // 理想レンズ（非順次で扱えない）と ND・理想の BS を外した手で追える系: 非順次の光源のパワーは、光源のうち
    // 開口に入る分
    let (ok, r, err) = nsc_without("nsc", &["L", "ND", "BS"]);
    assert!(ok, "{err}");
    let p = &nsc_file("nsc");
    let coupled = 1.0 - (-0.5f64).exp();
    assert!(
        close(
            r["budget"]["source_w"].as_f64().unwrap(),
            0.01 * coupled,
            1e-12
        ),
        "{r}"
    );
    assert_eq!(r["light_source"]["id"], "fib");
    // 与えたパワーが勝つ
    let (ok, r, err) = run(&[
        "nsc",
        p,
        "--glass-dir",
        "tests/glass",
        "--power",
        "2",
        "--json",
    ]);
    assert!(ok, "{err}");
    assert!(close(r["budget"]["source_w"].as_f64().unwrap(), 2.0, 1e-12));
    assert!(r["light_source"].is_null());
}

#[test]
fn vignetting_factors_do_not_change_the_budget() {
    // ケラレ係数は追跡の瞳を縮める約束で、光源のパワー・開口に入る割合・像面の分布は変えない（瞳の光線も、縁の
    // 4 本も、像面の点も、ケラレ係数なしで打つ）。像を少しぼかし、明るい画素が光線の位置に効くようにする
    let mut v = hand_system();
    v["blocks"][6]["t"] = json!(47);
    v["blocks"][7]["sensor"]["pixels"] = json!([1001, 1001]);
    let (ok, base, err) = budget("vig0", &v, &[]);
    assert!(ok, "{err}");
    for f in [json!([0.5, 0.5, 0, 0, 0]), json!([0, 0, 0, 0.5, 0])] {
        let mut w = v.clone();
        w["fields"]["vignetting"] = json!([f]);
        let (ok, r, err) = budget("vig1", &w, &[]);
        assert!(ok, "{err}");
        let (a, b) = (&base["beams"][0], &r["beams"][0]);
        assert_eq!(a["coupled"], b["coupled"], "{f}");
        for k in ["on_sensor_w", "peak_w_mm2", "peak_pixel_e_per_s"] {
            assert_eq!(a["detector"][k], b["detector"][k], "{f} {k}");
        }
    }
}

#[test]
fn a_source_linked_from_a_fiber_coupled_beam() {
    // 光束 a は手で追える系をそのまま通り、等倍の完全な結像で像面のファイバー（同じ NA）に入る。系の絞り（NA 0.05）が
    // ガウスのモードを切るので、重なりは (1 − exp(−2 (0.05/0.1)²))²、それに膜（ND 0.1 × BS 0.5）。光束 b の光源は
    // その結合 × 接続の損失 3 dB を出す
    let mut v = hand_system();
    v["blocks"].as_array_mut().unwrap().pop();
    v["sources"] = json!([
        {"id": "fib", "power_w": 0.01, "emission": {"fiber": {"na": 0.1}}},
        {"id": "fib2", "from_beam": {"beam": "a", "loss_db": 3}, "emission": {"fiber": {"na": 0.1}}}
    ]);
    v["beams"] = json!([{"name": "a", "source": "fib"}, {"name": "b", "source": "fib2"}]);
    let (ok, r, err) = budget("link", &v, &[]);
    assert!(ok, "{err}");
    let b = &r["beams"][1];
    let link = &b["from_beam"];
    assert_eq!(link["beam"], "a");
    let eta = link["wavelengths"][0]["eta"].as_f64().unwrap();
    let clip = (1.0 - (-0.5f64).exp()).powi(2);
    assert!(close(eta, 0.05 * clip, 3e-3), "{link}");
    let want = 0.01 * eta * 10f64.powf(-0.3);
    assert!(
        close(b["source_power_w"].as_f64().unwrap(), want, 1e-12),
        "{b}"
    );
    let coupled = 1.0 - (-0.5f64).exp();
    assert!(close(b["coupled"].as_f64().unwrap(), coupled, 1e-12));
    // ファイバーを置く点はつなぎの視野で決まり、解析で選ぶ視野によらない（視野 2 は光束 a の軸外の物点）
    v["fields"]["points"] = json!([[0, 0], [0, 0.5]]);
    let (ok, f1, err) = budget("link-f1", &v, &["--field", "1"]);
    assert!(ok, "{err}");
    let (ok, f2, err) = budget("link-f2", &v, &["--field", "2"]);
    assert!(ok, "{err}");
    assert_eq!(
        f1["beams"][1]["source_power_w"],
        f2["beams"][1]["source_power_w"]
    );
    assert_eq!(f2["beams"][1]["from_beam"]["field"], 1);
    // つなぎの視野 2: 軸外の物点のファイバーから、その像の点のファイバーへ（等倍の完全な結像で結合は同じ程度）
    v["sources"][1]["from_beam"]["field"] = json!(2);
    let (ok, g, err) = budget("link-g", &v, &[]);
    assert!(ok, "{err}");
    let link = &g["beams"][1]["from_beam"];
    assert_eq!(link["field"], 2);
    assert!(link["fiber_at"][1].as_f64().unwrap() < -0.4, "{link}");
    v["sources"][1]["from_beam"]["field"] = json!(3);
    let (ok, _, err) = budget("link-f3", &v, &[]);
    assert!(!ok && err.contains("from_beam field 3"), "{err}");
    v["sources"][1]["from_beam"]["field"] = json!(1);
    // 輪になるつなぎは読むときに断る
    v["sources"][0] =
        json!({"id": "fib", "from_beam": {"beam": "b"}, "emission": {"fiber": {"na": 0.1}}});
    let (ok, _, err) = budget("loop", &v, &[]);
    assert!(!ok);
    assert!(err.contains("loop"), "{err}");
}

/// カタログのカメラ（検出器の `sensor` の `catalog`）と光源（`sources` の `catalog`）を引いた結果は、品の値を
/// 手で書いたプロジェクトと同じ。品の最大を超えるパワーは注意。参照と値の両方を書くと誤り
#[test]
fn camera_and_source_from_the_catalog() {
    let cat = ["--lens-catalog", "examples/lenses/LBD"];
    let with = |sensor: Value, source: Value| {
        let mut s = hand_system();
        s["wavelengths"] = json!([{"um": 0.825}, {"um": 0.84}, {"um": 0.855}]);
        s["sources"] = json!([source]);
        let cam = s["blocks"].as_array_mut().unwrap().last_mut().unwrap();
        cam["sensor"] = sensor;
        s
    };
    let by_ref = with(
        json!({"catalog": {"vendor": "LB", "part": "CAM-5M-GE"}, "mode": "8bit"}),
        json!({"id": "fib", "catalog": {"vendor": "LB", "part": "SLD-840"}, "power_w": 0.03}),
    );
    let devices: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/lenses/LBD/devices.json"
        ))
        .unwrap(),
    )
    .unwrap();
    let sn = &devices["sensors"]["LB-S5M"];
    let light = &devices["items"]["SLD-840"]["light"];
    let by_value = with(
        json!({"pixel_um": sn["pixel_um"], "pixels": sn["pixels"], "qe": sn["qe"],
               "full_well": 10200, "read_noise": 2.4, "bits": 8}),
        json!({"id": "fib", "power_w": 0.03, "spectrum": light["spectrum"], "emission": light["emission"]}),
    );
    let (ok, a, err) = budget("cat_ref", &by_ref, &cat);
    assert!(ok, "{err}");
    let (ok, b, err) = budget("cat_value", &by_value, &cat);
    assert!(ok, "{err}");
    assert_eq!(a["beams"], b["beams"]);
    let notes: Vec<&str> = a["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    assert!(
        notes
            .iter()
            .any(|n| n.contains("more than the item's maximum")),
        "{notes:?}"
    );
    // カタログを渡さなければ引けない。光源もカメラも読まない解析（スポット図）はカタログなしで回る
    let (ok, _, err) = budget("cat_ref", &by_ref, &[]);
    assert!(!ok && err.contains("CAM-5M-GE"), "{err}");
    let f = std::env::temp_dir()
        .join(format!("lensbench-power-{}", std::process::id()))
        .join("cat_ref.json");
    let (ok, _, err) = run(&[
        "spot",
        f.to_str().unwrap(),
        "--glass-dir",
        "tests/glass",
        "--json",
    ]);
    assert!(ok, "{err}");
    // catalog が null の光源は参照でない（スキーマと読み込みと同じ）
    let mut null = by_value.clone();
    null["sources"][0]["catalog"] = Value::Null;
    let (ok, c, err) = budget("cat_null", &null, &cat);
    assert!(ok, "{err}");
    assert_eq!(c["beams"], b["beams"]);
    // 部品表: カタログのカメラを引いた検出器はカメラの品、カタログの光源は光源の品（名前はカタログから引けた品の title）。
    // その場で書いた光源は載らない
    let bom = |name: &str| {
        let f = std::env::temp_dir()
            .join(format!("lensbench-power-{}", std::process::id()))
            .join(format!("{name}.json"));
        let (ok, v, err) = run(&[
            "bom",
            f.to_str().unwrap(),
            "--glass-dir",
            "tests/glass",
            "--json",
            cat[0],
            cat[1],
        ]);
        assert!(ok, "{err}");
        v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["kind"] != "lens")
            .map(|r| {
                format!(
                    "{} {} {} {} {}",
                    r["kind"].as_str().unwrap(),
                    r["origin"].as_str().unwrap(),
                    r["vendor"].as_str().unwrap(),
                    r["part"].as_str().unwrap(),
                    r["title"].as_str().unwrap()
                )
            })
            .collect::<Vec<_>>()
    };
    let rows = bom("cat_ref");
    assert!(
        rows.iter()
            .any(|r| r == "camera catalog LB CAM-5M-GE 5 MP モノクロ GigE"),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|r| r == "source catalog LB SLD-840 SLD 840 nm 20 mW"),
        "{rows:?}"
    );
    let rows = bom("cat_value");
    assert!(
        rows.iter().any(|r| r.starts_with("detector custom")),
        "{rows:?}"
    );
    assert!(!rows.iter().any(|r| r.starts_with("source")), "{rows:?}");
    // 参照とスペクトルの両方は誤り
    let mut both = by_ref.clone();
    both["sources"][0]["spectrum"] = light["spectrum"].clone();
    let (ok, _, err) = budget("cat_both", &both, &cat);
    assert!(!ok && err.contains("comes from the catalog item"), "{err}");
}

/// QE の無いカメラ（センサの qe を省いた。QE の資料の無いカタログの品）は QE = 1 で数え、注意を必ず出す。公称の波長だけの
/// 光源は、その波長が系の波長にあればその 1 本で数えて注意、無ければ誤り
#[test]
fn camera_without_qe_and_nominal_source() {
    let mut v = hand_system();
    let cam = v["blocks"].as_array_mut().unwrap().last_mut().unwrap();
    cam["sensor"].as_object_mut().unwrap().remove("qe");
    let (ok, a, err) = budget("no_qe", &v, &[]);
    assert!(ok, "{err}");
    let mut one = v.clone();
    one["blocks"][7]["sensor"]["qe"] = json!(1.0);
    let (ok, b, err) = budget("qe_one", &one, &[]);
    assert!(ok, "{err}");
    let peak = |x: &Value| {
        x["beams"][0]["detector"]["peak_pixel_e_per_s"]
            .as_f64()
            .unwrap()
    };
    assert_eq!(peak(&a), peak(&b));
    let has = |x: &Value, t: &str| {
        x["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains(t))
    };
    assert!(
        has(
            &a,
            "detector cam: the sensor has no QE: computed with QE = 1"
        ),
        "{a}"
    );
    assert!(!has(&b, "has no QE"), "{b}");
    // カタログの品も同じ（カラーの品は色を選ばなければ色の格子のまま、QE はどの色も 1）
    let cat = ["--lens-catalog", "examples/lenses/LBD"];
    let mut c = v.clone();
    c["blocks"][7]["sensor"] = json!({"catalog": {"vendor": "LB", "part": "CAM-2C-NOQE"}});
    let (ok, r, err) = budget("no_qe_cat", &c, &cat);
    assert!(ok, "{err}");
    assert!(has(&r, "the sensor has no QE"), "{r}");
    // 公称の波長だけの光源（系の波長 0.6328 µm と違う 0.785 µm）は誤り、波長を合わせると 1 本で数えて注意
    let mut n = one.clone();
    n["sources"][0]["catalog"] = json!({"vendor": "LB", "part": "LD-785-NOM"});
    n["sources"][0].as_object_mut().unwrap().remove("emission");
    let (ok, _, err) = budget("nominal_off", &n, &cat);
    assert!(
        !ok && err.contains("add it to the system wavelengths"),
        "{err}"
    );
    n["wavelengths"] = json!([{"um": 0.6}, {"um": 0.785}]);
    let (ok, r, err) = budget("nominal", &n, &cat);
    assert!(ok, "{err}");
    assert!(has(&r, "only the nominal wavelength 0.785 µm"), "{r}");
    // 光束をつなぐ光源の元が公称の波長だけでも、つないだ先の光束だけを数えるときに注意（つなぐと表になる）
    let mut l = hand_system();
    l["blocks"].as_array_mut().unwrap().pop();
    l["sources"] = json!([
        {"id": "fib", "power_w": 0.01, "spectrum": {"nominal": {"center_um": 0.6328, "kind": "laser"}},
         "emission": {"fiber": {"na": 0.1}}},
        {"id": "fib2", "from_beam": {"beam": "a"}, "emission": {"fiber": {"na": 0.1}}}
    ]);
    l["beams"] =
        json!([{"name": "a", "source": "fib", "analyze": false}, {"name": "b", "source": "fib2"}]);
    let (ok, r, err) = budget("nominal_link", &l, &[]);
    assert!(ok, "{err}");
    assert_eq!(r["beams"].as_array().unwrap().len(), 1);
    assert!(
        has(
            &r,
            "source fib: the source spectrum is only the nominal wavelength 0.6328 µm"
        ),
        "{r}"
    );
}

/// カラーの偏光センサ（RGGB の色の升 2 画素 × 偏光子 [90, 45, 135, 0]、消光比 100）では、検出器の結果に組ごとの行
/// `cells`。x の直線偏光の入射では向き 0 の組が 90 の組の約 100 倍、45 は中間。色の比は QE の比。偏光なしの入射は
/// 組の電子の数を画素の数で平均すると全体の値
#[test]
fn color_polarizer_sensor_cells() {
    let mut v = hand_system();
    let flat = |q: f64| json!([[0.5, q], [0.7, q]]);
    let cam = v["blocks"].as_array_mut().unwrap().last_mut().unwrap();
    cam["sensor"] = json!({
        "pixel_um": 5, "pixels": [100, 100], "full_well": 10000,
        "qe": {"r": flat(0.2), "g": flat(0.4), "b": flat(0.1)},
        "filter": {"bayer": "RGGB", "bayer_cell": 2,
                   "polarizer": {"layout": [90, 45, 135, 0], "extinction": 100}}
    });
    let cells_of = |v: &Value| -> (Value, Vec<Value>) {
        let (ok, out, err) = budget("cells", v, &[]);
        assert!(ok, "{err}");
        let d = out["beams"][0]["detector"].clone();
        (d.clone(), d["cells"].as_array().unwrap().clone())
    };
    let peak = |cells: &[Value], name: &str| -> f64 {
        let c = cells.iter().find(|c| c["cell"] == name).unwrap();
        c["peak_pixel_e_per_s"].as_f64().unwrap()
    };
    v["input_pol"] = json!({"unpolarized": false, "jx": 1, "jy": 0});
    let (_, cells) = cells_of(&v);
    assert_eq!(cells.len(), 12);
    let g0 = cells.iter().find(|c| c["cell"] == "g0").unwrap();
    assert_eq!(
        (g0["channel"].as_str(), g0["angle_deg"].as_f64()),
        (Some("g"), Some(0.0))
    );
    assert_eq!(g0["pixels_per_period"], 2);
    // 向き 0 は x の偏光をほぼ通し、90 は 1/100。NA 0.05 の斜めの光線の偏光の回りは 1e-3 ほど
    let r = peak(&cells, "r0") / peak(&cells, "r90");
    assert!((r - 100.0).abs() < 1.0, "{r}");
    let half = peak(&cells, "r45") / peak(&cells, "r0");
    assert!((half - 0.505).abs() < 2e-3, "{half}");
    // 色の比は QE の比（同じ向き）
    assert!(close(peak(&cells, "g0") / peak(&cells, "r0"), 2.0, 1e-12));
    assert!(close(
        peak(&cells, "b135") / peak(&cells, "r135"),
        0.5,
        1e-12
    ));
    // 露光の時間 1e-12 s の電子の数と飽和までの時間も組ごと
    let e = g0["peak_pixel_e"].as_f64().unwrap();
    assert!(close(
        e,
        g0["peak_pixel_e_per_s"].as_f64().unwrap() * 1e-12,
        1e-12
    ));
    assert!(g0["saturation_s"].as_f64().unwrap() > 0.0);
    // 偏光なし: 0 と 90 はほぼ同じ（最も明るい箱は中心からずれ、斜めの光線の x・y の成分が少し違う分 1e-4 ほど）。組の電子の数の毎秒を画素の数で平均すると全体（QE は組の平均）とほぼ同じ
    v.as_object_mut().unwrap().remove("input_pol");
    let (d, cells) = cells_of(&v);
    let (a, b) = (peak(&cells, "g0"), peak(&cells, "g90"));
    assert!(close(a, b, 1e-4), "{a} {b}");
    let mean: f64 = cells
        .iter()
        .map(|c| c["electrons_per_s"].as_f64().unwrap() * c["pixels_per_period"].as_f64().unwrap())
        .sum::<f64>()
        / 16.0;
    let all = d["electrons_per_s"].as_f64().unwrap();
    assert!(close(mean, all, 2e-3), "{mean} {all}");
    // 色の格子の無いセンサには cells が無い
    let (ok, out, _) = budget("mono", &hand_system(), &[]);
    assert!(ok && out["beams"][0]["detector"].get("cells").is_none());
}

/// 点光源 1 W（sin で一様か、NA na のファイバー）→ NA 0.05 の円錐 → 100 mm 先の、pixels 画素（10 µm）のカメラ
fn cone_on_a_camera(pixels: [u32; 2], na: Option<f64>) -> Value {
    let mut v = json!({
        "wavelengths": [{"um": 0.5}],
        "aperture": {"type": "na", "value": 0.05},
        "fields": {"type": "object_height", "points": [[0, 0]]},
        "object_distance": 10,
        "sources": [{"id": "s", "power_w": 1}],
        "blocks": [
            {"type": "stop", "semi": 100},
            {"type": "air", "t": 90},
            {"type": "camera", "id": "cam", "exposure_target_e": 5000,
             "sensor": {"pixel_um": 10, "pixels": pixels, "qe": 0.5, "full_well": 10000}}
        ]
    });
    if let Some(na) = na {
        v["sources"][0]["emission"] = json!({"fiber": {"na": na}});
    }
    v
}

/// 検出器の値を、設定 runs ごとに、面積の平均 mean と最大 peak [W/mm²]・入るパワー on [W] の解析の値と比べる（電子数と時間も）
fn check_sensor(name: &str, v: &Value, [on, mean, peak]: [f64; 3], rel: f64, runs: &[&[&str]]) {
    for extra in runs {
        let (ok, r, err) = budget(name, v, extra);
        assert!(ok, "{err}");
        let d = &r["beams"][0]["detector"];
        let get = |k: &str| d[k].as_f64().unwrap_or(f64::NAN);
        let rate = peak * 1e-4 * 0.5 * photons_per_joule(0.5);
        for (k, want) in [
            ("on_sensor_w", on),
            ("mean_w_mm2", mean),
            ("peak_w_mm2", peak),
            ("peak_pixel_w", peak * 1e-4),
            ("electrons_per_s", on * 0.5 * photons_per_joule(0.5)),
            ("peak_pixel_e_per_s", rate),
            ("saturation_s", 10000.0 / rate),
            ("exposure_s", 5000.0 / rate),
        ] {
            assert!(
                close(get(k), want, rel),
                "{name} {extra:?} {k}: {} {want}",
                get(k)
            );
        }
    }
}

#[test]
fn sensor_irradiance_of_known_light() {
    // 像面での円の半径（円錐の縁 sin 0.05、100 mm 先）
    let edge = 100.0 * 0.05f64.asin().tan();
    let e = 1.0 / (std::f64::consts::PI * edge * edge);
    // sin で一様な光は、像面（r = z tan θ）でも 0.3 % 以内で一様。一様な光の値は箱と光線の数によらない
    let runs: [&[&str]; 3] = [&[], &["--bins", "8"], &["--grid", "64"]];
    // センサが光より大きい（20 mm 角）・小さい（4 mm・1 mm・光線の間隔より小さい 0.6 × 0.3 mm）
    let big = 20.0 * 20.0;
    check_sensor(
        "flat2000",
        &cone_on_a_camera([2000, 2000], None),
        [1.0, 1.0 / big, e],
        5e-3,
        &runs,
    );
    for px in [[400, 400], [100, 100], [60, 30]] {
        let area = f64::from(px[0]) * f64::from(px[1]) * 1e-4;
        check_sensor(
            &format!("flat{}", px[0]),
            &cone_on_a_camera(px, None),
            [e * area, e, e],
            5e-3,
            &runs,
        );
    }
    // 分布のある光の最大は箱の中の平均なので、箱は粗くしない
    let runs: [&[&str]; 2] = [&[], &["--grid", "64", "--bins", "64"]];
    // ファイバー（sin θ のガウス、1/e² の半角 0.03）。中心の照度は 2 P / (π (z·0.03)²)、開口 0.05 の外の
    // exp(−2 (5/3)²) = 0.4 % は入らない
    let w = 100.0 * 0.03;
    let coupled = 1.0 - (-2.0f64 * (0.05f64 / 0.03).powi(2)).exp();
    let peak = 2.0 / (std::f64::consts::PI * w * w);
    // 一辺 a のセンサに入る分（1 次元の積分を中点の和で）
    let on = |a: f64| {
        let n = 2000;
        let s: f64 = (0..n)
            .map(|i| {
                let x = a * ((f64::from(i) + 0.5) / f64::from(n) - 0.5);
                (-2.0 * (x / w).powi(2)).exp() * a / f64::from(n)
            })
            .sum();
        peak * s * s
    };
    check_sensor(
        "gauss2000",
        &cone_on_a_camera([2000, 2000], Some(0.03)),
        [coupled, coupled / big, peak],
        1.5e-2,
        &runs,
    );
    for px in [200u32, 50] {
        let a = f64::from(px) * 0.01;
        check_sensor(
            &format!("gauss{px}"),
            &cone_on_a_camera([px, px], Some(0.03)),
            [on(a), on(a) / (a * a), peak],
            1.5e-2,
            &runs,
        );
    }
}

#[test]
fn sensor_irradiance_off_the_light() {
    // 物点を x にずらした物体側テレセントリックの系: 像面の円も同じだけずれる（半径 5 mm のまま）
    let detector = |x: f64| {
        let mut v = cone_on_a_camera([400, 400], None);
        v["telecentric"] = json!(true);
        v["fields"]["points"] = json!([[x, 0]]);
        let (ok, r, err) = budget("off", &v, &[]);
        assert!(ok, "{err}");
        r["beams"][0]["detector"].clone()
    };
    // x = 5 mm: 円の縁がセンサ（±2 mm）の真ん中を通る。入るパワーは重なる面積 × 照度、最大は当たった所の照度
    let edge = 100.0 * 0.05f64.asin().tan();
    let e = 1.0 / (std::f64::consts::PI * edge * edge);
    let n = 4000;
    let overlap: f64 = (0..n)
        .map(|i| {
            let x = -2.0 + 4.0 * (f64::from(i) + 0.5) / f64::from(n);
            let half = (edge * edge - (x - 5.0).powi(2)).max(0.0).sqrt();
            2.0 * half.min(2.0) * 4.0 / f64::from(n)
        })
        .sum();
    let d = detector(5.0);
    let get = |k: &str| d[k].as_f64().unwrap();
    assert!(close(get("on_sensor_w"), e * overlap, 1e-2), "{d}");
    assert!(close(get("mean_w_mm2"), e * overlap / 16.0, 1e-2), "{d}");
    assert!(close(get("peak_w_mm2"), e, 5e-3), "{d}");
    // x = 20 mm: 光はセンサに当たらない
    let d = detector(20.0);
    for k in ["on_sensor_w", "mean_w_mm2", "peak_w_mm2"] {
        assert_eq!(d[k], 0.0, "{d}");
    }
    assert!(d.get("saturation_s").is_none(), "{d}");
}
