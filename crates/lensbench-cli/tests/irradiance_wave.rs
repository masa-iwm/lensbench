//! 照度分布（`irradiance`）の回折の方法: エアリーの式・ガウスビームの式・Huygens PSF と比べる

use serde_json::{json, Value};
use std::f64::consts::PI;
use std::process::Command;

fn run(cmd: &str, name: &str, v: &Value, extra: &[&str]) -> (bool, Value, String) {
    let dir = std::env::temp_dir().join(format!("lensbench-irrw-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 文字列は .zmx の中身
    let (f, text) = match v {
        Value::String(zmx) => (dir.join(format!("{name}.zmx")), zmx.clone()),
        _ => (dir.join(format!("{name}.json")), v.to_string()),
    };
    std::fs::write(&f, text).unwrap();
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args([cmd, f.to_str().unwrap()])
        .args(["--glass-dir", "tests/glass", "--json"])
        .args(extra)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    (
        o.status.success(),
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn wave(name: &str, v: &Value, extra: &[&str]) -> Value {
    let args = [&["--method", "diffraction"], extra].concat();
    let (ok, r, err) = run("irradiance", name, v, &args);
    assert!(ok, "{err}");
    assert_eq!(r["method"], "diffraction");
    r
}

fn f64s(v: &Value) -> Vec<f64> {
    (v.as_array().unwrap().iter())
        .map(|x| x.as_f64().unwrap())
        .collect()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// (x, y, 照度) を升ごとに
fn cells(r: &Value) -> Vec<(f64, f64, f64)> {
    let (x, y, g) = (f64s(&r["x"]), f64s(&r["y"]), f64s(&r["grid_irradiance"]));
    let nx = x.len();
    (g.iter().enumerate())
        .map(|(k, &e)| (x[k % nx], y[k / nx], e))
        .collect()
}

fn notes(r: &Value) -> Vec<&str> {
    (r["warnings"].as_array().unwrap().iter())
        .map(|w| w.as_str().unwrap())
        .collect()
}

/// 1 W の一様な平行光（λ 0.5 µm、径 d、視野 fy°）→ blocks
fn parallel(d: f64, fy: f64, blocks: Value) -> Value {
    json!({
        "wavelengths": [{"um": 0.5}],
        "aperture": {"type": "epd", "value": d},
        "fields": {"type": "angle", "points": [[0, fy]]},
        "sources": [{"id": "s", "power_w": 1}],
        "blocks": blocks
    })
}

fn ideal(f: f64) -> Value {
    json!({"type": "surfaces", "surfaces": [{"action": {"paraxial": {"f": f}}}]})
}

fn camera(pixel_um: f64, n: u32) -> Value {
    json!({"type": "camera", "id": "cam",
           "sensor": {"pixel_um": pixel_um, "pixels": [n, n], "qe": 0.5, "full_well": 10000}})
}

/// J1（積分の式を台形則で）
fn j1(x: f64) -> f64 {
    let n = 200;
    (0..n)
        .map(|i| {
            let t = PI * (i as f64 + 0.5) / n as f64;
            (t - x * t.sin()).cos()
        })
        .sum::<f64>()
        / n as f64
}

/// 径 d の円から距離 z の遠方か焦点の照度 [W/mm²]（1 W、λ 0.5 µm）
fn airy(d: f64, z: f64, r: f64) -> f64 {
    let lz = 0.5e-3 * z;
    let v = PI * d * r / lz;
    let a = if v < 1e-9 { 1.0 } else { 2.0 * j1(v) / v };
    PI * d * d / 4.0 / (lz * lz) * a * a
}

/// 理想レンズの焦点と、小さい開口の遠方: 絶対値までエアリーの式
#[test]
fn a_focus_and_a_far_field_are_airy_patterns() {
    let focus = parallel(
        10.0,
        0.0,
        json!([{"type": "stop", "semi": 5}, ideal(100.0), {"type": "air", "t": 100}]),
    );
    let far = parallel(
        0.1,
        0.0,
        json!([{"type": "stop", "semi": 0.05}, {"type": "air", "t": 1000}]),
    );
    for (name, v, d, z) in [("focus", focus, 10.0, 100.0), ("far", far, 0.1, 1000.0)] {
        let r = wave(name, &v, &[]);
        let peak = airy(d, z, 0.0);
        let h = 0.5 * f64s(&r["cell_mm"])[0];
        let mut worst: f64 = 0.0;
        for (x, y, p) in cells(&r) {
            // 升の中の平均（四隅寄りの 4 点）
            let q = h / 3f64.sqrt();
            let want = [(q, q), (q, -q), (-q, q), (-q, -q)]
                .iter()
                .map(|(a, b)| 0.25 * airy(d, z, (x + a).hypot(y + b)))
                .sum::<f64>();
            worst = worst.max((p - want).abs());
        }
        assert!(worst < 0.01 * peak, "{name}: {worst} of {peak}");
        assert!((num(&r["arrived_w"]) - 1.0).abs() < 1e-9);
        assert!(num(&r["in_map_w"]) > 0.96 && num(&r["in_map_w"]) < 1.0);
        assert!(notes(&r).is_empty(), "{:?}", notes(&r));
    }
}

/// 物点からのファイバーのガウス（NA 0.05 の円錐で切る）→ 100 mm 先。絞り（10 mm 先）で光線から作った場が、自由空間で広がる
#[test]
fn a_fiber_spreads_as_a_gaussian_beam() {
    for na in [0.03, 0.01] {
        let v = json!({
            "wavelengths": [{"um": 0.5}],
            "aperture": {"type": "na", "value": 0.05},
            "fields": {"type": "object_height", "points": [[0, 0]]},
            "object_distance": 10,
            "sources": [{"id": "s", "power_w": 1, "emission": {"fiber": {"na": na}}}],
            "blocks": [{"type": "stop", "semi": 100}, {"type": "air", "t": 90}, camera(10.0, 1000)]
        });
        let r = wave("fiber", &v, &[]);
        // 絞りで曲率半径 10 mm・半径 w1 のガウスビーム
        let w1 = 10.0 * na;
        let w = w1 * 10f64.hypot(0.5e-3 * 90.0 / (PI * w1 * w1));
        let peak = 2.0 / (PI * w * w);
        for (x, y, p) in cells(&r) {
            let d = x.hypot(y);
            if d < 4.5 {
                let want = peak * (-2.0 * d * d / (w * w)).exp();
                assert!((p - want).abs() < 0.03 * peak, "{na} {x} {y} {p} {want}");
            }
        }
        // 検出器の値は図と同じ光。電子数 = 照度 × 画素の面積 × QE × λ/(hc)
        let on = num(&r["detector"]["on_sensor_w"]);
        assert!((on - num(&r["in_map_w"])).abs() < 2e-3, "{on}");
        let k = 1e-4 * 0.5 * 0.5e-6 / (6.626_070_15e-34 * 299_792_458.0);
        let (p, n) = (f64s(&r["grid_irradiance"]), f64s(&r["grid_electrons"]));
        assert!((p.iter().zip(&n)).all(|(p, n)| (n - p * k).abs() <= 1e-9 * p * k));
    }
}

/// 球面収差・コマのある単レンズ: 形が Huygens PSF と合う（PSF の標本に升の中心を合わせる）
#[test]
fn an_aberrated_focus_matches_the_huygens_psf() {
    for fy in [0.0, 2.0] {
        let v = parallel(
            10.0,
            fy,
            json!([
                {"type": "stop", "semi": 5},
                {"type": "lens", "source": {"surfaces": [
                    {"radius": 51.68, "t": 4, "medium": "N-BK7", "semi": 12}, {"semi": 12}]}},
                {"type": "air", "t": 97}
            ]),
        );
        let (ok, p, err) = run("psf", "singlet", &v, &["--huygens", "--image", "64"]);
        assert!(ok, "{err}");
        let dx = num(&p["sampling"][0]["pixel"][0]);
        let c = f64s(&p["axes"][0]["center"]);
        let center = format!("{},{}", c[0] - 0.5 * dx, c[1] - 0.5 * dx);
        let half = (32.0 * dx).to_string();
        let r = wave(
            "singlet",
            &v,
            &["--half", &half, "--center", &center, "--cells", "64"],
        );
        let e = f64s(&r["grid_irradiance"]);
        let q: Vec<f64> = (p["psf"].as_array().unwrap().iter())
            .map(|s| num(&s["i"]))
            .collect();
        assert_eq!(e.len(), q.len());
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let k = dot(&q, &e) / dot(&q, &q);
        let peak = e.iter().copied().fold(0.0, f64::max);
        let d: Vec<f64> = q.iter().zip(&e).map(|(q, e)| (e - k * q) / peak).collect();
        let worst = d.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let rms = (dot(&d, &d) / d.len() as f64).sqrt();
        assert!(worst < 0.08 && rms < 5e-3, "{fy}: {worst} {rms}");
        // PSF は収差の無い中心が 1: 絶対値は P·A/(λ²f²)
        let ideal = num(&r["arrived_w"]) * airy(10.0, 100.0, 0.0);
        assert!((k / ideal - 1.0).abs() < 0.02, "{k} {ideal}");
    }
}

/// 傾いた平行光は、像面の光線と同じ位置に届く
#[test]
fn an_oblique_beam_lands_where_its_rays_do() {
    let v = parallel(
        10.0,
        8.0,
        json!([{"type": "stop", "semi": 5}, {"type": "air", "t": 100}]),
    );
    let r = wave("oblique", &v, &[]);
    let c = f64s(&r["light_center_mm"]);
    assert!(
        c[0].abs() < 1e-3 && (c[1] - 100.0 * 8f64.to_radians().tan()).abs() < 2e-3,
        "{c:?}"
    );
    assert!(notes(&r).is_empty(), "{:?}", notes(&r));
}

/// 後ろの空間の座標を変える面（ウェッジのウィンドウ・「後」の偏心）は、後にダミー面があれば光線と同じ位置に届き、
/// 無ければエラー。チルト・偏心のある像面もエラー
#[test]
fn surfaces_that_turn_the_space_after_them() {
    let air = |t: f64| json!({"type": "air", "t": t});
    let surface = |s: Value| json!({"type": "surfaces", "surfaces": [s]});
    let stop = json!({"type": "stop", "semi": 5});
    let wedge = json!({"type": "lens", "source": {"surfaces": [
        {"t": 5, "medium": "N-BK7", "semi": 12},
        {"semi": 12, "before": {"tilt": [0.05, 0, 0]}, "after": "reverse"}]}});
    let decenter = surface(json!({"after": {"decenter": [0, 0.5]}}));
    let fails = |name: &str, file: &Value| {
        let (ok, _, err) = run("irradiance", name, file, &["--method", "diffraction"]);
        assert!(!ok && err.contains("free space straight"), "{name}: {err}");
    };
    for (name, turn, y) in [("wedge", wedge, 0.1365), ("after", decenter, -0.5)] {
        let with = |mid: &[Value]| {
            let blocks = [&[stop.clone(), air(20.0), turn.clone()], mid].concat();
            parallel(1.0, 0.0, json!(blocks))
        };
        fails(name, &with(&[air(300.0)]));
        // 途中の面でも同じ（始めの面はダミー面になる）
        let v = with(&[surface(json!({})), air(300.0)]);
        let (ok, rays, err) = run("irradiance", name, &v, &[]);
        assert!(ok, "{err}");
        for r in [&rays, &wave(name, &v, &[])] {
            let c = f64s(&r["light_center_mm"]);
            assert!(c[0].abs() < 2e-3 && (c[1] - y).abs() < 2e-3, "{name} {c:?}");
        }
    }
    for (name, line) in [
        ("tilted", "1 0 0 0 0 20 0 0"),
        ("decentered", "1 0 0 0.5 0 0 0 0"),
    ] {
        let zmx = format!(
            "MODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 1\nFTYP 0 0 1 1 0 0 0\nXFLN 0\nYFLN 0\nWAVM 1 0.5 1\nPWAV 1\n\
             SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n\
             SURF 1\n  TYPE STANDARD\n  STOP\n  CURV 0\n  DISZ 300\n\
             SURF 2\n  SCBD {line}\n  TYPE STANDARD\n  CURV 0\n  DISZ 0\n"
        );
        fails(name, &Value::String(zmx));
    }
}

/// 開口の近くの縞: 軸上の照度が円の開口の式 4 sin²(ka²/4z) に、図がフレネル積分に合う
#[test]
fn fringes_close_to_an_aperture() {
    let k = 2.0 * PI / 0.5e-3;
    for z in [20.0, 30.0] {
        let v = parallel(
            1.0,
            0.0,
            json!([{"type": "stop", "semi": 0.5}, {"type": "air", "t": z}]),
        );
        // 照度は開口での値を 1 とする。Fresnel の積分 |k/z ∫ exp(−ikρ²/2z) J0(kρr/z) ρ dρ|²（J0 も積分で）
        let fresnel = |r: f64| {
            let (n, m) = (4000, 200);
            let (mut re, mut im) = (0.0, 0.0);
            for i in 0..n {
                let p = 0.5 * (i as f64 + 0.5) / n as f64;
                let j0 = (0..m)
                    .map(|q| (k * p * r / z * (PI * (q as f64 + 0.5) / m as f64).sin()).cos())
                    .sum::<f64>()
                    / m as f64;
                let a = k * p * p / (2.0 * z);
                re += a.cos() * j0 * p;
                im += a.sin() * j0 * p;
            }
            let s = k / z * 0.5 / n as f64;
            (re * s).powi(2) + (im * s).powi(2)
        };
        let axis = 4.0 * (k * 0.25 / (4.0 * z)).sin().powi(2);
        assert!((fresnel(0.0) - axis).abs() < 1e-3, "{z}");
        // 細い窓（升 0.5 µm）を、軸上と光の縁の近くで
        for x in [0.0, 0.2, 0.45] {
            let center = format!("{x},0");
            let r = wave(
                "near",
                &v,
                &["--half", "0.008", "--center", &center, "--cells", "32"],
            );
            let c = cells(&r);
            for (x, y, p) in c.iter().step_by(37) {
                let want = fresnel(x.hypot(*y));
                let got = p * PI * 0.25;
                assert!((got - want).abs() < 0.08, "z {z} ({x}, {y}): {got} {want}");
            }
        }
    }
}

/// 開口のすぐ後ろ: 計算より細かい升には注意を出し、大きい升とデフォルトでは出さない
#[test]
fn cells_finer_than_the_calculation_are_noted() {
    let z = 10.0;
    let v = parallel(
        1.0,
        0.0,
        json!([{"type": "stop", "semi": 0.5}, {"type": "air", "t": z}]),
    );
    let noted = |r: &Value| notes(r).iter().any(|n| n.contains("smoothed out"));
    let get = |half: &str, n: &str| wave("close", &v, &["--half", half, "--cells", n]);
    assert!(noted(&get("0.032", "64")));
    for r in [get("0.032", "8"), wave("close", &v, &[])] {
        assert!(!noted(&r), "{:?}", notes(&r));
    }
    // 積分で伝える距離では、升の細かさによらない
    let v = parallel(
        1.0,
        0.0,
        json!([{"type": "stop", "semi": 0.5}, {"type": "air", "t": 30}]),
    );
    let r = wave("close30", &v, &["--half", "0.008", "--cells", "32"]);
    assert!(!noted(&r), "{:?}", notes(&r));
}

/// 計算できない系・当てにならない系
#[test]
fn limits_are_reported() {
    let fail = |name: &str, v: &Value, what: &str| {
        let (ok, _, err) = run("irradiance", name, v, &["--method", "diffraction"]);
        assert!(!ok && err.contains(what), "{name}: {err}");
    };
    let air = |t: f64| json!({"type": "air", "t": t});
    let stop = json!({"type": "stop", "semi": 5});
    // 焦点から遠い: 縞が細かすぎる
    fail(
        "wide",
        &parallel(10.0, 0.0, json!([stop, ideal(100.0), air(110.0)])),
        "too wide",
    );
    // 焦点の近くで光が切られると、その面で場を作る（前の回折は入らない）
    let r = wave(
        "narrow",
        &parallel(
            10.0,
            0.0,
            json!([stop, ideal(100.0), air(99.9), {"type": "surfaces", "surfaces": [
                {"aperture": {"type": "circular", "max": 0.003}}]}, air(20.0)]),
        ),
        &[],
    );
    assert!(
        notes(&r).iter().any(|n| n.contains("narrow")),
        "{:?}",
        notes(&r)
    );
    // 広がりの大きい点光源: 近軸の近似で縁がずれる
    let v = json!({
        "wavelengths": [{"um": 0.5}],
        "aperture": {"type": "na", "value": 0.3},
        "fields": {"type": "object_height", "points": [[0, 0]]},
        "object_distance": 10,
        "sources": [{"id": "s", "power_w": 1}],
        "blocks": [{"type": "stop", "semi": 100}, air(90.0)]
    });
    let r = wave("fast", &v, &[]);
    assert!(
        notes(&r).iter().any(|n| n.contains("paraxial")),
        "{:?}",
        notes(&r)
    );
}
