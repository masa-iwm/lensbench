//! `lensbench_analysis::defs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::Waves;
use serde_json::json;

use lensbench_analysis::registry::{Analyses, ParamTy};

#[test]
fn params_from_schema() {
    let a = Analyses::builtin();
    let mtf = a.get("mtf").unwrap();
    let ps = mtf.params();
    let get = |n: &str| ps.iter().find(|p| p.name == n).unwrap().clone();
    assert_eq!(get("field").ty, ParamTy::Count);
    assert!(get("field").optional);
    assert_eq!(get("freqs").ty, ParamTy::Nums);
    assert_eq!(get("max_freq").ty, ParamTy::Num);
    assert_eq!(get("freq_steps").default, json!(20));
    assert_eq!(get("freq_steps").min, Some(1.0));
    assert_eq!(get("method").ty, ParamTy::Choice);
    assert_eq!(get("method").choices, ["auto", "interp", "direct", "fft"]);
    assert_eq!(get("each_wave").ty, ParamTy::Flag);
    assert!(get("max_freq").doc.starts_with("Upper limit"));
    let rms = a.get("rms").unwrap().params();
    assert!(rms
        .iter()
        .any(|p| p.name == "reference" && p.choices == ["centroid", "chief"]));
    let g = a.get("ghost").unwrap().params();
    assert_eq!(
        g.iter().find(|p| p.name == "coatings").unwrap().ty,
        ParamTy::Paths
    );
    assert_eq!(
        g.iter().find(|p| p.name == "out").unwrap().ty,
        ParamTy::Path
    );
    // 面（番号か名前）: 省けないもの・省けるもの
    let first = g.iter().find(|p| p.name == "first").unwrap();
    assert_eq!((first.ty, first.optional), (ParamTy::Surface, false));
    assert_eq!(first.default, json!(1));
    let last = g.iter().find(|p| p.name == "last").unwrap();
    assert_eq!((last.ty, last.optional), (ParamTy::Surface, true));
}

fn a0() -> lensbench_core::System {
    system("A0")
}

fn system(name: &str) -> lensbench_core::System {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    lensbench_formats::zmx::load_with(&root.join(format!("tests/refs/{name}/system.zmx")), &opt)
        .unwrap()
}

/// 同梱の解析はどれも既定の設定（周波数の要るものは周波数だけ足す）で動き、結果は core の関数と同じ値
#[test]
fn every_builtin_runs_with_defaults() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    for a in Analyses::builtin().iter() {
        let name = a.meta().name;
        let p = match name {
            "mtf-focus" => json!({ "freqs": [10.0, 20.0], "points": 3 }),
            "mtf-field" => json!({ "freqs": [10.0, 20.0], "points": 3 }),
            "mtf-map" => json!({ "freqs": [10.0, 20.0], "nx": 3, "ny": 2 }),
            "rms-map" => json!({ "nx": 3, "ny": 2 }),
            "iris-table" => json!({ "points": 3, "f_numbers": [4.0, 8.0] }),
            "surface-mtf" => json!({ "field": 1, "pupil": 16 }),
            "psf" => json!({ "field": 1, "image": 32 }),
            "color-psf" => json!({ "cells": 8 }),
            "color-focus" => json!({ "points": 5, "bands": 11 }),
            "bokeh" => json!({ "cells": 8, "rays": 2000 }),
            "camera-correction" => json!({ "points": 2, "freqs": [10.0] }),
            "huygens-mtf" => json!({ "field": 1, "image": 32, "freq_steps": 2 }),
            "encircled" | "line-spread" => json!({ "field": 1, "image": 32, "points": 11 }),
            "full-field-aberration" => json!({ "nx": 3, "ny": 3, "n": 16 }),
            _ => json!({}),
        };
        let r = a.run_json(&cx, &p);
        // ファイバ結合は有限物体の系だけ（下の fiber_coupling_runs_on_a_finite_object で確かめる）
        if name == "fiber-coupling" {
            assert!(r.unwrap_err().to_string().contains("finite"));
            continue;
        }
        let v = r.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(v.is_object(), "{name}");
        // 型のままの結果は公開した結果の型で、JSON は同じ。JSON から型へ読み直せる（Web 版の画面）
        let t = a.run_typed(&cx, &p).unwrap();
        assert_eq!(t.to_json().unwrap(), v, "{name}");
        fn back<T: serde::de::DeserializeOwned + serde::Serialize + 'static>(
            t: &lensbench_analysis::Typed,
            v: &serde_json::Value,
        ) {
            assert!(t.get::<T>().is_some(), "{}", t.name());
            let x: T =
                serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{}: {e}", t.name()));
            assert_eq!(&serde_json::to_value(&x).unwrap(), v, "{}", t.name());
        }
        use lensbench_analysis::defs::*;
        match name {
            "spot" => back::<SpotOut>(&t, &v),
            "wavefront" => back::<WavefrontOut>(&t, &v),
            "zernike" => back::<ZernikeOut>(&t, &v),
            "zernike-field" => back::<ZernikeFieldOut>(&t, &v),
            "cardinal" => back::<CardinalOut>(&t, &v),
            "prescription" => back::<PrescriptionOut>(&t, &v),
            "surface-data" => back::<SurfaceDataOut>(&t, &v),
            "ghost" => back::<GhostOut>(&t, &v),
            "rms" => back::<RmsOut>(&t, &v),
            "psf" => back::<PsfOut>(&t, &v),
            "mtf" | "huygens-mtf" => back::<MtfOut>(&t, &v),
            "mtf-focus" => back::<MtfFocusOut>(&t, &v),
            "mtf-field" => back::<MtfFieldOut>(&t, &v),
            "mtf-map" => back::<MtfMapOut>(&t, &v),
            "rms-map" => back::<RmsMapOut>(&t, &v),
            "iris-table" => back::<IrisTableOut>(&t, &v),
            "surface-mtf" => back::<SurfaceMtfOut>(&t, &v),
            "geo-mtf" => back::<GeoMtfOut>(&t, &v),
            "ray-fan" | "opd-fan" | "pupil-fan" => back::<FanOut>(&t, &v),
            "field-curvature" => back::<FieldCurvOut>(&t, &v),
            "longitudinal" => back::<LongOut>(&t, &v),
            "lateral-color" => back::<LatOut>(&t, &v),
            "focal-shift" => back::<ShiftOut>(&t, &v),
            "grid-distortion" => back::<GridOut>(&t, &v),
            "seidel" => back::<SeidelOut>(&t, &v),
            "footprint" => back::<FootprintOut>(&t, &v),
            "relative-illumination" => back::<RelIllumOut>(&t, &v),
            "vignetting" => back::<VignettingOut>(&t, &v),
            "gaussian-beam" => back::<GaussOut>(&t, &v),
            "fiber-coupling" => back::<FiberOut>(&t, &v),
            "coating-curve" => back::<CoatCurveOut>(&t, &v),
            "surface-map" => back::<SurfaceMapOut>(&t, &v),
            "surface-section" => back::<SurfaceSectionOut>(&t, &v),
            "sag-table" => back::<SagTableOut>(&t, &v),
            "color-psf" => back::<ColorPsfOut>(&t, &v),
            "color-focus" => back::<ColorFocusOut>(&t, &v),
            "bokeh" => back::<BokehOut>(&t, &v),
            "camera-correction" => back::<CameraCorrectionOut>(&t, &v),
            "encircled" => back::<EncircledOut>(&t, &v),
            "line-spread" => back::<LineSpreadOut>(&t, &v),
            "pol-pupil-map" => back::<PolPupilMapOut>(&t, &v),
            "transmission" => back::<TransmissionOut>(&t, &v),
            "transmission-fan" => back::<TransFanOut>(&t, &v),
            "pol-phase" => back::<PolPhaseOut>(&t, &v),
            "full-field-aberration" => back::<FullFieldOut>(&t, &v),
            "pol-ray-trace" => back::<PolRayTraceOut>(&t, &v),
            "dispersion" => back::<DispersionOut>(&t, &v),
            "curvature-centers" => back::<CentersOut>(&t, &v),
            n => panic!("no result type listed for {n}"),
        }
    }
    let v = Analyses::builtin()
        .get("spot")
        .unwrap()
        .run_json(&cx, &json!({ "field": 2, "wave": 1 }))
        .unwrap();
    let sp = lensbench_analysis::analysis::spot(
        &s,
        lensbench_core::FieldSel::Index(1),
        Waves::One(0),
        6,
    )
    .unwrap();
    assert_eq!(
        v["spot"][0]["rms_centroid"].as_f64().unwrap().to_bits(),
        sp.rms_centroid.to_bits()
    );
    assert_eq!(v["spot"][0]["field"], json!(2));
}

#[test]
fn unknown_keys_and_types_are_errors() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin().get("spot").unwrap();
    let e = a
        .run_json(&cx, &json!({ "ringz": 3 }))
        .unwrap_err()
        .to_string();
    assert!(e.contains("ringz"), "{e}");
    let e = a
        .run_json(&cx, &json!({ "rings": "x" }))
        .unwrap_err()
        .to_string();
    assert!(e.contains("settings of spot"), "{e}");
}

/// 設定 polarization（膜・偏光の振幅）は psf・mtf・huygens-mtf で使え、膜のないガラスの系では値が少し変わる
#[test]
fn polarization_option_changes_the_pupil_amplitude() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    for (name, p) in [
        ("psf", json!({ "field": 1, "image": 32 })),
        ("mtf", json!({ "field": 1, "freqs": [20.0, 40.0] })),
        (
            "huygens-mtf",
            json!({ "field": 1, "image": 32, "freqs": [20.0] }),
        ),
    ] {
        let off = a.get(name).unwrap().run_json(&cx, &p).unwrap();
        let mut q = p.clone();
        q["polarization"] = json!(true);
        let on = a.get(name).unwrap().run_json(&cx, &q).unwrap();
        assert_ne!(off, on, "{name}");
        let pick = |v: &serde_json::Value| -> f64 {
            match name {
                "psf" => v["psf"][16 * 32 + 16]["i"].as_f64().unwrap(),
                _ => v["mtf"][0]["tangential"][0].as_f64().unwrap(),
            }
        };
        let (x, y) = (pick(&off), pick(&on));
        assert!(
            y.is_finite() && (x - y).abs() < 0.05 * x.abs().max(1e-3),
            "{name} {x} {y}"
        );
    }
}

