//! プリズムのブロック（`prism`）: コーナーキューブは入射の向きによらず平行に戻り、横ずれは頂点について点対称。ダハは
//! 稜に直交する面の中だけで折り返す。傾けたときの戻りの角度は鏡を手で並べた系と合い、中実のコーナーキューブの戻りの
//! 偏光は手で出した Jones 行列（内部全反射 3 回）と合う

use lensbench_core::coating::{Coatings, C64};
use lensbench_core::math::{cross, dot, norm, normalize, scale, sub, V3};
use lensbench_core::system::{FieldSel, PolIn};
use lensbench_core::System;
use lensbench_project::{expand, Env, ExpandOpts, Project};
use std::path::PathBuf;

fn env() -> Env<'static> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        step_files: None,
        base: root.join("tests/refs"),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    }
}

/// 角度の視野 fields（[x, y] deg）で、絞りの後に blocks を置いた系
fn project(fields: &str, blocks: &str) -> Project {
    let txt = format!(
        r#"{{"wavelengths": [{{"um": 0.6328}}], "glass_catalogs": ["SCHOTT"],
          "aperture": {{"type": "epd", "value": 4}},
          "fields": {{"type": "angle", "points": {fields}}},
          "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 30}}, {blocks}, {{"type": "air", "t": 40}}]}}"#
    );
    Project::from_json(&txt).unwrap_or_else(|e| panic!("{e}\n{txt}"))
}

fn sys(p: &Project) -> System {
    expand(p, &env(), &ExpandOpts::default())
        .unwrap_or_else(|e| panic!("{e}"))
        .system
}

/// 視野 f・瞳 (px, py) の光線の、面 last（None で像面）の後の大域の点と向き
fn ray(s: &System, f: usize, px: f64, py: f64, last: Option<usize>) -> (V3, V3) {
    let t = s
        .try_trace(FieldSel::Index(f), &[px], &[py], None, last, false)
        .unwrap();
    assert!(t.traced(0), "{:?}", t.rays[0].status);
    (t.rays[0].p, t.rays[0].k)
}

/// 点 p を通る向き k の直線が平面（点 o、法線 n）を切る点
fn cut(p: V3, k: V3, o: V3, n: V3) -> V3 {
    let t = dot(sub(o, p), n) / dot(k, n);
    [p[0] + t * k[0], p[1] + t * k[1], p[2] + t * k[2]]
}

const FIELDS: &str = "[[0, 0], [3, 0], [0, -4], [2.5, 1.5], [-6, 5]]";

/// 軸上の主光線が絞り（面 1）から像面まで実際に進む長さ ÷ 屈折率の和
fn reduced_path(s: &System) -> f64 {
    let at: Vec<usize> = (1..=s.image())
        .filter(|&j| !s.surfaces[j].is_coord_break())
        .collect();
    at.windows(2)
        .map(|w| {
            let [p, q] = [w[0], w[1]].map(|j| ray(s, 0, 0.0, 0.0, Some(j)).0);
            norm(sub(q, p)) / s.index_before(w[1], s.primary).abs()
        })
        .sum()
}

