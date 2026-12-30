//! 偏光追跡の性質の確認（公開のテスト光学系 A0）。OpticStudio の偏光追跡との照合は、市販の膜・ガラスを
//! 含む公開していない基準（Jones 行列、薄膜の鏡、表、暗号化された膜の実測表）で行う。

use lensbench_core::coating::{Coatings, Measured, C64};
use lensbench_core::surface::SurfType;
use lensbench_core::system::{FieldSel, PolIn};
use lensbench_core::{Error, System};
use lensbench_formats::zmx::{self, LoadOptions};
use std::path::PathBuf;

fn a0() -> System {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap()
}

const X: [C64; 2] = [C64::new(1.0, 0.0), C64::new(0.0, 0.0)];

/// 屈折率の変わる面（境界）
fn interfaces(s: &System, w: usize) -> Vec<(usize, f64, f64)> {
    (1..s.surfaces.len())
        .filter(|&j| !s.surfaces[j].ignore && !s.surfaces[j].is_coord_break())
        .map(|j| (j, s.index_before(j, w), s.n(j)[w]))
        .filter(|&(_, a, b)| a != b)
        .collect()
}

#[test]
fn axial_ray_has_the_normal_incidence_fresnel_transmission() {
    let s = a0();
    let w = s.primary;
    let c = Coatings::for_system(&s).unwrap();
    let t = s
        .try_trace_pol(
            FieldSel::Norm(0.0, 0.0),
            &[0.0],
            &[0.0],
            None,
            PolIn::new(&[X], &c),
        )
        .unwrap();
    let ifs = interfaces(&s, w);
    assert!(ifs.len() >= 4);
    let amp: f64 = ifs
        .iter()
        .map(|&(_, a, b)| 2.0 * (a * b).sqrt() / (a + b))
        .product();
    let e = t.e[0][0];
    let kw = 2.0 * std::f64::consts::PI / (s.wavelengths[w] * 1e-3);
    let ph = C64::new(0.0, -kw * t.trace.rays[0].opl).exp();
    assert!((e[0] - ph * amp).norm() < 1e-14, "{e:?} {amp}");
    assert!(e[1].norm() < 1e-15 && e[2].norm() < 1e-15);
}

#[test]
fn ideal_coatings_scale_every_ray_alike() {
    let mut s = a0();
    let w = s.primary;
    let ifs = interfaces(&s, w);
    for &(j, _, _) in &ifs {
        s.edit_raw(|p| {
            p.surfaces[j].coat = "I.95".into();
            Ok(())
        })
        .unwrap();
    }
    let c = Coatings::for_system(&s).unwrap();
    let px = [0.0, 0.7, -0.3, 0.0];
    let py = [0.0, 0.0, 0.5, -0.9];
    let ys = [C64::new(0.0, 0.0), C64::new(1.0, 0.0)];
    let t = s
        .try_trace_pol(FieldSel::Index(2), &px, &py, None, PolIn::new(&[X, ys], &c))
        .unwrap();
    let amp = 0.95f64.sqrt().powi(ifs.len() as i32);
    for i in 0..px.len() {
        assert!(t.trace.ok(i));
        for m in 0..2 {
            let n2: f64 = t.e[i][m].iter().map(|v| v.norm_sqr()).sum();
            // 入力は光線に垂直な面へ射影しただけ（規格化しない）なので、斜めの光線では 1 より少し小さい
            let k0 = t.trace.k0[i];
            let inp = 1.0 - k0[m] * k0[m];
            assert!((n2 - amp * amp * inp).abs() < 1e-13, "{i} {m} {n2}");
        }
    }
}

#[test]
fn absorption_follows_the_internal_transmittance() {
    let mut s = a0();
    let w = s.primary;
    let wl = s.wavelengths[w];
    let c = Coatings::for_system(&s).unwrap();
    let t0 = s
        .try_trace_pol(
            FieldSel::Norm(0.0, 0.0),
            &[0.0],
            &[0.0],
            None,
            PolIn::new(&[X], &c),
        )
        .unwrap();
    // 最初のガラスに、厚さ 10 mm で内部透過率 0.9 のデータを足す
    let j = interfaces(&s, w)[0].0;
    let mat = s.surfaces[j].mat.clone();
    // 同じガラスの玉すべての軸上の厚さ
    let thick: f64 = (1..s.surfaces.len())
        .filter(|&q| s.surfaces[q].mat == mat && !s.surfaces[q].is_mirror())
        .map(|q| s.surfaces[q].t)
        .sum();
    s.edit_raw(|p| {
        std::sync::Arc::make_mut(&mut p.glasses)
            .get_mut(mat.glass().unwrap())
            .unwrap()
            .it = vec![[wl - 0.1, 0.9, 10.0], [wl + 0.1, 0.9, 10.0]];
        Ok(())
    })
    .unwrap();
    let t1 = s
        .try_trace_pol(
            FieldSel::Norm(0.0, 0.0),
            &[0.0],
            &[0.0],
            None,
            PolIn::new(&[X], &c),
        )
        .unwrap();
    let ratio = t1.e[0][0][0].norm() / t0.e[0][0][0].norm();
    let expect = 0.9f64.powf(thick / 10.0 / 2.0);
    assert!((ratio - expect).abs() < 1e-14, "{ratio} {expect}");
}