/// 視野が軸上だけの系: 相対照度・ケラレ図・グリッド歪曲は「軸外の視野が要る」と返す（横軸の視野の値に意味が無い）。
/// 長方形の正規化で振る向きに視野が無いときも同じ
#[test]
fn field_sweeps_need_a_field_off_the_axis() {
    let mut s = a0();
    s.edit(|p| {
        for f in p.fields.iter_mut() {
            f.x = 0.0;
            f.y = 0.0;
        }
        Ok(())
    })
    .unwrap();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    for name in ["relative-illumination", "vignetting", "grid-distortion"] {
        let a = Analyses::builtin().get(name).unwrap();
        let e = a.run_json(&cx, &json!({})).unwrap_err().to_string();
        assert!(e.contains("needs a field off the axis"), "{name}: {e}");
    }
    // 視野が y だけ: 長方形の正規化で x に振ると視野が無い。半径の正規化なら x にも振れる
    let mut s = a0();
    s.edit(|p| {
        p.field_norm = lensbench_core::system::FieldNorm::Rect;
        for f in p.fields.iter_mut() {
            f.x = 0.0;
        }
        Ok(())
    })
    .unwrap();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin().get("relative-illumination").unwrap();
    assert!(a
        .run_json(&cx, &json!({ "axis": "x", "points": 3 }))
        .is_err());
    assert!(a
        .run_json(&cx, &json!({ "axis": "y", "points": 3 }))
        .is_ok());
    s.edit(|p| {
        p.field_norm = lensbench_core::system::FieldNorm::Radial;
        Ok(())
    })
    .unwrap();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    assert!(a
        .run_json(&cx, &json!({ "axis": "x", "points": 3 }))
        .is_ok());
}

/// 膜を使う解析（polarization の psf・mtf・huygens-mtf・相対照度、ghost）は、系の膜の注意（登録した一覧の膜が膜ファイルの
/// 同じ名前の膜より先に使われた、など）を結果の warnings に載せる。polarization なしでは載せない
#[test]
fn coating_analyses_carry_the_coating_notes() {
    use lensbench_core::usercoating::CoatingSet;
    let mut s = a0();
    let d = std::env::temp_dir().join(format!("lensbench-coatnotes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("COATING.DAT"),
        "MATE MGF2X\n0.4 1.38 0\n0.8 1.38 0\nCOAT EXT_AR\nMGF2X 0.1\n",
    )
    .unwrap();
    s.edit_raw(|p| {
        p.surfaces[1].coat = "EXT_AR".into();
        p.coating_file = Some(d.join("COATING.DAT"));
        Ok(())
    })
    .unwrap();
    let mut e = lensbench_core::ext::Ext::default();
    e.add_coating_catalog(
        "EXAMPLE",
        CoatingSet::parse_dat("MATE MGF2X\n0.4 1.38 0\n0.8 1.38 0\nCOAT EXT_AR\nMGF2X 0.25\n")
            .unwrap(),
    );
    lensbench_core::ext::with(std::sync::Arc::new(e), || {
        let cx = lensbench_analysis::registry::Cx::new(&s);
        let a = Analyses::builtin();
        let noted = |v: &serde_json::Value| {
            v["warnings"].as_array().is_some_and(|w| {
                w.iter().any(|x| {
                    x.as_str()
                        .is_some_and(|x| x.starts_with("coating EXT_AR:") && x.contains("EXAMPLE"))
                })
            })
        };
        for (name, p) in [
            ("psf", json!({ "field": 1, "image": 32 })),
            ("mtf", json!({ "field": 1, "freqs": [20.0] })),
            (
                "huygens-mtf",
                json!({ "field": 1, "image": 32, "freqs": [20.0] }),
            ),
            ("relative-illumination", json!({ "points": 3 })),
        ] {
            let off = a.get(name).unwrap().run_json(&cx, &p).unwrap();
            assert!(!noted(&off), "{name}: {off}");
            let mut q = p.clone();
            q["polarization"] = json!(true);
            let on = a.get(name).unwrap().run_json(&cx, &q).unwrap();
            assert!(noted(&on), "{name}: {}", on["warnings"]);
        }
        let g = a.get("ghost").unwrap().run_json(&cx, &json!({})).unwrap();
        assert!(noted(&g), "{}", g["warnings"]);
    });
}

/// 偏光の解析は、設定に偏光を書かなければ系の入射偏光で計算し、何で計算したかを結果に書く。1 つの偏光でしか
/// 求まらない解析は、系が偏光なしなら y の直線偏光
#[test]
fn polarization_analyses_follow_the_system() {
    let base = a0();
    let mut x = base.clone();
    x.edit(|p| {
        p.input_pol = lensbench_core::system::InputPolarization {
            unpolarized: false,
            jx: 1.0,
            jy: 0.0,
            ..Default::default()
        };
        Ok(())
    })
    .unwrap();
    let a = Analyses::builtin();
    let run = |s: &lensbench_core::System, name: &str, p: serde_json::Value| {
        let cx = lensbench_analysis::registry::Cx::new(s);
        a.get(name).unwrap().run_json(&cx, &p)
    };
    let with = |p: &serde_json::Value, q: serde_json::Value| {
        let mut p = p.clone();
        let o = q.as_object().unwrap().clone();
        p.as_object_mut().unwrap().extend(o);
        p
    };
    let (jx, jy) = (json!({"jx": 1.0, "jy": 0.0}), json!({"jx": 0.0, "jy": 1.0}));
    // 結果の、何で計算したかを除いた分
    let (values, from) = (
        |mut v: serde_json::Value| {
            v.as_object_mut().unwrap().remove("input");
            v
        },
        |v: &serde_json::Value| v["input"]["from"].as_str().unwrap().to_owned(),
    );
    for (name, p, one) in [
        ("transmission", json!({"sampling": 8}), false),
        ("transmission-fan", json!({"points": 4}), false),
        ("pol-pupil-map", json!({"field": 2, "sampling": 5}), true),
        ("pol-phase", json!({"field": 2, "points": 4}), true),
        ("pol-ray-trace", json!({"hy": 1.0, "px": 0.5}), true),
    ] {
        let sys = run(&x, name, p.clone()).unwrap();
        let set = run(&base, name, with(&p, jx.clone())).unwrap();
        assert_eq!(
            (from(&sys), from(&set)),
            ("system".into(), "settings".into())
        );
        assert_eq!(values(sys.clone()), values(set), "{name}");
        // 設定に書いた偏光が先
        let y = run(&x, name, with(&p, jy.clone())).unwrap();
        assert_ne!(values(y.clone()), values(sys), "{name}");
        let def = run(&base, name, p.clone()).unwrap();
        if one {
            assert_eq!(from(&def), "assumed", "{name}");
            assert_eq!(values(def), values(y), "{name}");
            continue;
        }
        assert_eq!(def["input"]["unpolarized"], true, "{name}");
        assert_ne!(values(def.clone()), values(y), "{name}");
        let un = run(&x, name, with(&p, json!({"unpolarized": true}))).unwrap();
        assert_eq!(values(un), values(def), "{name}");
        // 偏光なしと Jones ベクトルは一緒に書けない
        let both = with(&p, json!({"unpolarized": true, "jx": 1.0}));
        let e = run(&base, name, both).unwrap_err().to_string();
        assert!(e.contains("unpolarized light has no jx"), "{e}");
    }
    let e = run(&base, "transmission", json!({"jy": 0.0})).unwrap_err();
    assert!(e.to_string().contains("must not be zero"), "{e}");
}

/// 系の入射偏光（input_pol）は polarization の解析に入る: x と y の直線偏光で値が違い、偏光なしは既定と同じ。
/// 相対照度の透過率も同じ
#[test]
fn system_input_polarization_is_used() {
    let base = a0();
    let with = |unpolarized: bool, jx: f64, jy: f64| {
        let mut s = base.clone();
        s.edit(|p| {
            p.input_pol = lensbench_core::system::InputPolarization {
                unpolarized,
                jx,
                jy,
                ..Default::default()
            };
            Ok(())
        })
        .unwrap();
        s
    };
    let a = Analyses::builtin();
    let run = |s: &lensbench_core::System, name: &str, p: serde_json::Value| {
        let cx = lensbench_analysis::registry::Cx::new(s);
        a.get(name).unwrap().run_json(&cx, &p).unwrap()
    };
    for (name, p) in [
        (
            "mtf",
            json!({ "field": 2, "freqs": [20.0, 40.0], "polarization": true }),
        ),
        (
            "relative-illumination",
            json!({ "points": 3, "polarization": true }),
        ),
    ] {
        let def = run(&base, name, p.clone());
        // 偏光なしの印があれば振幅は使わない
        assert_eq!(run(&with(true, 1.0, 0.0), name, p.clone()), def, "{name}");
        let x = run(&with(false, 1.0, 0.0), name, p.clone());
        let y = run(&with(false, 0.0, 2.0), name, p.clone());
        assert_ne!(x, y, "{name}");
        assert_ne!(x, def, "{name}");
    }
    // 振幅が両方 0 は誤り
    let e = a
        .get("mtf")
        .unwrap()
        .run_json(
            &lensbench_analysis::registry::Cx::new(&with(false, 0.0, 0.0)),
            &json!({ "field": 2, "polarization": true }),
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("must not be zero"), "{e}");
}

/// mtf-focus・mtf-field の method geometric・huygens: ずらし 0（視野 0 の点）の値は geo-mtf・huygens-mtf と同じ
#[test]
fn focus_and_field_mtf_by_method() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    let run = |n: &str, p: serde_json::Value| a.get(n).unwrap().run_json(&cx, &p).unwrap();
    for (m, single, key, extra) in [
        (
            "geometric",
            "geo-mtf",
            "geometric_mtf",
            json!({ "diff_limit": true }),
        ),
        ("huygens", "huygens-mtf", "mtf", json!({ "image": 32 })),
    ] {
        let mut p =
            json!({ "field": 1, "wave": 2, "freqs": [10.0, 30.0], "points": 3, "method": m });
        let mut q = json!({ "field": 1, "wave": 2, "freqs": [10.0, 30.0] });
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
            q[k] = v.clone();
        }
        let tf = run("mtf-focus", p.clone());
        let one = run(single, q);
        let rows = tf["through_focus"].as_array().unwrap();
        for (k, f) in [10.0, 30.0].iter().enumerate() {
            let r = rows
                .iter()
                .find(|r| r["freq"] == json!(f) && r["dz"].as_f64().unwrap().abs() < 1e-15)
                .unwrap();
            let t = one[key][0]["tangential"][k].as_f64().unwrap();
            assert!(
                (r["tangential"].as_f64().unwrap() - t).abs() < 1e-12,
                "{m} {f}"
            );
        }
        p.as_object_mut().unwrap().remove("field");
        let fm = run("mtf-field", p);
        let r0 = &fm["field_mtf"][0];
        assert_eq!(r0["h"], json!(0.0));
        let t = one[key][0]["tangential"][0].as_f64().unwrap();
        assert!((r0["tangential"].as_f64().unwrap() - t).abs() < 1e-9, "{m}");
    }
    let e = a
        .get("mtf-focus")
        .unwrap()
        .run_json(&cx, &json!({ "freqs": [10.0], "diff_limit": true }))
        .unwrap_err();
    assert!(e.to_string().contains("diff_limit"), "{e}");
}

