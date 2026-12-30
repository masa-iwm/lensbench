//! どの面を非球面にするかの探索（Find Best Asphere 相当）と、断面の局所の曲率の項

use crate::global::load;
use lensbench_analysis::sweep::RmsRef;
use lensbench_optim::{
    best_asphere, dls, AsphereOpts, CurvData, DefaultMerit, DlsOpts, Problem, ShapeQ, Term,
    TermKind,
};

/// A0（トリプレット）の曲率 6 つを変数にして RMS スポットで最適化した問題と、その値
fn triplet() -> (Problem, Vec<f64>) {
    let s = load("A0");
    let mut q = Problem::single(s);
    q.add_default(DefaultMerit::Spot, 3, RmsRef::Centroid);
    for n in ["1.c", "2.c", "3.c", "4.c", "6.c", "7.c"] {
        q.add_var(n).unwrap();
    }
    let d = dls(&q, &DlsOpts::default()).unwrap();
    (q, d.x)
}

#[test]
fn best_asphere_ranks_surfaces() {
    let (q, x) = triplet();
    let o = AsphereOpts {
        terms: 1,
        ..Default::default()
    };
    let r = best_asphere(&q, &x, &o).unwrap();
    // 自動の候補は屈折する 6 面（絞りの面 5 は空気の中なので除く）
    assert_eq!(r.surfaces, vec![1, 2, 3, 4, 6, 7]);
    assert_eq!(r.tries.len(), 6 * 2);
    // どの (面, 段) も球面のままより悪くならない（今の値から始めて、足した変数が 0 の点は今の解）
    for t in &r.tries {
        assert!(t.merit <= r.base_merit * (1.0 + 1e-9), "{t:?}");
        assert_eq!(t.x.len(), 6);
    }
    // 良い順（段を上げても局所の最適化の行き先が変わるので、良くなるとは限らない）
    assert!(r.tries.windows(2).all(|w| w[0].merit <= w[1].merit));
    let best = &r.tries[0];
    assert!(
        best.merit < 0.9 * r.base_merit,
        "{} {}",
        best.merit,
        r.base_merit
    );
    assert_eq!(
        best.added.iter().map(|a| a.0.clone()).collect::<Vec<_>>(),
        (0..=best.level)
            .map(|l| if l == 0 {
                format!("{}.k", best.surface)
            } else {
                format!("{}.a{}", best.surface, 2 * l + 2)
            })
            .collect::<Vec<_>>()
    );
    let per = r.best_per_surface();
    assert_eq!(per.len(), 6);
    assert_eq!(per[0].surface, best.surface);
    // 実測: 球面のまま 12.45 µm、r⁶ まで（terms 2）なら面 1 が 9.43 µm で最良、続いて面 3・7・2・6・4
    // 並列の数によらない
    let o1 = AsphereOpts {
        surfaces: vec![1, 3],
        ..o.clone()
    };
    let r = best_asphere(&q, &x, &o1).unwrap();
    let r1 = lensbench_core::par::with_threads(Some(1), || best_asphere(&q, &x, &o1)).unwrap();
    let k = |r: &lensbench_optim::AsphereResult| {
        r.tries
            .iter()
            .map(|t| (t.surface, t.level, t.merit))
            .collect::<Vec<_>>()
    };
    assert_eq!(k(&r), k(&r1));
    // 係数だけ（円錐係数なし）・面を選ぶ・誤り
    let o2 = AsphereOpts {
        surfaces: vec![1, 7],
        terms: 1,
        conic: false,
        ..Default::default()
    };
    let r2 = best_asphere(&q, &x, &o2).unwrap();
    assert_eq!(r2.tries.len(), 2);
    assert!(r2.tries.iter().all(|t| t.level == 1 && t.added.len() == 1));
    for bad in [
        AsphereOpts {
            terms: 0,
            ..Default::default()
        },
        AsphereOpts {
            terms: 8,
            ..Default::default()
        },
        AsphereOpts {
            surfaces: vec![0],
            ..Default::default()
        },
        AsphereOpts {
            surfaces: vec![9],
            ..Default::default()
        },
    ] {
        assert!(best_asphere(&q, &x, &bad).is_err());
    }
}

/// stopped_as_vignetted でも、球面のままで止まる光線が無ければ、試しの解は止まる光線なしで同じ評価関数になる（OpticStudio との
/// 比べで、面 2 に大きな円錐係数を付けて光線を面に届かなくし、けられたとみなして評価関数を下げる偽の解が出た。その系は
/// OS で保存した start.zmx で、ここでは同じ極小の近くから回して確かめる）
#[test]
fn best_asphere_does_not_drop_rays() {
    let (mut q, _) = triplet();
    q.stopped_as_vignetted = true;
    // OpticStudio の局所の最適化の解の曲率
    let x = [
        0.037826940,
        -0.006275190,
        -0.044273202,
        0.040237863,
        0.005497038,
        -0.051455740,
    ];
    let o = AsphereOpts {
        surfaces: vec![2],
        terms: 2,
        ..Default::default()
    };
    let r = best_asphere(&q, &x, &o).unwrap();
    for t in &r.tries {
        let mut s = q.systems(&t.x).unwrap().remove(0);
        s.set_surface_type(2, lensbench_core::surface::SurfType::EvenAsph)
            .unwrap();
        let mut p = Problem::single(s);
        p.add_default(DefaultMerit::Spot, 3, RmsRef::Centroid);
        for (n, v) in &t.added {
            let prm = p.configs[0].param(n).unwrap();
            p.configs[0].set_param(prm, *v).unwrap();
        }
        let m = p.merit(&[]).unwrap_or(f64::NAN);
        assert!((m - t.merit).abs() <= 1e-9 * t.merit, "{t:?} {m}");
    }
}

