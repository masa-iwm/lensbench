//! バイコーニック + XY 多項式の形（`biconic.rs`）

use lensbench_core::biconic::{term_index, term_powers, XSection, XyPoly, MAX_DEGREE, MAX_TERMS};
use lensbench_core::surface::{SurfType, Surface};
use std::sync::Arc;

fn face(c: f64, k: f64, x: Option<XSection>, xy: Option<XyPoly>) -> Surface {
    let mut d = Surface::default();
    d.set_type(SurfType::BiconicXy);
    d.c = c;
    d.k = k;
    *d.x_section_mut().unwrap() = x;
    *d.xy_mut().unwrap() = xy.map(Arc::new);
    d
}

/// 項の並びは OpticStudio の Extended Polynomial の列の順（X1Y0, X0Y1, X2Y0, X1Y1, X0Y2, X3Y0, …）
#[test]
fn terms_are_ordered_by_degree_then_x() {
    let first: Vec<_> = (0..9).map(term_powers).collect();
    let want = [
        (1, 0),
        (0, 1),
        (2, 0),
        (1, 1),
        (0, 2),
        (3, 0),
        (2, 1),
        (1, 2),
        (0, 3),
    ];
    assert_eq!(first, want);
    for k in 0..MAX_TERMS {
        let (i, j) = term_powers(k);
        assert_eq!(term_index(i, j), k);
    }
    assert_eq!(term_powers(MAX_TERMS - 1), (0, MAX_DEGREE));
}

/// 値は項ごとの和、勾配は値の差分と合う。x の奇数次があるとき・無いとき・y だけ・x だけ
#[test]
fn polynomial_and_gradient() {
    let odd: Vec<f64> = (0..MAX_TERMS)
        .map(|k| ((k * 7) as f64).sin() / (1.0 + k as f64))
        .collect();
    let pick = |f: fn(u32, u32) -> bool| -> Vec<f64> {
        let keep = |k| {
            let (i, j) = term_powers(k);
            f(i, j)
        };
        (odd.iter().enumerate())
            .map(|(k, a)| if keep(k) { *a } else { 0.0 })
            .collect()
    };
    for coef in [
        odd.clone(),
        pick(|i, _| i % 2 == 0),
        pick(|i, _| i == 0),
        pick(|_, j| j == 0),
        pick(|i, j| i + j == 3),
        Vec::new(),
    ] {
        let p = XyPoly::new(12.0, coef).unwrap();
        for (x, y) in [(0.0, 0.0), (3.0, -4.0), (-9.0, 7.0), (12.5, 1.0)] {
            let (u, v) = (x / 12.0f64, y / 12.0f64);
            let want: f64 = p
                .terms()
                .map(|(i, j, a)| a * u.powi(i as i32) * v.powi(j as i32))
                .sum();
            let (z, zx, zy) = p.eval(x, y);
            assert!((z - want).abs() < 1e-14, "{z} {want}");
            let h = 1e-5;
            let dx = (p.eval(x + h, y).0 - p.eval(x - h, y).0) / (2.0 * h);
            let dy = (p.eval(x, y + h).0 - p.eval(x, y - h).0) / (2.0 * h);
            assert!((zx - dx).abs() < 1e-8 && (zy - dy).abs() < 1e-8);
        }
    }
}

/// 土台の勾配、x・y の断面が同じなら円錐面、面の外は NaN
#[test]
fn biconic_base() {
    let xy = XyPoly::from_terms(10.0, &[(1, 0, 0.01), (2, 2, -0.02)]).unwrap();
    let d = face(0.02, -0.7, Some(XSection { c: -0.05, k: 0.4 }), Some(xy));
    let b = d.shape();
    let h = 1e-5;
    for (x, y) in [(0.0, 0.0), (3.0, -4.0), (-9.0, 7.0)] {
        let (_, zx, zy) = b.sag(x, y);
        let dx = (b.sag(x + h, y).0 - b.sag(x - h, y).0) / (2.0 * h);
        let dy = (b.sag(x, y + h).0 - b.sag(x, y - h).0) / (2.0 * h);
        assert!((zx - dx).abs() < 1e-9 && (zy - dy).abs() < 1e-9);
    }
    for x in [None, Some(XSection { c: 0.05, k: 0.2 })] {
        let d = face(0.05, 0.2, x, None);
        let r = d.shape();
        let (z, zx, _) = r.sag(3.0, 4.0);
        let (w, dw) = lensbench_core::shape::sag(0.05, 0.2, &[], 25.0);
        assert!((z - w).abs() < 1e-15 && (zx - 6.0 * dw).abs() < 1e-15);
        assert!(r.sag(30.0, 0.0).0.is_nan());
    }
}