/// encircled: 割合は 0 から増え、幾何は最後に 1。回折の円は回折限界より下（ストレール比 < 1 の系）で、大きくなると 1 に近づく。
/// 形の順（円 ≤ 正方形 ≤ 帯）。airy は幾何の割合 × エアリー像の割合
#[test]
fn encircled_curves() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin().get("encircled").unwrap();
    let run = |p: serde_json::Value| a.run_typed(&cx, &p).unwrap();
    let get = |t: &lensbench_analysis::Typed| {
        t.get::<lensbench_analysis::defs::EncircledOut>()
            .unwrap()
            .clone()
    };
    let g = get(&run(
        json!({ "field": 2, "method": "geometric", "points": 21 }),
    ));
    let c = &g.curves[0];
    assert_eq!(c.size.len(), 21);
    assert_eq!(c.fraction[0], 0.0);
    assert!((c.fraction[20] - 1.0).abs() < 1e-12, "{:?}", c.fraction);
    assert!(c.fraction.windows(2).all(|w| w[1] >= w[0]));
    let d = get(&run(
        json!({ "field": 1, "diff_limit": true, "points": 41 }),
    ));
    let c = &d.curves[0];
    let dl = c.diff_limit.as_ref().unwrap();
    assert!(c.fraction.windows(2).all(|w| w[1] >= w[0] - 1e-12));
    // 回折限界の曲線はエアリー像（1 波長なら airy_energy そのもの）
    for (k, (&f, &l)) in c.fraction.iter().zip(dl).enumerate().skip(1) {
        assert!(f <= l + 0.02, "{k}: {f} {l}");
    }
    let max = *c.size.last().unwrap();
    let at = |shape: &str| {
        let r = get(&run(
            json!({ "field": 1, "shape": shape, "max": max / 2.0, "points": 3 }),
        ));
        r.curves[0].fraction[1]
    };
    let (ci, sq, x) = (at("circle"), at("square"), at("x"));
    assert!(ci < sq && sq < x, "{ci} {sq} {x}");
    let air = get(&run(
        json!({ "field": 2, "method": "geometric", "airy": true, "points": 21 }),
    ));
    for (a, g) in air.curves[0].fraction.iter().zip(&g.curves[0].fraction) {
        assert!(*a <= g + 1e-12);
    }
    assert!(a.run_json(&cx, &json!({ "airy": true })).is_err());
}

/// line-spread: 縁像は増えて 0 から 1 へ、線像の積分は縁像の増え方と同じ（台形則で）。x・y の両方
#[test]
fn line_spread_matches_edge_spread() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin().get("line-spread").unwrap();
    for m in ["fft", "geometric"] {
        let t = a
            .run_typed(&cx, &json!({ "field": 2, "method": m, "points": 201 }))
            .unwrap();
        let r = &t
            .get::<lensbench_analysis::defs::LineSpreadOut>()
            .unwrap()
            .rows[0];
        for (l, e) in [(&r.lsf_x, &r.esf_x), (&r.lsf_y, &r.esf_y)] {
            assert!(e.windows(2).all(|w| w[1] >= w[0] - 1e-12), "{m}");
            assert!(e[0] < 0.05 && e[200] > 0.95, "{m}: {} {}", e[0], e[200]);
            let x = &r.position;
            let int: f64 = (0..200)
                .map(|k| (l[k] + l[k + 1]) / 2.0 * (x[k + 1] - x[k]))
                .sum();
            assert!(
                (int - (e[200] - e[0])).abs() < 0.03,
                "{m}: {int} {}",
                e[200] - e[0]
            );
        }
    }
}

/// psf・mtf・huygens-mtf は視野 × 波長ごとに進み具合（段の名前は解析の名前）を知らせ、最後は全部終わった数になる。
/// 結果には使った瞳の標本の数が入る
#[test]
fn sampled_analyses_report_steps_and_pupil() {
    use lensbench_core::par::{self, Event};
    use std::sync::{Arc, Mutex};
    let s = a0();
    let a = Analyses::builtin();
    let nw = s.wavelengths.len();
    for (name, p, total) in [
        ("psf", json!({ "image": 32 }), s.fields.len() * nw),
        ("mtf", json!({ "field": 2 }), nw),
        ("mtf", json!({ "field": 2, "wave": 1 }), 1),
        (
            "huygens-mtf",
            json!({ "field": 1, "image": 32, "freq_steps": 2 }),
            nw,
        ),
    ] {
        let seen: Arc<Mutex<Vec<(usize, usize)>>> = Arc::default();
        let w = seen.clone();
        let rx: par::ProgressFn = Arc::new(move |e: &Event| {
            if let Event::Count(c) = e {
                assert_eq!(c.stage, name);
                assert!(c.eta.is_some_and(|t| t >= 0.0));
                w.lock().unwrap().push((c.done, c.total));
            }
        });
        let v = par::with_threads(Some(3), || {
            let cx = lensbench_analysis::registry::Cx::new(&s);
            par::with_progress(Some(rx), || a.get(name).unwrap().run_json(&cx, &p))
        })
        .unwrap();
        let seen = seen.lock().unwrap();
        let last = seen.iter().max().copied().unwrap();
        // 自動の格子で求め直すと全体が増える
        assert!(last.0 == last.1 && last.1 >= total, "{name} {p}: {seen:?}");
        let used: Vec<u64> = match name {
            "psf" => v["sampling"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["pupil"].as_u64().unwrap())
                .collect(),
            _ => v["mtf"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["pupil"].as_u64().unwrap())
                .collect(),
        };
        assert!(!used.is_empty() && used.iter().all(|&n| n > 0), "{name}");
    }
    // 受け手が無ければ数えない（何も起きない）
    let cx = lensbench_analysis::registry::Cx::new(&s);
    a.get("mtf")
        .unwrap()
        .run_json(&cx, &json!({ "field": 2 }))
        .unwrap();
}

/// 重い標本化の注意: 自動で、選んだ数がしきい値以上のときだけ、最大の視野（同じなら番号の小さい方）を 1 行で
#[test]
fn heavy_sampling_note() {
    use lensbench_analysis::defs::heavy_note;
    let used = [(0, 900), (1, 1300), (2, 1300), (3, 800)];
    let n = heavy_note(true, &used, 1024, "pupil").unwrap();
    assert!(
        n.contains("up to 1300 at field 2") && n.contains("smaller pupil"),
        "{n}"
    );
    assert!(heavy_note(false, &used, 1024, "pupil").is_none());
    assert!(heavy_note(true, &used, 2048, "pupil").is_none());
    assert!(heavy_note(true, &[], 1, "n").is_none());
}

/// mtf-map・rms-map: 格子の中心（視野 0）の値は mtf-field・rms の視野 0 と同じ。x・y は中心 0 の等間隔、地図は行 y・列 x
#[test]
fn maps_match_field_sweeps_at_center() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    let run = |n: &str, p: serde_json::Value| a.get(n).unwrap().run_json(&cx, &p).unwrap();
    let m = run(
        "mtf-map",
        json!({ "freqs": [20.0], "nx": 3, "ny": 5, "width_x": 2.0, "width_y": 4.0 }),
    );
    let x: Vec<f64> = serde_json::from_value(m["x"].clone()).unwrap();
    let y: Vec<f64> = serde_json::from_value(m["y"].clone()).unwrap();
    assert_eq!(x, vec![-1.0, 0.0, 1.0]);
    assert_eq!(y.len(), 5);
    assert!((y[0] + 2.0).abs() < 1e-12 && y[2].abs() < 1e-12);
    let t = &m["maps"][0]["tangential"];
    assert_eq!(t.as_array().unwrap().len(), 5);
    let f = run("mtf-field", json!({ "freqs": [20.0], "points": 2 }));
    let f0 = f["field_mtf"][0]["tangential"].as_f64().unwrap();
    assert!((t[2][1].as_f64().unwrap() - f0).abs() < 1e-12, "{t} {f0}");
    // 上下の対称（A0 は回転対称）
    let (lo, hi) = (t[0][1].as_f64().unwrap(), t[4][1].as_f64().unwrap());
    assert!((lo - hi).abs() < 1e-6, "{lo} {hi}");
    let r = run("rms-map", json!({ "nx": 1, "ny": 3, "width_y": 4.0 }));
    let q = run("rms", json!({ "points": 2 }));
    let (a0, b0) = (
        r["spot"][1][0].as_f64().unwrap(),
        q["rms"][0]["spot"].as_f64().unwrap(),
    );
    assert!((a0 - b0).abs() < 1e-12, "{a0} {b0}");
    assert_eq!(r["x"], json!([0.0]));
    let e = a
        .get("mtf-map")
        .unwrap()
        .run_json(&cx, &json!({ "freqs": [20.0], "width_x": -1.0 }))
        .unwrap_err();
    assert!(e.to_string().contains("width"), "{e}");
}

