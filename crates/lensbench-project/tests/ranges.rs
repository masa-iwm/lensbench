//! 動かす量の範囲（`ranges`）: 書き方の誤り、状態を当てた値と範囲、最適化・ズームの変数の既定の範囲

use lensbench_project::Project;

fn project(ranges: &str) -> lensbench_core::Result<Project> {
    Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.55}}], "aperture": {{"type": "epd", "value": 4}},
          "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "id": "A1", "t": 20}},
            {{"type": "lens", "id": "L1", "decenter": [0, 0.3], "source": {{"surfaces": [{{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 6}}, {{"semi": 6}}]}}}},
            {{"type": "air", "id": "A2", "t": 40}}],
          "states": [{{"name": "near", "set": {{"A1": {{"t": 12}}}}}}, {{"name": "far", "set": {{"A1": {{"t": 31}}, "L1": {{"tilt": [2, 0, 0]}}}}}}],
          "ranges": {ranges}}}"#
    ))
}

/// 状態を当てた値（書いていない既定の値 0 も読む）と、範囲に入るか
#[test]
fn values_per_state() {
    let p = project(
        r#"[{"value": "A1.t", "min": 10, "max": 30}, {"value": "L1.tilt/0", "max": 1}, {"value": "L1.decenter/1", "min": -1, "max": 1}]"#,
    )
    .unwrap();
    let vals = |name: &str| {
        p.with_state(name)
            .unwrap()
            .range_values()
            .unwrap()
            .iter()
            .map(|v| (v.value.unwrap(), v.ok))
            .collect::<Vec<_>>()
    };
    assert_eq!(vals("near"), [(12.0, true), (0.0, true), (0.3, true)]);
    assert_eq!(vals("far"), [(31.0, false), (2.0, false), (0.3, true)]);
}

/// 変数の既定の範囲: 厚さはそのまま、偏心・傾きは今の置き方からの動き（別名 dy も）。範囲の無い量は None
#[test]
fn variable_ranges() {
    let p = project(
        r#"[{"value": "A1.t", "min": 10, "max": 30}, {"value": "L1.decenter/1", "min": -1, "max": 1}]"#,
    )
    .unwrap();
    assert_eq!(p.var_range("A1.t"), Some((10.0, 30.0)));
    let (lo, hi) = p.var_range("L1.dy").unwrap();
    assert!(
        (lo + 1.3).abs() < 1e-12 && (hi - 0.7).abs() < 1e-12,
        "{lo} {hi}"
    );
    assert_eq!(p.var_range("L1.decenter/1"), Some((lo, hi)));
    assert_eq!(p.var_range("A2.t"), None);
    assert_eq!(p.var_range("L1:0.r"), None);
}

/// 書き方の誤り
#[test]
fn range_errors() {
    for (r, want) in [
        (r#"[{"value": "A9.t", "min": 1}]"#, "no block A9"),
        (r#"[{"value": "A1.x", "min": 1}]"#, "no such value"),
        (r#"[{"value": "L1:0.r", "min": 1}]"#, "not a surface field"),
        (
            r#"[{"value": "A1.t", "min": 5, "max": 1}]"#,
            "larger than max",
        ),
        (r#"[{"value": "A1.t"}, {"value": "A1.t"}]"#, "two ranges"),
        (r#"[{"value": "L1.source", "min": 1}]"#, "not a number"),
    ] {
        let e = project(r)
            .err()
            .unwrap_or_else(|| panic!("no error: {r}"))
            .to_string();
        assert!(e.contains(want), "{r}: {e}");
    }
}
