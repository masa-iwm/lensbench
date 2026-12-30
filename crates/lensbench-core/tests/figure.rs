//! 面の誤差（`figure.rs`）: どの種類の面にも足せる矢高。同じ形を面の種類で書いた系との一致、大きさ（PV・RMS）、回転・裏返し、
//! 近軸の量に入らないこと。まとめ追跡との一致は batch、微分は shape_params で見る。

use crate::common::root;
use lensbench_core::figure::{Data, ErrorGrid, FigureError, Measure, Size, SizeUnit};
use lensbench_core::freeform::{GridSag, ZernSag};
use lensbench_core::surface::{SurfType, Surface};
use lensbench_core::system::Trace;
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};
use std::sync::Arc;

pub(crate) fn a0() -> System {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root().join("tests/refs/A0/system.zmx"), &opt).unwrap()
}

pub(crate) fn with(s: &System, f: impl FnOnce(&mut Surface)) -> System {
    let mut rx = s.clone().into_prescription();
    f(&mut rx.surfaces[1]);
    rx.build_raw().unwrap()
}

pub(crate) fn terms(fringe: bool, norm: f64, coef: &[(usize, f64)]) -> Arc<ZernSag> {
    let mut a = vec![0.0; coef.iter().map(|c| c.0).max().unwrap_or(0)];
    coef.iter().for_each(|(i, v)| a[i - 1] = *v);
    Arc::new(ZernSag::new(fringe, norm, a, true))
}

pub(crate) fn data(zern: Option<Arc<ZernSag>>, grid: Option<Arc<GridSag>>) -> Data {
    Data {
        zern,
        grid: grid.map(|data| ErrorGrid {
            data,
            file: String::new(),
        }),
        added: None,
        size: None,
        scale: 1.0,
        angle: 0.0,
        on: true,
    }
}

pub(crate) fn error(d: Data) -> Option<Arc<FigureError>> {
    Some(Arc::new(FigureError::new(d).unwrap()))
}

pub(crate) fn wavy() -> Arc<GridSag> {
    let n = 41;
    let z = |k: usize| {
        let (x, y) = ((k % n) as f64 - 20.0, (k / n) as f64 - 20.0);
        [
            2e-4 * (0.2 * x).sin() * (0.1 * y).cos() + 1e-5 * y,
            0.0,
            0.0,
            0.0,
        ]
    };
    let mut g = GridSag {
        nx: n,
        ny: n,
        dx: 0.4,
        dy: 0.4,
        xdec: 0.0,
        ydec: 0.0,
        z: (0..n * n).map(z).collect(),
        nodata: vec![false; n * n],
        linear: false,
        cells: Default::default(),
    };
    g.fill_derivs();
    Arc::new(g)
}

pub(crate) fn trace(s: &System) -> Trace {
    let v = [-0.9, -0.4, 0.0, 0.3, 0.7];
    let px: Vec<f64> = v.iter().flat_map(|_| v).collect();
    let py: Vec<f64> = v.iter().flat_map(|y| [*y; 5]).collect();
    s.try_trace(
        FieldSel::Index(s.fields.len() - 1),
        &px,
        &py,
        None,
        None,
        true,
    )
    .unwrap()
}

pub(crate) fn same_rays(a: &System, b: &System, tol: f64) {
    let (a, b) = (trace(a), trace(b));
    let mut n = 0;
    for (x, y) in a.rays.iter().zip(&b.rays) {
        assert_eq!(x.status, y.status);
        if x.status.surf().is_some() {
            continue;
        }
        n += 1;
        for k in 0..3 {
            assert!((x.xyz[k] - y.xyz[k]).abs() < tol, "{:?} {:?}", x.xyz, y.xyz);
            assert!((x.lmn[k] - y.lmn[k]).abs() < tol);
        }
        assert!((x.opl - y.opl).abs() < tol, "{} {}", x.opl, y.opl);
    }
    assert!(n > 10, "{n}");
}

