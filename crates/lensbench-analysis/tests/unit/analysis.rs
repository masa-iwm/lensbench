//! `lensbench_analysis::analysis` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::analysis::mtf::*;
use lensbench_analysis::analysis::zernike::*;
use lensbench_core::opd::*;
use lensbench_core::system::FieldSel;
use lensbench_core::Waves;

use lensbench_analysis::analysis::*;
#[test]
fn gauss_legendre_integrates() {
    let (x, w) = gauss_legendre(5);
    let i: f64 = x.iter().zip(&w).map(|(x, w)| x.powi(8) * w).sum();
    assert!((i - 2.0 / 9.0).abs() < 1e-14);
}
fn fact(n: usize) -> f64 {
    (1..=n).map(|v| v as f64).product()
}
fn radial(n: usize, m: usize, r: f64) -> f64 {
    (0..=(n - m) / 2)
        .map(|k| {
            let sgn = if k % 2 == 0 { 1.0 } else { -1.0 };
            sgn * fact(n - k) / (fact(k) * fact((n + m) / 2 - k) * fact((n - m) / 2 - k))
                * r.powi((n - 2 * k) as i32)
        })
        .sum()
}

/// 高い次数の動径も桁落ちしない（値は有理数で和を求めたもの。r のべきの係数の和では 40 次で 1e-3、62 次で 1e6 ずれた）
#[test]
fn high_order_radials_keep_their_digits() {
    for (n, m, r, want) in [
        (40, 0, 0.9375, 0.07628694746364044),
        (40, 8, 0.984375, 0.30178871293905857),
        (62, 0, 0.96875, -0.15557196122311315),
        (62, 2, 0.5, -0.1022755197365876),
        (63, 31, 0.875, -0.06355311215962335),
        (60, 60, 0.75, 3.189156292949127e-08),
        (63, 1, 0.9921875, 0.17147269929720527),
    ] {
        let z = zernike_row(r, 0.0, ZernKind::Fringe, &[(n, m, true)])[0];
        assert!((z - want).abs() < 1e-13, "{n} {m} {r}: {z} {want}");
        let one = zernike_row(1.0, 0.0, ZernKind::Fringe, &[(n, m, true)])[0];
        assert!((one - 1.0).abs() < 1e-12, "{n} {m}: {one}");
    }
}

#[test]
fn zernike_terms_match_the_definition() {
    // 漸化式・前計算の係数による項が、階乗と atan2 による定義どおりの値と一致する
    for kind in [ZernKind::Standard, ZernKind::Fringe] {
        let nm = zern_nm(kind, if kind == ZernKind::Fringe { 37 } else { 120 });
        for &(px, py) in &[
            (0.0, 0.0),
            (0.3, -0.2),
            (-0.7, 0.7),
            (1.0, 0.0),
            (0.05, 0.99),
        ] {
            let z = zernike_row(px, py, kind, &nm);
            let (r, a) = (f64::hypot(px, py), f64::atan2(py, px));
            for (k, &(n, m, c)) in nm.iter().enumerate() {
                let ang = if c {
                    (m as f64 * a).cos()
                } else {
                    (m as f64 * a).sin()
                };
                let nrm = if kind == ZernKind::Standard {
                    (((n + 1) * if m > 0 { 2 } else { 1 }) as f64).sqrt()
                } else {
                    1.0
                };
                let want = radial(n, m, r) * ang * nrm;
                assert!(
                    (z[k] - want).abs() < 1e-9,
                    "{kind:?} {n} {m} {px} {py}: {} {want}",
                    z[k]
                );
            }
        }
    }
}

#[test]
fn pupil_jacobian_falls_back_when_the_rim_is_vignetted() {
    // 絞りの面に絞りの半径の 0.9 倍の開口を置くと瞳の縁の光線がけられる。内側の点の差で見積もった J は
    // 縁の差の J と瞳の収差の分しか違わず、MTF も計算できる
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    for k in 0..s.fields.len() {
        let f = FieldSel::Index(k);
        let j0 = pupil_jacobian(&s, f, s.primary).unwrap();
        // けられないときもフォールバックの見積もりは近い
        let ji = pupil_jacobian_inner(&s, f, s.primary).unwrap();
        let mut v = s.clone();
        let st = v.stop();
        let rmax = 0.9 * v.stop_radius().0.abs();
        v.edit_raw(|p| {
            p.surfaces[st].ap = lensbench_core::surface::Aperture::Circular {
                min: 0.0,
                max: rmax,
                dx: 0.0,
                dy: 0.0,
                hdx: 0.0,
                hdy: 0.0,
            };
            Ok(())
        })
        .unwrap();
        let r = v
            .try_trace(
                f,
                &[1.0, -1.0, 0.0, 0.0],
                &[0.0, 0.0, 1.0, -1.0],
                Some(v.primary),
                None,
                false,
            )
            .unwrap();
        assert!((0..4).any(|i| !r.ok(i)), "field {k}: 縁がけられていない");
        let j1 = pupil_jacobian(&v, f, v.primary).unwrap();
        for (a, b) in [(j0, j1), (j0, ji)] {
            for r in 0..2 {
                for c in 0..2 {
                    let tol = 0.02 * j0[r][r].abs().max(j0[c][c].abs());
                    assert!((a[r][c] - b[r][c]).abs() < tol, "field {k}: {a:?} {b:?}");
                }
            }
        }
        assert!(
            mtf(&v, f, Waves::One(v.primary), Some(16), &[0.0, 20.0]).is_ok(),
            "field {k}"
        );
    }
}

