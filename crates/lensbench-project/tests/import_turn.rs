//! 光束の `turn` で取り込み（`import`）の面で折り返す: .zmx・系ファイル・プロジェクト（中のブロックの id でも）で、
//! 同じ玉を玉のブロックで書いた折り返しと同じ系になる。取り込みを戻る道でたどる（鏡の `back`）のも玉と同じ

use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_project::{expand, Env, ExpandOpts, Project};
use std::path::{Path, PathBuf};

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

const HEAD: &str = r#""wavelengths": [{"um": 0.5875618}, {"um": 0.4861327}], "glass_catalogs": ["SCHOTT"],
  "fields": {"type": "object_height", "points": [[0, 0], [0, 2]]}, "aperture": {"type": "epd", "value": 4}, "object_distance": 100,"#;

/// 被検レンズ: 玉 A（R 40・R −60、N-BK7）、空気 2、玉 B（R 30・R 100、F2）。B の後ろに空気 5
const LENSES: &str = r#"{"type": "lens", "id": "A", "source": {"surfaces": [
      {"radius": 40, "t": 4, "medium": "N-BK7", "semi": 8}, {"radius": -60, "semi": 8}]}},
    {"type": "air", "t": 2},
    {"type": "lens", "id": "B", "source": {"surfaces": [
      {"radius": 30, "t": 3, "medium": "F2", "semi": 7}, {"radius": 100, "semi": 7}]}},
    {"type": "air", "t": 5}"#;

/// 一時のフォルダに被検レンズのプロジェクト・系ファイル・.zmx を書く
fn files(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lb-import-turn-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 被検レンズだけの系の絞りは A の面 0（取り込むと絞りは使わない）
    let lens = LENSES.replacen(r#""id": "A","#, r#""id": "A", "stop": 0,"#, 1);
    let lens = format!(r#"{{ {HEAD} "blocks": [{lens}] }}"#);
    std::fs::write(dir.join("lens.json"), &lens).unwrap();
    let s = expand(
        &Project::from_json(&lens).unwrap(),
        &env(),
        &ExpandOpts::default(),
    )
    .unwrap()
    .system;
    lensbench_project::sysfile::save(&dir.join("lens_sys.json"), &s).unwrap();
    // 被検レンズのプロジェクトを取り込んだプロジェクト（入れ子の取り込み U）
    std::fs::write(
        dir.join("outer.json"),
        format!(
            r#"{{ {HEAD} "blocks": [{{"type": "import", "id": "U", "stop": 0, "source": {{"file": {{"path": {}}}}}}}] }}"#,
            path(&dir.join("lens.json"))
        ),
    )
    .unwrap();
    // ユーザーカタログの品
    std::fs::write(
        dir.join("cat.json"),
        format!(
            r#"{{"items": {{"DBL": {{"glass_catalogs": ["SCHOTT"], "blocks": [{LENSES}]}},
              "SGL": {{"glass_catalogs": ["SCHOTT"], "blocks": [{}]}}}}}}"#,
            LENSES.split_once(r#"{"type": "air", "t": 2},"#).unwrap().1
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("lens.zmx"),
        lensbench_formats::zmx_write::write(&s).unwrap(),
    )
    .unwrap();
    dir
}

fn path(p: &Path) -> String {
    serde_json::to_string(&p.display().to_string()).unwrap()
}

/// 絞り・空気 10 の後に被検レンズ（f が無ければ玉のブロック、あればファイル f の取り込み T）、その後に after を置き、
/// 光束 g の turn で折り返した系（turn が `null` なら光束なし）
fn turned(f: Option<&Path>, turn: &str, after: &str) -> Result<System, String> {
    let body = match f {
        None => LENSES.to_string(),
        Some(f) => format!(
            r#"{{"type": "import", "id": "T", "source": {{"file": {{"path": {}}}}}}}"#,
            path(f)
        ),
    };
    let beams = if turn == "null" {
        String::new()
    } else {
        format!(r#", "beams": [{{"name": "g", "turn": {turn}}}]"#)
    };
    let txt = format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {body} {after}] {beams} }}"#
    );
    let p = Project::from_json(&txt).map_err(|e| e.to_string())?;
    expand(
        &p,
        &env(),
        &ExpandOpts {
            state: (turn != "null").then_some("g"),
            ..Default::default()
        },
    )
    .map(|x| x.system)
    .map_err(|e| e.to_string())
}