/// 標準面 + 誤差は、同じ項・格子を持つ Zernike Sag・Grid Sag の面と同じ光線になる。誤差の倍率・角度 0 も同じ
#[test]
fn a_figured_surface_is_the_same_as_the_freeform_one() {
    // 近軸の量は違うので、瞳・像面が動かないように固定した系で比べる
    let fixed = fixed();
    for fringe in [true, false] {
        // Z4 を入れると Zernike Sag の近軸の瞳が動くので、Z5 から
        let z = terms(
            fringe,
            7.0,
            &[(5, 3e-4), (7, -2e-4), (10, 1e-4), (14, 2e-4)],
        );
        let want = with(&fixed, |d| {
            d.set_type(if fringe {
                SurfType::ZernikeFringe
            } else {
                SurfType::ZernikeStd
            });
            *d.zern_mut().unwrap() = Some(z.clone());
        });
        let got = with(&fixed, |d| d.figure_error = error(data(Some(z), None)));
        same_rays(&want, &got, 1e-11);
        assert!((trace(&want).rays[3].opl - trace(&fixed).rays[3].opl).abs() > 1e-6);
    }
    // そのまま足す項は、ほかの項の倍率・角度によらない
    let (a, b) = ([(5, 3e-4), (8, 1e-4)], [(6, -2e-4), (11, 3e-4)]);
    let want = with(&fixed, |d| {
        d.set_type(SurfType::ZernikeStd);
        *d.zern_mut().unwrap() = Some(terms(false, 7.0, &[a, b].concat()));
    });
    let half: Vec<_> = a.iter().map(|(i, v)| (*i, 0.5 * v)).collect();
    // z5（sin 2θ）・z8（cos θ）を 180° 回したものは、z5 が同じで z8 の符号が逆
    let half = [half[0], (8, -half[1].1)];
    let mut e = data(Some(terms(false, 7.0, &half)), None);
    (e.scale, e.angle) = (2.0, 180.0);
    e.added = Some(terms(false, 7.0, &b));
    let got = with(&fixed, |d| d.figure_error = error(e));
    same_rays(&want, &got, 1e-11);
    let want = with(&fixed, |d| {
        d.set_type(SurfType::GridSag);
        *d.grid_mut().unwrap() = Some(wavy());
    });
    let got = with(&fixed, |d| d.figure_error = error(data(None, Some(wavy()))));
    same_rays(&want, &got, 1e-11);
}

/// 別の円の項に書き直しても（[`FigureError::with_added`]）同じ形。ほかの中身はそのまま
#[test]
fn added_terms_are_rewritten_on_another_circle() {
    let mut old = ZernSag::new(true, 6.0, vec![1e-4, 2e-4, 0.0, 3e-4, 0.0, 1e-4], true);
    old.coef.resize(37, 0.0);
    old.coef[36] = 5e-5;
    old.rebuild();
    (old.dx, old.dy) = (0.5, -0.3);
    let mut d = data(Some(terms(true, 5.0, &[(7, 1e-3)])), None);
    d.scale = 0.3;
    d.added = Some(Arc::new(old));
    let e = FigureError::new(d).unwrap();
    let f = FigureError::with_added(Some(&e), [-0.4, 0.8], 7.5).unwrap();
    let z = f.added().unwrap();
    assert_eq!((z.fringe, z.norm, z.dx, z.dy), (false, 7.5, -0.4, 0.8));
    for (x, y) in [(0.0, 0.0), (3.0, -2.0), (-4.0, 4.0), (6.0, 1.0)] {
        let (a, b) = (e.eval(x, y), f.eval(x, y));
        for (a, b) in [(a.0, b.0), (a.1, b.1), (a.2, b.2)] {
            assert!((a - b).abs() < 1e-13, "{a} {b}");
        }
    }
    // 円が同じならそのまま。誤差が無ければ 0 の項だけ
    let again = FigureError::with_added(Some(&f), [-0.4, 0.8], 7.5).unwrap();
    assert_eq!(again, f);
    let zero = FigureError::with_added(None, [0.0; 2], 3.0).unwrap();
    assert_eq!(zero.eval(1.0, 2.0), (0.0, 0.0, 0.0));
}

/// 瞳・像面が動かないように、ソルブと自動の半直径を外した系
fn fixed() -> System {
    let mut s = a0();
    s.edit_raw(|p| {
        p.solves.clear();
        p.surfaces.iter_mut().for_each(|d| d.semi_auto = false);
        Ok(())
    })
    .unwrap();
    s
}

