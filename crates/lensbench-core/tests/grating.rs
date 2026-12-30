//! 回折格子と Binary 1 の面を、格子の式・リトロー配置・格子対の GDD の式と、同じ位相のほかの面と比べる

use lensbench_core::dispersion::{path_gdd, path_gdd_fd};
use lensbench_core::surface::Surface;
use lensbench_core::system::FieldSel;
use lensbench_core::system::Trace;
use lensbench_core::trace::RayStatus;
use lensbench_core::System;
use lensbench_formats::{zmx, zmx_write};

const WL: f64 = 0.8;

/// 物体は無限遠、波長 0.8 µm、視野は角度 [deg]（y）
fn sys(field: f64, body: &str) -> System {
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 1 1 0 0 0\nYFLN {field}\nFWGN 1\n\
         WAVM 1 {WL} 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n{body}"
    );
    zmx::build(
        &zmx::parse_text(&t).unwrap(),
        &Default::default(),
        &[],
        None,
    )
    .unwrap()
}

fn glass(n: f64) -> String {
    format!("  GLAS ___BLANK 1 0 {n} 0 0 0 0 0 0\n")
}
const MIRROR: &str = "  GLAS MIRROR 0 0 1.5 40 0 0 0 0 0 0\n";

fn grating(lines_per_um: f64, order: f64, t: f64, more: &str) -> String {
    format!("  TYPE DGRATING\n  CURV 0.0\n  PARM 1 {lines_per_um}\n  PARM 2 {order}\n  DISZ {t}\n{more}")
}
fn plane(k: usize, t: f64) -> String {
    format!("SURF {k}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ {t}\n")
}

const PX: [f64; 5] = [0.0, 0.0, 0.0, 0.8, -0.5];
const PY: [f64; 5] = [0.0, 1.0, -1.0, 0.1, 0.6];

fn trace(s: &System) -> Trace {
    s.try_trace(FieldSel::Index(0), &PX, &PY, Some(0), None, true)
        .unwrap()
}

/// 格子の式 n′ sin θ′ = n sin θ + mλT。透過（空気 → ガラス）と反射、次数の正負
#[test]
fn grating_equation() {
    let t = 0.6;
    for field in [0.0, 12.0, -20.0f64] {
        for order in [-1.0, 0.0, 1.0] {
            for (more, n, reflect) in [
                (glass(1.5), 1.5, false),
                (String::new(), 1.0, false),
                (MIRROR.into(), 1.0, true),
            ] {
                let s = sys(
                    field,
                    &format!(
                        "SURF 1\n  STOP\n{}{}",
                        grating(t, order, if reflect { -10.0 } else { 10.0 }, &more),
                        plane(2, 0.0)
                    ),
                );
                let want = (field.to_radians().sin() + order * WL * t) / n;
                for r in &trace(&s).rays {
                    assert!(r.status.is_ok());
                    assert!((r.k[1] - want).abs() < 1e-15 && r.k[0].abs() < 1e-15);
                    let kz = (1.0 - want * want).sqrt();
                    assert!((r.k[2] - if reflect { -kz } else { kz }).abs() < 1e-15);
                }
            }
        }
    }
}

/// リトロー配置（2 sin α = mλT）の反射の格子は、光線を来た道へ返す
#[test]
fn littrow_returns_the_beam() {
    let t = 1.2;
    let a = (WL * t / 2.0).asin().to_degrees();
    // 光は +y の側へ進む（sin θ = sin α）ので、次数 −2 α で戻る
    let s = sys(
        0.0,
        &format!(
            "{}  STOP\nSURF 2\n  TYPE COORDBRK\n  DISZ 0\n  PARM 3 {a}\nSURF 3\n{}{}",
            plane(1, 20.0),
            grating(t, 0.0, -10.0, MIRROR),
            plane(4, 0.0)
        ),
    );
    let mut back = 0;
    for order in [-1.0, 1.0] {
        let mut s = s.clone();
        s.edit(|r| {
            r.surfaces[3].grating_mut().unwrap().order = order;
            Ok(())
        })
        .unwrap();
        let q = trace(&s);
        back += usize::from(
            q.rays
                .iter()
                .all(|r| r.status.is_ok() && (r.k[2] + 1.0).abs() < 1e-15 && r.k[1].abs() < 1e-15),
        );
    }
    assert_eq!(back, 1);
}