/// mtf-focus の polarization: ずらし 0 は mtf の polarization と同じ。mtf-field の -y は回転対称の A0 で y と同じ。
/// surface-mtf: 0 周波数は 1、軸上の x の断面は mtf の球欠と同じ（格子の点の周波数で）
#[test]
fn polarization_minus_axis_and_surface_mtf() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    let run = |n: &str, p: serde_json::Value| a.get(n).unwrap().run_json(&cx, &p).unwrap();
    let tf = run(
        "mtf-focus",
        json!({ "field": 2, "freqs": [20.0], "points": 1, "polarization": true }),
    );
    let m = run(
        "mtf",
        json!({ "field": 2, "freqs": [20.0], "polarization": true }),
    );
    let (a1, b1) = (
        tf["through_focus"][0]["tangential"].as_f64().unwrap(),
        m["mtf"][0]["tangential"][0].as_f64().unwrap(),
    );
    assert!((a1 - b1).abs() < 1e-9, "{a1} {b1}");
    let plain = run(
        "mtf-focus",
        json!({ "field": 2, "freqs": [20.0], "points": 1 }),
    );
    let c1 = plain["through_focus"][0]["tangential"].as_f64().unwrap();
    assert!(
        (a1 - c1).abs() > 1e-6,
        "polarization changed nothing {a1} {c1}"
    );
    // geometric の polarization: ずらし 0 は geo-mtf の polarization と同じで、偏光なしとは違う
    let gtf = run(
        "mtf-focus",
        json!({ "field": 3, "freqs": [20.0], "points": 1, "method": "geometric", "polarization": true }),
    );
    let gm = run(
        "geo-mtf",
        json!({ "field": 3, "freqs": [20.0], "polarization": true }),
    );
    let g0 = run("geo-mtf", json!({ "field": 3, "freqs": [20.0] }));
    let (a1, b1, c1) = (
        gtf["through_focus"][0]["tangential"].as_f64().unwrap(),
        gm["geometric_mtf"][0]["tangential"][0].as_f64().unwrap(),
        g0["geometric_mtf"][0]["tangential"][0].as_f64().unwrap(),
    );
    assert!((a1 - b1).abs() < 1e-9, "{a1} {b1}");
    assert!(
        (b1 - c1).abs() > 1e-6,
        "polarization changed nothing {b1} {c1}"
    );
    let up = run("mtf-field", json!({ "freqs": [20.0], "points": 3 }));
    let dn = run(
        "mtf-field",
        json!({ "freqs": [20.0], "points": 3, "axis": "-y" }),
    );
    for k in 0..3 {
        let (u, d) = (&up["field_mtf"][k], &dn["field_mtf"][k]);
        assert!(
            (u["tangential"].as_f64().unwrap() - d["tangential"].as_f64().unwrap()).abs() < 1e-9
        );
        assert!(
            (u["field_value"].as_f64().unwrap() + d["field_value"].as_f64().unwrap()).abs() < 1e-12
        );
    }
    let sm = run("surface-mtf", json!({ "field": 1, "pupil": 64 }));
    let sf = &sm["surfaces"][0];
    let fx: Vec<f64> = serde_json::from_value(sf["fx"].clone()).unwrap();
    let fy: Vec<f64> = serde_json::from_value(sf["fy"].clone()).unwrap();
    let (cx0, cy0) = (
        fx.iter().position(|&f| f == 0.0).unwrap(),
        fy.iter().position(|&f| f == 0.0).unwrap(),
    );
    let v = &sf["values"];
    assert!((v[cy0][cx0].as_f64().unwrap() - 1.0).abs() < 1e-12);
    let f = fx[cx0 + 5];
    let m = run("mtf", json!({ "field": 1, "freqs": [f] }));
    let (sv, mv) = (
        v[cy0][cx0 + 5].as_f64().unwrap(),
        m["mtf"][0]["sagittal"][0].as_f64().unwrap(),
    );
    assert!((sv - mv).abs() < 5e-3, "{sv} {mv} at {f}");
    let cut = run(
        "surface-mtf",
        json!({ "field": 1, "pupil": 64, "max_freq": f }),
    );
    assert_eq!(cut["surfaces"][0]["fx"].as_array().unwrap().len(), 11);
    // 位相: 既定は度、phase_unit rad で前と同じラジアン（y の視野の子午はコマで位相が付く）
    let ph = |u: &str| {
        run(
            "surface-mtf",
            json!({ "field": 3, "pupil": 16, "part": "phase", "phase_unit": u }),
        )
    };
    let (d, r) = (ph("deg"), ph("rad"));
    assert_eq!(
        (&d["phase_unit"], &r["phase_unit"]),
        (&json!("deg"), &json!("rad"))
    );
    assert!(sm.get("phase_unit").is_none());
    let flat = |v: &serde_json::Value| -> Vec<f64> {
        let g: Vec<Vec<f64>> = serde_json::from_value(v["surfaces"][0]["values"].clone()).unwrap();
        g.concat()
    };
    let (d, r) = (flat(&d), flat(&r));
    assert!(r.iter().any(|v| v.abs() > 1e-3));
    for (d, r) in d.iter().zip(&r) {
        assert!((d - r.to_degrees()).abs() < 1e-9, "{d} {r}");
    }
}

/// encircled・line-spread の自動の格子: 既定の PSF の格子からはみ出す大きな焦点ずれ（A0 を 3 mm）でも、細かい格子が PSF を覆う
/// （格子の外の光の注意が出ず、包囲エネルギーは最後にほぼ 1、縁像は 0 から 1 へ）
#[test]
fn auto_grid_covers_a_wide_psf() {
    let s = lensbench_analysis::sweep::defocus(&a0(), 3.0).unwrap();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    let e = a
        .get("encircled")
        .unwrap()
        .run_typed(&cx, &json!({ "field": 1, "wave": 1 }))
        .unwrap();
    let e = e.get::<lensbench_analysis::defs::EncircledOut>().unwrap();
    assert!(
        e.warnings.iter().all(|w| !w.contains("does not cover")),
        "{:?}",
        e.warnings
    );
    let last = *e.curves[0].fraction.last().unwrap();
    assert!(last > 0.98, "{last}");
    // 回折限界つき: 回折限界の格子は狭いまま（瞳の標本の周期の中）で、外は裾で延ばす。増えて 1 以下、最後は曲線以上
    let e = a
        .get("encircled")
        .unwrap()
        .run_typed(&cx, &json!({ "field": 1, "wave": 1, "diff_limit": true }))
        .unwrap();
    let c = &e
        .get::<lensbench_analysis::defs::EncircledOut>()
        .unwrap()
        .curves[0];
    let dl = c.diff_limit.as_ref().unwrap();
    assert!(dl.windows(2).all(|w| w[1] >= w[0] - 1e-12), "{dl:?}");
    let (l, f) = (*dl.last().unwrap(), *c.fraction.last().unwrap());
    assert!(l <= 1.0 && l >= f - 1e-3, "{l} {f}");
    let l = a
        .get("line-spread")
        .unwrap()
        .run_typed(&cx, &json!({ "field": 1, "wave": 1 }))
        .unwrap();
    let l = l.get::<lensbench_analysis::defs::LineSpreadOut>().unwrap();
    assert!(
        l.warnings.iter().all(|w| !w.contains("does not cover")),
        "{:?}",
        l.warnings
    );
    let r = &l.rows[0];
    assert!(
        r.esf_x[0] < 0.02 && *r.esf_x.last().unwrap() > 0.98,
        "{:?}",
        r.esf_x
    );
}

/// encircled・line-spread の huygens: 自動の格子に上限 256 を超える瞳の格子が要る視野（回折よりずっと広いスポット）は、
/// 幾何のスポットで数えて注意を出す（瞳の格子を上限より大きくして何分もかけない）。値は method geometric と同じ
#[test]
fn huygens_too_wide_spot_counts_geometric() {
    let s = lensbench_analysis::sweep::defocus(&a0(), 20.0).unwrap();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    for name in ["encircled", "line-spread"] {
        let run = |m: &str| {
            a.get(name)
                .unwrap()
                .run_json(&cx, &json!({ "field": 1, "wave": 1, "method": m }))
                .unwrap()
        };
        let (h, g) = (run("huygens"), run("geometric"));
        let w: Vec<String> = serde_json::from_value(h["warnings"].clone()).unwrap();
        assert!(
            w.iter().any(|w| w.contains("counts the geometric spot")),
            "{name} {w:?}"
        );
        let key = if name == "encircled" {
            "curves"
        } else {
            "rows"
        };
        assert_eq!(h[key], g[key], "{name}");
    }
}

/// fft の像の目盛りは参照球の上の位置で決める: 大きな焦点ずれ（A0 を 5 mm、スポットは回折の数十倍）で、
/// fft の包囲エネルギーの 50 %・80 % の半径が幾何と合う（光線の向きの差で決めると (R − δ) / R に縮んで 1 割ずれた）
#[test]
fn fft_scale_follows_the_reference_sphere() {
    let s = lensbench_analysis::sweep::defocus(&a0(), 5.0).unwrap();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    let radius = |m: &str, frac: f64| -> f64 {
        let e = a
            .get("encircled")
            .unwrap()
            .run_typed(&cx, &json!({ "field": 1, "wave": 2, "method": m }))
            .unwrap();
        let c = &e
            .get::<lensbench_analysis::defs::EncircledOut>()
            .unwrap()
            .curves[0];
        let k = c.fraction.iter().position(|&v| v >= frac).unwrap();
        c.size[k]
    };
    for frac in [0.5, 0.8] {
        let (f, g) = (radius("fft", frac), radius("geometric", frac));
        assert!((f / g - 1.0).abs() < 0.03, "{frac}: fft {f} geometric {g}");
    }
}

/// mtf・mtf-focus・mtf-field の part: 実部・虚部は絶対値と位相から決まり、軸上の回転対称な A0 は虚部 0。
/// mtf-focus のずらし 0・mtf-field の視野 0 は mtf と同じ値。huygens・geometric では誤り
#[test]
fn mtf_part_real_imaginary_phase() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    let run = |n: &str, p: serde_json::Value| a.get(n).unwrap().run_json(&cx, &p).unwrap();
    let col = |v: &serde_json::Value, k: &str| -> Vec<f64> {
        serde_json::from_value(v["mtf"][0][k].clone()).unwrap()
    };
    let freqs = json!([10.0, 30.0, 60.0]);
    for field in [1, 3] {
        let get = |part: &str| {
            run(
                "mtf",
                json!({ "field": field, "freqs": freqs, "part": part }),
            )
        };
        let (m, re, im, ph) = (get("modulus"), get("real"), get("imaginary"), get("phase"));
        let rad = run(
            "mtf",
            json!({ "field": field, "freqs": freqs, "part": "phase", "phase_unit": "rad" }),
        );
        assert_eq!(re["part"], "real");
        assert!(m.get("part").is_none());
        // 位相の単位は既定が度、出力に書くのは位相のときだけ
        assert_eq!(ph["phase_unit"], "deg");
        assert_eq!(rad["phase_unit"], "rad");
        assert!(re.get("phase_unit").is_none());
        for k in ["tangential", "sagittal"] {
            let rad = col(&rad, k);
            let (m, re, im, ph) = (col(&m, k), col(&re, k), col(&im, k), col(&ph, k));
            for i in 0..3 {
                assert!((re[i].hypot(im[i]) - m[i]).abs() < 1e-12, "{field} {k} {i}");
                assert!(
                    (im[i].atan2(re[i]) - rad[i]).abs() < 1e-12,
                    "{field} {k} {i}"
                );
                assert!(
                    (rad[i].to_degrees() - ph[i]).abs() < 1e-10,
                    "{field} {k} {i}"
                );
                if field == 1 || k == "sagittal" {
                    // 軸上と、y の視野の球欠（x の向き）は PSF が鏡映で対称なので OTF は実数
                    assert!(im[i].abs() < 1e-9, "{field} {k} {i}: {}", im[i]);
                }
            }
        }
        if field == 3 {
            // y の視野の子午はコマで位相が付く
            assert!(col(&im, "tangential").iter().any(|v| v.abs() > 1e-3));
        }
    }
    let tf = run(
        "mtf-focus",
        json!({ "field": 3, "freqs": [30.0], "points": 1, "part": "phase" }),
    );
    let m = run(
        "mtf",
        json!({ "field": 3, "freqs": [30.0], "part": "phase" }),
    );
    assert_eq!(tf["part"], "phase");
    let (a1, b1) = (
        tf["through_focus"][0]["tangential"].as_f64().unwrap(),
        m["mtf"][0]["tangential"][0].as_f64().unwrap(),
    );
    assert!((a1 - b1).abs() < 1e-9, "{a1} {b1}");
    let fm = run(
        "mtf-field",
        json!({ "freqs": [30.0], "points": 2, "part": "real" }),
    );
    let m = run(
        "mtf",
        json!({ "field": 1, "freqs": [30.0], "part": "real" }),
    );
    let (a1, b1) = (
        fm["field_mtf"][0]["sagittal"].as_f64().unwrap(),
        m["mtf"][0]["sagittal"][0].as_f64().unwrap(),
    );
    assert!((a1 - b1).abs() < 1e-9, "{a1} {b1}");
    for n in ["mtf-focus", "mtf-field"] {
        let e = a
            .get(n)
            .unwrap()
            .run_json(
                &cx,
                &json!({ "freqs": [20.0], "method": "geometric", "part": "real" }),
            )
            .unwrap_err();
        assert!(e.to_string().contains("part"), "{e}");
    }
}

