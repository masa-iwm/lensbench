//! 全部けられる視野がある系（P19 の 20°、機構部品でけられる）: 視野ごとの解析はその視野だけを注意にして飛ばし、
//! ほかの視野の結果を出す。その視野だけを頼めば誤り

use std::process::Command;

fn run(args: &[&str]) -> (bool, String, String) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(args)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

const P19: &str = "examples/projects/P19_tube_cage.json";

#[test]
fn analyses_skip_a_fully_vignetted_field() {
    for (cmd, key, extra) in [
        ("mtf", "mtf", &["--freq-steps", "2"][..]),
        (
            "geo-mtf",
            "geometric_mtf",
            &["--freq-steps", "2", "--n", "32"][..],
        ),
        (
            "huygens-mtf",
            "mtf",
            &["--image", "32", "--freq-steps", "2"][..],
        ),
        ("psf", "sampling", &["--image", "32"][..]),
        ("wavefront", "wavefront", &["--n", "16"][..]),
        ("zernike", "zernike", &["--n", "16", "--terms", "9"][..]),
    ] {
        let mut a = vec![cmd, P19, "--glass-dir", "tests/glass", "--json"];
        a.extend_from_slice(extra);
        let (ok, out, err) = run(&a);
        assert!(ok, "{cmd}: {err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let fields: Vec<u64> = v[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["field"].as_u64().unwrap())
            .collect();
        assert!(
            !fields.is_empty() && !fields.contains(&3),
            "{cmd}: {fields:?}"
        );
        assert!(fields.contains(&1), "{cmd}: {fields:?}");
        let w = v["warnings"].as_array().unwrap();
        assert!(
            w.iter()
                .any(|x| x.as_str().unwrap().starts_with("field 3: ")
                    && x.as_str().unwrap().contains("vignetted")),
            "{cmd}: {w:?}"
        );
        assert!(err.contains("field 3: "), "{cmd}: {err}");
        // その視野だけなら誤り（符号は system.all_vignetted）
        let mut a = vec![
            cmd,
            P19,
            "--glass-dir",
            "tests/glass",
            "--json",
            "--field",
            "3",
        ];
        a.extend_from_slice(extra);
        let (ok, _, err) = run(&a);
        assert!(!ok && err.contains("vignetted"), "{cmd}: {err}");
    }
}

/// 主光線だけが届く系（半径 0 で固定した面）: 波面・Zernike は P-V 0 と出さず、全部けられた視野と同じ誤りにする
#[test]
fn a_lone_chief_ray_is_not_a_perfect_wavefront() {
    let f = std::env::temp_dir().join(format!("lb_lone_chief_{}.json", std::process::id()));
    std::fs::write(
        &f,
        r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 1},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [{"type": "stop", "semi": 0.5}, {"type": "air", "t": 1},
            {"type": "lens", "source": {"surfaces": [
                {"radius": 50, "t": 3, "medium": 1.5, "semi": 5},
                {"semi": 5, "aperture": {"type": "circular", "max": 1e-9}}]}},
            {"type": "air", "t": 90}]}"#,
    )
    .unwrap();
    for cmd in ["wavefront", "zernike"] {
        let (ok, out, err) = run(&[cmd, f.to_str().unwrap(), "--json"]);
        assert!(!ok && err.contains("all vignetted"), "{cmd}: {out} {err}");
    }
    std::fs::remove_file(&f).ok();
}

/// 日本語の表示でも結果の warnings は英語の文だけ（けられた視野の注意と格子の注意が日英で混ざらない）。
/// 標準エラーの注意は訳す
#[test]
fn warnings_stay_english_in_japanese_display() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(["psf", P19, "--glass-dir", "tests/glass", "--json"])
        .env_remove("LENSBENCH_GLASSCAT")
        .env("LENSBENCH_LANG", "ja")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{err}");
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let w: Vec<&str> = v["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert!(w.iter().any(|x| x.starts_with("field 3: ")), "{w:?}");
    // 日本語の字（かな・漢字・全角の記号は U+3000 以上）が無い
    assert!(
        w.iter().all(|x| x.chars().all(|c| (c as u32) < 0x3000)),
        "{w:?}"
    );
    assert!(err.contains("視野 3"), "{err}");
}

/// image-sim: 全部けられる視野の点（相対照度・PSF の格子点）は暗くして像を作り、注意を付ける
#[test]
fn image_sim_darkens_fully_vignetted_points() {
    let dir = std::env::temp_dir().join(format!("lb-vigfield-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("im.json");
    for ab in ["diffraction", "geometric"] {
        let (ok, stdout, err) = run(&[
            "image-sim",
            P19,
            "--glass-dir",
            "tests/glass",
            "--json",
            "--psf-x",
            "3",
            "--psf-y",
            "3",
            "--psf-points",
            "32",
            "--aberrations",
            ab,
            "--save",
            out.to_str().unwrap(),
        ]);
        assert!(ok, "{ab}: {err}");
        let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        let w = v["warnings"].as_array().unwrap();
        assert!(
            w.iter()
                .any(|x| x.as_str().unwrap().contains("taken as dark")),
            "{ab}: {w:?}"
        );
        let im: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        let c = im["image"][0].as_array().unwrap();
        let (w, h) = (
            im["width"].as_u64().unwrap() as usize,
            im["height"].as_u64().unwrap() as usize,
        );
        let at = |x: usize, y: usize| c[y * w + x].as_f64().unwrap();
        // 隅（約 28°）は全部けられて暗く、中心は明るい
        assert!(at(0, 0).abs() < 1e-9, "{ab}: corner {}", at(0, 0));
        assert!(at(w / 2, h / 2) > 0.05, "{ab}: center {}", at(w / 2, h / 2));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// カメラ内補正の後の性能: 全部けられる視野だけ値なしにして、注意を出す
#[test]
fn the_correction_leaves_out_a_fully_vignetted_field() {
    let (ok, out, err) = run(&[
        "camera-correction",
        P19,
        "--glass-dir",
        "tests/glass",
        "--json",
        "--points",
        "3",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    for m in [
        &v["mtf"][0]["tangential"]["after"],
        &v["mtf"][0]["sagittal"]["before"],
        &v["gain"],
        &v["noise"],
        &v["illumination"]["after"],
    ] {
        assert!(m[0].is_f64() && m[2].is_null(), "{m}");
    }
    assert!(err.contains("field 1.000: "), "{err}");
}
