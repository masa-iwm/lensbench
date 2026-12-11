//! 処方のまとめ（prescription・surface-data）を OpticStudio 2026 R1.01 の Prescription Data・Surface Data の出力
//! （tests/prescription_os/os.json、非公開側の測定から作る）と比べる。系は A0（tests/refs）と鏡 2 枚の M1
//! （tests/seidel_zernike_os/M1.zmx）。
//!
//! わかっている違い:
//! - M1 の基点の物体空間: Cardinal Points と同じく OpticStudio の符号と違う（seidel_zernike_os の頭を見る）ので比べない
//! - M1 の射出瞳の位置・直径: 相対 1.6e-5 違う（近軸の主光線を手で追った値は lensbench と同じ。原因は未確認）
//! - 試験のガラスのカタログ（tests/glass）は N-BK7 の熱膨張・比重を持たないので、M1 の TCE・密度・質量は比べない

use lensbench_analysis::Analyses;
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};
use serde_json::{json, Value};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load(name: &str) -> System {
    let p = match name {
        "M1" => root().join("tests/seidel_zernike_os/M1.zmx"),
        n => root().join("tests/refs").join(n).join("system.zmx"),
    };
    zmx::load_with(
        &p,
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap()
}

fn os(name: &str) -> Value {
    let p = root().join("tests/prescription_os/os.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    v[name].clone()
}

fn run(s: &System, name: &str, p: Value) -> Value {
    let cx = lensbench_analysis::Cx::new(s);
    Analyses::builtin()
        .get(name)
        .unwrap()
        .run_json(&cx, &p)
        .unwrap()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// 表の桁（有効 7 桁ほど、小数 6 位）に合わせて、相対 rel か絶対 abs の大きい方まで
fn near(a: f64, b: f64, rel: f64, abs: f64, what: &str) {
    let tol = (b.abs() * rel).max(abs);
    assert!((a - b).abs() <= tol, "{what}: {a} vs {b} (tol {tol})");
}

#[test]
fn general_data() {
    for name in ["A0", "M1"] {
        let s = load(name);
        let o = os(name);
        let r = run(&s, "prescription", json!({}));
        let g = &r["general"];
        let og = &o["general"];
        for (key, ok) in [
            ("surfaces", "Surfaces"),
            ("stop", "Stop"),
            (
                "effl",
                "Effective Focal Length (in air at system temperature and pressure)",
            ),
            ("effl_image", "Effective Focal Length (in image space)"),
            ("bfl", "Back Focal Length"),
            ("total_track", "Total Track"),
            ("image_fno", "Image Space F/#"),
            ("paraxial_wfno", "Paraxial Working F/#"),
            ("wfno", "Working F/#"),
            ("image_na", "Image Space NA"),
            ("object_na", "Object Space NA"),
            ("stop_radius", "Stop Radius"),
            ("paraxial_image_height", "Paraxial Image Height"),
            ("paraxial_mag", "Paraxial Magnification"),
            ("epd", "Entrance Pupil Diameter"),
            ("enpp", "Entrance Pupil Position"),
            ("expd", "Exit Pupil Diameter"),
            ("expp", "Exit Pupil Position"),
            ("max_field", "Maximum Radial Field"),
            ("primary_wavelength", "Primary Wavelength [µm]"),
            ("angular_mag", "Angular Magnification"),
            ("temperature", "Temperature (C)"),
            ("pressure", "Pressure (ATM)"),
        ] {
            // M1 の射出瞳は OpticStudio と 1.6e-5 だけ違う（手で追った近軸の主光線は lensbench と同じ。原因は未確認）
            let rel = if name == "M1" && key.starts_with("exp") {
                2e-5
            } else {
                6e-7
            };
            near(f(&g[key]), f(&og[ok]), rel, 1e-9, &format!("{name} {key}"));
        }
    }
}

#[test]
fn surface_tables() {
    for name in ["A0", "M1"] {
        let s = load(name);
        let o = os(name);
        let r = run(&s, "prescription", json!({}));
        assert_eq!(r["reference_surface"], o["reference_surface"], "{name}");
        let os_s = o["surfaces"].as_object().unwrap();
        for (k, v) in os_s {
            let j: usize = k.parse().unwrap();
            let got = &r["surfaces"][j];
            let w = |what: &str| format!("{name} surface {j} {what}");
            assert_eq!(got["type"], v["type"], "{}", w("type"));
            assert_eq!(got["glass"], v["glass"], "{}", w("glass"));
            let rad = f(&v["radius"]);
            if rad.is_finite() {
                near(f(&got["radius"]), rad, 1e-6, 1e-9, &w("radius"));
            } else {
                assert!(got["radius"].is_null(), "{}", w("radius"));
            }
            if let Some(t) = v["thickness"].as_f64().filter(|t| t.is_finite()) {
                near(f(&got["thickness"]), t, 1e-7, 1e-9, &w("thickness"));
            }
            for key in ["clear_diameter", "mech_diameter", "conic"] {
                if j > 0 {
                    near(f(&got[key]), f(&v[key]), 1e-6, 1e-6, &w(key));
                }
            }
            if let Some(e) = v["edge"].as_array() {
                for (a, b) in got["edge"].as_array().unwrap().iter().zip(e) {
                    near(f(a), f(b), 0.0, 1e-6, &w("edge"));
                }
            }
            for (a, b) in got["index"]
                .as_array()
                .unwrap()
                .iter()
                .zip(v["index"].as_array().unwrap())
            {
                near(f(a), f(b), 0.0, 1e-10, &w("index"));
            }
            // 試験のカタログに値の無いガラス（M1 の N-BK7）は比べない
            if !got["tce"].is_null() {
                near(f(&got["tce"]), f(&v["tce"]), 0.0, 1e-9, &w("tce"));
            }
            let gl = r["global"]
                .as_array()
                .unwrap()
                .iter()
                .find(|g| g["surf"] == j)
                .cloned();
            if let Some(rot) = v["rotation"].as_array() {
                let gl = gl.as_ref().unwrap();
                let flat: Vec<&Value> = rot.iter().flat_map(|r| r.as_array().unwrap()).collect();
                for (a, b) in gl["rotation"].as_array().unwrap().iter().zip(flat) {
                    near(f(a), f(b), 0.0, 1e-10, &w("rotation"));
                }
                for key in ["vertex", "tilt"] {
                    for (a, b) in gl[key]
                        .as_array()
                        .unwrap()
                        .iter()
                        .zip(v[key].as_array().unwrap())
                    {
                        near(f(a), f(b), 0.0, 1e-8, &w(key));
                    }
                }
            }
            match (v["center"].as_array(), &gl) {
                (Some(c), Some(g)) => {
                    for (a, b) in g["center"].as_array().unwrap().iter().zip(c) {
                        near(f(a), f(b), 0.0, 1e-9, &w("center"));
                    }
                }
                (None, Some(g)) if j > 0 => assert!(g["center"].is_null(), "{}", w("center")),
                _ => {}
            }
        }
    }
}

#[test]
fn elements_fno_cardinal() {
    for name in ["A0", "M1"] {
        let s = load(name);
        let o = os(name);
        let r = run(&s, "prescription", json!({}));
        let els = r["elements"].as_array().unwrap();
        let oe = o["elements"].as_array().unwrap();
        assert_eq!(els.len(), oe.len(), "{name}");
        for (a, b) in els.iter().zip(oe) {
            assert_eq!(a["first"], b["first"]);
            assert_eq!(a["last"], b["last"]);
            near(
                f(&a["volume"]),
                f(&b["volume"]),
                0.0,
                6e-7,
                &format!("{name} volume"),
            );
            if !a["density"].is_null() {
                near(f(&a["density"]), f(&b["density"]), 0.0, 1e-9, "density");
                near(f(&a["mass"]), f(&b["mass"]), 0.0, 6e-7, "mass");
            }
        }
        if name == "M1" {
            assert!(r["elements"][0]["density"].is_null());
            assert!(!r["warnings"].as_array().unwrap().is_empty());
        } else {
            near(f(&r["total_mass"]), 4.225089, 0.0, 6e-7, "total mass");
        }
        let fno = r["fno"].as_array().unwrap();
        for b in o["fno"].as_array().unwrap() {
            let a = fno
                .iter()
                .find(|a| a["field"] == b["field"] && a["wave"] == b["wave"])
                .unwrap();
            for key in ["tan", "sag"] {
                near(
                    f(&a[key]),
                    f(&b[key]),
                    0.0,
                    6e-5,
                    &format!("{name} F/# {b} {key}"),
                );
            }
        }
        // 基点（像空間は全部、物体空間は M1 のほか）
        for (w, oc) in o["cardinal"].as_array().unwrap().iter().enumerate() {
            let c = &r["cardinal"][w];
            for (key, ok) in [
                ("focal_length", "Focal Length"),
                ("focal", "Focal Planes"),
                ("principal", "Principal Planes"),
                ("anti_principal", "Anti-Principal Planes"),
                ("nodal", "Nodal Planes"),
                ("anti_nodal", "Anti-Nodal Planes"),
            ] {
                let sides: &[(&str, usize)] = if name == "M1" && key != "focal_length" {
                    &[("image", 1)]
                } else {
                    &[("object", 0), ("image", 1)]
                };
                for &(side, i) in sides {
                    near(
                        f(&c[key][side]),
                        f(&oc[ok][i]),
                        0.0,
                        6e-6,
                        &format!("{name} w{} {key} {side}", w + 1),
                    );
                }
            }
        }
    }
}

#[test]
fn surface_data() {
    // A0 の面 2（玉 1 の裏）: 要素 1–2 のパワー・焦点距離・F 値と形状係数
    let s = load("A0");
    let o = &os("A0")["surface_data_2"];
    let r = run(&s, "surface-data", json!({"surf": 2}));
    near(
        f(&r["thickness"]),
        f(&o["Thickness"]),
        0.0,
        1e-9,
        "thickness",
    );
    near(f(&r["diameter"]), f(&o["Diameter"]), 0.0, 6e-5, "diameter");
    near(f(&r["edge"][0]), f(&o["X Edge Thick"]), 0.0, 6e-6, "edge x");
    near(f(&r["edge"][1]), f(&o["Y Edge Thick"]), 0.0, 6e-6, "edge y");
    near(
        f(&r["shape_factor"]),
        f(&o["Shape Factor"]),
        0.0,
        6e-6,
        "shape factor",
    );
    for (part, key) in [("situated", "powers_situated"), ("in_air", "powers_air")] {
        let p = &r[part];
        let op = &o[key];
        near(
            f(&p["surfaces"][0]["power"]),
            f(&op["Surf 1"]),
            6e-5,
            0.0,
            "surf 1",
        );
        near(
            f(&p["surfaces"][1]["power"]),
            f(&op["Surf 2"]),
            6e-5,
            0.0,
            "surf 2",
        );
        let e = &p["element"];
        near(f(&e["power"]), f(&op["Power 1 2"]), 6e-5, 0.0, "power");
        near(f(&e["efl"]), f(&op["EFL 1 2"]), 6e-5, 0.0, "efl");
        near(f(&e["fno"]), f(&op["F/# 1 2"]), 6e-5, 0.0, "fno");
    }
    // M1 の面 2（副鏡）: 鏡の面のパワーだけ（鏡の後ろの屈折率は負）
    let s = load("M1");
    let o = &os("M1")["surface_data_2"];
    let r = run(&s, "surface-data", json!({"surf": 2}));
    near(
        f(&r["edge"][1]),
        f(&o["Y Edge Thick"]),
        0.0,
        6e-4,
        "M1 edge",
    );
    near(
        f(&r["situated"]["surfaces"][0]["power"]),
        f(&o["powers_situated"]["Surf 2"]),
        1e-6,
        0.0,
        "M1 surf 2",
    );
    assert!(r["situated"]["element"].is_null());
    assert!(r["in_air"].is_null());
}

/// 鏡で折り返した後の玉の体積・質量は、折り返しの無い同じ玉と等しい（鏡の後は厚さと曲率の符号が逆）
#[test]
fn element_volume_after_fold() {
    use lensbench_analysis::defs::presc::glass_elements;
    use lensbench_core::material::Material;
    let s = load("A0");
    let plain = glass_elements(&s);
    assert!(!plain.is_empty());
    // 物体の後に平面鏡を立て、その後ろの面を全部 −z の向きに書き直す
    let mut f = s.clone();
    f.edit_raw(|p| {
        for d in p.surfaces.iter_mut().skip(1) {
            d.c = -d.c;
            if d.t.is_finite() {
                d.t = -d.t;
            }
        }
        Ok(())
    })
    .unwrap();
    let mut m = s.surfaces[1].clone();
    m.c = 0.0;
    m.t = -10.0;
    m.mat = Material::Mirror;
    m.stop = false;
    f.insert_surface(1, m).unwrap();
    let folded = glass_elements(&f);
    assert_eq!(folded.len(), plain.len());
    for (a, b) in folded.iter().zip(&plain) {
        assert_eq!(a.first, b.first + 1);
        assert!(a.volume > 0.0, "volume {} after the mirror", a.volume);
        near(a.volume, b.volume, 1e-12, 0.0, "volume after the mirror");
    }
}