/// プリズムだけの（屈折力の無い）系の射出瞳の位置は、絞りから像面まで光軸が実際に進む長さ ÷ 屈折率の和。面の頂点が稜に
/// あって光軸が横にずれて通っても、出口の座標へ移す長さは光の進む向きに数える
#[test]
fn the_exit_pupil_is_the_length_the_axis_travels() {
    let one = |x: &str| format!(r#"{{"type": "prism", {x}}}"#);
    for (label, x) in [
        ("roof", r#""kind": "roof", "size": 10, "offset": [0, 3]"#),
        (
            "roof on the other side",
            r#""kind": "roof", "size": 10, "offset": [0, -2], "roll": 30"#,
        ),
        (
            "retro",
            r#""kind": "right_angle", "mode": "retro", "size": 10, "glass": "N-BK7", "offset": [0, 3]"#,
        ),
        (
            "fold",
            r#""kind": "right_angle", "size": 10, "glass": "N-BK7", "offset": [0, 1]"#,
        ),
        (
            "hollow corner cube",
            r#""kind": "corner_cube", "size": 12, "offset": [0.4, 3]"#,
        ),
        (
            "solid corner cube",
            r#""kind": "corner_cube", "size": 12, "glass": "N-BK7", "offset": [0.4, 3], "roll": 10"#,
        ),
        (
            "knife edge",
            r#""kind": "knife_edge", "size": 10, "offset": [0, -4]"#,
        ),
        (
            "hypotenuse mirror",
            r#""kind": "hypotenuse_mirror", "size": 10, "length": 12"#,
        ),
    ] {
        let s = sys(&project("[[0, 0]]", &one(x)));
        let (got, want) = (s.paraxial().expp.abs(), reduced_path(&s));
        assert!((got - want).abs() < 1e-9 * want, "{label}: {got} {want}");
    }
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("examples/projects/P25_delay_line.json");
    let s = sys(&Project::load(&f).unwrap());
    let (got, want) = (s.paraxial().expp.abs(), reduced_path(&s));
    assert!((got - want).abs() < 1e-9 * want, "P25: {got} {want}");
}

/// 中空のプリズムのずらしの有無で面の並びは変わらない（状態ごとにずらしが違っても、マルチコンフィグの .zmx の面が対応する）
#[test]
fn an_offset_does_not_change_the_surfaces() {
    for x in [
        r#""kind": "roof", "size": 10"#,
        r#""kind": "corner_cube", "size": 12"#,
    ] {
        let kinds = |offset: &str| -> Vec<(bool, bool)> {
            let b = format!(r#"{{"type": "prism", {x}, "offset": {offset}}}"#);
            let s = sys(&project("[[0, 0]]", &b));
            let f = |d: &lensbench_core::surface::Surface| (d.is_coord_break(), d.is_mirror());
            s.surfaces.iter().map(f).collect()
        };
        assert_eq!(kinds("[0, 0]"), kinds("[0, 1]"), "{x}");
    }
}

/// コーナーキューブ（中実・中空、回した・ずらした・傾けたもの）: どの視野・瞳の光線も入りと逆向きに戻り（1e-12）、
/// 戻りの光線は入りの光線と頂点について点対称（入口の面の上で）
#[test]
fn corner_cube_returns_parallel() {
    for (glass, extra) in [
        (r#", "glass": "N-BK7""#, ""),
        ("", ""),
        (
            r#", "glass": "N-BK7""#,
            r#", "roll": 17, "offset": [1.5, -0.7]"#,
        ),
        ("", r#", "tilt": [4, -3, 10], "decenter": [0.4, 0.2]"#),
        (
            r#", "glass": "N-BK7""#,
            r#", "tilt": [2, 5, 0], "order": "cab""#,
        ),
    ] {
        let p = project(
            FIELDS,
            &format!(
                r#"{{"type": "prism", "id": "cc", "kind": "corner_cube", "size": 25.4{glass}{extra}}}"#
            ),
        );
        let s = sys(&p);
        // 入りの光線（絞りの面の後）
        for f in 0..5 {
            for (px, py) in [(0.0, 0.0), (0.7, 0.2), (-0.3, -0.8)] {
                let (p0, k0) = ray(&s, f, px, py, Some(1));
                let (p1, k1) = ray(&s, f, px, py, None);
                let d = norm(sub(k1, scale(k0, -1.0)));
                assert!(
                    d < 1e-12,
                    "{glass}{extra} f{f} ({px}, {py}): {k0:?} {k1:?} {d:e}"
                );
                if extra.contains("tilt") || extra.contains("offset") {
                    continue;
                }
                // 頂点（中実は入口の面の後ろ size/√2 の深さ、z は絞りから 30 mm）について点対称: 入口の面の上で、
                // 入りの点と戻りの点の中点は頂点の真下（光軸に沿う向きに頂点を入口の面へ写した所）
                let n = [0.0, 0.0, 1.0];
                let o = [0.0, 0.0, 30.0];
                let a = cut(p0, k0, o, n);
                let b = cut(p1, k1, o, n);
                let mid = scale([a[0] + b[0], a[1] + b[1], a[2] + b[2]], 0.5);
                let apex = [0.0, 0.0, 30.0 + 25.4 / 2f64.sqrt()];
                // 中実はガラスの中の向き（入口の面の屈折）で写す
                let ng = if glass.is_empty() {
                    1.0
                } else {
                    s.n(front(&s))[0]
                };
                let kg = [
                    k0[0] / ng,
                    k0[1] / ng,
                    (1.0 - (k0[0] * k0[0] + k0[1] * k0[1]) / (ng * ng)).sqrt(),
                ];
                let foot = cut(apex, kg, o, n);
                assert!(
                    norm(sub(mid, foot)) < 1e-9,
                    "{glass}{extra} f{f}: {mid:?} {foot:?}"
                );
            }
        }
    }
}

/// ダハ（中空の V ブロック）と直角プリズム（retro）: 稜（x）に直交する面（y–z）の中だけで折り返す。戻りの向きは
/// x 成分が入りと同じで、y・z 成分が逆
#[test]
fn roof_folds_across_the_ridge_only() {
    for b in [
        r#"{"type": "prism", "kind": "roof", "size": 20, "length": 30}"#,
        r#"{"type": "prism", "kind": "right_angle", "mode": "retro", "glass": "N-BK7", "size": 20, "length": 30}"#,
        r#"{"type": "prism", "kind": "roof", "size": 20, "order": "ba", "offset": [0, 3]}"#,
    ] {
        let s = sys(&project(FIELDS, b));
        for f in 0..5 {
            let (_, k0) = ray(&s, f, 0.3, 0.4, Some(1));
            let (_, k1) = ray(&s, f, 0.3, 0.4, None);
            let want = [k0[0], -k0[1], -k0[2]];
            assert!(norm(sub(k1, want)) < 1e-12, "{b} f{f}: {k0:?} {k1:?}");
        }
    }
}

/// 直角プリズム（fold）とナイフエッジ: 光軸を 90° 曲げ、像面は曲げた先にある
#[test]
fn folds_turn_the_axis() {
    for (b, want) in [
        (
            r#"{"type": "prism", "kind": "right_angle", "glass": "N-BK7", "size": 20}"#,
            [0.0, 1.0, 0.0],
        ),
        (
            r#"{"type": "prism", "kind": "knife_edge", "size": 20, "offset": [0, -5]}"#,
            [0.0, 1.0, 0.0],
        ),
        (
            r#"{"type": "prism", "kind": "knife_edge", "size": 20, "offset": [0, 5]}"#,
            [0.0, -1.0, 0.0],
        ),
        (
            r#"{"type": "prism", "kind": "right_angle", "glass": "N-BK7", "size": 20, "roll": 90}"#,
            [-1.0, 0.0, 0.0],
        ),
        (
            r#"{"type": "prism", "kind": "hypotenuse_mirror", "size": 20}"#,
            [0.0, 1.0, 0.0],
        ),
        (
            r#"{"type": "prism", "kind": "hypotenuse_mirror", "size": 20, "roll": 90}"#,
            [-1.0, 0.0, 0.0],
        ),
    ] {
        let s = sys(&project("[[0, 0]]", b));
        let (p, k) = ray(&s, 0, 0.0, 0.0, None);
        assert!(norm(sub(k, want)) < 1e-12, "{b}: {k:?}");
        // 像面は曲げた先 40 mm（光軸の上）
        assert!(
            (dot(p, want) - 40.0).abs() < 1e-9 || dot(p, want) > 39.0,
            "{b}: {p:?}"
        );
    }
}

/// 光軸が従う傾き `rotate`: 回した形で光軸をたどった出口が後ろの光軸になり、視野 0 の主光線が像面の頂点に光軸の
/// 向きで着く（往路を戻る鏡の後の復路でも）。回さない形とは曲がる向きが変わる
#[test]
fn rotate_turns_the_axis_with_the_shape() {
    let cases = [
        r#"{"type": "prism", "kind": "right_angle", "glass": "N-BK7", "size": 20, "rotate": [10, 0]}"#,
        r#"{"type": "prism", "kind": "right_angle", "glass": "N-BK7", "size": 20, "rotate": [0, 15]}"#,
        r#"{"type": "prism", "kind": "right_angle", "glass": "N-BK7", "size": 20, "roll": 90, "rotate": [5, -7]}"#,
        r#"{"type": "prism", "kind": "right_angle", "mode": "retro", "glass": "N-BK7", "size": 20, "rotate": [4, 6]}"#,
        r#"{"type": "prism", "kind": "knife_edge", "size": 20, "offset": [0, -5], "rotate": [8, 3]}"#,
        r#"{"type": "prism", "kind": "hypotenuse_mirror", "size": 20, "rotate": [8, 3]}"#,
        r#"{"type": "prism", "kind": "roof", "size": 20, "offset": [0, 3], "rotate": [3, 4]}"#,
        r#"{"type": "prism", "kind": "corner_cube", "size": 20, "rotate": [5, 5]}"#,
        r#"{"type": "prism", "kind": "right_angle", "glass": "N-BK7", "size": 20, "rotate": [10, 0]},
           {"type": "air", "t": 25}, {"type": "mirror", "back": true, "surface": {"semi": 30}}"#,
    ];
    for b in cases {
        let s = sys(&project("[[0, 0]]", b));
        let img = s.surfaces.len() - 1;
        let f = s.frames().surf[img].unwrap();
        let (p, k) = ray(&s, 0, 0.0, 0.0, None);
        assert!(norm(sub(p, f.o)) < 1e-9, "{b}: {p:?} {:?}", f.o);
        // 光軸の上（鏡の後は局所の z が光の向きと逆）
        let z = lensbench_core::math::col(&f.r, 2);
        assert!(norm(cross(k, z)) < 1e-12, "{b}: {k:?} {z:?}");
        // 曲げる形（fold・ナイフエッジ）は、回さない形と出る向きが違う（回した分だけ光軸が回る。往復は入りの逆に戻る）
        let bends = b.contains("knife_edge")
            || b.contains("hypotenuse_mirror")
            || (b.contains("right_angle") && !b.contains("retro"));
        if bends && !b.contains("back") {
            let a = b.find(r#", "rotate""#).unwrap();
            let e = a + b[a..].find(']').unwrap() + 1;
            let plain = format!("{}{}", &b[..a], &b[e..]);
            let (_, k0) = ray(&sys(&project("[[0, 0]]", &plain)), 0, 0.0, 0.0, None);
            assert!(norm(sub(k, k0)) > 0.05, "{b}: {k:?} {k0:?}");
        }
    }
}

/// 中実のプリズムで `rotate` と `offset` を両方書くと、傾いた入口の面が光軸を切る点が基準の点の手前に来る向きがある。
/// その向きでも展開でき、視野 0 の主光線が像面の頂点に光軸の向きで着く。直す前は基準の点から前だけ入口の面を探し、
/// `rotate: [1, 0]` なら y > 0、`[0, 1]` なら x < 0 の `offset` で「the optical axis misses the faces」の誤りだった
#[test]
fn rotate_with_offset_on_either_side_of_a_solid_prism() {
    let shapes = [
        r#""kind": "right_angle", "glass": "N-BK7", "size": 15"#,
        r#""kind": "right_angle", "mode": "retro", "glass": "N-BK7", "size": 15"#,
        r#""kind": "corner_cube", "glass": "N-BK7", "size": 25.4"#,
    ];
    let places = [
        ([1.0, 0.0], [0.0, 3.0]),
        ([1.0, 0.0], [0.0, -3.0]),
        ([1.0, 0.0], [2.0, 1.0]),
        ([0.0, 1.0], [-3.0, 0.0]),
        ([0.0, 1.0], [3.0, 0.0]),
        ([0.0, 1.0], [-1.0, -2.0]),
        ([0.1, 0.0], [0.0, 1.0]),
        ([0.0, 0.1], [-1.0, 0.0]),
    ];
    for shape in shapes {
        for (rot, off) in places {
            let b = format!(
                r#"{{"type": "prism", {shape}, "rotate": [{}, {}], "offset": [{}, {}]}}"#,
                rot[0], rot[1], off[0], off[1]
            );
            let p = project("[[0, 0]]", &b);
            let s = expand(&p, &env(), &ExpandOpts::default())
                .unwrap_or_else(|e| panic!("{b}: {e}"))
                .system;
            let img = s.surfaces.len() - 1;
            let f = s.frames().surf[img].unwrap();
            let (q, k) = ray(&s, 0, 0.0, 0.0, None);
            assert!(norm(sub(q, f.o)) < 1e-9, "{b}: {q:?} {:?}", f.o);
            let z = lensbench_core::math::col(&f.r, 2);
            assert!(norm(cross(k, z)) < 1e-12, "{b}: {k:?} {z:?}");
        }
    }
    // 入口が前の面より手前に来る（前の空気 0.02 mm、入口は 3 tan 1° ≈ 0.052 mm 手前）なら誤り。空気が足りれば通る
    let with_air = |t: f64| {
        let txt = format!(
            r#"{{"wavelengths": [{{"um": 0.6328}}], "glass_catalogs": ["SCHOTT"],
              "aperture": {{"type": "epd", "value": 4}},
              "fields": {{"type": "angle", "points": [[0, 0]]}},
              "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": {t}}},
                {{"type": "prism", "kind": "right_angle", "glass": "N-BK7", "size": 15, "rotate": [1, 0], "offset": [0, 3]}},
                {{"type": "air", "t": 40}}]}}"#
        );
        Project::from_json(&txt).unwrap_or_else(|e| panic!("{e}\n{txt}"))
    };
    let e = expand(&with_air(0.02), &env(), &ExpandOpts::default())
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(e.contains("the entrance face comes"), "{e}");
    expand(&with_air(0.06), &env(), &ExpandOpts::default()).unwrap_or_else(|e| panic!("{e}"));
}

/// 傾けた中空のダハの戻りの角度は、同じ所に鏡 2 枚を手で並べた系（座標ブレークと鏡の面）と合う
#[test]
fn tilted_roof_matches_hand_mirrors() {
    let (tx, ty) = (0.8, -1.3);
    let roof = sys(&project(
        FIELDS,
        &format!(
            r#"{{"type": "prism", "kind": "roof", "size": 20, "order": "ab", "tilt": [{tx}, {ty}, 0]}}"#
        ),
    ));
    // 手で: ブロックの傾き → 稜まで a/√2 → 面 a（法線 (0, 1, −1)/√2 → x のまわりに −45°）→ 面 b
    let d = 20.0 / 2f64.sqrt();
    let hand = sys(&project(
        FIELDS,
        &format!(
            r#"{{"type": "surfaces", "surfaces": [{{"coordinate_break": {{"decenter": [0, 0], "tilt": [{tx}, {ty}, 0]}}, "t": {d}}}]}},
               {{"type": "mirror", "surface": {{}}, "tilt": [-45, 0, 0]}},
               {{"type": "mirror", "surface": {{}}, "tilt": [45, 0, 0]}}"#
        ),
    ));
    for f in 0..5 {
        let (_, k0) = ray(&roof, f, 0.2, -0.1, None);
        let (_, k1) = ray(&hand, f, 0.2, -0.1, None);
        // 手の系は鏡の後の座標が違うので、向きは大域で比べる
        assert!(norm(sub(k0, k1)) < 1e-12, "f{f}: {k0:?} {k1:?}");
    }
}

/// 中実のコーナーキューブの 6 つの順（区画）の戻りの偏光が、手で出した Jones 行列（入口・出口の Fresnel の透過と
/// 3 回の内部全反射、面ごとの s・p の基底）と合う
#[test]
fn corner_cube_polarization_matches_hand_jones() {
    for order in ["abc", "acb", "bac", "bca", "cab", "cba"] {
        let p = project(
            "[[0, 0]]",
            &format!(
                r#"{{"type": "prism", "kind": "corner_cube", "glass": "N-BK7", "size": 25.4, "order": "{order}"}}"#
            ),
        );
        let s = sys(&p);
        let co = Coatings::for_system(&s).unwrap();
        let one = C64::new(1.0, 0.0);
        let zero = C64::new(0.0, 0.0);
        let pols = [[one, zero], [zero, one]];
        let t = s
            .try_trace_pol(
                FieldSel::Index(0),
                &[0.0],
                &[0.0],
                None,
                PolIn::new(&pols, &co).no_phase(),
            )
            .unwrap();
        // ガラスの屈折率（入口の面の後）
        let n = s.n(front(&s))[0];
        let normals: Vec<V3> = order.chars().map(face_normal).collect();
        // 行列は全体の位相 1 つを除いて同じ（全体の位相は反射の係数の符号の約束で変わる。2 つの入力で同じ位相）
        let mut phase: Option<C64> = None;
        for (i, e_in) in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].iter().enumerate() {
            let want = hand_cube(*e_in, &normals, n);
            let got = t.e[0][i];
            let k = (0..3)
                .max_by(|&a, &b| want[a].norm().total_cmp(&want[b].norm()))
                .unwrap();
            let ph = *phase.get_or_insert(got[k] / want[k]);
            assert!((ph.norm() - 1.0).abs() < 1e-9, "{order}: {ph}");
            for k in 0..3 {
                assert!(
                    (got[k] - ph * want[k]).norm() < 1e-9,
                    "{order} pol {i}: {got:?} {want:?}"
                );
            }
        }
    }
}

