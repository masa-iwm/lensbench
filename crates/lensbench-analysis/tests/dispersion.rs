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

/// N-BK7 の平行平板 10 mm を、平面波が 20° で通る（0.8 µm）。tilt なら軸上の視野で板を 20° 傾け（像面に垂直に着く）、
/// そうでなければ視野 20° で板はまっすぐ（像面に 20° で着く）
fn oblique_plate(tilt: bool) -> System {
    let (yfln, plate) = if tilt {
        (
            "0",
            "SURF 2\n  TYPE COORDBRK\n  DISZ 0\n  PARM 3 20\n\
             SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n  GLAS N-BK7 0 0 0 0 0 0 0 0 0\n  DIAM 20 1\n\
             SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n  DIAM 20 1\n\
             SURF 5\n  TYPE COORDBRK\n  DISZ 5\n  PARM 3 -20\n  PARM 6 1\n\
             SURF 6\n",
        )
    } else {
        (
            "20",
            "SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n  GLAS N-BK7 0 0 0 0 0 0 0 0 0\n  DIAM 20 1\n\
             SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n  DIAM 20 1\n\
             SURF 4\n",
        )
    };
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 2\nFTYP 0 0 1 1 0 0 0\n\
         YFLN {yfln}\nFWGN 1\nWAVM 1 0.8 1\nPWAV 1\nGCAT SCHOTT OHARA\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n\
         {plate}  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    let raw = zmx::parse_text(&t).unwrap();
    zmx::build(
        &raw,
        &Default::default(),
        &[root().join("tests/glass")],
        None,
    )
    .unwrap()
}

/// 道が波長で変わる分の GDD（path_gdd）は、決まった 2 点の間の位相で測る: 平面波が斜めに平行平板を通るとき、
/// 像面の向き（光線に垂直か 20° か）によらず、板の位相 d·√(n² − (n_a sin θ)²) の 2 階微分から材料の項を引いた残り
#[test]
fn path_gdd_does_not_depend_on_the_image_tilt() {
    let lam = 0.8;
    let th = 20f64.to_radians();
    let d = 10.0;
    // 中心波長の板の中の角
    let s0 = air(lam) * th.sin();
    let n0 = n_abs("N-BK7", lam);
    let (st, ct) = (s0 / n0, (1.0 - (s0 / n0).powi(2)).sqrt());
    let p = |l: f64| {
        let s = air(l) * th.sin();
        let n = n_abs("N-BK7", l);
        s * d * st / ct + d * (n * n - s * s).sqrt() - n * d / ct
    };
    let [_, d2, _] = derivs(&p, lam);
    let c = 299_792_458.0;
    let l = lam * 1e-6;
    let want = l.powi(3) / (2.0 * std::f64::consts::PI * c * c) * d2 * 1e9 * 1e30;
    assert!((want + 0.131).abs() < 0.002, "{want}");
    for (tilt, hy) in [(false, 1.0), (true, 0.0)] {
        let out = run(&oblique_plate(tilt), json!({"hy": hy}));
        let got = out.path_gdd.expect("path_gdd");
        close(got, want, 1e-3, &format!("tilt {tilt}"));
        // 材料の項は 20° の板の中の長さ d / cos θ′ の分
        let mat = by_hand(lam, &[("N-BK7", d / ct)]).1;
        let glass: f64 = out
            .segments
            .iter()
            .filter(|g| g.medium != "AIR")
            .map(|g| g.qty.gdd)
            .sum();
        close(glass, mat, 1e-6, &format!("material, tilt {tilt}"));
    }
}

