//! 評価関数の項の追加: 光線・OPD・近軸量・Zernike・結合効率・利用者の項の値と、解析的なヤコビアン
//! （光線・OPD）が差分と合うこと、利用者の項の差分がまとめて 1 回で評価されること。

use crate::common::root;
use lensbench_analysis::analysis::{opd, zernike, ZernKind};
use lensbench_analysis::fiber::FiberOpts;
use lensbench_core::param::Param;
use lensbench_core::{FieldSel, Result, System};
use lensbench_formats::zmx::{self, LoadOptions};
use lensbench_optim::{
    dls, DlsOpts, JacMode, ParaxQ, Problem, RayQ, Stop, Term, TermKind, UserTerm, UserTermRef,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn load(name: &str) -> System {
    zmx::load_with(
        &root().join("tests/refs").join(name).join("system.zmx"),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap()
}

fn stop_of(s: &System) -> usize {
    s.surfaces.iter().position(|d| d.stop).unwrap()
}

/// 絞りの後（解析的）と前（開始の光線が変わるので差分）の変数
fn vars(s: &System) -> Vec<String> {
    let st = stop_of(s);
    let f = s.image() - 1;
    let mut out: Vec<String> = Vec::new();
    for x in [
        format!("{}.c", st + 1),
        format!("{}.t", st + 1),
        format!("{}.dy", st + 1),
        format!("{}.tx", st + 2),
        format!("{}.t", f),
        "1.c".into(),
        "1.t".into(),
    ] {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

const SYSTEMS: [&str; 6] = ["A0", "A3", "B0", "B2", "C0", "E0"];

fn one(s: &System, kind: TermKind) -> Problem {
    let mut p = Problem::single(s.clone());
    // 列が少なくても解析的に求める（解析的な微分を確かめる）
    p.analytic_min = 0;
    p.terms.push(Term {
        side: Default::default(),
        config: 0,
        weight: 1.0,
        kind,
    });
    p
}

/// 解析的なヤコビアンが差分と合い、少なくとも 1 列は解析的に求めていること（差分の刻みを変えても変わらない列）
fn check_jac(name: &str, s: &System, kind: TermKind) {
    let pd = s.param(&format!("{}.dy", stop_of(s) + 1)).unwrap();
    let s = &s.with_params(&[(pd, 0.01)]).unwrap();
    let mut p = one(s, kind.clone());
    for v in vars(s) {
        p.add_var(&v).unwrap();
    }
    let x = p.x0().unwrap();
    let (ra, ja) = p.jacobian(&x).unwrap();
    p.fd_rel = 1e-4;
    let (_, jb) = p.jacobian(&x).unwrap();
    p.fd_rel = 1e-6;
    p.jac = JacMode::FiniteDiff;
    let (rf, jf) = p.jacobian(&x).unwrap();
    assert_eq!(ra, rf);
    let nv = p.vars.len();
    let gsc = jf.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let mut analytic = 0;
    for q in 0..nv {
        let col = |j: &[f64]| (0..ra.len()).map(|i| j[i * nv + q]).collect::<Vec<_>>();
        let (a, b, f) = (col(&ja), col(&jb), col(&jf));
        if a == b && a.iter().any(|v| *v != 0.0) {
            analytic += 1;
        }
        let sc = f.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let e = a
            .iter()
            .zip(&f)
            .fold(0.0f64, |m, (x, y)| m.max((x - y).abs()));
        assert!(
            e <= 2e-5 * sc + 1e-8 * gsc,
            "{name} {kind:?} 変数 {}: 差 {e:e} / 大きさ {sc:e}",
            vars(s)[q]
        );
    }
    // E0 は絞りが像面の 2 面前で、絞りの後の変数が方向余弦に効かない
    let dir_e0 = name == "E0"
        && matches!(
            kind,
            TermKind::Ray {
                q: RayQ::L | RayQ::M | RayQ::N,
                ..
            }
        );
    assert!(analytic > 0 || dir_e0, "{name} {kind:?}: 解析的な列がない");
}

#[test]
fn ray_and_opd_values() {
    for name in SYSTEMS {
        let s = load(name);
        let fi = s.fields.len() - 1;
        let field = FieldSel::Index(fi);
        let w = s.wavelengths.len() - 1;
        for &(px, py) in &[(0.0, 0.0), (0.3, -0.7), (0.0, 1.0)] {
            // 像面と途中の面
            for surf in [None, Some(stop_of(&s) + 1)] {
                let last = surf.unwrap_or(s.image());
                let t = s
                    .try_trace(field, &[px], &[py], Some(w), Some(last), false)
                    .unwrap();
                let r = &t.rays[0];
                for (q, v) in [
                    (RayQ::X, r.xyz[0]),
                    (RayQ::Y, r.xyz[1]),
                    (RayQ::Z, r.xyz[2]),
                    (RayQ::L, r.lmn[0]),
                    (RayQ::M, r.lmn[1]),
                    (RayQ::N, r.lmn[2]),
                ] {
                    let p = one(
                        &s,
                        TermKind::Ray {
                            field,
                            wave: Some(w),
                            px,
                            py,
                            surf,
                            q,
                            target: 0.0,
                        },
                    );
                    assert_eq!(p.term_values(&[]).unwrap()[0].value(), v, "{name} {q:?}");
                }
            }
            let o = opd(&s, field, &[px], &[py], Some(w), true).unwrap();
            let p = one(
                &s,
                TermKind::Opd {
                    field,
                    wave: Some(w),
                    px,
                    py,
                    target: 0.0,
                },
            );
            let v = p.term_values(&[]).unwrap()[0].value();
            assert!((v - o.opd[0]).abs() <= 1e-12, "{name} OPD {v} {}", o.opd[0]);
        }
    }
}

#[test]
fn ray_and_opd_jacobian() {
    for name in SYSTEMS {
        let s = load(name);
        let field = FieldSel::Index(s.fields.len() - 1);
        let qs = [
            RayQ::X,
            RayQ::Y,
            RayQ::L,
            RayQ::M,
            RayQ::N,
            RayQ::TraX,
            RayQ::TraY,
            RayQ::TraR,
        ];
        for q in qs {
            for surf in [None, Some(s.image() - 1)] {
                // 主光線との差は主波長でない波長でも（主光線は主波長）
                let wave = matches!(q, RayQ::TraX | RayQ::TraY | RayQ::TraR).then_some(0);
                check_jac(
                    name,
                    &s,
                    TermKind::Ray {
                        field,
                        wave,
                        px: 0.3,
                        py: 0.8,
                        surf,
                        q,
                        target: 0.0,
                    },
                );
            }
        }
        for wave in [None, Some(0)] {
            check_jac(
                name,
                &s,
                TermKind::Opd {
                    field,
                    wave,
                    px: 0.3,
                    py: 0.8,
                    target: 0.0,
                },
            );
        }
    }
}

#[test]
fn paraxial_zernike_coupling_values() {
    let s = load("A0");
    let d = lensbench_core::report::system_data(&s);
    for (q, v) in [
        (ParaxQ::Efl, d.effl),
        (ParaxQ::Pmag, d.pmag),
        (ParaxQ::Enpp, d.enpp),
        (ParaxQ::Epd, d.epdi),
        (ParaxQ::Expp, d.expp),
        (ParaxQ::Expd, d.expd),
        (ParaxQ::Wfno, d.wfno),
        (ParaxQ::Pwfn, d.pwfn),
        (ParaxQ::Isfn, d.isfn),
        (ParaxQ::Pimh, d.pimh),
        (ParaxQ::Totr, d.totr),
        (ParaxQ::Obsn, d.obsn),
        (ParaxQ::Isna, d.isna),
    ] {
        assert_eq!(ParaxQ::parse(q.name()).unwrap(), q);
        let p = one(
            &s,
            TermKind::Paraxial {
                q,
                wave: None,
                target: 0.0,
            },
        );
        let got = p.term_values(&[]).unwrap()[0].value();
        assert!(got == v || (got.is_nan() && v.is_nan()), "{q:?} {got} {v}");
    }
    let field = FieldSel::Index(s.fields.len() - 1);
    // 項は 37 項で当てはめた係数
    let z = zernike(&s, field, None, ZernKind::Fringe, 37, 32, false).unwrap();
    let p = one(
        &s,
        TermKind::Zernike {
            field,
            wave: None,
            kind: ZernKind::Fringe,
            term: 9,
            fit: None,
            n: 32,
            target: 0.0,
        },
    );
    assert_eq!(p.term_values(&[]).unwrap()[0].value(), z.coef[8]);
}

#[test]
fn coupling_term() {
    // 有限物体の系
    let s = ["A0", "A3", "B0", "B2", "C0", "E0"]
        .iter()
        .map(|n| load(n))
        .find(|s| !s.infinite());
    let s = s.expect("有限物体の系がない");
    let o = FiberOpts {
        grid: 31,
        ..Default::default()
    };
    let c = lensbench_analysis::fiber::fiber_coupling(&s, s.primary, &o, None).unwrap();
    let p = one(
        &s,
        TermKind::Coupling {
            wave: None,
            opts: o,
            target: 1.0,
        },
    );
    assert_eq!(p.residuals(&[]).unwrap()[0], c.eta - 1.0);
}

/// 像面の y と、評価した系の数を数える利用者の項
struct UserY {
    calls: AtomicUsize,
    systems: AtomicUsize,
    analytic: bool,
}

impl UserTerm for UserY {
    fn name(&self) -> &str {
        "y"
    }
    fn rows(&self) -> usize {
        2
    }
    fn eval(&self, systems: &[&System]) -> Result<Vec<Vec<f64>>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.systems.fetch_add(systems.len(), Ordering::SeqCst);
        systems
            .iter()
            .map(|s| {
                let t = s.try_trace(
                    FieldSel::Index(0),
                    &[0.0, 0.0],
                    &[0.5, -0.5],
                    None,
                    None,
                    false,
                )?;
                Ok(vec![t.rays[0].xyz[1], t.rays[1].xyz[1]])
            })
            .collect()
    }
    fn grad(&self, s: &System, ps: &[Param]) -> Result<Option<Vec<f64>>> {
        if !self.analytic {
            return Ok(None);
        }
        let t = s.try_trace(
            FieldSel::Index(0),
            &[0.0, 0.0],
            &[0.5, -0.5],
            None,
            None,
            true,
        )?;
        let g = s.land_grad(&t, s.primary, ps, None)?;
        let np = ps.len();
        let mut j = vec![0.0; 2 * np];
        for i in 0..2 {
            for q in 0..np {
                j[i * np + q] = g[(i * np + q) * 4 + 1];
            }
        }
        Ok(Some(j))
    }
}

#[test]
fn user_term_batches_fd() {
    let s = load("A0");
    let st = stop_of(&s);
    let specs = [format!("{}.c", st + 1), format!("{}.t", s.image() - 1)];
    for analytic in [false, true] {
        let u = Arc::new(UserY {
            calls: AtomicUsize::new(0),
            systems: AtomicUsize::new(0),
            analytic,
        });
        let mut p = one(&s, TermKind::User(UserTermRef(u.clone())));
        for v in &specs {
            p.add_var(v).unwrap();
        }
        let x = p.x0().unwrap();
        let (r, j) = p.jacobian(&x).unwrap();
        // 中心の系 1 回 + 差分の系 2×2 を 1 回で
        if analytic {
            assert_eq!(u.calls.load(Ordering::SeqCst), 1);
        } else {
            assert_eq!(u.calls.load(Ordering::SeqCst), 2);
            assert_eq!(u.systems.load(Ordering::SeqCst), 5);
        }
        // 同じ量を光線の項で
        let mut q = Problem::single(s.clone());
        q.analytic_min = 0;
        for py in [0.5, -0.5] {
            q.terms.push(Term {
                side: Default::default(),
                config: 0,
                weight: 1.0,
                kind: TermKind::Ray {
                    field: FieldSel::Index(0),
                    wave: None,
                    px: 0.0,
                    py,
                    surf: None,
                    q: RayQ::Y,
                    target: 0.0,
                },
            });
        }
        for v in &specs {
            q.add_var(v).unwrap();
        }
        let (r2, j2) = q.jacobian(&x).unwrap();
        assert_eq!(r, r2);
        for (a, b) in j.iter().zip(&j2) {
            assert!((a - b).abs() <= 1e-6 * b.abs().max(1e-3), "{a} {b}");
        }
    }
}

/// 光線の目標で焦点合わせ: 縁の光線の y を主光線の y に（ピント位置の変数 1 つ）
#[test]
fn dls_with_ray_targets() {
    let s = load("A0");
    let f = s.param(&format!("{}.t", s.image() - 1)).unwrap();
    let s0 = s
        .with_params(&[(f, s.get_param(f).unwrap() + 0.5)])
        .unwrap();
    let mut p = Problem::single(s0);
    p.add_var(&format!("{}.t", s.image() - 1)).unwrap();
    for (px, py) in [(0.0, 0.7), (0.7, 0.0)] {
        p.terms.push(Term {
            side: Default::default(),
            config: 0,
            weight: 1.0,
            kind: TermKind::Ray {
                field: FieldSel::Index(0),
                wave: None,
                px,
                py,
                surf: None,
                q: if px == 0.0 { RayQ::Y } else { RayQ::X },
                target: 0.0,
            },
        });
    }
    let r = dls(&p, &DlsOpts::default()).unwrap();
    assert!(
        r.merit < 1e-9 * r.merit0.max(1e-3),
        "{} → {}",
        r.merit0,
        r.merit
    );
}

/// 縁の光線の y（ピントずれ）。微分は 1 回目だけ差分に任せ（None）、2 回目からは失敗する利用者の項
struct FailSecondJac {
    grads: AtomicUsize,
}

impl UserTerm for FailSecondJac {
    fn name(&self) -> &str {
        "fail_second_jac"
    }
    fn rows(&self) -> usize {
        1
    }
    fn eval(&self, systems: &[&System]) -> Result<Vec<Vec<f64>>> {
        systems
            .iter()
            .map(|s| {
                let t = s.try_trace(FieldSel::Index(0), &[0.0], &[0.7], None, None, false)?;
                Ok(vec![t.rays[0].xyz[1]])
            })
            .collect()
    }
    fn grad(&self, _s: &System, _ps: &[Param]) -> Result<Option<Vec<f64>>> {
        if self.grads.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(None)
        } else {
            lensbench_core::invalid!("試しの失敗")
        }
    }
}

/// 途中のヤコビアンが失敗しても、それまでに良くなった x と評価関数・系を返す（初めの値に戻さない）
#[test]
fn ioo07_dls_keeps_best_x_when_a_later_jacobian_fails() {
    let s = load("A0");
    let f = s.param(&format!("{}.t", s.image() - 1)).unwrap();
    let s0 = s
        .with_params(&[(f, s.get_param(f).unwrap() + 0.5)])
        .unwrap();
    let u = Arc::new(FailSecondJac {
        grads: AtomicUsize::new(0),
    });
    let mut p = Problem::single(s0);
    p.jac = JacMode::Auto;
    p.add_var(&format!("{}.t", s.image() - 1)).unwrap();
    p.terms.push(Term {
        side: Default::default(),
        config: 0,
        weight: 1.0,
        kind: TermKind::User(UserTermRef(u.clone())),
    });
    let r = dls(&p, &DlsOpts::default()).unwrap();
    assert_eq!(r.stop, Stop::JacobianFailed, "{:?}", r.note);
    assert!(
        r.note.as_deref().unwrap_or("").contains("試しの失敗"),
        "{:?}",
        r.note
    );
    assert_eq!(r.iterations, 1);
    assert!(r.merit < 0.5 * r.merit0, "{} → {}", r.merit0, r.merit);
    assert_ne!(r.x, r.x0);
    // 返した評価関数は返した x のもの、系も同じ x
    assert_eq!(p.merit_of(&p.residuals(&r.x).unwrap()), r.merit);
    assert_eq!(r.systems[0].get_param(f).unwrap(), r.x[0]);
}

#[test]
fn centroid_value_and_jacobian() {
    for name in SYSTEMS {
        let s = load(name);
        // x・y とも対称で 0 にならない視野（0 の向きは差分が追跡の誤差だけになる）
        let field = FieldSel::Norm(0.6, 0.8);
        // 値: スポットの項と同じ光線（ガウス求積の瞳の点）の像面の位置の、重みつきの平均
        let w = s.primary;
        let (px, py, wt) = lensbench_analysis::analysis::pupil_gauss(3, None);
        let t = s.try_trace(field, &px, &py, Some(w), None, false).unwrap();
        let (mut sw, mut sx, mut sy) = (0.0, 0.0, 0.0);
        for (i, a) in wt.iter().enumerate() {
            if t.ok(i) {
                sw += a;
                sx += a * t.rays[i].xyz[0];
                sy += a * t.rays[i].xyz[1];
            }
        }
        for (y, v) in [(false, sx / sw), (true, sy / sw)] {
            let kind = TermKind::Centroid {
                field,
                wave: Some(w),
                rings: 3,
                y,
                target: 0.25,
            };
            let p = one(&s, kind.clone());
            let got = p.term_values(&[]).unwrap()[0].value();
            assert!((got - v).abs() <= 1e-12, "{name} y={y}: {got} {v}");
            check_jac(name, &s, kind);
            check_jac(
                name,
                &s,
                TermKind::Centroid {
                    field,
                    wave: None,
                    rings: 3,
                    y,
                    target: 0.0,
                },
            );
        }
    }
}

/// 項の値の意味: 目標のある項は量そのもの、ない項は RMS
#[test]
fn term_value_kinds() {
    use lensbench_analysis::sweep::RmsRef;
    use lensbench_optim::TermValue;
    let s = load("A0");
    let mut p = one(
        &s,
        TermKind::Spot {
            field: FieldSel::Index(0),
            wave: None,
            rings: 3,
            reference: RmsRef::Centroid,
            quad: Default::default(),
            axis: Default::default(),
        },
    );
    p.terms.push(Term {
        side: Default::default(),
        config: 0,
        weight: 1.0,
        kind: TermKind::Paraxial {
            q: ParaxQ::Efl,
            wave: None,
            target: 1.0,
        },
    });
    let tv = p.term_values(&[]).unwrap();
    assert!(matches!(tv[0], TermValue::Rms(v) if v > 0.0));
    assert_eq!(tv[1], TermValue::Quantity(s.paraxial().efl));
    assert_eq!((tv[0].kind_name(), tv[1].kind_name()), ("rms", "quantity"));
    let (_, tv2) = p.merit_and_terms(&[]).unwrap();
    assert_eq!(tv, tv2);
}

/// 止まった光線（面に届かない）: 既定は評価できない誤り、stopped_as_vignetted ではけられた光線と同じく除いて
/// 評価し、数を ray_counts で出す
#[test]
fn stopped_rays_as_vignetted() {
    use lensbench_analysis::sweep::RmsRef;
    use lensbench_core::param::Kind;
    let s0 = load("A0");
    // 1 面の曲率半径を、その面での近軸のマージナル光線の高さの 0.8 倍に: 瞳の縁の光線は面に当たらない
    let y1 = s0.paraxial().marginal.0[1].abs();
    assert!(y1 > 0.0);
    let s = s0
        .with_params(&[(Param::new(1, Kind::Curv), 1.0 / (0.8 * y1))])
        .unwrap();
    let spot = TermKind::Spot {
        field: FieldSel::Index(0),
        wave: None,
        rings: 6,
        reference: RmsRef::Centroid,
        quad: Default::default(),
        axis: Default::default(),
    };
    let mut p = one(&s, spot.clone());
    assert!(p.merit(&[]).is_err());
    let c = p.ray_counts(&[]).unwrap()[0].unwrap();
    assert!(c.stopped > 0 && c.stopped < c.total, "{c:?}");
    p.stopped_as_vignetted = true;
    let m = p.merit(&[]).unwrap();
    assert!(m.is_finite() && m > 0.0);
    // 止まった光線のない系では、どちらでも同じ値
    let mut q = one(&s0, spot);
    let a = q.merit(&[]).unwrap();
    q.stopped_as_vignetted = true;
    assert_eq!(a, q.merit(&[]).unwrap());
    assert_eq!(q.ray_counts(&[]).unwrap()[0].unwrap().stopped, 0);
    // ヤコビアンも求まる
    p.add_var(&format!("{}.t", s.image() - 1)).unwrap();
    let (r, j) = p.jacobian(&[s.surfaces[s.image() - 1].t]).unwrap();
    assert_eq!(r.len(), j.len());
    assert!(j.iter().all(|v| v.is_finite()));
}

/// 試しの一歩の評価の途中で中断を頼まれた: 3 回目の評価（最初の残差・差分の後の試しの一歩）で印を倒して中断の誤りを返す
#[derive(Debug)]
struct CancelOnTrial {
    calls: AtomicUsize,
    token: lensbench_core::par::CancelToken,
}

impl UserTerm for CancelOnTrial {
    fn name(&self) -> &str {
        "cancel_on_trial"
    }
    fn rows(&self) -> usize {
        1
    }
    fn eval(&self, systems: &[&System]) -> Result<Vec<Vec<f64>>> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 2 {
            self.token.cancel();
            return Err(lensbench_core::Error::Cancelled);
        }
        systems
            .iter()
            .map(|s| {
                let t = s.try_trace(FieldSel::Index(0), &[0.0], &[0.7], None, None, false)?;
                Ok(vec![t.rays[0].xyz[1]])
            })
            .collect()
    }
}

/// 試しの一歩の中断は no_progress でなく cancelled で、x は初めの値のまま
#[test]
fn cancel_during_trial_step_is_cancelled() {
    let s = load("A0");
    let f = s.param(&format!("{}.t", s.image() - 1)).unwrap();
    let s0 = s
        .with_params(&[(f, s.get_param(f).unwrap() + 0.5)])
        .unwrap();
    let token = lensbench_core::par::CancelToken::new();
    let u = Arc::new(CancelOnTrial {
        calls: AtomicUsize::new(0),
        token: token.clone(),
    });
    let mut p = Problem::single(s0);
    p.add_var(&format!("{}.t", s.image() - 1)).unwrap();
    p.terms.push(Term {
        side: Default::default(),
        config: 0,
        weight: 1.0,
        kind: TermKind::User(UserTermRef(u.clone())),
    });
    let r =
        lensbench_core::par::with_cancel(Some(&token), || dls(&p, &DlsOpts::default())).unwrap();
    assert_eq!(r.stop, Stop::Cancelled);
    assert_eq!(r.x, r.x0);
    assert_eq!(u.calls.load(Ordering::SeqCst), 3);
}

/// 厚みの項は面 surf から to までの中心の厚みの和 − 目標。範囲の外は誤り
#[test]
fn thickness_term() {
    let s = load("A0");
    let want: f64 = s.surfaces[2..=4].iter().map(|f| f.t).sum();
    let p = one(
        &s,
        TermKind::Thickness {
            surf: 2,
            to: 4,
            target: 1.0,
            edge: None,
            clear: false,
            axis: Default::default(),
            each: None,
        },
    );
    assert_eq!(p.term_values(&[]).unwrap()[0].value(), want);
    let bad = one(
        &s,
        TermKind::Thickness {
            surf: 2,
            to: s.image(),
            target: 0.0,
            edge: None,
            clear: false,
            axis: Default::default(),
            each: None,
        },
    );
    assert!(bad.check().is_err());
}

/// 体積の項: 平らな面の要素は半径の大きい方の円柱。包む厚み（surface の total）は平らなら中心の厚み、凹の前の面は縁の
/// 矢高だけ厚い
#[test]
fn volume_and_total_terms() {
    let s0 = load("A0");
    let curv = |c1: f64| {
        let p1 = s0.param("1.c").unwrap();
        let p2 = s0.param("2.c").unwrap();
        s0.with_params(&[(p1, c1), (p2, 0.0)]).unwrap()
    };
    let value = |s: &System, kind: TermKind| one(s, kind).term_values(&[]).unwrap()[0].value();
    let vol = |s: &System| {
        value(
            s,
            TermKind::Volume {
                surf: 1,
                to: 1,
                mass: false,
                clear: true,
                cylinder: false,
                target: 0.0,
            },
        )
    };
    let total = |s: &System, x: f64, y: f64| {
        value(
            s,
            TermKind::Surface {
                surf: 1,
                q: lensbench_optim::SurfQ::Total,
                x,
                y,
                wave: None,
                target: 0.0,
            },
        )
    };
    let s = curv(0.0);
    let (a, b) = (&s.surfaces[1], &s.surfaces[2]);
    let r = a.semi.max(b.semi);
    let want = std::f64::consts::PI * r * r * a.t / 1000.0;
    assert!((vol(&s) - want).abs() < 1e-12 * want, "{} {want}", vol(&s));
    assert_eq!(total(&s, 0.0, 0.0), a.t);
    // 凸の前の面は包む厚みを変えない。凹の前の面は縁の矢高の分だけ厚い（向きによらない）
    let s = curv(0.02);
    assert!((total(&s, -1.0, 0.0) - s.surfaces[1].t).abs() < 1e-12);
    let s = curv(-0.02);
    let h = s.surfaces[1].semi;
    let sag = -0.02 * h * h / (1.0 + (1.0 - 0.0004 * h * h).sqrt());
    assert!((total(&s, 1.0, 0.0) - (s.surfaces[1].t - sag)).abs() < 1e-12);
    // 凹の前の面の分だけ体積は増える（縁の外は縁の高さのまま平ら）
    assert!(vol(&s) > want);
}

/// 平面に当てはめた最適球は曲率 0・半径 0（パラメータ `r` と同じく平面の半径は 0。丸めの残りの曲率から大きな半径を出さない）
#[test]
fn bfs_of_plane() {
    use lensbench_optim::{BfsData, ShapeQ};
    for name in SYSTEMS {
        let s = load(name);
        let Some(j) = (1..s.image()).find(|&j| s.surfaces[j].c == 0.0 && s.surfaces[j].semi > 0.0)
        else {
            continue;
        };
        for (data, want) in [(BfsData::Curv, 0.0), (BfsData::Radius, 0.0)] {
            let p = one(
                &s,
                TermKind::Shape {
                    surf: j,
                    q: ShapeQ::Bfs {
                        data,
                        rmin: 0.0,
                        rmax: 0.0,
                    },
                    target: 0.0,
                },
            );
            let v = p.term_values(&[]).unwrap()[0].value();
            assert_eq!(v, want, "{name} surface {j} {data:?}");
        }
        return;
    }
    panic!("no plane surface in the test systems");
}

/// 微分が NaN になる項（grad が NaN を返す）
struct NanGrad;

impl UserTerm for NanGrad {
    fn name(&self) -> &str {
        "nan_grad"
    }
    fn rows(&self) -> usize {
        1
    }
    fn eval(&self, systems: &[&System]) -> Result<Vec<Vec<f64>>> {
        systems
            .iter()
            .map(|s| {
                let t = s.try_trace(FieldSel::Index(0), &[0.0], &[0.7], None, None, false)?;
                Ok(vec![t.rays[0].xyz[1]])
            })
            .collect()
    }
    fn grad(&self, _s: &System, ps: &[Param]) -> Result<Option<Vec<f64>>> {
        Ok(Some(vec![f64::NAN; ps.len()]))
    }
}

/// 解析の微分が有限でない変数は差分で求める（前は、効かない変数とみなして動かさなかった）
#[test]
fn a_nan_derivative_falls_back_to_differences() {
    let s = load("A0");
    let name = format!("{}.t", s.image() - 1);
    let f = s.param(&name).unwrap();
    let s0 = s
        .with_params(&[(f, s.get_param(f).unwrap() + 0.5)])
        .unwrap();
    let mut p = Problem::single(s0);
    p.add_var(&name).unwrap();
    p.terms.push(Term {
        side: Default::default(),
        config: 0,
        weight: 1.0,
        kind: TermKind::User(UserTermRef(Arc::new(NanGrad))),
    });
    let r = dls(&p, &DlsOpts::default()).unwrap();
    assert!(r.inactive.is_empty(), "{:?}", r.inactive);
    assert!(r.merit < 1e-6 * r.merit0, "{} {}", r.merit0, r.merit);
}

/// 円形の開口のある面の縁の厚みと体積: 中心の合った開口は開口の半径で面を終わらせ、球の半径より大きい開口は面のある所
/// （球の半径）で終わらせる。偏心した開口は縁とみない
#[test]
fn edge_and_volume_end_at_a_centred_aperture() {
    use lensbench_core::surface::Aperture;
    let values = |ap: Option<(f64, f64)>| {
        let mut rx = load("A0").into_prescription();
        if let Some((max, dx)) = ap {
            rx.surfaces[1].ap = Aperture::Circular {
                min: 0.0,
                max,
                dx,
                dy: 0.0,
                hdx: 0.0,
                hdy: 0.0,
            };
        }
        let s = rx.build_raw().unwrap();
        let edge = TermKind::Thickness {
            surf: 1,
            to: 1,
            target: 0.0,
            edge: Some(1.0),
            clear: false,
            axis: Default::default(),
            each: None,
        };
        let volume = TermKind::Volume {
            surf: 1,
            to: 1,
            mass: false,
            clear: true,
            cylinder: false,
            target: 0.0,
        };
        let [e, v] = [edge, volume].map(|k| one(&s, k).term_values(&[]).unwrap()[0].value());
        (e, v, s)
    };
    let (plain, volume, s) = values(None);
    let sag = |r: f64| s.surfaces[1].nominal().sag(0.0, r).0;
    let semi = s.surfaces[1].semi;
    for max in [5.0, 12.0] {
        let e = values(Some((max, 0.0))).0;
        assert!(
            (e - (plain + sag(semi) - sag(max))).abs() < 1e-12,
            "{max} {e}"
        );
    }
    let radius = 1.0 / s.surfaces[1].c;
    for max in [radius * 1.1, 1000.0] {
        let (e, v, _) = values(Some((max, 0.0)));
        assert!(
            (e - (plain + sag(semi) - radius)).abs() < 1e-11,
            "{max} {e}"
        );
        assert!(v.is_finite(), "{max}");
    }
    let (e, v, _) = values(Some((4.0, 5.0)));
    assert_eq!((e, v), (plain, volume));
}
