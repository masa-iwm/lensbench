//! `lensbench zoom`・`lensbench swap`

use std::process::Command;

fn run(args: &[&str]) -> (bool, serde_json::Value, String) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(args)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    (
        o.status.success(),
        serde_json::from_str(&out).unwrap_or(serde_json::Value::Null),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

const ZOOM: &str = "examples/projects/P17_zoom_three_groups.json";
const SWAP: &str = "examples/projects/P18_swap_two.json";

#[test]
fn zoom_project_states() {
    let (ok, v, err) = run(&[
        "zoom",
        ZOOM,
        "--glass-dir",
        "tests/glass",
        "--var",
        "G2.shift",
        "--var",
        "G3.shift=-10:30",
        "--efl",
        "95,110,130",
        "--steps",
        "1",
        "--json",
    ]);
    assert!(ok, "{err}");
    let p = v["path"].as_array().unwrap();
    assert_eq!(p.len(), 5);
    assert_eq!(p[0]["state"], "wide");
    assert_eq!(p[1]["state"], serde_json::Value::Null);
    assert_eq!(p[4]["state"], "tele");
    for (i, t) in [(0, 95.0), (2, 110.0), (4, 130.0)] {
        let e = p[i]["efl"].as_f64().unwrap();
        assert!((e - t).abs() < 1e-8 * t, "{e} {t}");
    }
    assert!(p[4]["G3.shift"].as_f64().unwrap() > p[0]["G3.shift"].as_f64().unwrap());
    assert_eq!(v["warnings"].as_array().unwrap().len(), 0);
    // 状態の選び方と目標の数の誤り
    let (ok, v, _) = run(&[
        "zoom",
        ZOOM,
        "--glass-dir",
        "tests/glass",
        "--states",
        "wide,tele",
        "--var",
        "G2.shift",
        "--var",
        "G3.shift",
        "--efl",
        "95,130",
        "--json",
    ]);
    assert!(ok);
    assert_eq!(v["path"].as_array().unwrap().len(), 2);
    let (ok, _, err) = run(&[
        "zoom",
        ZOOM,
        "--glass-dir",
        "tests/glass",
        "--var",
        "G2.shift",
        "--efl",
        "95,130",
    ]);
    assert!(!ok && err.contains("2 targets"), "{err}");
}

#[test]
fn zoom_zmx_config() {
    // .zmx の構成（1 つ）: 像面の手前の間隔で焦点距離を合わせる（A0 の面 3 の厚さ）
    let (ok, v, err) = run(&[
        "zoom",
        "tests/refs/A0/system.zmx",
        "--glass-dir",
        "tests/glass",
        "--states",
        "1",
        "--var",
        "3.t",
        "--efl",
        "53",
        "--json",
    ]);
    assert!(ok, "{err}");
    let p = &v["path"][0];
    assert_eq!(p["state"], "1");
    assert!((p["efl"].as_f64().unwrap() - 53.0).abs() < 1e-6);
}

#[test]
fn swap_search() {
    let dir = std::env::temp_dir().join(format!("lb-swap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let spec = dir.join("spec.json");
    std::fs::write(
        &spec,
        r#"{"slots": [{"block": "A", "filter": {"efl": [40, null]}},
                      {"block": "B", "parts": [{"vendor": "LB", "part": "ACH-45"}]}],
            "vars": ["gap.t=0.5:20", "bfl.t=1:200"], "iters": 15}"#,
    )
    .unwrap();
    let spec = spec.to_string_lossy().into_owned();
    let (ok, v, err) = run(&[
        "swap",
        SWAP,
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses/LB",
        "--spec",
        &spec,
        "--top",
        "2",
        "--json",
    ]);
    assert!(ok, "{err}");
    let n = v["count"].as_u64().unwrap();
    assert!(n >= 3, "{v}");
    assert_eq!(v["slots"][1], 1);
    let r = v["results"].as_array().unwrap();
    assert_eq!(r.len(), 2);
    assert!(r[0]["merit"].as_f64().unwrap() <= r[1]["merit"].as_f64().unwrap());
    assert_eq!(r[0]["lenses"][1]["part"], "ACH-45");
    // --out で JSONL に書き出し、もう一度回すと続き（全部書いてあるので回さない）で同じ結果
    let out = dir.join("r.jsonl");
    let _ = std::fs::remove_file(&out);
    let out_s = out.to_string_lossy().into_owned();
    let args = [
        "swap",
        SWAP,
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses/LB",
        "--spec",
        &spec,
        "--top",
        "2",
        "--json",
        "--out",
        &out_s,
    ];
    let (ok, v1, err) = run(&args);
    assert!(ok, "{err}");
    assert_eq!(v1["results"], v["results"]);
    let n1 = std::fs::read_to_string(&out).unwrap().lines().count();
    assert_eq!(n1 as u64, 1 + n);
    let (ok, v2, _) = run(&args);
    assert!(ok);
    assert_eq!(v2["results"], v["results"]);
    assert_eq!(std::fs::read_to_string(&out).unwrap().lines().count(), n1);
    // カタログが無ければ誤り
    let (ok, _, _) = run(&["swap", SWAP, "--glass-dir", "tests/glass", "--spec", &spec]);
    assert!(!ok);
}

/// zoom は --var を省くとプロジェクトの design.zoom（GUI のズームのパネルの保存の形）を使い、明示した引数が上書きする
#[test]
fn zoom_reads_the_project_design() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let dir = std::env::temp_dir().join(format!("lb-zoom-design-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{root}/{ZOOM}")).unwrap()).unwrap();
    // mid は解かない（目標は書いてあっても使わない）
    v["design"] = serde_json::json!({ "zoom": {
        "states": {
            "wide": { "on": true, "target": "95" },
            "mid": { "on": false, "target": "110" },
            "tele": { "on": true, "target": "130" }
        },
        "vars": [
            { "name": "G2.shift", "lo": "", "hi": "" },
            { "name": "G3.shift", "lo": "-10", "hi": "30" },
            { "name": "", "lo": "", "hi": "" }
        ],
        "pmag": false, "steps": 0, "merit": "spot", "reference": "centroid",
        "rings": 3, "iters": 50, "tol": 1e-8
    }});
    let f = dir.join("p.json");
    std::fs::write(&f, v.to_string()).unwrap();
    let f = f.to_str().unwrap();
    let zoom = |extra: &[&str]| {
        let mut a = vec!["zoom", f, "--glass-dir", "tests/glass", "--json"];
        a.extend_from_slice(extra);
        run(&a)
    };
    let states = |v: &serde_json::Value| -> Vec<serde_json::Value> {
        v["path"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["state"].clone())
            .collect()
    };
    let efl = |v: &serde_json::Value, i: usize| v["path"][i]["efl"].as_f64().unwrap();
    let (ok, r, err) = zoom(&[]);
    assert!(ok, "{err}");
    assert_eq!(states(&r), ["wide", "tele"], "{r}");
    assert!((efl(&r, 0) - 95.0).abs() < 1e-6 && (efl(&r, 1) - 130.0).abs() < 1e-6);
    // --steps は上書き、--states は選びと並びを置き換え、目標は行の名前で引く
    let (ok, r, err) = zoom(&["--steps", "1"]);
    assert!(ok, "{err}");
    assert_eq!(states(&r).len(), 3, "{r}");
    let (ok, r, err) = zoom(&["--states", "wide,mid,tele"]);
    assert!(ok, "{err}");
    assert_eq!(states(&r), ["wide", "mid", "tele"], "{r}");
    assert!((efl(&r, 1) - 110.0).abs() < 1e-6, "{r}");
    // --efl は目標をすべて置き換える
    let (ok, r, err) = zoom(&["--efl", "100,125"]);
    assert!(ok, "{err}");
    assert!((efl(&r, 0) - 100.0).abs() < 1e-6 && (efl(&r, 1) - 125.0).abs() < 1e-6);
    // --var は解くパラメータを置き換える（G3.shift だけで目標に届く）
    let (ok, r, err) = zoom(&["--var", "G3.shift"]);
    assert!(ok, "{err}");
    assert!(r["path"][0].get("G2.shift").is_none(), "{r}");
    // 数でない目標は誤り（どこの値かを言う）
    v["design"]["zoom"]["states"]["tele"]["target"] = serde_json::json!("x");
    std::fs::write(f, v.to_string()).unwrap();
    let (ok, _, err) = zoom(&[]);
    assert!(
        !ok && err.contains("design.zoom") && err.contains("tele"),
        "{err}"
    );
    // design.zoom も --var も無ければ誤り
    v.as_object_mut().unwrap().remove("design");
    std::fs::write(f, v.to_string()).unwrap();
    let (ok, _, err) = zoom(&[]);
    assert!(!ok && err.contains("--var"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}