/// 入口の面（コメントが front で終わる面）の番号
fn front(s: &System) -> usize {
    (0..s.surfaces.len())
        .find(|&j| s.surfaces[j].comment.ends_with("front"))
        .unwrap()
}

/// コーナーキューブの面 a・b・c の法線（ブロックの座標、roll 0）: 稜 k は (√(2/3) cos θ, √(2/3) sin θ, −1/√3)、
/// θ = 90° + 120°k、面 k の法線は稜 k
fn face_normal(c: char) -> V3 {
    let k = (c as u8 - b'a') as f64;
    let t = (90.0 + 120.0 * k).to_radians();
    let s23 = (2.0f64 / 3.0).sqrt();
    [s23 * t.cos(), s23 * t.sin(), -(1.0f64 / 3.0).sqrt()]
}

/// 手で: 垂直入射の入口（t = 2/(1+n)）、法線の順に内部全反射（Fresnel、時間の約束 e^{+iωt}・減衰の枝 Im(cos) ≤ 0）、
/// 出口（t = 2n/(n+1)）。s = k×n̂、p = s×k の基底で r_s・r_p をかける（Hecht の約束）
fn hand_cube(e_in: V3, normals: &[V3], n: f64) -> [C64; 3] {
    let c = |v: f64| C64::new(v, 0.0);
    let mut e: [C64; 3] = [c(e_in[0]), c(e_in[1]), c(e_in[2])];
    let t_in = 2.0 / (1.0 + n);
    e.iter_mut().for_each(|x| *x *= t_in);
    let mut k = [0.0, 0.0, 1.0];
    for nv in normals {
        let cos_i = dot(k, *nv).abs();
        let sin_i = (1.0 - cos_i * cos_i).sqrt();
        let k2 = sub(k, scale(*nv, 2.0 * dot(k, *nv)));
        let s = normalize(cross(k, *nv));
        let p_in = cross(s, k);
        let p_out = cross(s, k2);
        let st = n * sin_i;
        let cos_t = if st > 1.0 {
            C64::new(0.0, -(st * st - 1.0).sqrt())
        } else {
            c((1.0 - st * st).sqrt())
        };
        let ci = c(cos_i);
        let rs = (c(n) * ci - cos_t) / (c(n) * ci + cos_t);
        let rp = (ci - c(n) * cos_t) / (ci + c(n) * cos_t);
        let es: C64 = (0..3).map(|j| e[j] * s[j]).sum();
        let ep: C64 = (0..3).map(|j| e[j] * p_in[j]).sum();
        for j in 0..3 {
            e[j] = rs * es * s[j] + rp * ep * p_out[j];
        }
        k = k2;
    }
    let t_out = 2.0 * n / (n + 1.0);
    e.iter_mut().for_each(|x| *x *= t_out);
    e
}

