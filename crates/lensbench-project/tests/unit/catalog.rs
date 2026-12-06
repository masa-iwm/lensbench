//! `lensbench_project::catalog` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_project::*;

/// `x.json.gz` だけあるカタログも覚えて、変わらなければ同じものを返す（GUI の欄が毎フレーム引く）
#[test]
fn load_shared_remembers_gz_only_catalog() {
    let dir = std::env::temp_dir().join(format!("lb-load-shared-gz-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let c = UserCatalog::from_json(
        r#"{"items": {"A": {"mech": {"length": 10, "outer_diameter": 25}}}}"#,
    )
    .unwrap();
    c.save(&dir.join("c.json.gz")).unwrap();
    let p = dir.join("c.json");
    let a = UserCatalog::load_shared(&p).unwrap();
    let b = UserCatalog::load_shared(&p).unwrap();
    assert!(a.items.contains_key("A"));
    assert!(std::sync::Arc::ptr_eq(&a, &b));
    std::fs::remove_dir_all(&dir).ok();
}

/// 品の欄の組み合わせ: 意味のあるものだけ通し、ほかは読むときに誤り
#[test]
fn item_body_rejects_meaningless_combinations() {
    let read = |items: &str| UserCatalog::from_json(&format!(r#"{{"items": {items}}}"#));
    let mech = r#"{"length": 10, "outer_diameter": 25}"#;
    let lens = r#"[{"type": "air", "t": 1}]"#;
    let c = read(&format!(
        r#"{{"m": {{"mech": {mech}}}, "i": {{"missing": ["thickness"]}}, "e": {{}}}}"#
    ))
    .unwrap();
    assert!(matches!(c.items["m"].body, ItemBody::Mech(_)));
    assert!(c.items["i"].is_incomplete());
    assert!(matches!(
        c.items["e"].body,
        ItemBody::Optic { frame: None, .. }
    ));
    let f = read(&format!(
        r#"{{"f": {{"blocks": {lens}, "frame": {mech}, "frame_reversed": true}}}}"#
    ))
    .unwrap();
    assert!(matches!(
        f.items["f"].body,
        ItemBody::Optic {
            frame: Some(Frame { reversed: true, .. }),
            ..
        }
    ));
    for (bad, why) in [
        (
            format!(r#"{{"blocks": {lens}, "mech": {mech}}}"#),
            "both surfaces",
        ),
        (
            format!(r#"{{"frame": {mech}}}"#),
            "a frame without surfaces",
        ),
        (
            r#"{"frame_reversed": true}"#.to_string(),
            "frame_reversed without a frame",
        ),
        (
            format!(r#"{{"mech": {mech}, "missing": ["diameter"]}}"#),
            "missing values on a mechanical part",
        ),
        (
            format!(r#"{{"blocks": {lens}, "missing": ["diameter"]}}"#),
            "missing values on an item with surfaces",
        ),
    ] {
        let e = read(&format!(r#"{{"x": {bad}}}"#)).unwrap_err().to_string();
        assert!(e.contains("items.x") && e.contains(why), "{e}");
    }
}

/// 書いて読み直すと同じ品で、JSON の欄は平たいまま
#[test]
fn item_round_trips_with_flat_fields() {
    let txt = r#"{"items": {"f": {"blocks": [{"type": "air", "t": 1}], "frame": {"length": 5},
        "frame_reversed": true, "url": "u"}, "m": {"mech": {"length": 10}}, "i": {"missing": ["thickness"]}}}"#;
    let c = UserCatalog::from_json(txt).unwrap();
    let v: serde_json::Value = serde_json::from_str(&c.to_json()).unwrap();
    assert_eq!(v["items"]["f"]["frame_reversed"], true);
    assert_eq!(v["items"]["f"]["frame"]["length"], 5.0);
    assert_eq!(v["items"]["m"]["mech"]["length"], 10.0);
    assert_eq!(v["items"]["i"]["missing"][0], "thickness");
    let d = UserCatalog::from_json(&c.to_json()).unwrap();
    assert_eq!(c.to_json(), d.to_json());
}
