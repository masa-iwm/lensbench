//! 往復する系（鏡の `back`・光束の `turn`）で同じ面を 2 回以上たどるとき、展開した系の面のパラメータを変えると、
//! ブロックの面を変えて展開し直した系と同じ光線になる（復路の面が往路の面のピックアップでつながる）

use lensbench_core::param::{Kind, Param};
use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_project::{expand, Env, ExpandOpts, Expansion, Project};
use serde_json::{json, Value};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root().join("tests/refs"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

const HEAD: &str = r#""wavelengths": [{"um": 0.5875618}], "glass_catalogs": ["SCHOTT"],
  "aperture": {"type": "epd", "value": 4}, "object_distance": 100,
  "fields": {"type": "object_height", "points": [[0, 0], [0.5, 1]]},"#;

/// 玉 L（面 0 は R 40、面 1 は R −60、N-BK7）。place は置き方の欄、edits は L の surface_edits
fn lens(place: &str, edits: &str) -> String {
    format!(
        r#"{{"type": "lens", "id": "L", {place} "surface_edits": {edits}, "source": {{"surfaces": [
             {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}}"#
    )
}

/// 往復する系の作り方（L の置き方・surface_edits から、プロジェクトの JSON と状態）
struct Case {
    name: &'static str,
    make: fn(&str) -> (String, Option<&'static str>),
}

const CASES: [Case; 8] = [
    Case {
        name: "mirror back through a tilted lens",
        make: |e| {
            let l = lens(r#""decenter": [0.2, -0.1], "tilt": [1.5, -0.7, 3],"#, e);
            (
                format!(
                    r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 20}}, {l},
                      {{"type": "air", "t": 30}}, {{"type": "mirror", "back": true, "surface": {{ "radius": -80, "semi": 10 }} }}]}}"#
                ),
                None,
            )
        },
    },
    Case {
        name: "turn at the back face",
        make: |e| {
            let l = lens("", e);
            (
                format!(
                    r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {l},
                      {{"type": "air", "t": 20}}],
                      "beams": [{{"name": "g", "turn": {{"block": "L", "surface": 1}}}}]}}"#
                ),
                Some("g"),
            )
        },
    },
    Case {
        name: "turn at the back face of a decentered lens",
        make: |e| {
            let l = lens(r#""decenter": [0.1, 0.2], "tilt": [0.5, 0, 0],"#, e);
            (
                format!(
                    r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {l},
                      {{"type": "air", "t": 20}}],
                      "beams": [{{"name": "g", "turn": {{"block": "L", "surface": 1}}}}]}}"#
                ),
                Some("g"),
            )
        },
    },
    Case {
        name: "turn twice inside the lens",
        make: |e| {
            let l = lens("", e);
            (
                format!(
                    r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {l},
                      {{"type": "air", "t": 20}}],
                      "beams": [{{"name": "g", "turn": [{{"block": "L", "surface": 1}}, {{"block": "L", "surface": 0}}]}}]}}"#
                ),
                Some("g"),
            )
        },
    },
    Case {
        name: "turn at a later lens, back through L",
        make: |e| {
            let l = lens(r#""decenter": [0.05, 0],"#, e);
            (
                format!(
                    r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {l},
                      {{"type": "air", "t": 10}},
                      {{"type": "lens", "id": "B", "source": {{"surfaces": [
                        {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 10 }}, {{"radius": -80, "semi": 10}}]}}}},
                      {{"type": "air", "t": 50}}],
                      "beams": [{{"name": "g", "turn": {{"block": "B", "surface": 1}}}}]}}"#
                ),
                Some("g"),
            )
        },
    },
    Case {
        name: "turn in a lens of a tilted group",
        make: |e| {
            let l = lens("", e);
            (
                format!(
                    r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
                      {{"type": "group", "id": "G", "decenter": [0.1, -0.05], "tilt": [0.4, -0.3, 2],
                        "blocks": [{{"type": "air", "t": 2}}, {l}, {{"type": "air", "t": 3}}]}},
                      {{"type": "air", "t": 20}}],
                      "beams": [{{"name": "g", "turn": {{"block": "L", "surface": 1}}}}]}}"#
                ),
                Some("g"),
            )
        },
    },
    Case {
        name: "turn in a lens of a BS arm",
        make: |e| {
            let l = lens("", e);
            (
                bs_arm(&format!(
                    r#"{{"type": "air", "t": 10}}, {l}, {{"type": "air", "t": 2}}"#
                )),
                Some("g"),
            )
        },
    },
    Case {
        name: "turn in a lens of a group in a BS arm",
        make: |e| {
            let l = lens("", e);
            (
                bs_arm(&format!(
                    r#"{{"type": "air", "t": 10}}, {{"type": "group", "id": "G", "decenter": [0.1, 0], "tilt": [0.3, 0, 0],
                      "blocks": [{l}, {{"type": "air", "t": 2}}]}}"#
                )),
                Some("g"),
            )
        },
    },
];

