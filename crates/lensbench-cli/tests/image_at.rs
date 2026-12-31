//! 途中の面を像面にする解析の設定（`image_at`、CLI の `--image-at`）: 元の像面と同じ所に置けば全部の解析が元と同じ値になり、
//! 途中の面では開口の書き方によらず同じ光束で、像面のカメラを使わない

use lensbench_engine::{analyses, Session};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn call(sv: &Session, m: &str, p: Value) -> Result<Value, String> {
    sv.call(m, &p, None).map_err(|e| e.message)
}

fn load(file: &str) -> Session {
    let sv = Session::default();
    let root = Path::new(ROOT);
    let p = json!({ "file": root.join(file), "glass_dirs": [root.join("tests/glass")] });
    call(&sv, "load", p).unwrap();
    sv
}

/// 解析 cmd に設定 p と image_at を与えた結果
fn analyze(sv: &Session, cmd: &str, p: &Value, at: Value) -> Result<Value, String> {
    let mut p = p.clone();
    p["cmd"] = json!(cmd);
    p["image_at"] = at;
    call(sv, "analyze", p)
}

/// 数を全部比べる（値の大きさは 1 を超えれば相対、それ以下は絶対で 1e-8）
fn near(a: &Value, b: &Value, at: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            assert!((x - y).abs() <= 1e-8 * y.abs().max(1.0), "{at}: {x} と {y}");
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

/// 最後のレンズの面から像面までの距離に平らな像面を置いた系は、元の系と同じ。設定を受ける解析を全部回す
#[test]
fn an_image_put_back_at_the_image_gives_the_same_results_in_every_analysis() {
    let triplet = load("tests/refs/A0/system.zmx");
    // 物体が有限のときだけの解析
    let finite = load("examples/projects/P6_states_focus_group.json");
    let mut names = Vec::new();
    for a in analyses().iter().filter(|a| a.at_image()) {
        let cmd = a.meta().name;
        names.push(cmd);
        let mut p = json!({});
        if a.params().iter().any(|p| p.name == "freqs") {
            p["freqs"] = json!([20.0]);
        }
        if ["huygens-mtf", "surface-mtf", "color-psf", "bokeh"].contains(&cmd) {
            p["field"] = json!(2); // 全視野では時間がかかる
        }
        // どちらの系も、像面は面 7 の後 45.6 mm
        let at = json!({ "surface": 7, "offset": 45.62105038567799 });
        let sv = if cmd == "fiber-coupling" {
            &finite
        } else {
            &triplet
        };
        let want = analyze(sv, cmd, &p, Value::Null).unwrap_or_else(|e| panic!("{cmd}: {e}"));
        let got = analyze(sv, cmd, &p, at).unwrap_or_else(|e| panic!("{cmd}: {e}"));
        near(&got, &want, cmd);
    }
    for n in ["spot", "wavefront", "mtf", "psf", "image-sim", "irradiance"] {
        assert!(names.contains(&n), "{n}");
    }
}

/// A0 の .zmx の行 from を to に替えた系
fn edited(name: &str, edits: &[(&str, &str)]) -> Session {
    let raw = std::fs::read(Path::new(ROOT).join("tests/refs/A0/system.zmx")).unwrap();
    let raw: Vec<u16> = (raw.as_chunks::<2>().0.iter().skip(1))
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    let mut text = String::from_utf16(&raw).unwrap();
    for (from, to) in edits {
        assert!(text.contains(from), "{from}");
        text = text.replacen(from, to, 1);
    }
    let dir = std::env::temp_dir().join(format!("lensbench-image-at-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.zmx"));
    std::fs::write(&file, text).unwrap();
    let sv = load(file.to_str().unwrap());
    std::fs::remove_file(&file).unwrap();
    sv
}

/// A0 の焦点距離 [mm]
const EFL: f64 = 52.53408803354997;

/// 同じ光束を入射瞳径で書いても像側の F 値で書いても、途中の面での値は同じ（F 値は元の系の焦点距離で決まる）
#[test]
fn the_beam_does_not_depend_on_how_the_aperture_is_written() {
    let epd = load("tests/refs/A0/system.zmx");
    let fnum = edited("fnum", &[("ENPD 10", &format!("FNUM {} 0", EFL / 10.0))]);
    let p = json!({ "field": 2 });
    for surface in [4, 6, 7] {
        let at = json!({ "surface": surface, "offset": "focus" });
        for cmd in ["spot", "zernike"] {
            let (a, b) = (
                analyze(&fnum, cmd, &p, at.clone()).unwrap(),
                analyze(&epd, cmd, &p, at.clone()).unwrap(),
            );
            near(&a[cmd], &b[cmd], cmd);
        }
    }
}

/// OpticStudio 2026 R1.01 の Zernike Fringe Coefficients の Surface（面の後の近軸の焦点）の RMS (to centroid) [波]、波長 2。
/// 入射瞳径・近軸像高の視野・光線エイミングの系。像側の F 値の系は、OpticStudio が絞りの後の面で光束の太さを変えるので、
/// 入射瞳径の系の値と比べる（docs/os-diff.md）
#[test]
fn the_wavefront_at_a_surface_agrees_with_opticstudio() {
    let y = |a: f64| EFL * a.to_radians().tan();
    let fno = format!("FNUM {} 0", EFL / 10.0);
    let yfln = format!("YFLN 0 {} {} {}", y(14.0), y(20.0), y(10.0));
    let xfln = format!("XFLN 0 0 0 {}", y(10.0));
    let height = [
        ("FTYP 0", "FTYP 2"),
        ("YFLN 0 14 20 10", yfln.as_str()),
        ("XFLN 0 0 0 10", xfln.as_str()),
    ];
    // (視野, 面, RMS)
    let epd = [
        (1, 3, 1.71935347),
        (1, 6, 3.00248472),
        (1, 7, 0.36771109),
        (2, 3, 8.42316846),
        (2, 6, 11.20029247),
        (2, 7, 0.77938741),
    ];
    let aimed = [
        (1, 6, 3.01138014),
        (1, 7, 0.36864021),
        (2, 6, 11.38684473),
        (2, 7, 0.79172556),
    ];
    for (name, edits, want) in [
        ("epd", &[][..], &epd[..]),
        ("fnum-os", &[("ENPD 10", fno.as_str())], &epd),
        ("height", &height, &epd),
        ("aimed", &[("RAIM 0 0", "RAIM 0 2")], &aimed),
    ] {
        let sv = edited(name, edits);
        for &(field, surface, rms) in want {
            let p = json!({ "field": field, "wave": 2 });
            let at = json!({ "surface": surface, "offset": "focus" });
            let r = analyze(&sv, "zernike", &p, at).unwrap();
            let got = r["zernike"][0]["rms_centroid"].as_f64().unwrap();
            assert!(
                (got - rms).abs() < 2e-5,
                "{name}, 視野 {field}, 面 {surface}: {got} と {rms}"
            );
        }
    }
}

/// 像高で視野を決めた系では、視野は同じ主光線の角度に直る。視野の単位の大きさの設定は、mm を度と読み替えずに断る
#[test]
fn sizes_in_field_units_are_refused_when_the_image_sets_the_fields() {
    let y = |a: f64| EFL * a.to_radians().tan();
    let yfln = format!("YFLN 0 {} {} {}", y(14.0), y(20.0), y(10.0));
    let xfln = format!("XFLN 0 0 0 {}", y(10.0));
    let height = edited(
        "sizes",
        &[
            ("FTYP 0", "FTYP 2"),
            ("YFLN 0 14 20 10", yfln.as_str()),
            ("XFLN 0 0 0 10", xfln.as_str()),
        ],
    );
    let angle = load("tests/refs/A0/system.zmx");
    let at = json!({ "surface": 7, "offset": "focus" });
    for (cmd, key, base) in [
        ("rms-map", "width_x", json!({})),
        ("rms-map", "width_y", json!({})),
        ("mtf-map", "width_x", json!({ "freqs": [20.0] })),
        ("full-field-aberration", "half_y", json!({})),
        ("image-sim", "field_height", json!({})),
    ] {
        let mut p = base.clone();
        p[key] = json!(6.0);
        let m = analyze(&height, cmd, &p, at.clone()).unwrap_err();
        assert!(m.contains(key) && m.contains("field units"), "{cmd}: {m}");
        // 角度の視野の系・像面のままなら使える。省いても使える
        analyze(&angle, cmd, &p, at.clone()).unwrap();
        analyze(&height, cmd, &p, Value::Null).unwrap();
        analyze(&height, cmd, &base, at.clone()).unwrap();
    }
    // 視野の値は計算した角度で出る
    let s = json!({ "surface": 6, "offset": "focus" });
    for cmd in ["zernike-field", "full-field-aberration"] {
        let mut got = analyze(&height, cmd, &json!({}), s.clone()).unwrap();
        let said = got.as_object_mut().unwrap().remove("warnings").unwrap();
        assert!(said.to_string().contains("held at the same field angles"));
        let want = analyze(&angle, cmd, &json!({}), s.clone()).unwrap();
        near(&got, &want, cmd);
    }
}

/// アフォーカルにすると角度で出る。読み込んだ系は変わらない
#[test]
fn afocal_gives_angles_and_the_loaded_system_stays() {
    let sv = load("tests/refs/A0/system.zmx");
    let before = call(&sv, "system_data", json!({})).unwrap();
    let p = json!({ "field": 1 });
    let r = analyze(&sv, "spot", &p, json!({ "surface": 1 })).unwrap();
    assert_eq!(r["unit"], "mm");
    assert!(r.get("warnings").is_none(), "{}", r["warnings"]);
    let r = analyze(&sv, "spot", &p, json!({ "surface": 1, "afocal": true })).unwrap();
    assert_eq!(r["unit"], "mrad");
    assert_eq!(before, call(&sv, "system_data", json!({})).unwrap());
}

/// 像面のカメラは、像面の前後にずらしただけなら使い、途中の面では使わない
#[test]
fn the_camera_is_not_used_at_an_intermediate_surface() {
    let p = json!({
        "wavelengths": [{ "um": 0.55 }],
        "aperture": { "type": "na", "value": 0.05 },
        "fields": { "type": "object_height", "points": [[0, 0]] },
        "object_distance": 49,
        "blocks": [
            { "type": "stop", "semi": 5 },
            { "type": "air", "t": 1 },
            { "type": "surfaces", "id": "L", "surfaces": [{ "action": { "paraxial": { "f": 25 } } }] },
            { "type": "air", "t": 50 },
            { "type": "camera", "id": "cam",
              "sensor": { "pixel_um": [3, 4], "pixels": [1000, 800], "qe": 0.5 } }
        ]
    });
    let sv = Session::default();
    call(&sv, "doc_set", json!({ "project": p })).unwrap();
    let image = call(&sv, "system", json!({})).unwrap()["surfaces"]
        .as_u64()
        .unwrap()
        - 1;
    let pixel = |at: Value| analyze(&sv, "spot", &json!({}), at).unwrap()["pixel_um"].clone();
    assert_eq!(pixel(Value::Null), json!([3.0, 4.0]));
    let near_image = json!({ "surface": image, "offset": -0.5 });
    assert_eq!(pixel(near_image), json!([3.0, 4.0]));
    assert_eq!(
        pixel(json!({ "surface": "L:0", "offset": 50 })),
        Value::Null
    );
}

/// 像面で決まらない解析・無い面・知らない鍵は断る
#[test]
fn bad_settings_are_refused() {
    let sv = load("tests/refs/A0/system.zmx");
    let e = |cmd: &str, p: Value, at: Value| analyze(&sv, cmd, &p, at).unwrap_err();
    let at = json!({ "surface": 5 });
    let m = e("cardinal", json!({}), at);
    assert!(m.contains("only for analyses at the image"), "{m}");
    let m = e("spot", json!({}), json!({ "surface": 99 }));
    assert!(m.contains("surface 99"), "{m}");
    e("spot", json!({}), json!({ "surface": 5, "ofset": 1 }));
    e("spot", json!({}), json!({ "surface": 5, "offset": "far" }));
    e("spot", json!({}), json!({ "offset": 1 }));
}

/// CLI の旗は設定の image_at と同じ
#[test]
fn the_flags_give_the_same_settings() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_lensbench"))
            .current_dir(ROOT)
            .args(args)
            .args(["tests/refs/A0/system.zmx", "--glass-dir", "tests/glass"])
            .args(["--json"])
            .env_remove("LENSBENCH_GLASSCAT")
            .output()
            .unwrap()
    };
    let sv = load("tests/refs/A0/system.zmx");
    for (flags, at) in [
        (&["--image-at", "7"][..], json!({ "surface": 7 })),
        (
            &["--image-at", "7", "--image-offset", "-1.5"],
            json!({ "surface": 7, "offset": -1.5 }),
        ),
        (
            &["--image-at", "4", "--image-offset", "focus"],
            json!({ "surface": 4, "offset": "focus" }),
        ),
        (
            &["--image-at", "4", "--image-afocal"],
            json!({ "surface": 4, "afocal": true }),
        ),
    ] {
        let o = run(&[&["spot"][..], flags].concat());
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.success(), "{err}");
        let got: Value = serde_json::from_slice(&o.stdout).unwrap();
        let want = analyze(&sv, "spot", &json!({}), at).unwrap();
        near(&got["spot"], &want["spot"], &flags.join(" "));
    }
    // 効かない解析には旗が無く、位置だけでは使えない
    assert_eq!(run(&["cardinal", "--image-at", "4"]).status.code(), Some(2));
    assert_eq!(run(&["spot", "--image-offset", "4"]).status.code(), Some(2));
}

