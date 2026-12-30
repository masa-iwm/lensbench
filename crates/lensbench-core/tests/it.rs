//! 結合テストを 1 つの exe にまとめる（ファイルごとに exe を作るとリンクが 100 回になり、Windows のビルドが 6 分かかっていた）。
//! tests/ の .rs は各ファイルが 1 つのモジュール。テストを足すときは下の一覧にも足す
//! （足し忘れは `every_test_file_is_listed` が落とす）。1 ファイルだけ回すときは `cargo test --test it <モジュール名>::`。
//! batch は別の exe（wasm32-wasip1 でもその 1 本だけを回すため。Cargo.toml の [[test]]）。
#![allow(clippy::unwrap_used, clippy::panic)] // 試験・例・組み立ての補助は panic で知らせる

mod afocal;
mod aim;
mod aim_wide;
mod asphere_missed_conic;
mod birefringent_os;
mod cardinal;
mod common;
mod composite_os;
mod conjugate;
mod density;
mod determinism;
mod dispersion_range;
mod double_pass_os;
mod edit;
mod elements_refs;
mod extended_asphere;
mod fermat;
mod fiber;
mod figure;
mod figure_zmx;
mod freeform;
mod grating;
mod grin;
mod import;
mod invariants;
mod iris;
mod landing;
mod launch;
mod light_way;
mod material_pickup;
mod mech_clip;
mod mtf_axes;
mod mtf_family;
mod obsc_mtf;
mod opd_solve_os;
mod params;
mod pickups;
mod polarization;
mod pop;
mod pop_os;
mod projection;
mod pupil_cache;
mod pupil_spread;
mod record_sel;
mod seidel;
mod semi_auto;
mod shape_params;
mod spider;
mod surftypes;
mod surftypes_os;
mod thinfilm;
mod unit;
mod units;
mod usercoating;
mod usermaterial;
mod usershape;
mod usersource;
mod usersurf;
mod vfs_mem;
mod vig_interp;
mod zmx_broken;
mod zmx_lines;
mod zmx_roundtrip;
mod zmx_solves;
mod zmx_solves2;
mod zpl_solve;

/// tests/ の .rs が全部上の一覧にある（autotests = false なので、足し忘れると黙って回らなくなる）
#[test]
fn every_test_file_is_listed() {
    let me = include_str!("it.rs");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let separate: &[&str] = &["batch"];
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
