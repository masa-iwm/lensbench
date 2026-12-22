//! 光束の組（`beams`）: 名前で経路・状態を選ぶ、名前の誤り、戻りの面の参照（`back`・`pass`）。

use lensbench_core::system::{FieldSel, Frame};
use lensbench_core::System;
use lensbench_project::{expand, Env, ExpandOpts, Project};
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

/// tests/splitter の照合の系に欄を足して読む
fn case(name: &str, extra: &str) -> Project {
    let txt = std::fs::read_to_string(root().join(format!("tests/splitter/{name}.json"))).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&txt).unwrap();
    let x: serde_json::Value = serde_json::from_str(extra).unwrap();
    for (k, val) in x.as_object().unwrap() {
        v[k] = val.clone();
    }
    Project::from_json(&v.to_string()).unwrap()
}

fn sys(p: &Project, state: Option<&str>, path: Option<&str>) -> System {
    expand(
        p,
        &env(),
        &ExpandOpts {
            state,
            path,
            ..Default::default()
        },
    )
    .unwrap()
    .system
}

const PX: [f64; 5] = [0.0, 0.7, -0.5, 0.3, 0.0];
const PY: [f64; 5] = [0.0, 0.2, 0.6, -0.9, -1.0];

/// 全視野・全波長の光線（像面の位置・方向・光路長・けられ）がそろって同じ
fn identical(a: &System, b: &System) {
    assert_eq!(a.surfaces.len(), b.surfaces.len());
    for f in 0..a.fields.len() {
        for w in 0..a.wavelengths.len() {
            let ta = a
                .try_trace(FieldSel::Index(f), &PX, &PY, Some(w), None, false)
                .unwrap();
            let tb = b
                .try_trace(FieldSel::Index(f), &PX, &PY, Some(w), None, false)
                .unwrap();
            for (ra, rb) in ta.rays.iter().zip(&tb.rays) {
                assert_eq!((ra.status, ra.vig), (rb.status, rb.vig));
                assert_eq!((ra.p, ra.k), (rb.p, rb.k));
                assert_eq!(ra.opl.to_bits(), rb.opl.to_bits());
            }
        }
    }
}

/// 照合済みのマイケルソン・トワイマングリーンの経路を光束として選ぶと、経路を直に選んだ系と同じ
#[test]
fn beams_select_the_checked_paths() {
    for (name, paths) in [
        ("mich_RT", ["RT", "TR"]),
        ("mich_TR", ["TR", "RT"]),
        ("tg_TR", ["TR", "RT"]),
    ] {
        let p = case(
            name,
            &format!(
                r#"{{"beams": [{{"name": "a", "path": "{}", "role": "sample"}},
                              {{"name": "b", "path": "{}", "role": "reference", "analyze": false}}]}}"#,
                paths[0], paths[1]
            ),
        );
        assert_eq!(p.beam_names(), ["a", "b"]);
        for (beam, path) in ["a", "b"].into_iter().zip(paths) {
            identical(&sys(&p, Some(beam), None), &sys(&p, None, Some(path)));
        }
        // 読み書きで変わらない
        let q = Project::from_json(&p.to_json()).unwrap();
        assert_eq!(q.beams, p.beams);
    }
}

/// 光束の状態を当て、経路を省けば状態・プロジェクトの経路
#[test]
fn a_beam_applies_its_state() {
    let p = case(
        "mich_RT",
        r#"{"states": [{"name": "near", "system": {"object_distance": 40, "path": "TR"}}],
            "beams": [{"name": "refb", "path": "RT", "state": "near"},
                      {"name": "near_only", "state": "near"}]}"#,
    );
    let r = p.with_state("refb").unwrap();
    assert_eq!(
        (r.object_distance, r.path.as_deref()),
        (Some(40.0), Some("RT"))
    );
    let n = p.with_state("near_only").unwrap();
    assert_eq!(n.path.as_deref(), Some("TR"));
    identical(
        &sys(&p, Some("refb"), None),
        &sys(&p.with_state("near").unwrap(), None, Some("RT")),
    );
    // 状態・光束の一覧は残る
    assert_eq!(r.beams.len(), 2);
    assert_eq!(r.states.len(), 1);
}

