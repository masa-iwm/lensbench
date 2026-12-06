//! `lensbench_core::fermat` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::param::Param;
use lensbench_core::System;

const HEAD: &str =
    "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 3 1 0 0 0\n\
XFLN 0 0 0\nYFLN 0 14 20\nFWGN 1 1 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";

/// 三枚玉（絞りは面 5、tests/zmx_solves2.rs と同じ）。curv は CURV 行の置き換え、extra は足す行
fn triplet(curv: &[(usize, &str)], extra: &[(usize, &str)]) -> System {
    let g1 = "  GLAS ___BLANK 1 0 1.6204 60.3 0 0 0 0 0\n";
    let g2 = "  GLAS ___BLANK 1 0 1.62 36.4 0 0 0 0 0\n";
    let base: [(f64, &str, &str); 7] = [
        (1.0 / 23.6, "3.5", g1),
        (-1.0 / 360.0, "5.8", ""),
        (-1.0 / 23.4, "1.2", g2),
        (1.0 / 21.5, "2.3", ""),
        (0.0, "2.6", ""),
        (1.0 / 88.0, "3.2", g1),
        (-1.0 / 19.1, "45.4", ""),
    ];
    let mut t = HEAD.to_string();
    for (i, (c, d, g)) in base.iter().enumerate() {
        let k = i + 1;
        t += &format!("SURF {k}\n");
        if k == 5 {
            t += "  STOP\n";
        }
        t += "  TYPE STANDARD\n";
        match curv.iter().find(|x| x.0 == k) {
            Some((_, l)) => t += &format!("  {l}\n"),
            None => t += &format!("  CURV {c:e}\n"),
        }
        t += &format!("  DISZ {d}\n{g}  DIAM 5 1 0 0 1 \"\"\n");
        for (_, l) in extra.iter().filter(|x| x.0 == k) {
            t += &format!("  {l}\n");
        }
    }
    t += "SURF 8\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = lensbench_formats::zmx::parse_text(&t).unwrap();
    lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

/// 陰関数の式による ds/dpが、ソルブを解き直した系の中心差分（従来の求め方）と合う。
/// 曲率・厚さのソルブの種類ごとと、ソルブが連なる系で
#[test]
fn solve_sensitivity_matches_resolved_differences() {
    let curv: [&str; 9] = [
        "2 -0.1", "3 -0.1", "5 0", "6 0", "7 0", "8 0.02", "9 3", "10 6", "11 4.5",
    ];
    let thick: [(usize, &str); 8] = [
        (6, "CHZH 0.5 0"),
        (7, "TPUP 0 0"),
        (6, "EDGE 1.5 4"),
        (6, "TOLE 5 10"),
        (4, "TCOM 2 8"),
        (6, "TCOC 6 0"),
        (7, "MAZH 0.2 0.7"),
        (7, "MAZH 0 0"),
    ];
    let mut systems: Vec<(String, System)> = Vec::new();
    for (i, code) in curv.iter().enumerate() {
        let k = if i == 1 || i == 5 || i == 7 { 7 } else { 6 };
        let line = format!("CURV 0.5 {code} 0 0 \"\"");
        systems.push((
            format!("CURV {code}"),
            triplet(&[(k, &line)], &[(7, "MAZH 0 0")]),
        ));
    }
    for (k, line) in thick {
        systems.push((line.to_string(), triplet(&[], &[(k, line)])));
    }
    // 位置・補償・曲率の F/#・像面の厚さが連なる系（面 4 の補償は位置のソルブで決まる面 2 の厚さを使う）
    systems.push((
        "連なる".into(),
        triplet(
            &[(6, "CURV 0.5 11 4.5 0 0 \"\"")],
            &[(2, "TOLE 1 10"), (4, "TCOM 2 8"), (7, "MAZH 0 0")],
        ),
    ));
    let mut worst = 0.0f64;
    for (name, s) in &systems {
        let qs = s.active_solves();
        let ps: Vec<Param> = (1..s.image())
            .flat_map(|j| ["c", "t", "dn", "k"].map(|k| format!("{j}.{k}")))
            .filter_map(|n| s.param(&n).ok())
            .filter(|&p| s.moves_solves(p))
            .collect();
        let a = s
            .solve_sensitivity(&ps)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        for (p, ai) in ps.iter().zip(&a) {
            let b = s.solve_sensitivity_resolved(*p, &qs).unwrap();
            for (x, y) in ai.iter().zip(&b) {
                let e = (x - y).abs() / (1.0 + y.abs());
                worst = worst.max(e);
                assert!(e < 1e-6, "{name} {}: {x} {y}", p.name());
            }
        }
    }
    eprintln!("ds/dp の最大の差（相対）: {worst:.2e}");
}
