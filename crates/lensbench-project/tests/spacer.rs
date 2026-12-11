//! 間隔環で空気の厚さを決める（機構部品の `gap`）: 手計算の矢高の式と比べる

use lensbench_project::{expand, Env, ExpandOpts, Expansion, Project};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

/// 平行光（EPD 6）が単レンズ L1（R 50 / −50）、空気 d、単レンズ L2（r2 の 2 面、reversed）を通る系。玉の半直径は 10、
/// 機械半径は 12。
/// 機構部品 S は内径 bore・長さ 3 の間隔環で、空気 d を決める
fn project(r2: [f64; 2], reversed: bool, bore: f64) -> Project {
    Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 6}},
        "fields": {{"points": [[0, 0]]}},
        "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 5}},
          {{"type": "lens", "id": "L1", "source": {{"surfaces": [{{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 10, "mech": 12}}, {{"radius": -50, "semi": 10, "mech": 12}}]}}}},
          {{"type": "air", "id": "d", "t": 20}},
          {{"type": "lens", "id": "L2", "reversed": {reversed}, "source": {{"surfaces": [{{"radius": {a}, "t": 3, "medium": "N-BK7", "semi": 10, "mech": 12}}, {{"radius": {b}, "semi": 10, "mech": 12}}]}}}},
          {{"type": "air", "t": 40}}],
        "mechanics": [{{"name": "S", "mech": {{"bores": [{{"z0": 0, "z1": 3, "diameter": {bore}}}], "length": 3, "outer_diameter": 25.4}}, "gap": "d"}}]}}"#,
        a = r2[0],
        b = r2[1],
    ))
    .unwrap()
}

fn run(p: &Project) -> Expansion {
    expand(p, &env(), &ExpandOpts::default()).unwrap()
}

/// 球面の矢高（曲率半径 r、高さ h）
fn sag(r: f64, h: f64) -> f64 {
    let c = 1.0 / r;
    c * h * h / (1.0 + (1.0 - c * c * h * h).sqrt())
}

#[test]
fn spacer_sets_the_gap_from_the_sags_at_its_inner_edge() {
    // 面の番号: 1 絞り、2・3 が L1、4・5 が L2。空気 d は面 3 の厚さ
    for (r2, reversed, front) in [([40.0, -80.0], false, 40.0), ([40.0, -80.0], true, 80.0)] {
        let x = run(&project(r2, reversed, 22.0));
        let s = &x.system;
        let want = 3.0 + sag(-50.0, 11.0) - sag(front, 11.0);
        assert!(
            (s.surfaces[3].t - want).abs() < 1e-9,
            "reversed {reversed}: {} vs {want}",
            s.surfaces[3].t
        );
        // 環は前の面（面 3）の当たる所に置く
        let m = &s.mechanics[0];
        assert_eq!(m.surface, 3);
        assert!((m.offset[2] - sag(-50.0, 11.0)).abs() < 1e-12);
        // 環の後ろの端は次の面の当たる所
        let back = s.surfaces[3].t + sag(front, 11.0);
        assert!((m.offset[2] + 3.0 - back).abs() < 1e-9);
        assert!(
            !x.notes.iter().any(|n| n.text.contains("spacer")),
            "{:?}",
            x.notes
        );
    }
}

#[test]
fn spacer_notes_concave_faces_and_small_bores() {
    // L2 の前の面が凹（R −30）: 環は内径の縁でなく外で当たる
    let x = run(&project([-30.0, 30.0], false, 22.0));
    let texts: Vec<String> = x.notes.iter().map(|n| n.text.clone()).collect();
    assert!(
        texts
            .iter()
            .any(|t| t.contains("surface 4 is concave toward the spacer")),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("surface 3 is concave")),
        "{texts:?}"
    );
    // 環の内径（4 mm）が面の有効径より小さい
    let x = run(&project([40.0, -80.0], false, 4.0));
    let texts: Vec<String> = x.notes.iter().map(|n| n.text.clone()).collect();
    assert!(
        texts
            .iter()
            .any(|t| t.contains("the inner diameter 4.0000 is smaller than the clear diameter")),
        "{texts:?}"
    );
    // 環の内径が玉の縁の径（24 mm）と同じでも当たらない
    let x = run(&project([40.0, -80.0], false, 24.0));
    assert!(
        x.notes.iter().any(|n| n.text.contains(
            "the inner diameter 24.0000 is not smaller than the edge diameter 24.0000 of surface 3"
        )),
        "{:?}",
        x.notes
    );
    // 環の内径（26 mm）が玉より太い
    let x = run(&project([40.0, -80.0], false, 26.0));
    let texts: Vec<String> = x.notes.iter().map(|n| n.text.clone()).collect();
    assert!(
        texts
            .iter()
            .any(|t| t.contains("is not smaller than the edge diameter 24.0000 of surface 3")),
        "{texts:?}"
    );
}

