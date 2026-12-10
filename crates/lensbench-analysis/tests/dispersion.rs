//! 分散の表（dispersion）: 平行平板の群路長・GDD・TOD を、分散式（Sellmeier）と空気の式から試験の中で別に
//! 組んだ値（微分は Richardson の差分）と比べる。往復（鏡で折り返す）は片道の 2 倍

use lensbench_analysis::defs::DispersionOut;
use lensbench_analysis::{Analyses, Cx};
use lensbench_core::System;
use lensbench_formats::zmx;
use serde_json::{json, Value};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 空気 a mm、ガラス g1 を t1 mm、空気 b mm、ガラス g2 を t2 mm、空気 c mm（軸上の平行光、波長 lam）。mirror なら
/// 最後に鏡を置いて同じ道を戻る
fn plates(lam: f64, layers: &[(&str, f64)], mirror: bool) -> System {
    let mut t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 1 1 0 0 0\n\
         YFLN 0\nFWGN 1\nWAVM 1 {lam} 1\nPWAV 1\nGCAT SCHOTT OHARA\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n"
    );
    let mut k = 2;
    for (g, d) in layers {
        t += &format!("SURF {k}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ {d}\n");
        if !g.is_empty() {
            t += &format!("  GLAS {g} 0 0 0 0 0 0 0 0 0\n");
        }
        k += 1;
    }
    if mirror {
        // 鏡の後は鏡の前の媒質（最後の層）を戻り、残りの層を逆に、最後に面 1 までの 5 mm
        let n = layers.len();
        t += &format!(
            "SURF {k}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ {}\n  GLAS MIRROR 0 0 0 0 0 0 0 0 0\n",
            -layers[n - 1].1
        );
        k += 1;
        for (g, d) in layers[..n - 1].iter().rev() {
            t += &format!("SURF {k}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ {}\n", -d);
            if !g.is_empty() {
                t += &format!("  GLAS {g} 0 0 0 0 0 0 0 0 0\n");
            }
            k += 1;
        }
        t += &format!("SURF {k}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ -5\n");
        k += 1;
    }
    t += &format!("SURF {k}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n");
    let raw = zmx::parse_text(&t).unwrap();
    zmx::build(
        &raw,
        &Default::default(),
        &[root().join("tests/glass")],
        None,
    )
    .unwrap()
}

fn run(s: &System, p: Value) -> DispersionOut {
    let v = Analyses::builtin()
        .get("dispersion")
        .unwrap()
        .run_json(&Cx::new(s), &p)
        .unwrap_or_else(|e| panic!("dispersion {p}: {e}"));
    serde_json::from_value(v).unwrap()
}

/// Sellmeier（分散式 2）の B1 C1 B2 C2 B3 C3（tests/glass の AGF と同じ係数）
fn sellmeier(name: &str) -> [f64; 6] {
    match name {
        "N-BK7" => [
            1.03961212,
            6.00069867e-3,
            0.231792344,
            2.00179144e-2,
            1.01046945,
            103.560653,
        ],
        "F2" => [
            1.34533359,
            9.97743871e-3,
            0.209073176,
            4.70450767e-2,
            0.937357162,
            111.886764,
        ],
        "N-SK16" => [
            1.34317774,
            7.04687339e-3,
            0.241144399,
            2.29005e-2,
            0.994317969,
            92.7508526,
        ],
        _ => unreachable!(),
    }
}

/// 空気（15 ℃ の式を 20 ℃・1 atm に換算。lensbench と OpticStudio の式）
fn air(l: f64) -> f64 {
    let l2 = l * l;
    let n15 = 1.0
        + (6432.8 + 2949810.0 * l2 / (146.0 * l2 - 1.0) + 25540.0 * l2 / (41.0 * l2 - 1.0)) * 1e-8;
    1.0 + (n15 - 1.0) / (1.0 + 3.4785e-3 * 5.0)
}

/// 真空に対する屈折率（空気は 1 × air）
fn n_abs(g: &str, l: f64) -> f64 {
    let rel = if g.is_empty() {
        1.0
    } else {
        let c = sellmeier(g);
        let l2 = l * l;
        (1.0 + c[0] * l2 / (l2 - c[1]) + c[2] * l2 / (l2 - c[3]) + c[4] * l2 / (l2 - c[5])).sqrt()
    };
    rel * air(l)
}

/// f の 1〜3 階の微分（Richardson で 2 回外挿した中心差分）
fn derivs(f: &dyn Fn(f64) -> f64, x: f64) -> [f64; 3] {
    let d = |h: f64| {
        let (m2, m1, f0, p1, p2) = (f(x - 2.0 * h), f(x - h), f(x), f(x + h), f(x + 2.0 * h));
        [
            (p1 - m1) / (2.0 * h),
            (p1 - 2.0 * f0 + m1) / (h * h),
            (p2 - 2.0 * p1 + 2.0 * m1 - m2) / (2.0 * h * h * h),
        ]
    };
    let (a, b, c) = (d(0.02), d(0.01), d(0.005));
    std::array::from_fn(|i| {
        let ab = (4.0 * b[i] - a[i]) / 3.0;
        let bc = (4.0 * c[i] - b[i]) / 3.0;
        (16.0 * bc - ab) / 15.0
    })
}

