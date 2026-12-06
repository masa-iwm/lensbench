//! 結合テストを 1 つの exe にまとめる（ファイルごとに exe を作らない）。画面の振る舞いの試験は lib の中（app/ui_tests.rs など）。
//! tests/ の .rs は各ファイルが 1 つのモジュール。テストを足すときは下の一覧にも足す（足し忘れは `every_test_file_is_listed` が落とす）
#![allow(clippy::unwrap_used, clippy::panic)] // 試験は panic で知らせる

mod argform_titles;

/// tests/ の .rs が全部上の一覧にある（autotests = false なので、足し忘れると黙って回らなくなる）
#[test]
fn every_test_file_is_listed() {
    let me = include_str!("it.rs");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if p.extension().is_some_and(|x| x == "rs") && stem != "it" {
            assert!(
                me.contains(&format!("mod {stem};")),
                "tests/it.rs に mod {stem}; が無い"
            );
        }
    }
}
