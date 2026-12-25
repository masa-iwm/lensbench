//! `lensbench_engine::defs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use serde_json::json;

/// ここの解析はどれも既定の設定で動く（機構部品の無い系の mech-check、系の読み方の無い interference は誤り）。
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
            "interference" | "beams" | "bom" | "power-budget" | "range-check" | "source-waves" => {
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
