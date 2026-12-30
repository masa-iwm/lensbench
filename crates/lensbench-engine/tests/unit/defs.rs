//! `lensbench_engine::defs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::registry::ParamTy;
use lensbench_analysis::Cx;
use lensbench_core::param::Kind;
use lensbench_core::pickup::Pickup;
use serde_json::{json, Value};

/// ここの解析はどれも既定の設定で動く（機構部品の無い系の mech-check、系の読み方の無い interference・state-compare・motion-curve などは誤り）。
/// info は系の読み方が無くても系の値を出す
#[test]
fn each_runs_with_defaults() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let cx = lensbench_analysis::Cx::new(&s);
    let mut a = lensbench_analysis::Analyses::default();
    lensbench_engine::defs::register(&mut a);
    for d in a.iter() {
        let name = d.meta().name;
        let p = match name {
            "pop" => json!({ "n": 32, "rays": 11 }),
            "pop-beam" => json!({ "n": 32 }),
            "image-sim" => {
                json!({ "psf_x": 1, "psf_y": 1, "map_grid": 3, "aberrations": "none" })
            }
            _ => json!({}),
        };
        let r = d.run_json(&cx, &p);
        match name {
            "mech-check" => assert!(r
                .unwrap_err()
                .message()
                .unwrap_or_default()
                .contains("no mechanical parts")),
            "glass-near" => assert!(r
                .unwrap_err()
                .message()
                .unwrap_or_default()
                .contains("no model glass")),
            "interference" | "beams" | "bom" | "power-budget" | "range-check" | "source-waves"
            | "state-compare" | "motion-curve" | "motion-check" | "cam-table" => {
                assert!(r
                    .unwrap_err()
                    .message()
                    .unwrap_or_default()
                    .contains("system file"))
            }
            _ => {
                let v = r.unwrap_or_else(|e| panic!("{name}: {e}"));
                assert!(v.is_object(), "{name}");
            }
        }
    }
}

/// pop-beam の断面の位相 phase_x・phase_y は、2 次元でつないだ位相の地図 grid_phase の中心の行・列と、2π の
/// 整数倍の定数を除いて同じ（どちらもパイロットの球面波を除いた位相）。zernike は 37 項で、基準の球を与えれば返す
#[test]
fn pop_beam_sections_match_the_phase_map() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let cx = lensbench_analysis::Cx::new(&s);
    let mut a = lensbench_analysis::Analyses::default();
    lensbench_engine::defs::register(&mut a);
    let d = a.iter().find(|d| d.meta().name == "pop-beam").unwrap();
    let v = d
        .run_json(
            &cx,
            &json!({ "beam": "top-hat", "waist": [5.5], "end": 7, "n": 256, "grid": true, "zernike_sphere": 50.0 }),
        )
        .unwrap();
    let nx = v["x"].as_array().unwrap().len();
    let ny = v["y"].as_array().unwrap().len();
    let g = v["grid_phase"].as_array().unwrap();
    let two_pi = 2.0 * std::f64::consts::PI;
    let check = |sect: &serde_json::Value, idx: &dyn Fn(usize) -> usize, n: usize| {
        let mut seen = 0;
        for k in 0..n {
            let (Some(p), Some(q)) = (sect[k].as_f64(), g[idx(k)].as_f64()) else {
                continue;
            };
            let d = q - p;
            let m = (d / two_pi).round();
            assert!((d - m * two_pi).abs() < 1e-9, "sample {k}: {p} vs {q}");
            seen += 1;
        }
        assert!(seen > n / 2, "only {seen} samples");
    };
    check(&v["phase_x"], &|i| (ny / 2) * nx + i, nx);
    check(&v["phase_y"], &|j| j * nx + nx / 2, ny);
    assert_eq!(v["zernike"]["coef"].as_array().unwrap().len(), 37);
    assert_eq!(v["zernike"]["sphere"].as_f64(), Some(50.0));
}

