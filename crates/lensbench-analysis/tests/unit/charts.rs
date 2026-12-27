//! `lensbench_analysis::charts` の試験: 画素の値が図形の覆う面積の割合になること、図ごとの寸法

use lensbench_analysis::charts::iso12233;
use lensbench_analysis::charts::raster::{clip, paint, Layer};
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

/// 斜めの辺が、1 行の中で画像の左右の端を横切っても、端の画素は覆う割合そのもの
#[test]
fn edges_crossing_the_sides_keep_the_area() {
    // 1 行で 8 画素進む斜めの縁の三角形を、広い画像と、その一部だけの画像に描く
    let tri = |dx: f64| {
        let mut l = Layer::gray(1.0);
        l.polys
            .push(vec![[-3.0 + dx, 0.3], [21.0 + dx, 3.3], [-3.0 + dx, 3.3]]);
        l
    };
    let small = paint((6, 5), 1.0, [0.0; 3], &[tri(0.0)], true).remove(0);
    let wide = paint((30, 5), 1.0, [0.0; 3], &[tri(4.0)], true).remove(0);
    for j in 0..5 {
        for i in 0..6 {
            let (a, b) = (small[j * 6 + i], wide[j * 30 + i + 4]);
            assert!((a - b).abs() < 1e-12, "({i}, {j}): {a} {b}");
        }
    }
}

/// 切った多角形: 角を切った残りの形、全部が中・外のとき
#[test]
fn clip_keeps_the_part_inside() {
    let area = |p: &[[f64; 2]]| {
        let s: f64 = (0..p.len())
            .map(|i| {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum();
        s.abs() / 2.0
    };
    let t = [[-1.0, 0.0], [3.0, 0.0], [-1.0, 4.0]];
    // x ≥ 0 の三角形（面積 4.5）から、x > 2 の角（0.5）を除く
    assert!((area(&clip(&t, 0.0, 0.0, 2.0, 9.0)) - 4.0).abs() < 1e-12);
    assert_eq!(clip(&t, -5.0, -5.0, 5.0, 5.0), t.to_vec());
    assert!(clip(&t, 5.0, 5.0, 6.0, 6.0).is_empty());
}

/// ISO 12233:2000 の形の図: 縦横比、くさびと掃引の線の太さ（2 / v mm）と本数、斜めの棒の傾き 1 : 10
#[test]
fn iso_chart_dimensions() {
    let n = 2000;
    let im = Chart::Iso12233Style.draw(n).unwrap();
    assert_eq!((im.width, im.height, im.channels.len()), (3556, n, 1));
    let k = n as f64 / iso12233::H;
    let c = &im.channels[0];
    // 左上からの mm で、1 行・1 列を切り、黒の長さ [mm] と黒の始まる数を数える
    let row = |y: f64, x0: f64, x1: f64| -> Vec<f64> {
        let j = (y * k) as usize;
        ((x0 * k) as usize..(x1 * k) as usize)
            .map(|i| 1.0 - c[j * im.width + i])
            .collect()
    };
    let col = |x: f64, y0: f64, y1: f64| -> Vec<f64> {
        let i = (x * k) as usize;
        ((y0 * k) as usize..(y1 * k) as usize)
            .map(|j| 1.0 - c[j * im.width + i])
            .collect()
    };
    let starts = |v: &[f64]| v.windows(2).filter(|p| p[0] < 0.5 && p[1] >= 0.5).count();
    let black = |v: &[f64]| sum(v) / k;
    let cx = iso12233::W / 2.0;
    // 大きい縦の 5 本線（v = 1〜6、y = 30〜90）と 9 本線（v = 5〜20）。切った画素の行の中心の細かさで比べる
    for (x, lines, v0, v1) in [(-26.0, 5, 1.0, 6.0), (25.0, 9, 5.0, 20.0)] {
        for y in [35.05, 60.05, 75.05] {
            let v = v0 + (v1 - v0) * (y - 30.0) / 60.0;
            // 目盛りに当たらない幅で切る（目盛りは縁から 2 mm 離れている）
            let half = (2 * lines - 1) as f64 / v + 1.5;
            let w = row(y, cx + x - half, cx + x + half);
            let want = lines as f64 * 2.0 / v;
            assert!((black(&w) - want).abs() < 2e-3, "{v}: {} {want}", black(&w));
            if v < 10.0 {
                assert_eq!(starts(&w), lines, "{v}");
            }
        }
    }
    // 横の 5 本線も同じ太さ（x = -70〜-10。目盛りの間の列）
    let x = ((cx - 38.5) * k).floor() + 0.5;
    let v = 1.0 + 5.0 * (x / k - (cx - 70.0)) / 60.0;
    let w = col(x / k, 94.0, 106.0);
    assert!((black(&w) - 10.0 / v).abs() < 2e-3, "{}", black(&w));
    // 掃引: 横と縦で同じ並び、始めの線は太さ 2 mm、黒は半分
    let a = row(170.0, cx - 70.0, cx + 70.0);
    let b = col(cx - 85.0, 30.0, 170.0);
    assert!((black(&a) - 70.0).abs() < 1.1 && (black(&b) - black(&a)).abs() < 0.2);
    assert!((black(&row(170.0, cx - 71.0, cx - 67.0)) - 2.0).abs() < 1e-9);
    // 縦の斜めの棒: 太さ 10 mm、左の縁が 10 mm 下がるごとに 1 mm 左へ
    let edge = |y: f64| {
        let w = row(y, cx - 9.0, cx + 9.5);
        assert!((black(&w) - 10.0).abs() < 1e-9);
        w.iter()
            .take_while(|v| **v < 1.0)
            .map(|v| 1.0 - v)
            .sum::<f64>()
            / k
    };
    assert!((edge(30.0) - edge(70.0) - 4.0).abs() < 1e-9);
    // 四隅の十字の中心は、黒 4 mm の中に白 2 mm
    for x in [cx - 140.0, cx + 140.0] {
        for y in [50.0, 150.0] {
            assert!((black(&row(y, x - 2.0, x + 2.0)) - 2.0).abs() < 0.2);
        }
    }
}