/// 名前の誤りは読むときに誤り。無い名前の誤りは光束の名前も挙げる
#[test]
fn beam_names_are_checked() {
    let head = std::fs::read_to_string(root().join("tests/splitter/mich_RT.json")).unwrap();
    let with = |extra: &str| {
        let mut v: serde_json::Value = serde_json::from_str(&head).unwrap();
        let x: serde_json::Value = serde_json::from_str(extra).unwrap();
        for (k, val) in x.as_object().unwrap() {
            v[k] = val.clone();
        }
        Project::from_json(&v.to_string())
            .map(|_| ())
            .unwrap_err()
            .to_string()
    };
    for (extra, want) in [
        (
            r#"{"beams": [{"name": "a"}, {"name": "a"}]}"#,
            "two or more beams named a",
        ),
        (r#"{"beams": [{"name": " "}]}"#, "beam 1: the name is empty"),
        (
            r#"{"beams": [{"name": "ref"}]}"#,
            "beam ref: 0, ref and reference mean the reference sphere in interference",
        ),
        (
            r#"{"states": [{"name": "a"}], "beams": [{"name": "a"}]}"#,
            "beam a: a state has the same name",
        ),
        (
            r#"{"beams": [{"name": "a", "state": "x"}]}"#,
            "beam a: no state x",
        ),
        (r#"{"beams": [{"name": "a", "path": "TX"}]}"#, "beam a:"),
        (
            r#"{"beams": [{"name": "a", "turn": {"block": "L", "surface": 0, "back": true}}]}"#,
            "unknown field `back`",
        ),
    ] {
        let e = with(extra);
        assert!(e.contains(want), "{extra}: {e}");
    }
    let p = case("mich_RT", r#"{"beams": [{"name": "refb", "path": "RT"}]}"#);
    let e = p.with_state("x").unwrap_err().to_string();
    assert!(e.contains("no state or beam x (beams: refb)"), "{e}");
    // 状態で光束の組は変えられない（読むときに誤り）
    let e = with(
        r#"{"states": [{"name": "s", "system": {"beams": []}}], "beams": [{"name": "refb"}]}"#,
    );
    assert!(e.contains("beams can't be changed"), "{e}");
    // 経路を持つ光束に別の経路は渡せない
    let p = case("mich_RT", r#"{"beams": [{"name": "refb", "path": "RT"}]}"#);
    let e = expand(
        &p,
        &env(),
        &ExpandOpts {
            state: Some("refb"),
            path: Some("TR"),
            ..Default::default()
        },
    )
    .map(|_| ())
    .unwrap_err()
    .to_string();
    assert!(e.contains("beam refb has its own path"), "{e}");
}

const HEAD: &str = r#""wavelengths": [{"um": 0.5875618}], "glass_catalogs": ["SCHOTT"],
  "aperture": {"type": "epd", "value": 4}, "object_distance": 100,"#;

/// 玉 L を往復するダブルパス（L の面 0 は R 40、面 1 は R −60）
fn double_pass(glrs: &str, ops: &str) -> Result<lensbench_project::Expansion, String> {
    let txt = format!(
        r#"{{ {HEAD} {glrs} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
          {{"type": "lens", "id": "L", "surface_ops": {ops}, "source": {{"surfaces": [
             {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}},
          {{"type": "air", "t": 20}}, {{"type": "mirror", "back": true, "surface": {{ "semi": 10 }} }}]}}"#
    );
    let p = Project::from_json(&txt).map_err(|e| e.to_string())?;
    expand(&p, &env(), &ExpandOpts::default()).map_err(|e| e.to_string())
}

/// 面の参照の back で復路の面を指す（面の番号は往路と同じで、復路は逆の順）
#[test]
fn back_refers_to_the_return_faces() {
    let x = double_pass(
        r#""glrs": {"block": "L", "surface": 0, "back": true},"#,
        "[]",
    )
    .unwrap();
    let s = &x.system;
    let g = s.glrs;
    assert!(x.map[g].back, "{g}");
    // 面 0（R 40）を鏡の後で通る（鏡の後も面の形の曲率は同じ符号）
    assert!(
        (s.surfaces[g].c - 1.0 / 40.0).abs() < 1e-15,
        "{}",
        s.surfaces[g].c
    );
    let fwd = double_pass(r#""glrs": {"block": "L", "surface": 0},"#, "[]").unwrap();
    assert!(!fwd.map[fwd.system.glrs].back);
    assert!(fwd.system.glrs < g);

    // 復路の面へのピックアップ: 復路の面 0 の曲率を往路の面 1 から
    let x = double_pass(
        "",
        r#"[{"op": "add_pickup", "dst": {"block": "L", "surface": 0, "back": true},
             "src": {"block": "L", "surface": 1}, "what": "c"}]"#,
    )
    .unwrap();
    let s = &x.system;
    let j = s.pickups[0].dst;
    assert!(x.map[j].back);
    assert!(
        (s.surfaces[j].c + 1.0 / 60.0).abs() < 1e-15,
        "{}",
        s.surfaces[j].c
    );

    // 範囲の外の pass・面、復路の座標ブレークは誤り
    for (glrs, want) in [
        (
            r#""glrs": {"block": "L", "surface": 0, "back": true, "pass": 1},"#,
            "block L pass 1 (1 return passes)",
        ),
        (
            r#""glrs": {"block": "L", "surface": 2, "back": true},"#,
            "block L surface 2 (2 surfaces in the pass)",
        ),
        (
            r#""glrs": {"block": "L", "surface": 0, "back": true, "coordbrk": true},"#,
            "a coordinate break of the return path can't be chosen",
        ),
    ] {
        let e = double_pass(glrs, "[]").map(|_| ()).unwrap_err();
        assert!(e.contains(want), "{glrs}: {e}");
    }
    // pass 0・back なしは書き出さない（今のファイルと同じ）
    let p = Project::from_json(&format!(
        r#"{{ {HEAD} "glrs": {{"block": "L", "surface": 1, "pass": 0}}, "blocks": [{{"type": "stop", "semi": 2}}]}}"#
    ))
    .unwrap();
    let v: serde_json::Value = serde_json::from_str(&p.to_json()).unwrap();
    assert_eq!(v["glrs"], serde_json::json!({"block": "L", "surface": 1}));
}

/// 玉 L（面 0 は R 40、面 1 は R −60、N-BK7）を通り、光束 g の turn で折り返す系。other は L の後のブロック
fn turned(turn: &str, other: &str) -> Result<System, String> {
    let txt = format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
          {{"type": "lens", "id": "L", "source": {{"surfaces": [
             {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}},
          {{"type": "air", "t": 20}} {other}],
          "beams": [{{"name": "g", "turn": {turn}}}]}}"#
    );
    let p = Project::from_json(&txt).map_err(|e| e.to_string())?;
    expand(
        &p,
        &env(),
        &ExpandOpts {
            state: Some("g"),
            ..Default::default()
        },
    )
    .map(|x| x.system)
    .map_err(|e| e.to_string())
}

/// 垂直入射の境界の反射率
fn fresnel(n: f64) -> f64 {
    ((n - 1.0) / (n + 1.0)).powi(2)
}

/// 並べた turn がたどれなければ何番目の折り返しかを言う（面 1 で戻った後の復路に面 1 は無い・面 0 で進んだ後の往路に面 0 は無い）
#[test]
fn unreached_turns_are_named() {
    let e = turned(
        r#"[{"block": "L", "surface": 1}, {"block": "L", "surface": 1}]"#,
        "",
    )
    .unwrap_err();
    assert!(
        e.contains("turn 2: block L surface 1 (pass 0) is not on the way back"),
        "{e}"
    );
    let e = turned(
        r#"[{"block": "L", "surface": 1}, {"block": "L", "surface": 0}, {"block": "L", "surface": 0}]"#,
        "",
    )
    .unwrap_err();
    assert!(e.contains("turn 3:") && e.contains("on the way out"), "{e}");
    // 玉の中の往路の続きの折り返しの面が玉の外（面 2 枚の玉の面 2）: 1 つ目と同じ誤り（落ちない）
    let e = turned(
        r#"[{"block": "L", "surface": 1}, {"block": "L", "surface": 0}, {"block": "L", "surface": 2}]"#,
        "",
    )
    .unwrap_err();
    assert!(
        e.contains("turn: surface 2 (2 surfaces in the block)"),
        "{e}"
    );
    // 2 回で往路に戻れば元の像面まで進む
    let s = turned(
        r#"[{"block": "L", "surface": 1}, {"block": "L", "surface": 0}]"#,
        "",
    )
    .unwrap();
    assert_eq!(s.surfaces.iter().filter(|d| d.is_mirror()).count(), 2);
}

/// 玉の中で折り返して通らない面があっても、面の上書きの曲率・半径は通った面の全部の回に当たる（復路の面の数が往路と違う）
#[test]
fn surface_edits_reach_the_faces_a_turn_passes() {
    let p = |edit: &str| {
        let txt = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
              {{"type": "lens", "id": "L", "source": {{"surfaces": [
                 {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}{edit}}},
              {{"type": "air", "t": 20}}],
              "beams": [{{"name": "g", "turn": [{{"block": "L", "surface": 1}}, {{"block": "L", "surface": 0}}]}}]}}"#
        );
        sys(&Project::from_json(&txt).unwrap(), Some("g"), None)
    };
    let (a, b) = (
        p(""),
        p(r#", "surface_edits": [{"surface": 0, "set": {"radius": 80.0}}]"#),
    );
    // 往路の面 0・面 1 で反射・面 0 で反射・面 1（面 0 を通る 2 回だけが変わる）
    let changed: Vec<usize> = (0..a.surfaces.len())
        .filter(|&j| a.surfaces[j].c != b.surfaces[j].c)
        .collect();
    assert_eq!(changed.len(), 2, "{changed:?}");
    for j in changed {
        assert!((b.surfaces[j].c.abs() - 1.0 / 80.0).abs() < 1e-15);
    }
}

/// 3 面の玉 L（曲率 1/40・−1/60・−1/100）の光束 g の系。row は L の面 k の行の項目、lens は玉の項目、group なら L の前に玉 A（曲率
/// 1/30・−1/31）を置いた群 G に入れ、group を G の項目にする
fn turned3(
    turn: &str,
    (k, row): (usize, &str),
    lens: &str,
    group: Option<&str>,
) -> Result<System, String> {
    let r = |i: usize| if i == k { row } else { "" };
    let l = format!(
        r#"{{"type": "lens", "id": "L"{lens}, "source": {{"surfaces": [
          {{"radius": 40, "t": 4, "medium": "N-BK7"{}}}, {{"radius": -60, "t": 2, "medium": "F2"{}}},
          {{"radius": -100{}}}]}}}}"#,
        r(0),
        r(1),
        r(2)
    );
    let b = match group {
        Some(g) => format!(
            r#"{{"type": "group", "id": "G"{g}, "blocks": [{{"type": "lens", "id": "A", "source": {{"surfaces": [
              {{"radius": 30, "t": 3, "medium": "N-BK7"}}, {{"radius": -31}}]}}}}, {{"type": "air", "t": 5}}, {l}]}}"#
        ),
        None => l,
    };
    let p = Project::from_json(&format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {b},
          {{"type": "air", "t": 20}}], "beams": [{{"name": "g", "turn": {turn}}}]}}"#
    ))
    .map_err(|e| e.to_string())?;
    let o = ExpandOpts {
        state: Some("g"),
        ..Default::default()
    };
    expand(&p, &env(), &o)
        .map(|x| x.system)
        .map_err(|e| e.to_string())
}

const LAMBERT: &str = r#""scatter": {"model": "lambert"}"#;

/// 系の中の半径 r の面（符号は問わない）
fn at_radius(s: &System, r: f64) -> Vec<usize> {
    (0..s.surfaces.len())
        .filter(|&j| (s.surfaces[j].c.abs() - 1.0 / r).abs() < 1e-12)
        .collect()
}

const TURNS: [&str; 5] = [
    r#"{"block": "L", "surface": 0}"#,
    r#"{"block": "L", "surface": 1}"#,
    r#"{"block": "L", "surface": 2}"#,
    r#"[{"block": "L", "surface": 1}, {"block": "L", "surface": 0}]"#,
    r#"[{"block": "L", "surface": 2}, {"block": "L", "surface": 1}, {"block": "L", "surface": 2}]"#,
];

