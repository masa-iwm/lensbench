//! `lensbench_core::freeform` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::freeform::*;

#[test]
fn serde_rebuilds_groups_from_coef() {
    // 書き出しに内部の多項式は入らず、読み直すと coef から作り直す
    let mut z = ZernSag::new(
        false,
        5.0,
        vec![0.0, 1e-3, 0.0, 2e-3, 0.0, 0.0, 0.0, 0.0, 0.0, 3e-4],
        false,
    );
    z.dx = 0.1;
    let txt = serde_json::to_string(&z).unwrap();
    assert!(!txt.contains("groups") && !txt.contains("mmax"), "{txt}");
    let back: ZernSag = serde_json::from_str(&txt).unwrap();
    assert_eq!(back, z);
    assert_eq!(back.eval(1.0, 2.0), z.eval(1.0, 2.0));
    // 食い違った内部の値を与えても使わない（余分なフィールドは無視して作り直す）
    let bad = txt.replacen('{', r#"{"groups":[[40,true,[1.0]]],"mmax":40,"#, 1);
    let back: ZernSag = serde_json::from_str(&bad).unwrap();
    assert_eq!(back, z);
    assert_eq!(back.eval(1.0, 2.0), z.eval(1.0, 2.0));
    // 項の数が上限を超えるものは断る
    for (fringe, n) in [(true, 38), (false, 232)] {
        let big = ZernSag {
            coef: vec![1e-6; n],
            fringe,
            ..z.clone()
        };
        let e = serde_json::from_str::<ZernSag>(&serde_json::to_string(&big).unwrap())
            .unwrap_err()
            .to_string();
        assert!(e.contains("at most"), "{e}");
    }
}

#[test]
fn radial_terms_are_accurate_up_to_order_20() {
    // 動径多項式 R_n^m（n ≤ 20、Standard の 231 項）の ρ^m を除いた部分を、整数の係数（u128 で厳密）の
    // double-double の Horner と比べる。ρ² のべきで f64 の Horner にすると ρ → 1 で 3e-10 ずれた（x = 2ρ² − 1 のべきは 3e-13）
    fn two_sum(a: f64, b: f64) -> (f64, f64) {
        let s = a + b;
        let bb = s - a;
        (s, (a - (s - bb)) + (b - bb))
    }
    let fact = |q: u32| -> u128 { (1..=q as u128).product() };
    let mut worst = 0.0f64;
    for j in 1..=231 {
        let (n, m, _) = zern_nm(j, false);
        let k = ((n - m) / 2) as usize;
        let mut a = vec![0.0; k + 1];
        a[k] = 1.0;
        for i in 0..=200 {
            let r2 = i as f64 / 200.0;
            let mut acc = (0.0f64, 0.0f64);
            for t in (0..=k).rev() {
                let s = (k - t) as u32;
                let c = (fact(n - s) / (fact(s) * fact((n + m) / 2 - s) * fact((n - m) / 2 - s)))
                    as f64;
                let c = if s.is_multiple_of(2) { c } else { -c };
                // acc = acc * r2 + c（double-double）
                let p = acc.0 * r2;
                let e = acc.0.mul_add(r2, -p) + acc.1 * r2;
                let (hi, lo) = two_sum(p, e);
                let (s1, e1) = two_sum(hi, c);
                acc = two_sum(s1, e1 + lo);
            }
            let exact = acc.0 + acc.1;
            let (v, _) = ZGroup::new(m, true, a.clone()).eval(2.0 * r2 - 1.0);
            // 値の大きさ（ρ → 0 で m が大きいと C(k + m, k) 倍になる）に対する誤差
            worst = worst.max((v - exact).abs() / exact.abs().max(1.0));
        }
    }
    assert!(worst < 5e-13, "{worst:e}");
}

#[test]
fn noll_and_fringe_order() {
    let noll: Vec<_> = (1..=11).map(|j| zern_nm(j, false)).collect();
    assert_eq!(
        noll,
        vec![
            (0, 0, true),
            (1, 1, true),
            (1, 1, false),
            (2, 0, true),
            (2, 2, false),
            (2, 2, true),
            (3, 1, false),
            (3, 1, true),
            (3, 3, false),
            (3, 3, true),
            (4, 0, true),
        ]
    );
    let fr: Vec<_> = [1, 2, 3, 4, 5, 6, 7, 9, 10, 16, 17, 25, 36, 37]
        .iter()
        .map(|&j| zern_nm(j, true))
        .collect();
    assert_eq!(
        fr,
        vec![
            (0, 0, true),
            (1, 1, true),
            (1, 1, false),
            (2, 0, true),
            (2, 2, true),
            (2, 2, false),
            (3, 1, true),
            (4, 0, true),
            (3, 3, true),
            (6, 0, true),
            (4, 4, true),
            (8, 0, true),
            (10, 0, true),
            (12, 0, true),
        ]
    );
}

#[test]
fn zernike_values_and_gradient() {
    // Noll Z4 = √3 (2ρ² − 1)、Z5 = √6 ρ² sin 2φ、Z8 = √8 (3ρ³ − 2ρ) cos φ
    let (x, y, r) = (0.7, -1.3, 2.5);
    let (u, v) = (x / r, y / r);
    let rho2: f64 = u * u + v * v;
    let one = |j: usize| {
        let mut c = vec![0.0; j];
        c[j - 1] = 1.0;
        ZernSag::new(false, r, c, true)
    };
    let phi = v.atan2(u);
    let rho = rho2.sqrt();
    assert!((one(4).eval(x, y).0 - 3f64.sqrt() * (2.0 * rho2 - 1.0)).abs() < 1e-14);
    assert!((one(5).eval(x, y).0 - 6f64.sqrt() * rho2 * (2.0 * phi).sin()).abs() < 1e-14);
    assert!(
        (one(8).eval(x, y).0 - 8f64.sqrt() * (3.0 * rho.powi(3) - 2.0 * rho) * phi.cos()).abs()
            < 1e-14
    );
    // 勾配を差分と比べる（231 項・Fringe 37 項）
    for z in [
        ZernSag::new(
            false,
            r,
            (1..=231).map(|i| (i as f64 * 0.37).sin()).collect(),
            true,
        ),
        ZernSag::new(
            true,
            r,
            (1..=37).map(|i| (i as f64 * 0.91).cos()).collect(),
            true,
        ),
    ] {
        let h = 1e-6;
        let (_, zx, zy) = z.eval(x, y);
        let nx = (z.eval(x + h, y).0 - z.eval(x - h, y).0) / (2.0 * h);
        let ny = (z.eval(x, y + h).0 - z.eval(x, y - h).0) / (2.0 * h);
        assert!((zx - nx).abs() < 1e-6 * (1.0 + zx.abs()), "{zx} {nx}");
        assert!((zy - ny).abs() < 1e-6 * (1.0 + zy.abs()), "{zy} {ny}");
        let s: f64 = z
            .coef
            .iter()
            .enumerate()
            .map(|(i, &a)| a * z.term(i + 1, x, y).0)
            .sum();
        assert!((s - z.eval(x, y).0).abs() < 1e-12, "{s}");
    }
}

#[test]
fn grid_bicubic_reproduces_cubic() {
    // 双三次の多項式は、正しい微分を与えれば双三次の補間でそのまま戻る
    let f = |x: f64, y: f64| {
        (
            0.1 * x * x * x - 0.2 * x * y * y + 0.05 * x * y + 0.3 * y,
            0.3 * x * x - 0.2 * y * y + 0.05 * y,
            -0.4 * x * y + 0.05 * x + 0.3,
            -0.4 * y + 0.05,
        )
    };
    let (nx, ny, dx, dy, xd, yd) = (7, 5, 0.5, 0.8, 0.1, -0.2);
    let mut text = format!("{nx} {ny} {dx} {dy} 0 {xd} {yd}\n");
    for row in 0..ny {
        for ix in 0..nx {
            let x = (ix as f64 - 3.0) * dx + xd;
            let y = ((ny - 1 - row) as f64 - 2.0) * dy + yd;
            let (z, zx, zy, zxy) = f(x, y);
            text += &format!("{z} {zx} {zy} {zxy} 0\n");
        }
    }
    let g = GridSag::from_dat(&text).unwrap();
    for (x, y) in [(0.33, 0.21), (-1.2, -1.5), (1.4, 1.3), (0.1, -0.2)] {
        let (z, zx, zy) = g.eval(x, y).unwrap();
        let e = f(x, y);
        assert!((z - e.0).abs() < 1e-13 && (zx - e.1).abs() < 1e-12 && (zy - e.2).abs() < 1e-12);
    }
    assert_eq!(g.eval(1.8, 0.0), Some((0.0, 0.0, 0.0)));
}

#[test]
fn zernike_decenter_defaults_to_zero() {
    // 項の中心の偏心 dx・dy は省けば 0（ファイルに書くのは偏心させるときだけでよい）
    let z: ZernSag = serde_json::from_str(
        r#"{"fringe": false, "norm": 5.0, "coef": [0.0, 1e-3], "extrapolate": false}"#,
    )
    .unwrap();
    assert_eq!(z, ZernSag::new(false, 5.0, vec![0.0, 1e-3], false));
}

/// Irregular の矢高のニュートン法が 2 点を行き来して縮まらない点は、途中の値でなく NaN。求まる点の値は面の式を満たす
#[test]
fn irregular_sag_is_nan_when_newton_does_not_settle() {
    use lensbench_core::shape::Irregular;
    let ir = Irregular::new(
        0.04808743325491918,
        -0.1394322794036772,
        [-0.4109762432801276, 0.9964569829147036],
        [12.196204920724814, 14.2558443762025],
        [0.8154938927053301, 0.41239978884698814, -0.9898882926599071],
        160.12819027212348,
        10.0,
    );
    let (z, _, _) = ir.sag(-5.906556793723601, 9.983211182575298);
    assert!(z.is_nan(), "{z}");
    assert!(ir.sag(-2.0, 3.0).0.is_finite());
}
