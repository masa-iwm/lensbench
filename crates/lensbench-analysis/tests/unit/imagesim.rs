//! `lensbench_analysis::imagesim` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::imagesim::*;

#[test]
fn convolve_with_a_delta_is_identity() {
    let img: Vec<f64> = (0..12).map(|v| v as f64).collect();
    let ker = vec![0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
    let out = convolve(&img, 4, 3, &ker, 3).unwrap();
    for (a, b) in img.iter().zip(&out) {
        assert!((a - b).abs() < 1e-12);
    }
}

#[test]
fn convolve_shifts_by_the_kernel_offset() {
    let mut img = vec![0.0; 25];
    img[12] = 1.0;
    // 核の中心から +x に 1
    let mut ker = vec![0.0; 9];
    ker[5] = 1.0;
    let out = convolve(&img, 5, 5, &ker, 3).unwrap();
    assert!((out[13] - 1.0).abs() < 1e-12);
}

/// 組ごとの畳み込みの和が、直接の畳み込み（像の外は 0）の和と同じ（大きさの違う核、奇数と偶数の像）
#[test]
fn convolve_sum_matches_direct_convolution() {
    let mut st = 0x2545_f491_4f6c_dd1du64;
    let mut rnd = || {
        st ^= st << 13;
        st ^= st >> 7;
        st ^= st << 17;
        (st >> 11) as f64 / (1u64 << 53) as f64
    };
    let (w, h) = (13, 8);
    let imgs: Vec<Vec<f64>> = (0..3)
        .map(|_| (0..w * h).map(|_| rnd()).collect())
        .collect();
    let kers: Vec<(usize, Vec<f64>)> = [3usize, 7, 5]
        .iter()
        .map(|&n| (n, (0..n * n).map(|_| rnd()).collect()))
        .collect();
    let patches: Vec<Patch> = (imgs.iter()).map(|i| Patch::trim(i.clone(), w)).collect();
    let got = {
        let items: Vec<_> = (patches.iter().zip(&kers))
            .map(|(i, (n, k))| (i, k.as_slice(), *n))
            .collect();
        convolve_sum(&items, w, h, 0).unwrap()
    };
    let items: Vec<(&[f64], &[f64], usize)> = imgs
        .iter()
        .zip(&kers)
        .map(|(i, (n, k))| (i.as_slice(), k.as_slice(), *n))
        .collect();
    let mut want = vec![0.0; w * h];
    for (img, ker, n) in &items {
        let r = (*n / 2) as i64;
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let mut v = 0.0;
                for ky in 0..*n as i64 {
                    for kx in 0..*n as i64 {
                        let (sx, sy) = (x - (kx - r), y - (ky - r));
                        if sx >= 0 && sy >= 0 && sx < w as i64 && sy < h as i64 {
                            v += ker[(ky * *n as i64 + kx) as usize]
                                * img[(sy * w as i64 + sx) as usize];
                        }
                    }
                }
                want[(y * w as i64 + x) as usize] += v;
            }
        }
    }
    for (a, b) in got.iter().zip(&want) {
        assert!((a - b).abs() < 1e-12, "{a} vs {b}");
    }
}

#[test]
fn splat_conserves_energy_inside() {
    let mut img = vec![0.0; 16];
    splat(&mut img, 4, 4, 1.3, 2.6, 2.0);
    assert!((img.iter().sum::<f64>() - 2.0).abs() < 1e-12);
}