/// 伝わらない次数の光線は、その面で理由つきで止まる。0 次は通る
#[test]
fn evanescent_order_stops_with_its_reason() {
    let body = |order: f64| {
        format!(
            "SURF 1\n  STOP\n{}{}",
            grating(1.3, order, 10.0, ""),
            plane(2, 0.0)
        )
    };
    let q = trace(&sys(0.0, &body(1.0)));
    for r in &q.rays {
        assert_eq!(r.status, RayStatus::Evanescent { surf: 1 });
        assert_eq!(r.status.name(), "evanescent");
    }
    assert!(trace(&sys(0.0, &body(0.0)))
        .rays
        .iter()
        .all(|r| r.status.is_ok()));
}

/// 空気の屈折率（区間の長さは真空に対する屈折率で数える）
fn air(s: &System) -> f64 {
    lensbench_core::glass::air(WL, s.temperature, s.pressure)
}

/// 平行な格子の対の GDD: −λ³ G T² / (2π c²) · (1 − (sin i + λT)²)^(−3/2)（片道、G は格子の間隔）
#[test]
fn grating_pair_gdd() {
    let (t, gap) = (0.6, 40.0);
    let s = sys(
        0.0,
        &format!(
            "SURF 1\n  STOP\n{}SURF 2\n{}{}",
            grating(t, 1.0, gap, ""),
            grating(t, -1.0, 15.0, ""),
            plane(3, 0.0)
        ),
    );
    // 出る光は入る光と平行
    assert!(trace(&s).rays.iter().all(|r| (r.k[2] - 1.0).abs() < 1e-15));
    // λ・c を µm・µm/fs で
    let c = 0.299792458;
    let cos2: f64 = 1.0 - (WL * t).powi(2);
    let want =
        -WL.powi(3) * gap * 1e3 * t * t / (2.0 * std::f64::consts::PI * c * c) * cos2.powf(-1.5);
    let want = want * air(&s);
    let got = path_gdd(&s, 0, (0.0, 0.0), (0.0, 0.0)).unwrap().unwrap();
    println!("{got} {want}");
    assert!((got / want - 1.0).abs() < 1e-6, "{got} {want}");
    let fd = path_gdd_fd(&s, 0, (0.0, 0.0), (0.0, 0.0)).unwrap().unwrap();
    assert!((fd / want - 1.0).abs() < 1e-6, "{fd} {want}");
}

/// 回折の面の位相も光路長に数える: 平面の Binary 2（Φ = a ρ²、平行光）から L 先の決まった点までの
/// F(y, λ) = √((Y − y)² + L²) + (λ/2π) Φ(y) の停留値の、波長の 2 階微分 −F_yλ² / F_yy
#[test]
fn path_gdd_counts_the_phase_of_a_binary_surface() {
    let (a, norm, gap, py) = (-900.0, 5.0, 60.0, 0.7);
    let s = sys(
        0.0,
        &format!(
            "SURF 1\n  STOP\n  TYPE BINARY_2\n  CURV 0.0\n  PARM 0 1\n  XDAT 1 1\n  XDAT 2 {norm}\n  XDAT 3 {a}\n  DISZ {gap}\n{}",
            plane(2, 0.0)
        ),
    );
    let tau = std::f64::consts::TAU;
    let y = 2.0 * py;
    // Φ/2π の 1・2 階微分 [1/mm]・[1/mm²]
    let (g, h) = (
        2.0 * a * y / (norm * norm) / tau,
        2.0 * a / (norm * norm) / tau,
    );
    let lam = WL * 1e-3;
    let (sin, cos) = (lam * g, (1.0 - (lam * g).powi(2)).sqrt());
    assert!(sin < 0.0);
    let f_yy = cos.powi(3) / gap + lam * h;
    // E″ [1/mm] を fs² に（λ³/(2πc²)、c は mm/fs）
    let want = -g * g / f_yy * lam.powi(3) / (tau * 2.99792458e-4f64.powi(2));
    let want = want * air(&s);
    let got = path_gdd_fd(&s, 0, (0.0, 0.0), (0.0, py)).unwrap().unwrap();
    assert!((got / want - 1.0).abs() < 1e-6, "{got} {want}");
}

fn same(a: &System, b: &System, tol: f64) {
    let (a, b) = (trace(a), trace(b));
    for (x, y) in a.rays.iter().zip(&b.rays) {
        assert!(x.status.is_ok() && y.status.is_ok());
        for c in 0..3 {
            assert!((x.p[c] - y.p[c]).abs() < tol && (x.k[c] - y.k[c]).abs() < tol);
        }
        assert!((x.opl - y.opl).abs() < tol, "{} {}", x.opl, y.opl);
    }
}

