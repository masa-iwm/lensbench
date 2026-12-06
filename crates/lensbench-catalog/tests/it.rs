//! 結合テストを 1 つの exe にまとめる（ファイルごとに exe を作らない）。tests/unit/ はソースの中にあった単体試験
//! （ライブラリを試験用に二重にビルドしないよう移した）。ファイルを足したら tests/unit/mod.rs の一覧にも足す
#![allow(clippy::unwrap_used, clippy::panic)] // 試験の補助は panic で知らせる

mod unit;

/// tests/unit/ の .rs が全部 unit/mod.rs の一覧にある（autotests = false なので、足し忘れると黙って回らなくなる）
#[test]
fn every_test_file_is_listed() {
    let unit = include_str!("unit/mod.rs");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/unit");
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if p.extension().is_some_and(|x| x == "rs") && stem != "mod" {
            assert!(
                unit.lines().any(|l| l.trim() == format!("mod {stem};")),
                "tests/unit/{stem}.rs が tests/unit/mod.rs の一覧に無い"
            );
        }
    }
}