#[test]
fn column_basis_and_gram_match_the_row_forms() {
    // eval_cols は eval とビットまで同じ。AᵀA は AVX の有無・列の組の大きさ（gram_block と gram_tiles）で同じで、
    // 1 点ずつの外積の和と丸めの範囲で一致する
    let mut st = 7u64;
    let mut rnd = || {
        st ^= st << 13;
        st ^= st >> 7;
        st ^= st << 17;
        (st >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    };
    for (kind, nt) in [
        (ZernKind::Fringe, 37),
        (ZernKind::Standard, 45),
        (ZernKind::Standard, 7),
    ] {
        let nm = zern_nm(kind, nt);
        let b = ZernBasis::new(kind, &nm);
        let len: usize = 203;
        let (px, py): (Vec<f64>, Vec<f64>) = (0..len).map(|_| (rnd() * 0.7, rnd() * 0.7)).unzip();
        let ld = len.div_ceil(4) * 4;
        let np = nt.div_ceil(4) * 4;
        let mut a = vec![0.0; ld * np];
        b.eval_cols(&px, &py, &mut a, ld);
        let mut row = vec![0.0; nt];
        let mut want = vec![0.0; nt * nt];
        for i in 0..len {
            b.eval(px[i], py[i], &mut row, 1);
            for j in 0..nt {
                assert_eq!(
                    a[j * ld + i].to_bits(),
                    row[j].to_bits(),
                    "{kind:?} {i} {j}"
                );
                for k in 0..=j {
                    want[j * nt + k] += row[j] * row[k];
                }
            }
        }
        let (mut g1, mut g2) = (vec![0.0; nt * nt], vec![0.0; nt * nt]);
        gram_block(&a, ld, np, nt, &mut g1);
        gram_tiles::<2, 2>(&a, ld, np, nt, &mut g2);
        for j in 0..nt {
            for k in 0..=j {
                let (x, y, w) = (g1[j * nt + k], g2[j * nt + k], want[j * nt + k]);
                assert_eq!(x.to_bits(), y.to_bits(), "{kind:?} {j} {k}");
                assert!(
                    (x - w).abs() <= 1e-13 * (1.0 + w.abs()),
                    "{kind:?} {j} {k}: {x} {w}"
                );
            }
        }
    }
}

#[test]
fn zernike_fit_is_the_same_for_any_thread_count() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/C0/system.zmx"), &opt).unwrap();
    let f = FieldSel::Index(1);
    let run = |t| {
        lensbench_core::with_threads(Some(t), || {
            zernike(&s, f, None, ZernKind::Fringe, 37, 96, false).unwrap()
        })
    };
    let (a, b) = (run(1), run(3));
    for (x, y) in a.coef.iter().zip(&b.coef) {
        assert_eq!(x.to_bits(), y.to_bits());
    }
    assert_eq!(a.rms_fit.to_bits(), b.rms_fit.to_bits());
}

#[test]
fn many_terms_on_a_coarse_grid_fall_back_to_qr() {
    // 格子 32・Standard 496 項（次数 30）は正規方程式では解けない（条件数が大きい）ので QR で解く。
    // 行列を zernike_row で作って lstsq で解いた値と比べる
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let f = FieldSel::Index(1);
    let (nt, n) = (496, 32);
    let z = zernike(&s, f, None, ZernKind::Standard, nt, n, false).unwrap();
    let g = wavefront_grid(n);
    let (mut px, mut py) = (Vec::new(), Vec::new());
    for &y in &g {
        for &x in &g {
            if x * x + y * y <= 1.0 {
                px.push(x);
                py.push(y);
            }
        }
    }
    let o = opd(&s, f, &px, &py, None, false).unwrap();
    let nm = zern_nm(ZernKind::Standard, nt);
    let (mut a, mut v) = (Vec::new(), Vec::new());
    for i in 0..px.len() {
        if o.ok(i) && o.opd[i].is_finite() {
            a.push(zernike_row(px[i], py[i], ZernKind::Standard, &nm));
            v.push(o.opd[i]);
        }
    }
    let c = lensbench_core::linalg::lstsq(&a, &v);
    let e = c
        .iter()
        .zip(&z.coef)
        .map(|(p, q)| (p - q).abs())
        .fold(0.0, f64::max);
    assert!(e < 1e-9, "{e}");
}

