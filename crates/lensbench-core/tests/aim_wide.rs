//! 超広角の系の光線エイミング: 近軸の入射瞳から狙うと絞りまで届かない光線を、継続法で解き直す。
//!
//! 基準は tests/aim_wide/W2（独自処方の超広角の系: 強い負のメニスカス + 正の玉 + 絞り + 正の玉、視野 y 0・40・60°・
//! (10°, 78°)、近軸の光線エイミング、2 波長。OpticStudio 2026 R1.01 で開いて保存した system.zmx と BatchRayTrace の
//! rays.npz（定義した視野と 2 つの正規化視野 × 11×11 の瞳）・ops.json）。
//! OpticStudio が通した光線は lensbench もすべて通り、像面の交点がエイミングの収束の範囲で一致する。
//! OpticStudio が止める縁の光線を lensbench が通すことはある（解き直しで絞りに届く光線が見つかるもの）。

use std::path::PathBuf;

use lensbench_core::surface::{SurfType, Surface};
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};
use ndarray::{Array2, Array4};
use ndarray_npy::NpzReader;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/aim_wide/W2")
}

#[test]
fn wide_angle_rays_are_aimed_like_opticstudio() {
    let s = zmx::load_with(
        &dir().join("system.zmx"),
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
    )
    .unwrap();
    let mut npz = NpzReader::new(std::fs::File::open(dir().join("rays.npz")).unwrap()).unwrap();
    let hxy: Array2<f64> = npz.by_name("hx_hy").unwrap();
    let pp: Array2<f64> = npz.by_name("px_py").unwrap();
    let img: Array4<f64> = npz.by_name("img").unwrap();
    let px: Vec<f64> = pp.column(0).to_vec();
    let py: Vec<f64> = pp.column(1).to_vec();
    let (mut dp, mut n, mut extra) = (0.0f64, 0, 0);
    // 定義した 4 つの視野
    for h in 0..4 {
        for w in 0..img.shape()[1] {
            let t = s
                .try_trace(
                    FieldSel::Norm(hxy[[h, 0]], hxy[[h, 1]]),
                    &px,
                    &py,
                    Some(w),
                    None,
                    false,
                )
                .unwrap();
            for (i, r) in t.rays.iter().enumerate() {
                // 列は x y z l m n opd opd_chief err vig
                let os_ok = img[[h, w, i, 8]] == 0.0;
                if os_ok {
                    assert!(
                        r.status.is_ok(),
                        "視野 {h} 波長 {w} 光線 {i}: OpticStudio は通る"
                    );
                    for j in 0..3 {
                        dp = dp.max((r.xyz[j] - img[[h, w, i, j]]).abs());
                    }
                    n += 1;
                } else if r.status.is_ok() {
                    extra += 1;
                }
            }
        }
    }
    println!("光線 {n} 本、像面の交点の差 {dp:.1e} mm、OpticStudio が止めて lensbench が通す光線 {extra} 本");
    assert!(n > 600, "{n}");
    assert!(dp < 1e-7, "{dp:e}");
}

/// 90° を超える視野（物体側の後ろから来る光）: 光線は向きどおり（n < 0）に進み、面 1 の球（頂点側の半球）に
/// 下から当たる（OpticStudio 付属の 210° 広角レンズの 105° の視野と同じ根の選び方。OpticStudio と 1.7e-9 mm で一致）
#[test]
fn field_beyond_90_degrees_hits_the_vertex_side_cap() {
    let txt = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 2 1 0 0 0\n\
XFLN 0 0\nYFLN 0 105\nFWGN 1 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  TYPE STANDARD\n  CURV 0.002777777777777778\n  DISZ 20\n\
SURF 2\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let s = zmx::build(
        &zmx::parse_text(txt).unwrap(),
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        &[],
        None,
    )
    .unwrap();
    let t = s
        .try_trace(FieldSel::Index(1), &[0.0], &[0.0], None, Some(1), false)
        .unwrap();
    let r = &t.rays[0];
    assert!(r.status.is_ok());
    // 向き: y 0.966、z −0.259
    assert!(
        (r.lmn[1] - 105f64.to_radians().sin()).abs() < 1e-12,
        "{:?}",
        r.lmn
    );
    assert!(
        (r.lmn[2] - 105f64.to_radians().cos()).abs() < 1e-12,
        "{:?}",
        r.lmn
    );
    // 半径 360 の球の頂点側（z < R）で、y < 0 の側に当たる
    let (y, z) = (r.xyz[1], r.xyz[2]);
    assert!(z < 360.0 && y < 0.0, "{:?}", r.xyz);
    assert!(((360.0 - z).powi(2) + y * y - 360.0 * 360.0).abs() < 1e-6);
}

