//! 実光線エイミング: 本数が多いとき（格子の光線から初期値を当てはめ、ヤコビアンを固定して反復する）と
//! 少ないとき（光線ごとのニュートン法）で、絞りでの位置が同じ許容差で目標に合い、互いに一致する。

use std::path::PathBuf;

use lensbench_core::system::{Aiming, Launch};
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};

#[test]
fn many_rays_agree_with_few_rays() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    // 2000 本（当てはめを使う）を 250 本ずつ（使わない）と比べる。瞳の外の光線も含む
    let n = 2000;
    let px: Vec<f64> = (0..n)
        .map(|i| ((i * 7919) % 1000) as f64 / 1000.0 * 2.4 - 1.2)
        .collect();
    let py: Vec<f64> = (0..n)
        .map(|i| ((i * 104729) % 1000) as f64 / 1000.0 * 2.4 - 1.2)
        .collect();
    for name in ["A0", "A2", "B4", "C0", "E1"] {
        let opt = LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        };
        let mut s =
            zmx::load_with(&root.join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap();
        s.edit_raw(|p| {
            p.aiming = Aiming::Real;
            Ok(())
        })
        .unwrap();
        let st = s.stop();
        let (rx, ry) = s.stop_radius();
        let r = rx.abs().max(ry.abs()).max(1.0);
        for fi in 0..s.fields.len() {
            let f = FieldSel::Index(fi);
            let all = s.try_trace(f, &px, &py, None, Some(st), false).unwrap();
            let mut ok = 0;
            for c in (0..n).step_by(250) {
                let part = s
                    .try_trace(f, &px[c..c + 250], &py[c..c + 250], None, Some(st), false)
                    .unwrap();
                for (k, b) in part.rays.iter().enumerate() {
                    let a = &all.rays[c + k];
                    assert_eq!(
                        (a.status, a.vig),
                        (b.status, b.vig),
                        "{name} 視野 {fi} 光線 {}",
                        c + k
                    );
                    if a.status.surf().is_some() || a.vig != 0 {
                        continue;
                    }
                    ok += 1;
                    let i = c + k;
                    for (x, t) in [(a.xyz[0], px[i] * rx), (a.xyz[1], py[i] * ry)] {
                        assert!(
                            (x - t).abs() <= 1e-12 * r,
                            "{name} 視野 {fi} 光線 {i}: {x} {t}"
                        );
                    }
                    for j in 0..3 {
                        assert!(
                            (a.xyz[j] - b.xyz[j]).abs() <= 2e-12 * r,
                            "{name} 視野 {fi} 光線 {i}: {:?} {:?}",
                            a.xyz,
                            b.xyz
                        );
                    }
                }
            }
            assert!(ok > n / 2, "{name} 視野 {fi}: 通った光線が少ない ({ok})");
        }
    }
}