/// surface-mtf の method huygens: 0 周波数は 1、軸上の x・y の断面は huygens-mtf の球欠・子午と同じ
/// （同じ PSF の DFT、格子の点の周波数で）。fft の設定との組合せは誤り
#[test]
fn huygens_surface_mtf() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    let run = |n: &str, p: serde_json::Value| a.get(n).unwrap().run_json(&cx, &p).unwrap();
    let sm = run(
        "surface-mtf",
        json!({ "field": 1, "wave": 2, "method": "huygens", "pupil": 32, "image": 64 }),
    );
    assert_eq!(sm["method"], "huygens");
    let sf = &sm["surfaces"][0];
    let fx: Vec<f64> = serde_json::from_value(sf["fx"].clone()).unwrap();
    let fy: Vec<f64> = serde_json::from_value(sf["fy"].clone()).unwrap();
    let (cx0, cy0) = (
        fx.iter().position(|&f| f == 0.0).unwrap(),
        fy.iter().position(|&f| f == 0.0).unwrap(),
    );
    let v = &sf["values"];
    assert!((v[cy0][cx0].as_f64().unwrap() - 1.0).abs() < 1e-12);
    let (f1, f2) = (fx[cx0 + 4], fy[cy0 + 4]);
    let h = run(
        "huygens-mtf",
        json!({ "field": 1, "wave": 2, "pupil": 32, "image": 64, "freqs": [f1, f2] }),
    );
    let sag = h["mtf"][0]["sagittal"][0].as_f64().unwrap();
    let tan = h["mtf"][0]["tangential"][1].as_f64().unwrap();
    let (sx, sy) = (
        v[cy0][cx0 + 4].as_f64().unwrap(),
        v[cy0 + 4][cx0].as_f64().unwrap(),
    );
    assert!((sx - sag).abs() < 1e-6, "{sx} {sag}");
    assert!((sy - tan).abs() < 1e-6, "{sy} {tan}");
    for p in [
        json!({ "method": "huygens", "plane": "chief" }),
        json!({ "image": 64 }),
        json!({ "method": "huygens", "pixel": -1.0 }),
    ] {
        assert!(
            a.get("surface-mtf").unwrap().run_json(&cx, &p).is_err(),
            "{p}"
        );
    }
}

/// rms・rms-map の polarization: 光線の重みが変わるので値が少し動く（膜の無い A0 でもフレネル損失が瞳で変わる）。
/// rms-map の中心は rms の視野 0 と同じ
#[test]
fn rms_polarization() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    let run = |n: &str, p: serde_json::Value| a.get(n).unwrap().run_json(&cx, &p).unwrap();
    let p1 = run("rms", json!({ "points": 3, "polarization": true }));
    let p0 = run("rms", json!({ "points": 3 }));
    let v = |r: &serde_json::Value, k: &str| r["rms"][2][k].as_f64().unwrap();
    for k in ["spot", "wfe"] {
        let (x, y) = (v(&p1, k), v(&p0, k));
        assert!(
            (x - y).abs() > 1e-9 && (x - y).abs() < 0.05 * y,
            "{k} {x} {y}"
        );
    }
    let m = run("rms-map", json!({ "nx": 1, "ny": 1, "polarization": true }));
    let (x, y) = (
        m["spot"][0][0].as_f64().unwrap(),
        p1["rms"][0]["spot"].as_f64().unwrap(),
    );
    assert!((x - y).abs() < 1e-12, "{x} {y}");
}

/// zernike の subaperture・vertex・image_at と full-field-aberration の設定の確かめ
#[test]
fn zernike_options_and_full_field_checks() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let run =
        |name: &str, p: serde_json::Value| Analyses::builtin().get(name).unwrap().run_json(&cx, &p);
    for bad in [
        json!({ "subaperture": [0.0, 0.0, 0.0] }),
        json!({ "subaperture": [0.0, 0.0, 1.5] }),
        json!({ "image_at": { "surface": 0 } }),
        json!({ "image_at": { "surface": 99 } }),
        json!({ "surface": 4 }),
    ] {
        assert!(run("zernike", bad.clone()).is_err(), "{bad}");
    }
    // 像面を選ぶのは選ばないのと同じ。部分開口の中心の基準でピストン（Z1）だけ変わる中心の部分開口は、半径 1 なら同じ
    let a = run("zernike", json!({ "field": 2, "terms": 11, "n": 16 })).unwrap();
    let img = s.image();
    let b = run(
        "zernike",
        json!({ "field": 2, "terms": 11, "n": 16, "image_at": { "surface": img } }),
    )
    .unwrap();
    let c = run(
        "zernike",
        json!({ "field": 2, "terms": 11, "n": 16, "subaperture": [0.0, 0.0, 1.0] }),
    )
    .unwrap();
    assert_eq!(a["zernike"], b["zernike"]);
    let (ca, cc) = (&a["zernike"][0]["coef"], &c["zernike"][0]["coef"]);
    for i in 0..11 {
        assert!(
            (ca[i].as_f64().unwrap() - cc[i].as_f64().unwrap()).abs() < 1e-12,
            "Z{}",
            i + 1
        );
    }
    for bad in [
        json!({ "aberration": "term" }),
        json!({ "aberration": "term", "term": 40 }),
        json!({ "terms": 3 }),
        json!({ "field": 9 }),
        json!({ "half_x": -1.0 }),
    ] {
        assert!(run("full-field-aberration", bad.clone()).is_err(), "{bad}");
    }
    let v = run(
        "full-field-aberration",
        json!({ "aberration": "astigmatism", "nx": 3, "ny": 3, "n": 16, "display": "average" }),
    )
    .unwrap();
    // average は全部の点が同じ大きさ・向き
    let m = v["value"][1][1].as_f64().unwrap();
    assert!((v["average"].as_f64().unwrap() - m).abs() < 1e-12);
    assert_eq!(v["terms"], json!([5, 6]));
}

/// fiber-coupling の解析は fiber_coupling と同じ値で、結果の型へ読み直せる（有限物体の 1:1 の理想レンズ）
#[test]
fn fiber_coupling_runs_on_a_finite_object() {
    let txt = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
        XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 1.55 1\nPWAV 1\n\
        SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 100\n\
        SURF 1\n  STOP\n  TYPE PARAXIAL\n  PARM 1 50\n  PARM 2 0\n  DISZ 100\n\
        SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = lensbench_formats::zmx::parse_text(txt).unwrap();
    let s = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    let f = a.get("fiber-coupling").unwrap();
    let p = json!({ "na_source": 0.02, "grid": 41 });
    let v = f.run_json(&cx, &p).unwrap();
    let c = lensbench_analysis::fiber::fiber_coupling(
        &s,
        0,
        &lensbench_analysis::fiber::FiberOpts {
            na_source: 0.02,
            na_receiver: 0.02,
            grid: 41,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(v["eta"].as_f64().unwrap().to_bits(), c.eta.to_bits());
    assert!(c.eta > 0.99, "{}", c.eta);
    let t = f.run_typed(&cx, &p).unwrap();
    assert!(t.get::<lensbench_analysis::defs::FiberOut>().is_some());
}

/// encircled・line-spread の fft: 自動の格子に上限 2048 を超える瞳の格子が要る視野（射出瞳の近くで焦点の大きくずれた
/// 系など、回折よりずっと広いスポット）は、瞳² の配列でメモリを使い切らずに幾何のスポットで数えて注意を出す
#[test]
fn fft_too_wide_spot_counts_geometric() {
    let s = lensbench_analysis::sweep::defocus(&a0(), 200.0).unwrap();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    for name in ["encircled", "line-spread"] {
        let run = |m: &str| {
            a.get(name)
                .unwrap()
                .run_json(&cx, &json!({ "field": 1, "wave": 1, "method": m }))
                .unwrap()
        };
        let (h, g) = (run("fft"), run("geometric"));
        let w: Vec<String> = serde_json::from_value(h["warnings"].clone()).unwrap();
        assert!(
            w.iter()
                .any(|w| w.contains("FFT PSF would need") && w.contains("(limit 2048)")),
            "{name} {w:?}"
        );
        let key = if name == "encircled" {
            "curves"
        } else {
            "rows"
        };
        assert_eq!(h[key], g[key], "{name}");
    }
}

/// 像空間が平行光の系（開口が 0）は、FFT の目盛りを参照球で決めても MTF・PSF・包囲エネルギーを誤りにする
/// （参照球の上の位置で決まる向きは、参照球の半径が有限なので平行光でも 0 にならない）
#[test]
fn collimated_image_space_is_not_supported() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/pop_refs/aperture/system.zmx"), &opt)
            .unwrap();
    assert!(!s.afocal);
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    for name in ["mtf", "psf", "surface-mtf", "encircled", "line-spread"] {
        let e = a
            .get(name)
            .unwrap()
            .run_json(&cx, &json!({ "field": 1 }))
            .unwrap_err();
        assert!(e.to_string().contains("afocal?"), "{name}: {e}");
    }
}

/// 自動の瞳の格子は、像の格子の幅から求める大きさがメモリの予算を超えるなら、使い切る前に符号 resource.memory の誤りにする
#[test]
fn psf_auto_pupil_needed_by_the_image_grid_is_bounded() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    let psf = |p: serde_json::Value| a.get("psf").unwrap().run_json(&cx, &p);
    let d0 = psf(json!({ "field": 1, "wave": 1 })).unwrap()["sampling"][0]["pixel"][0]
        .as_f64()
        .unwrap();
    let e = lensbench_core::mem::with_budget(Some(4 * lensbench_core::mem::GIB), || {
        psf(json!({ "field": 1, "wave": 1, "image": 128, "pixel": 100.0 * d0 })).unwrap_err()
    });
    assert_eq!(e.code(), lensbench_core::error::code::MEMORY, "{e}");
    assert!(
        e.to_string().contains("PSF pupil grid") && e.to_string().contains("limit 4.0 GB"),
        "{e}"
    );
}