/// [`turned`] の被検レンズの玉 B（SGL）か両方（DBL）を、ユーザーカタログ cat の品 item の取り込み T にした系
fn turned_item(cat: &Path, item: &str, turn: &str) -> Result<System, String> {
    let front = if item == "SGL" {
        LENSES
            .split_once(r#"{"type": "lens", "id": "B""#)
            .unwrap()
            .0
    } else {
        ""
    };
    let txt = format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {front}
          {{"type": "import", "id": "T", "source": {{"user": {{"path": {}, "item": "{item}"}}}}}}],
          "beams": [{{"name": "g", "turn": {turn}}}]}}"#,
        path(cat)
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

const PX: [f64; 5] = [0.0, 0.7, -0.5, 0.3, 0.0];
const PY: [f64; 5] = [0.0, 0.2, 0.6, -0.9, -1.0];

/// 全視野・全波長の光線（像面の位置・方向・光路長・けられ）と面の値が tol で同じ
fn same(a: &System, b: &System, tol: f64, what: &str) {
    assert_eq!(a.surfaces.len(), b.surfaces.len(), "{what}");
    for (j, (x, y)) in a.surfaces.iter().zip(&b.surfaces).enumerate() {
        assert!(
            (x.c - y.c).abs() <= tol && (x.t - y.t).abs() <= tol,
            "{what}: surface {j}: c {} {}, t {} {}",
            x.c,
            y.c,
            x.t,
            y.t
        );
        assert_eq!(x.is_mirror(), y.is_mirror(), "{what}: surface {j}");
    }
    // 往復の同じ面のピックアップも同じ（往路の面を変えると戻りの面も同じに動く）
    let only = |x: &System, y: &System| {
        x.pickups
            .iter()
            .filter(|p| !y.pickups.contains(p))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        a.pickups.len(),
        b.pickups.len(),
        "{what}: {:?} / {:?}",
        only(a, b),
        only(b, a)
    );
    assert!(
        only(a, b).is_empty(),
        "{what}: {:?} / {:?}",
        only(a, b),
        only(b, a)
    );
    for f in 0..a.fields.len() {
        for w in 0..a.wavelengths.len() {
            let ta = a
                .try_trace(FieldSel::Index(f), &PX, &PY, Some(w), None, false)
                .unwrap();
            let tb = b
                .try_trace(FieldSel::Index(f), &PX, &PY, Some(w), None, false)
                .unwrap();
            for (ra, rb) in ta.rays.iter().zip(&tb.rays) {
                assert_eq!((ra.status, ra.vig), (rb.status, rb.vig), "{what}");
                for i in 0..3 {
                    assert!(
                        (ra.p[i] - rb.p[i]).abs() <= tol && (ra.k[i] - rb.k[i]).abs() <= tol,
                        "{what}: field {f} wavelength {w}: {:?} {:?}",
                        ra.p,
                        rb.p
                    );
                }
                assert!((ra.opl - rb.opl).abs() <= tol, "{what}: opl");
            }
        }
    }
}