/// 格子が小さくて Zernike を当てはめられない（標本が項の 2 倍に足りない）ときも、pop-beam は照度と位相を返し、
/// zernike を省いて warnings に書く（GUI の図はいつも zernike を付ける）。引数の誤りは誤りのまま
#[test]
fn pop_beam_without_enough_samples_skips_zernike() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let cx = lensbench_analysis::Cx::new(&s);
    let mut a = lensbench_analysis::Analyses::default();
    lensbench_engine::defs::register(&mut a);
    let d = a.iter().find(|d| d.meta().name == "pop-beam").unwrap();
    for n in [8, 16, 32] {
        let v = d
            .run_json(
                &cx,
                &json!({ "n": n, "end": 2, "grid": true, "zernike": true }),
            )
            .unwrap_or_else(|e| panic!("n {n}: {e}"));
        assert!(v["grid_irradiance"].is_array(), "n {n}");
        let w = v["warnings"].to_string();
        assert!(
            v["zernike"]["coef"].is_array() || w.contains("Zernike fit"),
            "n {n}: {w}"
        );
    }
    let e = d.run_json(
        &cx,
        &json!({ "n": 32, "end": 2, "zernike_circle": [0.0, 0.0, -1.0] }),
    );
    assert!(e.is_err());
}

/// 近い実在のガラス: N-SK16 の値のモデルガラスには N-SK16 が一番近く、替えただけの値が元のガラスの系の値に戻る。候補は近い順、
/// 系のカタログに無いガラスは `名前@カタログ`、系の波長が範囲の外のガラスは値なし
#[test]
fn glass_near_finds_the_glass_a_model_came_from() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let glass =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let mut a = lensbench_analysis::Analyses::default();
    lensbench_engine::defs::register(&mut a);
    let d = a.iter().find(|d| d.meta().name == "glass-near").unwrap();
    let run = |s: &lensbench_core::System, p: Value| d.run_json(&Cx::new(s), &p);
    // ガラスだけの系で面を省けば誤り。面を書けば今のガラス自身が一番近い
    let e = run(&glass, json!({})).unwrap_err().to_string();
    assert!(e.contains("no model glass"), "{e}");
    let v = run(&glass, json!({"surfaces": [1], "count": 1})).unwrap();
    let own = v["surfaces"][0]["material"].as_str().unwrap().to_string();
    assert_eq!(v["surfaces"][0]["glasses"][0]["glass"], own.as_str());
    let (merit0, nd, vd) = (
        v["merit0"].as_f64().unwrap(),
        v["surfaces"][0]["nd"].as_f64().unwrap(),
        v["surfaces"][0]["vd"].as_f64().unwrap(),
    );
    let mut s = glass.clone();
    s.set_material(1, &format!("{},{}", nd + 1e-4, vd)).unwrap();
    s.set_material(3, "1.6,38").unwrap();
    let v = run(&s, json!({"count": 6})).unwrap();
    assert_eq!(v["surfaces"].as_array().unwrap().len(), 2);
    let g = v["surfaces"][0]["glasses"].as_array().unwrap();
    assert_eq!((g.len(), g[0]["glass"].as_str()), (6, Some(own.as_str())));
    let num = |x: &Value| x.as_f64().unwrap();
    let (dnd, now) = (num(&g[0]["dnd"]), num(&v["surfaces"][0]["nd"]));
    assert!((dnd - (num(&g[0]["nd"]) - now)).abs() < 1e-12);
    // モデルガラスの分散の式は d 線でちょうど nd にならない（ここでは 2e-6）
    assert!((dnd + 1e-4).abs() < 5e-6, "{dnd}");
    let far = |x: &Value| x["distance"].as_f64().unwrap();
    assert!(g.windows(2).all(|w| far(&w[0]) <= far(&w[1])));
    assert!(g.iter().all(|x| x["merit"].is_number()), "{g:?}");
    assert!(v["merit_all"].is_number());
    // 面 3 の値だけを戻した系では、N-SK16 に替えた値は元のガラスの系の値
    let mut one = glass.clone();
    one.set_material(1, &format!("{},{}", nd + 1e-4, vd))
        .unwrap();
    let v = run(&one, json!({"surfaces": [1], "count": 1})).unwrap();
    let m = v["surfaces"][0]["glasses"][0]["merit"].as_f64().unwrap();
    assert!((m - merit0).abs() < 1e-12, "{m} {merit0}");
    assert_ne!(v["merit0"].as_f64().unwrap(), merit0);
    // カタログを限る・無いカタログ
    let v = run(&one, json!({"catalogs": "OHARA", "count": 1})).unwrap();
    let t = v["surfaces"][0]["glasses"][0]["glass"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(t.ends_with("@OHARA"), "{t}");
    let e = run(&one, json!({"catalogs": "NOPE"}))
        .unwrap_err()
        .to_string();
    assert!(e.contains("NOPE"), "{e}");
    // 波長が範囲の外なら、並べて範囲の外と示し、値は出さない
    let mut ir = one.clone();
    ir.edit(|rx| {
        rx.wavelengths.push(9.0);
        rx.weights.push(1.0);
        Ok(())
    })
    .unwrap();
    let v = run(&ir, json!({"count": 3})).unwrap();
    let of = |v: &Value| v["surfaces"][0]["glasses"].as_array().unwrap().clone();
    for g in &of(&v) {
        assert_eq!((&g["in_range"], &g["merit"]), (&json!(false), &Value::Null));
    }
    // 近い 3 つ（OHARA、2.4 µm まで）が全部範囲の外なら、範囲に入る一番近いガラスが後ろに付き、まとめて替えた値もそれで出る
    ir.edit(|rx| {
        *rx.wavelengths.last_mut().unwrap() = 2.45;
        Ok(())
    })
    .unwrap();
    ir.set_material(1, "1.8515,40.78").unwrap();
    let g = of(&run(&ir, json!({"count": 3})).unwrap());
    assert!(g[..3].iter().all(|x| x["in_range"] == false), "{g:?}");
    assert_eq!((g.len(), &g[3]["in_range"]), (4, &json!(true)), "{g:?}");
    assert!(g[3]["merit"].is_number() && far(&g[2]) <= far(&g[3]));
    ir.set_material(3, "1.6,38").unwrap();
    let v = run(&ir, json!({"count": 3})).unwrap();
    assert!(v["merit_all"].is_number(), "{}", v["merit_all"]);

    // 材料がピックアップの面は替えても元に戻るので、まとめて見る面に入らず、書けば断る
    let mut p = one;
    p.edit(|rx| {
        rx.pickups.push(Pickup::new(5, 1, Kind::Dn, 1.0, 0.0));
        Ok(())
    })
    .unwrap();
    let v = run(&p, json!({"count": 2})).unwrap();
    let on: Vec<_> = v["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| &x["surface"])
        .collect();
    assert_eq!(on, [1]);
    let e = run(&p, json!({"surfaces": [5]})).unwrap_err().to_string();
    assert!(e.contains("picked up from surface 1"), "{e}");
}

/// 実像高の視野では元の画像を像高の単位で置くので、像に歪曲が出ない。黙って出さず注意を添える（角度の視野では出さない）
#[test]
fn image_simulation_says_when_the_fields_hide_the_distortion() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut a = lensbench_analysis::Analyses::default();
    lensbench_engine::defs::register(&mut a);
    for (name, says) in [("A5", true), ("A0", false)] {
        let opt = lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        };
        let p = root.join("tests/refs").join(name).join("system.zmx");
        let s = lensbench_formats::zmx::load_with(&p, &opt).unwrap();
        let v = a
            .get("image-sim")
            .unwrap()
            .run_json(
                &lensbench_analysis::Cx::new(&s),
                &json!({ "psf_x": 1, "psf_y": 1, "map_grid": 3, "aberrations": "none" }),
            )
            .unwrap();
        let w = v["warnings"].to_string();
        assert_eq!(w.contains("does not show the distortion"), says, "{w}");
    }
}