/// 裏返しは矢高の符号と x の向きを変え、2 回で元に戻る
#[test]
fn flips() {
    let p = XyPoly::from_terms(5.0, &[(1, 0, 0.1), (2, 1, 0.2), (0, 3, -0.3)]).unwrap();
    let (mut n, mut m) = (p.clone(), p.clone());
    n.negate();
    m.mirror_x();
    assert_eq!(n.eval(1.0, 2.0).0, -p.eval(1.0, 2.0).0);
    assert_eq!(m.eval(1.0, 2.0).0, p.eval(-1.0, 2.0).0);
    n.negate();
    m.mirror_x();
    assert!(n == p && m == p);
}

/// 書き出しは 0 でない項だけ。悪い項・正規化半径は断る
#[test]
fn serde_terms() {
    let p = XyPoly::new(4.0, vec![0.0, 0.5, 0.0, 0.0, -1.0, 0.0]).unwrap();
    let t = serde_json::to_string(&p).unwrap();
    assert_eq!(t, r#"{"norm":4.0,"terms":[[0,1,0.5],[0,2,-1.0]]}"#);
    assert_eq!(serde_json::from_str::<XyPoly>(&t).unwrap(), p);
    for bad in [
        r#"{"norm":0,"terms":[]}"#,
        r#"{"norm":1,"terms":[[0,0,1]]}"#,
        r#"{"norm":1,"terms":[[11,10,1]]}"#,
        r#"{"norm":1,"terms":[[1,0,1],[1,0,2]]}"#,
        r#"{"norm":1,"terms":[],"n":1}"#,
    ] {
        assert!(serde_json::from_str::<XyPoly>(bad).is_err(), "{bad}");
    }
}

/// 偶数次非球面の係数からの項は、同じ形の矢高になる
#[test]
fn even_asphere_coefficients_become_terms() {
    let a = [1e-4, 2e-6, 0.0, -3e-10, 0.0, 0.0, 0.0, 1e-18];
    let p = XyPoly::from_even_asph(7.0, &a).unwrap();
    for (x, y) in [(0.0, 3.0), (1.0, 2.0), (-3.0, 0.5), (4.0, -5.0)] {
        let r2: f64 = x * x + y * y;
        let want: f64 = a.iter().zip(1..).map(|(a, n)| a * r2.powi(n)).sum();
        let z = p.eval(x, y).0;
        assert!((z - want).abs() < 1e-13 * want.abs(), "{z} {want}");
    }
    assert!(XyPoly::from_even_asph(7.0, &[0.0; 8])
        .unwrap()
        .coef()
        .is_empty());
}

/// アナモルフィック非球面の係数からの項は、定義の式の値と合い、逆に係数へ戻る（p が ±1・1 を超えるときも）。ほかの項があれば戻らない
#[test]
fn anamorphic_coefficients_become_terms() {
    let rp = [[2e-6, 0.3], [-4e-9, -1.0], [3e-12, 1.0], [5e-15, 1.8]];
    let p = XyPoly::from_anamorphic(7.0, &rp).unwrap();
    for (x, y) in [(1.0, 2.0), (-3.0, 0.5), (4.0, -5.0)] {
        let want: f64 = (rp.iter().zip(2..))
            .map(|([r, p], n)| r * ((1.0 - p) * x * x + (1.0 + p) * y * y).powi(n))
            .sum();
        let z = p.eval(x, y).0;
        assert!((z - want).abs() < 1e-14 * (1.0 + want.abs()), "{z} {want}");
    }
    let back = p.to_anamorphic().unwrap();
    for (a, b) in back.iter().flatten().zip(rp.iter().flatten()) {
        assert!((a - b).abs() <= 1e-10 * b.abs(), "{back:?}");
    }
    let mut a = p.coef().to_vec();
    a[term_index(1, 1)] = 1e-6;
    assert!(XyPoly::new(7.0, a).unwrap().to_anamorphic().is_none());
    let mut a = p.coef().to_vec();
    a[term_index(2, 2)] *= 1.001;
    assert!(XyPoly::new(7.0, a).unwrap().to_anamorphic().is_none());
}
