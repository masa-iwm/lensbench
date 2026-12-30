//! 像側がほぼテレセントリックな（射出瞳がとても遠い）系の、波面の項の解析的な微分

use crate::common::root;
use lensbench_analysis::sweep::RmsRef;
use lensbench_core::{FieldSel, System};
use lensbench_optim::{JacMode, Problem, Term, TermKind};
use lensbench_project::{expand, Env, ExpandOpts, Project};

const VARS: [&str; 5] = ["L:0.c", "L:1.c", "L:0.t", "d.t", "z.t"];

/// 絞りから前側焦点の近くまで d 離した単レンズ
fn system(d: f64) -> System {
    lens(60.0, d, "")
}

/// 前の面の半径 r の単レンズ。後ろに plates を置く
fn lens(r: f64, d: f64, plates: &str) -> System {
    let p = format!(
        r#"{{"wavelengths": [{{"um": 0.55}}], "glass_catalogs": ["SCHOTT"], "aperture": {{"type": "epd", "value": 10}},
        "fields": {{"type": "angle", "points": [[1, 3]]}}, "blocks": [{{"type": "stop", "id": "st"}}, {{"type": "air", "id": "d", "t": {d:?}}},
        {{"type": "lens", "id": "L", "source": {{"surfaces": [{{"radius": {r:?}, "t": 5, "medium": "N-BK7"}}, {{"radius": -50}}]}}}},{plates}
        {{"type": "air", "id": "z", "t": 50}}]}}"#
    );
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    expand(
        &Project::from_json(&p).unwrap(),
        &env,
        &ExpandOpts::default(),
    )
    .unwrap()
    .system
}

/// 射出瞳が 1e5〜1e8 mm（像の前・後ろ）でも、解析的な微分が差分と合う。射出瞳までの分を残すと桁が落ち、射出瞳の位置を
/// そのまま差分で微分すると無限遠をまたぐ。1e9 mm の近くは、差分の刻みの中で値の参照が球から平面へ替わるので比べない
#[test]
fn wavefront_derivatives_match_fd_with_a_far_exit_pupil() {
    // 射出瞳の位置の逆数が 0 になる d を割線法で
    let inv = |d: f64| 1.0 / system(d).exit_pupil();
    let (mut prev, mut zero) = (40.0, 60.0);
    for _ in 0..20 {
        let (a, b) = (inv(prev), inv(zero));
        if a == b || (zero - prev).abs() < 1e-9 {
            break;
        }
        (prev, zero) = (zero, zero - b * (zero - prev) / (b - a));
    }
    let slope = (inv(zero + 1e-2) - inv(zero - 1e-2)) / 2e-2;
    for want in [1e5, -1e5, 1e6, -1e6, 1e7, -1e7, 1e8, -1e8] {
        let s = system(zero + 1.0 / (want * slope));
        let e = s.exit_pupil();
        assert!((e / want - 1.0).abs() < 0.2, "{e:e} {want:e}");
        let field = FieldSel::Index(0);
        for kind in [
            TermKind::Opd {
                field,
                wave: None,
                px: 0.3,
                py: 0.7,
                target: 0.0,
            },
            TermKind::Wavefront {
                field,
                wave: None,
                rings: 3,
                reference: RmsRef::Centroid,
                quad: Default::default(),
            },
        ] {
            let mut p = Problem::single(s.clone());
            p.analytic_min = 0;
            for v in VARS {
                p.add_var(v).unwrap();
            }
            p.terms.push(Term {
                side: Default::default(),
                config: 0,
                weight: 1.0,
                kind: kind.clone(),
            });
            let x = p.x0().unwrap();
            let (_, ja) = p.jacobian(&x).unwrap();
            p.jac = JacMode::FiniteDiff;
            let (_, jf) = p.jacobian(&x).unwrap();
            assert_ne!(ja, jf, "解析的に求めていない");
            for (q, v) in VARS.iter().enumerate() {
                let col = |j: &[f64]| -> Vec<f64> {
                    j.iter().skip(q).step_by(VARS.len()).copied().collect()
                };
                let (a, f) = (col(&ja), col(&jf));
                let size = f.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                let e = (a.iter().zip(&f)).fold(0.0f64, |m, (x, y)| m.max((x - y).abs()));
                assert!(
                    e <= 2e-5 * size,
                    "射出瞳 {want:e} {kind:?} {v}: 差 {e:e} / 大きさ {size:e}"
                );
            }
        }
    }
}

