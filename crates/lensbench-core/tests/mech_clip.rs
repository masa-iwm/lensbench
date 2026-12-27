//! 機構部品で光線をける追跡（mech_clip）が、面と面の間の線分を全部の部品の全部の穴で調べた結果と同じかを見る。
//! 追跡では軸上の範囲で部品を絞り、組の光線がまとめて穴の内側なら飛ばすので、傾け・ずらした部品、
//! 細い穴・太い穴を混ぜて、1 本ずつの追跡とまとめ追跡の両方で比べる。

use lensbench_core::math::*;
use lensbench_core::mech::{Bore, MechPart, Rims};
use lensbench_core::system::{FieldSel, RecSel};
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};
use std::path::PathBuf;

fn a0() -> System {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap()
}

/// 部品の座標の 2 点を結ぶ線分が穴の外の壁に当たるか。追跡の判定とは別の解き方: 穴の z の範囲の区間を細かく分け、
/// 軸からの距離が穴の半径より大きく外形の内側にある点を探す（端の点も見る）
fn clipped_ref(a: V3, b: V3, bore: &Bore, p: &MechPart) -> bool {
    let (z0, z1) = (bore.z0.min(bore.z1), bore.z0.max(bore.z1));
    let dz = b[2] - a[2];
    let (t0, t1) = if dz.abs() < 1e-300 {
        if a[2] < z0 || a[2] > z1 {
            return false;
        }
        (0.0, 1.0)
    } else {
        let (ta, tb) = ((z0 - a[2]) / dz, (z1 - a[2]) / dz);
        let (lo, hi) = (ta.min(tb).max(0.0), ta.max(tb).min(1.0));
        if lo > hi {
            return false;
        }
        (lo, hi)
    };
    let r2 = bore.radius * bore.radius;
    let ro = if p.outer_radius > 0.0 {
        p.outer_radius
    } else {
        f64::INFINITY
    };
    let n = if ro.is_finite() { 400 } else { 1 };
    (0..=n).any(|i| {
        let t = if i == n {
            t1
        } else {
            t0 + (t1 - t0) * i as f64 / n as f64
        };
        let x = a[0] + t * (b[0] - a[0]);
        let y = a[1] + t * (b[1] - a[1]);
        let inside = if p.square {
            x.abs().max(y.abs()) < ro
        } else {
            x.hypot(y) < ro
        };
        x * x + y * y > r2 * (1.0 + 1e-12) && inside
    })
}

/// 決まった並びの乱数（0〜1）
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
}

/// 部品を n 個置いた A0（半分は傾け・ずらし、半分は軸の上で回転なし）
fn with_parts(n: usize, seed: u64) -> System {
    let mut s = a0();
    let img = s.image();
    let mut rng = Lcg(seed);
    let semis: Vec<f64> = (0..s.surfaces.len()).map(|j| s.surfaces[j].semi).collect();
    let mut parts = Vec::new();
    for k in 0..n {
        let j = 1 + (rng.next() * (img - 1) as f64) as usize;
        let plain = k % 2 == 0;
        let semi = semis[j].max(1.0);
        let nb = 1 + (rng.next() * 3.0) as usize;
        // 穴は前の穴の途中から始める（穴の無い所は閉じた壁になり、光を全部止める）。10 個に 1 つは穴の無い細いロッド
        let rod = k % 10 == 9;
        let mut z0 = rng.range(-6.0, 6.0);
        let mut bores: Vec<Bore> = (0..nb)
            .map(|_| {
                let b = Bore {
                    z0,
                    z1: z0 + rng.range(0.5, 8.0),
                    radius: semi * rng.range(0.7, 1.6),
                };
                z0 = rng.range(b.z0, b.z1);
                b
            })
            .collect();
        if rod {
            bores.clear();
        }
        // 3 つに 2 つは外形の寸法があり（丸と角）、光束の端がその外を通る
        let widest = bores.iter().map(|b| b.radius).fold(0.0, f64::max);
        let outer_radius = if rod {
            0.1 * semi
        } else if k % 3 == 0 {
            0.0
        } else {
            widest + 0.02 * semi
        };
        parts.push(MechPart {
            name: format!("p{k}"),
            surface: j,
            offset: if plain {
                [0.0, 0.0, rng.range(-3.0, 3.0)]
            } else {
                [
                    rng.range(-0.5, 0.5),
                    rng.range(-0.5, 0.5),
                    rng.range(-3.0, 3.0),
                ]
            },
            tilt: if plain {
                [0.0; 3]
            } else {
                [rng.range(-4.0, 4.0), rng.range(-4.0, 4.0), 0.0]
            },
            bores,
            length: if rod { 4.0 } else { 0.0 },
            outer_radius,
            hold_radius: 0.0,
            rod_spacing: 0.0,
            square: k % 3 == 2,
            step: String::new(),
            step_flip: false,
            fold_through: false,
            holds: Vec::new(),
            spacers: Vec::new(),
            fold_with: String::new(),
            open_front: false,
            seat_kind: Default::default(),
            necks: Vec::new(),
        });
    }
    s.edit(|p| {
        p.mechanics = parts;
        p.mech_clip = true;
        Ok(())
    })
    .unwrap();
    s
}