/// 絞りの半径が 0.005 mm ほどの小さい系（A0 を 1/1000 に縮めた）でも、縁に狙った光線（瞳の単位円の上）が
/// 狙いの許容と開口の判定の余裕のずれでけられない（どちらも絞りの半径に対する比）
#[test]
fn rim_rays_pass_in_a_tiny_system() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let b = std::fs::read(root.join("tests/refs/A0/system.zmx")).unwrap();
    let u: Vec<u16> = b[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let t = String::from_utf16(&u).unwrap();
    let k = 1e-3;
    let num = |w: &str| -> String {
        match w.parse::<f64>() {
            Ok(v) => format!("{:e}", v),
            Err(_) => w.to_string(),
        }
    };
    let scaled: Vec<String> = t
        .split("\r\n")
        .map(|l| {
            let w: Vec<&str> = l.split(' ').collect();
            let key = l.trim_start();
            let f = if key.starts_with("CURV ") {
                1.0 / k
            } else if key.starts_with("DISZ ")
                || key.starts_with("DIAM ")
                || key.starts_with("MEMA ")
                || key.starts_with("ENPD ")
            {
                k
            } else {
                return l.to_string();
            };
            // 最初の数（キーワードの次）だけを縮める（INFINITY はそのまま）
            let mut w: Vec<String> = w.iter().map(|x| x.to_string()).collect();
            let i = w.iter().position(|x| !x.is_empty()).unwrap() + 1;
            if let Ok(v) = w[i].parse::<f64>() {
                w[i] = num(&(v * f).to_string());
            }
            w.join(" ")
        })
        .collect();
    let dir = std::env::temp_dir().join(format!("lb-aim-tiny-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.zmx");
    let mut out = vec![0xff, 0xfe];
    out.extend(
        scaled
            .join("\r\n")
            .encode_utf16()
            .flat_map(u16::to_le_bytes),
    );
    std::fs::write(&f, out).unwrap();
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let mut s = zmx::load_with(&f, &opt).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    s.edit_raw(|p| {
        p.aiming = Aiming::Real;
        Ok(())
    })
    .unwrap();
    let (rx, ry) = s.stop_radius();
    assert!(rx.abs().max(ry.abs()) < 0.01, "{rx} {ry}");
    let n = 64;
    let px: Vec<f64> = (0..n)
        .map(|i| (i as f64 / n as f64 * std::f64::consts::TAU).cos())
        .collect();
    let py: Vec<f64> = (0..n)
        .map(|i| (i as f64 / n as f64 * std::f64::consts::TAU).sin())
        .collect();
    for fi in 0..s.fields.len() {
        let tr = s
            .try_trace(FieldSel::Index(fi), &px, &py, None, None, false)
            .unwrap();
        for (i, r) in tr.rays.iter().enumerate() {
            assert!(
                r.status.surf().is_none() && r.vig == 0,
                "視野 {fi} 光線 {i}: {:?} {}",
                r.status,
                r.vig
            );
        }
    }
}

/// 入射瞳の径だけを 1e-3〜1e-6 倍にした系（絞りがごく小さい）でも、狙いが丸めで止まらずに届く（許容の大きさに
/// 光線がたどる長さに対する丸めの下限がある）
#[test]
fn aiming_converges_with_a_tiny_stop() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for name in ["A1", "E1"] {
        let b = std::fs::read(root.join(format!("tests/refs/{name}/system.zmx"))).unwrap();
        let u: Vec<u16> = b[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let t = String::from_utf16(&u).unwrap();
        let at = t.find("\nENPD ").unwrap() + 1;
        let end = at + t[at..].find('\r').unwrap();
        let d: f64 = t[at + 5..end].trim().parse().unwrap();
        for k in [1e-3, 1e-6] {
            let t = format!("{}ENPD {:e}{}", &t[..at], d * k, &t[end..]);
            let dir =
                std::env::temp_dir().join(format!("lb-aim-stop-{name}-{k}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let f = dir.join("a.zmx");
            let mut out = vec![0xff, 0xfe];
            out.extend(t.encode_utf16().flat_map(u16::to_le_bytes));
            std::fs::write(&f, out).unwrap();
            let opt = LoadOptions {
                cfg: 1,
                catalog_dirs: vec![root.join("tests/glass")],
                ..Default::default()
            };
            let mut s = zmx::load_with(&f, &opt).unwrap();
            std::fs::remove_dir_all(&dir).ok();
            s.edit_raw(|p| {
                p.aiming = Aiming::Real;
                Ok(())
            })
            .unwrap();
            // 少ない光線（光線ごとのニュートン法）と多い光線（当てはめから反復する）の両方
            let n = 600;
            let mut px: Vec<f64> = (0..n)
                .map(|i| ((i * 7919) % 1000) as f64 / 1000.0 * 2.0 - 1.0)
                .collect();
            let mut py: Vec<f64> = (0..n)
                .map(|i| ((i * 104729) % 1000) as f64 / 1000.0 * 2.0 - 1.0)
                .collect();
            for (x, y) in px.iter_mut().zip(py.iter_mut()) {
                let r = x.hypot(*y);
                if r > 1.0 {
                    (*x, *y) = (*x / r, *y / r);
                }
            }
            let few = (
                vec![0.0, 1.0, -1.0, 0.0, 0.0, 0.5, 0.7],
                vec![0.0, 0.0, 0.0, 1.0, -1.0, 0.5, -0.7],
            );
            for (px, py) in [(&few.0, &few.1), (&px, &py)] {
                for fi in 0..s.fields.len() {
                    let tr = s
                        .try_trace(FieldSel::Index(fi), px, py, None, None, false)
                        .unwrap_or_else(|e| panic!("{name} ×{k} 視野 {fi}: {e}"));
                    for (i, r) in tr.rays.iter().enumerate() {
                        assert!(
                            r.status.surf().is_none(),
                            "{name} ×{k} 視野 {fi} 光線 {i}: {:?}",
                            r.status
                        );
                    }
                }
            }
        }
    }
}

/// 絞りの一部に光が届かない系（入射瞳の外側へ行くと、絞りの上の点が行き過ぎて戻る）では、届く光線だけが通り、残りは
/// 失敗になる。絞りの同じ点を通る、反対側の縁から入る別の光線（像面で 50 mm 離れる）を混ぜない
#[test]
fn rays_stay_on_the_branch_of_the_pupil_centre() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let mut s = zmx::load_with(&root.join("tests/refs/Z1/system.zmx"), &opt).unwrap();
    s.edit_raw(|p| {
        p.aiming = Aiming::Paraxial;
        Ok(())
    })
    .unwrap();
    // 本数の少ない束と多い束（初期値の作り方が違う）
    for m in [12i32, 24] {
        let (px, py): (Vec<f64>, Vec<f64>) = (-m..=m)
            .flat_map(|i| (-m..=m).map(move |j| (i, j)))
            .filter(|(i, j)| i * i + j * j <= m * m)
            .map(|(i, j)| (i as f64 / m as f64, j as f64 / m as f64))
            .unzip();
        for w in 0..3 {
            let f = FieldSel::Index(2);
            let chief = s
                .try_trace(f, &[0.0], &[0.0], Some(w), None, false)
                .unwrap();
            let c = chief.rays[0].xyz;
            let t = s.try_trace(f, &px, &py, Some(w), None, false).unwrap();
            let ok: Vec<_> = (t.rays.iter())
                .filter(|r| r.status.surf().is_none())
                .collect();
            let far = (ok.iter())
                .map(|r| (r.xyz[0] - c[0]).hypot(r.xyz[1] - c[1]))
                .fold(0.0, f64::max);
            assert!(far < 3.0, "{m} 波長 {w}: {far}");
            let part = ok.len() as f64 / px.len() as f64;
            assert!((0.88..0.92).contains(&part), "{m} 波長 {w}: {part}");
        }
    }
}

/// 面 i の .zmx の行（曲率 c・厚さ t・屈折率 n（1 は空気）・偶数次非球面の係数 a）
fn surf(i: usize, c: f64, t: f64, n: f64, a: &[f64]) -> String {
    let kind = if a.is_empty() { "STANDARD" } else { "EVENASPH" };
    let mut s = format!("SURF {i}\n  TYPE {kind}\n  CURV {c}\n  DISZ {t}\n");
    for (k, v) in a.iter().enumerate() {
        s += &format!("  PARM {} {v}\n", k + 1);
    }
    if n > 1.0 {
        s += &format!("  GLAS ___BLANK 1 0 {n} 50 0 0 0 0 0\n");
    }
    s
}

/// 瞳の中心の光線が、近軸の初期値からも視野の継続法でも解けない視野（面どうしが瞳の外で交わり、光路長が減って見える）でも、
/// 折り返しの向こう側の光線を混ぜない。面 1 の点は瞳の座標と同じ向きに並ぶ
#[test]
fn rays_do_not_cross_the_fold_when_the_centre_is_hard_to_solve() {
    let asph = [0.0, 1.7e-6, -2e-10, -7e-13, 1.7e-15];
    let txt = [
        "VERS 230101 0\nMODE SEQ\nFLOA\nRAIM 0 1 1 1 0 0 0 0 0 1\nFTYP 0 0 2 1 0 0 0\n\
         XFLN 0 0\nYFLN 0 9\nWAVM 1 0.5876 1\nPWAV 1\n"
            .to_string(),
        surf(0, 0.0, 130.0, 1.0, &[]),
        surf(1, 0.015, 6.5, 1.7, &[]),
        surf(2, -0.0013, 7.0, 1.0, &[]),
        surf(3, 0.022, 4.7, 1.77, &[]),
        surf(4, 0.002, 22.0, 1.0, &asph),
        surf(5, -0.0083, 4.3, 1.73, &[]),
        surf(6, 0.0092, 14.0, 1.0, &[]),
        surf(7, 0.0, 5.0, 1.0, &[]) + "  STOP\n  DIAM 12.5 1 0 0 1\n",
        surf(8, 0.0, 0.0, 1.0, &[]),
    ]
    .concat();
    let s = zmx::load_text_with(&txt, "fold.zmx".as_ref(), &LoadOptions::default()).unwrap();
    assert_eq!(s.stop(), 7);
    let (rx, ry) = s.stop_radius();
    assert!((rx.abs() - 12.5).abs() < 1e-9, "{rx}");
    let m = 6i32;
    let at: Vec<(i32, i32)> = (-m..=m)
        .flat_map(|i| (-m..=m).map(move |j| (i, j)))
        .filter(|(i, j)| i * i + j * j <= m * m)
        .collect();
    let (px, py): (Vec<f64>, Vec<f64>) = (at.iter())
        .map(|&(i, j)| (i as f64 / m as f64, j as f64 / m as f64))
        .unzip();
    let x: Vec<f64> = px.iter().map(|p| p * rx).collect();
    let y: Vec<f64> = py.iter().map(|p| p * ry).collect();
    for fi in 0..2 {
        let f = FieldSel::Index(fi);
        let (hx, hy) = s.hxhy(fi);
        let spec = s.object_spec(hx, hy).unwrap();
        let all = s.try_trace(f, &px, &py, None, Some(1), false).unwrap();
        // 絞りの面の座標で直接渡しても同じ
        let stop = Launch::Stop { spec, x: &x, y: &y };
        let direct = s.trace_launch(&stop, s.primary, Some(1), false);
        for (way, t) in [("瞳座標", &all), ("絞りの座標", &direct)] {
            let hit: std::collections::HashMap<_, _> = (at.iter().copied())
                .zip(t.rays.iter().map(|r| {
                    assert!(r.status.surf().is_none(), "{way} 視野 {fi}: {:?}", r.status);
                    r.xyz
                }))
                .collect();
            let mut n = 0;
            for (&(i, j), a) in &hit {
                if let (Some(b), Some(c)) = (hit.get(&(i + 1, j)), hit.get(&(i, j + 1))) {
                    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                    assert!(area > 0.0, "{way} 視野 {fi} 瞳 ({i}, {j})/{m}: {area}");
                    n += 1;
                }
            }
            assert!(n > 80, "{way} 視野 {fi}: {n}");
        }
    }
}

/// 瞳の中心に光が届かず、近軸の入射瞳の中心の光線が初めから折り返しの向こう側にある視野: 絞りの面の座標で直接渡しても、
/// 向こう側の光線を返さない。通る光線は、瞳座標で追ったときと同じ光線
#[test]
fn stop_points_do_not_take_the_far_side_when_the_centre_is_dark() {
    let txt = [
        "VERS 230101 0\nMODE SEQ\nFLOA\nRAIM 0 1 1 1 0 0 0 0 0 1\nFTYP 0 0 1 1 0 0 0\n\
         XFLN 0\nYFLN 27.3\nWAVM 1 0.5893 1\nPWAV 1\n"
            .to_string(),
        "SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n".to_string(),
        surf(1, 0.0195, 9.0, 1.62, &[]),
        surf(2, 0.0067, 1.0, 1.0, &[]),
        surf(3, 0.0076, 8.0, 1.62, &[]),
        surf(4, -0.0065, 5.7, 1.0, &[]),
        surf(5, -0.0174, 9.0, 1.69, &[]),
        surf(6, -0.0327, 5.0, 1.6, &[]),
        surf(7, 0.0254, 6.5, 1.0, &[]),
        surf(8, 0.0, 5.0, 1.0, &[]) + "  STOP\n  DIAM 18 1 0 0 1\n",
        surf(9, 0.0, 0.0, 1.0, &[]),
    ]
    .concat();
    let s = zmx::load_text_with(&txt, "dark.zmx".as_ref(), &LoadOptions::default()).unwrap();
    let (rx, ry) = s.stop_radius();
    let m = 6i32;
    let (px, py): (Vec<f64>, Vec<f64>) = (-m..=m)
        .flat_map(|i| (-m..=m).map(move |j| (i, j)))
        .filter(|(i, j)| i * i + j * j <= m * m)
        .map(|(i, j)| (i as f64 / m as f64, j as f64 / m as f64))
        .unzip();
    let x: Vec<f64> = px.iter().map(|p| p * rx).collect();
    let y: Vec<f64> = py.iter().map(|p| p * ry).collect();
    let all = s
        .try_trace(FieldSel::Index(0), &px, &py, None, Some(1), false)
        .unwrap();
    let (hx, hy) = s.hxhy(0);
    let spec = s.object_spec(hx, hy).unwrap();
    let stop = Launch::Stop { spec, x: &x, y: &y };
    let direct = s.trace_launch(&stop, s.primary, Some(1), false);
    let c = px.iter().zip(&py).position(|(a, b)| *a == 0.0 && *b == 0.0);
    let ok = |r: &lensbench_core::trace::RayOut| r.status.surf().is_none();
    let whole = s
        .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
        .unwrap();
    let c = &whole.rays[c.unwrap()];
    assert!(!ok(c), "瞳の中心に光が届く系になった");
    let n = all.rays.iter().filter(|r| ok(r)).count();
    assert!(n > 10, "{n}");
    for (i, (a, b)) in all.rays.iter().zip(&direct.rays).enumerate() {
        if ok(b) {
            let d = (a.xyz[0] - b.xyz[0]).hypot(a.xyz[1] - b.xyz[1]);
            assert!(ok(a) && d < 1e-6, "瞳 ({}, {}): {d}", px[i], py[i]);
        }
    }
}

/// 折り返しが島になっている視野: 島の周りを隣から隣へたどると、行列式の符号を変えずに、絞りの同じ点を通る別の光線に着く。
/// 瞳の中心の光線からつながらない光線は失敗にする
#[test]
fn rays_beyond_a_fold_island_fail() {
    let s = island(32.0, 25.6);
    let ok = |r: &lensbench_core::trace::RayOut| r.status.surf().is_none();
    // 数本だけ追っても、瞳の格子の束で追っても
    let few = ([0.0, 0.0, 0.1, 0.0], [0.0, -0.03, 0.0, -0.1]);
    let t = s
        .try_trace(FieldSel::Index(0), &few.0, &few.1, None, None, false)
        .unwrap();
    assert!(t.rays[..3].iter().all(ok), "{:?}", t.rays);
    assert_eq!(t.rays[3].status.name(), "aim_failed", "{:?}", t.rays[3]);
    let m = 12i32;
    let (px, py): (Vec<f64>, Vec<f64>) = (-m..=m)
        .flat_map(|i| (-m..=m).map(move |j| (i, j)))
        .filter(|(i, j)| i * i + j * j <= m * m)
        .map(|(i, j)| (i as f64 / m as f64, j as f64 / m as f64))
        .unzip();
    let t = s
        .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
        .unwrap();
    let pass = |below: bool| {
        (t.rays.iter().zip(&py))
            .filter(|(r, y)| ok(r) && (**y < -0.05) == below)
            .count()
    };
    // 島は瞳の中心のすぐ下にあり、その下を通る光線は、どれも像面の 60〜100 mm に着く別の光線
    let (up, down) = (pass(false), pass(true));
    println!("通る光線: 上 {up}、下 {down} / {}", px.len());
    assert_eq!(down, 0);
    assert!(up > 210, "{up}");
}

/// 向こうの枝が絞りの中心の手前で折り返す系（中心へ戻す途中で途切れる）と、当てはめの初期値から 1 歩で向こうの枝へ飛ぶ系。
/// 1 本だけ追っても別の光線を返さない
#[test]
fn far_branches_that_end_before_the_centre_fail() {
    for (field, epd, y) in [(29.6, 27.2, -0.3), (31.2, 19.2, -0.2)] {
        let s = island(field, epd);
        for py in [vec![y], vec![0.0, y]] {
            let px = vec![0.0; py.len()];
            let t = s
                .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
                .unwrap();
            let r = t.rays.last().unwrap();
            assert_eq!(r.status.name(), "aim_failed", "画角 {field}: {r:?}");
            if py.len() > 1 {
                assert_eq!(t.rays[0].status.name(), "ok", "画角 {field}");
            }
        }
    }
}

/// 折り返しが島になっている系（非球面の両凸レンズと、後ろの絞り）。画角 [度]・入射瞳径 [mm] を変えて使う
fn island(field: f64, epd: f64) -> System {
    let txt = [
        format!(
            "VERS 230101 0\nMODE SEQ\nENPD {epd}\nRAIM 0 2 1 1 0 0 0 0 0 1\nFTYP 0 0 1 1 0 0 0\n\
         XFLN 0\nYFLN {field}\nWAVM 1 0.5876 1\nPWAV 1\n"
        ),
        "SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n".to_string(),
        surf(1, 1.0 / 30.0, 8.0, 1.691, &[0.0, -1e-6, 3e-9, -2e-12]) + "  CONI -0.6\n",
        surf(2, -1.0 / 120.0, 5.0, 1.0, &[0.0, 4e-6]),
        surf(3, 0.0, 26.64, 1.0, &[]) + "  STOP\n",
        surf(4, 0.0, 0.0, 1.0, &[]),
    ]
    .concat();
    let s = zmx::load_text_with(&txt, "island.zmx".as_ref(), &LoadOptions::default()).unwrap();
    assert_eq!(s.aiming, Aiming::Real);
    s
}

/// 絞りの中心に光が届かない視野: 中心の近くの絞りの点に届く光線は失敗にせず、届かない点には、レンズの端（面 1 の
/// y = −22 mm の辺り）を通る別の光線を返さない。1 本だけ追っても、まとめて追っても同じ
#[test]
fn rays_pass_where_light_arrives_when_the_centre_is_dark() {
    // 画角、入射瞳径、届く瞳座標の下限（その 0.1 上からは必ず届く）
    for (field, epd) in [(33.0, 16.0), (33.0, 20.0), (34.7, 20.0), (36.0, 24.0)] {
        let s = island(field, epd);
        let py: Vec<f64> = (-10..=10).map(|i| f64::from(i) / 10.0).collect();
        let px = vec![0.0; py.len()];
        // 光線ごとの、面 1 の y（像面まで通らなければ None）
        let run = |px: &[f64], py: &[f64]| -> Vec<Option<f64>> {
            let to = |last| {
                s.try_trace(FieldSel::Index(0), px, py, None, last, false)
                    .unwrap()
                    .rays
            };
            let ends = to(None).into_iter().zip(to(Some(1)));
            ends.map(|(a, b)| a.status.surf().is_none().then_some(b.xyz[1]))
                .collect()
        };
        for (y1, y) in run(&px, &py).into_iter().zip(&py) {
            let at = format!("画角 {field}・入射瞳径 {epd}・瞳 {y}: {y1:?}");
            assert_eq!(y1, run(&[0.0], &[*y])[0], "{at}");
            // 中心より下の点に届くのは、レンズの端の別の光線だけ
            assert!(*y > 0.0 || y1.is_none(), "{at}");
            assert!(*y < 0.45 || y1.is_some(), "{at}");
            assert!(y1.is_none_or(|v| v > -12.0), "{at}");
        }
    }
}
