//! 結合テストを 1 つの exe にまとめる（ファイルごとに exe を作るとリンクが 100 回になり、Windows のビルドが 6 分かかっていた）。
//! tests/ の .rs は各ファイルが 1 つのモジュール。テストを足すときは下の一覧にも足す
//! （足し忘れは `every_test_file_is_listed` が落とす）。1 ファイルだけ回すときは `cargo test --test it <モジュール名>::`。
#![allow(clippy::unwrap_used, clippy::panic)] // 試験・例・組み立ての補助は panic で知らせる

mod aber080;
mod apodization;
mod cancel;
mod centers;
mod coat_curve;
mod common;
mod consistency;
mod dispersion;
mod energy_refs;
mod gauss;
mod ghost;
mod huygens;
mod huygens_gpu;
mod huygens_refs;
mod image_at;
mod image_medium;
mod imagesim;
mod irradiance;
mod mtf_combo_refs;
mod mtf_type_refs;
mod obsc_mtf;
mod plugin_system;
mod plugins;
mod pol_analyses;
mod pop_phase;
mod pop_stats;
mod pop_stop;
mod pop_sys;
mod pupil_interp;
mod rim_illum;
mod seidel_zernike_os;
mod surf_shape;
mod thermal;
mod unit;
mod zernike_opts_os;

/// tests/ の .rs が全部上の一覧にある（autotests = false なので、足し忘れると黙って回らなくなる）
#[test]
fn every_test_file_is_listed() {
    let me = include_str!("it.rs");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let separate: &[&str] = &[];
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if p.extension().is_some_and(|x| x == "rs") && stem != "it" && !separate.contains(&stem) {
            assert!(
                // 行ごとに見る（Windows の checkout は改行が CRLF になる）
                me.lines().any(|l| l.trim() == format!("mod {stem};")),
                "tests/{stem}.rs が tests/it.rs の一覧に無い"
            );
        }
    }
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
mod prescription_os;
