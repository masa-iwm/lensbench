//! `lensbench_design::term_spec` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_design::term_spec::*;
use serde_json::json;

#[test]
fn zplm_paths_are_mapped_inside_spread_and_diff() {
    let mut t = json!([
        {"type": "zplm", "file": "a.zpl", "macro_dirs": ["m"], "weight": 2},
        {"type": "spread", "term": {"type": "zplm", "macro": 7}, "target": 0},
        {"type": "diff", "a": 1, "b": 2, "term": {"type": "ZPLM", "file": "b.zpl"}},
        {"type": "spot"}
    ]);
    let mut f = |p: &str| Ok::<_, String>(format!("/r/{p}"));
    map_zplm_paths(&mut t, true, &mut f).unwrap();
    assert_eq!(
        t[0],
        json!({"type": "zplm", "file": "/r/a.zpl", "macro_dirs": ["/r/m"], "default_dirs": false, "weight": 2})
    );
    assert_eq!(
        t[1]["term"],
        json!({"type": "zplm", "macro": 7, "default_dirs": false})
    );
    assert_eq!(t[2]["term"]["file"], json!("/r/b.zpl"));
    assert_eq!(t[3], json!({"type": "spot"}));
    // 断れば止まる
    let mut no = |_: &str| Err::<String, _>("outside".to_string());
    assert!(map_zplm_paths(&mut t, false, &mut no).is_err());
    // 読めない zplm の項は、限るときは誤り、限らないときは触らない
    let bad = json!({"type": "zplm", "file": 3});
    let mut same = |p: &str| Ok::<_, String>(p.to_string());
    assert!(map_zplm_paths(&mut bad.clone(), true, &mut same).is_err());
    let mut b = bad.clone();
    map_zplm_paths(&mut b, false, &mut same).unwrap();
    assert_eq!(b, bad);
}
