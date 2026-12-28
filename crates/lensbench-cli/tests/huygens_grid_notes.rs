//! 像の格子が PSF を覆っていない Huygens MTF は、`psf --huygens` と同じ注意を出す（huygens-mtf・surface-mtf は視野ごと、
//! 掃引の mtf-focus・mtf-field・mtf-map はいちばん悪い点の 1 行）。覆っている系には出さない

use std::process::Command;

/// 収差が大きく、既定の格子に光の 1 割も入らない系
const TILTED: &str = "examples/projects/P1_tilted.json";
/// 既定の格子が PSF を覆う系
const COVERED: &str = "tests/refs/A0/system.zmx";

fn warnings(args: &[&str]) -> Vec<String> {
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args(args)
        .args(["--glass-dir", "tests/glass", "--json"])
        .env_remove("LENSBENCH_GLASSCAT")
        .env("LENSBENCH_LANG", "en")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{args:?}: {err}");
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    // 注意が無いとき、欄ごと省く解析がある（surface-mtf）
    (v["warnings"].as_array().into_iter().flatten())
        .map(|w| w.as_str().unwrap().to_string())
        .collect()
}

/// 注意のうち Huygens PSF の格子のもの
fn grid_notes(args: &[&str]) -> Vec<String> {
    let mut w = warnings(args);
    w.retain(|w| w.contains("Huygens PSF: "));
    w
}

#[test]
fn the_mtf_has_the_notes_of_its_psf() {
    let one = ["--field", "1", "--wave", "1"];
    let run = |cmd: &str, extra: &[&str]| {
        let mut a = vec![cmd, TILTED];
        a.extend(one);
        a.extend(extra);
        grid_notes(&a)
    };
    let psf = run("psf", &["--huygens"]);
    assert!(
        psf.iter()
            .any(|w| w.starts_with("field 1: ") && w.contains("% of the light")),
        "{psf:?}"
    );
    assert_eq!(run("huygens-mtf", &["--freq-steps", "2"]), psf);
    // 瞳を粗くすると、位相差の注意も同じ
    let pupil = ["--pupil", "128"];
    let psf = run("psf", &["--huygens", pupil[0], pupil[1]]);
    assert_eq!(psf.len(), 2, "{psf:?}");
    assert_eq!(
        run("huygens-mtf", &["--freq-steps", "2", pupil[0], pupil[1]]),
        psf
    );
    assert_eq!(
        run("surface-mtf", &["--method", "huygens", pupil[0], pupil[1]]),
        psf
    );
}

#[test]
fn a_sweep_names_its_worst_point_once() {
    let huy = ["--method", "huygens", "--wave", "1", "--freqs", "10"];
    for (cmd, total, extra) in [
        ("mtf-focus", 3, &["--field", "1", "--points", "3"][..]),
        ("mtf-field", 3, &["--points", "3"][..]),
        ("mtf-map", 4, &["--nx", "2", "--ny", "2"][..]),
    ] {
        let mut a = vec![cmd, TILTED];
        a.extend(huy);
        a.extend(extra);
        let w = grid_notes(&a);
        let cut: Vec<_> = (w.iter())
            .filter(|w| w.contains("the image grid does not cover the PSF"))
            .collect();
        assert_eq!(cut.len(), 1, "{cmd}: {w:?}");
        assert!(
            cut[0].contains(&format!("at {total} of the {total} points")),
            "{cmd}: {w:?}"
        );
        let at = if cmd == "mtf-focus" {
            "at shift "
        } else {
            "at normalized field "
        };
        assert!(cut[0].contains(at), "{cmd}: {w:?}");
        assert_eq!(cmd == "mtf-focus", cut[0].starts_with("field 1: "), "{w:?}");
    }
    // 正規化視野の刻みの丸め誤差の桁は出さない
    let mut a = vec!["mtf-map", TILTED, "--nx", "3", "--ny", "3"];
    a.extend(huy);
    let w = grid_notes(&a).join(" ");
    assert!(w.contains("at normalized field (-0.35, 0.35)"), "{w}");
}

#[test]
fn a_covered_psf_has_no_note() {
    let huy = ["--method", "huygens", "--freqs", "10"];
    for (cmd, extra) in [
        ("huygens-mtf", &["--freq-steps", "2"][..]),
        (
            "surface-mtf",
            &["--method", "huygens", "--pupil", "128"][..],
        ),
        ("mtf-focus", &["--range", "0", "--points", "1"][..]),
        ("mtf-field", &["--points", "2"][..]),
        ("mtf-map", &["--nx", "2", "--ny", "1"][..]),
    ] {
        let mut a = vec![cmd, COVERED];
        if cmd.starts_with("mtf-") {
            a.extend(huy);
        }
        a.extend(extra);
        let w = grid_notes(&a);
        assert!(w.is_empty(), "{cmd}: {w:?}");
    }
}