#[test]
fn spacer_errors() {
    let err = |v: &str| {
        let p = Project::from_json(v).unwrap();
        match expand(&p, &env(), &ExpandOpts::default()) {
            Err(e) => e.to_string(),
            Ok(_) => panic!("no error"),
        }
    };
    let mut v: serde_json::Value =
        serde_json::to_value(project([40.0, -80.0], false, 22.0)).unwrap();
    v["mechanics"][0]["gap"] = "nope".into();
    assert!(err(&v.to_string()).contains("no air block nope"));
    v["mechanics"][0]["gap"] = "d".into();
    v["mechanics"][0]["on"] = serde_json::json!({"block": "L1"});
    assert!(err(&v.to_string()).contains("gap can't be used with on"));
    // 環が決める空気の厚さを状態が変える（set・ピックアップ）
    v["mechanics"][0].as_object_mut().unwrap().remove("on");
    v["states"] = serde_json::json!([{"name": "far", "set": {"d": {"t": 10}}}]);
    assert!(err(&v.to_string())
        .contains("state far changes the thickness of air d, which the spacer sets"));
    v["states"] = serde_json::json!([{"name": "a"}, {"name": "b", "picks": [{"to": {"block": "d", "item": "t"}, "from": "a", "scale": 2}]}]);
    assert!(err(&v.to_string()).contains("state b changes the thickness of air d"));
    // 別の欄（decenter）を変える状態は誤りでない
    v["states"] = serde_json::json!([{"name": "c", "set": {"L2": {"decenter": [0.1, 0]}}}]);
    run(&Project::from_json(&v.to_string()).unwrap());
}

/// 単レンズ L1（R 50 / −50）と L2（R 40 / −80）が空気 d（12 mm）をはさんでチューブに入る系。チューブ T1 はユーザー
/// カタログの品（内側が SM1 のねじ、前の端は C マウント）で、同じカタログに SM1 の間隔環 2・5・10 mm と SM05 の間隔環 15 mm がある
fn tube_project(extra: &str) -> (Project, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lensbench-spacer-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat = dir.join("tubes.json");
    let ring = |thread: &str, len: f64| {
        format!(
            r#"{{"kind": "spacer", "mech": {{"bores": [{{"z0": 0, "z1": {len}, "diameter": 22}}], "length": {len},
            "outer_diameter": 25.4, "front_thread": {{"thread": "{thread}", "male": true}}}}}}"#
        )
    };
    std::fs::write(
        &cat,
        format!(
            r#"{{"version": 2, "vendor": "LB", "items": {{
            "T1": {{"kind": "tube", "mech": {{"bores": [{{"z0": 0, "z1": 40, "diameter": 25.4}}], "length": 40, "outer_diameter": 30.5,
                   "holds": {{"diameter": 25.4}}, "thread": "SM1", "front_thread": {{"thread": "C-Mount", "male": true}}}}}},
            "SP02": {}, "SP05": {}, "SP10": {}, "HALF15": {}}}}}"#,
            ring("SM1", 2.0),
            ring("SM1", 5.0),
            ring("sm1", 10.0),
            ring("SM05", 15.0),
        ),
    )
    .unwrap();
    let p = Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 6}},
        "fields": {{"points": [[0, 0]]}},
        "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 5}},
          {{"type": "lens", "id": "L1", "source": {{"surfaces": [{{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 10, "mech": 12}}, {{"radius": -50, "semi": 10, "mech": 12}}]}}}},
          {{"type": "air", "id": "d", "t": 12}},
          {{"type": "lens", "id": "L2", "source": {{"surfaces": [{{"radius": 40, "t": 3, "medium": "N-BK7", "semi": 10, "mech": 12}}, {{"radius": -80, "semi": 10, "mech": 12}}]}}}},
          {{"type": "air", "t": 40}}],
        "mechanics": [{{"name": "T", "source": {{"user": {{"path": {:?}, "item": "T1"}}}}, "on": {{"block": "L1"}},
          "offset": [0, 0, -3], "holds": ["L1", "L2"]}}{extra}]}}"#,
        cat.to_str().unwrap()
    ))
    .unwrap();
    (p, dir)
}

fn spacer_fits(x: &Expansion) -> Vec<lensbench_core::mech::FitIssue> {
    lensbench_core::mech::fit_check(&x.system, &x.system.mechanics)
        .unwrap()
        .into_iter()
        .filter(|f| f.kind == "spacer")
        .collect()
}

#[test]
fn fit_gives_the_spacer_length_and_the_nearest_catalog_rings() {
    let (p, dir) = tube_project("");
    let x = run(&p);
    // チューブの間隔環の品は同じねじの系列だけ（大文字・小文字は区別しない）
    let names: Vec<&str> = x.system.mechanics[0]
        .spacers
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["SP02", "SP05", "SP10"]);
    let f = spacer_fits(&x);
    assert_eq!(f.len(), 1, "{f:?}");
    // 縁（半径 10）の間: 空気 12 + 面 4 の縁の矢高 − 面 3 の縁の矢高
    let want = 12.0 + sag(40.0, 10.0) - sag(-50.0, 10.0);
    assert!((f[0].value - want).abs() < 1e-9, "{} vs {want}", f[0].value);
    assert_eq!(f[0].surface, Some(3));
    assert!(!f[0].error);
    // 14.27 mm にいちばん近いのは 5 + 10 = 15（2 + 10 = 12、10 + 10 = 20 より近い）
    let (items, len) = f[0].pick.clone().unwrap();
    assert_eq!(items, ["SP05", "SP10"]);
    assert_eq!(len, 15.0);
    assert!(
        f[0].message.contains("SP05 + SP10 (15.000 mm, +"),
        "{}",
        f[0].message
    );
    // 間隔環を gap で置けば出さない（間が埋まっている）
    let (p, _) = tube_project(
        r#", {"name": "S", "mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 22}], "length": 3, "outer_diameter": 25.4}, "gap": "d"}"#,
    );
    let x = run(&p);
    assert!(spacer_fits(&x).is_empty());
    std::fs::remove_dir_all(dir).ok();
}