#[test]
fn quarter_wave_jones_surface_makes_circular_polarization() {
    let mut s = a0();
    let img = s.image();
    // 像面を λ/4（速軸 x）の Jones 行列面にする
    s.edit_raw(|p| {
        p.surfaces[img].set_type(SurfType::Jones);
        *p.surfaces[img].jones_mut().unwrap() = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        Ok(())
    })
    .unwrap();
    let c = Coatings::for_system(&s).unwrap();
    let d45 = [C64::new(0.5f64.sqrt(), 0.0), C64::new(0.5f64.sqrt(), 0.0)];
    let t = s
        .try_trace_pol(
            FieldSel::Norm(0.0, 0.0),
            &[0.0],
            &[0.0],
            None,
            PolIn::new(&[d45], &c),
        )
        .unwrap();
    let e = t.e[0][0];
    let r = e[1] / e[0];
    assert!((r - C64::new(0.0, 1.0)).norm() < 1e-14, "{r}");
}

#[test]
fn measured_tables_are_used_for_unknown_coatings() {
    let mut s = a0();
    let w = s.primary;
    let (j, _, _) = interfaces(&s, w)[0];
    s.edit_raw(|p| {
        p.surfaces[j].coat = "ZEC1".into();
        Ok(())
    })
    .unwrap();
    let mut c = Coatings::for_system(&s).unwrap();
    // 表がなければ止める。エラーには面の番号・種類・材料・膜の名前が入る
    let r = s.try_trace_pol(
        FieldSel::Norm(0.0, 0.0),
        &[0.0],
        &[0.0],
        None,
        PolIn::new(&[X], &c),
    );
    assert!(matches!(r, Err(Error::NotImplemented(_))), "{r:?}");
    let label = format!("surface {j}(STANDARD, {}, coating ZEC1)", s.surfaces[j].mat);
    assert_eq!(s.surf_label(j), label);
    assert!(r
        .unwrap_err()
        .message()
        .unwrap_or_default()
        .contains(&label));
    let key = format!("ZEC1|AIR|{}", s.surfaces[j].mat);
    let ang: Vec<f64> = (0..=60).map(|a| a as f64).collect();
    let v = [C64::new(0.0, 0.9), C64::new(0.8, 0.0)];
    c.add_measured(
        &key,
        Measured {
            wavelengths: vec![s.wavelengths[w]],
            angles_deg: ang.clone(),
            data: vec![vec![v; ang.len()]],
        },
    )
    .unwrap();
    let t = s
        .try_trace_pol(
            FieldSel::Norm(0.0, 0.0),
            &[0.0],
            &[0.0],
            None,
            PolIn::new(&[X], &c),
        )
        .unwrap();
    // 面 j だけ表の係数、他は膜なしのフレネル。軸上では s 方向が x̂ × k の向き（y）になるので、x 偏光は p
    let mut s0 = a0();
    s0.edit_raw(|p| {
        p.surfaces[j].coat = String::new();
        Ok(())
    })
    .unwrap();
    let c0 = Coatings::for_system(&s0).unwrap();
    let t0 = s0
        .try_trace_pol(
            FieldSel::Norm(0.0, 0.0),
            &[0.0],
            &[0.0],
            None,
            PolIn::new(&[X], &c0),
        )
        .unwrap();
    let (n1, n2) = (s.index_before(j, w), s.n(j)[w]);
    let fres = 2.0 * (n1 * n2).sqrt() / (n1 + n2);
    let r = t.e[0][0][0] / t0.e[0][0][0];
    assert!((r - C64::new(0.8 / fres, 0.0)).norm() < 1e-13, "{r}");
    // 表にない波長では止める
    let other =
        (0..s.wavelengths.len()).find(|&v| (s.wavelengths[v] - s.wavelengths[w]).abs() > 1e-6);
    if let Some(o) = other {
        let r = s.try_trace_pol(
            FieldSel::Norm(0.0, 0.0),
            &[0.0],
            &[0.0],
            Some(o),
            PolIn::new(&[X], &c),
        );
        assert!(matches!(r, Err(Error::NotImplemented(_))));
    }
}

fn load(name: &str) -> System {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root.join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap()
}

#[test]
fn ideal_lens_keeps_the_field_transverse() {
    for name in ["D0", "D2"] {
        let s = load(name);
        let c = Coatings::for_system(&s).unwrap();
        let px = [0.0, 0.8, 0.0, -0.6];
        let py = [0.0, 0.0, 0.9, -0.6];
        let ys = [C64::new(0.0, 0.0), C64::new(1.0, 0.0)];
        let nf = s.fields.len();
        let t = s
            .try_trace_pol(
                FieldSel::Index(nf - 1),
                &px,
                &py,
                None,
                PolIn::new(&[X, ys], &c),
            )
            .unwrap();
        for i in 0..px.len() {
            let k = t.trace.rays[i].lmn;
            for m in 0..2 {
                let e = t.e[i][m];
                let ek = e[0] * k[0] + e[1] * k[1] + e[2] * k[2];
                assert!(ek.norm() < 1e-12, "{name} {i} {m} {ek}");
            }
        }
    }
}

