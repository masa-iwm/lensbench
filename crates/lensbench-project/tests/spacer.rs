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