fn binary(typ: &str, order: f64, norm: f64, coef: &[f64], more: &str) -> String {
    let mut s = format!(
        "  TYPE {typ}\n  CURV 0.02\n  PARM 0 {order}\n  PARM 1 1e-4\n  XDAT 1 {}\n  XDAT 2 {norm}\n",
        coef.len()
    );
    for (i, a) in coef.iter().enumerate() {
        s += &format!("  XDAT {} {a}\n", i + 3);
    }
    s + "  DISZ 10\n" + more
}

/// Binary 1 の y の 1 次の項は同じ密度の格子と、x² + y² の項は Binary 2 と、曲面の上でも同じ光線・同じ焦点距離
#[test]
fn binary1_agrees_with_the_same_phase_on_other_surfaces() {
    let of = |b: &str| sys(3.0, &format!("SURF 1\n  STOP\n{b}{}", plane(2, 0.0)));
    let g = glass(1.6);
    let tau = std::f64::consts::TAU;
    let flat = |s: String| s.replace("  PARM 1 1e-4\n", "");
    let line = of(&flat(binary(
        "BINARY_1",
        2.0,
        5.0,
        &[0.0, tau * 100.0 * 5.0],
        &g,
    )));
    let lines = of(&grating(0.1, 2.0, 10.0, &g).replace("CURV 0.0", "CURV 0.02"));
    same(&line, &lines, 1e-12);
    // 1 次の項は近軸の量に入らない（曲率だけの焦点距離）
    for s in [&line, &lines] {
        assert!((s.paraxial().efl * 0.6 * 0.02 - 1.0).abs() < 1e-12);
    }
    let xy = of(&binary(
        "BINARY_1",
        -1.0,
        4.0,
        &[0.0, 0.0, 70.0, 0.0, 70.0],
        &g,
    ));
    let r2 = of(&binary("BINARY_2", -1.0, 4.0, &[70.0], &g));
    same(&xy, &r2, 1e-12);
    assert!((xy.paraxial().efl / r2.paraxial().efl - 1.0).abs() < 1e-12);
    assert!((xy.paraxial().efl * 0.6 * 0.02 - 1.0).abs() > 1e-3);
}

/// 裏返し（y 軸のまわりに 180°）: 裏返した玉に、来た道を逆に通すと元の光線に戻る（位相は x の向きだけ裏返る）
#[test]
fn reversed_binary1_and_grating_follow_the_reversed_ray() {
    for face in [
        binary(
            "BINARY_1",
            1.0,
            5.0,
            &[60.0, -90.0, 30.0, 20.0, -15.0, 8.0],
            &glass(1.6),
        ),
        grating(0.2, 1.0, 10.0, &glass(1.6)).replace("CURV 0.0", "CURV 0.02"),
    ] {
        let s = sys(
            3.0,
            &format!("SURF 1\n  STOP\n{face}{}{}", plane(2, 5.0), plane(3, 0.0)),
        );
        let mut d: Surface = s.surfaces[1].clone();
        d.flip_z().unwrap();
        d.mirror_x().unwrap();
        let (a, b) = (
            s.surfaces[1].diffraction().unwrap(),
            d.diffraction().unwrap(),
        );
        for (x, y) in [(1.0, 2.0), (-0.7, 0.4), (2.0, -1.5)] {
            let (p, px, py) = a.phase(x, y);
            let (q, qx, qy) = b.phase(-x, y);
            assert!((p - q).abs() < 1e-12 && (px + qx).abs() < 1e-12 && (py - qy).abs() < 1e-12);
            let (z, w) = (s.surfaces[1].shape().sag(x, y).0, d.shape().sag(-x, y).0);
            assert!((z + w).abs() < 1e-15);
        }
    }
}

/// .zmx の往復で溝の密度の値が変わらない（本/mm で持ち、本/µm で書く）。面の JSON も元に戻る
#[test]
fn values_survive_round_trips() {
    let base = sys(
        0.0,
        &format!(
            "SURF 1\n  STOP\n{}{}",
            grating(0.3, -1.0, 10.0, ""),
            plane(2, 0.0)
        ),
    );
    for lines in [300.0, 1200.0, 831.6, 79.0, 1.0 / 3.0, 2400.1, 53.97, -600.0] {
        let mut s = base.clone();
        s.edit(|r| {
            r.surfaces[1].grating_mut().unwrap().lines_per_mm = lines;
            Ok(())
        })
        .unwrap();
        let raw = zmx::parse_text(&zmx_write::write(&s).unwrap()).unwrap();
        let t = zmx::build(&raw, &Default::default(), &[], None).unwrap();
        assert_eq!(t.surfaces[1].form, s.surfaces[1].form);
    }
    let b1 = sys(
        0.0,
        &format!(
            "SURF 1\n  STOP\n{}{}",
            binary("BINARY_1", 3.0, 7.0, &[1.0, 0.0, 2.5], ""),
            plane(2, 0.0)
        ),
    );
    for s in [&base, &b1] {
        let d = &s.surfaces[1];
        let v = serde_json::to_value(d).unwrap();
        assert_eq!(&serde_json::from_value::<Surface>(v).unwrap(), d);
    }
}