#[test]
fn vignetted_rays_out_of_a_table_do_not_stop_the_trace() {
    let mut s = a0();
    let w = s.primary;
    let (j, _, _) = interfaces(&s, w)[0];
    s.edit_raw(|p| {
        p.surfaces[j].coat = "ZEC1".into();
        p.surfaces[j].ap = lensbench_core::surface::Aperture::Circular {
            min: 0.0,
            max: 2.0,
            dx: 0.0,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        };
        Ok(())
    })
    .unwrap();
    let mut c = Coatings::for_system(&s).unwrap();
    let key = format!("ZEC1|AIR|{}", s.surfaces[j].mat);
    let ang: Vec<f64> = (0..=8).map(|a| a as f64).collect();
    let v = [C64::new(0.9, 0.0), C64::new(0.9, 0.0)];
    c.add_measured(
        &key,
        Measured {
            wavelengths: vec![s.wavelengths[w]],
            angles_deg: ang.clone(),
            data: vec![vec![v; ang.len()]],
        },
    )
    .unwrap();
    let t = s
        .try_trace_pol(
            FieldSel::Norm(0.0, 0.0),
            &[0.0, 0.0],
            &[0.1, 1.0],
            None,
            PolIn::new(&[X], &c),
        )
        .unwrap();
    assert!(t.trace.ok(0) && t.trace.rays[1].vig == j);
    assert!(t.e[0][0][0].norm().is_finite());
    assert!(t.e[1][0][0].re.is_nan());
    // 後ろの面（像面の手前）でけられる光線も止めない
    s.edit_raw(|p| {
        p.surfaces[j].ap = lensbench_core::surface::Aperture::None;
        Ok(())
    })
    .unwrap();
    let img = s.image();
    s.edit_raw(|p| {
        p.surfaces[img - 1].ap = lensbench_core::surface::Aperture::Circular {
            min: 0.0,
            max: 1e-3,
            dx: 0.0,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        };
        Ok(())
    })
    .unwrap();
    let t = s
        .try_trace_pol(
            FieldSel::Norm(0.0, 0.0),
            &[0.0, 0.0],
            &[0.1, 1.0],
            None,
            PolIn::new(&[X], &c),
        )
        .unwrap();
    assert!(t.trace.rays[1].vig == img - 1 && t.trace.rays[1].status.is_ok());
    assert!(t.e[1][0][0].re.is_nan());
    s.edit_raw(|p| {
        p.surfaces[img - 1].ap = lensbench_core::surface::Aperture::None;
        // けられていない光線が範囲外なら止める
        p.surfaces[j].ap = lensbench_core::surface::Aperture::None;
        Ok(())
    })
    .unwrap();
    let r = s.try_trace_pol(
        FieldSel::Norm(0.0, 0.0),
        &[0.0],
        &[1.0],
        None,
        PolIn::new(&[X], &c),
    );
    assert!(matches!(r, Err(Error::NotImplemented(_))), "{r:?}");
    // 光線ごとのエラーにも面の名札が付く
    let m = r.unwrap_err().message().unwrap_or_default().to_string();
    assert!(
        m.contains(&format!("surface {j}(STANDARD, ")) && m.contains("coating ZEC1"),
        "{m}"
    );
}

