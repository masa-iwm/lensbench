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

/// 見本のカタログ（examples/lenses/LBS のステージ LS-25・LS-1・GS-10・RS-360 と、LBD のカメラ）
fn stages() -> lensbench_project::Registered {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lenses");
    lensbench_project::Registered::load(&[root.join("LBS"), root.join("LBD")]).unwrap()
}

fn resolved(ranges: &str) -> lensbench_core::Result<Vec<(Option<f64>, Option<f64>)>> {
    let mut p = project(ranges)?;
    p.resolve_stage_ranges(&stages())?;
    assert!(!p.has_stage_ranges());
    Ok(p.ranges.iter().map(|r| (r.min, r.max)).collect())
}

/// ステージの品から引く範囲: 真ん中は省略で設計の値（A1.t = 20、L1 の偏心 0.3）か center、書いた片側が勝つ。
/// 傾きは回転のステージで、限りのない回転ステージは範囲を足さない
#[test]
fn ranges_from_stage_items() {
    let r = resolved(
        r#"[{"value": "A1.t", "stage": {"vendor": "LB", "part": "LS-25"}},
            {"value": "L1.decenter/1", "stage": {"vendor": "lb", "part": "ls-1"}},
            {"value": "A2.t", "stage": {"vendor": "LB", "part": "LS-25"}, "center": 30, "max": 40},
            {"value": "L1.tilt/0", "stage": {"vendor": "LB", "part": "GS-10"}},
            {"value": "L1.tilt/2", "stage": {"vendor": "LB", "part": "RS-360"}}]"#,
    )
    .unwrap();
    assert_eq!(r[0], (Some(7.5), Some(32.5)));
    let (lo, hi) = r[1];
    assert!((lo.unwrap() + 0.2).abs() < 1e-12 && (hi.unwrap() - 0.8).abs() < 1e-12);
    assert_eq!(r[2], (Some(17.5), Some(40.0)));
    assert_eq!(r[3], (Some(-5.0), Some(5.0)));
    assert_eq!(r[4], (None, None));
}

/// 範囲を引いた後は、状態の値の確かめと変数の既定の範囲がその範囲を使う（状態 far の A1.t = 31 は [7.5, 32.5] の中）
#[test]
fn stage_ranges_feed_checks_and_variables() {
    let p =
        project(r#"[{"value": "A1.t", "stage": {"vendor": "LB", "part": "LS-25"}, "center": 15}]"#)
            .unwrap();
    let q = p.with_stage_ranges(|| Ok(stages())).unwrap();
    assert_eq!(q.var_range("A1.t"), Some((2.5, 27.5)));
    let ok = |n: &str| q.with_state(n).unwrap().range_values().unwrap()[0].ok;
    assert!(ok("near"));
    assert!(!ok("far"));
    // 引く範囲が無ければカタログを読まない
    let plain = project(r#"[{"value": "A1.t", "min": 1}]"#).unwrap();
    let q = plain
        .with_stage_ranges(
            || -> lensbench_core::Result<lensbench_project::Registered> {
                panic!("no catalog needed")
            },
        )
        .unwrap();
    assert!(matches!(q, std::borrow::Cow::Borrowed(_)));
}

/// ステージの書き方の誤り: min と max の両方（ステージを使わない）、ステージの無い center、品が無い・ステージでない、
/// 動きが量に合わない
#[test]
fn stage_range_errors() {
    let e = |r: &str| project(r).unwrap_err().to_string();
    assert!(e(
        r#"[{"value": "A1.t", "stage": {"vendor": "LB", "part": "LS-25"}, "min": 1, "max": 2}]"#
    )
    .contains("isn't used"));
    assert!(e(r#"[{"value": "A1.t", "center": 3}]"#).contains("center needs a stage"));
    let e = |r: &str| resolved(r).unwrap_err().to_string();
    assert!(
        e(r#"[{"value": "A1.t", "stage": {"vendor": "LB", "part": "LS-99"}}]"#)
            .contains("LB:LS-99")
    );
    assert!(
        e(r#"[{"value": "A1.t", "stage": {"vendor": "LB", "part": "CAM-5M-GE"}}]"#)
            .contains("is not a stage")
    );
    assert!(
        e(r#"[{"value": "A1.t", "stage": {"vendor": "LB", "part": "GS-10"}}]"#)
            .contains("a length needs a linear stage")
    );
    assert!(
        e(r#"[{"value": "L1.tilt/1", "stage": {"vendor": "LB", "part": "LS-1"}}]"#)
            .contains("a tilt needs a rotary stage")
    );
    // 書いた片側と品から引いた片側が逆になる（真ん中 30 の LS-25 の上限 42.5 より大きい min 50）
    let r = r#"[{"value": "A1.t", "stage": {"vendor": "LB", "part": "LS-25"}, "center": 30, "min": 50}]"#;
    assert!(
        e(r).contains("stage LB:LS-25: min 50 is larger than max 42.5"),
        "{}",
        e(r)
    );
}
