//! 係数の効きが強い非球面: 基準の二次曲面（曲率と円錐だけの面）には当たらず、面そのものには当たる光線（回帰。前は二次曲面に
//! 当たらない時点で「当たらない」として捨てていた）。
//!
//! 系は、絞りから 1 mm 先に非球面、その 6 mm 先に像面。基準は OpticStudio 26.1.1 のバッチの光線追跡の像面の X・Y（小数 9 桁）。

use std::path::Path;

use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};

/// (名前, 曲率, 円錐, r⁴・r⁶・r⁸ の係数)。two と three は面と 2 回以上交わる光線がある。far は遠い所（面の半径 4.5 mm）で当たる。
/// edge は半径 1.25 mm の外に面が無い
const SHAPES: [(&str, f64, f64, [f64; 3]); 5] = [
    ("one", 0.43, 0.0, [-0.062, -0.001, -0.0012]),
    ("two", 0.64, -1.0, [-0.145, -0.0036, 0.0021]),
    ("three", 0.7, -1.0, [-0.105, -0.026, 0.002]),
    ("far", 0.77, -1.0, [-0.0026, 0.0053, -0.00028]),
    ("edge", 0.8, 0.0, [0.01, 0.0, 0.0]),
];

/// mirror なら、絞りを平面の鏡にして、その後ろを z で裏返す（像面の x・y は変わらない）。odd なら奇数次非球面で書く
fn load(name: &str, mirror: bool, odd: bool) -> System {
    let (_, c, k, a) = SHAPES.into_iter().find(|s| s.0 == name).unwrap();
    let sig = if mirror { -1.0 } else { 1.0 };
    let stop = if mirror {
        "  GLAS MIRROR 0 0 1.5 40\n"
    } else {
        ""
    };
    let (typ, first, step) = if odd {
        ("ODDASPHE", 4, 2)
    } else {
        ("EVENASPH", 2, 1)
    };
    let parms: String = (0..3)
        .map(|i| format!("  PARM {} {}\n", first + step * i, sig * a[i]))
        .collect();
    let txt = format!(
        "MODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 3\nFTYP 0 0 3 1 0 0 0\nXFLN 0 0 0\nYFLN 0 40 50\nFWGN 1 1 1\n\
         WAVM 1 0.5875618 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0\n{stop}  DISZ {}\n\
         SURF 2\n  TYPE {typ}\n  CURV {}\n  CONI {k}\n{parms}  GLAS ___BLANK 1 0 1.5 60 0 0 0 0 0 0\n  DISZ {}\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0\n  DISZ 0\n",
        sig,
        sig * c,
        sig * 6.0,
    );
    zmx::load_text_with(&txt, Path::new("x.zmx"), &LoadOptions::default()).unwrap()
}

/// 視野 f（1: 0°、2: 40°、3: 50°）の像面の x・y。届かなければ None
fn hit(s: &System, f: usize, px: f64, py: f64) -> Option<[f64; 2]> {
    let h = FieldSel::Index(f - 1);
    let t = s.try_trace(h, &[px], &[py], Some(0), None, false).unwrap();
    let q = &t.rays[0];
    q.status.is_ok().then_some([q.xyz[0], q.xyz[1]])
}

/// (視野, px, py, x, y)
type Ray = (usize, f64, f64, f64, f64);