#[test]
fn coating_file_stacks_follow_the_opticstudio_conventions() {
    use lensbench_core::coating::{stack, CoatKind, CoatingFile};
    use std::f64::consts::PI;
    let s = a0();
    let txt = "MATE L\n0.4 1.38 0\n1.2 1.38 0\nMATE H\n0.4 2.1 0\n1.2 2.1 0\nMATE M\n0.4 0.5 -3.0\n1.2 0.5 -3.0\n\
               COAT AR2\nL 0.11 1\nH 0.06 1\nCOAT MIR\nL 0.1 1\nM 1.0 1\n\
               MATE G\n0.4 1.5 2.0\n1.2 1.5 2.0\nCOAT GAIN\nG 0.1 1\n\
               MATE E\n0.4 1.46 -1e-4\n0.5 1.46 4.8e-7\n1.2 1.46 -1e-4\nCOAT EPS\nE 0.1 1\n";
    let c = Coatings {
        file: CoatingFile::parse(txt).unwrap(),
        ..Default::default()
    };
    assert_eq!(c.kind("AR2|AIR|1.5,0.0"), CoatKind::Stack);
    let wl = 0.55;
    let k = 2.0 * PI / wl;
    let (n1, n2) = (1.0, 1.5);
    let layers = [(C64::new(1.38, 0.0), 0.11), (C64::new(2.1, 0.0), 0.06)];
    // 空気からガラス: 層は外側から順、位相 exp(i k Σ d (n1 / cosθ1 − β² / q))
    let f = c.prepare(&s, "AR2|AIR|1.5,0.0", wl, n1, n2).unwrap();
    for deg in [0.0f64, 30.0, 60.0] {
        let th = deg.to_radians();
        let (_, _, ts, tp) = stack(n1, &layers, C64::new(n2, 0.0), wl, th);
        let b = th.sin();
        let mut ph = 0.17 / th.cos();
        for (n, d) in layers {
            let q = (n * n - b * b).sqrt().re;
            ph -= d * b * b / q;
        }
        let e = C64::new(0.0, k * ph).exp();
        let v = f.eval(th).unwrap();
        assert!(
            (v[0] - ts * e).norm() < 1e-13 && (v[1] - tp * e).norm() < 1e-13,
            "{deg}"
        );
    }
    // ガラスから空気: 基板は前の媒質（層を逆に通る）。透過率は同じ β の空気からガラスと同じ（相反性）
    let g = c.prepare(&s, "AR2|1.5,0.0|AIR", wl, n2, n1).unwrap();
    for deg in [0.0f64, 20.0, 35.0] {
        let th = deg.to_radians();
        let ta = f.eval((n2 * th.sin()).asin()).unwrap();
        let tg = g.eval(th).unwrap();
        for m in 0..2 {
            assert!((ta[m].norm() - tg[m].norm()).abs() < 1e-13, "{deg} {m}");
        }
    }
    // 鏡: 基板は最後の層の材料、位相 exp(2 i k n1 cosθ1 Σ d)（最後の層は数えない）
    let h = c.prepare(&s, "MIR|AIR|MIRROR", wl, n1, 0.0).unwrap();
    let th = 0.4f64;
    let (rs, rp, _, _) = stack(
        n1,
        &[(C64::new(1.38, 0.0), 0.1)],
        C64::new(0.5, -3.0),
        wl,
        th,
    );
    let e = C64::new(0.0, 2.0 * k * th.cos() * 0.1).exp();
    let v = h.eval(th).unwrap();
    assert!((v[0] - rs * e).norm() < 1e-13 && (v[1] - rp * e).norm() < 1e-13);
    // k > 0（増幅）の材料は使うときだけ誤り（使わない膜は上のとおり求まる）
    assert!(c.prepare(&s, "GAIN|AIR|1.5,0.0", wl, n1, n2).is_err());
    // 標準の膜ファイルにある数値の誤差ほどの正の k（+5e-7）は止めない
    assert!(c.prepare(&s, "EPS|AIR|1.5,0.0", 0.5, n1, n2).is_ok());
    // 表の範囲外の波長は端の値（OpticStudio と同じ）: 1.5 µm は 1.2 µm の値の層と同じ
    let far = c
        .prepare(&s, "AR2|AIR|1.5,0.0", 1.5, n1, n2)
        .unwrap()
        .eval(0.3)
        .unwrap();
    let (_, _, ts, tp) = stack(n1, &layers, C64::new(n2, 0.0), 1.5, 0.3);
    assert!((far[0].norm() - ts.norm()).abs() < 1e-12 && (far[1].norm() - tp.norm()).abs() < 1e-12);
}

/// 層 [(n, d)] の特性行列（外側から順）→ (M00, M10, M01, M11)
fn char_matrix(layers: &[(C64, f64)], wl: f64, b: f64, pol: usize) -> [C64; 4] {
    use std::f64::consts::PI;
    let one = C64::new(1.0, 0.0);
    let i = C64::new(0.0, 1.0);
    let mut m = [[one, C64::new(0.0, 0.0)], [C64::new(0.0, 0.0), one]];
    for &(n, d) in layers {
        let q = (n * n - b * b).sqrt();
        let e = if pol == 0 { q } else { n * n / q };
        let dl = q * (2.0 * PI * d / wl);
        let l = [[dl.cos(), i * dl.sin() / e], [i * e * dl.sin(), dl.cos()]];
        m = [
            [
                m[0][0] * l[0][0] + m[0][1] * l[1][0],
                m[0][0] * l[0][1] + m[0][1] * l[1][1],
            ],
            [
                m[1][0] * l[0][0] + m[1][1] * l[1][0],
                m[1][0] * l[0][1] + m[1][1] * l[1][1],
            ],
        ];
    }
    [m[0][0], m[1][0], m[0][1], m[1][1]]
}

