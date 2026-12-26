//! 角度の視野がちょうど 90° のときと、その前後・90° を超える視野: 値は角度について滑らかにつながる（回帰。前は 90° では
//! 計算できず、その前後 0.01° ほどでは光線が抜けた値を注意なしに出し、相対照度は 89°・90.01° でも桁の違う値を出した）

use std::path::PathBuf;
use std::process::Command;

fn run(args: &[&str]) -> (bool, String, String) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(args)
        .args(["--glass-dir", "tests/glass", "--json"])
        .env_remove("LENSBENCH_GLASSCAT")
        .env("LENSBENCH_LANG", "en")
        .output()
        .unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

/// 半径 10 mm の球面のガラスの中、頂点から 4 mm に半径 0.3 mm の絞り（実光線エイミング）。横から来る光も絞りの中心を通る。
/// 視野 3 が (@X@, @Y@)
const DOME: &str = r#"VERS 140124 258 36214
MODE SEQ
UNIT MM X W X CM MR CPMM
FLOA
GCAT SCHOTT
FTYP 0 0 3 1 0 0 0 1
XFLN 0 0 @X@
YFLN 0 50 @Y@
FWGN 1 1 1
WAVM 1 0.55 1
PWAV 1
RAIM 0 2 1 1 0 0 0
SURF 0
  TYPE STANDARD
  CURV 0 0 0 0 0 ""
  DISZ INFINITY
  DIAM 0 0 0 0 1 ""
SURF 1
  TYPE STANDARD
  CURV 0.1 0 0 0 0 ""
  DISZ 4
  DIAM 0 0 0 0 1 ""
  GLAS N-BK7 0 0 1.5 60
SURF 2
  STOP
  TYPE STANDARD
  CURV 0 0 0 0 0 ""
  DISZ 20
  DIAM 0.3 1 0 0 1 ""
  GLAS N-BK7 0 0 1.5 60
SURF 3
  TYPE STANDARD
  CURV 0 0 0 0 0 ""
  DISZ 0
  DIAM 0 0 0 0 1 ""
"#;

fn dome(name: &str, x: &str, y: &str) -> String {
    dome_with(name, x, y, "")
}

fn dome_with(name: &str, x: &str, y: &str, surf1: &str) -> String {
    let curv = "  CURV 0.1 0 0 0 0 \"\"\n";
    let text = DOME.replace(curv, &format!("{curv}{surf1}"));
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("field90_{name}_{x}_{y}.zmx"));
    std::fs::write(&p, text.replace("@X@", x).replace("@Y@", y)).unwrap();
    p.to_string_lossy().into_owned()
}

fn json(args: &[&str]) -> serde_json::Value {
    let (ok, out, err) = run(args);
    assert!(ok, "{args:?}: {err}");
    serde_json::from_str(&out).unwrap()
}

/// 視野 3 の [スポットの RMS, 主光線の像高, 波面の RMS, 相対照度]
fn values(name: &str, x: &str, y: &str) -> [f64; 4] {
    values_of(&dome(name, x, y))
}

fn values_of(f: &str) -> [f64; 4] {
    let s = json(&["spot", f, "--field", "3"]);
    let r = &s["spot"][0];
    let n = |v: &serde_json::Value| v.as_f64().unwrap_or(f64::NAN);
    // 光線は 1 本も抜けない
    let c = &r["rays"];
    let lost = ["vignetted", "missed", "tir", "aim_failed"].map(|k| c[k].as_u64().unwrap());
    assert_eq!(lost, [0; 4], "{f}: {c}");
    let w = json(&["wavefront", f, "--field", "3"]);
    let ri = json(&["relative-illumination", f, "--points", "3"]);
    [
        n(&r["rms_centroid"]),
        n(&r["chief"][0]).hypot(n(&r["chief"][1])),
        n(&w["wavefront"][0]["rms"]),
        n(&ri["relative"][2]),
    ]
}

#[test]
fn values_run_smoothly_through_90_degrees() {
    smooth("y", "", ["89", "91"]);
}

/// 面 1 が円錐面・偶数次非球面でも同じ（面をほぼ横切る光線の交点の式の、円錐定数の項と、非球面の反復の始まり）
#[test]
fn conic_and_aspheric_first_surfaces_run_smoothly_too() {
    smooth("conic", "  CONI -0.6\n", ["89.5", "90.5"]);
    smooth("oblate", "  CONI 0.5\n", ["89.5", "90.5"]);
    smooth(
        "asph",
        "  TYPE EVENASPH\n  CONI -0.6\n  PARM 2 1e-5\n",
        ["89.5", "90.5"],
    );
}