/// BS の反射の腕 r に arm を置き、L の面 1 で折り返して d の腕（カメラの玉 CAM）へ出る系
fn bs_arm(arm: &str) -> String {
    format!(
        r#"{{ {HEAD} "path": "R",
          "beams": [{{"name": "g", "turn": {{"block": "L", "surface": 1}}, "path": "RT"}}],
          "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 5}},
            {{"type": "splitter", "id": "BS", "form": "cube", "size": 10, "glass": "N-BK7", "ratio": 0.5,
              "ports": {{"c": [{arm}],
              "d": [{{"type": "air", "t": 7}},
                    {{"type": "lens", "id": "CAM", "source": {{"surfaces": [
                      {{ "radius": 30, "medium": "N-BK7", "t": 2, "semi": 8 }}, {{"radius": -30, "semi": 8}}]}}}},
                    {{"type": "air", "t": 25}}]}}}}]}}"#
    )
}

fn try_build(c: &Case, edits: &str) -> Result<Expansion, String> {
    let (txt, state) = (c.make)(edits);
    let p = Project::from_json(&txt).map_err(|e| e.to_string())?;
    expand(
        &p,
        &env(),
        &ExpandOpts {
            state,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())
}

fn build(c: &Case, edits: &str) -> Expansion {
    try_build(c, edits).unwrap_or_else(|e| panic!("{}: {e}", c.name))
}

/// L の面 k を最初にたどる系の面
fn first(x: &Expansion, k: usize) -> usize {
    x.map
        .iter()
        .position(|o| {
            o.is_in("L")
                && o.face
                    .as_ref()
                    .is_some_and(|f| !f.cb && !f.back && f.index == k)
        })
        .unwrap()
}

const PX: [f64; 5] = [0.0, 0.7, -0.5, 0.3, 0.0];
const PY: [f64; 5] = [0.0, 0.2, 0.6, -0.9, -1.0];

/// 全視野の光線（像面の位置・方向・光路長）が 1e-9 でそろう
fn same_rays(what: &str, a: &System, b: &System) {
    assert_eq!(a.surfaces.len(), b.surfaces.len(), "{what}");
    for f in 0..a.fields.len() {
        let ta = a
            .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
            .unwrap();
        let tb = b
            .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
            .unwrap();
        for (ra, rb) in ta.rays.iter().zip(&tb.rays) {
            assert_eq!(ra.status, rb.status, "{what}");
            let d = (0..3)
                .map(|i| (ra.p[i] - rb.p[i]).abs().max((ra.k[i] - rb.k[i]).abs()))
                .fold((ra.opl - rb.opl).abs(), f64::max);
            assert!(d < 1e-9, "{what}: field {f}: {d:e}");
        }
    }
}

const F0: &str = r#"{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }"#;
const F1: &str = r#"{"radius": -60, "semi": 8}"#;

/// L の面を書き換えて展開し直した系
fn rebuilt(c: &Case, face: &str, to: &str) -> System {
    let (txt, state) = (c.make)("[]");
    assert_eq!(txt.matches(face).count(), 1);
    let p = Project::from_json(&txt.replace(face, to)).unwrap();
    expand(
        &p,
        &env(),
        &ExpandOpts {
            state,
            ..Default::default()
        },
    )
    .unwrap()
    .system
}

/// 往路の面のパラメータを変えた系と、L の面を書き換えて展開し直した系が同じ
#[test]
fn a_parameter_of_a_face_moves_every_pass_of_it() {
    // (面, パラメータ, 値, 面の上書き, 上書きできない系で書き換える面, 書き換えた面)
    let edits: [(usize, &str, f64, &str, &str, &str); 4] = [
        (
            0,
            "c",
            1.0 / 35.0,
            r#"{"radius": 35}"#,
            F0,
            r#"{ "radius": 35, "t": 4, "medium": "N-BK7", "semi": 8 }"#,
        ),
        (
            1,
            "c",
            -1.0 / 50.0,
            r#"{"radius": -50}"#,
            F1,
            r#"{"radius": -50, "semi": 8}"#,
        ),
        (
            0,
            "t",
            5.0,
            r#"{"t": 5}"#,
            F0,
            r#"{ "radius": 40, "t": 5, "medium": "N-BK7", "semi": 8 }"#,
        ),
        (
            1,
            "k",
            -0.5,
            r#"{"conic": -0.5}"#,
            F1,
            r#"{"radius": -60, "conic": -0.5, "semi": 8}"#,
        ),
    ];
    for c in &CASES {
        let x = build(c, "[]");
        assert!(!x.system.pickups.is_empty(), "{}", c.name);
        for (k, kind, v, fields, face, to) in edits {
            let what = format!("{}: face {k} {kind}", c.name);
            let j = first(&x, k);
            // 鏡の後（BS の反射の腕）の厚さは符号が逆
            // 上書きの値はブロックを光が進む向きの符号（鏡の後は曲率・厚さの符号が逆）
            let signs = lensbench_project::surface_edit::signs_at(&x.system, j);
            let v = match kind {
                "t" => v * signs.t,
                "c" => v * signs.c,
                _ => v,
            };
            let by_param = x
                .system
                .with_params(&[(Param::new(j, Kind::parse(kind).unwrap()), v)])
                .unwrap_or_else(|e| panic!("{what}: {e}"));
            // 面の上書きは往復のどのたどりにも当たる。上書きできない（折り返す玉の厚さ・偏心した玉で折り返す）ときは玉を書き換える
            let by_block = match try_build(c, &format!(r#"[{{"surface": {k}, "set": {fields}}}]"#))
            {
                Ok(y) => y.system,
                Err(e)
                    if e.contains("turned in by a beam turn")
                        || e.contains("on the return path") =>
                {
                    rebuilt(c, face, to)
                }
                Err(e) => panic!("{what}: {e}"),
            };
            // 傾けた玉の厚さの上書きは中身を書き換えた玉と同じ（戻りの座標ブレークも動く）。系の厚さのパラメータは
            // 戻りを動かさない（OpticStudio の変数と同じ）
            let want = if kind == "t" && c.name.ends_with("tilted lens") {
                rebuilt(c, face, to)
            } else {
                by_param
            };
            same_rays(&what, &want, &by_block);
        }
    }
    // 屈折率のずれは面の上書きで（光束の turn で折り返す玉の材料は上書きできないので、鏡の back の系）
    let c = &CASES[0];
    let x = build(c, "[]");
    let by_param = x
        .system
        .with_params(&[(Param::new(first(&x, 0), Kind::Dn), 0.01)])
        .unwrap();
    let by_block = build(c, r#"[{"surface": 0, "set": {"dn": 0.01}}]"#).system;
    same_rays("dn", &by_param, &by_block);
}

/// 文書にまだ無い XY 多項式・Zernike・Binary 1 の位相の項も、往路の面で変えると復路の面に入る（値を書いた面で展開し直した系と同じ）
#[test]
fn a_term_not_yet_in_the_file_moves_every_pass() {
    let face = |shape: &str| {
        format!(r#"{{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8, {shape} }}"#)
    };
    let xy = |terms: &str| {
        face(&format!(
            r#""shape": "biconic_xy", "xy": {{"norm": 5, "terms": [[0, 1, 1e-6]{terms}]}}"#
        ))
    };
    let zern = |coef: &str| {
        face(&format!(
            r#""shape": "zernike_standard", "zernike": {{"coef": [{coef}], "norm": 8, "fringe": false, "extrapolate": true}}"#
        ))
    };
    let phase = |terms: &str| {
        face(&format!(
            r#""action": {{"binary1": {{"phase": {{"norm": 5, "order": 1, "terms": [[0, 1, 5.0]{terms}]}}}}}}"#
        ))
    };
    let edits = [
        ("x2y0", -0.01, xy(""), xy(", [2, 0, -0.01]")),
        ("x3y4", 0.02, xy(""), xy(", [3, 4, 0.02]")),
        ("phx2y1", 2.0, phase(""), phase(", [2, 1, 2.0]")),
        ("phx1y0", 9.0, phase(""), phase(", [1, 0, 9.0]")),
        ("z6", 0.01, zern("0"), zern("0, 0, 0, 0, 0, 0.01")),
    ];
    for c in &CASES {
        let j = first(&build(c, "[]"), 0);
        for (kind, v, from, to) in &edits {
            let s = rebuilt(c, F0, from);
            // 鏡の後の面では矢高の項の符号が逆（位相はそのまま）
            let sc = lensbench_project::surface_edit::signs_at(&s, j).c;
            let sc = if kind.starts_with("ph") { 1.0 } else { sc };
            let moved = s
                .with_params(&[(Param::new(j, Kind::parse(kind).unwrap()), v * sc)])
                .unwrap();
            same_rays(&format!("{}: {kind}", c.name), &moved, &rebuilt(c, F0, to));
        }
    }
}

/// 面の誤差の大きさ・倍率・角度を往路の面で変えると、復路の面にも入る。誤差は往復の 2 回とも光線に入る
#[test]
fn a_figure_error_follows_every_pass() {
    let face = |error: &str| {
        format!(
            r#"{{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8, "figure_error": {{
            "zernike": {{"fringe": true, "norm": 8, "extrapolate": true, "dx": 0, "dy": 0,
              "coef": [0, 0, 0, 0, 1e-3, 5e-4, 1e-3, 0, 0, 2e-3]}}, {error} }} }}"#
        )
    };
    let size = |v: f64, angle: f64| {
        face(&format!(
            r#""size": {{"value": {v}, "measure": "pv"}}, "angle": {angle}"#
        ))
    };
    let scale = |v: f64| face(&format!(r#""scale": {v}, "angle": 20"#));
    let added = |v: f64| {
        face(&format!(
            r#""scale": 1, "added": {{"fringe": false, "norm": 8, "extrapolate": true, "coef": [0, {v}]}}"#
        ))
    };
    let edits = [
        ("errz2", 4e-3, added(1e-3), added(4e-3)),
        ("errsize", 3.0, size(1.0, 20.0), size(3.0, 20.0)),
        ("errscale", -2.0, scale(1.0), scale(-2.0)),
        ("errangle", -70.0, size(1.0, 20.0), size(1.0, -70.0)),
    ];
    for c in &CASES {
        let j = first(&build(c, "[]"), 0);
        for (kind, v, from, to) in &edits {
            let s = rebuilt(c, F0, from);
            let passes = s.surfaces.iter().filter(|d| d.figure().is_some()).count();
            assert!(passes >= 2, "{}", c.name);
            // 係数は、曲率と同じく系の中の光の向きの符号
            let p = Param::new(j, Kind::parse(kind).unwrap());
            let moved = s.with_params(&[(p, *v * s.light_sign(p))]).unwrap();
            same_rays(&format!("{}: {kind}", c.name), &moved, &rebuilt(c, F0, to));
        }
    }
}

/// Irregular の値を往路の面で変えると、復路の面にも入る。偏心と項の角度は光の向きで符号が変わらない
#[test]
fn irregular_values_follow_every_pass() {
    let face = |k: usize, v: f64| {
        let mut p = [0.1, 0.2, 0.3, 0.4, 1e-3, 2e-3, 3e-3, 20.0];
        p[k] = v;
        format!(
            r#"{{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8, "shape": "irregular", "irregular": {{
            "decenter": [{}, {}], "tilt": [{}, {}], "zs": {}, "za": {}, "zc": {}, "angle": {} }} }}"#,
            p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7]
        )
    };
    // 鏡で折った先で往復する面も、上書きで種類だけ・値も替えたものが、面の行に書いたものと同じ
    let coef = "[0.1, 0.5, 0.3, 0.4, 1e-3, 2e-3, 3e-3, 20.0]";
    let plain = r#"{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }"#;
    let asphere = plain.replace(" }", &format!(r#", "asph": {coef} }}"#));
    for c in &CASES {
        for (row, set) in [
            (
                plain,
                format!(r#"{{"shape": "irregular", "asph": {coef}}}"#),
            ),
            (asphere.as_str(), r#"{"shape": "irregular"}"#.to_string()),
        ] {
            let (txt, state) = (c.make)(&format!(r#"[{{"surface": 0, "set": {set}}}]"#));
            let p = Project::from_json(&txt.replace(F0, row)).unwrap();
            let o = ExpandOpts {
                state,
                ..Default::default()
            };
            let got = expand(&p, &env(), &o).unwrap().system;
            same_rays(
                &format!("{}: {set}", c.name),
                &got,
                &rebuilt(c, F0, &face(1, 0.5)),
            );
        }
    }
    for c in &CASES {
        let j = first(&build(c, "[]"), 0);
        for (k, v) in [(1, 0.5), (3, 0.6), (4, 2e-3), (7, 50.0)] {
            let s = rebuilt(
                c,
                F0,
                &face(k, [0.1, 0.2, 0.3, 0.4, 1e-3, 2e-3, 3e-3, 20.0][k]),
            );
            let p = Param::new(j, Kind::Asph(k as u8));
            let moved = s.with_params(&[(p, v * s.light_sign(p))]).unwrap();
            same_rays(
                &format!("{}: {k}", c.name),
                &moved,
                &rebuilt(c, F0, &face(k, v)),
            );
        }
    }
}

/// 面だけの偏心・傾き（往復するブロックの面には surface_edits で書けない）は、往路と復路の面に同じ値を入れた系と同じ
/// （鏡で座標の x・y は裏返らない）。鏡の back の系で、L の面 0・1 は往路の面 3・4、復路の面 9・8
#[test]
fn a_face_decenter_moves_both_passes() {
    let x = build(&CASES[0], "[]");
    assert_eq!((first(&x, 0), first(&x, 1)), (3, 4));
    for (k, back) in [(0, 9), (1, 8)] {
        assert!(x.map[back].back);
        for kind in ["dx", "dy", "tx", "ty", "tz"] {
            let p = |j| Param::new(j, Kind::parse(kind).unwrap());
            let by_param = x.system.with_params(&[(p(first(&x, k)), 0.05)]).unwrap();
            let mut by_hand = x.system.clone();
            by_hand
                .edit_raw(|rx| {
                    rx.pickups.clear();
                    Ok(())
                })
                .unwrap();
            let by_hand = by_hand
                .with_params(&[(p(first(&x, k)), 0.05), (p(back), 0.05)])
                .unwrap();
            same_rays(&format!("face {k} {kind}"), &by_param, &by_hand);
        }
    }
}

fn system(txt: &str) -> System {
    let p = Project::from_json(txt).unwrap();
    expand(
        &p,
        &env(),
        &ExpandOpts {
            state: Some("g"),
            ..Default::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"))
    .system
}

/// 群の中の玉の面で折り返す: 玉 1 つの群（群の偏心・傾き・移動）は、同じ置き方の玉を群の外に置いた系と同じ光線
#[test]
fn a_lens_in_a_group_is_turned_in() {
    let src = r#""source": {"surfaces": [
        { "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }, {"radius": -60, "semi": 8}]}"#;
    for (place, turn) in [
        ("", r#"{"block": "L", "surface": 1}"#),
        ("", r#"{"block": "L", "surface": 0}"#),
        (
            r#""decenter": [0.1, 0.2], "tilt": [0.5, -0.2, 3],"#,
            r#"{"block": "L", "surface": 1}"#,
        ),
    ] {
        let tail = format!(
            r#"{{"type": "air", "t": 20}}, {{"type": "lens", "id": "M", "source": {{"surfaces": [
                {{ "radius": 30, "t": 3, "medium": "N-BK7", "semi": 8 }}, {{"radius": 0, "semi": 8}}]}}}}],
              "beams": [{{"name": "g", "turn": {turn}}}]}}"#
        );
        let alone = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
              {{"type": "lens", "id": "L", {place} {src}}}, {tail}"#
        );
        let grouped = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 7}},
              {{"type": "group", "id": "G", {place} "shift": 3, "blocks": [{{"type": "lens", "id": "L", {src}}}]}}, {tail}"#
        );
        let (a, g) = (system(&alone), system(&grouped));
        // 群の置き方は座標ブレークの形が違うだけ（面の数は違ってよい）
        for f in 0..a.fields.len() {
            let ta = a
                .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
                .unwrap();
            let tg = g
                .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
                .unwrap();
            for (ra, rg) in ta.rays.iter().zip(&tg.rays) {
                assert_eq!(ra.status, rg.status, "{place} {turn}");
                let d = (0..3)
                    .map(|i| (ra.p[i] - rg.p[i]).abs().max((ra.k[i] - rg.k[i]).abs()))
                    .fold((ra.opl - rg.opl).abs(), f64::max);
                assert!(d < 1e-9, "{place} {turn}: field {f}: {d:e}");
            }
        }
    }
}