/// 取り込みの面の番号（A の 2 面・B の 2 面の並び）で折り返すと、玉のブロックの面で折り返した系と同じ。取り込んだ
/// プロジェクトでは中のブロックへの道（`T/B`）でも指せる
#[test]
fn a_turn_in_an_import_equals_the_lens_blocks() {
    let dir = files("same");
    let cases = [
        // (玉のブロックの turn, 取り込みの turn, 道での turn)
        (
            r#"{"block": "B", "surface": 0}"#,
            r#"{"block": "T", "surface": 2}"#,
            r#"{"block": "T/B", "surface": 0}"#,
        ),
        (
            r#"{"block": "B", "surface": 1}"#,
            r#"{"block": "T", "surface": 3}"#,
            r#"{"block": "T/B", "surface": 1}"#,
        ),
        (
            r#"{"block": "A", "surface": 1}"#,
            r#"{"block": "T", "surface": 1}"#,
            r#"{"block": "T/A", "surface": 1}"#,
        ),
        // 往路で B の面 1、戻る道で A の面 1 で再び往路へ（2 回反射のゴースト。取り込みの中で 2 回折り返す）
        (
            r#"[{"block": "B", "surface": 1}, {"block": "A", "surface": 1}]"#,
            r#"[{"block": "T", "surface": 3}, {"block": "T", "surface": 1}]"#,
            r#"[{"block": "T/B", "surface": 1}, {"block": "T/A", "surface": 1}]"#,
        ),
    ];
    for (lens, imp, inner) in cases {
        let want = turned(None, lens, "").unwrap();
        for f in ["lens.json", "lens_sys.json", "lens.zmx"] {
            let got = turned(Some(&dir.join(f)), imp, "").unwrap();
            same(&got, &want, 1e-11, &format!("{f} {imp}"));
        }
        let got = turned(Some(&dir.join("lens.json")), inner, "").unwrap();
        same(&got, &want, 1e-11, &format!("path {inner}"));
        // 入れ子の取り込みの中は道を重ねる（T/U/B）
        let nested = inner.replace("\"T/", "\"T/U/");
        let got = turned(Some(&dir.join("outer.json")), &nested, "").unwrap();
        same(&got, &want, 1e-11, &format!("nested {nested}"));
    }
    // カタログの品（玉 B と空気 5）の取り込み T: 玉の面の番号でも、品の中の玉への道でも
    for (lens, imp) in [
        (
            r#"{"block": "B", "surface": 0}"#,
            r#"{"block": "T", "surface": 0}"#,
        ),
        (
            r#"{"block": "B", "surface": 1}"#,
            r#"{"block": "T/B", "surface": 1}"#,
        ),
        (
            r#"[{"block": "B", "surface": 1}, {"block": "B", "surface": 0}]"#,
            r#"[{"block": "T", "surface": 1}, {"block": "T/B", "surface": 0}]"#,
        ),
    ] {
        let want = turned(None, lens, "").unwrap();
        let got = turned_item(&dir.join("cat.json"), "SGL", imp).unwrap();
        same(&got, &want, 1e-11, &format!("item {imp}"));
    }
    // 玉が 2 つの品では折り返せない
    let e = turned_item(
        &dir.join("cat.json"),
        "DBL",
        r#"{"block": "T/B", "surface": 0}"#,
    )
    .unwrap_err();
    assert!(e.contains("blocks other than one lens and air"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 鏡の `back` で取り込みを戻る道でたどる（取り込みの後ろの鏡）と、玉のブロックを戻る系と同じ。戻る道の取り込みの
/// 面でも折り返せる
#[test]
fn an_import_on_the_way_back() {
    let dir = files("back");
    let mirror = r#", {"type": "air", "t": 7}, {"type": "mirror", "back": true, "surface": {"radius": -50, "semi": 10}}"#;
    let want = turned(None, "null", mirror).unwrap();
    for f in ["lens.json", "lens_sys.json", "lens.zmx"] {
        let got = turned(Some(&dir.join(f)), "null", mirror).unwrap();
        same(&got, &want, 1e-11, f);
    }
    // 後ろの玉 C の面 0 で折り返し、戻る道で取り込みの B の面 0 で再び往路へ
    let c = r#", {"type": "air", "t": 7}, {"type": "lens", "id": "C", "source": {"surfaces": [
      {"radius": 50, "t": 3, "medium": "N-BK7", "semi": 9}, {"radius": -50, "semi": 9}]}}, {"type": "air", "t": 20}"#;
    let want = turned(
        None,
        r#"[{"block": "C", "surface": 0}, {"block": "B", "surface": 0}]"#,
        c,
    )
    .unwrap();
    for f in ["lens.json", "lens_sys.json", "lens.zmx"] {
        let got = turned(
            Some(&dir.join(f)),
            r#"[{"block": "C", "surface": 0}, {"block": "T", "surface": 2}]"#,
            c,
        )
        .unwrap();
        same(&got, &want, 1e-11, f);
    }
    let got = turned(
        Some(&dir.join("lens.json")),
        r#"[{"block": "C", "surface": 0}, {"block": "T/B", "surface": 0}]"#,
        c,
    )
    .unwrap();
    same(&got, &want, 1e-11, "path on the way back");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 取り込みの turn の誤り: 面の番号の外、.zmx・系ファイルの中への道、無いブロック、玉の中への道、空の道
#[test]
fn import_turn_errors() {
    let dir = files("err");
    let cases = [
        (
            "lens.zmx",
            r#"{"block": "T", "surface": 4}"#,
            "turn: surface 4 (4 surfaces in the block)",
        ),
        (
            "lens.zmx",
            r#"{"block": "T/B", "surface": 0}"#,
            "is a .zmx or a system file, so T/B can't be written",
        ),
        (
            "lens_sys.json",
            r#"{"block": "T/B", "surface": 0}"#,
            "is a .zmx or a system file",
        ),
        (
            "lens.json",
            r#"{"block": "T/X", "surface": 0}"#,
            "turn: import T has no block X in the imported surfaces",
        ),
        (
            "lens.json",
            r#"{"block": "T/B", "surface": 2}"#,
            "turn: block T/B surface 2 (2 surfaces)",
        ),
    ];
    for (f, turn, want) in cases {
        let e = turned(Some(&dir.join(f)), turn, "").unwrap_err();
        assert!(e.contains(want), "{f} {turn}: {e}");
    }
    let e = turned(None, r#"{"block": "A/B", "surface": 0}"#, "").unwrap_err();
    assert!(
        e.contains("block A is a lens, so A/B can't be written"),
        "{e}"
    );
    let e = turned(None, r#"{"block": "A/", "surface": 0}"#, "").unwrap_err();
    assert!(
        e.contains("write a path into an import as import/block"),
        "{e}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 面の名前（`find_surface`）: 玉のブロックで書いた系の `A:0:back` などと、取り込みの中の道 `T/A:0:back` が同じ面。
/// 取り込み自身の面の番号 `T:i` も引ける
#[test]
fn surface_names_reach_the_faces_inside_an_import() {
    let dir = files("names");
    let turn = r#"{"block": "B", "surface": 1}"#;
    let lens = turned(None, turn, "").unwrap();
    let names = |s: &System| {
        s.surface_names
            .iter()
            .map(|n| format!("{}={}", n.name, n.surface))
            .collect::<Vec<_>>()
            .join(" ")
    };
    eprintln!("lens: {}", names(&lens));
    let f = |s: &System, t: &str| s.find_surface(t).unwrap();
    // 往路の A の面 0 は空気 10 の後（物体面・絞りの面の次）、折り返しの鏡は B の面 1、戻りの A の面 0 は鏡の 3 つ後
    assert_eq!(f(&lens, "A:0"), 2);
    assert!(lens.surfaces[f(&lens, "B:1")].is_mirror());
    assert_eq!(f(&lens, "A:0:back"), f(&lens, "B:1") + 3);
    assert_eq!(f(&lens, "B:0:back"), f(&lens, "B:1") + 1);
    for file in ["lens.json", "lens_sys.json", "lens.zmx"] {
        let t = r#"{"block": "T", "surface": 3}"#;
        let s = turned(Some(&dir.join(file)), t, "").unwrap();
        eprintln!("{file}: {}", names(&s));
        for i in 0..4 {
            assert_eq!(f(&s, &format!("T:{i}")), 2 + i, "{file}");
        }
        assert_eq!(f(&s, "T:0:back"), f(&lens, "A:0:back"), "{file}");
        if file == "lens.json" {
            for n in &lens.surface_names {
                assert_eq!(
                    f(&s, &format!("T/{}", n.name)),
                    n.surface,
                    "{file} {}",
                    n.name
                );
            }
        }
    }
    // 名前の無い面・誤った名前は誤り、番号とコメントは今までどおり
    assert!(lens.find_surface("C:0").is_err());
    assert!(lens.find_surface("A:9").is_err());
    assert_eq!(f(&lens, "3"), 3);
}

/// 状態のピックアップの面の欄は、取り込みの中のブロックへの道 `T/B` でも書ける: 玉のブロックで書いた系と同じ値になる
#[test]
fn a_state_pick_reaches_a_block_inside_an_import() {
    let dir = files("picks");
    let sys = |body: &str, block: &str| {
        let txt = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {body}],
              "states": [{{"name": "s", "picks": [{{"to": {{"block": "{block}", "surface": 0, "field": "radius"}},
                "scale": 1.1}}]}}] }}"#
        );
        let p = Project::from_json(&txt).unwrap();
        let o = ExpandOpts {
            state: Some("s"),
            ..Default::default()
        };
        expand(&p, &env(), &o).unwrap().system
    };
    let lens = sys(LENSES, "B");
    let imp = sys(
        &format!(
            r#"{{"type": "import", "id": "T", "source": {{"file": {{"path": {}}}}}}}"#,
            path(&dir.join("lens.json"))
        ),
        "T/B",
    );
    let j = lens.find_surface("B:0").unwrap();
    assert!(
        (lens.surfaces[j].c - 1.0 / 33.0).abs() < 1e-15,
        "{}",
        lens.surfaces[j].c
    );
    same(&lens, &imp, 1e-11, "pick T/B");
}

#[test]
fn a_state_set_reaches_a_block_inside_an_import() {
    let dir = files("set");
    // 状態 s で B の面 0 の半径を 33、A の偏心 y を 0.1 に（set は B・A か、取り込みの中への道）
    let sys = |body: &str, b: &str, a: &str| {
        // b が空なら A の偏心だけ
        let edit = if b.is_empty() {
            String::new()
        } else {
            format!(r#""{b}": {{"surface_edits": [{{"surface": 0, "set": {{"radius": 33}}}}]}},"#)
        };
        let txt = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {body}],
              "states": [{{"name": "s", "set": {{ {edit} "{a}": {{"decenter": [0, 0.1]}}}}}}] }}"#
        );
        let p = Project::from_json(&txt).map_err(|e| e.to_string())?;
        let o = ExpandOpts {
            state: Some("s"),
            ..Default::default()
        };
        expand(&p, &env(), &o)
            .map(|x| x.system)
            .map_err(|e| e.to_string())
    };
    let import = |kind: &str, f: &str| {
        format!(
            r#"{{"type": "import", "id": "T", "source": {{{kind}: {{"path": {}{}}}}}}}"#,
            path(&dir.join(f)),
            if kind == r#""user""# {
                r#", "item": "DBL""#
            } else {
                ""
            }
        )
    };
    let lens = sys(LENSES, "B", "A").unwrap();
    let j = lens.find_surface("B:0").unwrap();
    assert!((lens.surfaces[j].c - 1.0 / 33.0).abs() < 1e-15);
    let file = sys(&import(r#""file""#, "lens.json"), "T/B", "T/A").unwrap();
    same(&lens, &file, 1e-11, "set T/B");
    let nested = sys(&import(r#""file""#, "outer.json"), "T/U/B", "T/U/A").unwrap();
    same(&lens, &nested, 1e-11, "set T/U/B");
    // カタログの品の中のブロックは置き方などを変えられるが、面の上書きは変えられない
    let lens_a = sys(LENSES, "", "A").unwrap();
    let item = sys(&import(r#""user""#, "cat.json"), "", "T/A").unwrap();
    same(&lens_a, &item, 1e-11, "set T/A in an item");
    // 偏心は座標ブレークになる（same は曲率と厚さだけを比べる）
    let cbs = |s: &System| s.surfaces.iter().filter(|q| q.is_coord_break()).count();
    assert!(cbs(&lens_a) > 0);
    assert_eq!(cbs(&lens_a), cbs(&item));
    let e = sys(&import(r#""user""#, "cat.json"), "T/B", "T/A").unwrap_err();
    assert!(
        e.contains("surface_edits of block B in a catalog item"),
        "{e}"
    );
    // 無いブロック・取り込みでないブロック・.zmx の取り込みは誤り
    let e = sys(&import(r#""file""#, "lens.json"), "T/X", "T/A").unwrap_err();
    assert!(e.contains("no block X"), "{e}");
    let e = sys(LENSES, "A/B", "B").unwrap_err();
    assert!(e.contains("isn't an import"), "{e}");
    let e = sys(&import(r#""file""#, "lens.zmx"), "T/B", "T/A").unwrap_err();
    assert!(e.contains("set are for a project file"), "{e}");
}

#[test]
fn the_import_set_wins_over_the_state_of_the_imported_project() {
    let dir = files("set-state");
    // 取り込むプロジェクトの状態 near は B の面 0 を 50 に。取り込みの set（基本）は 33 にする
    let txt = std::fs::read_to_string(dir.join("lens.json")).unwrap();
    let txt = txt.trim_end().trim_end_matches('}').to_string()
        + r#", "states": [{"name": "near", "set": {"B": {"surface_edits": [{"surface": 0, "set": {"radius": 50}}]}}}] }"#;
    std::fs::write(dir.join("lens_st.json"), txt).unwrap();
    let proj = format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
          {{"type": "import", "id": "T", "source": {{"file": {{"path": {}, "state": "near"}}}},
            "set": {{"B": {{"surface_edits": [{{"surface": 0, "set": {{"radius": 33}}}}]}}}}}}] }}"#,
        path(&dir.join("lens_st.json"))
    );
    let s = expand(
        &Project::from_json(&proj).unwrap(),
        &env(),
        &ExpandOpts::default(),
    )
    .unwrap()
    .system;
    let j = s.find_surface("T/B:0").unwrap();
    assert!(
        (s.surfaces[j].c - 1.0 / 33.0).abs() < 1e-15,
        "{}",
        s.surfaces[j].c
    );
}

/// 状態のピックアップで変えた取り込みの中の玉の面の値は、同じ値を状態の `set` に道で書いた系と同じ（傾けた玉の厚さは
/// 後ろの玉の位置も直り、往復する取り込みの半直径は復路の面にも当たる）
#[test]
fn a_state_pick_inside_an_import_matches_the_same_edit() {
    let dir = files("picks-inside");
    let write = |name: &str, tilt: &str| {
        let lens = |id: &str| {
            format!(
                r#"{{"type": "lens", "id": "{id}", {tilt} "source": {{"surfaces": [
                {{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 10}}, {{"radius": -30, "semi": 9}}]}}}}"#
            )
        };
        let txt = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 1}}, {}, {{"type": "air", "t": 5}}, {}] }}"#,
            lens("L"),
            lens("K")
        );
        std::fs::write(dir.join(name), txt).unwrap();
    };
    write("tilted.json", r#""tilt": [5, 0, 0],"#);
    write("plain.json", "");
    let back =
        r#", {"type": "mirror", "back": true, "surface": {"semi": 12}}, {"type": "air", "t": 20}"#;
    for (file, tail) in [
        ("tilted.json", ""),
        ("plain.json", ""),
        ("plain.json", back),
    ] {
        for (field, v) in [("t", 7), ("semi", 6), ("radius", 41)] {
            let txt = format!(
                r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
                  {{"type": "import", "id": "T", "source": {{"file": {{"path": {}, "from": 2}}}}}}, {{"type": "air", "t": 10}}{tail}],
                  "states": [{{"name": "pk", "picks": [{{"to": {{"block": "T/L", "surface": 0, "field": "{field}"}}, "scale": 0, "offset": {v}}}]}},
                    {{"name": "set", "set": {{"T/L": {{"surface_edits": [{{"surface": 0, "set": {{"{field}": {v}}}}}]}}}}}}] }}"#,
                path(&dir.join(file))
            );
            let p = Project::from_json(&txt).unwrap();
            let sys = |s: &str| {
                let o = ExpandOpts {
                    state: Some(s),
                    ..Default::default()
                };
                expand(&p, &env(), &o).unwrap().system
            };
            let (a, b, base) = (
                sys("pk"),
                sys("set"),
                expand(&p, &env(), &ExpandOpts::default()).unwrap().system,
            );
            assert_eq!(
                format!("{:?}", a.surfaces),
                format!("{:?}", b.surfaces),
                "{file} {field}"
            );
            assert_ne!(
                format!("{:?}", a.surfaces),
                format!("{:?}", base.surfaces),
                "{file} {field}"
            );
        }
    }
}