/// 部品で切らない追跡の記録から求めた、光線ごとのけられた面（0 はけられていない）と止まった面
fn expected(s: &System, fi: usize, px: &[f64], py: &[f64]) -> Vec<(usize, Option<usize>)> {
    let mut off = s.clone();
    off.edit(|p| {
        p.mech_clip = false;
        Ok(())
    })
    .unwrap();
    let img = off.image();
    let frames: Vec<(V3, M3)> = off
        .mechanics
        .iter()
        .map(|p| p.frame(&off).unwrap())
        .collect();
    let t = off
        .try_trace(FieldSel::Index(fi), px, py, None, Some(img), true)
        .unwrap();
    t.rays
        .iter()
        .enumerate()
        .map(|(i, r)| {
            if let Some(j) = r.status.surf() {
                return (0, Some(j));
            }
            let last = if r.vig != 0 { r.vig } else { img };
            let mut pts: Vec<(usize, V3)> = (1..=last)
                .filter_map(|j| t.rec_at(j).map(|q| (j, q.entry(i).p)))
                .collect();
            // 物体から最初の面まで（無限遠の物体は、来る向きの直線の遠くから）
            let (b, k) = (pts[0].1, t.k0[i]);
            let far = [0, 1, 2].map(|c| b[c] - 1e4 * k[c]);
            pts.insert(0, (0, if off.infinite() { far } else { t.p0[i] }));
            for seg in pts.windows(2) {
                let hit = off.mechanics.iter().zip(&frames).any(|(p, (o, m))| {
                    let (u, w) = (mtv(m, sub(seg[0].1, *o)), mtv(m, sub(seg[1].1, *o)));
                    let rod = Bore {
                        z0: 0.0,
                        z1: p.length,
                        radius: 0.0,
                    };
                    p.bores.iter().any(|bo| clipped_ref(u, w, bo, p))
                        || (p.bores.is_empty() && clipped_ref(u, w, &rod, p))
                });
                if hit {
                    return (seg[1].0, None);
                }
            }
            (r.vig, None)
        })
        .collect()
}

