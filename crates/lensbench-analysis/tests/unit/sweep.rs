//! `lensbench_analysis::sweep` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::analysis::{self, MtfAxes};
use lensbench_core::system::{FieldSel, System};
use lensbench_core::Waves;

use lensbench_analysis::sweep::*;

fn load_zmx(rel: &str) -> System {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    lensbench_formats::zmx::load_with(
        &root.join(rel),
        &lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn point_bytes_grow_for_strongly_aberrated_systems() {
    // O5 は MTF が 1e-5 台まで落ちる収差の大きい系で、自動の求積の点数が上限 4096 になる（掃引の点を並列に
    // すると 1 点 1.5 GB ほどがコアの数だけ掛かった）。A0 はふつうの系
    let o5 = load_zmx("tests/surftypes_os/O5/system.zmx");
    let f = FieldSel::Index(0);
    let one = analysis::point_bytes(&o5, f, Some(o5.primary), None, 20);
    assert!(one > lensbench_core::mem::GIB, "{one}");
    // 波長は並列に求めるので全波長は和（O5 は 1 波長）
    assert_eq!(
        analysis::point_bytes(&o5, f, None, None, 20),
        one * o5.wavelengths.len() as u64
    );
    assert!(analysis::point_bytes(&o5, f, None, Some(200), 20) < 100 * lensbench_core::mem::MIB);
    let a0 = load_zmx("tests/refs/A0/system.zmx");
    assert!(analysis::point_bytes(&a0, f, None, None, 20) < 100 * lensbench_core::mem::MIB);
    // 予算 4 GB なら O5 の 1 波長の点は同時に 2 点まで（13 GB を超えて落ちた 4 点並列にしない）
    lensbench_core::mem::with_budget(Some(4 * lensbench_core::mem::GIB), || {
        assert!(lensbench_core::mem::parallel(one) <= 3);
    });
}

/// 予算を超える MTF は配列を取る前に符号 resource.memory の誤り。掃引ではその点が注意になる
#[test]
fn mtf_over_the_budget_fails_with_the_memory_code() {
    use lensbench_core::mem;
    let o5 = load_zmx("tests/surftypes_os/O5/system.zmx");
    let f = FieldSel::Index(0);
    mem::with_budget(Some(256 * mem::MIB), || {
        let e = analysis::mtf(&o5, f, Waves::One(o5.primary), None, &[0.0, 10.0]).unwrap_err();
        assert_eq!(e.code(), lensbench_core::error::code::MEMORY);
        assert!(e.english().contains("MTF pupil sampling 4096"), "{e}");
        let r = through_focus_mtf(
            &o5,
            f,
            Waves::One(o5.primary),
            None,
            &[10.0],
            &[0.0, 0.01],
            MtfAxes::default(),
        );
        assert_eq!(r.warnings.len(), 2, "{:?}", r.warnings);
        assert!(
            r.warnings[0].contains("raise the memory limit"),
            "{:?}",
            r.warnings
        );
    });
}

#[test]
fn solve_singular_returns_weighted_mean() {
    // 点がすべて x = 0 の線上にあると特異。傾き x は 0 に、ピストンと y の傾きは当てはまる
    let pts = [(0.0, 3.0, 1.0), (0.0, 4.0, 2.0), (0.0, 5.0, 0.5)];
    let mut g = vec![vec![0.0; 3]; 3];
    let mut v = vec![0.0; 3];
    for &(x, y, w) in &pts {
        let f = [1.0, x, y];
        let z: f64 = 1.5 + 2.0 * y;
        for p in 0..3 {
            v[p] += w * f[p] * z;
            for q in 0..3 {
                g[p][q] += w * f[p] * f[q];
            }
        }
    }
    let r = lensbench_core::linalg::solve_or_zero(g, v);
    assert!(
        (r[0] - 1.5).abs() < 1e-12 && r[1] == 0.0 && (r[2] - 2.0).abs() < 1e-12,
        "{r:?}"
    );
    // 傾きの列がすべて 0 ならピストンは重み付き平均
    let r = lensbench_core::linalg::solve_or_zero(
        vec![vec![2.0, 0.0, 0.0], vec![0.0; 3], vec![0.0; 3]],
        vec![3.0, 0.0, 0.0],
    );
    assert_eq!(r, vec![1.5, 0.0, 0.0]);
}

#[test]
fn solve_recovers_a_plane() {
    let pts = [(0.1, 0.2), (-0.5, 0.3), (0.7, -0.4), (0.0, 0.0), (0.3, 0.9)];
    let (a, b, c) = (0.3, -1.2, 2.5);
    let mut g = vec![vec![0.0; 3]; 3];
    let mut v = vec![0.0; 3];
    for &(x, y) in &pts {
        let f = [1.0, x, y];
        let z = a + b * x + c * y;
        for p in 0..3 {
            v[p] += f[p] * z;
            for q in 0..3 {
                g[p][q] += f[p] * f[q];
            }
        }
    }
    let r = lensbench_core::linalg::solve_or_zero(g, v);
    assert!((r[0] - a).abs() < 1e-12 && (r[1] - b).abs() < 1e-12 && (r[2] - c).abs() < 1e-12);
}

#[test]
fn steps() {
    assert_eq!(steps01(3), vec![0.0, 0.5, 1.0]);
    assert_eq!(steps_sym(0.1, 3), vec![-0.1, 0.0, 0.1]);
    assert_eq!(steps_sym(0.1, 1), vec![0.0]);
}
