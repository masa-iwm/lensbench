//! 光の進む向き（[`System::light_into`]・[`System::light_after`]）: 座標ブレークで局所の z を裏返しても、負の間隔でそのまま
//! 続けた同じ系と、光線・近軸量が同じ

use lensbench_core::report::cardinal;
use lensbench_core::surface::{After, Tilt};
use lensbench_core::{FieldSel, System};

const HEAD: &str = "MODE SEQ\nUNIT MM\nENPD 6\nFTYP 0 0 2 1 0 0 0\nXFLN 0 0\nYFLN 0 5\nWAVM 1 0.5875618 1\nPWAV 1\n\
    SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\nSURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0\n";

/// 面の並びから系を作る。行は (種類の行, 後の間隔)
fn system(rows: &[(String, f64)]) -> System {
    let mut z = HEAD.to_string();
    for (k, (row, t)) in rows.iter().enumerate() {
        if k > 0 {
            z += &format!("SURF {}\n", k + 1);
        }
        z += &format!("{row}  DISZ {t}\n");
    }
    let last = rows.len() + 1;
    z += &format!("SURF {last}\n  TYPE STANDARD\n  CURV 0\n  DISZ 0\n");
    let path = std::path::Path::new("t.zmx");
    lensbench_formats::zmx::load_text_with(&z, path, &Default::default()).unwrap()
}

fn stop(t: f64) -> (String, f64) {
    (String::new(), t)
}

fn mirror(t: f64) -> (String, f64) {
    let row = "  TYPE STANDARD\n  CURV 0\n  GLAS MIRROR 0 0 1.5 40\n";
    (row.into(), t)
}

/// 座標ブレーク。axis は 3（x のまわり）か 4（y のまわり）
fn turn(axis: usize, deg: f64, t: f64) -> (String, f64) {
    let row = format!("  TYPE COORDBRK\n  CURV 0\n  PARM {axis} {deg}\n");
    (row, t)
}

/// 両凸の玉（R 20）。光が局所の z へ進むなら s = 1
fn lens(s: f64) -> [(String, f64); 2] {
    let face = |c: f64, glass: &str| format!("  TYPE STANDARD\n  CURV {c}\n{glass}");
    let glass = "  GLAS ___BLANK 1 0 1.5 60\n";
    [
        (face(0.05 * s, glass), 5.0 * s),
        (face(-0.05 * s, ""), 15.0 * s),
    ]
}

fn with(head: &[(String, f64)], s: f64) -> System {
    system(&[head, &lens(s)].concat())
}

/// 玉の 1 面目と像面の、局所の (x, y, z)。視野 5°、瞳 (0.3, 0.7)・(0, −1)・(0, 0)
fn hits(s: &System) -> Vec<[f64; 3]> {
    let (px, py) = ([0.3, 0.0, 0.0], [0.7, -1.0, 0.0]);
    [s.image() - 2, s.image()]
        .iter()
        .flat_map(|&j| {
            let last = Some(j);
            let t = s.try_trace(FieldSel::Index(1), &px, &py, Some(0), last, false);
            let rays = t.unwrap().rays;
            assert!(rays.iter().all(|r| r.status.is_ok()));
            rays.iter().map(|r| r.xyz).collect::<Vec<_>>()
        })
        .collect()
}

/// b の光線の点が a の点に [x, y, z] の符号を掛けたものと同じ
fn same(a: &System, b: &System, sign: [f64; 3], what: &str) {
    for (p, q) in hits(a).iter().zip(hits(b)) {
        assert!(p[2].abs() < 1.0 && q[2].abs() < 1.0, "{what}: {p:?} {q:?}");
        for i in 0..3 {
            assert!((sign[i] * p[i] - q[i]).abs() < 1e-9, "{what}: {p:?} {q:?}");
        }
    }
}

/// ミラーの後を、座標ブレークで 180° 回して正の間隔で続けた系は、負の間隔で続けた系と同じ（球の反対側に当たらない）。
/// ミラーの無い系を裏返して負の間隔で続けても、45° のミラーで折っても、面の後の傾きで回しても、90° を 2 回でも同じ
#[test]
fn a_turned_frame_gives_the_same_rays() {
    let folded = with(&[stop(10.0), mirror(-10.0)], -1.0);
    let about_x = [1.0, -1.0, -1.0];
    let s = with(&[stop(10.0), mirror(0.0), turn(3, 180.0, 10.0)], 1.0);
    same(&folded, &s, about_x, "x");
    let s = with(&[stop(10.0), mirror(-10.0), turn(3, 180.0, 0.0)], 1.0);
    same(&folded, &s, about_x, "after the gap");
    let s = with(&[stop(10.0), mirror(0.0), turn(4, 180.0, 10.0)], 1.0);
    same(&folded, &s, [-1.0, 1.0, -1.0], "y");
    let twice = [turn(3, 90.0, 0.0), turn(3, 90.0, 10.0)];
    let s = with(&[&[stop(10.0), mirror(0.0)], &twice[..]].concat(), 1.0);
    same(&folded, &s, about_x, "90 + 90");

    let mut s = with(&[stop(10.0), mirror(10.0)], 1.0);
    s.edit(|p| {
        p.surfaces[2].after = After::Tilt(Tilt {
            d: [0.0, 0.0, 180.0, 0.0, 0.0],
            order: 0,
        });
        Ok(())
    })
    .unwrap();
    same(&folded, &s, about_x, "tilt after the mirror");

    let fold = [stop(10.0), turn(3, 45.0, 0.0), mirror(0.0)];
    let a = with(&[&fold[..], &[turn(3, 45.0, -10.0)]].concat(), -1.0);
    same(&folded, &a, [1.0; 3], "45°");
    let tail = [turn(3, 45.0, 0.0), turn(3, 180.0, 10.0)];
    let b = with(&[&fold[..], &tail].concat(), 1.0);
    same(&folded, &b, about_x, "45° + 180°");

    let plain = with(&[stop(10.0)], 1.0);
    let s = with(&[stop(0.0), turn(3, 180.0, -10.0)], -1.0);
    same(&plain, &s, about_x, "without a mirror");
}

