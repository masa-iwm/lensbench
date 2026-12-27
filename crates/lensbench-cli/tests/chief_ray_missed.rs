//! 光線エイミングなしの広角の系で、軸外の主光線だけが像面に届かないとき: 届く視野の結果を出し、届かない視野は注意にして、
//! 光線エイミングを案内する。設定は変えない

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

/// 強い凹メニスカスを前に置いた広角（視野 0°・40°・75°、開口は絞りの径）。近軸の入射瞳へ向けた 75° の主光線は面 2 で外れる
const WIDE: &str = r#"VERS 140124 258 36214
MODE SEQ
UNIT MM X W X CM MR CPMM
FLOA
GCAT SCHOTT
FTYP 0 0 3 1 0 0 0 1
XFLN 0 0 0
YFLN 0 40 75
FWGN 1 1 1
WAVM 1 0.55 1
PWAV 1
SURF 0
  TYPE STANDARD
  CURV 0 0 0 0 0 ""
  DISZ INFINITY
  DIAM 0 0 0 0 1 ""
SURF 1
  TYPE STANDARD
  CURV 0.025 0 0 0 0 ""
  DISZ 1.5
  DIAM 14 0 0 0 1 ""
  GLAS N-BK7 0 0 1.5 60
SURF 2
  TYPE STANDARD
  CURV 0.125 0 0 0 0 ""
  DISZ 14
  DIAM 9 0 0 0 1 ""
SURF 3
  TYPE STANDARD
  CURV 0.03333333333333333 0 0 0 0 ""
  DISZ 4
  DIAM 15 0 0 0 1 ""
  GLAS N-BK7 0 0 1.5 60
SURF 4
  TYPE STANDARD
  CURV -0.05555555555555555 0 0 0 0 ""
  DISZ 6
  DIAM 15 0 0 0 1 ""
SURF 5
  STOP
  TYPE STANDARD
  CURV 0 0 0 0 0 ""
  DISZ 1
  DIAM 1.5 1 0 0 1 ""
SURF 6
  TYPE STANDARD
  CURV 0.04 0 0 0 0 ""
  DISZ 2
  DIAM 7 0 0 0 1 ""
  GLAS N-BK7 0 0 1.5 60
SURF 7
  TYPE STANDARD
  CURV -0.1111111111111111 0 0 0 0 ""
  DISZ 14.3
  DIAM 7 0 0 0 1 ""
SURF 8
  TYPE STANDARD
  CURV 0 0 0 0 0 ""
  DISZ 0
  DIAM 20 0 0 0 1 ""
"#;

/// WIDE を書いたファイル。aiming なら実光線エイミングを足す
fn wide(name: &str, aiming: bool) -> String {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("chief_{name}.zmx"));
    let z = if aiming {
        WIDE.replacen("SURF 0", "RAIM 0 2 1 1 0 0 0\nSURF 0", 1)
    } else {
        WIDE.to_string()
    };
    std::fs::write(&p, z).unwrap();
    p.to_string_lossy().into_owned()
}

fn field_numbers(v: &serde_json::Value, key: &str) -> Vec<u64> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["field"].as_u64().unwrap())
        .collect()
}

const ADVICE: &str = "Ray aiming is off; for a wide field, try turning it on";

#[test]
fn fields_whose_chief_ray_arrives_keep_their_wavefront() {
    let off = wide("off", false);
    for cmd in ["wavefront", "zernike"] {
        let (ok, out, err) = run(&[cmd, &off]);
        assert!(ok, "{cmd}: {err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(field_numbers(&v, cmd), [1, 2], "{cmd}");
        let w = v["warnings"].as_array().unwrap();
        assert_eq!(w.len(), 1, "{cmd}: {w:?}");
        let w = w[0].as_str().unwrap();
        assert!(
            w.starts_with("field 3: the chief ray (wavelength 1) doesn't reach the image")
                && w.ends_with(ADVICE),
            "{cmd}: {w}"
        );
        // 1 視野だけ頼んだときと同じ値
        let (ok, one, err) = run(&[cmd, &off, "--field", "2"]);
        assert!(ok, "{cmd}: {err}");
        let one: serde_json::Value = serde_json::from_str(&one).unwrap();
        assert_eq!(v[cmd][1], one[cmd][0], "{cmd}");
        // 届かない視野だけなら誤り（どの視野かと案内を言う）
        let (ok, _, err) = run(&[cmd, &off, "--field", "3"]);
        assert!(!ok, "{cmd}");
        assert!(
            err.contains("field 3: the chief ray") && err.contains(ADVICE),
            "{cmd}: {err}"
        );
    }
}

/// 1 本も届かない視野のスポットは値が空になるので、理由の注意を付ける
#[test]
fn an_empty_spot_says_why() {
    let (ok, out, err) = run(&["spot", &wide("spot", false)]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["spot"][2]["rms_centroid"].is_null());
    assert_eq!(
        v["warnings"],
        serde_json::json!([format!(
            "field 3: no ray of the field reaches the image. {ADVICE}"
        )])
    );
}

/// 案内のとおりエイミングを入れると、全部の視野が計算できて注意が無い
#[test]
fn ray_aiming_brings_every_field_to_the_image() {
    let on = wide("on", true);
    for cmd in ["wavefront", "zernike", "spot"] {
        let (ok, out, err) = run(&[cmd, &on]);
        assert!(ok, "{cmd}: {err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(field_numbers(&v, cmd), [1, 2, 3], "{cmd}");
        assert!(v.get("warnings").is_none(), "{cmd}: {out}");
    }
}

/// 実像高の視野へ実光線の主光線が届かないときも、エイミングなしなら同じ案内を付け、ずれを「NaN」と書かない
#[test]
fn a_real_image_height_out_of_reach_gives_the_advice() {
    let real = |name: &str, aiming: bool| {
        let p = wide(name, aiming);
        let z = std::fs::read_to_string(&p).unwrap();
        let z = z.replacen("FTYP 0", "FTYP 3", 1);
        std::fs::write(&p, z.replacen("YFLN 0 40 75", "YFLN 0 1 500", 1)).unwrap();
        let (ok, _, err) = run(&["spot", &p]);
        assert!(!ok && err.contains("no real chief ray reaches it"), "{err}");
        assert!(!err.contains("NaN"), "{err}");
        err
    };
    assert!(real("real_off", false).contains(ADVICE));
    assert!(!real("real_on", true).contains(ADVICE));
}

/// 主光線が開口でけられただけ（絞りの中央遮蔽）なら、エイミングを入れても変わらないので勧めない
#[test]
fn a_chief_ray_behind_a_central_obscuration_gets_no_advice() {
    let z = WIDE
        .replacen("  STOP\n", "  STOP\n  OBSC 0 0.4 0\n", 1)
        .replacen("YFLN 0 40 75", "YFLN 0 10 40", 1);
    assert!(z.contains("OBSC") && z.contains("YFLN 0 10 40"));
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("chief_obscured.zmx");
    std::fs::write(&p, z).unwrap();
    let f = p.to_string_lossy().into_owned();
    for args in [
        &["relative-illumination", &f, "--points", "3"][..],
        &["encircled", &f, "--method", "geometric", "--field", "1"],
    ] {
        let (ok, _, err) = run(args);
        assert!(
            !ok && err.contains("the chief ray doesn't reach the image"),
            "{args:?}: {err}"
        );
        assert!(!err.contains("Ray aiming"), "{args:?}: {err}");
    }
    let (ok, out, err) = run(&["spot", &f]);
    assert!(ok && !out.contains("warnings"), "{err}");
}