/// 1 本だけ追う光線も、まとめて追うときと同じに絞りまで解ける（近軸の初期値で絞りまで届かない縁の光線を、主光線から
/// 継続法で解き直す。前は 1 本では隣の解けた光線が無く、視野 0.5〜0.6 の瞳の下側が面 2 の全反射と出ていた）
#[test]
fn a_single_ray_is_aimed_like_a_batch() {
    let s = zmx::load_with(
        &dir().join("system.zmx"),
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
    )
    .unwrap();
    for (hy, py) in [(0.51, -0.9), (0.56, -0.6), (0.6, -0.2), (0.6, -1.0)] {
        let f = FieldSel::Norm(0.0, hy);
        let one = s.try_trace(f, &[0.0], &[py], None, None, false).unwrap();
        let all = s
            .try_trace(f, &[0.0, 0.0, 0.0], &[0.0, py / 2.0, py], None, None, false)
            .unwrap();
        let (r1, r3) = (&one.rays[0], &all.rays[2]);
        assert!(
            r1.status.is_ok() && r3.status.is_ok(),
            "{hy} {py}: {:?} {:?}",
            r1.status,
            r3.status
        );
        for j in 0..3 {
            assert!(
                (r1.xyz[j] - r3.xyz[j]).abs() < 1e-7,
                "{hy} {py}: {:?} {:?}",
                r1.xyz,
                r3.xyz
            );
        }
    }
}

/// 光線が通るかどうかは、一緒に追う光線（束）によらない。視野 (10°, 78°) の瞳の格子を 1 束で追うのと、行の順に
/// 小さな束に分けて追うのとで比べる。前は束の大きさ・刻みが束の光線の座標の最大で決まり、瞳の下側だけの束は
/// 1 本も解けずに全部落ちていた（51 本ずつで 3 割）。今は絞りの円の格子の解（系に持つ）を初期値と継続法の種に使う。
/// 全反射の始まる縁で、解き直しの届き方の違いで入れ替わる光線は少し残る
#[test]
fn passing_rays_do_not_depend_on_the_bundle() {
    let s = zmx::load_with(
        &dir().join("system.zmx"),
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
    )
    .unwrap();
    let ng = 160;
    let (mut px, mut py) = (vec![], vec![]);
    for iy in 0..ng {
        for ix in 0..ng {
            let x = -1.0 + (ix as f64 + 0.5) * 2.0 / ng as f64;
            let y = -1.0 + (iy as f64 + 0.5) * 2.0 / ng as f64;
            if x * x + y * y <= 1.0 {
                px.push(x);
                py.push(y);
            }
        }
    }
    let n = px.len();
    let ok = |a: &[f64], b: &[f64]| -> Vec<bool> {
        s.try_trace(FieldSel::Index(3), a, b, Some(0), None, false)
            .unwrap()
            .rays
            .iter()
            .map(|r| r.status.is_ok())
            .collect()
    };
    let full = ok(&px, &py);
    let nf = full.iter().filter(|&&v| v).count();
    assert!(nf > n / 2, "{nf} / {n}");
    for c in [n.div_ceil(4), 2000, 300, 40] {
        let mut v = vec![];
        let mut lost = 0;
        for j in (0..n).step_by(c) {
            let e = (j + c).min(n);
            let r = ok(&px[j..e], &py[j..e]);
            let g = r.iter().filter(|&&x| x).count();
            let gf = full[j..e].iter().filter(|&&x| x).count();
            if g == 0 && gf >= 10 {
                lost += 1;
            }
            v.extend(r);
        }
        let d = v.iter().zip(&full).filter(|(a, b)| a != b).count();
        println!("束 {c} 本ずつ: 入れ替わる光線 {d} / {n}、全部落ちる束 {lost}");
        assert_eq!(lost, 0, "束 {c} 本ずつ");
        assert!(d * 100 <= n, "束 {c} 本ずつ: {d} / {n}");
    }
}