#[test]
fn coating_model_reproduces_the_stack_it_was_made_from() {
    use lensbench_core::coating::{parse_models, stack, CoatKind, CoatingFile};
    use std::fmt::Write;
    let s = a0();
    let txt = "MATE L\n0.4 1.38 0\n1.2 1.38 0\nMATE H\n0.4 2.1 0\n1.2 2.1 0\nMATE M\n0.4 0.5 -3.0\n1.2 0.5 -3.0\n\
               COAT AR2\nL 0.11 1\nH 0.06 1\nCOAT MIR\nL 0.1 1\nM 1.0 1\n\
               MATE G\n0.4 1.5 2.0\n1.2 1.5 2.0\nCOAT GAIN\nG 0.1 1\n\
               MATE E\n0.4 1.46 -1e-4\n0.5 1.46 4.8e-7\n1.2 1.46 -1e-4\nCOAT EPS\nE 0.1 1\n";
    let layers = [(C64::new(1.38, 0.0), 0.11), (C64::new(2.1, 0.0), 0.06)];
    // 膜のモデルを層から作る: M̃ = 特性行列、ψ = Σ d_j Re(β²/q_j)（OpticStudio の位相の層の項）
    let wls: Vec<f64> = (0..=20).map(|i| 0.50 + 0.005 * i as f64).collect();
    let mut m = String::from("LBCM 2\nCOAT ZAR\nD 0.17\nBMAX 1.3\n");
    for &wl in &wls {
        writeln!(m, "WAVE {wl:?}").unwrap();
        for j in 0..=85 {
            let b = 0.02 * j as f64;
            // OpticStudio と同じく Re をとる（β が層の屈折率を超えると 0。BMAX より先は使われない）
            let psi: f64 = layers
                .iter()
                .map(|(n, d)| d * (b * b / C64::new(n.re * n.re - b * b, 0.0).sqrt()).re)
                .sum();
            write!(m, "{b:?}").unwrap();
            for pol in 0..2 {
                for z in char_matrix(&layers, wl, b, pol) {
                    write!(m, " {:?} {:?}", z.re, z.im).unwrap();
                }
                write!(m, " {psi:?}").unwrap();
            }
            m.push('\n');
        }
    }
    // 鏡: 基準 2.05 から見た r（位相を外したもの）
    let n_ref = 2.05;
    m.push_str("COAT ZMIR\nMIRROR 2.05 0.1\n");
    for &wl in &wls {
        writeln!(m, "WAVE {wl:?}").unwrap();
        for j in 0..=200 {
            let b = 0.01 * j as f64;
            let (rs, rp, _, _) = stack(
                n_ref,
                &[(C64::new(1.38, 0.0), 0.1)],
                C64::new(0.5, -3.0),
                wl,
                (b / n_ref).asin(),
            );
            writeln!(m, "{b:?} {:?} {:?} {:?} {:?}", rs.re, rs.im, rp.re, rp.im).unwrap();
        }
    }
    let mut c = Coatings {
        file: CoatingFile::parse(txt).unwrap(),
        ..Default::default()
    };
    c.models.extend(parse_models(&m).unwrap());
    assert_eq!(c.kind("ZAR|AIR|1.5,0.0"), CoatKind::Model);
    assert_eq!(c.kind("ZAR|AIR|MIRROR"), CoatKind::Missing);
    assert_eq!(c.kind("ZMIR|1.6,0.0|MIRROR"), CoatKind::Model);
    let wl = 0.5525; // 波長の格子の間
    let mut worst = 0.0f64;
    // (膜ファイルの鍵, モデルの鍵, n1, n2, 入射角の上限, 許容)。β が層の屈折率（1.38）に近づくと ψ が急に
    // 変わり、鏡は β の大きい側で r が速く変わるので、β の格子 0.02・0.01 では補間の差が 1e-5 程度になる
    for (k, km, n1, n2, amax, tol) in [
        ("AR2|AIR|1.5,0.0", "ZAR|AIR|1.5,0.0", 1.0, 1.5, 80.0, 2e-6),
        ("AR2|1.5,0.0|AIR", "ZAR|1.5,0.0|AIR", 1.5, 1.0, 40.0, 2e-6),
        (
            "AR2|1.7,0.0|1.5,0.0",
            "ZAR|1.7,0.0|1.5,0.0",
            1.7,
            1.5,
            47.0,
            1e-4,
        ),
        ("MIR|AIR|MIRROR", "ZMIR|AIR|MIRROR", 1.0, 0.0, 80.0, 2e-6),
        (
            "MIR|1.6,0.0|MIRROR",
            "ZMIR|1.6,0.0|MIRROR",
            1.6,
            0.0,
            80.0,
            1e-4,
        ),
    ] {
        let f = c.prepare(&s, k, wl, n1, n2).unwrap();
        let g = c.prepare(&s, km, wl, n1, n2).unwrap();
        for i in 0..=40 {
            let th = (amax * i as f64 / 40.0f64).to_radians();
            let (a, b) = (f.eval(th).unwrap(), g.eval(th).unwrap());
            let d = (a[0] - b[0]).norm().max((a[1] - b[1]).norm());
            assert!(d < tol, "{km} {th}: {a:?} {b:?}");
            worst = worst.max(d);
        }
    }
    eprintln!("max |model − stack| {worst:.1e}");
    // 屈折面での反射（ゴースト）: モデルの M から求めた r が層から求めた r と合う（ψ は打ち消し合う）。
    // ガラスから空気は 41.8° より先で全反射（|r| = 1）
    for (k, km, n1, n2, amax) in [
        ("AR2|AIR|1.5,0.0|R", "ZAR|AIR|1.5,0.0|R", 1.0, 1.5, 80.0),
        ("AR2|1.5,0.0|AIR|R", "ZAR|1.5,0.0|AIR|R", 1.5, 1.0, 70.0),
        (
            "AR2|1.7,0.0|1.5,0.0|R",
            "ZAR|1.7,0.0|1.5,0.0|R",
            1.7,
            1.5,
            70.0,
        ),
    ] {
        assert_eq!(c.kind(km), CoatKind::Model);
        let f = c.prepare(&s, k, wl, n1, n2).unwrap();
        let g = c.prepare(&s, km, wl, n1, n2).unwrap();
        for i in 0..=40 {
            let th = (amax * i as f64 / 40.0f64).to_radians();
            let (a, b) = (f.eval(th).unwrap(), g.eval(th).unwrap());
            let d = (a[0] - b[0]).norm().max((a[1] - b[1]).norm());
            assert!(d < 2e-6, "{km} {th}: {a:?} {b:?}");
        }
    }
    // 透過の実測表だけでは反射を求めない
    let mut c2 = Coatings::default();
    c2.models.clear();
    assert_eq!(c2.kind("ZAR|AIR|1.5,0.0|R"), CoatKind::Missing);
    assert!(matches!(
        c2.prepare(&s, "ZAR|AIR|1.5,0.0|R", wl, 1.0, 1.5),
        Err(Error::NotImplemented(_))
    ));
    // BMAX を超える β と、波長の範囲外は止める
    let g = c.prepare(&s, "ZAR|1.7,0.0|1.5,0.0", wl, 1.7, 1.5).unwrap();
    assert!(matches!(
        g.eval(55f64.to_radians()),
        Err(Error::NotImplemented(_))
    ));
    let r = c.prepare(&s, "ZAR|AIR|1.5,0.0", 0.7, 1.0, 1.5);
    assert!(matches!(r, Err(Error::NotImplemented(_))));
    // 物理的な位相: 層ごとの項を外す。膜ファイルの膜とモデルが一致し、BMAX を超えても計算する
    c.phase = lensbench_core::coating::PhaseConvention::Physical;
    let f = c.prepare(&s, "AR2|1.7,0.0|1.5,0.0", wl, 1.7, 1.5).unwrap();
    let g = c.prepare(&s, "ZAR|1.7,0.0|1.5,0.0", wl, 1.7, 1.5).unwrap();
    for deg in [0.0f64, 30.0, 55.0, 60.0] {
        let th = deg.to_radians();
        let (a, b) = (f.eval(th).unwrap(), g.eval(th).unwrap());
        assert!(
            (a[0] - b[0]).norm().max((a[1] - b[1]).norm()) < 1e-5,
            "{deg}: {a:?} {b:?}"
        );
        // OpticStudio の約束とは s・p 共通の位相だけ違う
        let o = Coatings {
            file: c.file.clone(),
            ..Default::default()
        }
        .prepare(&s, "AR2|1.7,0.0|1.5,0.0", wl, 1.7, 1.5)
        .unwrap()
        .eval(th)
        .unwrap();
        let (r0, r1) = (o[0] / a[0], o[1] / a[1]);
        assert!(
            (r0.norm() - 1.0).abs() < 1e-12 && (r0 - r1).norm() < 1e-12,
            "{deg}"
        );
    }
}

