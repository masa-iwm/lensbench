//! 結合テストを 1 つの exe にまとめる（ファイルごとに exe を作るとリンクが 100 回になり、Windows のビルドが 6 分かかっていた）。
//! tests/ の .rs は各ファイルが 1 つのモジュール。テストを足すときは下の一覧にも足す
//! （足し忘れは `every_test_file_is_listed` が落とす）。1 ファイルだけ回すときは `cargo test --test it <モジュール名>::`。
#![allow(clippy::unwrap_used, clippy::panic)] // 試験・例・組み立ての補助は panic で知らせる

mod api;
mod cad_step;
mod catalog_fill_step;
mod catalog_search;
mod change_type;
mod chief_ray_missed;
mod cli;
mod coat_tables;
mod config_table;
mod detector_sensor;
mod extend;
mod field_90;
mod focus_curve;
mod huygens_grid_notes;
mod image_at;
mod irradiance;
mod irradiance_wave;
mod load_notes;
mod motion_check;
mod motion_from_states;
mod nsc_auto;
mod nsc_project;
mod nsc_seq;
mod opd_reference_missed;
mod out_files;
mod position;
mod power_budget;
mod run;
mod search;
mod serve;
mod serve_doc;
mod serve_docs;
mod serve_from_source;
mod serve_http;
mod serve_ipc;
mod serve_notices;
mod serve_optimize;
mod serve_rev;
mod serve_swap;
mod serve_tolerance;
mod serve_zoom_from_states;
mod surface_names;
mod user_catalog;
mod vignetted_field;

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
}