/// 光束の turn で折り返す玉の仕上げは、面の行・面の上書き・縁のどれに書いても、その面を通る回の全部（折り返す面も）に付く。
/// 光束が届かない面の仕上げは飛ばし、系は組める。玉に無い面は誤り
#[test]
fn finishes_reach_the_faces_a_turn_passes() {
    let faces = |s: &System| -> Vec<usize> {
        let mut v: Vec<usize> = s.finishes.iter().filter_map(|f| f.surface).collect();
        v.sort_unstable();
        v
    };
    for turn in TURNS {
        for (i, r) in [40.0, 60.0, 100.0].into_iter().enumerate() {
            let edit = format!(r#", "surface_edits": [{{"surface": {i}, "set": {{{LAMBERT}}}}}]"#);
            let s = turned3(turn, (i, &format!(", {LAMBERT}")), "", None).unwrap();
            assert_eq!(faces(&s), at_radius(&s, r), "{turn} row {i}");
            let s = turned3(turn, (9, ""), &edit, None).unwrap();
            assert_eq!(faces(&s), at_radius(&s, r), "{turn} edit {i}");
            // 偏心・傾きのある玉は 1 回だけ折り返せる
            if !turn.starts_with('[') {
                let moved = format!(r#", "decenter": [0.1, 0]{edit}"#);
                let s = turned3(turn, (9, ""), &moved, None).unwrap();
                assert_eq!(faces(&s), at_radius(&s, r), "{turn} moved {i}");
            }
        }
        let s = turned3(turn, (9, ""), r#", "edge": {"reflectance": 0.1}"#, None).unwrap();
        let edges: Vec<usize> = s.finishes.iter().filter_map(|f| f.edge).collect();
        assert_eq!(edges, at_radius(&s, 40.0), "{turn} edge");
        let edit = format!(r#", "surface_edits": [{{"surface": 3, "set": {{{LAMBERT}}}}}]"#);
        let e = turned3(turn, (9, ""), &edit, None).unwrap_err();
        assert!(e.contains("block L surface 3 (3 surfaces)"), "{turn}: {e}");
    }
}

/// 群の中の玉を turn で折り返しても、群に書いた面の上書き（仕上げと半径）は群の面の番号で当たる（折り返す玉の面の番号と
/// 取り違えない）。光束が届かない面は飛ばす
#[test]
fn group_edits_keep_the_group_numbers_in_a_turn() {
    for turn in TURNS {
        let base = turned3(turn, (9, ""), "", Some("")).unwrap();
        for (i, r) in [30.0, 31.0, 40.0, 60.0, 100.0].into_iter().enumerate() {
            let want = at_radius(&base, r);
            let edit = |set: &str| {
                let g = format!(r#", "surface_edits": [{{"surface": {i}, "set": {{{set}}}}}]"#);
                turned3(turn, (9, ""), "", Some(&g)).unwrap()
            };
            let mut f: Vec<usize> = (edit(LAMBERT).finishes.iter())
                .filter_map(|f| f.surface)
                .collect();
            f.sort_unstable();
            assert_eq!(f, want, "{turn} finish {i}");
            let s = edit(r#""radius": 77"#);
            assert_eq!(at_radius(&s, 77.0), want, "{turn} radius {i}");
        }
    }
}

/// 群の面 i の上書き（半径）が、曲率の大きさ 1/r の面の全部に当たる。blocks は群 G（"EDIT" に項目を入れる）
fn check_group_edits(blocks: &str, turn: &str, radii: &[f64]) {
    let run = |edit: &str| {
        let p = Project::from_json(&format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {},
              {{"type": "air", "t": 20}}], "beams": [{{"name": "g", "turn": {turn}}}]}}"#,
            blocks.replace("EDIT", edit)
        ))
        .unwrap();
        sys(&p, Some("g"), None)
    };
    let base = run("");
    for (i, &r) in radii.iter().enumerate() {
        let s = run(&format!(
            r#", "surface_edits": [{{"surface": {i}, "set": {{"radius": 77}}}}]"#
        ));
        assert_eq!(at_radius(&s, 77.0), at_radius(&base, r), "{turn} {i}");
    }
}

/// 群の中の、偏心・傾きのある群の中の玉で折り返しても、外側の群の番号がずれない（戻る道で内側の群の前へ出る
/// 座標ブレークで復路が切れない）
#[test]
fn outer_group_edits_keep_the_numbers_past_a_moved_group() {
    for moved in ["", r#", "decenter": [0.1, 0]"#, r#", "tilt": [1, 0, 0]"#] {
        let b = format!(
            r#"{{"type": "group", "id": "G"EDIT, "blocks": [
              {{"type": "lens", "id": "A", "source": {{"surfaces": [{{"radius": 30, "t": 3, "medium": "N-BK7"}}, {{"radius": -31}}]}}}},
              {{"type": "air", "t": 5}},
              {{"type": "group", "id": "H"{moved}, "blocks": [
                {{"type": "lens", "id": "L", "source": {{"surfaces": [{{"radius": 40, "t": 4, "medium": "N-BK7"}}, {{"radius": -60}}]}}}}]}}]}}"#
        );
        for k in 0..2 {
            let turn = format!(r#"{{"block": "L", "surface": {k}}}"#);
            check_group_edits(&b, &turn, &[30.0, 31.0, 40.0, 60.0]);
        }
    }
}

/// 群の先頭の玉だけを通って戻る光束でも、群の届かない面の上書きは飛ばす（群を 1 つの玉と見ない）
#[test]
fn group_edits_past_a_turned_first_lens_are_skipped() {
    let b = r#"{"type": "group", "id": "G"EDIT, "blocks": [
      {"type": "lens", "id": "L", "source": {"surfaces": [{"radius": 40, "t": 4, "medium": "N-BK7"}, {"radius": -60}]}},
      {"type": "air", "t": 5},
      {"type": "lens", "id": "A", "source": {"surfaces": [{"radius": 30, "t": 3, "medium": "N-BK7"}, {"radius": -31}]}}]}"#;
    for k in 0..2 {
        let turn = format!(r#"{{"block": "L", "surface": {k}}}"#);
        check_group_edits(b, &turn, &[40.0, 60.0, 30.0, 31.0]);
    }
}

