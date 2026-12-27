//! `lensbench_analysis::charts` の試験: 画素の値が図形の覆う面積の割合になること、図ごとの寸法

use lensbench_analysis::charts::raster::{paint, Layer};
use lensbench_analysis::charts::{usaf_lw_ph, Chart};

fn sum(v: &[f64]) -> f64 {
    v.iter().sum()
}

/// 図形の面積（画素の数）が、位置・傾きによらず画素の値の和になる。1 画素の値は覆う割合そのもの
#[test]
fn pixels_hold_the_covered_area() {
    let one = |l: Layer| paint((20, 16), 1.0, [0.0; 3], &[l], true).remove(0);
    let mut l = Layer::gray(1.0);
    l.rect(2.25, 3.5, 7.5, 5.25);
    let v = one(l);
    assert!((sum(&v) - 5.25 * 1.75).abs() < 1e-12);
    assert!((v[3 * 20 + 2] - 0.75 * 0.5).abs() < 1e-12);
    assert!((v[5 * 20 + 7] - 0.5 * 0.25).abs() < 1e-12);
    assert_eq!(v[4 * 20 + 4], 1.0);
    assert_eq!(v[4 * 20 + 12], 0.0);
    // 回る向きが逆でも同じ。斜めの帯は長さ × 太さ
    let mut l = Layer::gray(1.0);
    l.line([3.3, 2.1], [15.9, 12.7], 0.37);
    let a = one(l.clone());
    let want = (12.6f64).hypot(10.6) * 0.37;
    assert!((sum(&a) - want).abs() < 1e-12, "{}", sum(&a));
    l.polys[0].reverse();
    let b = one(l);
    assert!(a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-12));
    // 三角形の斜めの縁が通る画素: 対角で半分
    let mut l = Layer::gray(1.0);
    l.polys.push(vec![[2.0, 2.0], [10.0, 10.0], [2.0, 10.0]]);
    let v = one(l);
    assert!((sum(&v) - 32.0).abs() < 1e-12);
    assert!((v[5 * 20 + 5] - 0.5).abs() < 1e-12);
    // 円と輪
    let mut l = Layer::gray(1.0);
    l.arc([10.0, 8.0], 0.0, 5.3, 0.0, 360.0);
    let pi = std::f64::consts::PI;
    assert!((sum(&one(l)) - pi * 5.3 * 5.3).abs() < 1e-9);
    let mut l = Layer::gray(1.0);
    l.arc([10.0, 8.0], 3.0, 6.0, 45.0, 225.0);
    assert!((sum(&one(l)) - pi * 27.0 / 2.0).abs() < 1e-9);
}

/// 同じ組の隣り合う図形の境目に地の色が残らず、上の組は下を覆う
#[test]
fn layers_cover_and_neighbors_join() {
    let mut a = Layer::gray(1.0);
    a.rect(0.0, 0.0, 2.5, 4.0);
    a.rect(2.5, 0.0, 6.0, 4.0);
    let mut b = Layer::new([0.0, 0.5, 1.0]);
    b.rect(1.0, 1.0, 2.0, 2.5);
    let v = paint((6, 4), 1.0, [0.0; 3], &[a, b], false);
    assert_eq!(v[0][2], 1.0);
    assert_eq!([v[0][7], v[1][7], v[2][7]], [0.0, 0.5, 1.0]);
    assert_eq!(v[0][13], 0.5);
}

/// グリッドの図: 64 画素ごとに 2 画素の線、升目の中心に 3 画素の点。大きさを変えても線の太さの割合は同じ
#[test]
fn grid_chart_dimensions() {
    let g = Chart::Grid.draw(512).unwrap();
    assert_eq!((g.width, g.height, g.channels.len()), (512, 512, 1));
    let c = &g.channels[0];
    let line = |k: usize| k % 64 < 2 || k == 511;
    let dot = |k: usize| (k % 64).abs_diff(32) <= 1;
    for (k, v) in c.iter().enumerate() {
        let (i, j) = (k % 512, k / 512);
        let on = line(i) || line(j) || (dot(i) && dot(j));
        assert_eq!(*v, if on { 1.0 } else { 0.0 }, "({i}, {j})");
    }
    let h = Chart::Grid.draw(768).unwrap();
    let mean = |v: &[f64]| sum(v) / v.len() as f64;
    assert!((mean(&h.channels[0]) - mean(c)).abs() < 1e-3);
    // RGB の形は、線が白、点の色が 4 通り
    let rgb = Chart::ColorGrid.draw(512).unwrap();
    assert_eq!(rgb.channels.len(), 3);
    let at = |i: usize, j: usize| [0, 1, 2].map(|c| rgb.channels[c][j * 512 + i]);
    assert_eq!(at(64, 10), [1.0; 3]);
    assert_eq!(at(32, 32), [1.0, 0.0, 0.0]);
    assert_eq!(at(96, 32), [0.0, 1.0, 0.0]);
    assert_eq!(at(160, 32), [0.0, 0.0, 1.0]);
}