/// 像の格子を大きく与えた psf は、結果の表（像の点ごとの行）の大きさも予算と比べ、求める前に符号 resource.memory の誤り
#[test]
fn psf_result_table_is_on_the_budget() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    let e = lensbench_core::mem::with_budget(Some(100 * lensbench_core::mem::MIB), || {
        a.get("psf")
            .unwrap()
            .run_json(
                &cx,
                &json!({ "field": 1, "wave": 1, "image": 1024, "pupil": 64 }),
            )
            .unwrap_err()
    });
    assert_eq!(e.code(), lensbench_core::error::code::MEMORY, "{e}");
    assert!(
        e.to_string().contains("PSF result table of 1048576 points"),
        "{e}"
    );
}

/// mtf の each_wave は図にも出る: 視野ごとのグラフに多色と全部の波長の線（値は結果の waves）。入れなければ 1 枚のまま
#[test]
fn mtf_figure_draws_each_wave() {
    use lensbench_analysis::figure::{FigureCx, Tone};
    let s = a0();
    let cx = lensbench_analysis::Cx::new(&s);
    let def = Analyses::builtin().get("mtf").unwrap();
    let run = |each: bool| {
        let p = json!({ "each_wave": each, "freq_steps": 4, "n": 32, "show_diff_limit": true });
        let t = def.run_typed(&cx, &p).unwrap();
        let f = def.figure(&t, &FigureCx::of(&s)).unwrap();
        (t, f)
    };
    let (_, plain) = run(false);
    assert_eq!(plain.views[0].panels.len(), 1);
    let (t, f) = run(true);
    let o: &lensbench_analysis::defs::MtfOut = t.get().unwrap();
    let v = &f.views[0];
    assert_eq!((f.views.len(), v.panels.len()), (1, s.fields.len()));
    for (p, r) in v.panels.iter().zip(&o.mtf) {
        assert!(p.title.is_some());
        // 回折限界・波長ごと・多色の、子午と球欠
        assert_eq!(p.series.len(), 2 * (s.wavelengths.len() + 2));
        let ys = |tone: Tone| -> Vec<Vec<f64>> {
            let of = p.series.iter().filter(|x| x.tone == tone);
            of.map(|x| x.points.iter().map(|q| q[1]).collect())
                .collect()
        };
        assert_eq!(ys(Tone::Ink), [r.tangential.clone(), r.sagittal.clone()]);
        let waves = r.waves.as_ref().unwrap();
        assert_eq!(waves.len(), s.wavelengths.len());
        for w in waves {
            assert_eq!(
                ys(Tone::Wave(w.wave)),
                [w.tangential.clone(), w.sagittal.clone()]
            );
        }
    }
    // 凡例: 線の種類 2・多色・波長・回折限界
    assert_eq!(v.key.len(), 4 + s.wavelengths.len());
}

/// spot の points は既定で出さず、図（--plot）は points から視野ごとの点の図。範囲は全部の視野で同じ
#[test]
fn spot_points_and_figure() {
    let s = a0();
    let cx = lensbench_analysis::Cx::new(&s);
    let def = Analyses::builtin().get("spot").unwrap();
    let plain = def.run_json(&cx, &json!({})).unwrap();
    assert!(plain["spot"][0].get("points").is_none());
    let mut p = serde_json::Map::new();
    def.figure_params(&mut p);
    let t = def.run_typed(&cx, &serde_json::Value::Object(p)).unwrap();
    let o: &lensbench_analysis::defs::SpotOut = t.get().unwrap();
    assert_eq!(o.spot.len(), s.fields.len());
    for r in &o.spot {
        assert_eq!(r.points.len(), s.wavelengths.len());
    }
    assert!(o.warnings.is_empty());
    let f = def
        .figure(&t, &lensbench_analysis::figure::FigureCx::of(&s))
        .unwrap();
    let v = &f.views[0];
    assert_eq!(v.panels.len(), s.fields.len());
    assert_eq!(v.key.len(), s.wavelengths.len());
    let r0 = v.panels[0].x.range;
    assert!(v
        .panels
        .iter()
        .all(|p| p.equal && p.x.range == r0 && p.y.range == r0));
    // 点の無い結果は図なし
    assert!(def
        .figure(
            &lensbench_analysis::Typed::json("spot", plain),
            &lensbench_analysis::figure::FigureCx::of(&s)
        )
        .is_none());
    // 光線が 1 本も届かない視野は、半径の代わりにそう書く
    let mut v = serde_json::to_value(o).unwrap();
    for w in v["spot"][1]["points"].as_array_mut().unwrap() {
        w["points"] = json!([]);
    }
    v["spot"][1]["rms_chief"] = serde_json::Value::Null;
    v["spot"][1]["geo"] = serde_json::Value::Null;
    let f = def
        .figure(
            &lensbench_analysis::Typed::json("spot", v),
            &lensbench_analysis::figure::FigureCx::of(&s),
        )
        .unwrap();
    let title = |k: usize| format!("{:?}", f.views[0].panels[k].title);
    assert!(title(0).contains("RMS ") && !title(1).contains("RMS "));
    assert!(title(1).contains("No rays reach the image"));
}

/// 図の点は値を求めた光線そのもの: 輪の数で本数が変わり、点の重心からの最大の距離が GEO。輪の数が上限を超えると
/// 図だけ上限の輪で描いて注意を出し、値は変えない
#[test]
fn spot_points_follow_rings() {
    let s = a0();
    let cx = lensbench_analysis::Cx::new(&s);
    let def = Analyses::builtin().get("spot").unwrap();
    let run = |p: serde_json::Value| -> lensbench_analysis::defs::SpotOut {
        serde_json::from_value(def.run_json(&cx, &p).unwrap()).unwrap()
    };
    let count = |o: &lensbench_analysis::defs::SpotOut, f: usize| -> usize {
        o.spot[f].points.iter().map(|w| w.points.len()).sum()
    };
    for rings in [2, 3, 8] {
        let o = run(json!({ "rings": rings, "points": true }));
        assert!(o.warnings.is_empty());
        for (f, r) in o.spot.iter().enumerate() {
            let y = &r.rays;
            assert_eq!(y.total, s.wavelengths.len() * rings * (4 * rings + 2));
            assert_eq!(
                count(&o, f),
                y.total - y.vignetted - y.missed - y.tir - y.evanescent - y.aim_failed
            );
            // 点は主波長の主光線から
            let c = [r.centroid[0] - r.chief[0], r.centroid[1] - r.chief[1]];
            let geo = r
                .points
                .iter()
                .flat_map(|w| &w.points)
                .map(|q| (q[0] - c[0]).hypot(q[1] - c[1]))
                .fold(0.0, f64::max);
            assert!((geo - r.geo).abs() < 1e-12, "{geo} {}", r.geo);
        }
    }
    let (o, plain) = (
        run(json!({ "rings": 40, "points": true })),
        run(json!({ "rings": 40 })),
    );
    let top = run(json!({ "rings": 32, "points": true }));
    assert_eq!(count(&o, 0), count(&top, 0));
    assert_eq!(o.warnings.len(), 1, "{:?}", o.warnings);
    assert!(top.warnings.is_empty() && plain.warnings.is_empty());
    for (a, b) in o.spot.iter().zip(&plain.spot) {
        assert_eq!((a.rms_centroid, a.geo), (b.rms_centroid, b.geo));
    }
}

/// スポットの図の見出しの RMS は、並べて出す GEO と同じく重心から（GUI のカードの値と同じ）。主光線からの値とは軸外で違う
#[test]
fn spot_figure_shows_the_rms_from_the_centroid() {
    let s = a0();
    let cx = lensbench_analysis::Cx::new(&s);
    let def = Analyses::builtin().get("spot").unwrap();
    let t = def.run_typed(&cx, &json!({ "points": true })).unwrap();
    let fig = def.figure(&t, &lensbench_analysis::figure::FigureCx::of(&s));
    let fig = fig.unwrap();
    let out: &lensbench_analysis::defs::SpotOut = t.get().unwrap();
    let r = &out.spot[2];
    let um = |x: f64| format!("{:.2}", x * 1e3);
    let title = fig.views[0].panels[2].title.as_ref().unwrap().english();
    assert!(um(r.rms_centroid) != um(r.rms_chief));
    assert!(
        title.contains(&format!("RMS radius {}", um(r.rms_centroid))),
        "{title}"
    );
    assert!(
        title.contains(&format!("GEO radius {}", um(r.geo))),
        "{title}"
    );
}