/// A0 で `image-sim` を回す
fn image_sim(p: Value) -> Value {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut a = lensbench_analysis::Analyses::default();
    lensbench_engine::defs::register(&mut a);
    let opt = lensbench_formats::zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let cx = lensbench_analysis::Cx::new(&s);
    a.get("image-sim").unwrap().run_json(&cx, &p).unwrap()
}

/// 白にする値とガンマは見せ方だけで、像の値は変わらない
#[test]
fn image_simulation_display_leaves_the_values() {
    let base = json!({ "chart": "points", "chart_height": 64, "psf_x": 1, "psf_y": 1, "map_grid": 3,
        "grid": true });
    let mut shown = base.clone();
    shown["white"] = json!("max");
    shown["gamma"] = json!(2.2);
    let (a, b) = (image_sim(base), image_sim(shown));
    assert_eq!((&a["image"], &a["max"]), (&b["image"], &b["max"]));
    assert_eq!(a["display"], json!({ "white": 1.0, "gamma": 1.0 }));
    assert_eq!(b["display"], json!({ "white": b["max"], "gamma": 2.2 }));
}

/// 視野の高さを省くと、縦横比によらず画像の角が最大の視野に届く（正方形は √2 倍、回すと縦横が入れ替わる）
#[test]
fn image_simulation_corners_reach_the_largest_field() {
    let height = |chart: &str, rotate: u32| {
        let v = image_sim(
            json!({ "chart": chart, "chart_height": 90, "rotate": rotate, "psf_x": 1,
            "psf_y": 1, "map_grid": 3, "aberrations": "none" }),
        );
        v["field_height"].as_f64().unwrap()
    };
    let max = height("grid", 0) / 2f64.sqrt();
    for (rotate, w, h) in [(0, 16.0f64, 9.0f64), (90, 9.0, 16.0)] {
        let fh = height("iso-12233-style", rotate);
        assert!((fh / 2.0 * (w / h).hypot(1.0) - max).abs() < 1e-9 * max);
    }
}