/// 点の並び: 9 × 9 点、1 点は 4 画素分の光、真ん中の点は画像の中心
#[test]
fn points_chart_dimensions() {
    for n in [512, 300] {
        let p = Chart::Points.draw(n).unwrap();
        assert_eq!(p.channels.len(), 3);
        let c = &p.channels[1];
        assert!((sum(c) - 81.0 * 4.0).abs() < 1e-9);
        let m = n / 2;
        for (i, j) in [(m - 1, m - 1), (m, m)] {
            assert_eq!(c[j * n + i], 1.0);
        }
        assert_eq!(c[m * n + m + 1], 0.0);
    }
}

/// 3 本線: 線の太さがグループで 2 倍、要素で 2^(1/6) 倍に細かくなり、描いた線の幅がその値になる
#[test]
fn usaf_chart_dimensions() {
    assert!((usaf_lw_ph(1, 1) / usaf_lw_ph(0, 1) - 2.0).abs() < 1e-12);
    assert!((usaf_lw_ph(0, 4) / usaf_lw_ph(0, 1) - 2f64.sqrt()).abs() < 1e-12);
    assert_eq!(Chart::Usaf1951.finest(), Some(usaf_lw_ph(4, 6)));
    let n = 2000;
    let c = Chart::Usaf1951.draw(n).unwrap().channels.remove(0);
    // グループ 0・要素 1 の横の組: 左端の番号の右、縦に切ると黒い線が 3 本、太さは画像の高さ ÷ LW/PH
    let w1 = 1.0 / usaf_lw_ph(0, 1);
    let total: f64 = (0..5).map(|g| 17.0 / usaf_lw_ph(g, 1)).sum();
    let x = ((1.0 - total) / 2.0 + 6.0 * w1) * n as f64;
    let (y0, y1) = (0.12, 0.13 + 5.5 * w1);
    let cut: Vec<f64> = ((y0 * n as f64) as usize..(y1 * n as f64) as usize)
        .map(|j| 1.0 - c[j * n + x as usize])
        .collect();
    assert!((sum(&cut) - 3.0 * w1 * n as f64).abs() < 1e-9);
    let edges = cut.windows(2).filter(|p| p[0] < 0.5 && p[1] >= 0.5).count();
    assert_eq!(edges, 3);
    // 図は枠に収まる（縁の 1 周は白）
    let border = |k: usize| [c[k], c[(n - 1) * n + k], c[k * n], c[k * n + n - 1]];
    assert!((0..n).all(|k| border(k) == [1.0; 4]));
}

#[test]
fn checker_and_gray_steps() {
    let c = Chart::Checker.draw(64).unwrap().channels.remove(0);
    for (k, v) in c.iter().enumerate() {
        assert_eq!(*v, ((k % 64 / 8 + k / 64 / 8 + 1) % 2) as f64);
    }
    let g = Chart::GraySteps.draw(110).unwrap().channels.remove(0);
    for k in 0..=10 {
        assert!((g[10 * 110 + 10 * k + 5] - k as f64 / 10.0).abs() < 1e-12);
        assert!((g[100 * 110 + 10 * k + 5] - (10 - k) as f64 / 10.0).abs() < 1e-12);
    }
}

#[test]
fn names_round_trip_and_small_heights_are_rejected() {
    for c in Chart::ALL {
        assert_eq!(Chart::from_name(c.name()), Some(c));
        assert!(c.draw(8).is_err());
    }
    assert_eq!(Chart::from_name("x"), None);
}
