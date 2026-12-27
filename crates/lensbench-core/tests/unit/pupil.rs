//! `lensbench_core::pupil` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::pupil::*;

#[test]
fn grids_keep_their_formulas() {
    // Wavefront Map は中心が i = n/2、Interferogram は i = n/2 − 1（1 点ずれる）
    let w = PupilGrid::WavefrontMap(8).axis().unwrap();
    let f = PupilGrid::Interferogram(8).axis().unwrap();
    assert_eq!(w[4], 0.0);
    assert_eq!(f[3], 0.0);
    assert_eq!(w[1], -1.0);
    assert_eq!(f[0], -1.0);
    let l = PupilGrid::Linear {
        n: 5,
        rim: Rim::Closed,
    }
    .axis()
    .unwrap();
    assert_eq!(l, vec![-1.0, -0.5, 0.0, 0.5, 1.0]);
    let c = PupilGrid::Cells(4).axis().unwrap();
    assert_eq!(c, vec![-0.75, -0.25, 0.25, 0.75]);
    // 区間の重みの和は円の面積 / h²
    let s = PupilGrid::Cells(64).samples();
    let h = 2.0 / 64.0;
    let a: f64 = s.wt.iter().sum::<f64>() * h * h;
    assert!((a - std::f64::consts::PI).abs() < 2e-4, "{a}");
    // Gauss の重みの和は 1
    let g = PupilGrid::Gauss {
        rings: 6,
        arms: None,
    }
    .samples();
    assert_eq!(g.len(), 6 * 26);
    assert!((g.wt.iter().sum::<f64>() - 1.0).abs() < 1e-14);
}

#[test]
fn cell_samples_skip_only_cells_that_need_no_counting() {
    // 円から遠い区間・十分内側の区間を数えずに決めても、全部の区間を cell_frac・cell_frac_mapped で数えるのと同じ
    let brute = |g: PupilGrid| {
        let (n, q) = match g {
            PupilGrid::Cells(n) => (n, None),
            PupilGrid::Sheared { n, q } => (n, Some(q)),
            _ => unreachable!(),
        };
        let h = 2.0 / n as f64;
        let ax = g.axis().unwrap();
        let mut v = Vec::new();
        for (iy, &cy) in ax.iter().enumerate() {
            for (ix, &cx) in ax.iter().enumerate() {
                let (f, x, y) = match q {
                    Some(q) => cell_frac_mapped(q, cx, cy, h),
                    None => cell_frac(cx, cy, h),
                };
                if f > 0.0 {
                    v.push((ix, iy, f.to_bits(), x.to_bits(), y.to_bits()));
                }
            }
        }
        v
    };
    let grids = [
        PupilGrid::Cells(7),
        PupilGrid::Cells(64),
        PupilGrid::Cells(301),
        PupilGrid::Sheared {
            n: 96,
            q: [[1.0, 0.0], [0.0, 1.0]],
        },
        PupilGrid::Sheared {
            n: 128,
            q: [[0.97, 0.12], [-0.05, 1.03]],
        },
        PupilGrid::Sheared {
            n: 257,
            q: [[1.2, -0.4], [0.3, 0.8]],
        },
    ];
    for g in grids {
        let s = g.samples();
        let got: Vec<_> = (0..s.len())
            .map(|k| {
                let (ix, iy) = s.cell[k];
                (
                    ix,
                    iy,
                    s.wt[k].to_bits(),
                    s.px[k].to_bits(),
                    s.py[k].to_bits(),
                )
            })
            .collect();
        assert_eq!(got, brute(g), "{g:?}");
    }
}

#[test]
fn rim_padding_keeps_points_rounded_off_the_circle() {
    // 一辺 11 の格子の (−0.8, 0.6) は −1 + 2·8/10 = 0.6000000000000001 で、丸めで 1 をわずかに超える
    let l = PupilGrid::Linear {
        n: 11,
        rim: Rim::Closed,
    }
    .axis()
    .unwrap();
    let (x, y) = (l[1], l[8]);
    assert!(x * x + y * y > 1.0);
    assert!(!Rim::Closed.inside(x, y) && Rim::Padded.inside(x, y));
    let n = |rim| PupilGrid::Linear { n: 11, rim }.samples().len();
    assert_eq!(n(Rim::Padded), n(Rim::Closed) + 4);
    assert!(Rim::Closed.inside(1.0, 0.0) && Rim::Padded.inside(1.0, 0.0));
}