/// turn で玉の面 0 で折り返すと、同じ形の鏡で戻る系と光線の道は同じで、強さは境界の反射率
#[test]
fn turn_reflects_at_a_lens_face() {
    use lensbench_analysis::defs::mean_transmission;
    let s = turned(r#"{"block": "L", "surface": 0}"#, "").unwrap();
    let m = Project::from_json(&format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
          {{"type": "mirror", "back": true, "surface": {{ "radius": 40, "semi": 8 }} }}]}}"#
    ))
    .unwrap();
    let m = expand(&m, &env(), &ExpandOpts::default()).unwrap().system;
    assert_eq!(s.surfaces.len(), m.surfaces.len());
    let j = s.surfaces.iter().position(|d| d.is_mirror()).unwrap();
    let r = s.surfaces[j].reflect.as_ref().unwrap();
    assert_eq!(r.mat, "N-BK7");
    let nbk7 = r.n[0];
    assert!((nbk7 - 1.5168).abs() < 1e-3, "{nbk7}");
    let ta = s
        .try_trace(FieldSel::Index(0), &PX, &PY, Some(0), None, false)
        .unwrap();
    let tb = m
        .try_trace(FieldSel::Index(0), &PX, &PY, Some(0), None, false)
        .unwrap();
    for (ra, rb) in ta.rays.iter().zip(&tb.rays) {
        assert_eq!(ra.status, rb.status);
        for i in 0..3 {
            assert!((ra.p[i] - rb.p[i]).abs() < 1e-12 && (ra.k[i] - rb.k[i]).abs() < 1e-12);
        }
        assert!((ra.opl - rb.opl).abs() < 1e-9);
    }
    let t = mean_transmission(&s, FieldSel::Index(0), 0).unwrap();
    assert!((t - fresnel(nbk7)).abs() < 2e-4, "{t}");

    // 面 1（後ろは空気）で折り返すと、玉の中を戻って面 0 を出る: 入る・出るの透過と面 1 の反射
    let s = turned(r#"{"block": "L", "surface": 1}"#, "").unwrap();
    let j = s.surfaces.iter().position(|d| d.is_mirror()).unwrap();
    assert_eq!(s.surfaces[j].reflect.as_ref().unwrap().r#mat, "AIR");
    assert_eq!(s.surfaces[j].reflect.as_ref().unwrap().n, vec![1.0]);
    let t = mean_transmission(&s, FieldSel::Index(0), 0).unwrap();
    let r = fresnel(nbk7);
    assert!((t - r * (1.0 - r).powi(2)).abs() < 3e-4, "{t}");
    // 戻りで面 0 を出た後は空気、像は物体の側
    let last = &s.surfaces[s.surfaces.len() - 2];
    assert!(last.mat.glass().is_none(), "{:?}", last.mat);
}

/// turn の誤り: 面の番号の外、経路に無いブロック、群の中、OFF
#[test]
fn turn_errors() {
    for (turn, want) in [
        (
            r#"{"block": "L", "surface": 2}"#,
            "turn: surface 2 (2 surfaces in the block)",
        ),
        (
            r#"{"block": "X", "surface": 0}"#,
            "turn: block X (pass 0) is not on the path",
        ),
        (
            r#"{"block": "L", "surface": 0, "pass": 1}"#,
            "turn: block L (pass 1) is not on the path",
        ),
    ] {
        let e = turned(turn, "").map(|_| ()).unwrap_err();
        assert!(e.contains(want), "{turn}: {e}");
    }
}

/// tests/splitter の系 name の blocks に edit を当て、光束 g（path と turn）を足して展開する
fn bs_turned(
    name: &str,
    path: &str,
    turn: &str,
    edit: impl Fn(&mut serde_json::Value),
) -> Result<System, String> {
    let txt = std::fs::read_to_string(root().join(format!("tests/splitter/{name}.json"))).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&txt).unwrap();
    v.as_object_mut().unwrap().remove("path");
    edit(&mut v["blocks"]);
    v["beams"] = serde_json::from_str(&format!(
        r#"[{{"name": "g", "path": "{path}", "turn": {turn}}}]"#
    ))
    .unwrap();
    let p = Project::from_json(&v.to_string()).map_err(|e| e.to_string())?;
    expand(
        &p,
        &env(),
        &ExpandOpts {
            state: Some("g"),
            ..Default::default()
        },
    )
    .map(|x| x.system)
    .map_err(|e| e.to_string())
}

/// BS の面の turn の誤り: 面の書き方、分ける面、BS の形にない面、その回に当たらない面、並びの途中、理想面・OFF・群の中
#[test]
fn bs_turn_errors() {
    let none = |_: &mut serde_json::Value| {};
    for (name, path, turn, want) in [
        (
            "mich_RT",
            "T",
            r#"{"block": "BS", "surface": 0}"#,
            "block BS is a BS, so write the face",
        ),
        (
            "mich_RT",
            "T",
            r#"{"block": "BS", "surface": 0, "face": "a"}"#,
            "a turn takes either surface (a lens) or face (a BS)",
        ),
        (
            "mich_RT",
            "TT",
            r#"[{"block": "BS", "face": "b"}, {"block": "BS", "face": "a"}]"#,
            "a turn at a BS face must be the last turn",
        ),
        (
            "plate_T",
            "T",
            r#"{"block": "BS", "face": "front"}"#,
            "face front: the face splits the beam",
        ),
        (
            "mich_RT",
            "T",
            r#"{"block": "BS", "face": "front"}"#,
            "a cube has the faces a, b, c and d",
        ),
        (
            "mich_RT",
            "T",
            r#"{"block": "BS", "face": "c"}"#,
            "face c: the beam doesn't meet the face on this pass (it goes from port A to port B)",
        ),
        (
            "plate_T",
            "R",
            r#"{"block": "BS", "face": "back"}"#,
            "(it goes from port A to port C)",
        ),
        (
            "mich_RT",
            "T",
            r#"{"block": "BS", "face": "b", "pass": 9}"#,
            "turn 1: BS BS face b (pass 9) is not on the path",
        ),
    ] {
        let e = bs_turned(name, path, turn, none).map(|_| ()).unwrap_err();
        assert!(e.contains(want), "{name} {turn}: {e}");
    }
    let bs = |b: &mut serde_json::Value| b.as_array_mut().unwrap().pop().unwrap();
    let face = r#"{"block": "BS", "face": "a"}"#;
    // 理想面
    let e = bs_turned("mich_RT", "T", face, |b| b[2]["form"] = "ideal".into()).unwrap_err();
    assert!(e.contains("an ideal BS has no faces"), "{e}");
    // OFF
    let e = bs_turned("plate_T", "T", face, |b| b[2]["on"] = false.into()).unwrap_err();
    assert!(e.contains("face a: the BS is OFF"), "{e}");
    // 群の中
    let e = bs_turned("mich_RT", "T", face, |b| {
        let x = bs(b);
        b.as_array_mut()
            .unwrap()
            .push(serde_json::json!({"type": "group", "blocks": [x]}));
    })
    .unwrap_err();
    assert!(e.contains("a BS inside a group can't be turned in"), "{e}");
    // 分岐の無い BS へ戻る道で入り、B から出る（戻った先を置けない）
    let e = bs_turned(
        "plate_T",
        "TT",
        r#"{"block": "BS", "face": "back", "pass": 1}"#,
        |b| {
            b.as_array_mut()
                .unwrap()
                .push(serde_json::json!({"type": "mirror", "back": true, "surface": {"semi": 20}}));
        },
    )
    .unwrap_err();
    assert!(e.contains("leaves by port"), "{e}");
}