/// 回折の面（回折格子・Binary 1）の位相は誤差があっても残る: 誤差で足した 2 次の矢高が、非球面係数で足したものと同じ光線になる
#[test]
fn diffractive_surfaces_keep_their_phase() {
    use lensbench_core::biconic::XyPoly;
    use lensbench_core::diffract::Binary1;
    let (norm, a, lines) = (8.0, 2e-3, 30.0);
    let line = 2.0 * std::f64::consts::PI * lines * norm;
    let bin1 = |more: &[(u32, u32, f64)], asph: Vec<f64>, e: Option<Arc<FigureError>>| {
        let t = [&[(0, 1, line)], more].concat();
        with(&fixed(), |d| {
            d.set_type(SurfType::Binary1);
            let poly = XyPoly::from_terms(norm, &t).unwrap();
            *d.bin1_mut().unwrap() = Some(Arc::new(Binary1 { order: 1.0, poly }));
            d.set_asph(asph);
            d.figure_error = e;
        })
    };
    // Fringe の Z1 + Z4 = 2ρ²
    let bowl = || error(data(Some(terms(true, 7.0, &[(1, a), (4, a)])), None));
    let r2 = vec![2.0 * a / 49.0];
    let more = [(2, 1, -20.0)];
    // 2 次の非球面係数は近軸に効くので、絞りを面 1 に置いて、入射瞳の動かない系で比べる
    let same = |want: &System, got: &System| {
        let p = (want.paraxial(), got.paraxial());
        assert!((p.0.efl - p.1.efl).abs() > 1e-6);
        let at = |s: &System| {
            let mut s = s.clone();
            s.set_stop(1).unwrap();
            s
        };
        same_rays(&at(want), &at(got), 1e-10);
    };
    same(&bin1(&more, r2.clone(), None), &bin1(&more, vec![], bowl()));
    let grating = with(&fixed(), |d| {
        d.set_type(SurfType::Grating);
        d.grating_mut().unwrap().lines_per_mm = lines;
        d.figure_error = bowl();
    });
    same(&bin1(&[], r2, None), &grating);
}

/// 途中の面での評価: 像面の位置（近軸の焦点）は設計の形で決まり、光には誤差が入る
#[test]
fn light_at_a_surface_carries_the_error() {
    use lensbench_core::system::{ImageAt, ImageOffset};
    let s = fixed();
    let z = terms(true, 7.0, &[(5, 3e-4), (7, -2e-4)]);
    let e = with(&s, |d| d.figure_error = error(data(Some(z.clone()), None)));
    let zern = with(&s, |d| {
        d.set_type(SurfType::ZernikeFringe);
        *d.zern_mut().unwrap() = Some(z.clone());
    });
    for surface in [1, 2] {
        for offset in [ImageOffset::Focus, ImageOffset::Mm(5.0)] {
            let at = ImageAt {
                surface: surface.into(),
                offset,
                afocal: None,
            };
            let [s, e, zern] = [&s, &e, &zern].map(|s| s.image_at(&at).unwrap().0);
            assert_eq!(s.surfaces[surface].t, e.surfaces[surface].t);
            assert!((trace(&s).rays[3].xyz[1] - trace(&e).rays[3].xyz[1]).abs() > 1e-7);
            same_rays(&zern, &e, 1e-11);
        }
    }
}

/// 近軸の量（焦点距離・瞳・ソルブ）は設計のまま、実光線は動く。`on` が false なら何も変わらない
#[test]
fn paraxial_values_ignore_the_error() {
    let s = a0();
    // デフォーカスの項は、面の曲率に入れれば焦点距離が変わる大きさ
    let e = data(Some(terms(true, 7.0, &[(4, 2e-3), (5, 1e-3)])), None);
    let on = with(&s, |d| d.figure_error = error(e.clone()));
    let bits = |s: &System| {
        let p = s.paraxial();
        let t: Vec<f64> = s.surfaces.iter().map(|d| d.t).collect();
        (p.efl.to_bits(), s.exit_pupil().to_bits(), t)
    };
    assert_eq!(bits(&s), bits(&on));
    // ザイデル和・色収差も設計の形で（誤差があっても断らない）
    let sums = |s: &System| {
        use lensbench_core::seidel::{chromatic, seidel};
        (
            format!("{:?}", seidel(s, 0).unwrap()),
            format!("{:?}", chromatic(s, 0, 0, 1).unwrap()),
        )
    };
    assert_eq!(sums(&s), sums(&on));
    let moved = |a: &System, b: &System| {
        (trace(a).rays.iter().zip(&trace(b).rays))
            .map(|(a, b)| (a.xyz[1] - b.xyz[1]).abs())
            .fold(0.0, f64::max)
    };
    assert!(moved(&s, &on) > 1e-3);
    let off = with(&s, |d| d.figure_error = error(Data { on: false, ..e }));
    assert_eq!(moved(&s, &off), 0.0);
}