/// 瞳の帯だけの束も、瞳の全体と一緒に追うときと同じに解ける。視野 (10°, 78°) の瞳の下側の、全反射の始まる縁に
/// 近い帯（瞳が切れた系の MTF が線ごとに直接追跡する点）を、線に沿う細かい点と、丸めの差だけ違う同じ点を混ぜて
/// 追う。前は束に解けた隣が無く、種から解く枠を 1 つの種のすぐ隣の届かない点に使い切り、重なった点で隣の間隔が
/// ほぼ 0 になって縁も広がらず、帯の点がほとんど全部落ちていた
#[test]
fn a_pupil_band_is_aimed_like_the_whole_pupil() {
    let s = zmx::load_with(
        &dir().join("system.zmx"),
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
    )
    .unwrap();
    let (mut bx, mut by) = (vec![], vec![]);
    for iy in 0..12 {
        let y = -0.54 + 0.01 * iy as f64;
        for ix in 0..300 {
            let x = -0.9 + 1.8 * ix as f64 / 299.0;
            if x * x + y * y <= 1.0 {
                bx.push(x);
                by.push(y);
                bx.push(x + 1e-17);
                by.push(y);
            }
        }
    }
    let nb = bx.len();
    let (mut px, mut py) = (bx.clone(), by.clone());
    let ng = 160;
    for iy in 0..ng {
        for ix in 0..ng {
            let x = -1.0 + (ix as f64 + 0.5) * 2.0 / ng as f64;
            let y = -1.0 + (iy as f64 + 0.5) * 2.0 / ng as f64;
            if x * x + y * y <= 1.0 {
                px.push(x);
                py.push(y);
            }
        }
    }
    let trace = |a: &[f64], b: &[f64]| {
        s.try_trace(FieldSel::Index(3), a, b, Some(0), None, false)
            .unwrap()
    };
    let band = trace(&bx, &by);
    let whole = trace(&px, &py);
    let ok_b: Vec<bool> = band.rays.iter().map(|r| r.status.is_ok()).collect();
    let ok_w: Vec<bool> = whole.rays[..nb].iter().map(|r| r.status.is_ok()).collect();
    let (gb, gw) = (
        ok_b.iter().filter(|&&v| v).count(),
        ok_w.iter().filter(|&&v| v).count(),
    );
    let d = ok_b.iter().zip(&ok_w).filter(|(a, b)| a != b).count();
    println!("帯だけ {gb}、全体と一緒 {gw}、入れ替わる光線 {d} / {nb}");
    assert!(gw * 2 > nb, "{gw} / {nb}");
    assert!(d * 50 <= nb, "{d} / {nb}");
    for k in (0..nb).filter(|&k| ok_b[k] && ok_w[k]) {
        for j in 0..3 {
            let (a, b) = (band.rays[k].xyz[j], whole.rays[k].xyz[j]);
            assert!((a - b).abs() < 1e-7, "{} {}: {a} {b}", bx[k], by[k]);
        }
    }
}

fn w2() -> System {
    zmx::load_with(
        &dir().join("system.zmx"),
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
    )
    .unwrap()
}

/// 瞳の 1 辺 9 点の格子（半径 0.9 まで）で、視野・波長ごとに通る光線の像面の交点（通らなければ None）
fn landings(s: &System) -> Vec<Option<[f64; 3]>> {
    let g = |i: usize| -0.9 + 0.225 * i as f64;
    let (px, py): (Vec<f64>, Vec<f64>) = (0..81)
        .map(|k| (g(k % 9), g(k / 9)))
        .filter(|(x, y)| x.hypot(*y) <= 0.91)
        .unzip();
    let mut out = vec![];
    for f in 0..s.fields.len() {
        for w in 0..s.wavelengths.len() {
            let t = s
                .try_trace(FieldSel::Index(f), &px, &py, Some(w), None, false)
                .unwrap();
            out.extend(t.rays.iter().map(|r| r.status.is_ok().then_some(r.xyz)));
        }
    }
    out
}