/// 図の細かさを像面の 1 mm あたりの線の組の数で出す: 1 画素の線は 1 / (2 × 像での画素)、図を大きく描いても
/// 同じ LW/PH の線は同じ値
#[test]
fn image_simulation_reports_the_fineness_in_the_image() {
    let at = |n: usize| {
        let v = image_sim(
            json!({ "chart": "usaf-1951", "chart_height": n, "psf_x": 1, "psf_y": 1,
            "map_grid": 3, "aberrations": "none" }),
        );
        let s = v["source"].clone();
        [
            "pixel",
            "limit_lp_mm",
            "lp_mm_at_100_lw_ph",
            "finest_lp_mm",
            "finest_lw_ph",
        ]
        .map(|k| s[k].as_f64().unwrap())
    };
    let (a, b) = (at(64), at(128));
    assert!((a[1] * 2.0 * a[0] - 1.0).abs() < 1e-12);
    assert!((a[2] - 100.0 / (2.0 * 64.0 * a[0])).abs() < 1e-9 * a[2]);
    assert!((a[3] - a[2] * a[4] / 100.0).abs() < 1e-9 * a[3]);
    assert!((a[3] / b[3] - 1.0).abs() < 1e-6, "{a:?} {b:?}");
}

/// 像が光軸まわりに回る系（像面を z まわりに回した）でも、image-sim の既定の画素と lateral-color は回さない系と同じ
#[test]
fn a_turned_image_keeps_the_pixel_and_the_lateral_color() {
    let load = |turn: f64| {
        let flat = |j: usize, t: f64| format!("SURF {j}\n  TYPE STANDARD\n  CURV 0\n  DISZ {t}\n");
        let zmx = format!(
            "MODE SEQ\nUNIT MM\nENPD 10\nFTYP 0 0 2 2 0 0 0\nXFLN 0 0\nYFLN 0 10\nWAVM 1 0.486 1\nWAVM 2 0.656 1\nPWAV 1\n\
             SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n\
             SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0\n  DISZ 15\n\
             SURF 2\n  TYPE STANDARD\n  CURV 0.01\n  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 64.17\n\
             SURF 3\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 90\n\
             SURF 4\n  TYPE COORDBRK\n  CURV 0\n  PARM 5 {turn}\n  DISZ 0\n{}",
            flat(5, 0.0)
        );
        let path = std::path::Path::new("t.zmx");
        lensbench_formats::zmx::load_text_with(&zmx, path, &Default::default()).unwrap()
    };
    let run = |s: &lensbench_core::System, name: &str, p: Value| {
        let mut a = lensbench_analysis::Analyses::default();
        lensbench_engine::defs::register(&mut a);
        let b = lensbench_analysis::Analyses::builtin();
        (a.get(name).or(b.get(name)).unwrap())
            .run_json(&lensbench_analysis::Cx::new(s), &p)
            .unwrap()
    };
    let sim = json!({ "psf_x": 1, "psf_y": 1, "map_grid": 3, "aberrations": "none" });
    let base = load(0.0);
    let (lat0, img0) = (
        run(&base, "lateral-color", json!({})),
        run(&base, "image-sim", sim.clone()),
    );
    let d = |v: &Value| -> Vec<f64> {
        (v["waves"][0]["d"].as_array().unwrap().iter())
            .map(|x| x.as_f64().unwrap())
            .collect()
    };
    assert!(d(&lat0).last().unwrap().abs() > 1e-3);
    for turn in [30.0, 90.0] {
        let s = load(turn);
        let lat = d(&run(&s, "lateral-color", json!({})));
        for (a, b) in lat.iter().zip(d(&lat0)) {
            assert!((a - b).abs() < 1e-9, "{turn}: {a} {b}");
        }
        let img = run(&s, "image-sim", sim.clone());
        let (a, b) = (&img["pixel"], &img0["pixel"]);
        let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
        assert!((a - b).abs() < 1e-6 * b, "{turn}: {a} {b}");
    }
}