/// `surf1` は面 1 に足す行、`wide` は少し離れた両側の角度（相対照度の 2 次の差が大きい面では狭くとる）
fn smooth(name: &str, surf1: &str, wide: [&str; 2]) {
    let at = |y: &str| values_of(&dome_with(name, "0", y, surf1));
    let mid = at("90");
    // すぐ隣はほとんど同じ、少し離れた両側の平均も 90° の値（2 次の差だけ）
    for (a, b, tol) in [
        ("89.99999", "90.00001", 1e-5),
        ("89.99", "90.01", 1e-5),
        (wide[0], wide[1], 5e-3),
    ] {
        let (a, b) = (at(a), at(b));
        for k in 0..4 {
            let m = 0.5 * (a[k] + b[k]);
            assert!(
                (m / mid[k] - 1.0).abs() < tol,
                "{name} {k}: {a:?} {mid:?} {b:?}"
            );
            // 角度について単調（この系では 85° から 95° までどの値も単調）
            assert!(
                (mid[k] - a[k]) * (b[k] - mid[k]) > 0.0,
                "{name} {k}: {a:?} {mid:?} {b:?}"
            );
        }
    }
}

/// 回転対称な系なので、x の向き・負の角度でも同じ像高・波面・相対照度
#[test]
fn every_direction_gives_the_same_90_degrees() {
    let y = values("dir", "0", "90");
    for (a, b) in [("90", "0"), ("-90", "0"), ("0", "-90")] {
        let v = values("dir", a, b);
        for k in 1..4 {
            assert!(
                (v[k] / y[k] - 1.0).abs() < 1e-3,
                "({a}, {b}) {k}: {v:?} {y:?}"
            );
        }
    }
}

/// 90° 以上の視野に無い近軸の量は、巨大な数でなく「無い」と出す。x・y とも 90° は向きが決まらない
#[test]
fn paraxial_quantities_of_90_degrees_are_not_defined() {
    let f = dome("parax", "0", "90");
    assert!(json(&["info", &f])["paraxial_image_height"].is_null());
    let (ok, _, err) = run(&["seidel", &f]);
    assert!(!ok && err.contains("below 90 degrees"), "{err}");
    let (ok, _, err) = run(&["spot", &dome("parax", "90", "90"), "--field", "3"]);
    assert!(!ok && err.contains("both angles are 90°"), "{err}");
}

/// 偏光の解析も 90° の前後でつながる。直線偏光 45° の瞳の図は、入射の y の偏光の符号の反転を捕まえる（偏光なしの透過率では
/// 分からない）。x の向きの視野は、90° で基底の x 軸（x の射影）の向きが裏返るが、強度と偏光の形は変わらない
#[test]
fn polarization_runs_smoothly_through_90_degrees() {
    let nums = |v: &serde_json::Value| -> Vec<f64> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap_or(f64::NAN))
            .collect()
    };
    let at = |x: &str, y: &str| {
        let f = dome("pol", x, y);
        let map = [
            "pol-pupil-map",
            &f,
            "--field",
            "3",
            "--jx",
            "1",
            "--jy",
            "1",
            "--sampling",
            "5",
        ];
        let m = json(&map);
        let mut v: Vec<f64> = ["ex", "ey", "intensity"]
            .iter()
            .flat_map(|k| nums(&m[*k]))
            .collect();
        assert_eq!(v.len(), 39, "{m}");
        let t = json(&["transmission", &f]);
        assert_eq!(t["warnings"].as_array().unwrap().len(), 0, "{t}");
        v.push(t["fields"][2]["total"].as_f64().unwrap_or(f64::NAN));
        // 1 本の光線の表の最初の道のりは、頂点の面と交わらない 90° でも有限
        let (hx, hy) = if y == "0" { ("1", "0") } else { ("0", "1") };
        let r = json(&["pol-ray-trace", &f, "--hx", hx, "--hy", hy]);
        let tau = r["surfaces"][0]["tau"].as_f64().unwrap_or(f64::NAN);
        assert!(
            tau.abs() < if x == "90" || y == "90" { 10.0 } else { 1e8 },
            "{r}"
        );
        v
    };
    for axis in ["x", "y"] {
        let on = |a: &str| if axis == "x" { at(a, "0") } else { at("0", a) };
        let mid = on("90");
        for a in ["89.99999", "90.00001"] {
            for (k, (p, q)) in on(a).iter().zip(&mid).enumerate() {
                assert!((p - q).abs() < 1e-6, "{axis} {a} {k}: {p} {q}");
            }
        }
    }
}