/// F2 の 30° のくさびのプリズム対（軸上の平行光、0.8 µm）: 1 つ目で曲げ、逆向きの 2 つ目で元の向きに戻す。出た光束は
/// 像面に垂直に着く
fn prism_pair(sep: f64) -> System {
    // 面を a [deg] 傾ける（傾けた面の後は軸に戻り、t は軸に沿う）
    let tilted = |k: usize, a: f64, glass: &str, t: f64| {
        let g = if glass.is_empty() {
            String::new()
        } else {
            format!("  GLAS {glass} 0 0 0 0 0 0 0 0 0\n")
        };
        format!(
            "SURF {k}\n  TYPE COORDBRK\n  DISZ 0\n  PARM 3 {a}\n\
             SURF {}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n{g}  DIAM 200 1\n\
             SURF {}\n  TYPE COORDBRK\n  DISZ {t}\n  PARM 3 {}\n  PARM 6 1\n",
            k + 1,
            k + 2,
            -a
        )
    };
    let mut t = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 2\nFTYP 0 0 1 1 0 0 0\n\
         YFLN 0\nFWGN 1\nWAVM 1 0.8 1\nPWAV 1\nGCAT SCHOTT OHARA\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n"
        .to_string();
    t += &tilted(2, 0.0, "F2", 10.0);
    t += &tilted(5, 30.0, "", sep);
    // 2 つ目の板の中の道が前へ進む厚さ（光束は 2 つ目の斜めの面の、軸から離れた所に当たる）
    t += &tilted(8, 30.0, "F2", 10.0 + 0.5 * sep);
    t += &tilted(11, 0.0, "", 20.0);
    t += "SURF 14\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = zmx::parse_text(&t).unwrap();
    zmx::build(
        &raw,
        &Default::default(),
        &[root().join("tests/glass")],
        None,
    )
    .unwrap()
}

/// プリズム対の path_gdd（出た光束が像面に垂直に着く系）は、着く点のずれを入れなかった前の見積りと同じで、
/// 間の空気の道の長さ L と出る角の波長の微分 θ′ による −L·θ′² の見積りに近い
#[test]
fn prism_pair_path_gdd_is_unchanged() {
    let lam = 0.8;
    // 前の見積り（着く点のずれを入れない）の値
    for (sep, before) in [
        (60.0, -68.536187732),
        (100.0, -114.227015745),
        (140.0, -159.917840237),
    ] {
        let out = run(&prism_pair(sep), json!({}));
        let got = out.path_gdd.expect("path_gdd");
        close(got, before, 1e-8, &format!("sep {sep}"));
        // −L·θ′²: sin θ = n sin 30°、θ′ = n′ sin 30° / cos θ（空気の分散は小さいので入れない）
        let n = |l: f64| n_abs("F2", l) / air(l);
        let [n1, _, _] = derivs(&n, lam);
        let st = n(lam) * 0.5;
        let ct = (1.0 - st * st).sqrt();
        let len = sep * 30f64.to_radians().cos() / ct;
        let th1 = n1 * 0.5 / ct;
        let c = 299_792_458.0;
        let l = lam * 1e-6;
        let est = -len * th1 * th1 * l.powi(3) / (2.0 * std::f64::consts::PI * c * c) * 1e9 * 1e30;
        close(got, est, 0.02, &format!("sep {sep} vs −L·θ′²"));
    }
}

/// 中心波長では通り、短い側（λ₀(1 − 10⁻³)）では全反射になる光線: 解析は誤りにせず、`path_gdd` を null にして注意を出す。
/// N-BK7 から空気へ出る面を、内側の入射角が中心波長の臨界角よりわずかに小さくなるように傾ける
#[test]
fn path_gdd_is_null_when_a_nearby_wavelength_fails() {
    let lam = 0.55;
    let rel = |l: f64| n_abs("N-BK7", l) / air(l);
    let (n0, n1) = (rel(lam), rel(lam * (1.0 - 1e-3)));
    assert!(n1 > n0);
    // n0 sin θ < 1 < n1 sin θ
    let theta = (2.0 / (n0 + n1)).asin().to_degrees();
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 1\nFTYP 0 0 1 1 0 0 0\n\
         YFLN 0\nFWGN 1\nWAVM 1 {lam} 1\nPWAV 1\nGCAT SCHOTT OHARA\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n  GLAS N-BK7 0 0 0 0 0 0 0 0 0\n\
         SURF 3\n  TYPE COORDBRK\n  DISZ 0\n  PARM 3 {theta}\n\
         SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 1\n\
         SURF 5\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    let raw = zmx::parse_text(&t).unwrap();
    let s = zmx::build(
        &raw,
        &Default::default(),
        &[root().join("tests/glass")],
        None,
    )
    .unwrap();
    let o = run(&s, json!({}));
    assert!(o.path_gdd.is_none(), "{:?}", o.path_gdd);
    assert!(
        o.warnings.iter().any(|w| w.contains("nearby wavelengths")),
        "{:?}",
        o.warnings
    );
    assert!(o.total.gdd.is_finite());
}