/// 取り込みの中のブロックの厚さを状態のピックアップでそのまま写すと系は変わらず、足した分だけ同じ値の上書きと同じに動く
/// （傾けた群・玉・取り込みの最後の面の厚さは、戻りの座標ブレークの後へ回っている。入れ子の取り込みと鏡の後も）
#[test]
fn identity_state_picks_inside_an_import_keep_the_system() {
    let dir = files("picks-identity");
    let lens = |id: &str, tilt: &str| {
        format!(
            r#"{{"type": "lens", "id": "{id}", {tilt} "source": {{"surfaces": [
              {{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 10}}, {{"radius": -30, "semi": 9}}]}}}}"#
        )
    };
    let stop = r#"{"type": "stop", "semi": 2}, {"type": "air", "t": 1}"#;
    let import = |id: &str, tilt: &str, file: &str| {
        format!(
            r#"{{"type": "import", "id": "{id}", {tilt} "source": {{"file": {{"path": {}, "from": 2}}}}}}"#,
            path(&dir.join(file))
        )
    };
    let fold = r#"{"type": "mirror", "surface": {"semi": 40}}, {"type": "air", "t": 30},"#;
    let mut n = 0;
    for lt in ["", r#""tilt": [3, 0, 0],"#] {
        for it in ["", r#""tilt": [0, 2, 0],"#] {
            // 群の最後の間隔は、中の玉の最後の面の厚さ（傾けた玉なら玉の戻りの厚さ）
            let a = format!(
                r#"{{ {HEAD} "blocks": [{stop}, {{"type": "group", "id": "G", "tilt": [2, 1, 0],
                  "blocks": [{}, {{"type": "air", "t": 3}}]}}, {{"type": "air", "t": 5}}, {}, {{"type": "air", "t": 6}}] }}"#,
                lens("L", lt),
                lens("K", "")
            );
            std::fs::write(dir.join("a.json"), a).unwrap();
            let b = format!(
                r#"{{ {HEAD} "blocks": [{stop}, {}, {{"type": "air", "t": 7}}] }}"#,
                import("T", it, "a.json")
            );
            std::fs::write(dir.join("b.json"), b).unwrap();
            let plain = import("T", it, "a.json");
            let nested = import("U", it, "b.json");
            for (pre, block, at) in [
                ("", &plain, "T/"),
                ("", &nested, "U/T/"),
                (fold, &plain, "T/"),
            ] {
                for (id, i, t) in [("G", 0, 4.0), ("G", 1, 3.0), ("L", 0, 4.0), ("K", 0, 4.0)] {
                    // 傾けた玉の後の空気は玉の戻りの厚さで、玉の最後の面の厚さは 0
                    let t = if id == "G" && i == 1 && !lt.is_empty() {
                        0.0
                    } else {
                        t
                    };
                    let to = format!(r#"{{"block": "{at}{id}", "surface": {i}, "field": "t"}}"#);
                    let txt = format!(
                        r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {pre} {block},
                          {{"type": "air", "t": 10}}, {}],
                          "states": [{{"name": "same", "picks": [{{"to": {to}}}]}},
                            {{"name": "more", "picks": [{{"to": {to}, "offset": 5}}]}},
                            {{"name": "set", "set": {{"{at}{id}": {{"surface_edits": [{{"surface": {i}, "set": {{"t": {}}}}}]}}}}}}] }}"#,
                        lens("Z", ""),
                        t + 5.0
                    );
                    let p = Project::from_json(&txt).unwrap();
                    let sys = |state: Option<&str>| {
                        let o = ExpandOpts {
                            state,
                            ..Default::default()
                        };
                        expand(&p, &env(), &o).unwrap().system
                    };
                    let label = format!("{at}{id}:{i} {lt} {it} {pre}");
                    let near = |a: &lensbench_core::System, b: &lensbench_core::System| {
                        assert_eq!(a.surfaces.len(), b.surfaces.len(), "{label}");
                        for (j, (x, y)) in a.surfaces.iter().zip(&b.surfaces).enumerate() {
                            assert!(
                                x.t == y.t || (x.t - y.t).abs() < 1e-12,
                                "{label} 面 {j}: {} {}",
                                x.t,
                                y.t
                            );
                            let (p, q) = (format!("{:.9?}", x.form), format!("{:.9?}", y.form));
                            assert!(!x.is_coord_break() || p == q, "{label} 面 {j}: {p} {q}");
                        }
                    };
                    near(&sys(Some("same")), &sys(None));
                    near(&sys(Some("more")), &sys(Some("set")));
                    n += 1;
                }
            }
        }
    }
    assert_eq!(n, 48);
}
