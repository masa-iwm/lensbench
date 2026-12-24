//! `lensbench_engine::params` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use serde_json::json;

use lensbench_engine::params::*;

#[test]
fn mtf_args_have_types() {
    let v = analysis_args("mtf").unwrap();
    let get = |n: &str| v.iter().find(|x| x["name"] == n).cloned();
    assert!(get("glass_dir").is_none() && get("file").is_none());
    assert!(get("field").is_some());
    assert!(analysis_args("no-such").is_none());
    // 求め方は選択肢、省けない引数
    assert_eq!(
        get("method").unwrap()["choices"],
        json!(["auto", "interp", "direct", "fft"])
    );
    assert!(get("freqs").unwrap().get("required").is_none());
    let mf = analysis_args("mtf-focus").unwrap();
    let f = mf.iter().find(|x| x["name"] == "freqs").unwrap();
    assert_eq!(f["required"], true);
}

/// GUI に並べる解析（layout::ANALYSES と同じ並び）はどれも設定の項目が引け、型は決まったもののどれか
#[test]
fn gui_analyses_have_args() {
    let cmds = [
        "spot",
        "mtf",
        "wavefront",
        "zernike",
        "rms",
        "psf",
        "geo-mtf",
        "huygens-mtf",
        "mtf-field",
        "mtf-focus",
        "interference",
        "info",
        "elements",
        "ghost",
        "mech-check",
        "pop",
        "rays",
        "coatings",
    ];
    for c in cmds {
        for a in analysis_args(c).unwrap_or_else(|| panic!("{c}")) {
            let t = a["type"].as_str().unwrap();
            assert!(
                [
                    "num", "count", "int", "flag", "str", "choice", "nums", "path", "paths",
                    "json", "surface", "surfaces"
                ]
                .contains(&t),
                "{c} {a}"
            );
            assert_eq!(t == "choice", a.get("choices").is_some(), "{a}");
        }
    }
    let c = analysis_args("coatings").unwrap();
    assert_eq!(c[0]["name"], "table");
    assert_eq!(c[0]["repeat"], true);
    let rms = analysis_args("rms").unwrap();
    let r = rms.iter().find(|a| a["name"] == "reference").unwrap();
    assert_eq!(r["default"], "centroid");
}
