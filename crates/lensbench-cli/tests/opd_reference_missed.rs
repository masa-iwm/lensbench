//! 像面が像から大きく外れ、光線が OPD の参照球（半径は射出瞳から像面まで）に届かない系: けられと同じに除いて、残った
//! 中心付近の光線だけの値を出してはいけない。OPD を使う解析と最適化の項は、どれも理由を言って止まる

use std::path::PathBuf;
use std::process::Command;

fn run(args: &[&str]) -> (bool, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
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

/// 400 mm 手前の物点から広がる光の、半径 45 mm の絞りの t mm 後ろに像面を置いた系（像は物点の虚像）。瞳の光線は像点から
/// 45 mm あまりまで離れる
fn project(name: &str, t: f64, afocal: bool) -> String {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("opd_ref_{name}.json"));
    let v = serde_json::json!({
        "format": "lensbench-project",
        "format_version": 2,
        "wavelengths": [{"um": 0.55}],
        "primary": 1,
        "aperture": {"type": "float"},
        "fields": {"type": "angle", "points": [[0.0, 0.0]]},
        "object_distance": 400.0,
        "afocal": afocal,
        "blocks": [
            {"type": "air", "t": 5.0},
            {"type": "stop", "id": "STO", "semi": 45.0},
            {"type": "air", "t": t}
        ]
    });
    std::fs::write(&p, v.to_string()).unwrap();
    p.to_string_lossy().into_owned()
}

/// OPD を使う解析と最適化（引数は系のファイルの後ろに付ける）
const CASES: [(&str, &[&str]); 10] = [
    ("wavefront", &["--n", "32"]),
    ("zernike", &["--kind", "fringe"]),
    ("zernike", &["--subaperture", "0.5,0,0.5"]),
    ("mtf", &["--freqs", "10"]),
    ("psf", &["--pupil", "64", "--image", "64"]),
    ("huygens-mtf", &["--image", "32", "--freq-steps", "2"]),
    ("opd-fan", &[]),
    ("encircled", &[]),
    ("optimize", &["--var", "1.t", "--merit", "wavefront"]),
    (
        "optimize",
        &[
            "--var",
            "1.t",
            "--merit",
            "none",
            "--term",
            r#"{"type":"zernike","field":1,"term":4,"kind":"fringe"}"#,
        ],
    ),
];

#[test]
fn rays_that_miss_the_reference_sphere_are_an_error() {
    let miss = project("miss", 10.0, false);
    for (cmd, extra) in CASES {
        let mut a = vec![cmd, miss.as_str()];
        a.extend_from_slice(extra);
        let (ok, out, err) = run(&a);
        assert!(!ok, "{cmd} {extra:?}: {out}");
        assert!(
            err.contains("don't reach the OPD reference sphere"),
            "{cmd} {extra:?}: {err}"
        );
    }
}

/// 参照球の半径が光束より大きければ（ぼけていても）OPD は決まる。アフォーカルなら像面の位置によらない
#[test]
fn defocused_and_afocal_systems_still_have_an_opd() {
    let defocused = project("defocused", 60.0, false);
    let afocal = project("afocal", 10.0, true);
    for f in [&defocused, &afocal] {
        let (ok, _, err) = run(&["wavefront", f, "--n", "32"]);
        assert!(ok, "{f}: {err}");
    }
}

/// スポットは OPD によらないので、RMS の一覧はスポットを出し、波面とストレール比だけを空にして注意を付ける（直す前は残った
/// 光線だけでストレール比 1 と出た）
#[test]
fn rms_keeps_the_spot_and_leaves_out_the_wavefront() {
    let miss = project("rms", 10.0, false);
    let (ok, out, err) = run(&["rms", &miss, "--points", "2", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    for r in v["rms"].as_array().unwrap() {
        assert!((r["spot"].as_f64().unwrap() - 32.6055).abs() < 1e-3, "{r}");
        assert!(r["wfe"].is_null() && r["strehl"].is_null(), "{r}");
    }
    let w = v["warnings"].as_array().unwrap();
    assert_eq!(w.len(), 2, "{w:?}");
    assert!(w[0]
        .as_str()
        .unwrap()
        .contains("don't reach the OPD reference sphere"));
}