/// 群の中で、折り返す玉の後ろにブロック（空気・玉）があっても、戻る道はそれをたどらない。同じ並びを群の外に置いた系と同じ光線
#[test]
fn a_turn_in_a_group_leaves_the_blocks_behind_the_lens() {
    let src = r#""source": {"surfaces": [
        { "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }, {"radius": -60, "semi": 8}]}"#;
    let behind = r#"{"type": "air", "t": 2}, {"type": "lens", "id": "N", "source": {"surfaces": [
        { "radius": -35, "t": 2, "medium": "F2", "semi": 8 }, {"radius": 90, "semi": 8}]}}, {"type": "air", "t": 1}"#;
    for (place, turn) in [
        ("", r#"{"block": "L", "surface": 1}"#),
        ("", r#"{"block": "L", "surface": 0}"#),
        (
            r#""decenter": [0.1, 0.2], "tilt": [0.5, -0.2, 3],"#,
            r#"{"block": "L", "surface": 1}"#,
        ),
    ] {
        let tail = format!(
            r#"{{"type": "air", "t": 20}}, {{"type": "lens", "id": "M", "source": {{"surfaces": [
                {{ "radius": 30, "t": 3, "medium": "N-BK7", "semi": 8 }}, {{"radius": 0, "semi": 8}}]}}}}],
              "beams": [{{"name": "g", "turn": {turn}}}]}}"#
        );
        let alone = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
              {{"type": "lens", "id": "L", {place} {src}}}, {behind}, {tail}"#
        );
        let grouped = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 7}},
              {{"type": "group", "id": "G", {place} "shift": 3, "blocks": [{{"type": "lens", "id": "L", {src}}}, {behind}]}}, {tail}"#
        );
        let (a, g) = (system(&alone), system(&grouped));
        for f in 0..a.fields.len() {
            let ta = a
                .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
                .unwrap();
            let tg = g
                .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
                .unwrap();
            for (ra, rg) in ta.rays.iter().zip(&tg.rays) {
                assert_eq!(ra.status, rg.status, "{place} {turn}");
                let d = (0..3)
                    .map(|i| (ra.p[i] - rg.p[i]).abs().max((ra.k[i] - rg.k[i]).abs()))
                    .fold((ra.opl - rg.opl).abs(), f64::max);
                assert!(d < 1e-9, "{place} {turn}: field {f}: {d:e}");
            }
        }
    }
}

