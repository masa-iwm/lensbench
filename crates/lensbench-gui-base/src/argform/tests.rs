//! 欄の値の決まりの試験

use super::*;

/// 入れ子の並び（量子効率の表）は JSON の文字にし、"json" の欄で読み戻せる。数の並びは「, 」でつなぐ
#[test]
fn nested_arrays_round_trip_as_json() {
    let t = json!([[0.5, 0.6], [0.7, 0.8]]);
    assert_eq!(value_text(&t), "[[0.5,0.6],[0.7,0.8]]");
    assert_eq!(value_text(&json!([1, 2])), "1, 2");
    let s = ArgSpec::parse(&json!({"name": "qe", "type": "json"})).unwrap_or_else(|| panic!());
    assert_eq!(s.value(&value_text(&t)), Ok(Some(t)));
}

fn spec(name: &str, ty: &str, len: Option<usize>) -> ArgSpec {
    ArgSpec {
        name: name.into(),
        ty: ty.into(),
        len,
        ..Default::default()
    }
}

/// 下限のある数（リング数 0 など）は欄で止める
#[test]
fn min_refuses_below() {
    let mut s = spec("rings", "count", None);
    s.min = Some(1.0);
    assert!(s.value("0").is_err());
    assert_eq!(s.value("1").unwrap(), Some(json!(1)));
    assert_eq!(s.value("").unwrap(), None);
}