/// 厚さ 0 の座標ブレーク（要素の偏心・チルトの面）をどこに入れても、動かさなければ同じ光線が同じ所に届く。主光線を
/// 継続法で解くときに、座標ブレークの平面へ行って戻る光線を「逆向きに進む別の解」と見て捨てていて、面のサグが深い所に
/// 入れると視野 60° と 78° の光線が 1 本も解けなかった
#[test]
fn coordinate_breaks_do_not_stop_the_aiming() {
    let base = landings(&w2());
    assert!(base.iter().filter(|r| r.is_some()).count() * 10 > base.len() * 8);
    for (dx, tol) in [(0.0, 1e-7), (1e-3, 0.1)] {
        for j in 1..w2().image() {
            let mut s = w2();
            let mut cb = Surface::default();
            cb.set_type(SurfType::CoordBrk);
            s.insert_surface(j, cb).unwrap();
            let p = s.param(&format!("{j}.dx")).unwrap();
            s.set_param(p, dx).unwrap();
            for (k, (a, b)) in base.iter().zip(landings(&s)).enumerate() {
                // 動かしたときは、全反射の始まる縁の光線が入れ替わってよい
                if dx == 0.0 {
                    assert_eq!(a.is_some(), b.is_some(), "面 {j} の前、光線 {k}");
                }
                if let (Some(a), Some(b)) = (a, b) {
                    let d = (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f64::max);
                    assert!(d < tol, "面 {j} の前 {dx}、光線 {k}: {a:?} {b:?}");
                }
            }
            let n = |v: &[Option<[f64; 3]>]| v.iter().flatten().count();
            let (nb, na) = (n(&base), n(&landings(&s)));
            assert!(nb.abs_diff(na) * 50 <= nb, "面 {j} の前 {dx}: {nb} {na}");
        }
    }
}

/// 値を少し変えただけの系で、ある視野・波長の光線だけが 1 本も解けないことがない（公差の試行がまれに落ちていた）
#[test]
fn slightly_changed_wide_systems_keep_their_rays() {
    let cases: [(&str, usize, [f64; 10]); 3] = [
        // 近軸の入射瞳の中心を狙った光線が、でたらめな道で絞りの面に届き、主光線を解き直さずにそこから始めていた
        (
            "でたらめな道",
            2,
            [
                1.9433, 11.1552, 2.4209, 4.1962, 3.0, 4.0, 0.0677, 0.1274, 0.0438, -0.0221,
            ],
        ),
        // 主光線が全反射の縁の近くを通り、座標の丸めで収束の許容差に届かず、継続法が諦めていた
        (
            "全反射の縁 1",
            2,
            [
                2.9511, 13.3939, 2.0247, 5.6394, 3.0, 4.0, 0.0717, 0.2914, 0.0587, -0.0223,
            ],
        ),
        (
            "全反射の縁 2",
            3,
            [
                2.611863572098228,
                12.292796832494352,
                3.1528546244814324,
                4.790933122384144,
                3.2271467441099233,
                3.8231548131306403,
                0.05,
                0.2,
                0.04,
                -0.02,
            ],
        ),
    ];
    for (name, f, v) in cases {
        let mut s = w2();
        for (q, x) in [
            "1.t", "2.t", "3.t", "4.t", "5.t", "6.t", "1.c", "2.c", "3.c", "4.c",
        ]
        .iter()
        .zip(v)
        {
            let p = s.param(q).unwrap();
            s.set_param(p, x).unwrap();
        }
        for w in 0..s.wavelengths.len() {
            let t = s
                .try_trace(
                    FieldSel::Index(f),
                    &[0.0, 0.0, 0.5, -0.5],
                    &[0.0, 0.4, 0.0, 0.0],
                    Some(w),
                    None,
                    false,
                )
                .unwrap();
            assert!(
                t.rays.iter().all(|r| r.status.is_ok()),
                "{name}、波長 {w}: {:?}",
                t.rays.iter().map(|r| r.status).collect::<Vec<_>>()
            );
        }
    }
}