#[test]
fn lstsq_exact() {
    let a = vec![vec![1.0, 0.0], vec![1.0, 1.0], vec![1.0, 2.0]];
    let x = lensbench_core::linalg::lstsq(&a, &[1.0, 3.0, 5.0]);
    assert!((x[0] - 1.0).abs() < 1e-14 && (x[1] - 2.0).abs() < 1e-14);
}

#[test]
fn a_point_at_the_front_focus_leaves_a_plane_wave() {
    // 物体点が理想レンズの前側焦点: 像空間は平行光（像は無限遠）。OPD は 0（以前は理想レンズの位相が NaN）
    let txt = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 2 1 0 0 0\n\
               XFLN 0 0\nYFLN 0 2\nFWGN 1 1\nWAVM 1 0.55 1\nPWAV 1\n\
               SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 100\n\
               SURF 1\n  STOP\n  TYPE PARAXIAL\n  CURV 0.0\n  PARM 1 100\n  PARM 2 1\n  DISZ 50\n\
               SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = lensbench_formats::zmx::parse_text(txt).unwrap();
    let s = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
    let (px, py) = pupil_grid(9);
    for f in 0..2 {
        let t = s
            .try_trace(FieldSel::Index(f), &px, &py, None, None, false)
            .unwrap();
        let l: Vec<f64> = (0..px.len())
            .filter(|&i| t.ok(i))
            .map(|i| {
                // 平行光の波面（主光線に垂直な面）までの光路
                let k = t.rays[0].lmn;
                let d = lensbench_core::math::sub(t.rays[i].xyz, t.rays[0].xyz);
                t.opl_os[i] + t.rays[i].lens_opd - lensbench_core::math::dot(d, k)
            })
            .collect();
        let (lo, hi) = l
            .iter()
            .fold((f64::MAX, f64::MIN), |a, &v| (a.0.min(v), a.1.max(v)));
        assert!(hi - lo < 1e-9, "視野 {f}: {lo} {hi}");
    }
}

/// 物体距離 d の前に理想レンズ（f = 100）を置き、後ろ 50 に像面を置いた系（afocal: アフォーカル像空間）
fn paraxial_collimator(d: f64, afocal: bool) -> lensbench_core::System {
    let txt = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 2 1 0 0 {}\n\
         XFLN 0 0\nYFLN 0 2\nFWGN 1 1\nWAVM 1 0.55 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ {d}\n\
         SURF 1\n  STOP\n  TYPE PARAXIAL\n  CURV 0.0\n  PARM 1 100\n  PARM 2 1\n  DISZ 50\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        afocal as i32
    );
    let raw = lensbench_formats::zmx::parse_text(&txt).unwrap();
    lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

#[test]
fn a_paraxial_collimator_passes_the_check_and_uses_the_exit_pupil_sphere() {
    // 物体が前側焦点（像が無限遠）の理想レンズも、系の検査で断らない（GUI の組合せ・プロジェクトの道も
    // .zmx の読込と同じく開く）。OPD の基準は実レンズのコリメータと同じ RefSurface::of
    let (px, py) = pupil_grid(9);
    let s = paraxial_collimator(100.0, false);
    s.validate().unwrap();
    // 軸上: 出る光は平行光で、基準は射出瞳（理想レンズの面、像面から 50）を通り軸上の像点を中心とする球。
    // 瞳の高さ h の光線の OPD は球と平面の差 −(R − √(R² − h²))/λ（実レンズのコリメータと同じ扱い）
    let a = opd(&s, FieldSel::Index(0), &px, &py, None, true).unwrap();
    let (r, wl) = (50.0_f64, s.wave(0).mm());
    let mut n = 0;
    for i in 0..px.len() {
        if a.ok(i) {
            let h2 = 25.0 * (px[i] * px[i] + py[i] * py[i]);
            let want = -(r - (r * r - h2).sqrt()) / wl;
            assert!(
                (a.opd[i] - want).abs() < 1e-6,
                "光線 {i}: {} {want}",
                a.opd[i]
            );
            n += 1;
        }
    }
    assert!(n > px.len() / 2, "{n}");
    let a = opd(&s, FieldSel::Index(1), &px, &py, None, true).unwrap();
    assert!((0..px.len())
        .filter(|&i| a.ok(i))
        .all(|i| a.opd[i].is_finite()));
    // アフォーカル像空間（基準は平面波）なら、理想レンズの出す平行光の OPD は 0
    let af = paraxial_collimator(100.0, true);
    af.validate().unwrap();
    for f in 0..2 {
        let a = opd(&af, FieldSel::Index(f), &px, &py, None, true).unwrap();
        let e = (0..px.len())
            .filter(|&i| a.ok(i))
            .map(|i| a.opd[i].abs())
            .fold(0.0, f64::max);
        assert!(e < 1e-9, "視野 {f}: {e}");
    }
}