#[test]
fn mech_clip_matches_checking_every_part() {
    let s = with_parts(60, 7);
    // 瞳の格子（まとめ追跡）
    let mut px = Vec::new();
    let mut py = Vec::new();
    let n = 41;
    for a in 0..n {
        for b in 0..n {
            let (x, y) = (
                -1.0 + 2.0 * a as f64 / (n - 1) as f64,
                -1.0 + 2.0 * b as f64 / (n - 1) as f64,
            );
            if x * x + y * y <= 1.0 {
                px.push(x);
                py.push(y);
            }
        }
    }
    let (mut mech, mut passed) = (0, 0);
    for fi in 0..s.fields.len() {
        let want = expected(&s, fi, &px, &py);
        let got = s
            .try_trace(FieldSel::Index(fi), &px, &py, None, None, false)
            .unwrap();
        for (i, (r, &(vig, stop))) in got.rays.iter().zip(&want).enumerate() {
            assert_eq!(r.status.surf(), stop, "field {fi} ray {i}");
            if stop.is_none() {
                assert_eq!(r.vig, vig, "field {fi} ray {i} ({}, {})", px[i], py[i]);
            }
        }
        // 1 本ずつの追跡（組の幅 1）も同じ
        for i in (0..px.len()).step_by(37) {
            let one = s
                .try_trace(
                    FieldSel::Index(fi),
                    &px[i..=i],
                    &py[i..=i],
                    None,
                    None,
                    false,
                )
                .unwrap();
            assert_eq!(one.rays[0].vig, got.rays[i].vig, "field {fi} ray {i} alone");
        }
        let optical = expected_optical(&s, fi, &px, &py);
        for (r, o) in got.rays.iter().zip(&optical) {
            if r.vig == 0 {
                passed += 1;
            } else if r.vig != *o {
                mech += 1;
            }
        }
    }
    // 部品で切れる光線も、通る光線もある
    assert!(mech > 100 && passed > 100, "mech {mech} passed {passed}");
}

/// 部品で切らないときのけられた面
fn expected_optical(s: &System, fi: usize, px: &[f64], py: &[f64]) -> Vec<usize> {
    let mut off = s.clone();
    off.edit(|p| {
        p.mech_clip = false;
        Ok(())
    })
    .unwrap();
    off.try_trace(FieldSel::Index(fi), px, py, None, None, false)
        .unwrap()
        .rays
        .iter()
        .map(|r| r.vig)
        .collect()
}

/// けられたかを見ない追跡では部品の判定を省いても、位置・方向・光路長が同じビット。部品の縁までの余裕も、区間の両端だけを
/// 記録して最後の区間で止めた追跡から、全面を記録した追跡と同じビットで求まる
#[test]
fn skipping_the_part_check_keeps_the_rays_and_margins() {
    let s = with_parts(60, 7);
    let free = s.without_mech_clip().unwrap();
    assert!(!free.mech_clip);
    let (px, py): (Vec<f64>, Vec<f64>) = (0..400)
        .map(|i| {
            let (r, a) = ((i as f64 / 399.0).sqrt(), 2.4 * i as f64);
            (r * a.cos(), r * a.sin())
        })
        .unzip();
    let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    let mut n = 0;
    for fi in 0..s.fields.len() {
        let trace = |s: &System, last: Option<usize>, rec: RecSel| {
            s.try_trace(FieldSel::Index(fi), &px, &py, None, last, rec)
                .unwrap()
        };
        let clip = trace(&s, None, RecSel::All);
        let all = trace(&free, None, RecSel::All);
        for (a, b) in clip.rays.iter().zip(&all.rays) {
            assert_eq!(a.status.surf(), b.status.surf());
            assert_eq!(bits(&a.xyz), bits(&b.xyz));
            assert_eq!(bits(&a.lmn), bits(&b.lmn));
            assert_eq!(a.opl.to_bits(), b.opl.to_bits());
        }
        let rims = Rims::new(&s).unwrap();
        let vig: Vec<usize> = clip.rays.iter().map(|r| r.vig).collect();
        let to = vig.iter().copied().filter(|&v| v > 0);
        let rec = Rims::record(&s, to);
        let short = trace(&free, rec.last().copied(), RecSel::Surfs(&rec));
        let cut = rims.cutting(&vig, &clip);
        assert_eq!(cut, rims.cutting(&vig, &short));
        for rim in &cut {
            assert_eq!(
                bits(&rims.margins(&clip, rim)),
                bits(&rims.margins(&short, rim))
            );
            n += 1;
        }
    }
    assert!(n > 3, "{n}");
}