/// BS の面の turn: キューブの入口の面 a で返すと来た道を戻り、像は物体の側。分岐の無い平板の裏で返すと、後ろの
/// ブロックが出た口（T で C、R で B）の先に続く
#[test]
fn bs_turn_paths() {
    let none = |_: &mut serde_json::Value| {};
    let s = bs_turned("mich_RT", "", r#"{"block": "BS", "face": "a"}"#, none).unwrap();
    let mirrors: Vec<_> = s.surfaces.iter().filter(|d| d.is_mirror()).collect();
    assert_eq!(mirrors.len(), 1);
    assert_eq!(mirrors[0].reflect.as_ref().unwrap().mat, "N-BK7");
    for (path, port) in [("TT", "C"), ("TR", "B")] {
        let s = bs_turned("plate_T", path, r#"{"block": "BS", "face": "back"}"#, none).unwrap();
        // 裏の中からの反射（反対側は空気）と、R なら表の中からの反射
        let refl: Vec<&str> = s
            .surfaces
            .iter()
            .filter_map(|d| d.reflect.as_ref())
            .map(|r| r.mat.as_str())
            .collect();
        let want: &[&str] = if port == "C" {
            &["AIR"]
        } else {
            &["AIR", "AIR"]
        };
        assert_eq!(refl, want, "{path}");
        // 後ろの玉まで続く
        assert!(
            s.surfaces.iter().any(|d| d.mat.glass() == Some("N-BK7")
                && d.reflect.is_none()
                && !d.comment.contains("BS")),
            "{path}"
        );
    }
}

/// BS の腕の玉で turn すると、戻りは BS で経路の文字の口へ出る。同じ所の平面鏡で戻る系と光線の道が同じ
#[test]
fn turn_returns_through_a_bs() {
    let txt = std::fs::read_to_string(root().join("tests/splitter/mich_RT.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&txt).unwrap();
    v["blocks"][2]["ports"]["b"] = serde_json::json!([
        {"type": "air", "t": 10},
        {"type": "lens", "id": "W", "source": {"surfaces": [
            { "radius": 0, "t": 2, "medium": "N-BK7", "semi": 8 }, {"radius": 0, "semi": 8}]}},
        {"type": "air", "t": 18},
        {"type": "mirror", "back": true, "surface": { "semi": 12 } }
    ]);
    v["beams"] =
        serde_json::json!([{"name": "g", "path": "TT", "turn": {"block": "W", "surface": 0}}]);
    let p = Project::from_json(&v.to_string()).unwrap();
    let s = sys(&p, Some("g"), None);
    // 光束の状態の経路の一覧は、折り返す玉を通る経路だけ（ほかの腕の経路で止まらない）
    let ps = lensbench_project::paths(&p.with_state("g").unwrap(), &env()).unwrap();
    assert!(
        !ps.is_empty() && ps.iter().all(|q| q.starts_with('T')),
        "{ps:?}"
    );
    v["blocks"][2]["ports"]["b"] = serde_json::json!([
        {"type": "air", "t": 10},
        {"type": "mirror", "back": true, "surface": { "semi": 12 } }
    ]);
    v["beams"] = serde_json::json!([]);
    let m = Project::from_json(&v.to_string()).unwrap();
    let m = sys(&m, None, Some("TT"));
    assert_eq!(s.surfaces.len(), m.surfaces.len());
    let ta = s
        .try_trace(FieldSel::Index(0), &PX, &PY, Some(0), None, false)
        .unwrap();
    let tb = m
        .try_trace(FieldSel::Index(0), &PX, &PY, Some(0), None, false)
        .unwrap();
    for (ra, rb) in ta.rays.iter().zip(&tb.rays) {
        assert_eq!(ra.status, rb.status);
        for i in 0..3 {
            assert!((ra.p[i] - rb.p[i]).abs() < 1e-12 && (ra.k[i] - rb.k[i]).abs() < 1e-12);
        }
        assert!((ra.opl - rb.opl).abs() < 1e-9);
    }
}

/// BS の腕の中の群で、折り返す玉の後ろに玉があっても、戻る道はそれをたどらずに BS の次の口へ出る。群にしない並びと同じ系
#[test]
fn turn_in_a_group_in_a_bs_arm_leaves_the_lenses_behind() {
    let txt = std::fs::read_to_string(root().join("tests/splitter/mich_RT.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&txt).unwrap();
    let inner = serde_json::json!([
        {"type": "lens", "id": "W", "source": {"surfaces": [
            { "radius": 60, "t": 2, "medium": "N-BK7", "semi": 8 }, {"radius": -90, "semi": 8}]}},
        {"type": "air", "t": 3},
        {"type": "lens", "id": "X", "source": {"surfaces": [
            { "radius": -40, "t": 2, "medium": "F2", "semi": 8 }, {"radius": 70, "semi": 8}]}},
        {"type": "air", "t": 1}
    ]);
    let arm = |group: bool| {
        let mut b = vec![serde_json::json!({"type": "air", "t": 10})];
        if group {
            b.push(serde_json::json!({"type": "group", "id": "G", "blocks": inner}));
        } else {
            b.extend(inner.as_array().unwrap().iter().cloned());
        }
        b.push(serde_json::json!({"type": "air", "t": 18}));
        b.push(serde_json::json!({"type": "mirror", "back": true, "surface": { "semi": 12 } }));
        serde_json::Value::Array(b)
    };
    for turn in [0, 1] {
        v["beams"] = serde_json::json!([{"name": "g", "path": "TT", "turn": {"block": "W", "surface": turn}}]);
        v["blocks"][2]["ports"]["b"] = arm(false);
        let a = sys(
            &Project::from_json(&v.to_string()).unwrap(),
            Some("g"),
            None,
        );
        v["blocks"][2]["ports"]["b"] = arm(true);
        let g = sys(
            &Project::from_json(&v.to_string()).unwrap(),
            Some("g"),
            None,
        );
        assert_eq!(a.surfaces.len(), g.surfaces.len(), "turn {turn}");
        let ta = a
            .try_trace(FieldSel::Index(0), &PX, &PY, Some(0), None, false)
            .unwrap();
        let tg = g
            .try_trace(FieldSel::Index(0), &PX, &PY, Some(0), None, false)
            .unwrap();
        for (ra, rg) in ta.rays.iter().zip(&tg.rays) {
            assert_eq!(ra.status, rg.status, "turn {turn}");
            for i in 0..3 {
                assert!((ra.p[i] - rg.p[i]).abs() < 1e-12 && (ra.k[i] - rg.k[i]).abs() < 1e-12);
            }
            assert!((ra.opl - rg.opl).abs() < 1e-9, "turn {turn}");
        }
    }
}

/// 面の並びの Jones 面と z 軸まわりの回転の座標ブレークは往路を戻れる。復路は逆の順で、回転は逆、Jones の行列は
/// 転置（相反性）。旋光子（回転の行列）は往復で打ち消し、像面の電場は旋光子なしと同じ
#[test]
fn jones_and_z_rotations_return() {
    use lensbench_core::coating::{Coatings, C64};
    use lensbench_core::surface::SurfType;
    use lensbench_core::system::PolIn;
    let (c, s) = (0.3f64.cos(), 0.3f64.sin());
    let run = |plate: &str| {
        let txt = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
              {{"type": "surfaces", "surfaces": [{plate}]}}, {{"type": "air", "t": 20}},
              {{"type": "mirror", "back": true, "surface": {{ "semi": 10, "coating": "I.s=0,p=0" }} }}]}}"#
        );
        let p = Project::from_json(&txt).unwrap();
        expand(&p, &env(), &ExpandOpts::default()).unwrap().system
    };
    let plain = run(r#"{"t": 0}"#);
    let rot = run(&format!(
        r#"{{ "coordinate_break": {{ "decenter": [0, 0], "tilt": [0, 0, 25] }} }}, {{ "action": {{ "jones": {{ "matrix": [{c}, 0, {}, 0, {s}, 0, {c}, 0] }} }} }},
           {{ "coordinate_break": {{ "decenter": [0, 0], "tilt": [0, 0, -25] }} }}"#,
        -s
    ));
    // 復路の面: 回転 25°、転置した行列、回転 −25°
    let kinds: Vec<usize> = (0..rot.surfaces.len())
        .filter(|&j| matches!(rot.surfaces[j].typ(), SurfType::Jones | SurfType::CoordBrk))
        .collect();
    assert_eq!(kinds.len(), 6, "{kinds:?}");
    let back = &kinds[3..];
    assert_eq!(rot.surfaces[back[0]].cb()[4], 25.0);
    assert_eq!(
        rot.surfaces[back[1]].jones(),
        [c, 0.0, s, 0.0, -s, 0.0, c, 0.0]
    );
    assert_eq!(rot.surfaces[back[2]].cb()[4], -25.0);
    let e = |sys: &System| {
        let co = Coatings::for_system(sys).unwrap();
        let x = [C64::new(1.0, 0.0), C64::new(0.0, 0.0)];
        sys.try_trace_pol(
            FieldSel::Index(0),
            &[0.0, 0.5],
            &[0.0, 0.3],
            None,
            PolIn::new(&[x], &co).no_phase(),
        )
        .unwrap()
        .e
    };
    let (a, b) = (e(&plain), e(&rot));
    for i in 0..2 {
        for k in 0..3 {
            assert!(
                (a[i][0][k] - b[i][0][k]).norm() < 1e-12,
                "{:?} {:?}",
                a[i][0],
                b[i][0]
            );
        }
    }
}

/// 媒質で満たす間隔と、z 軸まわりの回転・Jones 面を含む玉は往路を戻れる。ミラーで折り返した系は、同じ媒質を
/// 逆の順に並べた展開した系と、像面の x・y・方向・光路長が同じ
#[test]
fn media_return() {
    let sys = |blocks: &str| {
        let txt = format!(
            r#"{{ {HEAD} "fields": {{"type": "angle", "points": [[0, 0], [0, 2]]}}, "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {blocks}]}}"#
        );
        let p = Project::from_json(&txt).unwrap();
        expand(&p, &env(), &ExpandOpts::default()).unwrap().system
    };
    let folded = sys(
        r#"{"type": "surfaces", "surfaces": [{"t": 0}]}, {"type": "air", "t": 2, "medium": "F2"},
           {"type": "lens", "id": "L", "source": {"surfaces": [{ "t": 0, "medium": "N-BK7", "semi": 8 },
             { "coordinate_break": { "decenter": [0, 0], "tilt": [0, 0, 25] } }, { "medium": "N-BK7", "t": 3, "action": { "jones": { "matrix": [1, 0, 0.2, 0, 0, 0, 1, 0] } } },
             { "coordinate_break": { "decenter": [0, 0], "tilt": [0, 0, -25] } }, {"semi": 8}]}},
           {"type": "air", "t": 20}, {"type": "mirror", "back": true, "surface": { "semi": 10 } }"#,
    );
    let open = sys(
        r#"{"type": "lens", "id": "A", "source": {"surfaces": [{ "t": 2, "medium": "F2", "semi": 8 },
             { "t": 3, "medium": "N-BK7", "semi": 8 }, {"semi": 8}]}}, {"type": "air", "t": 40},
           {"type": "lens", "id": "B", "source": {"surfaces": [{ "t": 3, "medium": "N-BK7", "semi": 8 },
             { "t": 2, "medium": "F2", "semi": 8 }, {"semi": 8}]}}, {"type": "air", "t": 10}"#,
    );
    let jones: Vec<[f64; 8]> = folded
        .surfaces
        .iter()
        .filter(|s| s.typ() == lensbench_core::surface::SurfType::Jones)
        .map(|s| s.jones())
        .collect();
    assert_eq!(
        jones,
        [
            [1.0, 0.0, 0.2, 0.0, 0.0, 0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0, 0.0, 0.2, 0.0, 1.0, 0.0]
        ]
    );
    for f in 0..2 {
        let ta = folded
            .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
            .unwrap();
        let tb = open
            .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
            .unwrap();
        for (a, b) in ta.rays.iter().zip(&tb.rays) {
            assert_eq!(a.status, b.status);
            for k in 0..2 {
                assert!((a.p[k] - b.p[k]).abs() < 1e-9, "{:?} {:?}", a.p, b.p);
                assert!((a.k[k] - b.k[k]).abs() < 1e-12, "{:?} {:?}", a.k, b.k);
            }
            assert!((a.opl - b.opl).abs() < 1e-9, "{} {}", a.opl, b.opl);
        }
    }
}

