//! 一度きりの変換（`lensbench project upgrade`、`lensbench_project::upgrade`）

use lensbench_project::sysfile;
use lensbench_project::upgrade::upgrade;
use serde_json::{json, Value};

/// 版 2 のシステムファイル（無限遠の物体、モデルガラス）
fn v2_system() -> Value {
    json!({
        "format": "lensbench-system", "format_version": 2, "hash": "sha256:0000",
        "system": {
            "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 10.0},
            "fields": {"points": [[0.0, 0.0], [0.0, 3.0]]},
            "surfaces": [
                {"object": true, "t": {"$f": "inf"}},
                {"stop": true, "shape": {"conic": {"c": 0.02}}, "semi": 6.0, "t": 5.0,
                 "medium": {"model": {"nd": 1.5168, "vd": 64.17}}},
                {"shape": {"conic": {"c": -0.02}}, "semi": "auto", "t": 40.0},
                {"image": true}
            ]
        }
    })
}

/// 版 2 のシステムファイルを版 3 に: 無限遠（`{"$f": "inf"}`）を保ち、hash を作り直すので注意なしで読める
#[test]
fn system_v2_with_an_infinite_object_reads_without_warnings() {
    let mut v = v2_system();
    assert!(upgrade(&mut v).unwrap());
    assert_eq!(v["format_version"], 3);
    let s = &v["system"]["surfaces"];
    assert_eq!(s[0]["t"], json!({"$f": "inf"}));
    assert_eq!(
        (&s[1]["c"], &s[1]["medium"]["n"]),
        (&json!(0.02), &json!(1.5168))
    );
    // 半直径 auto は省略（自動）
    assert!(s[2].get("semi").is_none(), "{}", s[2]);
    let (sys, meta, warn) = sysfile::from_str(&v.to_string()).unwrap();
    assert!(warn.is_empty(), "{warn:?}");
    assert_eq!(v["hash"], json!(meta.hash));
    assert!(sys.surfaces[0].t.is_infinite());
    // 2 度目は変えない
    assert!(!upgrade(&mut v).unwrap());
}

/// 版 1 のプロジェクト: 面の綴りを書き換え、形式の版を付ける
#[test]
fn project_v1_surfaces_take_the_new_spelling() {
    let mut v = json!({
        "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 6},
        "blocks": [
            {"type": "stop"},
            {"type": "air", "t": 5},
            {"type": "lens", "source": {"surfaces": [
                {"radius": 50, "t": 4, "glass": "N-BK7", "semi": 8, "coat": "AR"},
                {"radius": null, "semi": 8, "tilt": [0.05, 0]}]}},
            {"type": "surfaces", "surfaces": [{"coordbrk": [0, 0, 1, 0, 0], "order": 1}]},
            {"type": "air", "t": 30}
        ]
    });
    assert!(upgrade(&mut v).unwrap());
    assert_eq!(
        (&v["format"], &v["format_version"]),
        (&json!("lensbench-project"), &json!(2))
    );
    let l = &v["blocks"][2]["source"]["surfaces"];
    assert_eq!(
        (&l[0]["medium"], &l[0]["coating"]),
        (&json!("N-BK7"), &json!("AR"))
    );
    assert!(l[1].get("radius").is_none());
    assert_eq!(l[1]["before"]["tilt"], json!([0.05, 0.0, 0.0]));
    assert_eq!(l[1]["after"], "reverse");
    let cb = &v["blocks"][3]["surfaces"][0]["coordinate_break"];
    assert_eq!((&cb["tilt"][0], &cb["order"]), (&json!(1.0), &json!(1)));
    lensbench_project::Project::from_json(&v.to_string()).unwrap();
    assert!(!upgrade(&mut v).unwrap());
}
