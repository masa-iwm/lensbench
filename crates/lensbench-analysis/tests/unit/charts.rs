//! `lensbench_analysis::charts` の試験: 画素の値が図形の覆う面積の割合になること、図ごとの寸法

use lensbench_analysis::charts::raster::{clip, paint, Layer};
use lensbench_analysis::charts::{cipa, iso12233, iso12233_2024 as iso2024};
use lensbench_analysis::charts::{usaf_lw_ph, Chart};
use lensbench_analysis::imagesim::SimImage;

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

/// 図 c の、図の座標の長方形 [x0, x1] × [y0, y1] の画素（行ごと）。k は 1 mm の画素の数
fn cut(im: &SimImage, k: f64, [x0, x1]: [f64; 2], [y0, y1]: [f64; 2]) -> Vec<Vec<f64>> {
    let at = |v: f64| (v * k).round() as usize;
    (at(y0)..at(y1).max(at(y0) + 1))
        .map(|j| im.channels[0][j * im.width + at(x0)..j * im.width + at(x1)].to_vec())
        .collect()
}

/// CIPA の図: くさびと掃引の線の太さ（2 / v mm）と本数、傾いた正方形の面積・頂点の位置（図 A.3〜A.5 の寸法）
#[test]
fn cipa_chart_dimensions() {
    let n = 2000;
    let im = Chart::CipaStyle.draw(n).unwrap();
    assert_eq!((im.width, im.height, im.channels.len()), (3000, n, 1));
    let k = n as f64 / cipa::H;
    let black = |x: [f64; 2], y: [f64; 2]| -> f64 {
        let c = cut(&im, k, x, y);
        c.iter().map(|r| r.len() as f64 - sum(r)).sum::<f64>() / k / k
    };
    // 大きいくさび: 細かさ v の所（中心から 105 − 4.2 v）の黒は 5 本 × 2 / v。縦のものは x = 180、横のものは y = 130
    for v in [3.5, 7.5, 12.5, 22.5] {
        let u = 105.0 - 4.2 * v;
        let (want, h) = (10.0 / v, 9.0 / v + 0.8);
        let a = black([180.0 - h, 180.0 + h], [99.8 - u, 100.2 - u]) / 0.4;
        let b = black([149.8 + u, 150.2 + u], [130.0 - h, 130.0 + h]) / 0.4;
        assert!((a - want).abs() < 0.01 * want, "{v}: {a} {want}");
        assert!((b - want).abs() < 0.01 * want, "{v}: {b} {want}");
    }
    // 小さいくさび: 四隅の 8 つが同じ太さ（中ほどの細かさ 11 で 0.909 mm）
    for s in [-1.0, 1.0] {
        for t in [-1.0, 1.0] {
            let (x, y) = (150.0 + s * (103.5 - 18.88555), 100.0 + t * 80.0);
            let a = black([x - 0.2, x + 0.2], [y - 2.0, y + 2.0]) / 0.4;
            let (x, y) = (150.0 + s * 106.5, 100.0 + t * (66.0 - 18.88555));
            let b = black([x - 2.0, x + 2.0], [y - 0.2, y + 0.2]) / 0.4;
            assert!((a - 10.0 / 11.0).abs() < 0.02, "{a}");
            assert!((b - 10.0 / 11.0).abs() < 0.02, "{b}");
        }
    }
    // 縦の掃引: 粗い列は 91 mm、細かい列は 77 mm で、黒は半分。粗い列の始めの線は太さ 1 mm（7 mm の幅）
    for (x, len, first) in [(192.0, 91.0, 1.0), (200.0, 77.0, 1.0 / 7.0)] {
        let a = black([x, x + 7.0], [100.0 - len, 100.0]) / 7.0;
        assert!((a - len / 2.0).abs() < 0.6, "{a}");
        let y = 100.0 - len;
        let a = black([x, x + 7.0], [y, y + first]) / 7.0;
        assert!((a - first).abs() < 0.05, "{a}");
    }
    // 正方形: 13 × 13 mm。右下の頂点までの寸法（右端・下端から）
    for (i, (c, _)) in cipa::squares().into_iter().enumerate().skip(2) {
        let a = black([c[0] - 7.5, c[0] + 7.5], [c[1] - 7.5, c[1] + 7.5]);
        // 円は、まわりの白い所には入らない
        assert!((a - 169.0).abs() < 0.3, "{i}: {a}");
    }
    let far = |i: usize| {
        let (c, deg) = cipa::squares()[i];
        let (s, k) = deg.to_radians().sin_cos();
        [c[0] + 6.5 * (k - s), c[1] + 6.5 * (k + s)]
    };
    for (i, x, y) in [
        (0, 149.1988, 200.0 - 110.8426),
        (1, 170.0509, 200.0 - 78.8161),
        (2, 29.0754, 200.0 - 166.4582),
        (5, 282.7421, 200.0 - 19.4582),
        (6, 63.3676, 200.0 - 159.293),
        (9, 248.4499, 200.0 - 26.6234),
    ] {
        let p = far(i);
        assert!(
            (p[0] - x).abs() < 2e-4 && (p[1] - y).abs() < 2e-4,
            "{i}: {p:?}"
        );
    }
}

