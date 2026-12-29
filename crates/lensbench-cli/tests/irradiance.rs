//! 像面の照度分布（`irradiance`）: 解析の値の分かる光（一様な円錐・ファイバーのガウス）と、地図の升ごとに比べる

use serde_json::{json, Value};
use std::f64::consts::PI;
use std::process::Command;

/// プロジェクト v を一時のフォルダに書いて解析 cmd を回す
fn run(cmd: &str, name: &str, v: &Value, extra: &[&str]) -> (bool, Value, String) {
    let dir = std::env::temp_dir().join(format!("lensbench-irr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(format!("{name}.json"));
    std::fs::write(&f, v.to_string()).unwrap();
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

fn map(name: &str, v: &Value, extra: &[&str]) -> Value {
    let (ok, r, err) = run("irradiance", name, v, extra);
    assert!(ok, "{err}");
    r
}

fn f64s(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

/// (x, y, 照度) を升ごとに
fn cells(r: &Value) -> Vec<(f64, f64, f64)> {
    let (x, y, g) = (f64s(&r["x"]), f64s(&r["y"]), f64s(&r["grid_irradiance"]));
    assert_eq!(g.len(), x.len() * y.len());
    let nx = x.len();
    (g.iter().enumerate())
        .map(|(k, &e)| (x[k % nx], y[k / nx], e))
        .collect()
}

/// 点光源 1 W（瞳で一様か、NA na のファイバー）→ NA 0.05 の円錐 → 100 mm 先のカメラ（10 µm 画素、QE 0.5）
fn cone(pixels: [u32; 2], na: Option<f64>) -> Value {
    let mut v = json!({
        "wavelengths": [{"um": 0.5}],
        "aperture": {"type": "na", "value": 0.05},
        "fields": {"type": "object_height", "points": [[0, 0]]},
        "object_distance": 10,
        "sources": [{"id": "s", "power_w": 1}],
        "blocks": [
            {"type": "stop", "semi": 100},
            {"type": "air", "t": 90},
            {"type": "camera", "id": "cam",
             "sensor": {"pixel_um": 10, "pixels": pixels, "qe": 0.5, "full_well": 10000}}
        ]
    });
    if let Some(na) = na {
        v["sources"][0]["emission"] = json!({"fiber": {"na": na}});
    }
    v
}

/// 100 mm 先の円の半径（縁の sin 0.05）
fn edge() -> f64 {
    100.0 * 0.05f64.asin().tan()
}

fn has_note(r: &Value, s: &str) -> bool {
    (r["warnings"].as_array().unwrap().iter()).any(|w| w.as_str().unwrap().contains(s))
}

#[test]
fn a_uniform_cone_gives_a_flat_disc() {
    let e = 1.0 / (PI * edge() * edge());
    let v = cone([1600, 1200], None);
    let r = map("flat", &v, &[]);
    // センサ全体 16 × 12 mm を 128 × 96 の升に
    assert_eq!(r["size_mm"], json!([16.0, 12.0]));
    assert_eq!(r["cells"], json!([128, 96]));
    let half_cell = 0.5 * 0.125 * 2f64.sqrt();
    for (x, y, p) in cells(&r) {
        let d = x.hypot(y);
        if d < edge() - half_cell - 0.02 {
            assert!((p / e - 1.0).abs() < 1e-2, "{x} {y} {p} {e}");
        } else if d > edge() + half_cell {
            assert_eq!(p, 0.0, "{x} {y}");
        }
    }
    // 全部がセンサの中: 地図の和がパワーで、光量の通し計算の検出器の値と同じ
    assert!((r["in_map_w"].as_f64().unwrap() - 1.0).abs() < 1e-9, "{r}");
    let (ok, b, err) = run("power-budget", "flat-b", &v, &["--grid", "64"]);
    assert!(ok, "{err}");
    assert_eq!(
        r["detector"]["on_sensor_w"],
        b["beams"][0]["detector"]["on_sensor_w"]
    );
    assert_eq!(
        r["detector"]["mean_w_mm2"],
        b["beams"][0]["detector"]["mean_w_mm2"]
    );
    // 電子数 = 照度 × 画素の面積 × QE × λ/(hc)
    let k = 1e-4 * 0.5 * 0.5e-6 / (6.626_070_15e-34 * 299_792_458.0);
    let (p, n) = (f64s(&r["grid_irradiance"]), f64s(&r["grid_electrons"]));
    assert!(p
        .iter()
        .zip(&n)
        .all(|(p, n)| (n - p * k).abs() <= 1e-9 * p * k));
    assert_eq!(r["electrons_unit"], "e⁻/s");
    let t = map("flat", &v, &["--exposure", "0.001"]);
    assert_eq!(t["electrons_unit"], "e⁻");
    let m = f64s(&t["grid_electrons"]);
    assert!(n
        .iter()
        .zip(&m)
        .all(|(n, m)| (n * 1e-3 - m).abs() <= 1e-9 * m));
    assert!(!has_note(&r, "diffraction"), "{}", r["warnings"]);
    // CSV は升ごとに 1 行
    let csv = std::env::temp_dir().join(format!("lensbench-irr-{}.csv", std::process::id()));
    map("flat", &v, &["--save", csv.to_str().unwrap()]);
    let text = std::fs::read_to_string(&csv).unwrap();
    let rows: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(rows[0], "x,y,irradiance,electrons");
    assert_eq!(rows.len(), 1 + 128 * 96);
    std::fs::remove_file(&csv).unwrap();
}

#[test]
fn a_fiber_gives_a_gaussian() {
    // sin θ のガウス（1/e² の半角 0.03）。照度は 2P/(π w²)·exp(−2 r²/w²)、w = 100 mm × 0.03
    let w = 3.0;
    let peak = 2.0 / (PI * w * w);
    // 面が光に正対しない分と tan・sin の差は、縁（NA 0.05）でも 0.5 % 以下
    for (name, extra) in [("full", vec![]), ("fine", vec!["--grid", "128"])] {
        let r = map(name, &cone([1000, 1000], Some(0.03)), &extra);
        for (x, y, p) in cells(&r) {
            if x.hypot(y) < edge() - 0.2 {
                let want = peak * (-2.0 * (x * x + y * y) / (w * w)).exp();
                assert!((p - want).abs() < 0.03 * peak, "{name} {x} {y} {p} {want}");
            }
        }
    }
}

/// 非順次の光源も、光線の方法と同じ瞳の重みを使う（光源の出方、無ければアポダイゼーションの A²）
#[test]
fn nsc_shares_the_power_like_the_irradiance_map() {
    let nsc = |name: &str, v: &Value, extra: &[&str]| -> (Vec<(f64, f64, f64)>, f64) {
        // 画素に光線がちょうど 17 × 17 本（光線の間隔 0.02503 mm）入る大きさ。端が光線の間に来る
        let mut a = vec!["--half", "3.1915", "--pixels", "15", "--grid", "401"];
        a.extend(extra);
        let (ok, r, err) = run("nsc", name, v, &a);
        assert!(ok, "{err}");
        let d = &r["detectors"][0];
        let (x, y, g) = (f64s(&d["x"]), f64s(&d["y"]), f64s(&d["irradiance"]));
        let c = (g.iter().enumerate())
            .map(|(k, &e)| (x[k % x.len()], y[k / x.len()], e))
            .collect();
        (c, d["peak_w_mm2"].as_f64().unwrap())
    };
    // ファイバー: sin θ のガウス（a_fiber_gives_a_gaussian と同じ式）
    let w = 3.0;
    let peak = 2.0 / (PI * w * w);
    let fiber = cone([1000, 1000], Some(0.03));
    let (c, top) = nsc("nsc-fiber", &fiber, &[]);
    for (x, y, p) in &c {
        let want = peak * (-2.0 * (x * x + y * y) / (w * w)).exp();
        assert!((p - want).abs() < 0.01 * peak, "{x} {y} {p} {want}");
    }
    let r = map("nsc-fiber-map", &fiber, &[]);
    let of_map = r["peak_w_mm2"].as_f64().unwrap();
    assert!((top / of_map - 1.0).abs() < 0.01, "{top} {of_map}");
    // パワーを与えれば出方の無い光源: 一様な円
    let flat = 1.0 / (PI * edge() * edge());
    let (c, _) = nsc("nsc-power", &fiber, &["--power", "1"]);
    assert!(c.iter().all(|x| (x.2 / flat - 1.0).abs() < 0.01), "{c:?}");
    // 出方が無ければアポダイゼーション: 強度 exp(−2 G ρ²)、G = (0.05/0.03)² で同じガウス。パワーは全部が開口に入る
    let g = (0.05f64 / 0.03).powi(2);
    let mut v = cone([1000, 1000], None);
    v["apodization"] = json!({ "gaussian": g });
    let peak = peak / (1.0 - (-2.0 * g).exp());
    let (c, _) = nsc("nsc-apod", &v, &[]);
    for (x, y, p) in &c {
        let want = peak * (-2.0 * (x * x + y * y) / (w * w)).exp();
        assert!((p - want).abs() < 0.01 * peak, "{x} {y} {p} {want}");
    }
}

/// 光の当たる所と向き・範囲の選び方。升は画素より小さくしない
#[test]
fn the_map_can_follow_the_light_or_zoom_in() {
    let mut v = cone([400, 400], None);
    v["telecentric"] = json!(true);
    v["fields"]["points"] = json!([[5, 20]]);
    // センサ（±2 mm）には当たらない
    let r = map("off", &v, &[]);
    assert_eq!(r["in_map_w"], 0.0);
    assert_eq!(r["peak_w_mm2"], 0.0);
    let r = map("off", &v, &["--area", "light"]);
    let c = f64s(&r["light_center_mm"]);
    assert!(
        (c[0] - 5.0).abs() < 1e-3 && (c[1] - 20.0).abs() < 1e-3,
        "{c:?}"
    );
    assert!((r["in_map_w"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    // 一番明るい升は、像面の (5, 20) のまわり
    let e = 1.0 / (PI * edge() * edge());
    for (x, y, p) in cells(&r) {
        let d = (x - 5.0).hypot(y - 20.0);
        if d < 4.5 {
            assert!((p / e - 1.0).abs() < 1e-2, "{x} {y} {p}");
        } else if d > 5.2 {
            assert_eq!(p, 0.0, "{x} {y}");
        }
    }
    let r = map("off", &v, &["--center", "5,20", "--half", "0.1"]);
    // 0.2 mm = 20 画素
    assert_eq!(r["cells"], json!([20, 20]));
    assert!(cells(&r).iter().all(|c| (c.2 / e - 1.0).abs() < 1e-2));
}

/// 光源の無い系は 1 W、点に集まる光は回折の注意、カメラの無い像面でも図が出る。経路で BS の口の先のカメラを選ぶ
#[test]
fn notes_and_defaults() {
    let mut v = cone([400, 400], None);
    v["sources"] = json!([]);
    v["blocks"] = json!([
        {"type": "stop", "semi": 100}, {"type": "air", "t": 40},
        {"type": "surfaces", "id": "L", "surfaces": [{"action": {"paraxial": {"f": 25}}}]},
        {"type": "air", "t": 50}
    ]);
    let r = map("focus", &v, &[]);
    assert!(
        has_note(&r, "1 W") && has_note(&r, "diffraction"),
        "{}",
        r["warnings"]
    );
    assert!((r["arrived_w"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    assert!(r.get("detector").is_none());
    let r = map("focus", &v, &["--power", "0.002"]);
    assert!(!has_note(&r, "1 W"));
    assert!((r["arrived_w"].as_f64().unwrap() - 0.002).abs() < 1e-12);
    let (ok, _, err) = run("irradiance", "focus", &v, &["--area", "sensor"]);
    assert!(!ok && err.contains("camera"), "{err}");
    // BS の口の先のカメラ
    let mut v = cone([400, 300], None);
    let cam = v["blocks"][2].clone();
    v["blocks"] = json!([
        {"type": "stop", "semi": 100}, {"type": "air", "t": 20},
        {"type": "splitter", "id": "BS", "form": "ideal", "ratio": 0.5,
         "ports": {"b": [{"type": "air", "t": 70}, cam], "c": [{"type": "air", "t": 70}]}}
    ]);
    let r = map("port", &v, &["--beam-path", "T"]);
    assert_eq!(r["size_mm"], json!([4.0, 3.0]), "{r}");
    assert!((r["arrived_w"].as_f64().unwrap() - 0.5).abs() < 1e-9);
    let r = map("port", &v, &["--beam-path", "R"]);
    assert!(r.get("detector").is_none());
}

/// 開口の大きい点光源・ファイバー: 物点から 100 mm 先の平面（半径 60 mm の絞り、NA 0.51）の照度の形と絶対値。平面の照度は
/// 放射強度 × cos³ / z²。光線の方法・回折の方法の元の重み（光量の通し計算の最大）・非順次で同じ
#[test]
fn a_wide_cone_has_the_irradiance_of_its_source() {
    let z = 100.0;
    let nsc = |v: &Value| {
        // 光線の間隔 0.3 mm、画素に 17 × 17 本
        let a = ["--half", "43.35", "--pixels", "17", "--grid", "401"];
        let (ok, r, err) = run("nsc", "wide-nsc", v, &a);
        assert!(ok, "{err}");
        let d = &r["detectors"][0];
        let (x, y, g) = (f64s(&d["x"]), f64s(&d["y"]), f64s(&d["irradiance"]));
        let c: Vec<_> = (g.iter().enumerate())
            .map(|(k, &e)| (x[k % x.len()], y[k / x.len()], e))
            .collect();
        c
    };
    // 向きの cos ごとの放射強度 [W/sr]（ファイバーは方向余弦の面積あたりのガウス、1/e² の半角の sin 0.4）
    let na = 0.4f64;
    let fiber = |c: f64| {
        let s2 = 1.0 - c * c;
        2.0 / (PI * na * na) * (-2.0 * s2 / (na * na)).exp() * c
    };
    type Law<'a> = (&'a str, Value, &'a dyn Fn(f64) -> f64);
    let laws: [Law; 3] = [
        ("isotropic", json!({"point": "isotropic"}), &|_| 0.25 / PI),
        ("lambertian", json!({"point": "lambertian"}), &|c| c / PI),
        ("fiber", json!({"fiber": {"na": na}}), &fiber),
    ];
    for (name, emission, law) in laws {
        let v = json!({
            "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "epd", "value": 120},
            "object_distance": z,
            "fields": {"type": "object_height", "points": [[0, 0]]},
            "sources": [{"id": "s", "power_w": 1, "emission": emission}],
            "blocks": [{"type": "stop", "semi": 60}, {"type": "air", "t": 0}]
        });
        let top = law(1.0) / (z * z);
        let near = |c: &[(f64, f64, f64)], rel: f64, what: &str| {
            for &(x, y, p) in c.iter().filter(|c| c.0.hypot(c.1) < 54.0) {
                let cos = z / (z * z + x * x + y * y).sqrt();
                let want = law(cos) * cos.powi(3) / (z * z);
                assert!(
                    (p - want).abs() < rel * top,
                    "{name} {what} {x} {y} {p} {want}"
                );
            }
        };
        near(&cells(&map("wide", &v, &["--grid", "128"])), 0.012, "map");
        near(&nsc(&v), 0.012, "nsc");
    }
}

/// 光線エイミングは瞳の光線の並びを変えるだけで、像面の照度は変えない（絞りの前に球面収差のあるレンズ）
#[test]
fn aiming_does_not_change_the_irradiance() {
    let at = |aiming: &str| {
        let v = json!({
            "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "float"},
            "aiming": aiming,
            "object_distance": 12,
            "fields": {"type": "object_height", "points": [[0, 0]]},
            "sources": [{"id": "s", "power_w": 1, "emission": {"point": "isotropic"}}],
            "blocks": [
                {"type": "lens", "id": "L", "source": {"surfaces": [
                    {"radius": 0, "t": 5, "medium": 1.8, "semi": 12}, {"radius": -14, "semi": 12}]}},
                {"type": "air", "t": 10}, {"type": "stop", "semi": 8}, {"type": "air", "t": 20}]
        });
        map(
            &format!("aim-{aiming}"),
            &v,
            &["--center", "0,0", "--half", "3", "--grid", "128"],
        )
    };
    let (a, b) = (cells(&at("off")), cells(&at("real")));
    let top = a.iter().map(|c| c.2).fold(0.0, f64::max);
    for (p, q) in a.iter().zip(&b) {
        assert!((p.2 - q.2).abs() < 0.015 * top, "{p:?} {q:?}");
    }
}

/// 光線エイミングの解が瞳の縁の一部で別の枝に飛ぶ系（絞りを満たす光線がレンズの縁を越える）でも、数本の光線がパワーの
/// 大半を取らない。エイミングなしの透過に近い値になる
#[test]
fn aimed_rays_on_another_branch_do_not_take_the_power() {
    let through = |aiming: &str, h: f64| {
        let v = json!({
            "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "float"},
            "aiming": aiming,
            "object_distance": 12,
            "fields": {"type": "object_height", "points": [[0, h]]},
            "sources": [{"id": "s", "power_w": 1, "emission": {"point": "isotropic"}}],
            "blocks": [
                {"type": "lens", "id": "L", "source": {"surfaces": [
                    {"radius": 0, "t": 5, "medium": 1.8, "semi": 14}, {"radius": -14, "semi": 13}]}},
                {"type": "air", "t": 10}, {"type": "stop", "semi": 8}, {"type": "air", "t": 20}]
        });
        let (ok, r, err) = run("power-budget", &format!("branch-{aiming}-{h}"), &v, &[]);
        assert!(ok, "{err}");
        let rows = r["beams"][0]["rows"].as_array().unwrap();
        let p = |i: usize| rows[i]["power_w"].as_f64().unwrap();
        (p(rows.len() - 1) / p(1), p(1))
    };
    let axis = through("real", 0.0).1;
    for (h, least) in [(1.0, 0.99), (2.0, 0.95), (3.0, 0.88)] {
        let ((off, _), (real, entering)) = (through("off", h), through("real", h));
        let k = real / off;
        assert!(k > least && k < 1.01, "{h}: {real} {off}");
        // 開口に入るパワーは、縁に光が届かなくても瞳の光線の立体角の和（軸上の 1.04〜1.12 倍）
        let k = entering / axis;
        assert!(k > 1.02 && k < 1.14, "{h}: {entering} {axis}");
    }
}

/// ファイバーの NA が系の開口の NA よりずっと小さくても、既定の格子でピークと輪ごとの照度が解析値と合う（回帰。
/// 直す前は開口 0.5・ファイバー 0.05 でピークが 5 %、0.9・0.1 で 16 % 低かった）
#[test]
fn a_fiber_much_slower_than_the_aperture_keeps_its_peak() {
    let d = 70.0;
    // 開口の 1/90 の光では、瞳の三角形が光の外側の輪で粗くなる（grid 256 なら 0.4 %）
    for (na, fiber, tol) in [
        (0.3, 0.1, 1e-2),
        (0.5, 0.1, 1e-2),
        (0.5, 0.05, 1e-2),
        (0.9, 0.1, 1e-2),
        (0.9, 0.01, 4e-2),
    ] {
        let v = json!({
            "wavelengths": [{"um": 0.6328}],
            "aperture": {"type": "na", "value": na},
            "fields": {"type": "object_height", "points": [[0, 0]]},
            "object_distance": 50,
            "sources": [{"id": "s", "power_w": 1, "emission": {"fiber": {"na": fiber}}}],
            "blocks": [{"type": "stop", "semi": 1000}, {"type": "air", "t": 20}]
        });
        let r = map("slow-fiber", &v, &["--cells", "257", "--area", "light"]);
        let peak = 2.0 / (PI * fiber * fiber) / (d * d);
        let p = r["peak_w_mm2"].as_f64().unwrap() / peak;
        assert!((p - 1.0).abs() < 1e-2, "{na} {fiber}: {p}");
        // 1/e² の半径までを 5 つの輪に分け、輪の平均も解析値（升ごとの値は瞳の三角形の大きさだけ段になる）
        let w = d * fiber;
        let mut rings = [[0.0; 2]; 5];
        for (x, y, e) in cells(&r) {
            let q = x.hypot(y) / d;
            let Some(ring) = rings.get_mut((5.0 * q * d / w) as usize) else {
                continue;
            };
            let (s2, c2) = (q * q / (1.0 + q * q), 1.0 / (1.0 + q * q));
            // 立体角あたりの強度 ∝ exp(-2 sin²/NA²) cos、面に cos³/d²
            ring[0] += e;
            ring[1] += peak * (-2.0 * s2 / (fiber * fiber)).exp() * c2 * c2;
        }
        for (i, [e, a]) in rings.iter().enumerate() {
            assert!((e / a - 1.0).abs() < tol, "{na} {fiber} 輪 {i}: {e} {a}");
        }
    }
}
