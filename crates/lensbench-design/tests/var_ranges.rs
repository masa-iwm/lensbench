//! 範囲を書いた量を変数にすると、プロジェクトの `ranges` の範囲が変数の既定になる

use lensbench_design::dls_spec::{fill_ranges, VarSpec};
use lensbench_project::Project;

#[test]
fn project_ranges_fill_variables_without_a_range() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
          "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "id": "A1", "t": 20},
            {"type": "lens", "id": "L1", "decenter": [0.2, 0], "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 6}, {"semi": 6}]}},
            {"type": "air", "id": "A2", "t": 40}],
          "ranges": [{"value": "A1.t", "min": 10, "max": 30}, {"value": "L1.decenter/0", "max": 1}]}"#,
    )
    .unwrap();
    let mut v: Vec<VarSpec> = ["A1.t", "A1.t=15:25", "L1.dx", "A2.t"]
        .iter()
        .map(|&s| VarSpec::from(s))
        .collect();
    assert!(fill_ranges(&mut v, Some(&p), &[]).is_empty());
    let d: Vec<(f64, f64)> = v
        .iter()
        .map(|x| {
            let r = x.resolve(1).unwrap();
            (r.lo, r.hi)
        })
        .collect();
    // 範囲を書いた変数はそのまま、偏心は今の置き方 0.2 からの動き、範囲の無い量は範囲なし
    assert_eq!(d[0], (10.0, 30.0));
    assert_eq!(d[1], (15.0, 25.0));
    assert_eq!(d[2].0, f64::NEG_INFINITY);
    assert!((d[2].1 - 0.8).abs() < 1e-12, "{:?}", d[2]);
    assert_eq!(d[3], (f64::NEG_INFINITY, f64::INFINITY));
    // .zmx の系（プロジェクトなし）では変えない
    let mut w = vec![VarSpec::from("A1.t")];
    assert!(fill_ranges(&mut w, None, &[]).is_empty());
    assert_eq!(w[0], VarSpec::from("A1.t"));
}

/// 偏心の範囲は構成の状態を当てた値からの動き。変数が効く構成で値が違えば入れずに注意を返す
#[test]
fn ranges_of_moves_start_from_the_state() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
          "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "id": "A1", "t": 20},
            {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 6}, {"semi": 6}]}},
            {"type": "air", "id": "A2", "t": 40}],
          "states": [{"name": "home", "set": {}}, {"name": "pushed", "set": {"L1": {"decenter": [0, 0.5]}}},
            {"name": "also", "set": {"L1": {"decenter": [0, 0.5]}, "A1": {"t": 25}}}],
          "ranges": [{"value": "L1.decenter/1", "min": -0.2, "max": 1}, {"value": "A1.t", "min": 10, "max": 30}]}"#,
    )
    .unwrap();
    let range = |v: &VarSpec| {
        let r = v.resolve(3).unwrap();
        (r.lo, r.hi)
    };
    let st = |n: &[&str]| n.iter().map(|x| Some(x.to_string())).collect::<Vec<_>>();
    let close =
        |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12;
    let mut v = vec![VarSpec::from("L1.dy")];
    assert!(fill_ranges(&mut v, Some(&p), &st(&["pushed"])).is_empty());
    assert!(close(range(&v[0]), (-0.7, 0.5)), "{:?}", v[0]);
    // 同じ値の状態どうしなら入れる
    let mut v = vec![VarSpec::from("L1.dy")];
    assert!(fill_ranges(&mut v, Some(&p), &st(&["pushed", "also"])).is_empty());
    assert!(close(range(&v[0]), (-0.7, 0.5)), "{:?}", v[0]);
    // 値の違う状態にまたがれば入れない。厚さ（絶対の値）は状態によらない
    let mut v = vec![VarSpec::from("L1.dy"), VarSpec::from("A1.t")];
    let notes = fill_ranges(&mut v, Some(&p), &st(&["home", "pushed"]));
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(v[0], VarSpec::from("L1.dy"));
    assert_eq!(range(&v[1]), (10.0, 30.0));
    // 変数の configs が選ぶ構成だけを見る
    let mut v = vec![VarSpec::Full {
        name: "L1.dy".into(),
        lo: None,
        hi: None,
        configs: Some(vec![2, 3]),
    }];
    assert!(fill_ranges(&mut v, Some(&p), &st(&["home", "pushed", "also"])).is_empty());
    assert!(close(range(&v[0]), (-0.7, 0.5)), "{:?}", v[0]);
}