/// サイン波の星: 縦横比、灰色の値、円に沿った明るさが 144 周期のサイン波（画素の平均のぶんだけ弱い）
#[test]
fn sine_star_values() {
    let n = 1080;
    let im = Chart::SineStar.draw(n).unwrap();
    assert_eq!((im.width, im.height, im.channels.len()), (1160, n, 1));
    let k = n as f64 / iso2024::STAR_H;
    let v = |x: f64, y: f64| im.channels[0][(y * k) as usize * im.width + (x * k) as usize];
    // 地、四隅の黒と白、灰色の始めと終わりと途中（表 E.2 の 255 を 1 とする値）
    for (x, y, want) in [
        (35.0, 60.0, 46.0),
        (3.0, 3.0, 0.0),
        (20.0, 10.0, 255.0),
        (270.0, 260.0, 255.0),
        (270.0, 60.0, 255.0),
        (270.0, 40.0, 238.0),
        (20.0, 40.0, 153.0),
        (70.0, 260.0, 68.0),
        (270.0, 210.0, 0.0),
    ] {
        assert!(
            (v(x, y) - want / 255.0).abs() < 1e-12,
            "{x} {y}: {}",
            v(x, y)
        );
    }
    // 画素を細かく分けて数えた平均と合う（いちばん細かい所の近くと、縁の近く）
    let fine = |x: f64, y: f64, a: f64| {
        let m = 40;
        let mut s = 0.0;
        for j in 0..m {
            for i in 0..m {
                let d = |q: usize| ((q as f64 + 0.5) / m as f64 - 0.5) * a;
                s += 0.5 + 0.5 * (144.0 * (y + d(j)).atan2(x + d(i))).cos();
            }
        }
        s / (m * m) as f64
    };
    for (x, y) in [(20.0, 3.0), (-14.0, 21.0), (60.0, -70.0), (-110.0, 5.0)] {
        let (got, want) = (
            iso2024::star_value([145.0 + x, 135.0 + y], 0.25),
            fine(x, y, 0.25),
        );
        assert!((got - want).abs() < 5e-3, "{x} {y}: {got} {want}");
    }
    // 縁から 25 mm 内側の円の上の、144 周期の振幅
    let (mut re, mut im_) = (0.0, 0.0);
    let m = 144 * 40;
    for i in 0..m {
        let a = i as f64 / m as f64 * std::f64::consts::TAU;
        let p = iso2024::star_value([145.0 + 100.0 * a.cos(), 135.0 + 100.0 * a.sin()], 0.25);
        re += p * (144.0 * a).cos() * 2.0 / m as f64;
        im_ += p * (144.0 * a).sin() * 2.0 / m as f64;
    }
    assert!((re - 0.5).abs() < 0.01 && im_.abs() < 1e-9, "{re} {im_}");
    assert!((iso2024::star_lw_ph(125.0) - 99.007).abs() < 1e-3);
}

/// 斜めの星: 1 つの正方形は有効な範囲の高さの 25 %、暗い扇は上から時計回りに 5°〜50° から 4 つ
#[test]
fn slanted_star_values() {
    let n = 800;
    let im = Chart::SlantedStar.draw(n).unwrap();
    assert_eq!((im.width, im.height, im.channels.len()), (1200, n, 1));
    let k = n as f64 / iso2024::EDGE_H;
    let v = |x: f64, y: f64| im.channels[0][(y * k) as usize * im.width + (x * k) as usize];
    let centers = iso2024::edge_centers();
    assert_eq!(centers.len(), 9);
    // 4:3 の画面の像高 166.67 mm（対角の半分）の 50 %・45 %・70 %
    let mut r: Vec<f64> = centers
        .iter()
        .map(|c| (c[0] - 150.0).hypot(c[1] - 100.0) / (500.0 / 3.0))
        .collect();
    r.sort_by(f64::total_cmp);
    for (a, b) in r
        .iter()
        .zip([0.0, 0.45, 0.45, 0.5, 0.5, 0.7, 0.7, 0.7, 0.7])
    {
        assert!((a - b).abs() < 1e-12);
    }
    for c in &centers {
        for a in (0..360).step_by(3) {
            let t = (a as f64).to_radians();
            // 扇の境目（5°、50°…）から離れた向き
            let q = (a as f64 - 5.0).rem_euclid(45.0);
            if !(3.0..42.0).contains(&q) {
                continue;
            }
            let dark = (a as f64 - 5.0).rem_euclid(90.0) < 45.0;
            let got = v(c[0] + 20.0 * t.sin(), c[1] - 20.0 * t.cos());
            let want = if dark { 0.05 } else { 0.20 };
            assert!((got - want).abs() < 1e-12, "{c:?} {a}: {got}");
        }
    }
    let lost: f64 = im.channels[0].iter().map(|v| 0.20 - v).sum::<f64>() / k / k;
    // 一辺 2h の正方形の中の、5°〜50° の扇は h²/2 (2 − tan 5° − tan 40°)
    let tan = |a: f64| a.to_radians().tan();
    let dark = 9.0 * 4.0 * 25.0 * 25.0 / 2.0 * (2.0 - tan(5.0) - tan(40.0));
    assert!((lost / 0.15 - dark).abs() < 1e-6, "{lost}");
}