/// 像面の x・y と方向・光路長が同じ（面の数は違ってよい）
fn same_rays(a: &System, b: &System, tol: f64) {
    for f in 0..a.fields.len() {
        let ta = a
            .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
            .unwrap();
        let tb = b
            .try_trace(FieldSel::Index(f), &PX, &PY, None, None, false)
            .unwrap();
        for (ra, rb) in ta.rays.iter().zip(&tb.rays) {
            assert_eq!(ra.status, rb.status);
            for k in 0..2 {
                assert!((ra.p[k] - rb.p[k]).abs() < tol, "{:?} {:?}", ra.p, rb.p);
                assert!((ra.k[k] - rb.k[k]).abs() < tol, "{:?} {:?}", ra.k, rb.k);
            }
            assert!((ra.opl - rb.opl).abs() < tol, "{} {}", ra.opl, rb.opl);
        }
    }
}

/// 玉の面の行に書いた屈折率・分散のずれ（dn・disp・dnd・dvd）は、その面の後ろの媒質のもの。玉を戻る道・逆向きで
/// たどるときも媒質と一緒に動く: ミラーで折り返した系・逆向きに置いた玉は、同じ媒質を逆の順に手で並べた系と
/// 光線が同じで、面の途中で折り返した戻りの面も媒質ごとに往路と同じずれを持つ
#[test]
fn index_offsets_follow_the_medium_on_the_return() {
    const LENS: &str = r#"{ "radius": 40, "t": 4, "medium": "N-BK7", "dn": 0.01, "disp": 0.02, "semi": 8 },
        { "radius": -30, "t": 2, "medium": "F2", "dn": -0.004, "dnd": 0.001, "dvd": -0.3, "semi": 8 }, { "radius": -60, "semi": 8 }"#;
    // 同じ玉を逆の順に手で書いたもの（面の後ろの媒質は 1 つ前の面のもの）
    const BACK: &str = r#"{ "radius": 60, "t": 2, "medium": "F2", "dn": -0.004, "dnd": 0.001, "dvd": -0.3, "semi": 8 },
        { "radius": 30, "t": 4, "medium": "N-BK7", "dn": 0.01, "disp": 0.02, "semi": 8 }, { "radius": -40, "semi": 8 }"#;
    let sys = |blocks: &str, extra: &str, state: Option<&str>| {
        let txt = format!(
            r#"{{ {HEAD} "fields": {{"type": "angle", "points": [[0, 0], [0, 2]]}}, {extra} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {blocks}]}}"#
        );
        let p = Project::from_json(&txt).unwrap();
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
    };
    let lens = |id: &str, rows: &str, more: &str| {
        format!(r#"{{"type": "lens", "id": "{id}", {more} "source": {{"surfaces": [{rows}]}}}}"#)
    };
    let open = sys(
        &format!(
            r#"{}, {{"type": "air", "t": 40}}, {}, {{"type": "air", "t": 10}}"#,
            lens("A", LENS, ""),
            lens("B", BACK, "")
        ),
        "",
        None,
    );
    // ミラーで来た道を戻る
    let folded = sys(
        &format!(
            r#"{}, {{"type": "air", "t": 20}}, {{"type": "mirror", "back": true, "surface": {{ "semi": 10 }} }}"#,
            lens("A", LENS, "")
        ),
        "",
        None,
    );
    same_rays(&folded, &open, 1e-9);
    // 逆向きに置いた玉
    let reversed = sys(
        &format!(
            r#"{}, {{"type": "air", "t": 40}}, {}, {{"type": "air", "t": 10}}"#,
            lens("A", LENS, ""),
            lens("B", LENS, r#""reversed": true,"#)
        ),
        "",
        None,
    );
    identical(&reversed, &open);
    // 最後の面の部分反射で折り返す: 戻りの面の後ろの媒質ごとに、往路と同じずれ
    let turned = sys(
        &format!(r#"{}, {{"type": "air", "t": 20}}"#, lens("L", LENS, "")),
        r#""beams": [{"name": "g", "turn": {"block": "L", "surface": 2}}],"#,
        Some("g"),
    );
    let j = turned.surfaces.iter().position(|d| d.is_mirror()).unwrap();
    let offsets = |d: &lensbench_core::surface::Surface| (d.dn, d.disp, d.dnd, d.dvd);
    let ret = &turned.surfaces[j + 1..j + 3];
    assert_eq!(ret[0].mat.glass(), Some("N-BK7"));
    assert_eq!(offsets(&ret[0]), (0.01, 0.02, 0.0, 0.0));
    assert!(ret[1].mat.glass().is_none(), "{:?}", ret[1].mat);
    assert_eq!(offsets(&ret[1]), (0.0, 0.0, 0.0, 0.0));
    // 往路の F2 の中を戻る間隔は、折り返した面の前の媒質（F2 とそのずれ）のまま
    assert_eq!(offsets(&turned.surfaces[j - 1]), (-0.004, 0.0, 0.001, -0.3));
}

/// 面の前の偏心・傾き（後ろで戻す）を書いた面で折り返すと、反射の後で偏心・傾きを戻す（戻る道の面は往路と同じ
/// 座標に並ぶ）。面 0 で折り返す系は、玉ごと同じだけ偏心・傾けた系と光線が同じで、戻りに座標ブレークは足さない
#[test]
fn a_decentered_face_turns_back_onto_the_axis() {
    let sys = |row: &str, place: &str, turn: usize| {
        let txt = format!(
            r#"{{ {HEAD} "fields": {{"type": "angle", "points": [[0, 0], [0, 2]]}},
              "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
              {{"type": "lens", "id": "L", {place} "source": {{"surfaces": [
                 {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 {row} }}, {{"radius": -60, "semi": 8 {row}}}]}}}},
              {{"type": "air", "t": 20}}],
              "beams": [{{"name": "g", "turn": {{"block": "L", "surface": {turn}}}}}]}}"#
        );
        let p = Project::from_json(&txt).unwrap();
        expand(
            &p,
            &env(),
            &ExpandOpts {
                state: Some("g"),
                ..Default::default()
            },
        )
        .unwrap()
        .system
    };
    const ROW: &str =
        r#", "before": {"decenter": [0.3, -0.2], "tilt": [0.5, -0.3, 0]}, "after": "reverse""#;
    let face = sys(ROW, "", 0);
    let block = sys("", r#""decenter": [0.3, -0.2], "tilt": [0.5, -0.3, 0],"#, 0);
    same_rays(&face, &block, 1e-11);
    // 偏心・傾きの無い系とは違う（比べているものが効いている）
    let plain = sys("", "", 0);
    let chief = |s: &System| {
        s.try_trace(FieldSel::Index(0), &[0.0], &[0.0], None, None, false)
            .unwrap()
            .rays[0]
            .p
    };
    assert!((chief(&face)[0] - chief(&plain)[0]).abs() > 1e-3);
    for turn in 0..2 {
        let s = sys(ROW, "", turn);
        assert!(
            s.surfaces.iter().all(|d| !d.is_coord_break()),
            "turn {turn}"
        );
        let j = s.surfaces.iter().position(|d| d.is_mirror()).unwrap();
        assert_eq!(s.surfaces[j].after, lensbench_core::surface::After::Reverse);
        assert!(s.surfaces[j].before.is_some());
    }
}