/// 中で光束が折り返す群も、展開した系で群の id のパラメータ（`G.dx`・`G.tx`・`G.shift` など）で動かせる。群の範囲は
/// 群の面だけ（戻る道の、群の前のブロックの面は入らない）で、群に偏心・傾き・移動を書いて展開し直した系と同じ光線
#[test]
fn a_group_with_a_turn_inside_is_a_parameter_by_id() {
    let src = r#""source": {"surfaces": [
        { "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }, {"radius": -60, "semi": 8}]}"#;
    let behind = r#"{"type": "air", "t": 2}, {"type": "lens", "id": "N", "source": {"surfaces": [
        { "radius": -35, "t": 2, "medium": "F2", "semi": 8 }, {"radius": 90, "semi": 8}]}}, {"type": "air", "t": 1}"#;
    for (turn, range) in [
        (r#"{"block": "L", "surface": 0}"#, [2, 2]),
        (r#"{"block": "L", "surface": 1}"#, [2, 4]),
        (r#"{"block": "N", "surface": 0}"#, [2, 6]),
        (r#"{"block": "N", "surface": 1}"#, [2, 8]),
    ] {
        let make = |place: &str| {
            system(&format!(
                r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
                  {{"type": "group", "id": "G", {place} "blocks": [{{"type": "lens", "id": "L", {src}}}, {behind}]}},
                  {{"type": "air", "t": 20}}, {{"type": "lens", "id": "M", "source": {{"surfaces": [
                    {{ "radius": 30, "t": 3, "medium": "N-BK7", "semi": 8 }}, {{"radius": 0, "semi": 8}}]}}}}],
                  "beams": [{{"name": "g", "turn": {turn}}}]}}"#
            ))
        };
        let s = make("");
        let g = &s.units[s
            .find_unit("G")
            .unwrap_or_else(|| panic!("{turn}: no unit G"))];
        assert_eq!(g.spans, vec![range], "{turn}");
        for (name, v, place) in [
            ("G.dx", 0.3, r#""decenter": [0.3, 0],"#),
            ("G.dy", -0.2, r#""decenter": [0, -0.2],"#),
            ("G.tx", 0.5, r#""tilt": [0.5, 0, 0],"#),
            ("G.ty", -0.4, r#""tilt": [0, -0.4, 0],"#),
            ("G.shift", 0.7, r#""shift": 0.7,"#),
        ] {
            let a = s
                .with_params(&[(s.param(name).unwrap(), v)])
                .unwrap_or_else(|e| panic!("{turn} {name}: {e}"));
            // 群の置き方は座標ブレークになる（面の数は違ってよい）
            let b = make(place);
            for f in 0..a.fields.len() {
                let ta = a
                    .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
                    .unwrap();
                let tb = b
                    .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
                    .unwrap();
                for (ra, rb) in ta.rays.iter().zip(&tb.rays) {
                    assert_eq!(ra.status, rb.status, "{turn} {name}");
                    let d = (0..3)
                        .map(|i| (ra.p[i] - rb.p[i]).abs().max((ra.k[i] - rb.k[i]).abs()))
                        .fold((ra.opl - rb.opl).abs(), f64::max);
                    assert!(d < 1e-9, "{turn} {name}: field {f}: {d:e}");
                }
            }
        }
    }
}

/// 空気・絞りのブロックの id でパラメータを引ける（`A.t`・`S.semi`）。往復でまた通る空気・絞りの面も同じだけ変わる
#[test]
fn air_and_stop_blocks_are_parameters_by_id() {
    let make = |gap: f64| {
        let txt = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "id": "S", "semi": 2}}, {{"type": "air", "t": 20}},
              {{"type": "lens", "id": "L", "decenter": [0.2, -0.1], "tilt": [1.5, -0.7, 3], "source": {{"surfaces": [
                {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}},
              {{"type": "air", "id": "A", "t": {gap}}}, {{"type": "mirror", "back": true, "surface": {{ "radius": -80, "semi": 10 }} }}]}}"#
        );
        expand(
            &Project::from_json(&txt).unwrap(),
            &env(),
            &ExpandOpts::default(),
        )
        .unwrap()
        .system
    };
    let s = make(30.0);
    let a = s.param("A.t").unwrap();
    assert_eq!(s.param_name(a), "A.t");
    let v = s.get_param(a).unwrap();
    // 空気は傾けた玉の戻りの座標ブレークの後（厚さは座標ブレークの戻りの分を含む）
    same_rays("A.t", &s.with_params(&[(a, v + 2.0)]).unwrap(), &make(32.0));
    let st = s.param("S.semi").unwrap();
    let q = s.with_params(&[(st, 1.5)]).unwrap();
    let semis: Vec<usize> = (0..s.surfaces.len())
        .filter(|&j| q.surfaces[j].semi != s.surfaces[j].semi)
        .collect();
    assert_eq!(semis.len(), 2, "{semis:?}");
    assert!(semis.iter().all(|&j| q.surfaces[j].semi == 1.5));
    // 玉の id は今まで通り玉のパラメータ
    assert!(s.param("L.dx").is_ok());
}

/// 鏡のブロックの id: 形は `id.c`・`id.r`・`id.k`（鏡の面）、動きは玉・群のパラメータ `id.dx`・`id.tx` など（鏡の面だけの
/// 偏心・傾きと同じ光線）
#[test]
fn a_mirror_block_is_a_parameter_by_id() {
    let make = |r: f64| {
        let txt = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "id": "S", "semi": 2}}, {{"type": "air", "t": 20}},
              {{"type": "lens", "id": "L", "source": {{"surfaces": [
                {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}},
              {{"type": "air", "id": "A", "t": 30}}, {{"type": "mirror", "id": "M", "back": true, "surface": {{ "radius": {r}, "semi": 10 }} }}]}}"#
        );
        expand(
            &Project::from_json(&txt).unwrap(),
            &env(),
            &ExpandOpts::default(),
        )
        .unwrap()
        .system
    };
    let s = make(-80.0);
    let r = s.param("M.r").unwrap();
    assert_eq!(s.param_name(r), "M.r");
    same_rays("M.r", &s.with_params(&[(r, -90.0)]).unwrap(), &make(-90.0));
    let c = s.param("M.c").unwrap();
    same_rays(
        "M.c",
        &s.with_params(&[(c, -1.0 / 70.0)]).unwrap(),
        &make(-70.0),
    );
    assert!(s.param("M.k").is_ok());
    let m = (0..s.surfaces.len())
        .find(|&j| s.surfaces[j].is_mirror())
        .unwrap();
    for (k, d) in [("dx", 0.3), ("dy", 0.2), ("tx", 1.0), ("ty", 0.5)] {
        let p = s.param(&format!("M.{k}")).unwrap();
        let q = s.param(&format!("{m}.{k}")).unwrap();
        same_rays(
            k,
            &s.with_params(&[(p, d)]).unwrap(),
            &s.with_params(&[(q, d)]).unwrap(),
        );
    }
}

/// BS の分岐の中の往路を戻る鏡も、id で形（`id.c`）と動き（`id.tx`）を引ける
#[test]
fn a_mirror_in_a_bs_arm_is_a_parameter_by_id() {
    let make = |r: f64| {
        let txt = std::fs::read_to_string(root().join("tests/splitter/mich_RT.json")).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&txt).unwrap();
        v["blocks"][2]["ports"]["b"] = serde_json::json!([
            {"type": "air", "id": "G", "t": 10},
            {"type": "mirror", "id": "M", "back": true, "surface": { "radius": r, "semi": 12 } }
        ]);
        let o = ExpandOpts {
            path: Some("TT"),
            ..Default::default()
        };
        expand(&Project::from_json(&v.to_string()).unwrap(), &env(), &o)
            .unwrap()
            .system
    };
    let s = make(-200.0);
    let c = s.param("M.c").unwrap();
    same_rays(
        "M.c",
        &s.with_params(&[(c, -1.0 / 150.0)]).unwrap(),
        &make(-150.0),
    );
    assert!(s.param("G.t").is_ok());
    let m = (0..s.surfaces.len())
        .find(|&j| s.surfaces[j].is_mirror())
        .unwrap();
    let p = s.param("M.tx").unwrap();
    let q = s.param(&format!("{m}.tx")).unwrap();
    same_rays(
        "M.tx",
        &s.with_params(&[(p, 0.4)]).unwrap(),
        &s.with_params(&[(q, 0.4)]).unwrap(),
    );
}