/// 近軸量・基点も同じ（像空間の位置は局所の z で測るので符号が替わる）。厚みが負のガラス・重なりの注意も出ない
#[test]
fn a_turned_frame_gives_the_same_paraxial_values() {
    let pairs = [
        (
            with(&[stop(10.0), mirror(-10.0)], -1.0),
            with(&[stop(10.0), mirror(0.0), turn(3, 180.0, 10.0)], 1.0),
        ),
        (
            with(&[stop(10.0)], 1.0),
            with(&[stop(0.0), turn(3, 180.0, -10.0)], -1.0),
        ),
    ];
    // ミラーの無い、同じ長さの系
    let plains = [with(&[stop(20.0)], 1.0), with(&[stop(10.0)], 1.0)];
    for ((a, b), plain) in pairs.iter().zip(&plains) {
        let eq = |x: f64, y: f64, what: &str| {
            assert!((x - y).abs() < 1e-9 * (1.0 + x.abs()), "{what}: {x} {y}");
        };
        let (p, q) = (a.paraxial(), b.paraxial());
        eq(p.efl, q.efl, "efl");
        eq(p.enpp, q.enpp, "enpp");
        eq(p.expp, -q.expp, "expp");
        // 像面が近軸像面から離れていても、ミラーの無い系と同じ直径
        eq(p.expd, plain.paraxial().expd, "expd");
        eq(q.expd, plain.paraxial().expd, "expd");
        let (c, d) = (cardinal(a, 0), cardinal(b, 0));
        eq(c.n_image, d.n_image, "n_image");
        eq(c.principal_object, d.principal_object, "principal_object");
        eq(c.nodal_object, d.nodal_object, "nodal_object");
        eq(c.focal_image, -d.focal_image, "focal_image");
        eq(c.principal_image, -d.principal_image, "principal_image");
        eq(c.nodal_image, -d.nodal_image, "nodal_image");
        for s in [a, b] {
            assert!(s.negative_glass().is_empty());
            assert!(s.overlaps().is_empty());
        }
    }
}

/// 90° を超えて回しても、負の間隔でそのまま続ける書き方（軸外しの放物面など）では、光は局所の z の逆へ進むまま。
/// 間隔が正なら裏返す。45° のミラーの前後の座標ブレークでは替わらない
#[test]
fn the_gap_decides_when_the_turn_is_not_exact() {
    let after = |deg: f64, t: f64| {
        let s = with(&[stop(10.0), mirror(0.0), turn(3, deg, t)], t.signum());
        (s.light_into(3), s.light_after(3), s.light_into(4))
    };
    assert_eq!(after(120.0, -10.0), (-1.0, -1.0, -1.0));
    assert_eq!(after(120.0, 10.0), (1.0, 1.0, 1.0));
    assert_eq!(after(170.0, -10.0), (-1.0, -1.0, -1.0));
    assert_eq!(after(80.0, -10.0), (-1.0, -1.0, -1.0));
    assert_eq!(after(180.0, 10.0), (1.0, 1.0, 1.0));

    // 回した座標の間隔が 0 なら、次の面の後の間隔で見る
    let next = |t: f64| {
        let rows = [stop(10.0), mirror(0.0), turn(3, 120.0, 0.0), stop(t)];
        let s = with(&rows, t.signum());
        (s.light_into(4), s.light_into(5))
    };
    assert_eq!(next(-10.0), (-1.0, -1.0));
    assert_eq!(next(10.0), (1.0, 1.0));
    // 間隔が、ずらすだけの次の座標ブレークにあっても同じ（回した座標の後にずらしと間隔を分けて書く、軸外しの放物面）
    let shifted = |deg: f64, t: f64| {
        let shift = ("  TYPE COORDBRK\n  CURV 0\n  PARM 2 0.5\n".to_string(), t);
        let rows = [stop(10.0), mirror(0.0), turn(3, deg, 0.0), shift];
        let s = with(&rows, t.signum());
        (s.light_into(3), s.light_into(4), s.light_into(5))
    };
    for deg in [130.0, 150.0, 165.0] {
        assert_eq!(shifted(deg, -10.0), (-1.0, -1.0, -1.0), "{deg}");
        assert_eq!(shifted(deg, 10.0), (1.0, 1.0, 1.0), "{deg}");
    }
    // 180° から少しずれていても（傾きの公差）、位置を戻す負の間隔では替わらない
    assert_eq!(after(179.0, -10.0), (1.0, 1.0, 1.0));
}

/// 2 枚のミラーの折り返し: 間の座標ブレークが 90° で間隔が 0 でも、光軸の向きを追うので、出た後の向きが決まる。
/// 間隔の符号によらない（45° で入り、もう 1 枚で 180° 向きが変わる。光は座標の −z へ戻る）
#[test]
fn two_mirrors_send_the_light_back() {
    let rows = |t: f64| {
        [
            stop(10.0),
            turn(3, -45.0, 0.0),
            mirror(0.0),
            turn(3, 90.0, 0.0),
            mirror(0.0),
            turn(3, -45.0, t),
            turn(3, 0.0, 0.0),
        ]
    };
    for t in [-10.0, 10.0] {
        let s = with(&rows(t), -1.0);
        let into: Vec<f64> = (3..=8).map(|j| s.light_into(j)).collect();
        assert_eq!(into, [1.0, 1.0, 1.0, -1.0, -1.0, -1.0], "{t}");
    }
}
