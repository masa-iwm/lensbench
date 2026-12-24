//! カタログに無いガラスで開けなかった系（誤りの文から名前を取る、モデルガラスで代用する）

use lensbench_gui_model::missing_glass::{missing_glass_of, model_glass_zmx};

fn named(e: &str) -> Option<String> {
    missing_glass_of(e, None)
}

/// 符号があれば、ガラスが無い誤りのときだけ名前を探す（文にガラスの言葉があっても）
#[test]
fn missing_glass_follows_the_code() {
    let m = "glass N-BK7 (surface 1) is not in the catalogs";
    assert_eq!(
        missing_glass_of(m, Some("glass.not_found")).as_deref(),
        Some("N-BK7")
    );
    assert_eq!(missing_glass_of(m, Some("file.not_found")), None);
    assert_eq!(missing_glass_of(m, None).as_deref(), Some("N-BK7"));
}

/// エラーの文から無いガラスの名前を取り、.zmx の GLAS の行をモデルガラスに替える
#[test]
fn model_glass_substitution() {
    assert_eq!(
        named("load: ガラス N-SK16（面 1）がカタログにありません").as_deref(),
        Some("N-SK16")
    );
    assert_eq!(
        named("edit: 面 3: ガラス XYZ9 がありません（…）").as_deref(),
        Some("XYZ9")
    );
    assert_eq!(named("ほかのエラー"), None);
    assert_eq!(
        named("load: invalid: glass N-SK16 (surface 1) is not in the catalogs. Pass …").as_deref(),
        Some("N-SK16")
    );
    assert_eq!(
        named("edit: surface 3: invalid: no glass XYZ9 (add catalogs: …)").as_deref(),
        Some("XYZ9")
    );
    assert_eq!(named("glass catalog folder"), None);
    assert_eq!(
        named("my glass test.zmx: invalid: glass N-SK16 (surface 1) is not in the catalogs")
            .as_deref(),
        Some("N-SK16")
    );
    let z = "SURF 1\n  GLAS N-SK16 0 0 1.62041 60.32 0 0 0 0 0 0\nSURF 2\n  GLAS F2 2 1 0 0\n";
    let (out, done) = model_glass_zmx(z, &["N-SK16".into(), "F2".into()]);
    // 元の名前と、入れたモデルガラスを返す
    let done = serde_json::to_value(done).unwrap();
    assert_eq!(
        done,
        serde_json::json!([{"glass": "N-SK16", "medium": {"n": 1.62041, "v": 60.32}}])
    );
    assert!(out.contains("  GLAS ___BLANK 1 0 1.62041 60.32"));
    // ピックアップ（ソルブ 2）は替えない
    assert!(out.contains("GLAS F2 2 1 0 0"));
}
