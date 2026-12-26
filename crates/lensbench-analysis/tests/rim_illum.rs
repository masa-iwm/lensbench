//! 相対照度の光束の縁の解き方: 焦点から大きく外れた系・開口でけられる系・収差のとても大きい系で、値がなめらかに変わり、
//! 光線を総当たりで追って像点の周りに入る光の量で数えた照度と合うことを見る

use lensbench_analysis::illum::{beam_cone, exit_cone, relative_illumination, RIM_POINTS};
use lensbench_core::system::{FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};
use std::path::PathBuf;

#[test]
fn double_pass_relative_illumination_is_smooth() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = zmx::load_with(
        &root.join("tests/double_pass/P4_double_pass.zmx"),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap();
    let w = s.primary;
    // 前に落ちた視野（0.1・0.3・0.55・0.8・0.95・1）と、主光線から縁へ 1 歩で別の枝の解に跳んだ視野（0.65）を含む
    let hs = [0.1, 0.3, 0.55, 0.65, 0.8, 0.95, 1.0];
    let ri: Vec<f64> = hs
        .iter()
        .map(|&h| relative_illumination(&s, FieldSel::Norm(0.0, h), w, RIM_POINTS).unwrap())
        .collect();
    for (i, (&h, &r)) in hs.iter().zip(&ri).enumerate() {
        assert!((r - 1.0).abs() < 5e-4, "h {h}: {r}");
        if i > 0 {
            // 視野とともに少しずつ増える（h 0.05 あたり 1e-5 ほど）
            assert!(
                r >= ri[i - 1] && r - ri[i - 1] < 1e-4,
                "h {h}: {r} after {}",
                ri[i - 1]
            );
        }
    }
}

