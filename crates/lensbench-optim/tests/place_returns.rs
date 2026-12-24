//! 傾けた玉・群の中の厚みの列: 後ろの要素が一緒に動く分も解析的な微分に入り、差分と合う

use crate::common::root;
use lensbench_analysis::sweep::RmsRef;
use lensbench_core::{FieldSel, System};
use lensbench_optim::{JacMode, Problem, Term, TermKind};
use lensbench_project::{expand, Env, ExpandOpts, Project};

/// 傾けた玉を入れた傾けた群。back なら後ろのミラーで往復
fn system(back: bool) -> System {
    let mirror = if back {
        r#", {"type": "mirror", "id": "M", "back": true, "surface": {"radius": -200, "semi": 25}}, {"type": "air", "id": "z", "t": 30}"#
    } else {
        ""
    };
    let lens = |id: &str, more: &str| {
        format!(
            r#"{{"type": "lens", "id": "{id}"{more}, "source": {{"surfaces": [{{"radius": 60, "semi": 12, "t": 4, "medium": "N-BK7"}}, {{"radius": -60, "semi": 12}}]}}}}"#
        )
    };
    let p = format!(
        r#"{{"wavelengths": [{{"um": 0.55}}], "glass_catalogs": ["SCHOTT"], "aperture": {{"type": "epd", "value": 4}},
        "fields": {{"type": "angle", "points": [[1, 2]]}}, "blocks": [{{"type": "stop", "id": "st", "semi": 3}}, {{"type": "air", "t": 5}},
        {{"type": "group", "id": "H", "tilt": [3, -2, 10], "decenter": [0.3, -0.2], "blocks": [{q}, {{"type": "air", "id": "h", "t": 6}}, {l}, {{"type": "air", "id": "h2", "t": 3}}, {n}]}},
        {{"type": "air", "id": "a9", "t": 20}}, {k}, {{"type": "air", "id": "a8", "t": 25}}{mirror}]}}"#,
        q = lens("Q", ""),
        l = lens("L", r#", "tilt": [8, 5, 0]"#),
        n = lens("N", ""),
        k = lens("K", ""),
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

#[test]
fn thickness_columns_inside_a_tilted_block_match_fd() {
    for (back, vars) in [
        (
            false,
            &["Q:0.t", "h.t", "L:0.t", "h2.t", "N:0.t", "a9.t", "K:0.c"][..],
        ),
        (true, &["h.t", "h2.t", "a9.t"]),
    ] {
        let field = FieldSel::Index(0);
        let (rings, quad, reference) = (3, Default::default(), RmsRef::Chief);
        for kind in [
            TermKind::Spot {
                field,
                wave: None,
                rings,
                reference,
                quad,
                axis: Default::default(),
            },
            TermKind::Wavefront {
                field,
                wave: None,
                rings,
                reference,
                quad,
            },
        ] {
            let mut s = system(back);
            // OPD の基準は「無限遠」（傾けた系の射出瞳は実光線の外挿で求めるので揺れがあり、差分では比べられない）
            s.edit_raw(|rx| {
                rx.ropd = 1;
                Ok(())
            })
            .unwrap();
            let mut p = Problem::single(s);
            p.analytic_min = 0;
            for v in vars {
                p.add_var(v).unwrap();
            }
            p.terms.push(Term {
                side: Default::default(),
                config: 0,
                weight: 1.0,
                kind: kind.clone(),
            });
            let x = p.x0().unwrap();
            let (ra, ja) = p.jacobian(&x).unwrap();
            p.jac = JacMode::FiniteDiff;
            let (rf, jf) = p.jacobian(&x).unwrap();
            assert_eq!(ra, rf);
            assert_ne!(ja, jf, "解析的に求めていない");
            let nv = vars.len();
            for (q, v) in vars.iter().enumerate() {
                let col =
                    |j: &[f64]| -> Vec<f64> { j.iter().skip(q).step_by(nv).copied().collect() };
                let (a, f) = (col(&ja), col(&jf));
                let size = f.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                let e = (a.iter().zip(&f)).fold(0.0f64, |m, (x, y)| m.max((x - y).abs()));
                assert!(
                    e <= 2e-5 * size,
                    "back {back} {kind:?} {v}: 差 {e:e} / 大きさ {size:e}"
                );
            }
        }
    }
}