/// 状態と光束を別々に選ぶ（`状態+光束`）: 状態を当ててから光束の経路・折り返し。光束の名前とブロックの id の重なりは誤り
#[test]
fn a_state_and_a_beam_together() {
    let txt = format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop", "id": "ST", "semi": 2}}, {{"type": "air", "t": 10}},
          {{"type": "lens", "id": "L", "source": {{"surfaces": [
             {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}},
          {{"type": "air", "t": 20}}],
          "states": [{{"name": "small", "set": {{"ST": {{"semi": 1}}}}}}],
          "beams": [{{"name": "g", "turn": {{"block": "L", "surface": 1}}}}]}}"#
    );
    let p = Project::from_json(&txt).unwrap();
    let both = sys(&p, Some("small+g"), None);
    let beam = sys(&p, Some("g"), None);
    assert_eq!(both.surfaces.len(), beam.surfaces.len());
    assert_eq!(both.surfaces[1].semi, 1.0);
    assert_eq!(beam.surfaces[1].semi, 2.0);
    let e = expand(
        &p,
        &env(),
        &ExpandOpts {
            state: Some("small+h"),
            ..Default::default()
        },
    )
    .map(|_| ())
    .unwrap_err()
    .to_string();
    assert!(e.contains("no beam h"), "{e}");
    let e = Project::from_json(&txt.replace(r#""name": "g""#, r#""name": "L""#))
        .and_then(|p| p.check_beams().map(|_| p))
        .map(|_| ())
        .unwrap_err()
        .to_string();
    assert!(e.contains("a block has the same id"), "{e}");
}

/// 偏心・傾きをつけた群を戻る道でたどる: 群の後ろの玉で turn して群を逆に通ると、往路の戻りの座標ブレークを
/// 逆にたどって同じ点へ戻る。玉 1 つと後ろの空気の群は、その玉に同じ偏心・傾きをつけて空気を群の外に置いた系と光線が
/// 同じ。偏心だけなら、群の中の玉ごとに同じ偏心をつけた系と同じ
#[test]
fn a_decentered_or_tilted_group_is_traced_back() {
    const W: &str = r#"{"type": "lens", "id": "W", %P "source": {"surfaces": [
        { "radius": 60, "t": 2, "medium": "N-BK7", "semi": 8 }, {"radius": -90, "semi": 8}]}}"#;
    const X: &str = r#"{"type": "lens", "id": "X", %P "source": {"surfaces": [
        { "radius": -40, "t": 2, "medium": "F2", "semi": 8 }, {"radius": 70, "semi": 8}]}}"#;
    let sys = |mid: &str| {
        let txt = format!(
            r#"{{ {HEAD} "fields": {{"type": "angle", "points": [[0, 0], [0, 1]]}},
              "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {mid},
              {{"type": "air", "t": 6}},
              {{"type": "lens", "id": "L", "source": {{"surfaces": [
                 {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}},
              {{"type": "air", "t": 20}}],
              "beams": [{{"name": "g", "turn": {{"block": "L", "surface": 1}}}}]}}"#
        );
        let p = Project::from_json(&txt).unwrap();
        expand(
            &p,
            &env(),
            &ExpandOpts {
                state: Some("g"),
                ..Default::default()
            },
        )
        .unwrap()
        .system
    };
    const PLACE: &str = r#""decenter": [0.3, -0.2], "tilt": [0.5, -0.3, 0.2],"#;
    let w = |p: &str| W.replace("%P", p);
    let x = |p: &str| X.replace("%P", p);
    // 玉 1 つと後ろの空気の群（中身の終わりの間隔は往路で戻りの後へ回す）
    let group = sys(&format!(
        r#"{{"type": "group", "id": "G", {PLACE} "blocks": [{}, {{"type": "air", "t": 5}}]}}"#,
        w("")
    ));
    let lens = sys(&format!(r#"{}, {{"type": "air", "t": 5}}"#, w(PLACE)));
    same_rays(&group, &lens, 1e-11);
    let plain = sys(&format!(r#"{}, {{"type": "air", "t": 5}}"#, w("")));
    let chief = |s: &System| {
        s.try_trace(FieldSel::Index(1), &[0.0], &[0.0], None, None, false)
            .unwrap()
            .rays[0]
            .p
    };
    assert!((chief(&group)[0] - chief(&plain)[0]).abs() > 1e-3);
    // 偏心だけの群は、中の玉ごとに同じ偏心
    const D: &str = r#""decenter": [0.3, -0.2],"#;
    let group = sys(&format!(
        r#"{{"type": "group", "id": "G", {D} "blocks": [{}, {{"type": "air", "t": 3}}, {}]}}"#,
        w(""),
        x("")
    ));
    let each = sys(&format!(r#"{}, {{"type": "air", "t": 3}}, {}"#, w(D), x(D)));
    same_rays(&group, &each, 1e-11);
}

/// 面 1 枚の玉（空気の中の面）: turn で折り返せ、媒質 1.0 の 2 面目を足した玉と光線が同じ。往路で通り抜けても同じ
#[test]
fn a_one_surface_lens_turns_back() {
    let sys = |rows: &str, beams: &str| {
        let txt = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
              {{"type": "lens", "id": "L", "source": {{"surfaces": [
                 {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}},
              {{"type": "air", "t": 20}},
              {{"type": "lens", "id": "M", "source": {{"surfaces": [{rows}]}}}},
              {{"type": "air", "t": 5}}] {beams} }}"#
        );
        let p = Project::from_json(&txt).unwrap();
        let state = (!beams.is_empty()).then_some("g");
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
    };
    const ONE: &str = r#"{ "radius": -30, "semi": 8 }"#;
    const TWO: &str =
        r#"{ "radius": -30, "t": 0, "medium": 1.0, "semi": 8 }, { "radius": 0, "semi": 8 }"#;
    const TURN: &str = r#", "beams": [{"name": "g", "turn": {"block": "M", "surface": 0}}]"#;
    let one = sys(ONE, TURN);
    same_rays(&one, &sys(TWO, TURN), 1e-12);
    assert!(one.surfaces.iter().any(|s| s.is_mirror()));
    same_rays(&sys(ONE, ""), &sys(TWO, ""), 1e-12);
}

/// 偏心・傾きをつけた群を往復すると、戻る道の面は往路の対になる面と同じ大域の位置に並び、群の後ろの軸は元の軸に
/// 戻る。群の中身の先頭の空気・後ろの空気・入れ子の群（中身の最後が動かした群）・傾けた玉を中に持つ群と、面の上書きで
/// 中の厚さを変えた群で
#[test]
fn a_placed_group_returns_through_the_same_vertices() {
    const W: &str = r#"{"type": "lens", "id": "W", %E "source": {"surfaces": [
        { "radius": 60, "t": %T, "medium": "N-BK7", "semi": 8 }, {"radius": -90, "semi": 8}]}}"#;
    const X: &str = r#"{"type": "lens", "id": "X", "source": {"surfaces": [
        { "radius": -40, "t": 2, "medium": "F2", "semi": 8 }, {"radius": 70, "semi": 8}]}}"#;
    let w = |t: &str, e: &str| W.replace("%T", t).replace("%E", e);
    let air = |t: f64| format!(r#"{{"type": "air", "t": {t}}}"#);
    let sys = |mid: &str, beam: bool| {
        let beams = if beam {
            r#", "beams": [{"name": "g", "turn": {"block": "L", "surface": 1}}]"#
        } else {
            ""
        };
        let txt = format!(
            r#"{{ {HEAD} "fields": {{"type": "angle", "points": [[0, 0], [0, 1]]}},
              "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {mid},
              {{"type": "air", "t": 6}},
              {{"type": "lens", "id": "L", "source": {{"surfaces": [
                 {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}},
              {{"type": "air", "t": 20}}] {beams} }}"#
        );
        let p = Project::from_json(&txt).unwrap();
        expand(
            &p,
            &env(),
            &ExpandOpts {
                state: beam.then_some("g"),
                ..Default::default()
            },
        )
        .unwrap()
        .system
    };
    const PLACE: &str = r#""decenter": [0.3, -0.2], "tilt": [2.5, -1.3, 7],"#;
    let group = |place: &str, blocks: &[String]| {
        format!(
            r#"{{"type": "group", {place} "blocks": [{}]}}"#,
            blocks.join(", ")
        )
    };
    let inner = group(
        r#""decenter": [-0.1, 0.4], "tilt": [-1.5, 3, -2],"#,
        &[air(2.0), X.into(), air(1.5)],
    );
    let cases: Vec<(&str, Vec<String>)> = vec![
        (
            "leading air",
            vec![air(2.0), w("2", ""), air(3.0), X.into()],
        ),
        ("trailing air", vec![w("2", ""), air(5.0)]),
        ("both", vec![air(2.0), X.into(), air(1.5)]),
        ("nested bare", vec![inner.clone()]),
        (
            "nested",
            vec![air(1.0), w("2", ""), air(2.0), inner.clone(), air(2.0)],
        ),
        ("nested last", vec![w("2", ""), air(2.0), inner.clone()]),
        (
            "tilted lens inside",
            vec![
                air(1.0),
                w("2", r#""decenter": [0.2, 0.1], "tilt": [-2, 1, 4],"#),
                air(3.0),
                X.into(),
            ],
        ),
        (
            "edited",
            vec![
                air(2.0),
                w(
                    "2",
                    r#""surface_edits": [{"surface": 0, "set": {"t": 3.5}}],"#,
                ),
                air(3.0),
                X.into(),
            ],
        ),
    ];
    let vertices = |s: &System| -> Vec<Frame> {
        let fr = s.frames();
        s.surfaces
            .iter()
            .enumerate()
            .filter(|(_, d)| !d.is_coord_break())
            .filter_map(|(i, _)| fr.surf[i])
            .collect()
    };
    let near = |a: &Frame, b: &Frame| {
        (0..3).all(|k| (a.o[k] - b.o[k]).abs() < 1e-11)
            && (0..3).all(|r| (0..3).all(|c| (a.r[r][c] - b.r[r][c]).abs() < 1e-12))
    };
    for (name, blocks) in &cases {
        // 往路: 群の後ろの玉 L は、動かしていない群の後ろと同じ位置・向き
        let moved = vertices(&sys(&group(PLACE, blocks), false));
        let plain = vertices(&sys(&group("", blocks), false));
        let n = moved.len();
        for k in [n - 3, n - 2, n - 1] {
            assert!(
                near(&moved[k], &plain[k]),
                "{name}: {:?} {:?}",
                moved[k],
                plain[k]
            );
        }
        // 往復: 折り返す面（L の面 1）を挟む対の面が同じ大域の位置・向き。絞りまで
        let s = sys(&group(PLACE, blocks), true);
        let v = vertices(&s);
        let m = s
            .surfaces
            .iter()
            .filter(|d| !d.is_coord_break())
            .position(|d| d.is_mirror())
            .unwrap();
        // 物体面は無限遠でない（0 番が物体、1 番が絞り）
        for k in 1..m {
            assert!(m + (m - k) < v.len(), "{name}");
            assert!(
                near(&v[k], &v[m + (m - k)]),
                "{name}: {k} {:?} {:?}",
                v[k],
                v[m + (m - k)]
            );
        }
    }
    // 面の上書きは、中身にその厚さを書いた群と同じ
    let edited = sys(&group(PLACE, &cases[7].1), true);
    let written = sys(
        &group(PLACE, &[air(2.0), w("3.5", ""), air(3.0), X.into()]),
        true,
    );
    same_rays(&edited, &written, 1e-11);
}

/// turn で折り返す面の反射の反対側の屈折率に、元の面の後ろの媒質の dn・disp が入る（部分反射の Fresnel が媒質の
/// 屈折率どおり）
#[test]
fn turn_reflect_index_includes_dn_and_disp() {
    let lens = |extra: &str| {
        let txt = format!(
            r#"{{ "wavelengths": [{{"um": 0.5875618}}, {{"um": 0.48613}}], "glass_catalogs": ["SCHOTT"],
              "aperture": {{"type": "epd", "value": 4}}, "object_distance": 100, "blocks": [{{"type": "stop", "semi": 2}},
              {{"type": "air", "t": 10}}, {{"type": "lens", "id": "L", "source": {{"surfaces": [
                 {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 {extra} }}, {{"radius": -60, "semi": 8}}]}}}},
              {{"type": "air", "t": 20}}], "beams": [{{"name": "g", "turn": {{"block": "L", "surface": 0}}}}]}}"#
        );
        let p = Project::from_json(&txt).unwrap();
        let s = expand(
            &p,
            &env(),
            &ExpandOpts {
                state: Some("g"),
                ..Default::default()
            },
        )
        .unwrap()
        .system;
        let j = s.surfaces.iter().position(|d| d.is_mirror()).unwrap();
        s.surfaces[j].reflect.as_ref().unwrap().n.clone()
    };
    let base = lens("");
    let moved = lens(r#", "dn": 0.01, "disp": 0.02"#);
    // n = n0(λ) + dn + disp·(n0(λ) − n0(主波長))。主波長は 1 つ目
    for (w, (&b, &m)) in base.iter().zip(&moved).enumerate() {
        let want = b + 0.01 + 0.02 * (b - base[0]);
        assert!((m - want).abs() < 1e-12, "wave {w}: {m} vs {want}");
    }
}

/// 折り返しの後に絞りがある光束: 絞りより前の玉の中の 2 回反射は、ゴーストの展開と同じ所へ届く
#[test]
fn turns_before_the_stop_match_the_ghost() {
    use lensbench_analysis::ghost::ghost_system;
    let lens = |id: &str| {
        format!(
            r#"{{"type": "lens", "id": "{id}", "source": {{"surfaces": [
              {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}}"#
        )
    };
    let txt = format!(
        r#"{{ {HEAD} "blocks": [{}, {{"type": "air", "t": 3}}, {{"type": "stop", "semi": 2}},
          {{"type": "air", "t": 10}}, {}, {{"type": "air", "t": 20}}],
          "beams": [{{"name": "g", "turn": [{{"block": "L", "surface": 1}}, {{"block": "L", "surface": 0}}]}}]}}"#,
        lens("L"),
        lens("M")
    );
    let p = Project::from_json(&txt).unwrap();
    let (a, plain) = (sys(&p, Some("g"), None), sys(&p, None, None));
    // 面 1・2 が玉 L。面 2 で戻り、面 1 で再び進む
    let g = ghost_system(&plain, 2, 1).unwrap();
    let j = a.stop();
    assert_eq!(a.surfaces[j].comment, "STOP");
    assert_eq!(a.surfaces.iter().filter(|s| s.stop).count(), 1);
    let trace = |s: &System| {
        s.try_trace(FieldSel::Index(0), &PX, &PY, Some(0), None, false)
            .unwrap()
    };
    let (u, v) = (trace(&a), trace(&g.sys));
    assert_eq!(u.rays.len(), PX.len());
    for (x, y) in u.rays.iter().zip(&v.rays) {
        assert_eq!(x.status, y.status);
        for i in 0..3 {
            let (dp, dk) = ((x.p[i] - y.p[i]).abs(), (x.k[i] - y.k[i]).abs());
            assert!(dp < 1e-10 && dk < 1e-12, "{:?} {:?}", x.p, y.p);
        }
        assert!((x.opl - y.opl).abs() < 1e-9, "{} {}", x.opl, y.opl);
    }
    // 面 2（後ろは空気）・面 1（折り返しの前の側は空気）の反射の反対側の媒質
    for d in a.surfaces.iter().filter(|d| d.is_mirror()) {
        assert_eq!(d.reflect.as_ref().unwrap().n, vec![1.0]);
    }
}