/// レンズ単位がインチの .zmx: Binary 1・2 の正規化半径と非球面の係数は長さ、位相の係数と溝の密度はそのまま
#[test]
fn inch_files_scale_only_lengths() {
    let inch = |body: &str| {
        let t = format!(
            "VERS 260327 42\nMODE SEQ\nUNIT IN X W X CM MR CPMM\nENPD 0.2\nFTYP 0 0 1 1 0 0 0\nYFLN 0\nFWGN 1\n\
             WAVM 1 {WL} 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\nSURF 1\n  STOP\n{body}{}",
            plane(2, 0.0)
        );
        zmx::build(
            &zmx::parse_text(&t).unwrap(),
            &Default::default(),
            &[],
            None,
        )
        .unwrap()
    };
    let s = inch(&binary("BINARY_1", 3.0, 0.5, &[1.0, 2.0], ""));
    let d = &s.surfaces[1];
    let b = d.bin1().unwrap();
    assert_eq!(
        (b.order, b.poly.norm(), b.poly.coef()),
        (3.0, 12.7, &[1.0, 2.0][..])
    );
    assert!((d.asph()[0] - 1e-4 / 25.4).abs() < 1e-18);
    let s = inch(&binary("BINARY_2", 3.0, 0.5, &[1.0, 2.0], ""));
    let b = s.surfaces[1].bin2().unwrap();
    assert_eq!((b.order, b.norm, &b.coef[..]), (3.0, 12.7, &[1.0, 2.0][..]));
    let g = inch(&grating(0.3, 1.0, 1.0, "")).surfaces[1]
        .grating()
        .unwrap();
    assert_eq!((g.lines_per_mm, g.order), (300.0, 1.0));
}

/// 溝の密度・次数・位相の係数はパラメータで読み書きでき、.zmx の番号（`p1` は 本/µm）のピックアップは、ほかの量へ結んでも
/// 本/µm の値で働く
#[test]
fn diffraction_values_are_parameters() {
    use lensbench_core::param::{Kind, Param};
    use lensbench_core::pickup::Pickup;
    let mut s = sys(
        5.0,
        &format!(
            "SURF 1\n  STOP\n{}SURF 2\n{}SURF 3\n{}{}",
            grating(0.6, -1.0, 10.0, &glass(1.5)),
            grating(0.3, 1.0, 10.0, ""),
            binary("BINARY_1", 1.0, 7.0, &[1.0, -30.0, 2.5], ""),
            plane(4, 0.0)
        ),
    );
    let get = |s: &System, n: &str| s.get_param(s.param(n).unwrap()).unwrap();
    assert_eq!(get(&s, "1.lines"), 600.0);
    assert_eq!(get(&s, "1.order"), -1.0);
    assert_eq!(get(&s, "3.phx0y1"), -30.0);
    assert_eq!(get(&s, "3.order"), 1.0);
    for bad in ["3.lines", "1.phx0y1", "4.order"] {
        assert!(s.param(bad).and_then(|p| s.get_param(p)).is_err(), "{bad}");
    }
    // p1 どうし（本/µm）: 倍率 0.5、ずれ 0.01 本/µm
    s.add_pickup(Pickup::new(2, 1, Kind::Parm(1), 0.5, 0.01))
        .unwrap();
    assert!((get(&s, "2.lines") - 310.0).abs() < 1e-12);
    // 本/µm の溝の密度を厚さへ
    s.add_pickup(Pickup {
        from: Some(Kind::Parm(1)),
        ..Pickup::new(3, 1, Kind::Thick, 20.0, 1.0)
    })
    .unwrap();
    assert!((get(&s, "3.t") - 13.0).abs() < 1e-14);
    // 元の溝の密度を変えると、どちらも付いて行く
    let t = s
        .with_params(&[(Param::new(1, Kind::Lines), 700.0)])
        .unwrap();
    assert!((get(&t, "2.lines") - 360.0).abs() < 1e-12);
    assert!((get(&t, "3.t") - 15.0).abs() < 1e-14);
}