/// スポットの結果のエアリー半径は、像面を置いた所の光の F 値で決まる（系全体の F 値ではない）
#[test]
fn the_airy_radius_is_of_the_light_at_the_image_plane() {
    // f = 50 mm の理想レンズの後 25 mm に f = 50 mm のレンズ: 後の焦点は 1 / (1/25 + 1/50) = 50/3 mm 先
    let ideal = |id: &str| json!({ "type": "surfaces", "id": id, "surfaces": [{ "action": { "paraxial": { "f": 50 } } }] });
    let p = json!({
        "wavelengths": [{ "um": 0.5 }],
        "aperture": { "type": "epd", "value": 5 },
        "fields": { "type": "angle", "points": [[0, 0]] },
        "blocks": [
            { "type": "stop", "semi": 2.5 }, { "type": "air", "t": 0 },
            ideal("A"), { "type": "air", "t": 25 }, ideal("B"), { "type": "air", "t": 50.0 / 3.0 }
        ]
    });
    let sv = Session::default();
    call(&sv, "doc_set", json!({ "project": p })).unwrap();
    let airy = |at: Value| {
        let r = analyze(&sv, "spot", &json!({}), at).unwrap();
        r["airy"].as_f64()
    };
    // 作動 F 値は 1 / (2 sin θ)
    let want = |tan: f64| 1.22 * 0.5e-3 / (2.0 * tan.atan().sin());
    let close = |a: Option<f64>, b: f64| assert!((a.unwrap() / b - 1.0).abs() < 1e-9, "{a:?} {b}");
    close(airy(Value::Null), want(1.25 / (50.0 / 3.0)));
    close(airy(json!({ "surface": 2, "offset": "focus" })), want(0.05));
    assert_eq!(airy(json!({ "surface": 2, "afocal": true })), None);
}