#[test]
fn rays_that_miss_the_base_conic_match_opticstudio() {
    let refs: [(&str, &[Ray]); 4] = [
        (
            "one",
            &[
                (2, 0.0, -1.0, 0.0, 2.856144977),
                (2, 0.0, -2.0 / 3.0, 0.0, 2.896541073),
                (2, 0.0, -1.0 / 3.0, 0.0, 2.721332626),
                (2, 0.0, 0.0, 0.0, 3.037262717),
                (2, 0.0, 1.0 / 3.0, 0.0, 4.859629539),
                (2, 0.0, 2.0 / 3.0, 0.0, 7.277250408),
                (2, 0.0, 1.0, 0.0, 9.096349928),
                (2, -2.0 / 3.0, 1.0 / 3.0, -1.875026235, 5.839127575),
                (2, -1.0, 0.0, -2.952333832, 4.904432086),
                (3, 0.0, -1.0, 0.0, 3.738413066),
                (3, 0.0, -2.0 / 3.0, 0.0, 3.410706277),
                (3, 0.0, -1.0 / 3.0, 0.0, 3.371931202),
                (3, 0.0, 0.0, 0.0, 5.274846718),
                (3, 0.0, 1.0 / 3.0, 0.0, 8.013026905),
                (3, 0.0, 2.0 / 3.0, 0.0, 10.091944716),
                (3, 0.0, 1.0, 0.0, 11.543623536),
                (3, -2.0 / 3.0, 0.0, -1.841519015, 6.483316727),
            ],
        ),
        (
            "two",
            &[
                (2, 0.0, -1.0, 0.0, 2.98720325),
                (2, 0.0, -2.0 / 3.0, 0.0, 2.991076647),
                (2, 0.0, -1.0 / 3.0, 0.0, 2.518380697),
                (2, 0.0, 0.0, 0.0, 3.520378798),
                (2, 0.0, 1.0 / 3.0, 0.0, 5.945639579),
                (2, 0.0, 2.0 / 3.0, 0.0, 7.725418549),
                (2, 0.0, 1.0, 0.0, 8.915998133),
                (2, -2.0 / 3.0, 1.0 / 3.0, -2.375546996, 6.463574327),
                (2, -1.0, 0.0, -3.877042907, 5.243959343),
                (3, 0.0, -1.0, 0.0, 3.924722077),
                (3, 0.0, -2.0 / 3.0, 0.0, 3.236297134),
                (3, 0.0, -1.0 / 3.0, 0.0, 3.700365828),
                (3, 0.0, 0.0, 0.0, 6.536853452),
                (3, 0.0, 1.0 / 3.0, 0.0, 8.640542989),
                (3, 0.0, 1.0, 0.0, 11.037673884),
                (3, -2.0 / 3.0, -1.0 / 3.0, -1.875608328, 5.399247439),
            ],
        ),
        (
            "three",
            &[
                (2, 0.0, -1.0, 0.0, 3.144596763),
                (2, 0.0, -2.0 / 3.0, 0.0, 3.020386272),
                (2, 0.0, -1.0 / 3.0, 0.0, 2.413188253),
                (2, 0.0, 0.0, 0.0, 3.440070503),
                (2, 0.0, 1.0 / 3.0, 0.0, 6.542601477),
                (2, 0.0, 2.0 / 3.0, 0.0, 8.658563432),
                (2, -2.0 / 3.0, 0.0, -2.172572727, 5.213099958),
                (3, 0.0, -1.0, 0.0, 3.995989286),
                (3, 0.0, -2.0 / 3.0, 0.0, 3.174184057),
                (3, 0.0, -1.0 / 3.0, 0.0, 3.572491751),
                (3, 0.0, 0.0, 0.0, 7.223019189),
                (3, -2.0 / 3.0, -1.0 / 3.0, -2.144891938, 5.859691724),
            ],
        ),
        (
            "far",
            &[
                (2, 0.0, -1.0, 0.0, 3.458239507),
                (2, 0.0, -2.0 / 3.0, 0.0, 3.056627911),
                (2, 0.0, -1.0 / 3.0, 0.0, 2.229100284),
                (2, 0.0, 2.0 / 3.0, 0.0, 9.027574181),
                (2, 0.0, 1.0, 0.0, 9.97930456),
                (2, -1.0, 0.0, -2.034503988, 7.316404958),
                (2, -2.0 / 3.0, -1.0 / 3.0, 1.01741841, 1.33462754),
                (3, 0.0, -1.0, 0.0, 4.094657097),
                (3, 0.0, -2.0 / 3.0, 0.0, 3.08966988),
                (3, 0.0, 2.0 / 3.0, 0.0, 12.681613222),
            ],
        ),
    ];
    for (name, rays) in refs {
        for (mirror, odd) in [(false, false), (true, false), (false, true), (true, true)] {
            let s = load(name, mirror, odd);
            for &(f, px, py, x, y) in rays {
                let at = format!("{name} 鏡 {mirror} 奇数次 {odd}: 視野 {f} ({px}, {py})");
                let q = hit(&s, f, px, py).unwrap_or_else(|| panic!("{at}: 当たらない"));
                let d = (q[0] - x).abs().max((q[1] - y).abs());
                assert!(d < 1e-9, "{at}: {q:?} と ({x}, {y})");
            }
        }
    }
}

/// 面が無い所（球の半径より外）を通る光線は、探し直しても当たらないまま
#[test]
fn rays_that_miss_the_surface_still_miss() {
    for (mirror, odd) in [(false, false), (true, false), (false, true), (true, true)] {
        let s = load("edge", mirror, odd);
        assert!(hit(&s, 1, 0.0, 2.0 / 3.0).is_some(), "{mirror} {odd}");
        assert!(hit(&s, 1, 0.0, 1.0).is_none(), "{mirror} {odd}");
    }
}

/// 矢高の段（Zernike の項は正規化半径の外で切れる）の隙間を通る光線: 符号が変わるだけで面は無いので、当たらない
#[test]
fn a_ray_through_the_gap_of_a_step_does_not_hit() {
    // 半径 1 mm の中だけ 0.5 mm 後ろにある平面
    let txt = "MODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 3\nFTYP 0 0 3 1 0 0 0\nXFLN 0 0 0\nYFLN 0 40 50\nFWGN 1 1 1\n\
         WAVM 1 0.5875618 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0\n  DISZ 1\n\
         SURF 2\n  TYPE SZERNSAG\n  CURV 0\n  PARM 0 0\n  XDAT 1 1 0 0\n  XDAT 2 1 0 0\n  XDAT 3 0.5 0 0\n  DISZ 6\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0\n  DISZ 0\n";
    let s = zmx::load_text_with(txt, Path::new("x.zmx"), &LoadOptions::default()).unwrap();
    let sag = |y: f64| s.surfaces[2].shape().sag(0.0, y).0;
    assert_eq!((sag(0.9), sag(1.1)), (0.5, 0.0));
    // z = 0 で y = 0.8、z = 0.5 で y = 1.4 を通る
    let py = (0.8 - 50f64.to_radians().tan()) / 1.5;
    assert!(hit(&s, 3, 0.0, py).is_none());
    assert!(hit(&s, 3, 0.0, py - 0.4).is_some());
    assert!(hit(&s, 3, 0.0, py + 0.4).is_some());
}