/// 局所の曲率: 球面は 1/R で一定、変曲点のある非球面は inflection が負
#[test]
fn local_curvature_term() {
    let s = load("A0");
    let j = 1;
    let c = s.surfaces[j].c;
    let val = |s: &lensbench_core::System, data: CurvData| -> f64 {
        let mut q = Problem::single(s.clone());
        q.terms.push(Term {
            side: Default::default(),
            config: 0,
            weight: 1.0,
            kind: TermKind::Shape {
                surf: j,
                q: ShapeQ::Curv {
                    data,
                    rmin: 0.0,
                    rmax: 0.0,
                },
                target: 0.0,
            },
        });
        q.residuals(&[]).unwrap()[0]
    };
    for d in [CurvData::Min, CurvData::Max] {
        assert!(
            (val(&s, d) - c).abs() < 1e-6 * c.abs(),
            "{d:?} {} {c}",
            val(&s, d)
        );
    }
    assert!((val(&s, CurvData::Inflection) - c.abs()).abs() < 1e-6 * c.abs());
    // r⁴ の係数で縁の曲率を逆にする: 変曲点ができる
    let mut a = s.clone();
    a.set_surface_type(j, lensbench_core::surface::SurfType::EvenAsph)
        .unwrap();
    let semi = a.surfaces[j].semi;
    // z ≈ c r²/2 + a4 r⁴、κ ≈ c + 12 a4 r²。縁で κ = −c にする
    let a4 = -2.0 * c / (12.0 * semi * semi);
    let p = a.param(&format!("{j}.a4")).unwrap();
    a = a.with_params(&[(p, a4)]).unwrap();
    assert!(val(&a, CurvData::Inflection) < 0.0);
    assert!(val(&a, CurvData::Min) * val(&a, CurvData::Max) < 0.0);
}

/// Binary 1 の x²・y² の位相の係数を変数にすると、平行光を距離 L の像面に集める値（Φ = −π ρ²/(λL) の 2 次の係数）になる。
/// 溝の密度は、回折した光線の向きの目標から決まる
#[test]
fn diffraction_values_are_variables() {
    use lensbench_core::param::Kind;
    use lensbench_core::pickup::Pickup;
    use lensbench_core::System;
    use lensbench_formats::zmx;
    let (wl, l) = (0.8, 500.0);
    let sys = |face: &str| -> System {
        let image = 2 + face.matches("SURF").count();
        let t = format!(
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 2\nFTYP 0 0 1 1 0 0 0\nYFLN 0\nFWGN 1\n\
             WAVM 1 {wl} 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
             SURF 1\n  STOP\n{face}  CURV 0.0\n  DISZ {l}\nSURF {image}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        );
        zmx::build(
            &zmx::parse_text(&t).unwrap(),
            &Default::default(),
            &[],
            None,
        )
        .unwrap()
    };
    let s = sys("  TYPE BINARY_1\n  PARM 0 1\n  XDAT 1 5 0 0\n  XDAT 2 1 0 0\n  XDAT 3 0 0 0\n");
    let mut q = Problem::single(s);
    q.add_default(DefaultMerit::Spot, 3, RmsRef::Chief);
    for n in ["1.phx2y0", "1.phx0y2"] {
        q.add_var(n).unwrap();
    }
    let r = dls(&q, &DlsOpts::default()).unwrap();
    let want = -std::f64::consts::PI / (wl * 1e-3 * l);
    for x in &r.x {
        assert!((x / want - 1.0).abs() < 1e-4, "{x} {want}");
    }
    let mut q = Problem::single(sys("  TYPE DGRATING\n  PARM 1 0.1\n  PARM 2 1\n"));
    q.add_var("1.lines").unwrap();
    q.terms.push(Term {
        side: Default::default(),
        config: 0,
        weight: 1.0,
        kind: TermKind::Ray {
            field: lensbench_core::system::FieldSel::Index(0),
            wave: Some(0),
            px: 0.0,
            py: 0.0,
            surf: None,
            q: lensbench_optim::RayQ::M,
            // sin θ = λT
            target: 0.2,
        },
    });
    let r = dls(&q, &DlsOpts::default()).unwrap();
    assert!((r.x[0] - 250.0).abs() < 1e-6, "{:?}", r.x);
    // 溝の密度（ピックアップの p1 は 本/µm）に結んだ厚さの分も、微分に入る
    let mut s = sys(
        "  TYPE DGRATING\n  PARM 1 0.1\n  PARM 2 1\n  CURV 0.0\n  DISZ 0\nSURF 2\n  TYPE STANDARD\n",
    );
    s.add_pickup(Pickup {
        from: Some(Kind::Parm(1)),
        ..Pickup::new(2, 1, Kind::Thick, 5000.0, 0.0)
    })
    .unwrap();
    let mut q = Problem::single(s);
    q.analytic_min = 0;
    q.add_var("1.lines").unwrap();
    q.terms.push(Term {
        side: Default::default(),
        config: 0,
        weight: 1.0,
        kind: TermKind::Ray {
            field: lensbench_core::system::FieldSel::Index(0),
            wave: Some(0),
            px: 0.0,
            py: 0.0,
            surf: None,
            q: lensbench_optim::RayQ::Y,
            target: 0.0,
        },
    });
    // y = L tan θ、L = 5 T、sin θ = λT（T は 本/mm、λ は mm）
    let (lam, t) = (wl * 1e-3, 100.0);
    let m: f64 = lam * t;
    let c = (1.0 - m * m).sqrt();
    let want = 5.0 * m / c + 5.0 * t * lam / (c * c * c);
    let (_, j) = q.jacobian(&[t]).unwrap();
    assert!((j[0] / want - 1.0).abs() < 1e-6, "{} {want}", j[0]);
}