/// BS の腕の中の群で折り返しても、BS へ戻った後に d の腕（CAM）をたどる。BS を 2 回目に通る面は BS の面
#[test]
fn a_turn_in_a_group_of_a_bs_arm_goes_on_to_the_d_arm() {
    let plain = build(&CASES[6], "[]");
    let grouped = build(&CASES[7], "[]");
    for x in [&plain, &grouped] {
        assert_eq!(x.map.iter().filter(|o| o.is_in("CAM")).count(), 2);
        let bs: Vec<usize> = x
            .map
            .iter()
            .filter_map(|o| o.face.as_ref())
            .filter(|f| f.node.0.len() == 1 && !f.cb)
            .filter(|f| f.node.0[0] == lensbench_project::NodeStep::Block(2))
            .map(|f| f.pass)
            .collect();
        assert_eq!(bs, [0, 0, 0, 1, 1, 1], "{bs:?}");
    }
}

/// 空気に id を書いても書かなくても、同じ名前（`L_air.t`）は同じ面を同じだけ動かす。往復の系（[`CASES`]）と往復の見本で。
/// 前の要素に id が無く名前の無い空気も、復路の同じ空気とつながる（番号で変えても往路だけが動かない）
#[test]
fn an_air_moves_both_ways_with_or_without_an_id() {
    // 木の中の id の無い空気に、前の要素の id から付く名前を書く。all なら、前の要素に id の無い空気にも X1 … を書く
    fn name(blocks: &mut Value, n: &mut usize, all: bool) {
        let mut before = String::new();
        for b in blocks.as_array_mut().unwrap() {
            for k in ["blocks", "/ports/b", "/ports/c", "/ports/d"] {
                let inner = match k {
                    "blocks" => b.get_mut(k),
                    _ => b.pointer_mut(k),
                };
                if let Some(v) = inner.filter(|v| v.is_array()) {
                    name(v, n, all);
                }
            }
            let id = b["id"].as_str().unwrap_or("").to_string();
            if b["type"] == "air" && id.is_empty() {
                *n += 1;
                match (before.is_empty(), all) {
                    (false, _) => b["id"] = json!(format!("{before}_air")),
                    (true, true) => b["id"] = json!(format!("X{n}")),
                    _ => {}
                }
            }
            before = match b["type"].as_str() {
                Some("group" | "splitter" | "air") => String::new(),
                _ => id,
            };
        }
    }
    let mut docs: Vec<(String, String, Option<&str>)> = (CASES.iter())
        .map(|c| {
            let (txt, state) = (c.make)("[]");
            (c.name.to_string(), txt, state)
        })
        .collect();
    let dir = root().join("examples/projects");
    for f in ["P4_double_pass", "P16_twyman_green", "P25_delay_line"] {
        let txt = std::fs::read_to_string(dir.join(f).with_extension("json")).unwrap();
        docs.push((f.to_string(), txt, None));
    }
    let (mut moved, mut linked) = (0, 0);
    for (what, txt, state) in docs {
        let read = |v: &Value| {
            let p = Project::from_json(&v.to_string()).unwrap();
            let o = ExpandOpts {
                state,
                ..Default::default()
            };
            let env = Env {
                base: dir.clone(),
                ..env()
            };
            expand(&p, &env, &o).unwrap().system
        };
        let bare: Value = serde_json::from_str(&txt).unwrap();
        let (mut named, mut all) = (bare.clone(), bare.clone());
        name(&mut named["blocks"], &mut 0, false);
        name(&mut all["blocks"], &mut 0, true);
        let (a, b, c) = (read(&bare), read(&named), read(&all));
        assert_eq!(a.pickups, b.pickups, "{what}");
        assert_eq!(a.pickups, c.pickups, "{what}");
        linked += a.pickups.iter().filter(|q| q.what == Kind::Thick).count();
        for n in b.names.iter().filter(|n| n.name.ends_with("_air")) {
            let q = format!("{}.t", n.name);
            let (pa, pb) = (a.param(&q).unwrap(), b.param(&q).unwrap());
            let v = a.get_param(pa).unwrap();
            assert_eq!(v, b.get_param(pb).unwrap(), "{what} {q}");
            let to = v + 0.7 * v.signum();
            let (x, y) = (a.with_params(&[(pa, to)]), b.with_params(&[(pb, to)]));
            same_rays(&format!("{what} {q}"), &x.unwrap(), &y.unwrap());
            moved += 1;
        }
    }
    assert!(moved >= 8 && linked >= 8, "{moved} {linked}");
}