/// 最小スポットの位置: そこへずらした系の RMS（視野のウェイトつき）が書いた値になり、前後では大きい。ずらした系からもう
/// 一度求めても動かない。鏡が奇数枚でも、距離は光の進む向きに正で、厚みは面の表の符号
#[test]
fn best_focus_is_the_smallest_weighted_spot() {
    use lensbench_analysis::defs::{BestFocusOut, SpotOut};
    use lensbench_analysis::sweep::defocus;
    let run = |s: &lensbench_core::System, args: serde_json::Value| {
        let a = Analyses::builtin();
        let def = a.get("spot").unwrap();
        let t = def.run_typed(&lensbench_analysis::registry::Cx::new(s), &args)?;
        Ok::<SpotOut, lensbench_core::Error>(t.get::<SpotOut>().unwrap().clone())
    };
    let best = |s: &lensbench_core::System| -> BestFocusOut {
        run(s, json!({ "best_focus": true }))
            .unwrap()
            .best_focus
            .unwrap()
    };
    let rms = |s: &lensbench_core::System, dz: f64| {
        let d = defocus(s, dz).unwrap();
        let out = run(&d, json!({})).unwrap();
        let (mut sum, mut all) = (0.0, 0.0);
        for (r, f) in out.spot.iter().zip(&d.fields) {
            sum += f.w * r.rms_centroid * r.rms_centroid;
            all += f.w;
        }
        (sum / all).sqrt()
    };
    let mirror = system("G3");
    let mut a0 = a0();
    a0.edit_raw(|p| {
        p.fields[1].w = 3.0;
        Ok(())
    })
    .unwrap();
    for (name, s, sign) in [("A0", &a0, 1.0), ("G3", &mirror, -1.0)] {
        let b = best(s);
        let t = s.surfaces[s.image() - 1].t;
        assert!((b.thickness - (t + sign * b.shift)).abs() < 1e-12, "{name}");
        assert!((b.distance - sign * b.thickness).abs() < 1e-12, "{name}");
        let dz = b.shift;
        let least = rms(s, dz);
        assert!((least - b.rms).abs() < 1e-9, "{name}: {least} {}", b.rms);
        assert!(least <= rms(s, 0.0), "{name}");
        for d in [-0.01, 0.01] {
            assert!(rms(s, dz + d) > least, "{name} {d}");
        }
        let again = best(&defocus(s, dz).unwrap());
        assert!(again.shift.abs() < 1e-5, "{name}: {}", again.shift);
    }
    // 最後の間隔が短いまま像面が遠く離れていても（手前の間隔を変えた）、同じ所を見つける
    let near = best(&a0).thickness;
    let before = a0.image() - 2;
    for far in [-20.0, 60.0, 3000.0] {
        let mut s = a0.clone();
        s.edit_raw(|p| {
            p.surfaces[before].t += far;
            Ok(())
        })
        .unwrap();
        let miss = (best(&s).thickness + far - near).abs();
        assert!(miss < 1e-5, "{far}: {miss}");
    }
    // 像面を最後の面のすぐ後ろに置いたままでも、鏡の後ろでも同じ
    for s in [&a0, &mirror] {
        let near = best(s).thickness;
        for gap in [0.0, 1.0] {
            let mut s = s.clone();
            let last = s.image() - 1;
            s.edit_raw(|p| {
                p.surfaces[last].t = gap;
                Ok(())
            })
            .unwrap();
            let miss = (best(&s).thickness - near).abs();
            assert!(miss < 1e-5, "{gap}: {miss}");
        }
    }
    // 平行光（曲がりの無い面だけ）には最小が無い
    let mut flat = a0.clone();
    flat.edit_raw(|p| {
        p.surfaces.iter_mut().for_each(|f| f.c = 0.0);
        Ok(())
    })
    .unwrap();
    let e = run(&flat, json!({ "best_focus": true })).unwrap_err();
    assert!(e.to_string().contains("collimated"), "{e}");
    assert!(run(&a0, json!({})).unwrap().best_focus.is_none());
}

/// 主光線が像面に届かない視野の点は重心から測り、重心も決まらなければ点を出さない（NaN の点を作らない）
#[test]
fn spot_points_without_a_chief_ray() {
    use lensbench_analysis::analysis::{spot, spot_points};
    use lensbench_core::{FieldSel, Waves};
    let s = a0();
    let mut sp = spot(&s, FieldSel::Index(0), Waves::all_or(None), 3).unwrap();
    // 光線が最初の面を外れる視野
    let far = FieldSel::Norm(0.0, 4.4);
    let c = s
        .try_trace(far, &[0.0], &[0.0], Some(s.primary), None, false)
        .unwrap();
    assert!(!c.traced(0));
    let p = spot_points(&s, far, &sp, &[0]).unwrap();
    let i = sp.wave.iter().position(|&w| w == 0).unwrap();
    assert_eq!(
        p[0].1[0],
        [sp.x[i] - sp.centroid.0, sp.y[i] - sp.centroid.1]
    );
    sp.centroid = (f64::NAN, f64::NAN);
    assert!(spot_points(&s, far, &sp, &[0]).unwrap()[0].1.is_empty());
}

/// 瞳の格子が自動のとき、結果の表の判定は最小の格子で見積もり、計算は表の分を引いた予算で格子を選ぶ（予算が小さくても
/// 既定の psf が通る）
#[test]
fn psf_default_runs_on_a_small_budget() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin();
    for mib in [100, 200] {
        let v = lensbench_core::mem::with_budget(Some(mib * lensbench_core::mem::MIB), || {
            a.get("psf").unwrap().run_json(&cx, &json!({ "field": 1 }))
        })
        .unwrap_or_else(|e| panic!("{mib} MiB: {e}"));
        assert!(
            v["psf"].as_array().is_some_and(|p| !p.is_empty()),
            "{mib} MiB"
        );
    }
}

/// Zernike の図は、題と縦軸に種類（Standard・Fringe）を出す
#[test]
fn zernike_figures_name_the_kind() {
    use lensbench_analysis::figure::FigureCx;
    let s = a0();
    let cx = lensbench_analysis::Cx::new(&s);
    for (kind, name) in [("standard", "Standard"), ("fringe", "Fringe")] {
        for a in ["zernike", "zernike-field"] {
            let def = Analyses::builtin().get(a).unwrap();
            let p = json!({ "kind": kind, "terms": 11, "n": 16 });
            let t = def.run_typed(&cx, &p).unwrap();
            let f = def.figure(&t, &FigureCx::of(&s)).unwrap();
            let y = f.views[0].panels[0].y.label.english();
            assert_eq!(y, format!("Zernike {name} coefficient [waves]"));
            assert!(f.title.english().contains(name), "{a}");
        }
    }
}

/// 瞳に比べて小さい開口: 主光線は届くのに標本が全部外れるときは、光が届かないとは言わない（光線を増やせば値が出る）
#[test]
fn a_small_opening_between_the_samples_is_named() {
    let raw = lensbench_formats::zmx::parse_text(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 200\nFTYP 0 0 1 1 0 0 0\n\
         XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n  CLAP 0 2.5 0\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
    )
    .unwrap();
    let s = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let run =
        |cmd: &str, p: serde_json::Value| Analyses::builtin().get(cmd).unwrap().run_json(&cx, &p);
    let v = run("spot", json!({})).unwrap();
    assert!(v["spot"][0]["rms_centroid"].is_null(), "{v}");
    let w = v["warnings"][0].as_str().unwrap();
    assert!(
        w.contains("none of the sampled rays passes the apertures"),
        "{w}"
    );
    let v = run("spot", json!({ "rings": 60 })).unwrap();
    assert!(v["spot"][0]["rms_centroid"].is_number(), "{v}");
}

/// アフォーカルに切り替えた前後の図は、長さと角度の軸を重ねない。単位の変わらない軸（歪曲の %・波面・Strehl 比）は重ねる
#[test]
fn figures_before_and_after_afocal_are_not_overlaid() {
    use lensbench_analysis::figure::{Overlay, Text};
    let mm = a0();
    let mut mrad = mm.clone();
    mrad.edit(|p| {
        p.afocal = true;
        Ok(())
    })
    .unwrap();
    let a = Analyses::builtin();
    // グラフごとに、重ねた後に線が増えたか
    let grown = |name: &'static str, p: serde_json::Value| -> Vec<bool> {
        let fig = |s: &lensbench_core::System| {
            let cx = lensbench_analysis::registry::Cx::new(s);
            let a = a.get(name).unwrap();
            let v = a.run_json(&cx, &p).unwrap();
            let t = lensbench_analysis::Typed::json(name, v);
            a.figure(&t, &Default::default()).unwrap()
        };
        let (now, was) = (fig(&mrad), fig(&mm));
        let lines = |f: &lensbench_analysis::figure::Figure| -> Vec<usize> {
            let panels = f.views.iter().flat_map(|v| &v.panels);
            panels.map(|p| p.series.len()).collect()
        };
        let one = |how: &Overlay| -> Vec<bool> {
            let (a, b) = (lines(&now), lines(&now.overlay(&was, how)));
            a.iter().zip(&b).map(|(a, b)| b > a).collect()
        };
        let out = one(&Overlay::Prev);
        assert_eq!(out, one(&Overlay::Other(Text::raw("B"))), "{name}");
        out
    };
    for name in [
        "ray-fan",
        "longitudinal",
        "lateral-color",
        "focal-shift",
        "grid-distortion",
    ] {
        let g = grown(name, json!({}));
        assert!(!g.is_empty() && !g.contains(&true), "{name}: {g:?}");
    }
    assert_eq!(grown("field-curvature", json!({})), [false, true]);
    // スポット・波面・Strehl 比
    assert_eq!(grown("rms", json!({})), [false, true, true]);
}

/// 視野の種類を角度から近軸像高に変えた前後の図は、視野の軸が deg と mm なので重ねない。種類が同じなら重ねる
#[test]
fn figures_over_the_field_value_are_overlaid_only_in_the_same_unit() {
    use lensbench_analysis::figure::{Figure, Overlay};
    let angle = a0();
    let mut height = angle.clone();
    height
        .edit(|p| {
            p.field_type = lensbench_core::system::FieldType::ParH;
            Ok(())
        })
        .unwrap();
    let a = Analyses::builtin();
    for name in [
        "field-curvature",
        "lateral-color",
        "relative-illumination",
        "vignetting",
    ] {
        let fig = |s: &lensbench_core::System| {
            let cx = lensbench_analysis::registry::Cx::new(s);
            let a = a.get(name).unwrap();
            let v = a.run_json(&cx, &json!({})).unwrap();
            let t = lensbench_analysis::Typed::json(name, v);
            a.figure(&t, &Default::default()).unwrap()
        };
        let lines = |f: &Figure| -> usize {
            let panels = f.views.iter().flat_map(|v| &v.panels);
            panels.map(|p| p.series.len()).sum()
        };
        let (now, was) = (fig(&height), fig(&angle));
        let n = lines(&now);
        assert_eq!(lines(&now.overlay(&was, &Overlay::Prev)), n, "{name}");
        assert_eq!(lines(&now.overlay(&now, &Overlay::Prev)), 2 * n, "{name}");
    }
}

/// 近軸ガウスビームの図には、系から決まらない入射ビームの値を書く。省いたときの値なら、そうだと分かるように
#[test]
fn the_gaussian_beam_figure_tells_its_input() {
    let s = a0();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    let a = Analyses::builtin().get("gaussian-beam").unwrap();
    let notes = |p: serde_json::Value| {
        let v = a.run_json(&cx, &p).unwrap();
        let t = lensbench_analysis::Typed::json("gaussian-beam", v.clone());
        let f = a.figure(&t, &Default::default()).unwrap();
        (v, serde_json::to_string(&f).unwrap())
    };
    let (v, f) = notes(json!({}));
    assert_eq!(v["input_waist"], json!(0.5));
    assert!(f.contains("from surface 1 (default)"), "{f}");
    let (v, f) = notes(json!({ "waist": 0.2 }));
    assert_eq!(v["input_waist"], json!(0.2));
    assert!(f.contains("Input beam") && !f.contains("(default)"), "{f}");
}

