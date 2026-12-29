//! `lensbench_core::elements` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::surface::Surface;
use lensbench_core::system::System;

use lensbench_core::elements::*;
use std::sync::Arc;

fn sys(txt: &str) -> System {
    let raw = lensbench_formats::zmx::parse_text(txt).unwrap();
    lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

const HEAD: &str =
    "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
                    XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
                    SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";

/// 単玉（モデルガラス nd 1.5168）、空気 5、貼り合わせ（1.5168 / 1.7）、像面
fn two_lenses() -> System {
    let t = format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n\
         SURF 2\n  TYPE STANDARD\n  CURV -0.005\n  DISZ 5\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.015\n  DISZ 3\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n\
         SURF 4\n  TYPE STANDARD\n  CURV -0.03\n  DISZ 2\n  GLAS ___BLANK 1 0 1.7 0 0 0 0 0 0\n\
         SURF 5\n  TYPE STANDARD\n  CURV -0.004\n  DISZ 80\n\
         SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    sys(&t)
}

#[test]
fn a_cemented_doublet_is_one_lens() {
    let s = two_lenses();
    let e = split(&s).unwrap();
    let kinds: Vec<Kind> = e.iter().map(|x| x.kind).collect();
    assert_eq!(kinds, vec![Kind::Lens, Kind::Air, Kind::Lens, Kind::Air]);
    assert_eq!(e[2].surfaces.len(), 3);
    assert_eq!((e[1].t, e[3].t), (5.0, 80.0));
    // 組み直すと元と同じ面の列
    let a = assemble(&s, &e).unwrap();
    for (x, y) in a.surfaces.iter().zip(&s.surfaces) {
        assert_eq!((x.c, x.t, &x.mat), (y.c, y.t, &y.mat));
    }
    assert_eq!(a.paraxial().efl, s.paraxial().efl);
}

/// Binary 2 の面のある玉は反転でき、焦点距離が変わらない（位相の係数はそのまま）。Zernike・理想レンズの面のある玉は
/// 反転しない
#[test]
fn binary2_lens_reverses_and_zernike_does_not() {
    let s = two_lenses();
    let e = split(&s).unwrap();
    let mut b = e[0].clone();
    b.surfaces[1].set_type(lensbench_core::surface::SurfType::Binary2);
    *b.surfaces[1].bin2_mut().unwrap() =
        Some(std::sync::Arc::new(lensbench_core::surface::Binary2 {
            order: 1.0,
            norm: 10.0,
            coef: vec![-20.0],
        }));
    // 系の焦点距離（近軸の追跡は位相の面の屈折力も入る）
    let efl = |x: &Element| {
        let mut x = x.clone();
        x.surfaces[0].stop = true;
        assemble(&s, &[x, e[3].clone()]).unwrap().paraxial().efl
    };
    let r = reverse(&b).unwrap();
    assert!((efl(&b) - efl(&e[0])).abs() > 1e-3 * efl(&e[0]).abs());
    assert!((efl(&r) - efl(&b)).abs() < 1e-9 * efl(&b).abs());
    assert_eq!(r.surfaces[0].bin2(), b.surfaces[1].bin2());
    // 玉だけの焦点距離（カタログの一覧・入れ替えの探索が使う）にも位相の屈折力が入る
    for x in [&b, &r] {
        assert!(
            (x.efl(0) - efl(&b)).abs() < 1e-9 * efl(&b).abs(),
            "{}",
            x.efl(0)
        );
    }
    // 理想レンズの面のある玉は反転しない（前後の媒質で屈折力が変わる）
    let mut q = e[0].clone();
    q.surfaces[0].form = lensbench_core::surface::Form::Paraxial {
        focal: 80.0,
        opd_mode: 0,
    };
    assert!(reverse(&q).is_err());
    // GRIN の媒質のある玉も反転しない（光の向きで屈折率分布の向きが変わる）
    let mut g = e[0].clone();
    g.surfaces[0].set_type(lensbench_core::surface::SurfType::Gradium);
    assert!(reverse(&g).is_err());
}

/// 形の違う面の例（Zernike Standard・Fringe・Grid Sag・Tilted・Irregular・Cylinder Fresnel）。どれも x について
/// 対称でない
fn freeform_surfaces() -> Vec<Surface> {
    use lensbench_core::freeform::{GridSag, ZernSag};
    use lensbench_core::surface::SurfType as T;
    use std::sync::Arc;
    let zern = |fringe: bool| {
        let coef: Vec<f64> = (1..=28)
            .map(|j| 1e-3 * ((j * 7 % 11) as f64 - 5.0))
            .collect();
        let mut z = ZernSag::new(fringe, 8.0, coef, true);
        z.dx = 0.7;
        z.dy = -0.4;
        z.rebuild();
        Arc::new(z)
    };
    let mut v = Vec::new();
    for (t, fringe) in [(T::ZernikeStd, false), (T::ZernikeFringe, true)] {
        let mut s = Surface {
            c: 0.02,
            k: -0.5,
            semi: 6.0,
            ..Default::default()
        };
        s.set_type(t);
        s.set_asph(vec![0.0, 1e-5, -2e-7]);
        *s.zern_mut().unwrap() = Some(zern(fringe));
        v.push(s);
    }
    // 格子: 双三次（微分も使う）、z = 0.01 x + 0.002 x y + 0.001 x² y の値と微分。値のない点は無し
    let (nx, ny, d) = (9usize, 7usize, 1.5);
    let mut g = GridSag {
        nx,
        ny,
        dx: d,
        dy: d,
        xdec: 0.4,
        ydec: -0.3,
        z: Vec::new(),
        nodata: vec![false; nx * ny],
        linear: false,
        cells: Default::default(),
    };
    for iy in 0..ny {
        for ix in 0..nx {
            let x = (ix as f64 - (nx - 1) as f64 / 2.0) * d;
            let y = (iy as f64 - (ny - 1) as f64 / 2.0) * d;
            g.z.push([
                0.01 * x + 0.002 * x * y + 0.001 * x * x * y,
                0.01 + 0.002 * y + 0.002 * x * y,
                0.002 * x + 0.001 * x * x,
                0.002 + 0.002 * x,
            ]);
        }
    }
    let mut s = Surface {
        c: -0.01,
        semi: 5.0,
        ..Default::default()
    };
    s.set_type(T::GridSag);
    s.set_asph(vec![0.0, 2e-5]);
    *s.grid_mut().unwrap() = Some(Arc::new(g));
    *s.grid_file_mut().unwrap() = "a.dat".into();
    *s.zern_mut().unwrap() = Some(zern(false));
    v.push(s);
    let mut s = Surface::default();
    s.set_type(T::TiltSurf);
    s.set_asph(vec![0.03, -0.02]);
    v.push(s);
    let mut s = Surface {
        c: 0.015,
        k: 0.3,
        semi: 7.0,
        ..Default::default()
    };
    s.set_type(T::Irregular);
    s.set_asph(vec![0.3, -0.2, 1.5, -2.5, 0.02, -0.03, 0.015, 25.0]);
    v.push(s);
    let mut s = Surface {
        c: 0.01,
        semi: 6.0,
        ..Default::default()
    };
    s.set_type(T::CylFresnel);
    s.set_asph(vec![1e-4, 1e-6]);
    *s.cylf_mut().unwrap() = Some(Arc::new(lensbench_core::surface::CylFresnel {
        c: 0.03,
        k: -1.0,
        coef: vec![1e-5],
    }));
    v.push(s);
    v
}

#[test]
fn freeform_surfaces_turn_around_the_y_axis() {
    use lensbench_core::freeform::sag_xy;
    for s in freeform_surfaces() {
        assert!(reversible(&s), "{:?}", s.typ());
        let mut r = s.clone();
        r.flip_z().unwrap();
        r.mirror_x().unwrap();
        let mut f = s.clone();
        f.flip_z().unwrap();
        for &(x, y) in &[(1.3, 0.7), (-2.1, 1.9), (0.4, -3.2), (-3.3, -1.1)] {
            let (z, zx, zy) = sag_xy(&s, -x, y);
            let (zr, zrx, zry) = sag_xy(&r, x, y);
            let tol = 1e-12 * (1.0 + z.abs());
            // 回した形 z'(x, y) = −z(−x, y)
            assert!((zr + z).abs() < tol, "{:?} {zr} {z}", s.typ());
            assert!((zrx - zx).abs() < 1e-9, "{:?} {zrx} {zx}", s.typ());
            assert!((zry + zy).abs() < 1e-9, "{:?} {zry} {zy}", s.typ());
            // z について裏返した形 z'(x, y) = −z(x, y)
            let (z, zx, zy) = sag_xy(&s, x, y);
            let (zf, zfx, zfy) = sag_xy(&f, x, y);
            assert!((zf + z).abs() < tol && (zfx + zx).abs() < 1e-9 && (zfy + zy).abs() < 1e-9);
        }
        if let Some(c) = s.cylf() {
            let rc = r.cylf().unwrap();
            assert_eq!((rc.c, rc.coef[0]), (-c.c, -c.coef[0]));
        }
        // 2 回で元に戻る
        r.flip_z().unwrap();
        r.mirror_x().unwrap();
        assert_eq!(r, s);
    }
}

#[test]
fn a_freeform_lens_is_reversed_and_folded_back() {
    let s = two_lenses();
    let e = split(&s).unwrap();
    for f in freeform_surfaces() {
        let mut l = e[0].clone();
        let (t, mat) = (l.surfaces[0].t, l.surfaces[0].mat.clone());
        l.surfaces[0] = Surface {
            t,
            mat,
            ..f.clone()
        };
        let r = reverse(&l).unwrap();
        // 格子は映したので .DAT の名前は消す
        assert_eq!(r.surfaces[1].grid_file(), "");
        assert_eq!(r.surfaces[1].typ(), f.typ());
        let rr = reverse(&r).unwrap();
        assert_eq!(rr.surfaces[0].zern(), l.surfaces[0].zern());
        assert_eq!(rr.surfaces[0].grid(), l.surfaces[0].grid());
        assert_eq!(rr.surfaces[0].asph(), l.surfaces[0].asph());
        // 復路: z について裏返すだけ。鏡の後の裏返しをもう一度掛けると往路と同じ形
        let mut b = reverse_folded(&l).unwrap();
        b.surfaces[1].flip_z().unwrap();
        assert_eq!(b.surfaces[1].zern(), l.surfaces[0].zern());
        assert_eq!(b.surfaces[1].grid(), l.surfaces[0].grid());
        assert_eq!(b.surfaces[1].asph(), l.surfaces[0].asph());
        assert_eq!(b.surfaces[1].grid_file(), l.surfaces[0].grid_file());
    }
}

fn lens(surfaces: Vec<Surface>) -> Element {
    Element {
        kind: Kind::Lens,
        from: 0,
        surfaces,
        n: Vec::new(),
        um: Vec::new(),
        t: 0.0,
        reversed: false,
    }
}

fn grin_surface(
    t: lensbench_core::surface::SurfType,
    c: f64,
    th: f64,
    g: lensbench_core::grin::Grin,
) -> Surface {
    let mut s = Surface {
        c,
        t: th,
        ..Default::default()
    };
    s.set_type(t);
    *s.grin_mut().unwrap() = Some(Arc::new(g));
    s
}

/// GRIN の玉の反転: 媒質は後ろの面に移り、反転した玉の屈折率は元の玉を y 軸のまわりに 180° 回した点（復路は
/// z だけ映した点）のもの。2 回反転すると元に戻る
#[test]
fn a_grin_lens_is_reversed_with_its_medium() {
    use crate::unit::grin::gradium;
    use lensbench_core::surface::SurfType as T;
    let th = 4.0;
    let e = lens(vec![
        grin_surface(T::Gradium, 0.02, th, gradium([0.1, -0.05, 0.01, 0.02])),
        Surface {
            c: -0.01,
            ..Default::default()
        },
    ]);
    let g = e.surfaces[0].grin().unwrap();
    let r = reverse(&e).unwrap();
    assert_eq!(r.surfaces[0].typ(), T::Gradium);
    assert_eq!((r.surfaces[0].c, r.surfaces[0].t), (0.01, th));
    assert_eq!((r.surfaces[1].typ(), r.surfaces[1].c), (T::Standard, -0.02));
    assert!(r.surfaces[1].grin().is_none());
    let b = reverse_folded(&e).unwrap();
    let rr = reverse(&r).unwrap();
    let (gr, gb, grr) = (
        r.surfaces[0].grin().unwrap(),
        b.surfaces[0].grin().unwrap(),
        rr.surfaces[0].grin().unwrap(),
    );
    assert_eq!((rr.surfaces[0].c, rr.surfaces[1].c), (0.02, -0.01));
    for p in [[0.4, -0.3, 1.2], [-0.2, 0.5, 2.5], [0.1, 0.1, 3.6]] {
        for lam in [0.48, 0.55, 0.65] {
            let (n, d) = g.eval(lam, p).unwrap();
            let (nr, dr) = gr.eval(lam, [-p[0], p[1], th - p[2]]).unwrap();
            assert!((n - nr).abs() < 1e-12, "{p:?} {n} {nr}");
            assert!((d[0] + dr[0]).abs() < 1e-10 && (d[1] - dr[1]).abs() < 1e-10);
            assert!((d[2] + dr[2]).abs() < 1e-10, "{d:?} {dr:?}");
            let (nb, db) = gb.eval(lam, [p[0], p[1], th - p[2]]).unwrap();
            assert!((n - nb).abs() < 1e-12 && (d[0] - db[0]).abs() < 1e-10);
            let (n2, d2) = grr.eval(lam, p).unwrap();
            assert!((n - n2).abs() < 1e-12 && (d[2] - d2[2]).abs() < 1e-10);
        }
    }
    // 最後の面の後ろ（玉の外）の分布は移す先がない
    let mut bad = e.clone();
    bad.surfaces[1] = grin_surface(T::Gradium, -0.01, 0.0, gradium([0.0; 4]));
    assert!(reverse(&bad).is_err());
}

/// Gradient 9 の面の形の傾きは面に残る: 傾けた平面は Tilted と行き来し、傾けた曲面の後ろが一様な媒質になる
/// 反転は書けない
#[test]
fn a_gradient9_lens_keeps_the_surface_tilts() {
    use crate::unit::grin::g9;
    use lensbench_core::grin::GrinKind;
    use lensbench_core::surface::SurfType as T;
    let tilted = |c: f64, tan: [f64; 2]| {
        let mut g = g9();
        if let GrinKind::Grad9 { tan: t, .. } = &mut g.kind {
            *t = tan;
        }
        grin_surface(T::Gradient9, c, 5.0, g)
    };
    let mut s1 = Surface {
        c: 0.3,
        ..Default::default()
    };
    s1.set_type(T::TiltSurf);
    s1.set_asph(vec![0.03, 0.01]);
    let e = lens(vec![tilted(0.0, [0.01, -0.02]), s1]);
    let tan = |s: &Surface| match s.grin().map(|g| &g.kind) {
        Some(GrinKind::Grad9 { tan, .. }) => *tan,
        _ => panic!("{:?}", s.typ()),
    };
    let r = reverse(&e).unwrap();
    assert_eq!(r.surfaces[0].typ(), T::Gradient9);
    assert_eq!(tan(&r.surfaces[0]), [0.03, -0.01]);
    assert_eq!((r.surfaces[0].c, r.surfaces[0].t), (0.0, 5.0));
    assert_eq!(r.surfaces[1].typ(), T::TiltSurf);
    assert_eq!(r.surfaces[1].asph(), &[0.01, 0.02]);
    let rr = reverse(&r).unwrap();
    assert_eq!(rr.surfaces[0].typ(), T::Gradient9);
    assert_eq!(tan(&rr.surfaces[0]), [0.01, -0.02]);
    assert_eq!(rr.surfaces[1].typ(), T::TiltSurf);
    assert_eq!(rr.surfaces[1].asph(), &[0.03, 0.01]);
    assert_eq!(rr.surfaces[0].grin(), e.surfaces[0].grin());
    let e = lens(vec![tilted(0.02, [0.01, -0.02]), Surface::default()]);
    assert!(reverse(&e).is_err());
    let e = lens(vec![tilted(0.02, [0.0; 2]), Surface::default()]);
    assert_eq!(reverse(&e).unwrap().surfaces[1].typ(), T::Standard);
}

#[test]
fn a_reversed_lens_keeps_its_focal_length() {
    let s = two_lenses();
    let e = split(&s).unwrap();
    for i in [0, 2] {
        let r = reverse(&e[i]).unwrap();
        assert!((r.efl(0) - e[i].efl(0)).abs() < 1e-9 * e[i].efl(0).abs());
        assert_eq!(r.length(), e[i].length());
        let rr = reverse(&r).unwrap();
        for (x, y) in rr.surfaces.iter().zip(&e[i].surfaces) {
            assert_eq!((x.c, x.t, &x.mat), (y.c, y.t, &y.mat));
        }
        assert_eq!(rr.n, e[i].n);
    }
    // 単玉の焦点距離（厚肉の式）
    let (n, c1, c2, d): (f64, f64, f64, f64) = (1.5168, 0.02, -0.005, 4.0);
    let p = (n - 1.0) * (c1 - c2) + (n - 1.0).powi(2) * d * c1 * c2 / n;
    assert!((e[0].efl(0) - 1.0 / p).abs() < 1e-9);
    // 玉を入れ替えて反転した系は組める（絞りは最初の玉の前面のまま付いていく）
    let mut v = vec![
        reverse(&e[2]).unwrap(),
        e[1].clone(),
        e[0].clone(),
        e[3].clone(),
    ];
    v[0].surfaces[0].stop = false;
    v[2].surfaces[0].stop = true;
    let a = assemble(&s, &v).unwrap();
    assert_eq!(a.surfaces.len(), s.surfaces.len());
    assert!(a.paraxial().efl.is_finite());
}

/// 頂点の曲率が c だけで決まらない面（偶数次非球面の r² の項、バイコーニック + XY 多項式の y² の項）の玉の焦点距離は、
/// その玉だけの系の近軸の焦点距離と同じ
#[test]
fn a_lens_with_square_terms_has_the_focal_length_of_its_system() {
    use lensbench_core::biconic::{XSection, XyPoly};
    use lensbench_core::surface::SurfType;
    let t = format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE EVENASPH\n  CURV 0.02\n  PARM 1 0.004\n  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n\
         SURF 2\n  TYPE STANDARD\n  CURV -0.005\n  DISZ 80\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    let mut s = sys(&t);
    let plain = 1.0 / (0.5168 * 0.025 - 0.5168f64.powi(2) / 1.5168 * 4.0 * 0.02 * 0.005);
    let mut seen = Vec::new();
    for turn in 0..2 {
        if turn == 1 {
            let mut e = split(&s).unwrap();
            let d = &mut e[0].surfaces[1];
            d.set_type(SurfType::BiconicXy);
            *d.x_section_mut().unwrap() = Some(XSection { c: 0.01, k: 0.0 });
            let xy = XyPoly::from_terms(10.0, &[(0, 2, -0.2), (2, 0, 0.5)]).unwrap();
            *d.xy_mut().unwrap() = Some(Arc::new(xy));
            s = assemble(&s, &e).unwrap();
        }
        let (want, got) = (s.paraxial().efl, split(&s).unwrap()[0].efl(s.primary));
        assert!((got - want).abs() < 1e-9, "{turn}: {got} {want}");
        assert!((got - plain).abs() > 1.0, "{turn}: {got} {plain}");
        seen.push(got);
    }
    assert!((seen[0] - seen[1]).abs() > 1.0, "{seen:?}");
}