/// 展開した系の値は、つないだピックアップの値そのもの（丸めだけ違う値を残すと、保存して読み直した系の光線が変わる）
#[test]
fn linked_values_are_what_the_pickups_give() {
    let dir = root().join("examples/projects");
    let txt = std::fs::read_to_string(dir.join("P16_twyman_green.json")).unwrap();
    let mut linked = 0;
    for path in ["TR", "RT"] {
        for k in 0..60 {
            let size = 15.0 + 0.1 * k as f64;
            let mut v: Value = serde_json::from_str(&txt).unwrap();
            v["path"] = json!(path);
            v["blocks"][2]["size"] = json!(size);
            let p = Project::from_json(&v.to_string()).unwrap();
            let env = Env {
                base: dir.clone(),
                ..env()
            };
            let s = expand(&p, &env, &ExpandOpts::default()).unwrap().system;
            linked += s.pickups.len();
            let mut t = s.clone();
            t.resolve_links().unwrap();
            for (j, (a, b)) in s.surfaces.iter().zip(&t.surfaces).enumerate() {
                assert_eq!(
                    a.t.to_bits(),
                    b.t.to_bits(),
                    "{path} {size} S{j}: {} {}",
                    a.t,
                    b.t
                );
                assert_eq!(
                    a.c.to_bits(),
                    b.c.to_bits(),
                    "{path} {size} S{j}: {} {}",
                    a.c,
                    b.c
                );
            }
        }
    }
    assert!(linked > 0);
}