#[test]
fn table_coating_uses_p_at_normal_incidence() {
    use lensbench_core::coating::CoatingFile;
    let s = a0();
    let c = Coatings {
        file: CoatingFile::parse(
            "TABLE T\nANGL 0\nWAVE 0.55 0.1 0.2 0.9 0.8\nANGL 30\nWAVE 0.55 0.15 0.25 0.85 0.75\n",
        )
        .unwrap(),
        ..Default::default()
    };
    let f = c.prepare(&s, "T|AIR|1.5,0.0", 0.55, 1.0, 1.5).unwrap();
    // 垂直入射は s・p の区別がないので p の値（OpticStudio と同じ）
    let v = f.eval(0.0).unwrap();
    assert!((v[0].norm() - 0.8f64.sqrt()).abs() < 1e-15 && v[0] == v[1]);
    // 垂直入射とみなすのは 1 − cosθ < 1e-8 だけ（OpticStudio 26.1 で 0.008102° は p、0.008104° は表の s）
    let v = f.eval(0.008102f64.to_radians()).unwrap();
    assert!((v[0].norm() - 0.8f64.sqrt()).abs() < 1e-8);
    let v = f.eval(0.008104f64.to_radians()).unwrap();
    assert!((v[0].norm() - 0.9f64.sqrt()).abs() < 1e-8);
    // 斜め入射は表の s・p を cosθ について線形に補間（OpticStudio の 15° の値 0.887283・0.787283）
    let v = f.eval(15f64.to_radians()).unwrap();
    assert!((v[0].norm_sqr() - 0.887283).abs() < 1e-6, "{v:?}");
    assert!((v[1].norm_sqr() - 0.787283).abs() < 1e-6, "{v:?}");
    // 段差なし: 0° の行の s を p に置き換えて補間（0° から連続）
    let c = Coatings {
        table_normal: lensbench_core::coating::TableNormal::Continuous,
        ..c
    };
    let f = c.prepare(&s, "T|AIR|1.5,0.0", 0.55, 1.0, 1.5).unwrap();
    for deg in [0.0f64, 0.009, 15.0] {
        let th = deg.to_radians();
        let v = f.eval(th).unwrap();
        // s は 0° で 0.8、30° で 0.85（cosθ で線形）、p は表のまま
        let t = (1.0 - th.cos()) / (1.0 - 30f64.to_radians().cos());
        assert!((v[0].norm_sqr() - (0.8 + 0.05 * t)).abs() < 1e-12, "{deg}");
        assert!((v[1].norm_sqr() - (0.8 - 0.05 * t)).abs() < 1e-12, "{deg}");
    }
}

