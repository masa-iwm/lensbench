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
    // p(λ) = s·d·tan θ′₀ + d·√(n² − s²) − n·d / cos θ′₀（s = n_a sin θ）の 2 階微分を、n・s の微分から式で
    // （p 全体を差分すると打ち消しの丸めが相対 1e-5 ほど残る）
    let [s1, s2, _] = derivs(&|l| air(l) * th.sin(), lam);
    let [n1, n2, _] = derivs(&|l| n_abs("N-BK7", l), lam);
    let q = n0 * n0 - s0 * s0;
    let q1 = 2.0 * (n0 * n1 - s0 * s1);
    let q2 = 2.0 * (n1 * n1 + n0 * n2 - s1 * s1 - s0 * s2);
    let d2 = s2 * d * st / ct + d * (q2 / (2.0 * q.sqrt()) - q1 * q1 / (4.0 * q.powf(1.5)))
        - n2 * d / ct;
    let c = 299_792_458.0;
    let l = lam * 1e-6;
    let want = l.powi(3) / (2.0 * std::f64::consts::PI * c * c) * d2 * 1e9 * 1e30;
    assert!((want + 0.131).abs() < 0.002, "{want}");
    for (tilt, hy) in [(false, 1.0), (true, 0.0)] {
        let out = run(&oblique_plate(tilt), json!({"hy": hy}));
        let got = out.path_gdd.expect("path_gdd");
        close(got, want, 1e-7, &format!("tilt {tilt}"));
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

/// 平面だけの系を平面波が通るときの、入射の平面波から決まった点 b までの位相（光路長）。面 i の点 oᵢ・法線 nᵢ と
/// 各媒質の屈折率 ns（入射側から。ns.len() = 面の数 + 1）、入射の向き k。面の上で位相がつながるので、
/// φ = Σ nⱼ kⱼ·(oⱼ₊₁ − oⱼ)（o₀ は原点、最後は b）で、向き kⱼ はベクトルの Snell の式だけで決まり、光線を追わずに書ける
fn plane_wave_phase(faces: &[([f64; 3], [f64; 3])], ns: &[f64], k: [f64; 3], b: [f64; 3]) -> f64 {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let (mut k, mut prev, mut phi) = (k, [0.0; 3], 0.0);
    for (i, &(o, n)) in faces.iter().enumerate() {
        phi += ns[i] * dot(k, sub(o, prev));
        let c = dot(k, n);
        let n = if c < 0.0 { n.map(|v| -v) } else { n };
        let c = c.abs();
        let mu = ns[i] / ns[i + 1];
        let g = (1.0 - mu * mu * (1.0 - c * c)).sqrt() - mu * c;
        k = std::array::from_fn(|a| mu * k[a] + g * n[a]);
        prev = o;
    }
    phi + ns[faces.len()] * dot(k, sub(b, prev))
}

/// プリズム対の path_gdd（解析的な形）は、平面波の位相を光線を追わずに書いた式（[`plane_wave_phase`]）の 2 階微分
/// （Richardson の差分）から材料の項を引いた残りと合う。λ₀(1 ± 10⁻³) の差分の見積りとは差分の打ち切りの分（相対 1e-5）
/// まで、間の空気の道の長さ L と出る角の波長の微分 θ′ による −L·θ′² の見積りとは 2 % で合う。瞳の端の光線も同じ値
#[test]
fn prism_pair_path_gdd_matches_the_plane_wave_phase() {
    use lensbench_core::dispersion::path_gdd_fd;
    let lam = 0.8;
    let c = 299_792_458.0;
    let fs2 = |p2: f64| {
        let l: f64 = lam * 1e-6;
        l.powi(3) / (2.0 * std::f64::consts::PI * c * c) * p2 * 1e9 * 1e30
    };
    for sep in [60.0, 100.0, 140.0] {
        let s = prism_pair(sep);
        let fr = s.frames();
        let faces: Vec<([f64; 3], [f64; 3])> = [3, 6, 9, 12]
            .iter()
            .map(|&k| {
                let f = fr.surf[k].as_ref().unwrap();
                (f.o, [f.r[0][2], f.r[1][2], f.r[2][2]])
            })
            .collect();
        let glass = ["", "F2", "", "F2", ""];
        let ns = |l: f64| glass.map(|g| n_abs(g, l));
        let out = run(&s, json!({}));
        // 中心波長の光線が像面に着く点 b（像面は軸に垂直な平面）と、区間ごとの長さ（材料の項）
        let img = fr.surf[14].as_ref().unwrap();
        let k0 = [0.0, 0.0, 1.0];
        let b = {
            let n0 = ns(lam);
            let (mut p, mut k) = ([0.0f64; 3], k0);
            let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let hit = |o: [f64; 3], n: [f64; 3], p: &mut [f64; 3], k: [f64; 3]| {
                let t = dot([o[0] - p[0], o[1] - p[1], o[2] - p[2]], n) / dot(k, n);
                *p = std::array::from_fn(|a| p[a] + t * k[a]);
            };
            for (i, &(o, n)) in faces.iter().enumerate() {
                hit(o, n, &mut p, k);
                let cc = dot(k, n);
                let n = if cc < 0.0 { n.map(|v| -v) } else { n };
                let cc = cc.abs();
                let mu = n0[i] / n0[i + 1];
                let g = (1.0 - mu * mu * (1.0 - cc * cc)).sqrt() - mu * cc;
                k = std::array::from_fn(|a| mu * k[a] + g * n[a]);
            }
            hit(img.o, [img.r[0][2], img.r[1][2], img.r[2][2]], &mut p, k);
            p
        };
        let phi = |l: f64| plane_wave_phase(&faces, &ns(l), k0, b);
        let [_, p2, _] = derivs(&phi, lam);
        let mat: f64 = out
            .segments
            .iter()
            .map(|g| {
                let m = if g.medium == "AIR" {
                    ""
                } else {
                    g.medium.as_str()
                };
                g.length * derivs(&|l| n_abs(m, l), lam)[1]
            })
            .sum();
        let want = fs2(p2 - mat);
        let got = out.path_gdd.expect("path_gdd");
        close(got, want, 1e-7, &format!("sep {sep}"));
        let fd = path_gdd_fd(&s, 0, (0.0, 0.0), (0.0, 0.0)).unwrap().unwrap();
        close(fd, got, 2e-5, &format!("sep {sep} differencing"));
        let edge = run(&s, json!({"py": 0.7})).path_gdd.unwrap();
        close(edge, got, 1e-9, &format!("sep {sep} pupil edge"));
        // −L·θ′²: sin θ = n sin 30°、θ′ = n′ sin 30° / cos θ（空気の分散は小さいので入れない）
        let n = |l: f64| n_abs("F2", l) / air(l);
        let [n1, _, _] = derivs(&n, lam);
        let st = n(lam) * 0.5;
        let ct = (1.0 - st * st).sqrt();
        let len = sep * 30f64.to_radians().cos() / ct;
        let th1 = n1 * 0.5 / ct;
        close(
            got,
            fs2(-len * th1 * th1),
            0.02,
            &format!("sep {sep} vs −L·θ′²"),
        );
    }
}

/// 中心波長では通り、短い側（λ₀(1 − 10⁻³)）では全反射になる光線: 解析的な形は中心波長の道だけで決まるので
/// `path_gdd` が出る（差分の見積りは出せない）。N-BK7 から空気へ出る面を、内側の入射角が中心波長の臨界角よりわずかに
/// 小さくなるように傾ける
#[test]
fn path_gdd_is_given_when_a_nearby_wavelength_fails() {
    use lensbench_core::dispersion::path_gdd_fd;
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
    assert!(path_gdd_fd(&s, 0, (0.0, 0.0), (0.0, 0.0))
        .unwrap()
        .is_none());
    let o = run(&s, json!({}));
    assert!(o.path_gdd.is_some_and(f64::is_finite), "{:?}", o.path_gdd);
    assert!(
        !o.warnings.iter().any(|w| w.contains("nearby wavelengths")),
        "{:?}",
        o.warnings
    );
    assert!(o.total.gdd.is_finite());
}

/// 位相を持つ面（Binary 2）を通る光線は解析的な形が無いので、`path_gdd` は差分の見積りになる
#[test]
fn path_gdd_falls_back_to_differencing_on_a_phase_surface() {
    use lensbench_core::dispersion::{path_gdd_exact, path_gdd_fd};
    let t = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
         YFLN 0\nFWGN 1\nWAVM 1 0.8 1\nPWAV 1\nGCAT SCHOTT OHARA\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE BINARY_2\n  CURV 0.0\n  PARM 0 1\n  XDAT 1 1\n  XDAT 2 1\n  XDAT 3 -200\n  DISZ 50\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = zmx::parse_text(t).unwrap();
    let s = zmx::build(
        &raw,
        &Default::default(),
        &[root().join("tests/glass")],
        None,
    )
    .unwrap();
    let (h, p) = ((0.0, 0.0), (0.0, 0.8));
    assert!(path_gdd_exact(&s, 0, h, p).unwrap().is_none());
    let fd = path_gdd_fd(&s, 0, h, p).unwrap().expect("differencing");
    assert!(fd.abs() > 1e-6, "{fd}");
    let out = run(&s, json!({"py": 0.8}));
    assert_eq!(out.path_gdd, Some(fd));
}

/// 系の .zmx の本文（物体は無限遠、0.8 µm、視野 0・5°）
fn small(body: &str) -> System {
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
         YFLN 0 5\nFWGN 1 1\nWAVM 1 0.8 1\nPWAV 1\nGCAT SCHOTT OHARA\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n{body}"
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

/// 単レンズの後の、偏心させて傾けた像面。座標ブレークで置いたもの・面が自分で持つ偏心と傾き（SCBD）で置いたもの・
/// 長さ 0 の空気のダミー面の後に置いたもの（光線によっては像面がダミー面より手前にあり、戻って進む虚の区間になる）は
/// 同じ幾何なので、区間の長さの和（符号つき）・合計の GDD・`path_gdd` が同じ。長さ 0 の区間で解析的な形が落ちず、
/// 虚の区間を正の長さで数えない
#[test]
fn tilted_image_gives_the_same_dispersion_however_it_is_placed() {
    let lens =
        "SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 5\n  GLAS N-BK7 0 0 0 0 0 0 0 0 0\n\
                SURF 2\n  TYPE STANDARD\n  CURV -0.02\n  DISZ 30\n";
    let cb = small(&format!(
        "{lens}SURF 3\n  TYPE COORDBRK\n  DISZ 0\n  PARM 2 0.5\n  PARM 3 5\nSURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    ));
    let scbd = small(&format!(
        "{lens}SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  SCBD 1 0 0 0 0.5 5 0 0\n  DISZ 0\n"
    ));
    let dummy = small(&format!(
        "{lens}SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n\
         SURF 4\n  TYPE COORDBRK\n  DISZ 0\n  PARM 2 0.5\n  PARM 3 5\nSURF 5\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    ));
    for p in [
        json!({"hy": 1.0, "py": 0.7}),
        json!({"py": 0.9}),
        json!({"hy": 1.0, "px": 0.6, "py": -0.3}),
    ] {
        let a = run(&cb, p.clone());
        let ga = a.path_gdd.expect("path_gdd");
        assert!(ga < -0.1, "{p}: {ga}");
        let len = |o: &DispersionOut| o.segments.iter().map(|g| g.length).sum::<f64>();
        for (what, s) in [("scbd", &scbd), ("dummy", &dummy)] {
            let b = run(s, p.clone());
            close(
                b.path_gdd.expect("path_gdd"),
                ga,
                1e-9,
                &format!("{what} {p} path_gdd"),
            );
            close(b.total.gdd, a.total.gdd, 1e-12, &format!("{what} {p} GDD"));
            close(len(&b), len(&a), 1e-12, &format!("{what} {p} length"));
        }
    }
}

/// OpticStudio と照合する系（長さ 0 のダミー面・面の偏心と傾き・鏡を含む）で、解析的な形が None にならない
/// （差分の見積りに落ちない）
#[test]
fn path_gdd_is_exact_on_the_reference_systems() {
    use lensbench_core::dispersion::path_gdd_exact;
    for name in ["A0", "A3", "B0", "C0", "E0", "F0", "G0"] {
        let opt = zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        };
        let s =
            zmx::load_with(&root().join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap();
        for (h, p) in [((0.0, 0.0), (0.0, 0.0)), ((0.0, 0.7), (0.5, -0.5))] {
            let g = path_gdd_exact(&s, 0, h, p).unwrap();
            assert!(g.is_some_and(f64::is_finite), "{name} {h:?} {p:?}: {g:?}");
        }
    }
}

/// 差分の見積り（位相を持つ面などを通る光線に使う）は、ずらした波長でも中心波長の光線と同じ点に着く光線で測るので、
/// 集光する光束でも解析的な形と合う（前は終わりを着く光線に垂直な面にして、波面の曲がりの分が抜け、単レンズで
/// 3 倍違った）。単レンズ（球面・偶数次非球面）と、傾けた像面で、差分の打ち切りの分（相対 5e-5）まで。焦点のすぐ近く
/// （像面 46 mm）では 1e-3 まで
#[test]
fn differencing_matches_the_exact_form_for_focused_beams() {
    use lensbench_core::dispersion::{path_gdd_exact, path_gdd_fd};
    let lens = |front: &str| {
        format!(
            "SURF 1\n  STOP\n{front}  DISZ 5\n  GLAS N-BK7 0 0 0 0 0 0 0 0 0\n\
             SURF 2\n  TYPE STANDARD\n  CURV -0.02\n  DISZ 30\n"
        )
    };
    let sphere = "  TYPE STANDARD\n  CURV 0.02\n";
    let asph = "  TYPE EVENASPH\n  CURV 0.02\n  PARM 2 2e-6\n  PARM 3 -1.5e-8\n  CONI -0.3\n";
    let image = "SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let tilted = "SURF 3\n  TYPE COORDBRK\n  DISZ 0\n  PARM 2 0.5\n  PARM 3 5\n\
                  SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    for (what, body) in [
        ("sphere", format!("{}{image}", lens(sphere))),
        ("asphere", format!("{}{image}", lens(asph))),
        ("tilted image", format!("{}{tilted}", lens(sphere))),
        (
            "near focus",
            format!("{}{image}", lens(sphere).replace("DISZ 30", "DISZ 46")),
        ),
    ] {
        let s = small(&body);
        for (h, p) in [
            ((0.0, 1.0), (0.0, 0.7)),
            ((0.0, 0.0), (0.0, 0.9)),
            ((0.0, 1.0), (0.6, -0.3)),
        ] {
            let exact = path_gdd_exact(&s, 0, h, p).unwrap().unwrap();
            let fd = path_gdd_fd(&s, 0, h, p).unwrap().unwrap();
            assert!(exact < -0.3, "{what}: {exact}");
            // 焦点のすぐ近くでは GDD が波長で速く変わり、差分の刻みの誤差が残る（3 点の差分では 6e-3 だった）
            let tol = if what == "near focus" { 1e-3 } else { 5e-5 };
            close(fd, exact, tol, &format!("{what} {h:?} {p:?}"));
        }
    }
}

/// 着く点が光束の焦点の近く（回折の焦点深度の中）では、着く点を固定した幾何光学の path_gdd は波面の曲率 1/R で
/// 発散し、像面の 0.1 µm の位置で符号まで変わる（P0 の像面は近軸の焦点で、極は 0.12 µm 手前）。焦点深度の中では
/// None（注意を出す）、外では今の値で、焦点から離れるほど 1/R で小さくなる
#[test]
fn path_gdd_is_none_within_the_depth_of_focus() {
    use lensbench_core::dispersion::{near_focus, path_gdd};
    use lensbench_core::param::{Kind, Param};
    let opt = zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let mut s = zmx::load_with(&root().join("tests/projects/P0/expanded.zmx"), &opt).unwrap();
    // 像面の厚さのソルブを外して像面を動かす
    s.remove_solve(10, Kind::Thick).unwrap();
    let w = s.primary;
    let th = Param::new(10, Kind::Thick);
    let t0 = s.surfaces[10].t;
    let at = |dz: f64| {
        let s2 = s.with_params(&[(th, t0 + dz)]).unwrap();
        (
            near_focus(&s2, w, (0.0, 0.0), (0.0, 0.0)).unwrap(),
            path_gdd(&s2, w, (0.0, 0.0), (0.0, 0.0)).unwrap(),
        )
    };
    // 焦点深度（F/1.7 で約 7 µm）の中: 前は 13.05・−49・+84 fs² のような値
    for dz in [0.0, -1e-4, -1.5e-4, -2e-4, 1e-3, -1e-3] {
        let (n, g) = at(dz);
        let f = n.unwrap_or_else(|| panic!("{dz}: not near focus, {g:?}"));
        assert!(f.depth_mm > 3e-3 && f.depth_mm < 1.5e-2, "{dz}: {f:?}");
        assert!(g.is_none(), "{dz}: {g:?}");
    }
    // 極の位置（焦点までの距離）は像面の 0.12 µm 手前
    let (n, _) = at(0.0);
    assert!((n.unwrap().distance_mm - 1.2e-4).abs() < 1e-5, "{n:?}");
    // 外: 値が残り、1/R で小さくなる（像面 ±0.01 mm で ±0.15 fs²、±1 mm で ±0.0016 fs²）
    for (dz, want) in [
        (0.01, 0.153),
        (-0.01, -0.156),
        (1.0, 0.0016),
        (-1.0, -0.0015),
    ] {
        let (n, g) = at(dz);
        assert!(n.is_none(), "{dz}: {n:?}");
        let g = g.unwrap();
        assert!((g - want).abs() < 0.03 * want.abs() + 1e-4, "{dz}: {g}");
    }
    // 開口を絞っても（焦点深度が広がる。前は着く所の光束の半径で回折の開きを見ていて、焦点の近くで半径が 0 になり
    // 近いと判定されず、0.03 倍で −1016 fs² が出た）
    for f in [0.3, 0.1, 0.03] {
        let a = s.aperture.1;
        let sf = s
            .with_params(&[(Param::new(0, Kind::Aper), a * f)])
            .unwrap();
        for dz in [0.0, -1.2e-4, 1e-3] {
            let s2 = sf.with_params(&[(th, t0 + dz)]).unwrap();
            let n = near_focus(&s2, w, (0.0, 0.0), (0.0, 0.0)).unwrap();
            let g = path_gdd(&s2, w, (0.0, 0.0), (0.0, 0.0)).unwrap();
            assert!(n.is_some() && g.is_none(), "{f} {dz}: {n:?} {g:?}");
        }
    }
    // ふつうの結像レンズの軸外も（A0 の hy 0.7 は像面がその視野の非点の焦線から 0.05 mm）
    let a0 = zmx::load_with(&root().join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let w = a0.primary;
    assert!(near_focus(&a0, w, (0.0, 0.7), (0.0, 0.0))
        .unwrap()
        .is_some());
    assert!(path_gdd(&a0, w, (0.0, 0.7), (0.0, 0.0)).unwrap().is_none());
    // 焦点から離れた像面（C0 の軸上）は近くにならない
    let c0 = zmx::load_with(&root().join("tests/refs/C0/system.zmx"), &opt).unwrap();
    assert!(near_focus(&c0, c0.primary, (0.0, 0.0), (0.0, 0.0))
        .unwrap()
        .is_none());
}

/// 焦点深度の中でも、道の変化の分の大きさは −(着く点の横の色ずれ)² × 曲率で、回折で頭打ちになった曲率は
/// π/(2 × 焦点深度) を超えない。横の色ずれが無ければ（軸対称の系の軸上）path_gdd は 0 で注意なし（前の版と同じ）。
/// 上限が注意の線（合計の GDD の 0.1 % か 1 fs²）より小さければ注意なし（P0 の軸上は上限 0.4 fs²、合計 1272 fs²）、
/// 大きければ上限つきの注意（A0 の hy 0.7 は 3 fs²、合計 808 fs²）
#[test]
fn near_focus_warns_only_when_the_lateral_color_can_matter() {
    use lensbench_core::dispersion::near_focus;
    let opt = zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let load = |f: &str| zmx::load_with(&root().join(f), &opt).unwrap();
    let a0 = load("tests/refs/A0/system.zmx");
    let o = run(&a0, json!({}));
    assert_eq!(o.path_gdd, Some(0.0));
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    let f = near_focus(&a0, a0.primary, (0.0, 0.0), (0.0, 0.0))
        .unwrap()
        .unwrap();
    assert!(f.lateral_color < 1e-9 && f.bound_fs2 < 1e-10, "{f:?}");
    // P0 の軸上: 色ずれ 2.08e-3 mm/µm、上限 0.4 fs² < 1.27 fs²
    let p0 = load("tests/projects/P0/expanded.zmx");
    let o = run(&p0, json!({}));
    assert_eq!(o.path_gdd, None);
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    let f = near_focus(&p0, p0.primary, (0.0, 0.0), (0.0, 0.0))
        .unwrap()
        .unwrap();
    assert!((f.lateral_color - 2.08e-3).abs() < 5e-5, "{f:?}");
    assert!(f.bound_fs2 > 0.2 && f.bound_fs2 < 0.8, "{f:?}");
    // A0 の hy 0.7: 上限 3 fs² > 0.81 fs² で注意（数はふつうの小数）
    let o = run(&a0, json!({"hy": 0.7}));
    assert_eq!(o.path_gdd, None);
    let w: Vec<_> = o.warnings.iter().filter(|w| w.contains("focus")).collect();
    assert_eq!(w.len(), 1, "{:?}", o.warnings);
    assert!(
        w[0].contains("0.05299 mm") && w[0].contains("at most about 3.0"),
        "{}",
        w[0]
    );
}

/// N-BK7 の球面 R=20 の 1 面で、像を面から z の所に置く（像がガラスの中なら glass、0.8 µm、視野 3°）
fn single_surface(z: f64, glass: bool) -> System {
    let g = if glass {
        "  GLAS N-BK7 0 0 0 0 0 0 0 0 0\n"
    } else {
        ""
    };
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 1 1 0 0 0\n\
         YFLN 3\nFWGN 1\nWAVM 1 0.8 1\nPWAV 1\nGCAT SCHOTT OHARA\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.05\n  DISZ {z}\n{g}\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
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

/// 焦点の近くの上限は像側の屈折率 n を含む（着く点を固定した位相の発散する項はアイコナールのヘッセ行列 = n × 波面の曲率
/// から来る）。像がガラスの中の系で、焦点から ±R（焦点深度の 10 倍）の `path_gdd` の奇の部分 n (dx/dλ)²/R を
/// 曲率 π/(2 × 焦点深度) の所へ伸ばした値と、上限が合う
#[test]
fn near_focus_bound_includes_the_image_index() {
    use lensbench_core::dispersion::{near_focus, path_gdd};
    let at = |z: f64| {
        let s = single_surface(z, true);
        let f = near_focus(&s, s.primary, (0.0, 1.0), (0.0, 0.0)).unwrap();
        (s, f)
    };
    // 焦点: 59 mm から distance だけ前か後ろの、distance の小さい方
    let d = at(59.0).1.unwrap().distance_mm;
    let zf = [59.0 - d, 59.0 + d]
        .into_iter()
        .min_by(|&a, &b| {
            let g = |z| at(z).1.map_or(f64::INFINITY, |f| f.distance_mm);
            g(a).total_cmp(&g(b))
        })
        .unwrap();
    let f = at(zf).1.unwrap();
    assert!(f.distance_mm < 0.1 * f.depth_mm, "{f:?}");
    let r = 10.0 * f.depth_mm;
    let g = |z: f64| {
        let (s, _) = at(z);
        path_gdd(&s, s.primary, (0.0, 1.0), (0.0, 0.0))
            .unwrap()
            .unwrap()
    };
    let odd = (g(zf + r) - g(zf - r)).abs() / 2.0;
    let est = odd * r * std::f64::consts::PI / (2.0 * f.depth_mm);
    let ratio = f.bound_fs2 / est;
    assert!((ratio - 1.0).abs() < 0.03, "{ratio} {f:?} odd {odd}");
}