/// iris-table: 列の値は、同じ F 値を文書に書いた系（レンズの径は開放のまま）の mtf-field・rms・relative-illumination と同じ
#[test]
fn iris_table_cells_are_those_of_the_f_number_written_in_the_system() {
    let s = a0();
    let open = lensbench_core::iris::f_number(&s).unwrap();
    let written = |f: f64| {
        let mut d = s.clone();
        d.edit_raw(|p| {
            for x in &mut p.surfaces {
                x.semi_auto = false;
            }
            p.aperture.1 *= open / f;
            Ok(())
        })
        .unwrap();
        d
    };
    let b = Analyses::builtin();
    let run = |s: &lensbench_core::System, name: &str, p: serde_json::Value| {
        b.get(name)
            .unwrap()
            .run_json(&lensbench_analysis::registry::Cx::new(s), &p)
            .unwrap()
    };
    let fs = [open, open * 1.5, open * 3.0];
    for (q, name, rows, key) in [
        ("mtf", "mtf-field", "field_mtf", "tangential"),
        ("spot", "rms", "rms", "spot"),
        ("illumination", "relative-illumination", "relative", ""),
    ] {
        let mut p = json!({ "quantity": q, "f_numbers": fs, "points": 5 });
        let mut other = json!({ "points": 5 });
        if q == "mtf" {
            p["freq"] = json!(30.0);
            other["freqs"] = json!([30.0]);
        }
        let t = run(&s, "iris-table", p);
        for (k, &f) in fs.iter().enumerate() {
            let r = run(&written(f), name, other.clone());
            let c = &t["columns"][k];
            assert!((c["f_number"].as_f64().unwrap() - f).abs() < 1e-12);
            for j in 0..5 {
                let (a, b) = if key.is_empty() {
                    (&c["values"][j], &r[rows][j])
                } else if q == "mtf" {
                    (&c[key][j], &r[rows][j][key])
                } else {
                    (&c["values"][j], &r[rows][j][key])
                };
                let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
                assert!((a - b).abs() < 1e-9 * (1.0 + b), "{q} F/{f} {j}: {a} {b}");
            }
        }
    }
}

/// iris-table: 周波数が遮断周波数の近くか先で MTF に山の無い列は、いちばん良い位置と焦点移動を出さずに注意し、each では像面を
/// RMS スポットが最小の位置に置く
#[test]
fn iris_table_gives_no_best_position_where_the_mtf_has_no_peak() {
    let s = a0();
    let b = Analyses::builtin();
    let run = |p: serde_json::Value| {
        b.get("iris-table")
            .unwrap()
            .run_json(&lensbench_analysis::registry::Cx::new(&s), &p)
            .unwrap()
    };
    let fs = json!([5.3, 11.0, 22.0, 32.0]);
    let spot = run(json!({ "quantity": "spot", "focus": "each", "f_numbers": fs, "points": 2 }));
    for focus in ["image", "each"] {
        let t = run(json!({ "freq": 100.0, "focus": focus, "f_numbers": fs, "points": 2 }));
        for (k, peak) in [(0, true), (1, true), (2, false), (3, false)] {
            let c = &t["columns"][k];
            assert_eq!(c["best_shift"].is_number(), peak, "{focus} {k}: {c}");
            assert_eq!(c["focus_movement"].is_number(), peak, "{focus} {k}: {c}");
            let warned = |w: &serde_json::Value| {
                let w = w.as_str().unwrap();
                w.starts_with(&format!("F/{:.2}: ", fs[k].as_f64().unwrap()))
                    && w.contains("no peak")
            };
            assert_eq!(t["warnings"].as_array().unwrap().iter().any(warned), !peak);
            if focus == "each" && !peak {
                let (a, b) = (c["shift"].as_f64(), spot["columns"][k]["shift"].as_f64());
                assert!((a.unwrap() - b.unwrap()).abs() < 1e-12, "{a:?} {b:?}");
            }
        }
    }
}

/// iris-table のピント: each はどの F 値でも中心の値が像面そのままより良く、open は開放だけ each と同じ。焦点移動は開放との差
#[test]
fn iris_table_focus_moves_the_image_to_the_best_position() {
    let s = a0();
    let b = Analyses::builtin();
    let run = |q: &str, focus: &str| {
        let mut p = json!({ "quantity": q, "focus": focus, "points": 2 });
        if q == "mtf" {
            p["freq"] = json!(30.0);
        }
        let v = b.get("iris-table").unwrap();
        v.run_json(&lensbench_analysis::registry::Cx::new(&s), &p)
            .unwrap()["columns"]
            .clone()
    };
    let num = |v: &serde_json::Value| v.as_f64().unwrap();
    for (q, sign) in [("mtf", 1.0), ("spot", -1.0)] {
        let (image, open, each) = (run(q, "image"), run(q, "open"), run(q, "each"));
        for k in 0..each.as_array().unwrap().len() {
            let center = |v: &serde_json::Value| sign * num(&v[k]["values"][0]);
            assert!(center(&each) >= center(&image) - 1e-6, "{q} {k}");
            assert!(center(&each) >= center(&open) - 1e-6, "{q} {k}");
            assert_eq!(num(&image[k]["shift"]), 0.0);
            assert_eq!(open[k]["shift"], each[0]["shift"]);
            assert_eq!(each[k]["shift"], each[k]["best_shift"]);
            let moved = num(&each[k]["best_shift"]) - num(&each[0]["best_shift"]);
            assert_eq!(num(&image[k]["focus_movement"]), moved);
        }
    }
    let bad = |p: serde_json::Value| {
        let v = b.get("iris-table").unwrap();
        v.run_json(&lensbench_analysis::registry::Cx::new(&s), &p)
            .unwrap_err()
            .to_string()
    };
    assert!(bad(json!({ "nyquist": 0.5 })).contains("detector with a sensor"));
    assert!(bad(json!({ "freq": 10, "nyquist": 0.5 })).contains("together"));
    assert!(bad(json!({ "quantity": "spot", "freq": 10 })).contains("quantity mtf"));
    assert!(bad(json!({ "freq": 10, "f_numbers": [0] })).contains("more than 0"));
}

/// 円筒・トロイダルのある系は XZ 面の焦点距離も出し、その面が光軸まわりに回っていれば注意を出す
#[test]
fn anamorphic_systems_give_both_focal_lengths() {
    let load = |name: &str| {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let p = root.join(format!("tests/gauss_x/{name}.zmx"));
        lensbench_formats::zmx::load_with(&p, &Default::default()).unwrap()
    };
    let run = |s: &lensbench_core::System, name: &str| {
        let a = Analyses::builtin();
        a.get(name)
            .unwrap()
            .run_json(&lensbench_analysis::Cx::new(s), &json!({}))
            .unwrap()
    };
    let turned = |v: &serde_json::Value| {
        v["warnings"].as_array().is_some_and(|w| {
            w.iter().any(|w| {
                w.as_str()
                    .is_some_and(|w| w.contains("is turned about the axis"))
            })
        })
    };
    // 回していないトロイダル面: x は、x と y の曲率を入れ替えた系の y と同じ
    let tor = load("tor_singlet");
    let v = run(&tor, "cardinal");
    let (x, y) = (v["x"]["efl"].as_f64().unwrap(), v["efl"].as_f64().unwrap());
    assert!((x - y).abs() > 1.0, "{x} {y}");
    assert!(!turned(&v) && !turned(&run(&tor, "gaussian-beam")));
    // 近軸の実光線（x の断面）の焦点距離
    use lensbench_core::system::FieldSel;
    let t = tor
        .try_trace(FieldSel::Norm(0.0, 0.0), &[1e-4], &[0.0], None, None, false)
        .unwrap();
    let h = 1e-4 * tor.paraxial().epd / 2.0;
    let real = -h * t.rays[0].lmn[2] / t.rays[0].lmn[0];
    assert!((real - x).abs() < 1e-5 * x.abs(), "{real} {x}");
    // 90° 回した円柱面・直交した円柱面・回転対称な系
    let cyl = load("cyl_rot90");
    assert_eq!(cyl.turned_power(), Some(3));
    assert!(turned(&run(&cyl, "gaussian-beam")) && turned(&run(&cyl, "cardinal")));
    assert_eq!(a0().turned_power(), None);
    assert!(run(&a0(), "cardinal").get("x").is_none());
}

/// 遮断周波数に比べて低すぎる周波数では、計算の前にピントの探索を断る（メモリの上限を決めなくても、像面そのままの表はすぐ出る）
#[test]
fn a_very_low_frequency_does_not_search_the_focus() {
    let s = a0();
    let run = |p: serde_json::Value| {
        Analyses::builtin()
            .get("iris-table")
            .unwrap()
            .run_json(&lensbench_analysis::Cx::new(&s), &p)
    };
    for freq in [1e-300, 1e-3, 0.05] {
        let e = run(json!({ "freq": freq, "focus": "each" })).unwrap_err();
        assert!(e.to_string().contains("too low"), "{freq}: {e}");
        let v = run(json!({ "freq": freq, "focus": "image" })).unwrap();
        assert!(v.to_string().contains("too low"), "{freq}: {v}");
    }
    assert!(!run(json!({ "freq": 5 }))
        .unwrap()
        .to_string()
        .contains("too low"));
}

/// 途方もなく小さい刻み・大きさを渡しても panic しない（点の数の計算のあふれ、行の数だけの配列の確保）
#[test]
fn tiny_steps_do_not_panic() {
    let s = a0();
    let run = |name: &str, p: serde_json::Value| {
        lensbench_core::mem::with_budget(Some(lensbench_core::mem::GIB), || {
            Analyses::builtin()
                .get(name)
                .unwrap()
                .run_json(&lensbench_analysis::Cx::new(&s), &p)
        })
    };
    for (name, p) in [
        ("iris-table", json!({ "freq": 1e-300 })),
        ("bokeh", json!({ "distance": 1000.0, "half": 1e-300 })),
        ("color-psf", json!({ "half": 1e-300 })),
    ] {
        if let Err(e) = run(name, p) {
            assert!(!e.to_string().is_empty(), "{name}");
        }
    }
    let e = run("sag-table", json!({ "surface": 1, "step": 1e-300 })).unwrap_err();
    assert_eq!(e.code(), lensbench_core::error::code::MEMORY, "{e}");
}