/// 中空のダハを置いて往路を戻る鏡: 復路もダハを逆の順に通り、絞りへ戻る（像面の光線は入りと逆向き）
#[test]
fn roof_on_the_way_back() {
    let s = sys(&project(
        "[[0, 0], [0, 2]]",
        r#"{"type": "prism", "id": "v", "kind": "roof", "size": 20, "offset": [0, 4]},
           {"type": "air", "t": 25}, {"type": "mirror", "back": true, "surface": {"semi": 20}}"#,
    ));
    for f in 0..2 {
        let (_, k0) = ray(&s, f, 0.2, 0.3, Some(1));
        let (_, k1) = ray(&s, f, 0.2, 0.3, None);
        // ダハ・鏡・ダハ: 稜の折り返し 2 回で鏡 1 枚の分だけ逆
        assert!(dot(k0, k1) < -0.99, "f{f}: {k0:?} {k1:?}");
    }
}

/// 誤り: 寸法・ガラス・順・面の名前
#[test]
fn prism_errors() {
    let err = |b: &str| {
        let p = project("[[0, 0]]", b);
        expand(&p, &env(), &ExpandOpts::default())
            .err()
            .unwrap_or_else(|| panic!("no error: {b}"))
            .to_string()
    };
    for (b, want) in [
        (r#"{"type": "prism", "kind": "roof", "size": 0}"#, "size"),
        (
            r#"{"type": "prism", "kind": "right_angle", "size": 10}"#,
            "needs glass",
        ),
        (
            r#"{"type": "prism", "kind": "roof", "size": 10, "glass": "N-BK7"}"#,
            "no glass",
        ),
        (
            r#"{"type": "prism", "kind": "corner_cube", "size": 10, "order": "ab"}"#,
            "order",
        ),
        (
            r#"{"type": "prism", "kind": "corner_cube", "size": 10, "order": "abd"}"#,
            "no face d",
        ),
        (
            r#"{"type": "prism", "kind": "corner_cube", "size": 10, "depth": 5}"#,
            "depth",
        ),
        (
            r#"{"type": "prism", "kind": "roof", "size": 10, "faces": {"c": "X"}}"#,
            "no c in faces",
        ),
        (
            r#"{"type": "prism", "kind": "knife_edge", "size": 10}"#,
            "hits the edge",
        ),
        (
            r#"{"type": "pass", "prism": "V9"}"#,
            "no prism V9 before it",
        ),
        (
            r#"{"type": "prism", "id": "V", "kind": "roof", "size": 10, "offset": [0, 2]},
               {"type": "air", "t": 10}, {"type": "pass", "prism": "V", "order": "ac"}"#,
            "no face c",
        ),
        (
            r#"{"type": "prism", "kind": "roof", "size": 10, "offset": [0, 30]}"#,
            "misses",
        ),
        (
            r#"{"type": "prism", "kind": "roof", "size": 10, "mode": "retro"}"#,
            "mode",
        ),
        // 回した中実の形で、書いた順に光軸が面へ届かない（順を書かなければ届く順を選ぶ）
        (
            r#"{"type": "prism", "kind": "corner_cube", "glass": "N-BK7", "size": 10, "rotate": [4, -3], "order": "acb"}"#,
            "order acb",
        ),
    ] {
        let e = err(b);
        assert!(e.contains(want), "{b}: {e}");
    }
}

/// 膜を書かない中空の反射面（ダハ・中空のコーナーキューブ・ナイフエッジ）は理想の鏡: 偏光 x・y とも強度が 1 のまま
/// 戻る（直す前は膜の無い鏡の面として金属の基板の Fresnel で反射し、反射ごとに約 0.94 だった）。膜を書けばその膜
#[test]
fn hollow_mirrors_without_a_coating_are_ideal() {
    let cases = [
        r#"{"type": "prism", "kind": "roof", "size": 10}"#,
        r#"{"type": "prism", "kind": "corner_cube", "size": 25.4}"#,
        r#"{"type": "prism", "kind": "knife_edge", "size": 10, "offset": [0, -3]}"#,
    ];
    let power = |blocks: &str| -> [f64; 2] {
        let s = sys(&project("[[0, 0]]", blocks));
        let co = Coatings::for_system(&s).unwrap();
        let one = C64::new(1.0, 0.0);
        let zero = C64::new(0.0, 0.0);
        let t = s
            .try_trace_pol(
                FieldSel::Index(0),
                &[0.3],
                &[0.2],
                None,
                PolIn::new(&[[one, zero], [zero, one]], &co).no_phase(),
            )
            .unwrap();
        [0, 1].map(|i| t.e[0][i].iter().map(|z| z.norm_sqr()).sum())
    };
    for b in cases {
        for p in power(b) {
            assert!((p - 1.0).abs() < 1e-12, "{b}: {p}");
        }
    }
    // 膜を書いた面はその膜
    let p = power(r#"{"type": "prism", "kind": "roof", "size": 10, "coat": "I.5"}"#);
    for x in p {
        assert!((x - 0.25).abs() < 1e-12, "{x}");
    }
}

/// 遅延線（例題 P25）: 可動の V ブロックを固定の直角プリズムミラーの前後で 2 回通る（`pass`）。V ブロックを 5 mm
/// 動かすと主光線の光路長は 4 × 5 mm 変わり、出る光線は 3 回の稜の折り返しで入りの y・z を返した向き（稜は x に平行）
#[test]
fn delay_line_passes_the_v_block_twice() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let f = root.join("examples/projects/P25_delay_line.json");
    let p = Project::from_json(&std::fs::read_to_string(&f).unwrap()).unwrap();
    let env = Env::for_file(&f, &[root.join("tests/glass")], None);
    let at = |state: &str| {
        let s = expand(
            &p,
            &env,
            &ExpandOpts {
                state: Some(state),
                ..Default::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"))
        .system;
        // V ブロックの面は 2 回の通りで 4 面（座標ブレークを除く）
        let v = (0..s.surfaces.len())
            .filter(|&j| s.surfaces[j].comment.starts_with("V1 "))
            .count();
        assert_eq!(v, 4, "{state}");
        let t = s
            .try_trace(FieldSel::Index(0), &[0.0], &[0.0], None, None, false)
            .unwrap();
        assert!(t.traced(0), "{state}: {:?}", t.rays[0].status);
        let opl = t.rays[0].opl;
        let (_, k0) = ray(&s, 1, 0.3, -0.2, Some(1));
        let (_, k1) = ray(&s, 1, 0.3, -0.2, None);
        for (a, b) in [(k1[0], k0[0]), (k1[1], -k0[1]), (k1[2], -k0[2])] {
            assert!((a - b).abs() < 1e-12, "{state}: {k0:?} {k1:?}");
        }
        opl
    };
    let d = at("far") - at("home");
    assert!((d - 20.0).abs() < 1e-9, "{d}");
}

/// プリズムを OFF にすると、それを指す `pass` も素通り（ブロックの `on` でも、状態の `set` でも）
#[test]
fn pass_of_an_off_prism_is_skipped() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let f = root.join("examples/projects/P25_delay_line.json");
    let txt = std::fs::read_to_string(&f).unwrap();
    let env = Env::for_file(&f, &[root.join("tests/glass")], None);
    let v1 = |p: &Project, state: Option<&str>| {
        let s = expand(
            p,
            &env,
            &ExpandOpts {
                state,
                ..Default::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"))
        .system;
        (0..s.surfaces.len())
            .filter(|&j| s.surfaces[j].comment.starts_with("V1 "))
            .count()
    };
    // 状態の set
    let mut j: serde_json::Value = serde_json::from_str(&txt).unwrap();
    j["states"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"name": "off", "set": {"V1": {"on": false}}}));
    let p = Project::from_json(&j.to_string()).unwrap();
    assert_eq!(v1(&p, Some("home")), 4);
    assert_eq!(v1(&p, Some("off")), 0);
    // ブロックの on
    let mut j: serde_json::Value = serde_json::from_str(&txt).unwrap();
    for b in j["blocks"].as_array_mut().unwrap() {
        if b["id"] == "V1" {
            b["on"] = serde_json::json!(false);
        }
    }
    let p = Project::from_json(&j.to_string()).unwrap();
    assert_eq!(v1(&p, None), 0);
}

/// カタログのプリズム（`source`）: 形は品から引き、使い方（roll・offset）はブロックのもの。中身を書いた
/// プリズムと同じ系になる。形を書くと誤り、プリズムでない品も誤り
#[test]
fn a_catalog_prism_takes_its_shape_from_the_item() {
    let src =
        r#""source": {"user": {"path": "../../examples/lenses/LBP/parts.json", "item": "CC-254"}}"#;
    let usage = r#""roll": 10, "offset": [1, -0.5]"#;
    let own = sys(&project(
        "[[0, 0], [0.5, -0.3]]",
        &format!(
            r#"{{"type": "prism", "id": "C", "kind": "corner_cube", "size": 25.4, "depth": 19.1, "glass": "N-BK7", {usage}}}"#
        ),
    ));
    let cat = sys(&project(
        "[[0, 0], [0.5, -0.3]]",
        &format!(r#"{{"type": "prism", "id": "C", {src}, {usage}}}"#),
    ));
    assert_eq!(cat.surfaces.len(), own.surfaces.len());
    for f in 0..2 {
        for (px, py) in [(0.0, 0.0), (0.5, -0.4), (-0.7, 0.2)] {
            let (a, ka) = ray(&cat, f, px, py, None);
            let (b, kb) = ray(&own, f, px, py, None);
            for i in 0..3 {
                assert!((a[i] - b[i]).abs() < 1e-12 && (ka[i] - kb[i]).abs() < 1e-12);
            }
        }
    }
    let err = |b: &str| {
        let p = project("[[0, 0]]", b);
        expand(&p, &env(), &ExpandOpts::default())
            .unwrap_err()
            .to_string()
    };
    let e = err(&format!(
        r#"{{"type": "prism", "id": "C", {src}, "size": 10}}"#
    ));
    assert!(
        e.contains("write only mode, roll, rotate, offset, order and clip"),
        "{e}"
    );
    let e = err(
        r#"{"type": "prism", "id": "C", "source": {"user": {"path": "../../examples/lenses/LBP/parts.json", "item": "PM-254"}}}"#,
    );
    assert!(e.contains("not a prism"), "{e}");
}

/// カタログのプリズム・BS（`source`）は、品の `glass_catalogs` をプロジェクトのガラスのカタログに足す（取り込みと同じ）。
/// プロジェクトは SCHOTT だけで、品は OHARA のガラス
#[test]
fn catalog_parts_bring_their_glass_catalogs() {
    let dir = std::env::temp_dir().join(format!("lensbench-partcats-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat = dir.join("cat.json");
    std::fs::write(
        &cat,
        serde_json::json!({"version": 1, "vendor": "T", "items": {
            "RA": {"glass_catalogs": ["OHARA"], "kind": "prism",
                   "blocks": [{"type": "prism", "kind": "right_angle", "size": 10, "glass": "S-FSL5"}]},
            "BS": {"glass_catalogs": ["OHARA"], "kind": "splitter",
                   "blocks": [{"type": "splitter", "form": "cube", "size": 10, "glass": "S-FSL5", "ratio": 0.5}]}
        }})
        .to_string(),
    )
    .unwrap();
    let path = cat.display().to_string().replace('\\', "/");
    for b in [
        format!(
            r#"{{"type": "prism", "id": "P", "source": {{"user": {{"path": "{path}", "item": "RA"}}}}}}"#
        ),
        format!(
            r#"{{"type": "splitter", "id": "B", "source": {{"user": {{"path": "{path}", "item": "BS"}}}}, "angle": [-45, 0]}}"#
        ),
    ] {
        let p = project("[[0, 0]]", &b);
        let s = expand(&p, &env(), &ExpandOpts::default()).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            s.system
                .surfaces
                .iter()
                .any(|q| format!("{:?}", q.mat).contains("S-FSL5")),
            "{b}"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// 品のカタログの膜ファイル（`coating_file`）: 斜面に金属膜（`faces` の `hyp`）の直角プリズムの品を置くと、系の膜ファイルが
/// カタログのものになり、斜面の反射はガラスと金属の境の Fresnel（手計算）になる（膜ファイルが無いと内部全反射の 1）。
/// プロジェクトの膜ファイルに品の膜が無いとき・カタログの膜ファイルが無いときは注意。金属の層は厚く（2 波長）して、
/// 鏡の基板（既定の金属）が効かないようにする
#[test]
fn catalog_coating_file_brings_metal_faces() {
    let dir = std::env::temp_dir().join(format!("lensbench-itemcoat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (nm, km) = (0.8, 6.0);
    std::fs::write(
        dir.join("coat.dat"),
        format!("MATE ALX\n0.4 {nm} -{km}\n0.9 {nm} -{km}\n\nCOAT METALX\nALX 2\n"),
    )
    .unwrap();
    std::fs::write(dir.join("other.dat"), "COAT AR1\nMGF2 0.25\n").unwrap();
    let item = serde_json::json!({"kind": "prism", "glass_catalogs": ["SCHOTT"],
        "blocks": [{"type": "prism", "kind": "right_angle", "size": 10, "glass": "N-BK7",
                    "faces": {"hyp": "METALX"}}]});
    let write = |name: &str, coat: &str| {
        std::fs::write(
            dir.join(name),
            serde_json::json!({"version": 1, "vendor": "T", "coating_file": coat,
                               "items": {"RA": item, "M": {"kind": "mirror", "blocks": [
                                   {"type": "mirror", "surface": {"semi": 10, "coating": "METALX"}}]},
                                 "W": {"kind": "window", "glass_catalogs": ["SCHOTT"], "blocks": [
                                   {"type": "lens", "source": {"surfaces": [
                                       {"semi": 5, "t": 2, "medium": "N-BK7", "coating": "METALX"},
                                       {"semi": 5, "coating": "METALX"}]}}]}}})
            .to_string(),
        )
        .unwrap();
        dir.join(name).display().to_string().replace('\\', "/")
    };
    let cat = write("cat.json", "coat.dat");
    let missing = write("missing.json", "none.dat");
    let block = |path: &str| {
        format!(
            r#"{{"type": "prism", "id": "P", "source": {{"user": {{"path": "{path}", "item": "RA"}}}}}}"#
        )
    };
    let x = expand(
        &project("[[0, 0]]", &block(&cat)),
        &env(),
        &ExpandOpts::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let s = x.system;
    assert_eq!(
        s.coating_file.as_deref(),
        Some(dir.join("coat.dat").as_path())
    );
    assert!(
        x.notes.iter().all(|n| !n.text.contains("METALX")),
        "{:?}",
        x.notes
    );
    // 偏光 x（斜面の s）・y（p）の強度: 入口・出口の垂直の透過 T² と斜面の |r|²
    let co = Coatings::for_system(&s).unwrap();
    let one = C64::new(1.0, 0.0);
    let zero = C64::new(0.0, 0.0);
    let t = s
        .try_trace_pol(
            FieldSel::Index(0),
            &[0.0],
            &[0.0],
            None,
            PolIn::new(&[[one, zero], [zero, one]], &co).no_phase(),
        )
        .unwrap();
    let power: [f64; 2] = [0, 1].map(|i| t.e[0][i].iter().map(|z| z.norm_sqr()).sum());
    let k = s.surfaces.iter().position(|q| q.is_mirror()).unwrap();
    let n1 = s.n(k)[0];
    let n2 = C64::new(nm, km);
    let (c1, s1) = (0.5f64.sqrt(), 0.5f64.sqrt());
    let c2 = (C64::new(1.0, 0.0) - (n1 * s1 / n2).powi(2)).sqrt();
    let rs = (n1 * c1 - n2 * c2) / (n1 * c1 + n2 * c2);
    let rp = (n2 * c1 - n1 * c2) / (n2 * c1 + n1 * c2);
    let tt = (4.0 * n1 / (1.0 + n1).powi(2)).powi(2);
    for (p, r) in power.iter().zip([rs, rp]) {
        let want = tt * r.norm_sqr();
        assert!((p - want).abs() < 1e-9, "{p} vs {want}");
        assert!(want < 0.95 * tt, "{want}");
    }
    // プロジェクトの膜ファイルに品の膜が無い: 系の膜ファイルはプロジェクトのもので、注意
    let mut p = project("[[0, 0]]", &block(&cat));
    p.coating_file = Some(dir.join("other.dat").display().to_string());
    let x = expand(&p, &env(), &ExpandOpts::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        x.system.coating_file.as_deref(),
        Some(dir.join("other.dat").as_path())
    );
    assert!(
        x.notes
            .iter()
            .any(|n| n.text.contains("METALX") && n.text.contains("other.dat")),
        "{:?}",
        x.notes
    );
    // 鏡の品も同じ
    let m = format!(
        r#"{{"type": "mirror", "fold": [45, 0], "source": {{"user": {{"path": "{cat}", "item": "M"}}}}}}"#
    );
    let x = expand(&project("[[0, 0]]", &m), &env(), &ExpandOpts::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        x.system.coating_file.as_deref(),
        Some(dir.join("coat.dat").as_path())
    );
    // 面を直接書いた玉の品（窓）も同じ
    let w =
        format!(r#"{{"type": "import", "source": {{"user": {{"path": "{cat}", "item": "W"}}}}}}"#);
    let x = expand(&project("[[0, 0]]", &w), &env(), &ExpandOpts::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        x.system.coating_file.as_deref(),
        Some(dir.join("coat.dat").as_path())
    );
    // カタログの膜ファイルが無い: 膜ファイルなしで、注意
    let x = expand(
        &project("[[0, 0]]", &block(&missing)),
        &env(),
        &ExpandOpts::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(x.system.coating_file.is_none());
    assert!(
        x.notes
            .iter()
            .any(|n| n.text.contains("METALX") && n.text.contains("none.dat")),
        "{:?}",
        x.notes
    );
    // 膜ファイルの隣の目録（lbcb-remote.json）にある膜は、その膜ファイルにあるとみなす（注意なし）
    let sub = dir.join("store");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("plain.dat"), "COAT AR1\nMGF2 0.25\n").unwrap();
    std::fs::write(
        sub.join("lbcb-remote.json"),
        r#"{"version": 1, "files": {"METALX": "0000000000000000"}}"#,
    )
    .unwrap();
    let mut p = project("[[0, 0]]", &block(&cat));
    p.coating_file = Some(sub.join("plain.dat").display().to_string());
    let x = expand(&p, &env(), &ExpandOpts::default()).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        x.notes.iter().all(|n| !n.text.contains("METALX")),
        "{:?}",
        x.notes
    );
    // 膜のモデルの無い品の膜（unmodeled_coating）: 置くと注意
    std::fs::write(
        dir.join("unmod.json"),
        serde_json::json!({"version": 1, "vendor": "T", "items": {"RA": {
            "kind": "prism", "glass_catalogs": ["SCHOTT"], "unmodeled_coating": "V-Coat Multilayer",
            "blocks": [{"type": "prism", "kind": "right_angle", "size": 10, "glass": "N-BK7"}]}}})
        .to_string(),
    )
    .unwrap();
    let unmod = dir
        .join("unmod.json")
        .display()
        .to_string()
        .replace('\\', "/");
    let x = expand(
        &project("[[0, 0]]", &block(&unmod)),
        &env(),
        &ExpandOpts::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(x.system.coating_file.is_none());
    assert!(
        x.notes
            .iter()
            .any(|n| n.text.contains("V-Coat Multilayer") && n.text.contains("uncoated")),
        "{:?}",
        x.notes
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// 直角プリズムの脚の面は fold の in・out と retro の a・b のどちらの名前でも膜を書け、使い方の名前の膜が当たる（カタログの
/// 品は 4 つとも書けば、置くときの使い方によらない）。理想膜 I.5 の脚: fold は入口・出口の透過 0.5 × 0.5、retro は脚の反射
/// 0.5 × 0.5（斜面の入口・出口は膜なしの Fresnel）
#[test]
fn right_angle_legs_take_both_names() {
    let faces = r#""faces": {"in": "I.5", "out": "I.5", "a": "I.5", "b": "I.5"}"#;
    let power = |mode: &str| -> f64 {
        let s = sys(&project(
            "[[0, 0]]",
            &format!(
                r#"{{"type": "prism", "kind": "right_angle", "size": 10, "glass": "N-BK7", "mode": "{mode}", "offset": [0, 2], {faces}}}"#
            ),
        ));
        let co = Coatings::for_system(&s).unwrap();
        let one = C64::new(1.0, 0.0);
        let zero = C64::new(0.0, 0.0);
        let t = s
            .try_trace_pol(
                FieldSel::Index(0),
                &[0.0],
                &[0.0],
                None,
                PolIn::new(&[[one, zero]], &co).no_phase(),
            )
            .unwrap();
        t.e[0][0].iter().map(|z| z.norm_sqr()).sum()
    };
    assert!((power("fold") - 0.25).abs() < 1e-12, "{}", power("fold"));
    let n = 1.515089_f64;
    let t = 4.0 * n / (1.0 + n).powi(2);
    let r = power("retro");
    assert!((r - 0.25 * t * t).abs() < 1e-4, "{r}");
}

/// 斜面の外側が鏡の直角プリズムミラー（`hypotenuse_mirror`）: 光はプリズムに入らず、斜面の外側の鏡 1 面だけで曲げる
/// （ガラスの面が無い）。光軸は斜面の中心に当たり、斜面の幅は脚の √2 倍（縁の光線も当たる）。ガラスは書けない
#[test]
fn hypotenuse_mirror_reflects_outside() {
    let b = r#"{"type": "prism", "kind": "hypotenuse_mirror", "size": 10, "length": 12}"#;
    let s = sys(&project("[[0, 0]]", b));
    let mirrors: Vec<_> = s.surfaces.iter().filter(|q| q.is_mirror()).collect();
    assert_eq!(mirrors.len(), 1);
    // 絞りの後は空気だけ（ガラスへ入らない）
    assert!(
        s.surfaces
            .iter()
            .all(|q| !format!("{:?}", q.mat).contains("BK7")),
        "{:?}",
        s.surfaces
    );
    // 光軸が斜面に当たる点は斜面の中心（像面の光軸は +y へ、入りの光軸の上 z = 30 で曲がる）
    let (p, k) = ray(&s, 0, 0.0, 0.0, None);
    assert!(norm(sub(k, [0.0, 1.0, 0.0])) < 1e-12, "{k:?}");
    assert!(
        (p[2] - 30.0).abs() < 1e-9 && (p[1] - 40.0).abs() < 1e-9,
        "{p:?}"
    );
    // ガラスは書けない、使い方（mode）も書けない
    for (b, want) in [
        (
            r#"{"type": "prism", "kind": "hypotenuse_mirror", "size": 10, "glass": "N-BK7"}"#,
            "a hypotenuse mirror has no glass",
        ),
        (
            r#"{"type": "prism", "kind": "hypotenuse_mirror", "size": 10, "mode": "retro"}"#,
            "mode is only for a right-angle prism",
        ),
    ] {
        let e = expand(&project("[[0, 0]]", b), &env(), &ExpandOpts::default())
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(e.contains(want), "{b}: {e}");
    }
}

/// カタログのプリズムの使い方: 品に書いた `mode`（斜面から入る品の retro）が既定で、ブロックに書けば上書き。品に
/// 書かなければ fold
#[test]
fn catalog_prism_mode_defaults_to_the_item() {
    let dir = std::env::temp_dir().join(format!("lensbench-itemmode-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat = dir.join("cat.json");
    std::fs::write(
        &cat,
        serde_json::json!({"version": 1, "vendor": "T", "items": {
            "RE": {"glass_catalogs": ["SCHOTT"], "kind": "prism",
                   "blocks": [{"type": "prism", "kind": "right_angle", "size": 10, "glass": "N-BK7", "mode": "retro"}]},
            "RA": {"glass_catalogs": ["SCHOTT"], "kind": "prism",
                   "blocks": [{"type": "prism", "kind": "right_angle", "size": 10, "glass": "N-BK7"}]}
        }})
        .to_string(),
    )
    .unwrap();
    let path = cat.display().to_string().replace('\\', "/");
    let back = [0.0, 0.0, -1.0];
    let fold = [0.0, 1.0, 0.0];
    for (item, mode, want) in [
        ("RE", "", back),
        ("RE", r#", "mode": "fold""#, fold),
        ("RA", "", fold),
        ("RA", r#", "mode": "retro""#, back),
    ] {
        let b = format!(
            r#"{{"type": "prism", "id": "P", "source": {{"user": {{"path": "{path}", "item": "{item}"}}}}{mode}}}"#
        );
        let (_, k) = ray(&sys(&project("[[0, 0]]", &b)), 0, 0.0, 0.0, None);
        assert!(norm(sub(k, want)) < 1e-12, "{b}: {k:?}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// 鏡が奇数枚の後（光が −z へ進み、厚さが負）でも、前の空気が足りていればガラスのプリズムを置ける・もう一度通れる。空気が
/// 足りなければ、偶数枚のときと同じ誤り
#[test]
fn a_glass_prism_after_an_odd_number_of_mirrors() {
    let mirror = r#"{"type": "mirror", "fold": [45, 0], "surface": {"semi": 20}}"#;
    let run = |mirrors: usize, air: f64, prism: &str| {
        let folds = vec![mirror; mirrors].join(r#", {"type": "air", "t": 40}, "#)
            + if mirrors > 0 { ", " } else { "" };
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "glass_catalogs": ["SCHOTT"], "aperture": {{"type": "epd", "value": 2}},
            "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 60}}, {folds}{{"type": "air", "t": {air}}}, {prism}, {{"type": "air", "t": 40}}]}}"#
        ))
        .unwrap();
        expand(&p, &env(), &ExpandOpts::default())
            .map(|e| e.system)
            .map_err(|e| e.to_string())
    };
    let kinds = [
        r#""kind": "right_angle", "size": 20, "glass": "N-BK7""#,
        r#""kind": "right_angle", "mode": "retro", "size": 20, "length": 20, "offset": [0, 3], "glass": "N-BK7""#,
        r#""kind": "corner_cube", "size": 20, "offset": [2, 3], "glass": "N-BK7""#,
    ];
    // 主光線が、プリズムに入ってから像面まで進む長さ（鏡の数によらない）
    let length = |s: &System| {
        let j = (s.surfaces.iter())
            .position(|d| d.comment.starts_with("V "))
            .unwrap();
        let t = s
            .try_trace(FieldSel::Index(0), &[0.0], &[0.0], None, None, true)
            .unwrap();
        assert!(t.traced(0) && t.rays[0].vig == 0);
        let p: Vec<V3> = (t.rec.iter().filter(|q| q.surf >= j))
            .map(|q| q.entry(0).p)
            .collect();
        p.windows(2).map(|w| norm(sub(w[1], w[0]))).sum::<f64>()
    };
    for k in kinds {
        let prism = format!(r#"{{"type": "prism", "id": "V", {k}}}"#);
        let want = length(&run(0, 10.0, &prism).unwrap());
        assert!(want > 40.0);
        for n in 1..4 {
            let s = run(n, 10.0, &prism).unwrap_or_else(|e| panic!("{k} {n}: {e}"));
            assert!(
                (length(&s) - want).abs() < 1e-9,
                "{k} {n}: {} {want}",
                length(&s)
            );
        }
    }
    // 折り返して、間の鏡 1 枚でもう一度通る
    let again = format!(
        r#"{{"type": "prism", "id": "V", {}}}, {{"type": "air", "t": 40}}, {{"type": "mirror", "surface": {{"semi": 20}}}},
        {{"type": "air", "t": 40}}, {{"type": "pass", "prism": "V"}}"#,
        kinds[1]
    );
    run(0, 10.0, &again).unwrap();
    // 傾けた入口が前の面より手前に来る（空気 0.02 mm、入口は約 0.052 mm 手前。ずらす向きのどちらか）なら誤り
    for n in 1..4 {
        let at = |air: f64, y: f64| {
            let prism = format!(
                r#"{{"type": "prism", "kind": "right_angle", "glass": "N-BK7", "size": 15, "rotate": [1, 0], "offset": [0, {y}]}}"#
            );
            run(n, air, &prism).err()
        };
        let e: Vec<String> = [3.0, -3.0].iter().filter_map(|&y| at(0.02, y)).collect();
        assert_eq!(e.len(), 1, "{n}: {e:?}");
        assert!(e[0].contains("(0.0200 mm of air)"), "{n}: {e:?}");
        assert!([3.0, -3.0].iter().all(|&y| at(0.06, y).is_none()), "{n}");
    }
}

/// 偏心で反射面の順が変わる置き方のコーナーキューブも開け、後ろの光軸は偏心の無いときと同じ（偏心は後ろの面に及ばない）
#[test]
fn decentered_corner_cube_keeps_the_axis_behind_it() {
    for glass in ["", r#", "glass": "N-BK7""#] {
        let base = format!(
            r#""type": "prism", "kind": "corner_cube", "size": 38.5, "roll": 90, "offset": [1.39, 3.06]{glass}"#
        );
        let plain = sys(&project("[[0, 0]]", &format!("{{{base}}}")));
        let s = sys(&project(
            "[[0, 0]]",
            &format!(r#"{{{base}, "decenter": [0, -0.9]}}"#),
        ));
        let image = |s: &System| {
            let f = s.frames().surf[s.surfaces.len() - 1].unwrap();
            (f.o, f.r)
        };
        let ((o0, r0), (o1, r1)) = (image(&plain), image(&s));
        assert!(norm(sub(o0, o1)) < 1e-9, "{glass}: {o0:?} {o1:?}");
        for i in 0..3 {
            let col = lensbench_core::math::col;
            assert!(norm(sub(col(&r0, i), col(&r1, i))) < 1e-12, "{glass}");
        }
        let (_, k0) = ray(&s, 0, 0.3, 0.2, Some(1));
        let (_, k1) = ray(&s, 0, 0.3, 0.2, None);
        assert!(
            norm(sub(k1, scale(k0, -1.0))) < 1e-12,
            "{glass}: {k0:?} {k1:?}"
        );
    }
}

/// 偏心で当たる面が替わるナイフエッジは、後ろの光軸が決まらないので誤り（向きと位置が別の面から作られて開かない）
#[test]
fn decentered_knife_edge_across_the_ridge_is_an_error() {
    let p = project(
        "[[0, 0]]",
        r#"{"type": "prism", "kind": "knife_edge", "size": 20, "offset": [0, 2], "decenter": [0, -3]}"#,
    );
    let Err(e) = expand(&p, &env(), &ExpandOpts::default()) else {
        panic!("opened");
    };
    let e = e.to_string();
    assert!(e.contains("without decenter and tilt"), "{e}");
}