/// JSON の設定は値にして渡す（読めなければ欄の誤り）
#[test]
fn json_value() {
    let s = spec("sensor", "json", None);
    assert_eq!(
        s.value(r#"{"pitch": 0.15}"#).unwrap(),
        Some(json!({"pitch": 0.15}))
    );
    assert!(s.value("{pitch").is_err());
}

#[test]
fn step_numbers() {
    assert_eq!(
        step_text("3", &Value::Null, "count", 1.0).as_deref(),
        Some("4")
    );
    assert_eq!(step_text("0", &Value::Null, "count", -1.0), None);
    assert_eq!(
        step_text("", &json!(64), "count", -10.0).as_deref(),
        Some("54")
    );
    // 小数はほかの数の欄と同じ刻み（打った桁によらない）
    assert_eq!(
        step_text("0.25", &Value::Null, "num", 0.1).as_deref(),
        Some("0.35")
    );
    assert_eq!(
        step_text("2", &Value::Null, "num", -0.01).as_deref(),
        Some("1.99")
    );
    assert_eq!(
        step_text("1e-3", &Value::Null, "num", 1.0).as_deref(),
        Some("1.001")
    );
    assert_eq!(
        step_text("-1", &Value::Null, "int", -1.0).as_deref(),
        Some("-2")
    );
    assert_eq!(step_text("", &Value::Null, "num", 0.1), None);
    assert_eq!(step_text("a", &Value::Null, "nums", 0.1), None);
}

#[test]
fn exclusive_flags_group() {
    let mut d = spec("direct", "flag", None);
    d.conflicts = vec!["fft".into(), "interp".into()];
    let mut f = spec("fft", "flag", None);
    f.conflicts = vec!["interp".into()];
    let i = spec("interp", "flag", None);
    let e = spec("each_wave", "flag", None);
    let n = spec("n", "count", None);
    let v = [&n, &d, &f, &i, &e];
    assert_eq!(exclusive_groups(&v), vec![vec![1, 2, 3]]);
}

#[test]
fn heads_and_units() {
    assert_eq!(
        doc_head("ガウス求積のリング数").as_deref(),
        Some("ガウス求積のリング数")
    );
    assert_eq!(
        doc_head("周波数 [cycles/mm、アフォーカル像空間では…]").as_deref(),
        Some("周波数")
    );
    assert_eq!(
        doc_head("瞳の重なりの求積の点の数の目安を長く書いた説明の文"),
        None
    );
    assert_eq!(
        doc_unit("周波数 [cycles/mm、アフォーカル像空間では…]").as_deref(),
        Some("cycles/mm")
    );
    assert_eq!(
        doc_unit("範囲 ±range [レンズ単位]").as_deref(),
        Some("レンズ単位")
    );
    assert_eq!(doc_unit("説明"), None);
}

#[test]
fn values_by_type() {
    assert_eq!(
        spec("a", "num", None).value(" 2.5 ").unwrap(),
        Some(json!(2.5))
    );
    assert_eq!(spec("a", "count", None).value("3").unwrap(), Some(json!(3)));
    assert!(spec("a", "count", None).value("-1").is_err());
    // 面: 数字だけなら番号の数、ほかは名前（ブロックの面）
    assert_eq!(
        spec("s", "surface", None).value("3").unwrap(),
        Some(json!(3))
    );
    assert_eq!(
        spec("s", "surface", None).value(" T/L2:1:back ").unwrap(),
        Some(json!("T/L2:1:back"))
    );
    assert!(spec("a", "num", None).value("x").is_err());
    assert_eq!(spec("a", "num", None).value("").unwrap(), None);
    assert_eq!(
        spec("a", "nums", None).value("10, 20.5 40").unwrap(),
        Some(json!([10, 20.5, 40]))
    );
    // 2 個の並びは 1 個で x・y 共通
    assert_eq!(
        spec("a", "nums", Some(2)).value("0.2").unwrap(),
        Some(json!([0.2, 0.2]))
    );
    assert!(spec("a", "nums", Some(2)).value("1,2,3").is_err());
    assert_eq!(
        spec("a", "flag", None).value("true").unwrap(),
        Some(json!(true))
    );
    assert_eq!(spec("a", "str", None).value("x").unwrap(), Some(json!("x")));
}

#[test]
fn map_skips_unknown_and_false() {
    let specs = vec![spec("n", "count", None), spec("f", "flag", None)];
    let vals: BTreeMap<String, String> = [("n", "4"), ("f", "false"), ("old", "1")]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    let m = to_map(&specs, &vals).unwrap();
    assert_eq!(Value::Object(m), json!({ "n": 4 }));
}

/// 値のある名前と、その下の名前が両方あっても落ちない（細かい方を使う。並びによらない）
#[test]
fn nest_takes_the_finer_of_a_value_and_a_group() {
    for keys in [["grid", "grid.pitch"], ["grid.pitch", "grid"]] {
        let m: Map<String, Value> = keys
            .map(|k| (k.to_string(), json!(k)))
            .into_iter()
            .collect();
        assert_eq!(nest(&m), json!({ "grid": { "pitch": "grid.pitch" } }));
    }
}

#[test]
fn nest_and_flatten_round_trip() {
    let mut m = Map::new();
    m.insert("grid.pitch".into(), json!([0.2, 0.2]));
    m.insert("detector.noise.shot".into(), json!(true));
    m.insert("reference".into(), json!("flat"));
    let v = nest(&m);
    assert_eq!(
        v,
        json!({ "grid": { "pitch": [0.2, 0.2] }, "detector": { "noise": { "shot": true } }, "reference": "flat" })
    );
    let f = flatten(&v);
    assert_eq!(f["grid.pitch"], "0.2, 0.2");
    assert_eq!(f["detector.noise.shot"], "true");
    assert_eq!(f["reference"], "flat");
}

/// カメラの項目の欄には、項目の名前（`exposure_target_e`）でなく短い名前を出す
#[test]
fn camera_fields_have_short_names() {
    let of = |name: &str| ArgSpec::parse(&json!({"name": name, "type": "num"})).unwrap();
    assert_eq!(of("exposure_s").label, Some("Exposure time"));
    assert_eq!(of("exposure_target_e").label, Some("Exposure target"));
    assert_eq!(of("sensor.full_well").label, Some("Full well"));
    assert_eq!(of("other").label, None);
}