/// 射出瞳がちょうど無限遠でも、変数の多い（光線の微分をまとめて求める）ときの微分が数になり、差分に落ちない
#[test]
fn many_wavefront_derivatives_stay_analytic_with_an_exit_pupil_at_infinity() {
    let plates: String = (0..3)
        .map(|i| {
            format!(
                r#"{{"type": "air", "id": "g{i}", "t": 2}}, {{"type": "lens", "id": "P{i}", "source": {{"surfaces": [{{"radius": 0, "t": 3, "medium": "N-BK7"}}, {{"radius": 0}}]}}}},"#
            )
        })
        .collect();
    // 二分法で射出瞳が前後する d まで詰め、近くの値の中からちょうど無限遠になる系を探す（曲率によっては 0 をまたぐだけ）
    let exact = |r: f64| -> Option<(System, System)> {
        let inv = |d: f64| 1.0 / lens(r, d, &plates).exit_pupil();
        let (mut a, mut b) = (20.0f64, 80.0f64);
        let left = inv(a) > 0.0;
        while b.to_bits() - a.to_bits() > 8 {
            let m = 0.5 * (a + b);
            if (inv(m) > 0.0) == left {
                a = m;
            } else {
                b = m;
            }
        }
        let s = (a.to_bits() - 8..=b.to_bits() + 8)
            .map(|k| lens(r, f64::from_bits(k), &plates))
            .find(|s| s.exit_pupil().is_infinite())?;
        // 射出瞳が 1e8 mm ほどの、ほとんど同じ系
        let slope = (inv(a + 1e-2) - inv(a - 1e-2)) / 2e-2;
        Some((s, lens(r, a + 1e-8 / slope, &plates)))
    };
    let (s, far) = (60..100).find_map(|r| exact(r as f64)).unwrap();
    let e = far.exit_pupil().abs();
    assert!(e > 1e7 && e < 1e9, "{e:e}");
    let vars = [
        "L:0.c", "L:1.c", "L:0.t", "d.t", "z.t", "P0:0.c", "P0:1.c", "P1:0.c", "P1:1.c", "P2:0.c",
        "P2:1.c", "P0:0.t", "P1:0.t", "P2:0.t",
    ];
    let problem = |s: System| {
        let mut p = Problem::single(s);
        p.analytic_min = 0;
        for v in vars {
            p.add_var(v).unwrap();
        }
        p.terms.push(Term {
            side: Default::default(),
            config: 0,
            weight: 1.0,
            kind: TermKind::Wavefront {
                field: FieldSel::Index(0),
                wave: None,
                rings: 3,
                reference: RmsRef::Centroid,
                quad: Default::default(),
            },
        });
        p
    };
    let jac = |p: &Problem| p.jacobian(&p.x0().unwrap()).unwrap().1;
    let mut p = problem(s);
    let ja = jac(&p);
    p.jac = JacMode::FiniteDiff;
    assert_ne!(ja, jac(&p), "解析的に求めていない");
    // 差分は刻みの中で値の参照が平面と球の間で替わって粗いので、射出瞳が有限の系（上の試験で差分と合う）と比べる
    let jf = jac(&problem(far));
    let size = jf.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let e = (ja.iter().zip(&jf)).fold(0.0f64, |m, (x, y)| m.max((x - y).abs()));
    assert!(e <= 1e-5 * size, "差 {e:e} / 大きさ {size:e}");
}