#[test]
fn grid_sizes_are_checked() {
    assert!(PupilGrid::WavefrontMap(6).check().is_ok());
    assert!(PupilGrid::WavefrontMap(5).check().is_err());
    assert!(PupilGrid::Interferogram(2).check().is_err());
    assert!(PupilGrid::Linear {
        n: 1,
        rim: Rim::Padded
    }
    .check()
    .is_err());
    assert!(PupilGrid::Gauss {
        rings: 0,
        arms: None
    }
    .check()
    .is_err());
}

/// 並列に求める Gauss-Legendre は 1 スレッドで求めるのと同じビットで、中断を頼まれていれば節点を求めずに誤りにする
/// （点の多い MTF では、節点を求め終わるまで中断を頼んでも戻らなかった）
#[test]
fn gauss_legendre_in_parallel_is_the_same_and_stops() {
    use lensbench_core::opd::{gauss_legendre, gauss_legendre_or_cancel};
    use lensbench_core::par::{with_cancel, CancelToken};
    for n in [1, 7, 8, 9, 100, 515] {
        assert_eq!(gauss_legendre_or_cancel(n).unwrap(), gauss_legendre(n));
    }
    let token = CancelToken::new();
    token.cancel();
    assert!(matches!(
        with_cancel(Some(&token), || gauss_legendre_or_cancel(3072)),
        Err(lensbench_core::Error::Cancelled)
    ));
}

/// Gauss-Legendre の n 点の求積は 2n − 1 次までの多項式に厳密（節点は 8 個ずつ並べて求めるので、端数の出る n も見る）
#[test]
fn gauss_legendre_is_exact_for_polynomials() {
    for n in 1..=20 {
        let (x, w) = lensbench_core::opd::gauss_legendre(n);
        assert_eq!((x.len(), w.len()), (n, n));
        assert!(x.windows(2).all(|p| p[0] < p[1]), "{n}: {x:?}");
        for d in 0..2 * n {
            let got: f64 = x.iter().zip(&w).map(|(x, w)| w * x.powi(d as i32)).sum();
            let want = if d % 2 == 0 {
                2.0 / (d + 1) as f64
            } else {
                0.0
            };
            assert!((got - want).abs() < 1e-13, "{n} {d} {got} {want}");
        }
    }
}

/// 参照球までの光路長の、主光線との差は、半径がとても大きくても（テレセントリックに近い系）桁が落ちない。無限遠の基準とつながる
#[test]
fn a_huge_reference_sphere_keeps_the_path_differences() {
    use lensbench_core::math::{dot, normalize};
    let (q, k) = ([0.013, -0.021, 0.0], normalize([0.08, 0.05, 1.0]));
    let axis = [0.0, 0.0, 1.0];
    let center = [0.0; 3];
    let d = |r: RefSurface| r.opl(1.0, q, k, 0.0) - r.opl(1.0, center, axis, 0.0);
    let far = d(RefSurface::Far { center });
    let b = dot(q, k);
    let h2 = dot(q, q) - b * b;
    for sign in [1.0, -1.0] {
        for radius in [50.0, 1e6, 1e9] {
            // 球までの距離の展開（高さ h の矢高 h²/2R）
            let want = -b + sign * h2 / (2.0 * radius);
            let got = d(RefSurface::Sphere {
                center,
                radius,
                sign,
            });
            assert!((got - want).abs() < 1e-12, "{radius}: {got} {want}");
        }
        let got = d(RefSurface::Sphere {
            center,
            radius: 1e9,
            sign,
        });
        assert!((got - far).abs() < 1e-12, "{got} {far}");
    }
}