/// 実測表（LBCT）の中身: 鍵 key、波長 wl で係数 s・p が一定
fn lbct(key: &str, wl: f64, s: C64, p: C64) -> String {
    let mut t = format!("LBCT 1\nKEY {key}\nWAVE {wl:?}\n");
    for a in 0..=60 {
        t += &format!("{a}.0 {} {} {} {}\n", s.re, s.im, p.re, p.im);
    }
    t
}

#[test]
fn coating_models_are_found_by_name_next_to_the_coating_file() {
    let mut s = a0();
    let w = s.primary;
    let (j, _, _) = interfaces(&s, w)[0];
    // 膜の名前は大文字小文字を区別しない（ファイルは ZEC_AUTO、系は zec_auto）
    s.edit_raw(|p| {
        p.surfaces[j].coat = "zec_auto".into();
        Ok(())
    })
    .unwrap();
    let dir = std::env::temp_dir().join(format!("lensbench-coat-auto-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("COATING.DAT"), "MATE N15\n0.5 1.5 0\n").unwrap();
    s.edit_raw(|p| {
        p.coating_file = Some(dir.join("COATING.DAT"));
        Ok(())
    })
    .unwrap();
    let mat = s.surfaces[j].mat.clone();
    let wl = s.wavelengths[w];
    let v = [C64::new(0.0, 0.9), C64::new(0.8, 0.0)];
    std::fs::write(
        dir.join("ZEC_AUTO.lbct"),
        lbct(&format!("ZEC_AUTO|AIR|{mat}"), wl, v[0], v[1]),
    )
    .unwrap();
    // 使わない膜のファイルは読まない（壊れていても止まらない）
    std::fs::write(dir.join("UNUSED.lbcm"), "broken").unwrap();
    let c = Coatings::for_system(&s).unwrap();
    assert_eq!(c.auto.len(), 1);
    assert_eq!(c.auto[0].0, "zec_auto");
    let key = format!("zec_auto|AIR|{mat}");
    assert_eq!(c.kind(&key), lensbench_core::coating::CoatKind::Measured);
    let n1 = s.index_before(j, w);
    let n2 = s.n(j)[w];
    let got = c.prepare(&s, &key, wl, n1, n2).unwrap().eval(0.1).unwrap();
    assert!(
        (got[0] - v[0]).norm() < 1e-12 && (got[1] - v[1]).norm() < 1e-12,
        "{got:?}"
    );
    // 明示して読んだ表（--coatings・coatings=）が勝つ
    let u = [C64::new(0.7, 0.0), C64::new(0.6, 0.0)];
    let tp = dir.join("explicit.ctab");
    std::fs::write(&tp, lbct(&key, wl, u[0], u[1])).unwrap();
    let mut c2 = Coatings::for_system(&s).unwrap();
    c2.load_file(&tp).unwrap();
    let got = c2.prepare(&s, &key, wl, n1, n2).unwrap().eval(0.1).unwrap();
    assert!(
        (got[0] - u[0]).norm() < 1e-12 && (got[1] - u[1]).norm() < 1e-12,
        "{got:?}"
    );
    // 自動で読んだ実測表があっても、明示したモデル（LBCM）が勝つ（実測表はモデルより先に引かれるので外す）
    let mut lbcm = String::from("LBCM 2\nCOAT zec_auto\nD 0.0\nBMAX 1.3\n");
    for w in [0.4, 0.6, 0.8] {
        lbcm += &format!("WAVE {w}\n");
        for i in 0..=13 {
            let b = 0.1 * i as f64;
            lbcm += &format!("{b:?} 1 0 0 0 0 0 1 0 0 1 0 0 0 0 0 1 0 0\n");
        }
    }
    let mp = dir.join("explicit.lbcm");
    std::fs::write(&mp, lbcm).unwrap();
    let mut c6 = Coatings::for_system(&s).unwrap();
    assert_eq!(c6.kind(&key), lensbench_core::coating::CoatKind::Measured);
    c6.load_file(&mp).unwrap();
    assert_eq!(c6.kind(&key), lensbench_core::coating::CoatKind::Model);
    assert!(c6.auto_measured.is_empty());
    // 層のわかる近似の膜（.lbcs）。モデル・実測表（lbcb・lbcm・lbct）があればそちらが勝つ
    s.edit_raw(|p| {
        p.surfaces[j].coat = "zec_stack".into();
        Ok(())
    })
    .unwrap();
    std::fs::write(
        dir.join("zec_stack.LBCS"),
        "COAT ZEC_STACK\nN15X 0.25\nMATE N15X\n0.5 1.38 0\n",
    )
    .unwrap();
    let key = format!("zec_stack|AIR|{mat}");
    let c3 = Coatings::for_system(&s).unwrap();
    assert_eq!(c3.kind(&key), lensbench_core::coating::CoatKind::Stack);
    assert!(c3.file.mate.contains_key("N15X") && c3.file.mate.contains_key("N15"));
    let mut c4 = Coatings::for_system(&s).unwrap();
    std::fs::write(&tp, lbct(&key, wl, u[0], u[1])).unwrap();
    c4.load_file(&tp).unwrap();
    assert_eq!(c4.kind(&key), lensbench_core::coating::CoatKind::Measured);
    std::fs::write(
        dir.join("ZEC_STACK.lbct"),
        lbct(&format!("ZEC_STACK|AIR|{mat}"), wl, v[0], v[1]),
    )
    .unwrap();
    let c5 = Coatings::for_system(&s).unwrap();
    assert_eq!(c5.kind(&key), lensbench_core::coating::CoatKind::Measured);
    assert!(c5.auto[0].1.ends_with("ZEC_STACK.lbct"));
    // 膜ファイルのない系は、どこも探さない
    s.edit_raw(|p| {
        p.coating_file = None;
        Ok(())
    })
    .unwrap();
    assert!(Coatings::for_system(&s).unwrap().auto.is_empty());
    std::fs::remove_dir_all(&dir).ok();
}

/// 偏光追跡の中の追跡は、同じ点の偏光なしの追跡とビット単位で同じ（干渉縞の検出器が偏光つきのとき
/// 追跡を 1 回で済ませる根拠）
#[test]
fn polarized_trace_matches_the_plain_trace_bitwise() {
    let s = a0();
    let c = Coatings::for_system(&s).unwrap();
    let n = 9;
    let (mut px, mut py) = (Vec::new(), Vec::new());
    for i in 0..n {
        for j in 0..n {
            px.push(-1.1 + 2.2 * i as f64 / (n - 1) as f64);
            py.push(-1.1 + 2.2 * j as f64 / (n - 1) as f64);
        }
    }
    for field in [FieldSel::Norm(0.0, 0.0), FieldSel::Norm(0.3, 0.7)] {
        let t = s.try_trace(field, &px, &py, None, None, false).unwrap();
        let p = s
            .try_trace_pol(field, &px, &py, None, PolIn::new(&[X], &c).no_phase())
            .unwrap();
        assert_eq!(format!("{t:?}"), format!("{:?}", p.trace));
    }
}

/// 曲率の残った Jones の面は誤り（交点・法線が決まらない）。値をそのまま置く編集でも系を作るときに止める
#[test]
fn a_curved_jones_surface_is_an_error() {
    let mut s = load("A0");
    let img = s.image();
    let e = s
        .edit_raw(|p| {
            p.surfaces[img].set_type(SurfType::Jones);
            p.surfaces[img].c = 0.01;
            Ok(())
        })
        .unwrap_err();
    assert!(e.to_string().contains("curved surface"), "{e}");
    // 平らなら作れる
    s.edit_raw(|p| {
        p.surfaces[img].set_type(SurfType::Jones);
        p.surfaces[img].c = 0.0;
        Ok(())
    })
    .unwrap();
}

/// 区切って追う光線の終わりが無視の面でも、電場はその前の通る面の後のもの
#[test]
fn a_path_to_an_ignored_surface_keeps_the_field() {
    let mut s = a0();
    let (last, w) = (s.surfaces.len() - 2, s.primary);
    s.edit_raw(|p| {
        p.surfaces[last].ignore = true;
        Ok(())
    })
    .unwrap();
    let c = Coatings::for_system(&s).unwrap();
    let ps = s.pol_surfaces(w, &c).unwrap();
    let run = |to| {
        s.pol_ray_launch(FieldSel::Norm(0.0, 1.0), w, to, &[X], &ps)
            .unwrap()
    };
    let (a, b) = (run(last), run(last - 1));
    assert!(a.e[0].iter().all(|v| v.norm().is_finite()), "{a:?}");
    assert_eq!((a.p, a.k, &a.e), (b.p, b.k, &b.e));
}
