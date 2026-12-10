//! `lensbench_design::merit_term` の試験（項を読む段の型。元は term_spec の zplm のパスの試験）

use lensbench_design::merit_term::MeritTerm;
use serde_json::json;

#[test]
fn zplm_paths_are_mapped_inside_spread_and_diff() {
    let mut ts = MeritTerm::list(&json!([
        {"type": "zplm", "file": "a.zpl", "macro_dirs": ["m"], "weight": 2},
        {"type": "spread", "term": {"type": "zplm", "macro": 7}, "target": 0},
        {"type": "diff", "a": 1, "b": 2, "term": {"type": "zplm", "file": "b.zpl"}},
        {"type": "spot", "field": 1}
    ]))
    .unwrap();
    let mut f = |p: &str| Ok::<_, String>(format!("/r/{p}"));
    for t in &mut ts {
        t.map_zplm_paths(true, &mut f).unwrap();
    }
    assert_eq!(
        ts[0].to_value(),
        json!({"type": "zplm", "file": "/r/a.zpl", "macro_dirs": ["/r/m"], "default_dirs": false, "weight": 2.0})
    );
    assert_eq!(
        ts[1].to_value()["term"],
        json!({"type": "zplm", "macro": 7, "default_dirs": false})
    );
    assert_eq!(ts[2].to_value()["term"]["file"], json!("/r/b.zpl"));
    assert_eq!(ts[3].to_value(), json!({"type": "spot", "field": 1}));
    // 断れば止まる
    let mut no = |_: &str| Err::<String, _>("outside".to_string());
    assert!(ts[0].map_zplm_paths(false, &mut no).is_err());
}

/// 項は読む段で型にする: 読めない項はそこで誤り（何番目の項か付き）、書き出すと同じ形（片側の条件は min・max のまま）
#[test]
fn terms_are_typed_when_read_and_written_back_the_same() {
    let e = MeritTerm::list(&json!([{"type": "spot", "field": 1}, {"type": "zplm", "file": 3}]))
        .unwrap_err();
    assert!(e.starts_with("term 2: zplm term: "), "{e}");
    let e = MeritTerm::list(&json!([{"type": "spot", "field": 1, "min": 1}])).unwrap_err();
    assert!(e.contains("spot terms can't use min or max"), "{e}");
    let v = json!({"type": "paraxial", "q": "efl", "min": 351.0, "config": 2});
    let t = MeritTerm::from_value(&v).unwrap();
    assert_eq!(t.config, Some(2));
    assert_eq!(MeritTerm::from_value(&t.to_value()).unwrap(), t);
    assert_eq!(t.to_value()["min"], json!(351.0));
    // target・min・max のどれで書いても（weight・config つきも）書き出すと元の形に戻る
    for v in [
        json!({"type": "paraxial", "q": "efl", "target": 100.0}),
        json!({"type": "paraxial", "q": "efl", "target": 100.0, "weight": 10.0, "config": 2}),
        json!({"type": "paraxial", "q": "efl", "min": 90.0, "weight": 0.5}),
        json!({"type": "paraxial", "q": "efl", "max": 110.0, "config": 3}),
    ] {
        let t = MeritTerm::from_value(&v).unwrap();
        assert_eq!(t.to_value(), v);
        assert_eq!(MeritTerm::from_value(&t.to_value()).unwrap(), t);
    }
    // コメントの行は中を確かめない
    let c = MeritTerm::from_value(&json!({"type": "Comment", "text": "x", "weight": 0})).unwrap();
    assert!(c.is_comment());
}

/// plugin の項の args・inputs の中に書いた null は書き戻しでも残す（省いたキーの null だけを外す）
#[test]
fn plugin_args_keep_nulls_written_by_the_user() {
    let t = MeritTerm::from_value(&json!({
        "type": "plugin", "name": "p", "output": "o",
        "args": {"a": null, "b": {"c": null}}, "target": 0
    }))
    .unwrap();
    let v = t.to_value();
    assert_eq!(v["args"], json!({"a": null, "b": {"c": null}}));
    assert!(v.get("index").is_none(), "{v}");
}

/// calc の項の args の中の項は、ほかの項と同じく省いたキー（null）を外して書き戻す
#[test]
fn calc_args_drop_omitted_keys() {
    let t = MeritTerm::from_value(&json!({
        "type": "calc", "op": "abs", "args": [{"type": "paraxial", "q": "efl"}]
    }))
    .unwrap();
    assert_eq!(
        t.to_value()["args"],
        json!([{"type": "paraxial", "q": "efl"}])
    );
}