/// 大きさ: PV・RMS と単位。式で分かる項と、格子の点
#[test]
fn sizes_are_measured_on_the_surface() {
    let of = |z: Arc<ZernSag>, m| {
        FigureError::new(data(Some(z), None))
            .unwrap()
            .measure(m, None)
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9 * b, "{a} {b}");
    // Fringe: 非点 ρ² cos 2θ は ±A、コマ (3ρ³ − 2ρ) cos θ は ±A、球面 6ρ⁴ − 6ρ² + 1 は 1 〜 −1/2
    for (term, pv, rms) in [
        (4, 2.0, 1.0 / 3f64.sqrt()),
        (5, 2.0, 1.0 / 6f64.sqrt()),
        (7, 2.0, 1.0 / 8f64.sqrt()),
        (9, 1.5, 1.0 / 5f64.sqrt()),
    ] {
        let z = terms(true, 6.0, &[(term, 3e-4), (1, 0.1)]);
        near(of(z.clone(), Measure::Pv), 3e-4 * pv);
        near(of(z, Measure::Rms), 3e-4 * rms);
    }
    // Standard は RMS で規格化してある（Z1 は平均なので数えない）
    let z = terms(false, 6.0, &[(1, 1.0), (6, 3e-4), (11, 4e-4)]);
    near(of(z, Measure::Rms), 5e-4);
    // 大きさを決めた誤差は、測り直すとその大きさ。係数の大きさによらない
    let sized = |a: f64, measure, value, unit, radius| {
        let mut d = data(Some(terms(true, 6.0, &[(5, a), (8, 0.4 * a)])), None);
        d.size = Some(Size {
            measure,
            value,
            unit,
            wavelength: Some(0.6328),
            radius,
        });
        FigureError::new(d).unwrap()
    };
    for (unit, mm) in [
        (SizeUnit::Um, 1e-3),
        (SizeUnit::Wave, 0.6328e-3),
        (SizeUnit::Fringe, 0.3164e-3),
    ] {
        for (m, radius) in [(Measure::Pv, None), (Measure::Rms, Some(4.0))] {
            let (a, b) = (
                sized(1.0, m, 0.5, unit, radius),
                sized(1e-5, m, 0.5, unit, radius),
            );
            let r = radius.unwrap_or(6.0);
            let (mut lo, mut hi, mut s, mut s2, mut n) = (0f64, 0f64, 0.0, 0.0, 0.0);
            // 面積の等しい輪と、等間隔の角度
            for i in 0..400 {
                let rho = r * ((i as f64 + 0.5) / 400.0).sqrt();
                for k in 0..360 {
                    let (sn, cs) = (k as f64).to_radians().sin_cos();
                    let z = a.eval(rho * cs, rho * sn).0;
                    assert!((z - b.eval(rho * cs, rho * sn).0).abs() < 1e-15);
                    (lo, hi) = (lo.min(z), hi.max(z));
                    (s, s2, n) = (s + z, s2 + z * z, n + 1.0);
                }
            }
            let got = match m {
                Measure::Pv => hi - lo,
                Measure::Rms => (s2 / n - (s / n).powi(2)).sqrt(),
            };
            assert!(
                (got / (0.5 * mm) - 1.0).abs() < 3e-3,
                "{m:?} {unit:?} {got}"
            );
        }
    }
    // 格子は円の中の点で測る
    let g = wavy();
    let e = FigureError::new(data(None, Some(g.clone()))).unwrap();
    let inside = |k: usize| {
        let (x, y) = ((k % 41) as f64 - 20.0, (k / 41) as f64 - 20.0);
        0.4 * x.hypot(y) <= 5.0
    };
    let v: Vec<f64> = (0..41 * 41)
        .filter(|&k| inside(k))
        .map(|k| g.z[k][0])
        .collect();
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    let rms = (v.iter().map(|z| (z - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
    near(e.measure(Measure::Rms, Some(5.0)), rms);
    let pv = v.iter().fold(f64::MIN, |a, b| a.max(*b)) - v.iter().fold(f64::MAX, |a, b| a.min(*b));
    near(e.measure(Measure::Pv, Some(5.0)), pv);
}

/// 角度は x から y へ。z・x について裏返した面は、裏返した矢高になる
#[test]
fn errors_turn_and_flip_with_the_surface() {
    let mut e = data(
        Some(terms(
            true,
            6.0,
            &[(2, 1e-3), (6, 2e-3), (7, 1e-3), (11, 3e-3)],
        )),
        Some(wavy()),
    );
    let added = terms(false, 7.0, &[(2, 2e-3), (5, 1e-3), (9, 1e-3)]);
    let plain = FigureError::new(e.clone()).unwrap();
    e.angle = 90.0;
    let turned = FigureError::new(e.clone()).unwrap();
    e.angle = 25.0;
    e.added = Some(added);
    e.scale = 1.7;
    let mut d = Surface {
        c: 0.02,
        ..Default::default()
    };
    d.figure_error = error(e);
    let (mut z, mut x) = (d.clone(), d.clone());
    z.flip_z().unwrap();
    x.mirror_x().unwrap();
    for (a, b) in [(1.0, 0.5), (-2.0, 3.0), (0.3, -4.0)] {
        // 点 (a, b) を 90° 回すと (−b, a)
        assert!((plain.eval(a, b).0 - turned.eval(-b, a).0).abs() < 1e-15);
        let v = d.shape().sag(a, b);
        assert_eq!(z.shape().sag(a, b), (-v.0, -v.1, -v.2));
        let w = x.shape().sag(-a, b);
        for (p, q) in [(v.0, w.0), (v.1, -w.1), (v.2, w.2)] {
            assert!((p - q).abs() < 1e-15, "{v:?} {w:?}");
        }
    }
}

/// 形で光を曲げない面と、決められない大きさは断る
#[test]
fn surfaces_without_a_shape_take_no_error() {
    let e = || error(data(Some(terms(true, 6.0, &[(5, 1e-4)])), None));
    for typ in [SurfType::Paraxial, SurfType::Fresnel, SurfType::CylFresnel] {
        let mut rx = a0().into_prescription();
        rx.surfaces[1].set_type(typ);
        rx.surfaces[1].figure_error = e();
        let why = rx.build_raw().unwrap_err().to_string();
        assert!(why.contains("figure error"), "{why}");
    }
    let bad = |f: &dyn Fn(&mut Data)| {
        let mut d = data(Some(terms(true, 6.0, &[(5, 1e-4)])), None);
        f(&mut d);
        FigureError::new(d).unwrap_err()
    };
    let size = |unit| Size {
        measure: Measure::Pv,
        value: 1.0,
        unit,
        wavelength: None,
        radius: None,
    };
    assert!(bad(&|d| d.zern = None).contains("Zernike terms or a grid"));
    assert!(bad(&|d| d.size = Some(size(SizeUnit::Fringe))).contains("wavelength"));
    assert!(bad(&|d| {
        d.size = Some(size(SizeUnit::Um));
        d.scale = 2.0;
    })
    .contains("not both"));
    assert!(bad(&|d| {
        d.size = Some(size(SizeUnit::Um));
        d.zern = Some(terms(true, 6.0, &[(1, 1.0)]));
    })
    .contains("flat"));
}

/// 自動の半直径: 誤差で対称が崩れた系では、視野の向きの直径だけでなく瞳の全面の光線を見る（誤差の非点を回すと、x の向きに
/// 広がる光線のほうが外を通る）
#[test]
fn ray_heights_see_the_whole_pupil() {
    let s = fixed();
    let e = |angle: f64| {
        let z = terms(true, 7.0, &[(5, 0.05)]);
        let d = Data {
            angle,
            ..data(Some(z), None)
        };
        let mut s = with(&s, |d2| d2.figure_error = error(d));
        s.edit_raw(|p| {
            p.fields.truncate(1);
            (p.fields[0].x, p.fields[0].y) = (0.0, 0.0);
            Ok(())
        })
        .unwrap();
        s.ray_heights()
    };
    // 軸上の視野では、90° 回しても高さの最大は同じ
    let (a, b) = (e(0.0), e(90.0));
    let last = s.image() - 1;
    let (a, b) = (a[last].unwrap(), b[last].unwrap());
    assert!((a - b).abs() < 1e-6, "{a} {b}");
}