#[test]
fn vignetted_beam_splitter_relative_illumination() {
    // tests/splitter/mich_RT は面の四角い開口で軸上からけられ、像面は焦点から外れている。前は縁の光線が一度で解けない
    // 向きをけられとして、視野 1 で 0.972 と出ていた。一様な物体面から光線を総当たりで追って像点の周りの箱に入る光の量で
    // 数えた照度の比は 1.0788（視野 0.9）・1.0848（視野 1）
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = zmx::load_with(
        &root.join("tests/splitter/mich_RT.zmx"),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap();
    let w = s.primary;
    for (h, brute) in [(0.9, 1.0788), (1.0, 1.0848)] {
        let r = relative_illumination(&s, FieldSel::Norm(0.0, h), w, RIM_POINTS).unwrap();
        assert!((r - brute).abs() < 3e-3, "h {h}: {r} vs {brute}");
    }
}

/// 収差のとても大きい 3 枚玉（EPD 10、エイミングなし、けられなし）。(c, z): 面 6 の曲率と像までの距離、conic: 面 3 の円錐定数、
/// 視野の角度は scale 倍
fn triplet(conic: f64, c: f64, z: f64, scale: f64) -> System {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    // 曲率・厚さ・ガラス・円錐定数
    let rows = [
        (1.0 / 23.6, 3.5, "N-SK16", 0.0),
        (-1.0 / 360.0, 5.8, "", 0.0),
        (-1.0 / 23.4, 1.2, "F2", conic),
        (1.0 / 21.5, 2.3, "", 0.0),
        (0.0, 2.6, "", 0.0),
        (c, 3.2, "N-SK16", 0.0),
        (-1.0 / 19.1, z, "", 0.0),
        (0.0, 0.0, "", 0.0),
    ];
    let mut t = format!(
        "MODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nGCAT SCHOTT\nRAIM 0 0 1 1 0 0 0 0 0 1\nFTYP 0 0 3 1 0 0 0 1\n\
         XFLN 0 0 0\nYFLN 0 {:?} {:?}\nWAVM 1 0.5875618 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n",
        14.0 * scale,
        20.0 * scale
    );
    for (i, (c, z, g, k)) in rows.into_iter().enumerate() {
        t += &format!("SURF {}\n", i + 1);
        if i == 4 {
            t += "  STOP\n";
        }
        t += &format!("  TYPE STANDARD\n  CURV {c:?}\n  DISZ {z:?}\n  CONI {k:?}\n");
        if !g.is_empty() {
            t += &format!("  GLAS {g} 0 0 1.5 40 0 0 0 0 0 0\n");
        }
    }
    let o = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    zmx::load_text_with(&t, &root.join("triplet.zmx"), &o).unwrap()
}

/// 面 3 の円錐定数だけ大きい系と、面 6 を強く曲げた系
const STRONG: [(f64, f64, f64); 2] = [
    (47.2, 1.0 / 88.0, 45.621050385678),
    (0.0, 1.0 / 2.9, 2.836785409472),
];

#[test]
fn large_aberrations_do_not_scatter_the_relative_illumination() {
    // 前は縁の点ごとに別の視野の解に落ち、視野の値を 1e-9 倍だけ変えると値が 2 割から何倍も変わり、負にもなった
    for (conic, c, z) in STRONG {
        let curve = |scale: f64| -> Vec<f64> {
            let s = triplet(conic, c, z, scale);
            (2..=10)
                .step_by(2)
                .map(|k| {
                    let f = FieldSel::Norm(0.0, k as f64 / 10.0);
                    relative_illumination(&s, f, s.primary, RIM_POINTS).unwrap()
                })
                .collect()
        };
        let a = curve(1.0);
        assert!(a.iter().all(|r| (0.7..1.0).contains(r)), "{a:?}");
        for d in [1e-9, -1e-9, 1e-7] {
            let b = curve(1.0 + d);
            for (x, y) in a.iter().zip(&b) {
                assert!((x - y).abs() < 1e-5, "{d}: {a:?} {b:?}");
            }
        }
    }
}

#[test]
fn large_aberration_exit_cone_matches_brute_force() {
    // 入射瞳の周りの一様な光線を総当たりで追い（1 点 6e7〜2e8 本）、瞳を通って像点の像高の輪（幅 0.04〜0.1 mm）に入る量で
    // 数えた射影立体角。標本の誤差は 1σ で 0.4〜0.9 %
    let brute = [[0.01928, 0.01599], [0.77306, 0.79777]];
    for ((conic, c, z), brute) in STRONG.into_iter().zip(brute) {
        let s = triplet(conic, c, z, 1.0);
        for (h, m) in [0.5, 1.0].into_iter().zip(brute) {
            let a = exit_cone(&s, FieldSel::Norm(0.0, h), s.primary, RIM_POINTS).unwrap();
            assert!((a / m - 1.0).abs() < 0.03, "h {h}: {a} vs {m}");
        }
    }
}

#[test]
fn light_beyond_the_rim_is_reported() {
    // 円錐定数の大きい系の視野 1 では、主光線の周りの光束の外の向きにも瞳を通って像点に届く光がある
    let (conic, c, z) = STRONG[0];
    let s = triplet(conic, c, z, 1.0);
    let beyond = |h: f64| {
        beam_cone(&s, FieldSel::Norm(0.0, h), s.primary, RIM_POINTS)
            .unwrap()
            .beyond
    };
    assert!(!beyond(0.0) && !beyond(0.5) && beyond(1.0));
}

fn zernike_ref(name: &str) -> System {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let o = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root.join(format!("tests/refs/{name}/system.zmx")), &o).unwrap()
}

#[test]
fn step_in_the_surface_does_not_end_the_beam() {
    // Z3 の面 6 は Zernike の項が正規化半径の外で切れて段がある。視野 0.95 では中心から順にたどる向きの 2 本が段で止まり、
    // 相対照度が 0.8102 でなく 0.7994 になっていた
    let s = zernike_ref("Z3");
    let r = [0.9, 0.95, 1.0]
        .map(|h| relative_illumination(&s, FieldSel::Norm(0.0, h), s.primary, RIM_POINTS).unwrap());
    assert!((r[1] - 0.5 * (r[0] + r[2])).abs() < 1e-3, "{r:?}");
}

#[test]
fn light_beyond_the_rim_is_reported_when_the_rim_is_solved_at_once() {
    // Z0 は縁へ 1 度で解ける系。縁の外の見方は、縁の解き方によらない
    let s = zernike_ref("Z0");
    let c = beam_cone(&s, FieldSel::Norm(0.0, 0.0), s.primary, RIM_POINTS).unwrap();
    assert!(c.beyond);
}
