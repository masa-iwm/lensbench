//! 見かけの曲率中心・頂点の表（curvature-centers）: 単レンズ・貼り合わせの近軸の結像の式（試験の中で 1 面ずつ
//! 屈折の式で追う）、平面の見かけの中心＝前の面の焦点（cardinal）、凹面鏡の焦点と比べる

use lensbench_analysis::defs::CentersOut;
use lensbench_analysis::{Analyses, Cx};
use lensbench_core::System;
use lensbench_formats::zmx;
use serde_json::json;

/// 面 (曲率半径（0 は平面）, 厚さ, 屈折率（0 は空気、-1 は鏡）) の並び。最後の面の後が像面
fn sys(surfs: &[(f64, f64, f64)]) -> System {
    let mut t = String::from(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 1 1 0 0 0\n\
         YFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n",
    );
    for (k, (r, d, n)) in surfs.iter().enumerate() {
        let c = if *r == 0.0 { 0.0 } else { 1.0 / r };
        t += &format!("SURF {}\n", k + 1);
        if k == 0 {
            t += "  STOP\n";
        }
        t += &format!("  TYPE STANDARD\n  CURV {c}\n  DISZ {d}\n");
        if *n > 0.0 {
            t += &format!("  GLAS ___BLANK 1 0 {n} 0 0 0 0 0 0\n");
        } else if *n < 0.0 {
            t += "  GLAS MIRROR 0 0 0 0 0 0 0 0 0\n";
        }
    }
    t += &format!(
        "SURF {}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        surfs.len() + 1
    );
    let raw = zmx::parse_text(&t).unwrap();
    zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

fn run(s: &System) -> CentersOut {
    run_with(s, json!({}))
}

fn run_with(s: &System, p: serde_json::Value) -> CentersOut {
    let v = Analyses::builtin()
        .get("curvature-centers")
        .unwrap()
        .run_json(&Cx::new(s), &p)
        .unwrap();
    serde_json::from_value(v).unwrap()
}

/// 屈折の式 n′/s′ − n/s = (n′ − n)/R で、面ごとに (曲率半径, 屈折率の前後, 次の面までの距離) を追う。物点 s（最初の
/// 面の頂点から）→ 最後の面の頂点からの像点と横倍率
fn image(mut s: f64, surfs: &[(f64, f64, f64, f64)]) -> (f64, f64) {
    let mut m = 1.0;
    for (i, (r, n, n2, d)) in surfs.iter().enumerate() {
        let pw = if *r == 0.0 { 0.0 } else { (n2 - n) / r };
        let s2 = n2 / (n / s + pw);
        m *= (n * s2) / (n2 * s);
        s = if i + 1 < surfs.len() { s2 - d } else { s2 };
    }
    (s, m)
}

fn close(a: Option<f64>, b: f64, what: &str) {
    let a = a.unwrap_or_else(|| panic!("{what}: null"));
    assert!(
        (a - b).abs() < 1e-9 * b.abs().max(1.0),
        "{what}: {a} vs {b}"
    );
}

#[test]
fn singlet_matches_the_refraction_formula() {
    let (r1, r2, t, n) = (50.0, -80.0, 6.0, 1.6);
    let o = run(&sys(&[(r1, t, n), (r2, 40.0, 0.0)]));
    assert_eq!(o.surfaces.len(), 2);
    // 前から面 2: 実際の点はガラスの中、面 1 の頂点から t + R2。面 1 を逆にたどる＝空気の点 s を前向きに結像すると t + R2
    for (zp, row) in [
        (t + r2, &o.surfaces[1].front_center),
        (t, &o.surfaces[1].front_vertex),
    ] {
        let s = 1.0 / (n / zp - (n - 1.0) / r1);
        close(row.position, s, "front of surface 2");
        // 見かけ / 実際 = 1 / (前向きの倍率)
        let m = zp / (s * n);
        close(row.lateral, 1.0 / m, "front lateral");
        // 横倍率 × 角倍率 × 屈折率の比 = 1（ラグランジュ不変量）
        close(
            row.lateral.map(|l| l * row.angular.unwrap() * 1.0 / n),
            1.0,
            "invariant",
        );
    }
    // 後ろから面 1: 実際の点はガラスの中、面 2 の頂点から R1 − t。面 2 で空気へ
    for (zp, row) in [
        (r1 - t, &o.surfaces[0].back_center),
        (-t, &o.surfaces[0].back_vertex),
    ] {
        let (s, m) = image(zp, &[(r2, n, 1.0, 0.0)]);
        close(row.position, s, "back of surface 1");
        close(row.lateral, m, "back lateral");
    }
    // 自分の側から見る面は実際のまま（前から面 1・後ろから面 2）
    close(
        o.surfaces[0].front_center.position,
        r1,
        "front of surface 1",
    );
    close(o.surfaces[1].back_center.position, r2, "back of surface 2");
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
}

#[test]
fn cemented_doublet_matches_surface_by_surface() {
    let (r1, r2, r3, t1, t2, n1, n2) = (60.0, -40.0, -150.0, 7.0, 3.0, 1.52, 1.72);
    let o = run(&sys(&[(r1, t1, n1), (r2, t2, n2), (r3, 50.0, 0.0)]));
    // 前から面 3 の中心: ガラス 2 の中、面 2 の頂点から t2 + R3。z を反転した座標で面 2 → 面 1 と逆にたどる
    // （曲率半径・位置の符号が変わり、屈折率の前後が入れ替わる）
    let (sr, _) = image(-(t2 + r3), &[(-r2, n2, n1, t1), (-r1, n1, 1.0, 0.0)]);
    close(
        o.surfaces[2].front_center.position,
        -sr,
        "front of surface 3",
    );
    // 後ろから面 1 の中心: ガラス 1 の中、面 2 の頂点から R1 − t1。面 2・3 で空気へ（面 3 の頂点から）
    let (s, m) = image(r1 - t1, &[(r2, n1, n2, t2), (r3, n2, 1.0, 0.0)]);
    close(o.surfaces[0].back_center.position, s, "back of surface 1");
    close(o.surfaces[0].back_center.lateral, m, "back lateral");
}

/// 平面の見かけの中心は、前の面の系の焦点（cardinal の物体空間の焦点）
#[test]
fn flat_surface_center_is_the_focal_point() {
    let s = sys(&[
        (50.0, 6.0, 1.6),
        (-80.0, 10.0, 0.0),
        (0.0, 3.0, 1.5),
        (0.0, 30.0, 0.0),
    ]);
    let o = run(&s);
    let c = lensbench_core::report::cardinal_span(&s, 1, 2, 0);
    let row = &o.surfaces[2];
    assert_eq!(row.radius, None);
    close(
        row.front_center.position,
        c.focal_object,
        "front of the flat",
    );
    assert_eq!(row.front_center.lateral, None);
    // 面 1 には前の面が無いので無限遠
    let s1 = sys(&[(0.0, 5.0, 1.5), (0.0, 20.0, 0.0)]);
    let o1 = run(&s1);
    assert_eq!(o1.surfaces[0].front_center.position, None);
    assert_eq!(o1.surfaces[0].front_center.vergence, 0.0);
}

/// 平板の後ろの凹面鏡（R = −100）: 後ろ（鏡で戻った側）から見た平板の面の中心（無限遠）は鏡の焦点、鏡の頂点から
/// 局所 z で −50。像空間の屈折率は負
#[test]
fn mirror_focus_from_the_back() {
    let s = sys(&[(0.0, 5.0, 1.5), (0.0, 200.0, 0.0), (-100.0, -60.0, -1.0)]);
    let o = run(&s);
    assert_eq!(o.back_reference, 3);
    assert!(o.back_index < 0.0, "{}", o.back_index);
    close(
        o.surfaces[0].back_center.position,
        -50.0,
        "back of surface 1",
    );
    close(
        o.surfaces[1].back_center.position,
        -50.0,
        "back of surface 2",
    );
    // 鏡の中心を前から見る: 平板を通した中心（鏡の頂点 205 − 100 = 105、平板で t (1 − 1/n) 手前に）
    close(
        o.surfaces[2].front_center.position,
        105.0 - 5.0 * (1.0 - 1.0 / 1.5),
        "front of the mirror",
    );
}

/// 細い実光線（高さ 1e-4 mm）は近軸の位置・角倍率に合う（単レンズ・貼り合わせ・平面・鏡で、前と後ろ）
#[test]
fn thin_real_rays_match_the_paraxial_table() {
    for s in [
        sys(&[(50.0, 6.0, 1.6), (-80.0, 40.0, 0.0)]),
        sys(&[(60.0, 7.0, 1.52), (-40.0, 3.0, 1.72), (-150.0, 50.0, 0.0)]),
        sys(&[
            (50.0, 6.0, 1.6),
            (-80.0, 10.0, 0.0),
            (0.0, 3.0, 1.5),
            (0.0, 30.0, 0.0),
        ]),
        sys(&[(0.0, 5.0, 1.5), (0.0, 200.0, 0.0), (-100.0, -60.0, -1.0)]),
    ] {
        let a = run(&s);
        let b = run_with(&s, json!({ "height": 1e-4 }));
        assert_eq!(b.height, Some(1e-4));
        assert!(b.warnings.is_empty(), "{:?}", b.warnings);
        for (ra, rb) in a.surfaces.iter().zip(&b.surfaces) {
            for (pa, pb, what) in [
                (&ra.front_center, &rb.front_center, "front centre"),
                (&ra.front_vertex, &rb.front_vertex, "front vertex"),
                (&ra.back_center, &rb.back_center, "back centre"),
                (&ra.back_vertex, &rb.back_vertex, "back vertex"),
            ] {
                let what = format!("surface {} {what}", ra.surface);
                match pa.position {
                    Some(x) => {
                        let y = pb.position.unwrap_or_else(|| panic!("{what}: null"));
                        assert!(
                            (x - y).abs() < 1e-6 * x.abs().max(1.0),
                            "{what}: {x} vs {y}"
                        );
                    }
                    None => assert_eq!(pb.position, None, "{what}"),
                }
                if let (Some(x), Some(y)) = (pa.angular, pb.angular) {
                    assert!(
                        (x - y).abs() < 1e-6 * x.abs().max(1.0),
                        "{what} angular: {x} vs {y}"
                    );
                }
            }
        }
    }
}

/// 高さ 5 mm の実光線: 単レンズの面 2 の中心を前から見る位置を、面 1 での屈折（Snell）を手で追って求めた値と比べる。
/// 強い面では近軸の値からずれる
#[test]
fn real_ray_centre_matches_snell_by_hand() {
    let (r1, r2, t, n) = (30.0, -40.0, 8.0, 1.7);
    let s = sys(&[(r1, t, n), (r2, 40.0, 0.0)]);
    let h = 5.0;
    let o = run_with(&s, json!({ "height": h }));
    let par = run(&s);
    let zc = t + r2;
    // 面 1 の頂点の接平面で高さ h、傾き u の空気の光線を面 1（球）で屈折させ、ガラスの中の光線が z = zc で軸から
    // どれだけ離れるか
    let miss = |u: f64| -> f64 {
        let l = (1.0 + u * u).sqrt();
        let d = [u / l, 1.0 / l];
        // 球 y² + (z − r1)² = r1² との交点（(0, h) から d の向き）
        let (py, pz) = (h, 0.0);
        let b = py * d[0] + (pz - r1) * d[1];
        let c = py * py + (pz - r1) * (pz - r1) - r1 * r1;
        let s = -b - (b * b - c).sqrt();
        let (qy, qz) = (py + s * d[0], pz + s * d[1]);
        // 法線（入射側へ）と Snell のベクトル形（1 → n）
        let nrm = [qy / r1, (qz - r1) / r1];
        let mu = 1.0 / n;
        let ci = -(d[0] * nrm[0] + d[1] * nrm[1]);
        let ct = (1.0 - mu * mu * (1.0 - ci * ci)).sqrt();
        let e = [
            mu * d[0] + (mu * ci - ct) * nrm[0],
            mu * d[1] + (mu * ci - ct) * nrm[1],
        ];
        qy + (zc - qz) * e[0] / e[1]
    };
    // 二分法（近軸の位置から求めた傾きの近く）
    let (mut a, mut b) = (0.05, 1.0);
    assert!(miss(a) * miss(b) < 0.0, "{} {}", miss(a), miss(b));
    for _ in 0..200 {
        let m = 0.5 * (a + b);
        if miss(a) * miss(m) <= 0.0 {
            b = m;
        } else {
            a = m;
        }
    }
    let z = -h / (0.5 * (a + b));
    let got = o.surfaces[1].front_center.position.unwrap();
    assert!((got - z).abs() < 1e-9 * z.abs().max(1.0), "{got} vs {z}");
    let p = par.surfaces[1].front_center.position.unwrap();
    assert!((got - p).abs() > 0.1, "real {got} vs paraxial {p}");
    assert_eq!(o.surfaces[1].front_center.lateral, None);
}

/// 45° の平面鏡で折り返した系の実光線: 玉の面の前から見た位置（面 1 の軸の上）は、折り返さずに並べた系と同じ。
/// 光束に対して傾いた平面鏡の中心は null（注意が出る）
#[test]
fn real_rays_follow_a_fold_mirror() {
    let head = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 1 1 0 0 0\n\
         YFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";
    let glass = "  GLAS ___BLANK 1 0 1.6 0 0 0 0 0 0\n";
    let cb = |d: f64| {
        format!(
            "  TYPE COORDBRK\n  PARM 1 0\n  PARM 2 0\n  PARM 3 45\n  PARM 4 0\n  PARM 5 0\n  PARM 6 0\n  DISZ {d}\n"
        )
    };
    let build = |t: String| {
        zmx::build(
            &zmx::parse_text(&t).unwrap(),
            &Default::default(),
            &[],
            None,
        )
        .unwrap()
    };
    let flat = build(format!(
        "{head}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0\n  DISZ 40\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 6\n{glass}\
         SURF 3\n  TYPE STANDARD\n  CURV -0.0125\n  DISZ 40\n\
         SURF 4\n  TYPE STANDARD\n  CURV 0\n  DISZ 0\n"
    ));
    let folded = build(format!(
        "{head}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0\n  DISZ 20\n\
         SURF 2\n{}\
         SURF 3\n  TYPE STANDARD\n  CURV 0\n  DISZ 0\n  GLAS MIRROR 0 0 0 0 0 0 0 0 0\n\
         SURF 4\n{}\
         SURF 5\n  TYPE STANDARD\n  CURV -0.02\n  DISZ -6\n{glass}\
         SURF 6\n  TYPE STANDARD\n  CURV 0.0125\n  DISZ -40\n\
         SURF 7\n  TYPE STANDARD\n  CURV 0\n  DISZ 0\n",
        cb(0.0),
        cb(-20.0)
    ));
    let p = json!({ "height": 2.0 });
    let a = run_with(&flat, p.clone());
    let b = run_with(&folded, p);
    for (j, k) in [(2, 5), (3, 6)] {
        let ra = a.surfaces.iter().find(|r| r.surface == j).unwrap();
        let rb = b.surfaces.iter().find(|r| r.surface == k).unwrap();
        for (x, y) in [
            (ra.front_center.position, rb.front_center.position),
            (ra.front_vertex.position, rb.front_vertex.position),
        ] {
            let (x, y) = (x.unwrap(), y.unwrap());
            assert!(
                (x - y).abs() < 1e-9 * x.abs().max(1.0),
                "surface {j}: {x} vs {y}"
            );
        }
    }
    let m = b.surfaces.iter().find(|r| r.surface == 3).unwrap();
    assert_eq!(m.front_center.position, None);
    assert!(
        b.warnings.iter().any(|w| w.starts_with("surface 3:")),
        "{:?}",
        b.warnings
    );
}
