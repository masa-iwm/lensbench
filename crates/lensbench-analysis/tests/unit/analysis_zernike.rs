//! `lensbench_analysis::analysis::zernike` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::analysis::*;

/// 遮蔽比 0 の円環の項は Standard と同じ
#[test]
fn annular_zero_is_standard() {
    let nm = zern_nm(ZernKind::Standard, 66);
    let (a, b) = (
        ZernBasis::annular(&nm, 0.0),
        ZernBasis::new(ZernKind::Standard, &nm),
    );
    let (mut va, mut vb) = (vec![0.0; nm.len()], vec![0.0; nm.len()]);
    for &(x, y) in &[(0.1, 0.2), (-0.5, 0.3), (0.7, -0.6), (0.0, 1.0)] {
        a.eval(x, y, &mut va, 1);
        b.eval(x, y, &mut vb, 1);
        for (p, q) in va.iter().zip(&vb) {
            assert!((p - q).abs() < 1e-9 * q.abs().max(1.0), "{p} vs {q}");
        }
    }
}

/// 円環の上で正規直交（面積で平均した積が単位行列）。極座標の格子で積分する
#[test]
fn annular_is_orthonormal() {
    let eps = 0.4;
    let nm = zern_nm(ZernKind::Annular, 45);
    let b = ZernBasis::annular(&nm, eps);
    let n = nm.len();
    let (x, w) = gauss_legendre_ab(40, eps, 1.0);
    let nt = 96;
    let mut g = vec![0.0; n * n];
    let mut v = vec![0.0; n];
    for (&r, &wr) in x.iter().zip(&w) {
        for k in 0..nt {
            let t = 2.0 * std::f64::consts::PI * k as f64 / nt as f64;
            b.eval(r * t.cos(), r * t.sin(), &mut v, 1);
            let a = wr * r * 2.0 * std::f64::consts::PI / nt as f64;
            for i in 0..n {
                for j in 0..n {
                    g[i * n + j] += a * v[i] * v[j];
                }
            }
        }
    }
    let area = std::f64::consts::PI * (1.0 - eps * eps);
    for i in 0..n {
        for j in 0..n {
            let e = if i == j { 1.0 } else { 0.0 };
            assert!(
                (g[i * n + j] / area - e).abs() < 1e-9,
                "{i} {j} {}",
                g[i * n + j] / area
            );
        }
    }
    // 動径は r = 1 で正（Standard と同じ向き）
    b.eval(0.0, 1.0, &mut v, 1);
    assert!(v[3] > 0.0 && v[10] > 0.0);
}

/// 高い次数の円環の項も正規直交（べきの係数で持つと 40 次から崩れる）
#[test]
fn high_order_annular_terms_are_orthonormal() {
    for (eps, m) in [(0.0, 0), (0.4, 0), (0.4, 7), (0.9, 2)] {
        let nm: Vec<_> = (m..64).step_by(2).map(|n| (n, m, true)).collect();
        let b = ZernBasis::annular(&nm, eps);
        let (x, w) = gauss_legendre_ab(80, eps, 1.0);
        let rows: Vec<Vec<f64>> = (x.iter())
            .map(|&r| {
                let mut v = vec![0.0; nm.len()];
                b.eval(r, 0.0, &mut v, 1);
                v
            })
            .collect();
        // cos² の平均は m = 0 で 1、ほかは 1/2
        let k = if m == 0 { 2.0 } else { 1.0 } / (1.0 - eps * eps);
        for i in 0..nm.len() {
            for j in 0..=i {
                let s: f64 = (0..x.len())
                    .map(|q| k * w[q] * x[q] * rows[q][i] * rows[q][j])
                    .sum();
                let e = if i == j { 1.0 } else { 0.0 };
                assert!((s - e).abs() < 1e-10, "{eps} {m} {i} {j}: {s}");
            }
        }
    }
}