/// 点の数の設定（0 以上の整数）を途方もなく大きくすると、どの解析も計算を始める前に見積もり（`memory`）が予算を超える。
/// 番号・種・計算の回数だけの設定は名前で除く（設定を足して見積もりを忘れると、ここで落ちる）
#[test]
fn huge_point_counts_are_refused_before_the_run() {
    // 番号（視野・波長・面・構成・項など）、乱数の種、同じ配列を使い回す回数、解析の中で上限のある数
    const NOT_POINTS: &[&str] = &["field", "wave", "surf", "seed", "max_events"];
    // 見積もりでなく、解析の中で断るか抑える設定: 上限のある数、ほかの設定の上限、選ぶ数、大きさが計算の途中で決まる配列
    const CHECKED_INSIDE: &[&str] = &[
        "image-sim --chart_height",
        "image-sim --pupil",
        "image-sim --psf_points",
        "image-sim --width",
        "image-sim --height",
        "image-sim --rotate",
        "power-budget --bins",
        "irradiance --cells",
        "glass-near --count",
        "source-waves --count",
        "nsc --pixels",
        "nsc --paths",
        "pst --paths",
        "universal-plot --y_steps",
        "motion-curve --n_max",
        "zernike --terms",
        "full-field-aberration --term",
        "mtf --n_max",
        "psf --pupil",
        "psf --image",
        "encircled --pupil",
        "encircled --image",
        "encircled --n",
        "line-spread --pupil",
        "line-spread --image",
        "line-spread --n",
        "surface-mtf --pupil",
        "surface-mtf --image",
        "pol-pupil-map --sampling",
        "transmission --sampling",
        "transmission-fan --points",
        "pol-phase --points",
        "surface-map --sampling",
        "surface-section --sampling",
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let cx = lensbench_analysis::Cx::new(&s);
    let mut a = lensbench_analysis::Analyses::default();
    lensbench_engine::defs::register(&mut a);
    let mut missing = Vec::new();
    let mut seen = 0;
    for d in a
        .iter()
        .chain(lensbench_analysis::Analyses::builtin().iter())
    {
        for p in d.params() {
            if p.ty != ParamTy::Count || NOT_POINTS.contains(&p.name.as_str()) {
                continue;
            }
            seen += 1;
            let v = json!({ (p.name.clone()): 4_000_000_000u64 });
            let loads = d.memory_loads(&cx, &v).unwrap();
            let e = lensbench_core::mem::with_budget(Some(32 * lensbench_core::mem::GIB), || {
                lensbench_core::mem::need_all(&loads)
            });
            if e.is_ok() {
                missing.push(format!("{} --{}", d.meta().name, p.name));
            }
        }
    }
    assert!(seen > 60, "{seen}");
    // 見積もりを足したら、一覧からも外す
    assert_eq!(missing, CHECKED_INSIDE);
}

/// 見積もりが予算を超える解析は、計算を始めずに `resource.memory` の誤りになる（非順次の検出器の画素・光線の数も）
#[test]
fn analyses_over_the_memory_budget_stop_with_a_code() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let cx = lensbench_analysis::Cx::new(&s);
    let mut a = lensbench_analysis::Analyses::default();
    lensbench_engine::defs::register(&mut a);
    let b = lensbench_analysis::Analyses::builtin();
    for (name, p) in [
        ("nsc", json!({ "grid": 100_000 })),
        ("nsc", json!({ "scatter_rays": 100_000_000, "grid": 3 })),
        ("pop", json!({ "out_n": 100_000 })),
        ("image-sim", json!({ "chart_height": 100_000 })),
        ("image-sim", json!({ "psf_y": 100_000_000 })),
        ("psf", json!({ "pupil": 1 << 20 })),
        ("encircled", json!({ "pupil": 1 << 20 })),
        ("line-spread", json!({ "pupil": 1 << 20 })),
        ("surface-mtf", json!({ "pupil": 1 << 20 })),
        ("irradiance", json!({ "grid": 100_000 })),
        ("rays", json!({ "rays": 100_000 })),
        ("pop", json!({ "rays": 100_000 })),
    ] {
        let e = lensbench_core::mem::with_budget(Some(lensbench_core::mem::GIB), || {
            (a.get(name).or(b.get(name)).unwrap()).run_json(&cx, &p)
        })
        .unwrap_err();
        assert_eq!(e.code(), lensbench_core::error::code::MEMORY, "{name}: {e}");
    }
}

/// ボケの見積もりは、焦点の外し方を渡さなければ自動の 4 つ、渡せばその数（無限遠も 1 つ）で数える
#[test]
fn the_memory_of_the_bokeh_counts_the_automatic_places() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let cx = lensbench_analysis::Cx::new(&s);
    let bytes = |p: serde_json::Value| -> u64 {
        let d = lensbench_analysis::Analyses::builtin();
        let loads = d.get("bokeh").unwrap().memory_loads(&cx, &p).unwrap();
        loads.iter().map(|l| l.bytes).sum()
    };
    let four = bytes(json!({ "shift": [-1, -0.5, 0.5, 1] }));
    assert_eq!(bytes(json!({})), four);
    assert_eq!(
        bytes(json!({ "distance": [100, 200, 300], "infinity": true })),
        four
    );
    assert_eq!(bytes(json!({ "infinity": true })) * 4, four);
}