/// 手で組んだ (群路長 [mm], GDD [fs²], TOD [fs³])
fn by_hand(lam: f64, segs: &[(&str, f64)]) -> (f64, f64, f64) {
    let p = |l: f64| segs.iter().map(|(g, d)| d * n_abs(g, l)).sum::<f64>();
    let [d1, d2, d3] = derivs(&p, lam);
    let c = 299_792_458.0;
    let l = lam * 1e-6;
    let pi = std::f64::consts::PI;
    let gdd = l.powi(3) / (2.0 * pi * c * c) * d2 * 1e9 * 1e30;
    let tod = -l.powi(4) / (4.0 * pi * pi * c * c * c) * (3.0 * d2 * 1e9 + l * d3 * 1e15) * 1e45;
    (p(lam) - lam * d1, gdd, tod)
}

fn close(a: f64, b: f64, rel: f64, what: &str) {
    assert!(
        (a - b).abs() <= rel * b.abs().max(1e-9),
        "{what}: {a} vs {b} (rel {:.2e})",
        (a - b).abs() / b.abs()
    );
}

#[test]
fn plates_match_the_dispersion_formulas() {
    for lam in [0.55, 0.8, 1.3] {
        for layers in [
            vec![("N-BK7", 10.0), ("", 20.0)],
            vec![("F2", 3.0), ("", 7.5), ("N-SK16", 12.0), ("", 4.0)],
        ] {
            let s = plates(lam, &layers, false);
            let o = run(&s, json!({}));
            // 区間: 面 1 の z = 0 → 面 2（5 mm の空気）、以下 layers
            let mut segs = vec![("", 5.0)];
            segs.extend(layers.iter().copied());
            let (pg, gdd, tod) = by_hand(lam, &segs);
            let what = format!("{lam} µm {layers:?}");
            close(o.total.group_path, pg, 1e-10, &format!("{what} group path"));
            close(o.total.gdd, gdd, 1e-6, &format!("{what} GDD"));
            close(o.total.tod, tod, 1e-4, &format!("{what} TOD"));
            let pp: f64 = segs.iter().map(|(g, d)| d * n_abs(g, lam)).sum();
            close(o.total.phase_path, pp, 1e-14, &format!("{what} phase path"));
            close(
                o.total.group_delay,
                pg / 2.997_924_58e-4,
                1e-10,
                &format!("{what} delay"),
            );
            // 区間の和が total
            let sum = |f: &dyn Fn(&lensbench_analysis::defs::DispSegment) -> f64| {
                o.segments.iter().map(f).sum::<f64>()
            };
            close(sum(&|g| g.qty.gdd), o.total.gdd, 1e-12, "sum of GDD");
            close(sum(&|g| g.qty.tod), o.total.tod, 1e-12, "sum of TOD");
            // 面 1 の z = 0 から面 1 まで（平面で 0 mm）の区間が先頭に付く
            assert_eq!(o.segments.len(), segs.len() + 1, "{what}");
            assert_eq!((o.segments[0].surface, o.segments[0].length), (1, 0.0));
            assert!(
                o.path_gdd.is_some_and(|g| g.abs() < 1e-6),
                "{what}: {:?}",
                o.path_gdd
            );
            assert!(o.warnings.is_empty(), "{what}: {:?}", o.warnings);
        }
    }
}

/// N-BK7 の 800 nm の群速度分散（文献値 44.65 fs²/mm 前後）と群屈折率（1.5263 前後）
#[test]
fn bk7_gvd_is_the_known_value() {
    let s = plates(0.8, &[("N-BK7", 1.0), ("", 0.0)], false);
    let o = run(&s, json!({}));
    let g = o.segments.iter().find(|g| g.medium == "N-BK7").unwrap();
    assert!((g.qty.gdd - 44.6).abs() < 0.3, "{g:?}");
    assert!((g.group_index - 1.5267).abs() < 1e-3, "{g:?}");
}

/// 鏡で折り返すと、群路長・GDD・TOD は片道の 2 倍
#[test]
fn round_trip_doubles() {
    let layers = [("N-BK7", 10.0), ("", 20.0)];
    let one = run(&plates(0.8, &layers, false), json!({}));
    let two = run(&plates(0.8, &layers, true), json!({}));
    close(two.total.gdd, 2.0 * one.total.gdd, 1e-12, "GDD");
    close(two.total.tod, 2.0 * one.total.tod, 1e-10, "TOD");
    close(
        two.total.group_path,
        2.0 * one.total.group_path,
        1e-12,
        "group path",
    );
}