/// マルチコンフィグの行（溝の密度・次数・位相の係数）が .zmx で往復する（溝の密度は 本/µm の `PRAM` 1）
#[test]
fn configuration_rows_round_trip() {
    use lensbench_core::param::{Kind, Param};
    use lensbench_formats::zmx::LoadOptions;
    let s = sys(
        0.0,
        &format!(
            "SURF 1\n  STOP\n{}SURF 2\n{}{}",
            grating(0.6, -1.0, 10.0, &glass(1.5)),
            binary("BINARY_1", 1.0, 7.0, &[1.0, -30.0, 2.5], ""),
            plane(3, 0.0)
        ),
    );
    let phase = |n: &str| s.param(n).unwrap().kind;
    for (j, kind, v) in [
        (1, Kind::Lines, [600.0, 831.6]),
        (1, Kind::Order, [-1.0, 2.0]),
        (2, Kind::Order, [1.0, -1.0]),
        (2, phase("2.phx0y1"), [-30.0, 12.5]),
        (2, phase("2.phx2y0"), [2.5, 0.0]),
    ] {
        let p = Param::new(j, kind);
        let mut m = s.clone();
        m.set_config_count(2).unwrap();
        m.set_config_rows(vec![(p, v.to_vec())]).unwrap();
        let text = zmx_write::write(&m).unwrap();
        // 位相の係数は拡張データの番号の行（OpticStudio は `PRAM` の 13 番からの行をファイルから読まない）
        let edva = text.lines().any(|l| l.starts_with("EDVA "));
        assert_eq!(edva, matches!(kind, Kind::Phase(_)), "{text}");
        let raw = zmx::parse_text(&text).unwrap();
        for k in [1, 2] {
            let o = LoadOptions {
                cfg: k,
                ..Default::default()
            };
            let r = zmx::build(&raw, &o, &[], None).unwrap();
            assert_eq!(m.config(k).unwrap().get_param(p).unwrap(), v[k - 1]);
            assert_eq!(r.get_param(p).unwrap(), v[k - 1], "{kind:?}");
            assert_eq!(r.surfaces[j].form, m.config(k).unwrap().surfaces[j].form);
        }
    }
    // 構成のピックアップ: ずれも 本/µm で書き、読むと 本/mm に戻る
    let p = Param::new(1, Kind::Lines);
    let mut m = s.clone();
    m.set_config_count(2).unwrap();
    m.set_config_rows(vec![(p, vec![600.0, 600.0])]).unwrap();
    m.set_config_pickup(p, 2, 1, 0.5, 10.0).unwrap();
    assert_eq!(m.config(2).unwrap().get_param(p).unwrap(), 310.0);
    let raw = zmx::parse_text(&zmx_write::write(&m).unwrap()).unwrap();
    let r = zmx::build(&raw, &LoadOptions::default(), &[], None).unwrap();
    let r = r.config(2).unwrap().get_param(p).unwrap();
    assert!((r - 310.0).abs() < 1e-12, "{r}");
}

/// 位相の係数・項の数が違う 2 つの系を 1 つの .zmx にまとめると、面は 1 組のまま違う係数だけが `EDVA` の行になり、
/// 読み直すと元の系に戻る
#[test]
fn systems_with_other_phases_share_one_file() {
    use lensbench_formats::zmx::LoadOptions;
    let of = |c: &[f64]| {
        sys(
            0.0,
            &format!(
                "SURF 1\n  STOP\n{}{}",
                binary("BINARY_1", 1.0, 7.0, c, &glass(1.5)),
                plane(2, 0.0)
            ),
        )
    };
    let few = of(&[1.0, -30.0]);
    let many = of(&[1.0, 12.5, 2.5, 0.0, -0.75]);
    for ss in [[few.clone(), many.clone()], [many, few]] {
        let text = zmx_write::write_configs(&ss, &[]).unwrap();
        // 項の数（XDAT 1）は 1 つだけなので、多い方の系の数。違う項は y・x²・y²（XDAT の 2 は正規化半径、項は 3 から）
        assert!(text.contains("\n  XDAT 1 5 "), "{text}");
        let rows = text.lines().filter_map(|l| l.strip_prefix("EDVA 1 "));
        let rows: Vec<&str> = rows.map(|l| l.split(' ').nth(3).unwrap()).collect();
        assert_eq!(rows, ["4", "4", "5", "5", "7", "7"]);
        assert!(!text.contains("\nPRAM "), "{text}");
        assert!(!text.contains("\nIGNR "), "{text}");
        let raw = zmx::parse_text(&text).unwrap();
        for (k, s) in ss.iter().enumerate() {
            let o = LoadOptions {
                cfg: k + 1,
                ..Default::default()
            };
            let r = zmx::build(&raw, &o, &[], None).unwrap();
            assert_eq!(r.surfaces[1].form, s.surfaces[1].form);
        }
    }
}
