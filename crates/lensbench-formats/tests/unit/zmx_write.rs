//! `lensbench_formats::zmx_write` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_formats::zmx::merit::MeritRow;
use lensbench_formats::zmx_write::insert_merit;

#[test]
fn merit_before_mnum() {
    let rows = [
        MeritRow::blank("a\nb"),
        MeritRow::new("EFFL", [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], 50.0, 0.5),
    ];
    let block = "BLNK a b\r\nEFFL 0 1 0 0 0 0 50 0.5 0 0\r\n";
    let t = "SURF 0\r\n  DISZ 0\r\nMNUM 2 1\r\nTHIC 1 1 5 0 0 0 1 1 1 0 0 \"\" 0\r\n";
    let got = insert_merit(t, &rows);
    assert_eq!(
        got,
        format!("SURF 0\r\n  DISZ 0\r\n{block}MNUM 2 1\r\nTHIC 1 1 5 0 0 0 1 1 1 0 0 \"\" 0\r\n")
    );
    assert_eq!(
        insert_merit("SURF 0\r\n", &rows),
        format!("SURF 0\r\n{block}")
    );
}

/// マルチコンフィグの表の無い系では、構成 2 以降の行（最初の CONF n > 1 から後）を書かずに注意を返す
#[test]
fn merit_without_mce_drops_later_configs() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = lensbench_formats::zmx::load_with(
        &root.join("tests/refs/A0/system.zmx"),
        &lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap();
    let z = [0.0; 8];
    let rows = [
        MeritRow::new("EFFL", [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], 50.0, 1.0),
        MeritRow::new("CONF", [2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], 0.0, 0.0),
        MeritRow::new("TOTR", z, 80.0, 1.0),
    ];
    let dir = std::env::temp_dir().join(format!("lb_merit_mce_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.zmx");
    let notes = lensbench_formats::zmx_write::save_with_merit(&path, &s, &rows).unwrap();
    assert!(
        notes
            .iter()
            .any(|n| n.contains("configurations 2 and later")),
        "{notes:?}"
    );
    let mf = lensbench_formats::zmx::merit::merit_function(&path).unwrap();
    let ops: Vec<&str> = mf.rows.iter().map(|r| r.op.as_str()).collect();
    assert_eq!(ops, ["EFFL"]);
    std::fs::remove_dir_all(&dir).ok();
}
