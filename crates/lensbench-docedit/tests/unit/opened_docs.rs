//! 開く文書（[`lensbench_docedit::doc_open::open`]）の試験: 読めるプロジェクトは開け、開いた文書は元の項目を落とさず
//! （比べる形は `canon`）、同じ系になる。書けない形は断る。要素の欄（`Block`）がブロックの項目を残すことも

use super::canon::canon;
use super::doc_look::{elems, kinds, picks, state_edit};
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::ElemKind;
use lensbench_project::Project;
use serde_json::{json, Value};
use std::path::Path;

fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 開いた文書（誤りは文字）
fn open(v: &Value, dir: &Path) -> Result<Project, String> {
    lensbench_docedit::doc_open::open(v, dir).map_err(|e| e.to_string())
}

/// 開いた文書の JSON
fn opened(v: &Value, dir: &Path) -> Value {
    serde_json::to_value(open(v, dir).unwrap_or_else(|e| panic!("{e}: {v}"))).unwrap()
}

/// 開いた文書が元と同じ（比べる形で）
fn kept(v: &Value, dir: &Path) -> Value {
    let out = opened(v, dir);
    let want = lensbench_docedit::doc_from::prepare(v, dir);
    let (a, b) = (canon(&want).unwrap(), canon(&out).unwrap());
    assert!(
        a == b,
        "{}",
        lensbench_docedit::doc_from::first_diff(&a, &b, "")
    );
    out
}

/// 最上位の並びの種類 ty の最初のブロック
fn first<'a>(v: &'a Value, ty: &str) -> &'a Value {
    v["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["type"] == ty)
        .unwrap()
}

fn read(f: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap()
}

/// examples と tests のブロックのプロジェクトは、全部開ける（間に空気の無い要素も、空気 0 として）
#[test]
fn all_block_projects_open() {
    let mut files = Vec::new();
    fn walk(d: &Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out)
            } else if p.extension().is_some_and(|x| x == "json") {
                out.push(p)
            }
        }
    }
    walk(&root().join("examples"), &mut files);
    walk(&root().join("tests"), &mut files);
    files.sort();
    let (mut ok, mut no) = (0, Vec::new());
    for f in &files {
        let Ok(t) = std::fs::read_to_string(f) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(&t) else {
            continue;
        };
        if v.get("blocks").is_none() {
            continue;
        }
        match std::panic::catch_unwind(|| open(&v, f.parent().unwrap())) {
            Ok(Ok(_)) => ok += 1,
            Ok(Err(e)) => no.push(format!(
                "{}: {}",
                f.strip_prefix(root()).unwrap().display(),
                e.chars().take(120).collect::<String>()
            )),
            Err(_) => no.push(format!("{}: PANIC", f.display())),
        }
    }
    assert!(no.is_empty(), "{no:#?}");
    assert!(ok >= 30, "{ok}");
}

/// 要素の id・後の空気の id・前の絞りを持つ
#[test]
fn keeps_ids_and_lead_stop() {
    let dir = root().join("examples/projects");
    let p = open(&read(&dir.join("P6_states_focus_group.json")), &dir).unwrap();
    let e = elems(&p);
    let ids: Vec<&str> = e.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["L1", "L2", "STO1", "L3"]);
    assert_eq!(e[1].air, "d");
    assert!(e[3].pick.off_air());
    let p = open(&read(&dir.join("P8_catalog_two.json")), &dir).unwrap();
    assert!(lensbench_project::rows::lead_stop(&p));
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v["aperture"]["value"], 8.0);
    assert_eq!(v["blocks"][1]["t"], 5.0);
    assert!(picks(&p)[1].reversed());
}

/// 書けない形は断り、書ける形はブロックのまま開く（群・続く空気・BS の口）
#[test]
fn refuses_what_it_cannot_write() {
    let base = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] } });
    let with = |blocks: Value| {
        let mut v = base.clone();
        v["blocks"] = blocks;
        open(&v, Path::new("/"))
    };
    let out =
        |blocks: Value| serde_json::to_value(with(blocks).unwrap()).unwrap()["blocks"].clone();
    let lens = json!({ "type": "lens", "id": "A", "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 }, { "radius": -20, "semi": 5 }] } });
    let stop = json!({ "type": "stop", "semi": 2 });
    let air = json!({ "type": "air", "t": 10 });
    assert!(with(json!([stop, air, lens, air])).is_ok());
    // 非球面の係数は面の more に持つ自作の玉
    let mut asph = lens.clone();
    asph["source"]["surfaces"][0]["asph"] = json!([0.0, 1e-5]);
    let k = picks(&with(json!([stop, air, asph, air])).unwrap()).remove(0);
    assert_eq!(k.kind(), ElemKind::Lens);
    assert_eq!(k.lens_rows()[0].more["asph"][1], 1e-5);
    // 玉の中の Jones 面は欄で書けない: ブロックをそのまま持つ要素に（id も残る）
    let mut jones = lens.clone();
    jones["source"]["surfaces"][0]["action"] =
        json!({ "jones": { "matrix": [1, 0, 0, 0, 0, 0, 1, 0] } });
    let p = with(json!([stop, air, jones, air])).unwrap();
    assert_eq!(kinds(&p), [ElemKind::Raw]);
    assert_eq!(elems(&p)[0].id, "A");
    // 前面を絞りにしたブロックは絞り（前の絞りを置かない）
    let mut sasph = jones.clone();
    sasph["stop"] = json!(0);
    assert!(!lensbench_project::rows::lead_stop(
        &with(json!([air, sasph, air])).unwrap()
    ));
    // 鏡は欄の無い項目（開口）があっても鏡の要素で、ブロックの項目を残す
    let m = json!({"type": "mirror", "surface": { "semi": 5, "aperture": { "type": "rect", "hx": 3, "hy": 2 } } });
    let p = with(json!([stop, air, m, air])).unwrap();
    assert_eq!(kinds(&p), [ElemKind::Mirror]);
    assert_eq!(
        first(&serde_json::to_value(&p).unwrap(), "mirror")["surface"]["aperture"]["hx"],
        3.0
    );
    // 分岐のある BS の口の最初の空気の id は残る
    let dir = root().join("examples/projects");
    let mut tg = read(&dir.join("P16_twyman_green.json"));
    tg["blocks"][2]["ports"]["b"][0]["id"] = json!("arm");
    let v = opened(&tg, &dir);
    assert_eq!(first(&v, "splitter")["ports"]["b"][0]["id"], "arm");
    // 入れ子の群・偏心・傾けた群・OFF の群・id の無い群・空気で終わる群もそのまま開く（id の無い群は振った id を書く）
    let nest = json!({ "type": "group", "id": "G", "blocks": [{ "type": "group", "id": "H", "blocks": [lens] }] });
    let moved = json!({ "type": "group", "id": "G", "decenter": [1, 0], "tilt": [0, 2, 0], "blocks": [lens] });
    let off = json!({ "type": "group", "id": "F", "on": false, "off": "air", "blocks": [lens] });
    let anon = json!({ "type": "group", "blocks": [lens] });
    let tail = json!({ "type": "group", "id": "T", "blocks": [lens, { "type": "air", "t": 3 }] });
    let nest_tail = json!({ "type": "group", "id": "O", "blocks": [
        { "type": "group", "id": "I", "blocks": [lens, { "type": "air", "t": 3 }] }, { "type": "air", "t": 4 }] });
    let anon_nest = json!({ "type": "group", "blocks": [{ "type": "group", "blocks": [lens] }] });
    let anon_in_named = json!({ "type": "group", "id": "(group1)", "blocks": [{ "type": "group", "blocks": [lens] }] });
    let mut lens2 = lens.clone();
    lens2["id"] = json!("B");
    let anon_after =
        json!({ "type": "group", "blocks": [lens, air, { "type": "group", "blocks": [lens2] }] });
    let anon_before =
        json!({ "type": "group", "blocks": [{ "type": "group", "blocks": [lens] }, air, lens2] });
    // id の無い入れ子の群を 2 つ並べても、仮の名前はぶつからない
    let two_nests = json!({ "type": "group", "id": "W", "blocks": [anon_nest, air, anon_nest] });
    let two_top =
        json!({ "type": "group", "id": "V", "blocks": [anon_nest, air, anon_nest, air, anon] });
    for g in [
        nest,
        two_nests,
        two_top,
        moved,
        off,
        anon,
        tail,
        nest_tail,
        anon_nest,
        anon_in_named,
        anon_after,
        anon_before,
    ] {
        // 同じ玉を並べた例: 玉の id は木の中で重ならないように付け直す（id の決まり）
        fn uniq(v: &mut Value, n: &mut usize) {
            if v["type"] == "lens" {
                *n += 1;
                v["id"] = json!(format!("L{n}"));
            }
            if let Some(a) = v.get_mut("blocks").and_then(|a| a.as_array_mut()) {
                a.iter_mut().for_each(|x| uniq(x, n));
            }
        }
        let mut g = g;
        uniq(&mut g, &mut 0);
        let blocks = json!([stop, air, g, air]);
        let p = with(blocks.clone()).unwrap();
        assert!(kinds(&p).iter().all(|k| *k != ElemKind::Raw), "{g}");
        let got = serde_json::to_value(&p.blocks[2]).unwrap();
        let mut want: Vec<lensbench_project::Block> = serde_json::from_value(blocks).unwrap();
        lensbench_project::name_groups(&mut want);
        assert_eq!(got, serde_json::to_value(&want[2]).unwrap(), "{g}");
    }
    // 最後の要素の後に空気が無い: そのまま（保存しても空気を足さない）
    let b = out(json!([stop, air, lens]));
    assert_eq!(b.as_array().unwrap().last().unwrap()["type"], "lens");
    // 先頭の空気（前の絞りが無い系）はそのまま
    let mut stopped = lens.clone();
    stopped["stop"] = json!(0);
    assert_eq!(out(json!([air, stopped, air]))[0]["t"], 10.0);
    // 口の先の往路を戻る鏡の後には何も置けない（展開と同じ誤り）
    let mut tg2 = read(&dir.join("P16_twyman_green.json"));
    tg2["blocks"][2]["ports"]["b"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "type": "air", "t": 2 }));
    let e = open(&tg2, &dir).unwrap_err();
    assert!(e.contains("goes back in a BS branch"), "{e}");
    // 並びの途中で続く空気も同じブロックのまま
    let blocks = json!([stop, air, lens, { "type": "air", "t": 10 }, { "type": "air", "t": 5 },
        { "type": "air", "t": 3 }, lens2, air]);
    let got = out(blocks.clone());
    let ts = |v: &Value| -> Vec<(Value, Option<f64>)> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|b| (b["type"].clone(), b["t"].as_f64()))
            .collect()
    };
    assert_eq!(ts(&got), ts(&blocks), "{got}");
    // 知らないキー（ふつうの読込と同じく誤り）
    let mut typo = lens.clone();
    typo["reversd"] = json!(true);
    assert!(with(json!([stop, air, typo, air])).is_err());
    let mut v = base.clone();
    v["apertur"] = json!(1);
    v["blocks"] = json!([stop, air, lens, air]);
    assert!(open(&v, Path::new("/")).is_err());
    // 重なった id は読込の誤り（id の決まり）
    let e = with(json!([stop, air, lens, air, lens, air])).unwrap_err();
    assert!(e.contains("block id A is used twice or more"), "{e}");
}

/// 書き出しの場面の立体の名前を消す（名前は要素の id から付き、開くと id の無い要素に id が付いて変わる）
fn unname_solids(v: &mut Value) {
    if let Some(a) = v.get_mut("solids").and_then(Value::as_array_mut) {
        for x in a {
            x.as_object_mut().map(|o| o.remove("name"));
        }
    }
}

/// 開いた examples は、元のファイルと同じ図（面の並び・光線）になる（基本と各状態）。.zmx・カタログの相対パスも読める
#[test]
fn examples_build_the_same() {
    let r = root();
    let dir = r.join("examples/projects");
    let tmp = lensbench_core::vfs::temp_dir()
        .join(format!("lensbench-opened-docs-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&tmp).unwrap();
    let build = |f: &Path, st: Option<&String>| {
        let mut load = json!({ "file": f.display().to_string(),
            "glass_dirs": [r.join("tests/glass").display().to_string()],
            "lens_catalogs": [r.join("examples/lenses/LB").display().to_string()] });
        if let Some(st) = st {
            load["state"] = json!(st);
        }
        lensbench_engine::Session::new()
            .preview_layout(&load, &json!({}))
            .map_err(|e| format!("{e:?}"))
    };
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let f = e.unwrap().path();
        let Ok(p) = open(&read(&f), &dir) else {
            continue;
        };
        let g = tmp.join("opened.json");
        lensbench_core::vfs::write(&g, serde_json::to_string(&p).unwrap()).unwrap();
        let names: Vec<String> = p.state_names().into_iter().map(str::to_string).collect();
        for st in std::iter::once(None).chain(names.iter().map(Some)) {
            let (a, b) = (build(&f, st), build(&g, st));
            assert!(a.is_ok(), "{} {st:?}: {:?}", f.display(), a);
            // 玉の単位（units）・ブロックの範囲（blocks）は id の無かった要素に id が付くので増える。系の面・図は同じ
            let (mut a, mut b) = (a.unwrap(), b.unwrap());
            for x in [&mut a, &mut b] {
                x.as_object_mut()
                    .map(|o| (o.remove("units"), o.remove("blocks")));
                unname_solids(x);
            }
            assert!(
                a == b,
                "{} {st:?}: {}",
                f.display(),
                lensbench_docedit::doc_from::first_diff(&a, &b, "")
            );
        }
        n += 1;
    }
    assert_eq!(n, 26);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// ブロックをそのまま持つ要素（非球面の玉・開口のある鏡）の系は、元のファイルと同じ図になる
#[test]
fn raw_blocks_build_the_same() {
    let r = root();
    let tmp = lensbench_core::vfs::temp_dir()
        .join(format!("lensbench-opened-raw-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&tmp).unwrap();
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0], [0, 2]] }, "blocks": [
        { "type": "stop", "semi": 2 }, { "type": "air", "t": 5 },
        { "type": "lens", "id": "ASPH", "source": { "surfaces": [
            { "radius": 30, "t": 4, "medium": "N-BK7", "semi": 6, "asph": [0, -2e-5] },
            { "radius": -40, "semi": 6 }] }, "tilt": [0.5, 0, 0] },
        { "type": "air", "t": 20 },
        {"type": "mirror", "fold": [10, 0], "surface": { "semi": 8, "aperture": { "type": "rect", "hx": 6, "hy": 4 } } },
        { "type": "air", "t": 30 }] });
    let p = open(&v, &tmp).unwrap();
    assert_eq!(kinds(&p), [ElemKind::Lens, ElemKind::Mirror]);
    let build = |name: &str, x: &Value| {
        let f = tmp.join(name);
        lensbench_core::vfs::write(&f, x.to_string()).unwrap();
        let load = json!({ "file": f.display().to_string(),
            "glass_dirs": [r.join("tests/glass").display().to_string()] });
        let mut v = lensbench_engine::Session::new()
            .preview_layout(&load, &json!({}))
            .unwrap();
        v.as_object_mut()
            .map(|o| (o.remove("units"), o.remove("blocks")));
        unname_solids(&mut v);
        v
    };
    let (a, b) = (
        build("a.json", &v),
        build("b.json", &serde_json::to_value(&p).unwrap()),
    );
    assert!(
        a == b,
        "{}",
        lensbench_docedit::doc_from::first_diff(&a, &b, "")
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// まるごとの取り込み（分けられない .zmx に使う。C0・C1 で）の文書は 1 つの取り込みの要素で、系が元と同じ。玉の表
/// （units）は同じ玉に要素の id の群（.zmx の全体）が 1 つ加わるだけ
#[test]
fn a_whole_zmx_import_builds_the_same() {
    let gd = vec![root().join("tests/glass")];
    for name in ["C0", "C1"] {
        let f = root().join(format!("tests/refs/{name}/system.zmx"));
        let o = lensbench_project::open::OpenSpec {
            glass_dirs: &gd,
            cfg: 1,
            ..Default::default()
        };
        let s = lensbench_project::open::open(&f, &o).unwrap().system;
        let base = f.parent().unwrap();
        let v = lensbench_project::zmx_project(std::slice::from_ref(&s), "system.zmx").unwrap();
        let p = open(&v, base).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(kinds(&p), [ElemKind::ZmxRange], "{name}");
        let t = super::doc_look::system(&p, base, &gd);
        lensbench_project::same_system(&s, &t).unwrap_or_else(|e| panic!("{name}: {e}"));
        let units = |s: &lensbench_core::System| {
            s.units
                .iter()
                .map(|u| (u.name.clone(), u.spans.clone()))
                .collect::<Vec<_>>()
        };
        let (got, want) = (units(&t), units(&s));
        assert_eq!(got[..got.len() - 1], want[..], "{name}");
        assert_eq!(
            got[got.len() - 1].1,
            vec![[1, s.surfaces.len() - 2]],
            "{name}"
        );
    }
}

/// 作業フォルダからの相対パスで開いても（GUI の引数）、取り込みの .zmx のパスは絶対パス。構成で玉が空気に
/// 変わる（要素の並びが変わる）マルチコンフィグは要素に分けずに取り込む。A0 の GLRS 8 は要素の面（像の前のダミー面）
#[test]
fn zmx_paths_and_the_global_reference() {
    let gd = vec![root().join("tests/glass")];
    let tmp = std::env::temp_dir().join(format!("lb_combo_relzmx_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("unsplit.zmx"),
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n  DIAM 5 0 0 0 1 \"\"\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 3\n  GLAS N-BK7 0 0 1.5168 64.17 0 0 0 0 0\n  DIAM 8 0 0 0 1 \"\"\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 40\n  DIAM 8 0 0 0 1 \"\"\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n\
MNUM 2 1\n\
GLSS 2 1 N-BK7 0 0 0 1 1 0 0.0 \"\" 0\nGLSS 2 2 \"\" 0 0 0 1 1 0 0.0 \"\" 0\n",
    )
    .unwrap();
    // 作業フォルダから一時のフォルダへの相対パス（上へたどって共通の親から）
    let cwd = std::env::current_dir().unwrap();
    let up = cwd.ancestors().position(|a| tmp.starts_with(a));
    if let Some(up) = up {
        let common = cwd.ancestors().nth(up).unwrap();
        let rel = std::iter::repeat_n(Path::new(".."), up)
            .collect::<std::path::PathBuf>()
            .join(tmp.strip_prefix(common).unwrap())
            .join("unsplit.zmx");
        let p = super::doc_look::zmx(&rel, &gd);
        let k = picks(&p).remove(0);
        assert_eq!(k.kind(), ElemKind::ZmxRange);
        assert!(
            Path::new(k.source_file()).is_absolute(),
            "{}",
            k.source_file()
        );
    }
    std::fs::remove_dir_all(&tmp).ok();
    let p = super::doc_look::zmx(Path::new("../../tests/refs/A0/system.zmx"), &gd);
    assert_eq!(
        p.glrs,
        Some(
            serde_json::from_value::<lensbench_project::SurfAt>(
                json!({ "block": "S2", "surface": 0 })
            )
            .unwrap()
        )
    );
}

/// 開くのは 1 回で決まる: 開いた文書を開き直しても同じ（型で読み直した、既定の値も書いた形からも）
#[test]
fn opening_twice_changes_nothing() {
    let r = root();
    let mut n = 0;
    for dir in ["examples/combos", "examples/projects"] {
        let dir = r.join(dir);
        for e in std::fs::read_dir(&dir).unwrap() {
            let f = e.unwrap().path();
            let Ok(p1) = open(&read(&f), &dir) else {
                continue;
            };
            let a = serde_json::to_value(&p1).unwrap();
            let b = opened(&a, &dir);
            assert!(
                a == b,
                "{}: {}",
                f.display(),
                lensbench_docedit::doc_from::first_diff(&a, &b, "")
            );
            // 型で読み直した形（空気・絞りにも空の id、既定の値も書く。serve の場の文書の形）
            let typed = Project::from_json(&a.to_string()).unwrap();
            let c = opened(&serde_json::to_value(&typed).unwrap(), &dir);
            assert!(a == c, "{}", f.display());
            n += 1;
        }
    }
    assert_eq!(n, 29);
}

/// 状態の値（欄の無い系の値・取り込みの出どころ・BS の口の空気・ブロックを持つ要素の値）はそのまま持つ
#[test]
fn state_values_are_kept() {
    let lens = json!({ "type": "lens", "id": "L", "source": { "surfaces": [
        { "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8 }, { "radius": -60, "semi": 8 }] } });
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "stop" }, { "type": "air", "t": 5 }, lens, { "type": "air", "t": 30 }],
        "states": [{ "name": "hot", "system": { "environment": { "temperature_c": 40, "pressure_atm": 1, "adjust_index": true } } }] });
    let p = kept(&v, &root());
    assert_eq!(
        p["states"][0]["system"]["environment"]["temperature_c"],
        40.0
    );
    // 取り込みの出どころ（範囲・構成番号）
    let z = root()
        .join("tests/refs/A0/system.zmx")
        .display()
        .to_string();
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "import", "id": "Z", "source": { "file": { "path": z } }, "stop": 4 }],
        "states": [{ "name": "short", "set": { "Z": { "source": { "file": { "path": z, "to": 3 } } } } },
                   { "name": "c2", "set": { "Z": { "source": { "file": { "path": z, "config": 2 } } } } }] });
    let p = kept(&v, &root());
    assert_eq!(p["states"][0]["set"]["Z"]["source"]["file"]["to"], 3, "{p}");
    assert_eq!(p["states"][1]["set"]["Z"]["source"]["file"]["config"], 2);
    assert!(p["states"][1]["set"]["Z"]["source"]["file"]["to"].is_null());
    // ブロックを持つ要素（絞り）の状態の値。基本と同じ面の上書きを状態に書いたものも
    let ap = json!({ "aperture": { "type": "circular", "max": 2.0 } });
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 3 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "id": "S", "semi": 2, "surface_edits": [{ "surface": 0, "set": ap }] },
        { "type": "air", "t": 10 }],
        "states": [
          { "name": "A", "set": { "S": { "semi": 1.5, "surface_edits": [{ "surface": 0, "set": ap }] } } },
          { "name": "B", "set": { "S": { "semi": 1.0 } } }] });
    let p = kept(&v, Path::new("/"));
    assert_eq!(p["states"][0]["set"]["S"]["semi"], json!(1.5), "{p}");
    assert_eq!(p["states"][1]["set"]["S"]["semi"], json!(1.0), "{p}");
    // BS の口の最初の空気（id・媒質・状態の厚さ）
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
        { "type": "splitter", "id": "BS", "form": "ideal", "semi": 10, "ratio": 0.5,
          "ports": { "b": [{ "type": "air", "id": "X", "t": 5, "medium": 1.5 },
                {"type": "mirror", "id": "M", "back": true, "surface": { "semi": 8 } }],
          "c": [{ "type": "air", "t": 7 }], "d": [{ "type": "air", "t": 9 }] } }],
        "states": [{ "name": "A", "set": { "X": { "t": 6.5 } } }] });
    let p = kept(&v, Path::new("/"));
    assert_eq!(
        first(&p, "splitter")["ports"]["b"][0],
        json!({ "type": "air", "t": 5.0, "id": "X", "medium": 1.5 })
    );
    assert_eq!(p["states"][0]["set"]["X"], json!({ "t": 6.5 }), "{p}");
}

/// 取り込みの群の基本の移動・傾きはそのまま
#[test]
fn import_group_shift_is_kept() {
    let z = root()
        .join("tests/refs/A0/system.zmx")
        .display()
        .to_string();
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "import", "id": "Z", "source": { "file": { "path": z } }, "stop": 4,
            "groups": [{ "id": "G", "from": 2, "to": 3, "shift": 0.5, "tilt": [0.1, 0, 0] }] }] });
    let p = open(&v, &root()).unwrap();
    let k = picks(&p)
        .into_iter()
        .find(|k| k.kind() == ElemKind::ZmxRange)
        .unwrap();
    assert_eq!(k.zgroup_shift(0), Some(0.5));
    let v = serde_json::to_value(&p).unwrap();
    let g = &first(&v, "import")["groups"][0];
    assert_eq!(
        (g["shift"].as_f64(), g["tilt"][0].as_f64()),
        (Some(0.5), Some(0.1))
    );
}

/// 状態ごとの面の値（マルチコンフィグの表の面の行）: 状態の set の surface_edits（基本の上書き＋状態の上書き）をそのまま持ち、
/// 基本と違う項目が状態の値。展開した系では状態ごとに面の値が変わり、基本の上書きも残る
#[test]
fn state_surface_edits_are_kept() {
    use lensbench_project::{expand, Env, ExpandOpts};
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
          { "type": "lens", "id": "L", "source": { "surfaces": [{ "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8 }, { "radius": -60, "semi": 8 }] },
            "surface_edits": [{ "surface": 1, "set": { "conic": -0.5 } }] },
          { "type": "air", "t": 30 }],
        "states": [
          { "name": "A", "set": { "L": { "surface_edits": [
              { "surface": 1, "set": { "conic": -0.5 } },
              { "surface": 0, "set": { "radius": 50.0 } },
              { "surface": 0, "set": { "medium": "F2" } }] } } },
          { "name": "B" }] });
    kept(&v, &root());
    let pj = open(&v, &root()).unwrap();
    let e = elems(&pj);
    assert_eq!(state_edit(&pj, &e[0], "A", 0, "r"), Some(json!(50.0)));
    assert_eq!(
        state_edit(&pj, &e[0], "A", 0, "material"),
        Some(json!("F2"))
    );
    assert_eq!(state_edit(&pj, &e[0], "A", 1, "k"), None);
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let sys = |st: Option<&str>| {
        let q = match st {
            Some(n) => pj.with_state(n).unwrap(),
            None => pj.clone(),
        };
        expand(&q, &env, &ExpandOpts::default()).unwrap().system
    };
    let (base, a, b) = (sys(None), sys(Some("A")), sys(Some("B")));
    let j = (1..base.image())
        .find(|&j| base.surfaces[j].c > 0.0)
        .unwrap();
    assert!((base.surfaces[j].c - 1.0 / 60.0).abs() < 1e-12);
    assert!((a.surfaces[j].c - 1.0 / 50.0).abs() < 1e-12);
    assert!((b.surfaces[j].c - 1.0 / 60.0).abs() < 1e-12);
    for s in [&base, &a, &b] {
        assert_eq!(s.surfaces[j + 1].k, -0.5);
    }
    assert!(format!("{:?}", a.surfaces[j].mat).contains("F2"));
    assert!(format!("{:?}", base.surfaces[j].mat).contains("N-BK7"));
}

/// 基本の上書きを外した状態は、状態の表が基本の値を見せてしまうので、開かずに外した項目を言う
#[test]
fn a_state_without_a_base_edit_is_refused() {
    let doc = |edits: Value| {
        json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
            "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
              { "type": "lens", "id": "L", "source": { "surfaces": [{ "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8 }, { "radius": -60, "semi": 8 }] },
                "surface_edits": [{ "surface": 1, "set": { "conic": -0.5 } }] },
              { "type": "air", "t": 30 }],
            "states": [{ "name": "A", "set": { "L": { "surface_edits": edits } } }] })
    };
    for edits in [
        json!([]),
        json!([{ "surface": 0, "set": { "radius": 50.0 } }]),
    ] {
        let e = open(&doc(edits), &root()).unwrap_err();
        assert!(
            e.contains("state A") && e.contains("block L leaves out conic of surface 1"),
            "{e}"
        );
    }
    open(
        &doc(json!([{ "surface": 1, "set": { "conic": 0 } }])),
        &root(),
    )
    .unwrap();
    // 座標ブレークの番号は面の番号と別なので、座標ブレークと言う
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
          { "type": "surfaces", "id": "S",
            "surfaces": [{ "coordinate_break": { "decenter": [0, 0], "tilt": [0, 0, 0] } }, { "radius": 50 }],
            "surface_edits": [{ "coordinate_break": 0, "set": { "t": 2 } }] },
          { "type": "air", "t": 30 }],
        "states": [{ "name": "A", "set": { "S": { "surface_edits": [{ "surface": 0, "set": { "t": 2 } }] } } }] });
    let e = open(&v, &root()).unwrap_err();
    assert!(
        e.contains("block S leaves out t of coordinate_break 0"),
        "{e}"
    );
}

/// 基本の上書きを外した状態は、外した項目の中身の値を書き足して開く: 面の並びを直接書いた玉・ファイルの玉・座標ブレークで、
/// どの状態の系も元のファイルと同じ。状態に元から書いた値は残る
#[test]
fn a_state_without_a_base_edit_opens_with_the_own_value() {
    use lensbench_docedit::doc_open::spell_out;
    use lensbench_project::{expand, same_system, Env, ExpandOpts};
    let glass = vec![root().join("tests/glass")];
    let env = Env::in_dir(&root(), &glass, None);
    let doc = |source: Value, base: Value, own: Value| {
        json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
            "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
              { "type": "lens", "id": "L", "source": source, "surface_edits": base },
              { "type": "air", "t": 6 },
              { "type": "surfaces", "id": "S",
                "surfaces": [{ "coordinate_break": { "decenter": [0.2, 0], "tilt": [1, 0, 0] }, "t": 1.5 }, { "c": 0.02, "semi": 9 }],
                "surface_edits": [
                    { "coordinate_break": 0, "set": { "t": 2, "coordinate_break": { "tilt": [3, 0, 0] } } },
                    { "surface": 0, "set": { "radius": 33, "asph": [] } }] },
              { "type": "air", "t": 30 }],
            "states": [
                { "name": "A", "set": { "L": { "surface_edits": own }, "S": { "surface_edits": [] } } },
                { "name": "B", "set": { "S": { "surface_edits": [{ "coordinate_break": 0, "set": { "t": 2.5 } }] } } }] })
    };
    let typed = json!({ "surfaces": [
        { "radius": 60, "t": 4, "medium": { "n": 1.6, "v": 40 }, "semi": 8, "comment": "front" },
        { "radius": -60, "asph": [0, 1e-6] }] });
    let file = json!({ "file": { "path": "tests/refs/A0/system.zmx" } });
    let edits = json!([
        { "surface": 0, "set": { "radius": 45, "medium": "F2", "t": 5, "comment": "new", "semi": 7 } },
        { "surface": 1, "set": { "c": -0.01, "conic": -0.5, "coating": "X", "semi": 7.5, "asph": [0, 2e-6] } }]);
    let nd = json!([{ "surface": 0, "set": { "nd": 1.7 } }]);
    let own = json!([{ "surface": 0, "set": { "radius": 50.0 } }]);
    let mut docs = Vec::new();
    for source in [&typed, &file] {
        for own in [&json!([]), &own] {
            docs.push(doc(source.clone(), edits.clone(), own.clone()));
        }
    }
    let other = json!([{ "surface": 0, "set": { "medium": { "n": 1.8, "v": 30 } } }]);
    let mut more = nd.clone();
    more[0]["set"]["semi"] = json!(7);
    docs.push(doc(typed.clone(), nd, json!([])));
    docs.push(doc(typed.clone(), more, other));
    // 中身がカタログのガラスで、基本が材料とモデルガラスの数の両方を替える: 戻すのは材料だけ
    let glass_row = json!({ "surfaces": [
        { "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8 }, { "radius": -60 }] });
    let numbers = json!([
        { "surface": 0, "set": { "medium": { "n": 1.6, "v": 40 } } },
        { "surface": 0, "set": { "nd": 1.61, "vd": 41, "dpgf": 0.01 } }]);
    docs.push(doc(glass_row, numbers, json!([])));
    // 反転して置いた玉・状態で反転する玉の面の番号は、光の通る順
    let turned = json!([{ "surface": 0, "set": { "radius": 45, "medium": "F2", "t": 5 } },
        { "surface": 1, "set": { "conic": -0.5, "semi": 7.5 } }]);
    for (base, own) in [(true, None), (true, Some(true)), (false, Some(true))] {
        let mut v = doc(typed.clone(), turned.clone(), json!([]));
        v["blocks"][2]["reversed"] = json!(base);
        if let Some(own) = own {
            v["states"][0]["set"]["L"]["reversed"] = json!(own);
        }
        docs.push(v);
    }
    for v in docs {
        assert!(open(&v, &root()).is_err());
        let mut w = v.clone();
        spell_out(&mut w, &root(), &glass, &[]);
        let p = open(&w, &root()).unwrap_or_else(|e| panic!("{e}: {w}"));
        let was = Project::from_json(&v.to_string()).unwrap();
        for st in [None, Some("A"), Some("B")] {
            let o = ExpandOpts {
                state: st,
                ..Default::default()
            };
            let [a, b] = [&was, &p].map(|p| expand(p, &env, &o).unwrap().system);
            same_system(&a, &b).unwrap_or_else(|e| panic!("{st:?}: {e}: {w}"));
        }
        // 開き直しても、もう足す物は無い
        let mut again = w.clone();
        spell_out(&mut again, &root(), &glass, &[]);
        assert_eq!(again, w);
    }
}

/// 上書きで書けない中身の値は書き足さず、今までどおり断る: 最後の面の間隔（行の値と次のブロックの空気の和）と、
/// 理想レンズの面の種類（`shape` では標準面になる）。書ける値（理想レンズの半径）は書く
#[test]
fn a_value_that_an_edit_cannot_write_is_left_out() {
    use lensbench_docedit::doc_open::spell_out;
    use lensbench_project::{expand, same_system, Env, ExpandOpts};
    let glass = vec![root().join("tests/glass")];
    let env = Env::in_dir(&root(), &glass, None);
    let ideal = json!({ "action": { "paraxial": { "f": 50 } }, "semi": 8 });
    let jones = json!({ "action": { "jones": { "matrix": [1, 0, 0, 0, 0, 0, 1, 0] } }, "semi": 8 });
    let mut with_t = ideal.clone();
    with_t["t"] = json!(1.5);
    for (row, set, written) in [
        (&ideal, json!({ "t": 3.3 }), false),
        (&with_t, json!({ "t": 3.3 }), false),
        (&ideal, json!({ "shape": null }), false),
        (&ideal, json!({ "asph": [] }), false),
        (&jones, json!({ "shape": null }), false),
        (&ideal, json!({ "semi": 7 }), true),
    ] {
        let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
            "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
              { "type": "surfaces", "id": "L", "surfaces": [row], "surface_edits": [{ "surface": 0, "set": set }] },
              { "type": "air", "t": 50 }],
            "states": [{ "name": "A", "set": { "L": { "surface_edits": [] } } }] });
        let mut w = v.clone();
        spell_out(&mut w, &root(), &glass, &[]);
        assert_eq!(w != v, written, "{w}");
        assert_eq!(open(&w, &root()).is_ok(), written, "{w}");
        let o = ExpandOpts {
            state: Some("A"),
            ..Default::default()
        };
        let [a, b] = [&v, &w].map(|v| {
            let p = Project::from_json(&v.to_string()).unwrap();
            expand(&p, &env, &o).unwrap().system
        });
        same_system(&a, &b).unwrap_or_else(|e| panic!("{e}: {w}"));
    }
}

/// 展開した系から読む玉（ファイルの玉・反転した玉）でも、最後の面の間隔は次の空気との和なので書き足さず、断る
#[test]
fn the_gap_after_the_last_surface_is_not_spelled_out() {
    use lensbench_docedit::doc_open::spell_out;
    let glass = [root().join("tests/glass")];
    let file = json!({ "file": { "path": "tests/refs/A0/system.zmx" } });
    let typed = json!({ "surfaces": [
        { "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8 }, { "radius": -60 }] });
    for (source, reversed) in [(&file, false), (&typed, true), (&typed, false)] {
        for (surface, written) in [(0, true), (1, false)] {
            let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
                "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
                  { "type": "lens", "id": "L", "source": source, "reversed": reversed,
                    "surface_edits": [{ "surface": surface, "set": { "t": 3.3 } }] },
                  { "type": "air", "t": 50 }],
                "states": [{ "name": "A", "set": { "L": { "surface_edits": [] } } }] });
            let mut w = v.clone();
            spell_out(&mut w, &root(), &glass, &[]);
            assert_eq!(w != v, written, "{w}");
            assert_eq!(open(&w, &root()).is_ok(), written, "{w}");
        }
    }
}

/// 座標ブレークの状態の値（surface_edits の coordbrk）はそのまま持ち、展開した系では状態ごとに座標ブレークの無視・
/// 偏心が変わる
#[test]
fn state_coordbrk_edits_are_kept() {
    use lensbench_project::{expand, Env, ExpandOpts};
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
          { "type": "surfaces", "id": "S", "surfaces": [{ "coordinate_break": { "decenter": [0, 0], "tilt": [0, 0, 0] } }] },
          { "type": "air", "t": 30 }],
        "states": [
          { "name": "A", "set": { "S": { "surface_edits": [
              { "coordinate_break": 0, "set": { "ignore": true } },
              { "coordinate_break": 0, "set": { "coordinate_break": {"decenter": [0.5, 0], "tilt": [0, 0, 0]} } }] } } },
          { "name": "B" }] });
    kept(&v, &root());
    let pj = open(&v, &root()).unwrap();
    assert_eq!(
        state_edit(&pj, &elems(&pj)[0], "A", 0, "cb:ignore"),
        Some(json!(true))
    );
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let sys = |n: &str| {
        expand(&pj.with_state(n).unwrap(), &env, &ExpandOpts::default())
            .unwrap()
            .system
    };
    let (a, b) = (sys("A"), sys("B"));
    let j = (1..a.image())
        .find(|&j| a.surfaces[j].is_coord_break())
        .unwrap();
    assert!(a.surfaces[j].ignore && !b.surfaces[j].ignore);
    assert_eq!(a.surfaces[j].cb()[0], 0.5);
    assert_eq!(b.surfaces[j].cb()[0], 0.0);
}

/// 状態ごとの絞りの面（マルチコンフィグの STPS）: 状態の set のブロックの stop。展開した系では状態ごとに絞りの面が変わる
#[test]
fn state_stop_is_kept() {
    use lensbench_project::{expand, Env, ExpandOpts};
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "float" },
        "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
          { "type": "lens", "id": "L", "source": { "surfaces": [{ "radius": 60, "t": 4, "medium": "F2", "semi": 8 }, { "radius": -60, "semi": 8 }] } },
          { "type": "air", "t": 30 }],
        "states": [{ "name": "A", "set": { "L": { "stop": 1 } } }, { "name": "B" }] });
    let back = kept(&v, &root());
    assert_eq!(back["states"][0]["set"]["L"]["stop"], json!(1), "{back}");
    let pj = open(&v, &root()).unwrap();
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let stop = |n: &str| {
        let s = expand(&pj.with_state(n).unwrap(), &env, &ExpandOpts::default())
            .unwrap()
            .system;
        (1..s.image()).find(|&j| s.surfaces[j].stop).unwrap()
    };
    assert_eq!(stop("B"), 1);
    assert_eq!(stop("A"), 3);
}

/// 系の値（ガラス置換のテンプレート・マクロの文・部品表の利用者の欄・波長の重み・視野の正規化・環境・開口と前の絞り）は
/// そのまま持つ。既定のテンプレートは書かない
#[test]
fn system_values_are_kept() {
    let dir = root().join("examples/projects");
    let mut v = read(&dir.join("P8_catalog_two.json"));
    let g = json!({ "enabled": true, "max": [2.0, 3.0, 100.0, 100.0, 100.0, 100.0],
        "exclude_incomplete": true, "status": [true, false, false, false],
        "check": [true, true, false, false, false, false] });
    v["glass_template"] = g.clone();
    v["macros"] = json!([{ "name": "M1", "source": "SOLVETYPE = 1\n" }]);
    let p = kept(&v, &dir);
    assert_eq!(p["glass_template"], g);
    assert_eq!(p["macros"][0]["source"], "SOLVETYPE = 1\n");
    v["glass_template"] =
        serde_json::to_value(lensbench_core::system::GlassTemplate::default()).unwrap();
    assert!(opened(&v, &dir).get("glass_template").is_none());
    // 部品表の利用者の欄
    let mut v = read(&dir.join("P10_catalog_four.json"));
    let parts = json!([
        {"vendor": "LB", "part": "ACH-45", "price": 120.0, "currency": "USD", "lead_time": "2 weeks"},
        {"at": "BCX-50", "note": "spare"}
    ]);
    v["parts"] = parts.clone();
    assert_eq!(kept(&v, &dir)["parts"], parts);
    let v = json!({
        "wavelengths": [{"um": 0.55, "weight": 2.0}, {"um": 0.65}],
        "aperture": {"type": "float", "value": 0},
        "fields": {"type": "angle", "points": [[0, 0], [0, 3]], "norm": "rect"},
        "environment": {"temperature_c": 25.0},
        "blocks": [{"type": "stop", "semi": 3}, {"type": "air", "t": 5},
            {"type": "surfaces", "surfaces": [{"radius": 50, "t": 3, "medium": "N-BK7"}, {"t": 40}]}]
    });
    let p = kept(&v, Path::new("."));
    assert_eq!(p["wavelengths"][0]["weight"], 2.0);
    assert_eq!(p["fields"]["norm"], "rect");
    assert_eq!(p["environment"]["temperature_c"], 25.0);
    assert_eq!(p["blocks"][0]["semi"], 3.0);
    // 開口の種類と、前の絞りの径
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "fnum", "value": 4 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "semi": 3 }, { "type": "air", "t": 10 },
        { "type": "surfaces", "id": "S", "surfaces": [{ "t": 0 }] }] });
    let p = kept(&v, Path::new("/"));
    assert_eq!(p["blocks"][0]["semi"], 3.0, "{p}");
    assert_eq!(p["aperture"], json!({ "type": "fnum", "value": 4.0 }));
}

/// 機構部品（壁の反射率・散乱、その場で書いた寸法の品）と面の仕上げはそのまま持つ
#[test]
fn mechanics_and_finishes_are_kept() {
    use lensbench_docedit::elem::MechExt;
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
            { "type": "lens", "id": "L1", "source": { "surfaces": [
                { "radius": 20, "t": 3, "medium": "N-BK7", "scatter": { "model": "lambert", "fraction": 0.02 } },
                { "radius": -20 }] } },
            { "type": "air", "t": 20 }],
        "mechanics": [{ "name": "tube", "source": { "user": { "path": "parts.json", "item": "TUBE" } },
            "on": { "block": "L1", "surface": 1 }, "offset": [0, 0, 1.5], "tilt": [0, 0, 0],
            "holds": ["L1"], "reflectance": 0.04 }] });
    let p = kept(&v, &root());
    let m = &p["mechanics"][0];
    assert_eq!(m["reflectance"], json!(0.04), "{m}");
    assert_eq!(m["on"], json!({ "block": "L1", "surface": 1 }), "{m}");
    assert!(p["blocks"][2]["source"]["surfaces"][0]
        .get("scatter")
        .is_some());
    // その場で書いた寸法の品
    let mech = json!({ "bores": [{ "z0": 0.0, "z1": 5.0, "diameter": 13.0 }],
        "length": 5.0, "outer_diameter": 16.0 });
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 3 },
            { "type": "lens", "id": "L1", "source": { "surfaces": [
                { "radius": 30, "t": 4, "medium": "N-BK7", "semi": 6 }, { "radius": -40, "semi": 6 }] } },
            { "type": "air", "t": 10 }],
        "mechanics": [{ "name": "M", "mech": mech, "on": { "block": "L1" }, "holds": ["L1"] }] });
    assert_eq!(kept(&v, &root())["mechanics"][0]["mech"], mech);
    let p = open(&v, &root()).unwrap();
    let m = &p.mechanics[0];
    assert_eq!(m.lookup().unwrap().mech().map(|s| s.length), Some(5.0));
    // 品に替えると寸法は外れる
    let mut m = m.clone();
    m.set_part("", "parts.json", "TUBE");
    assert!(m.mech.is_none());
}

/// 空気の媒質（屈折率分布も）・前の絞りの開口の形・先頭の空気・最後の検出器はブロックのまま持つ
#[test]
fn airs_the_lead_stop_and_the_detector_are_kept() {
    use lensbench_core::grin::{GradiumProfile, GrinKind, Sgrin};
    let kind = GrinKind::Gradium {
        prof: GradiumProfile {
            name: "LBTG1".into(),
            family: "LBTGSF".into(),
            zmax: 6.0,
            coef: vec![
                1.75, -0.12, 0.03, -0.01, 0.004, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            ],
            file: "LBTEST.GRD".into(),
            flipped: false,
        },
        disp: Sgrin {
            name: "LBTGSF".into(),
            lmin: 0.4,
            lmax: 1.0,
            lref: 0.55,
            k: [
                vec![0.0331, 0.0, -0.0331],
                vec![0.5, -0.2, 0.0],
                vec![0.0, 0.0, 0.0],
            ],
            l: [vec![0.0095, 0.0003], vec![100.0, 0.0], vec![1.0, 0.0]],
        },
        dz: 1.0,
        dec: [0.0; 4],
        cap: 1,
    };
    let medium = json!({ "grin": { "name": "LBTG1", "profile": kind, "dt": 0.5 } });
    let lens = json!({ "type": "lens", "id": "L1", "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7" }, { "radius": -20 }] } });
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 5 }, lens,
            { "type": "air", "id": "G", "t": 4, "medium": medium }] });
    let out = kept(&v, &root());
    let air = out["blocks"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (&air["id"], &air["medium"]),
        (&json!("G"), &medium),
        "{air}"
    );
    // 前の絞りの開口の形とその後の空気の媒質
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "fnum", "value": 8 },
        "blocks": [{ "type": "stop", "semi": 2, "aperture": { "type": "rect", "hx": 1, "hy": 2 } },
            { "type": "air", "t": 5, "medium": 1.33 }, lens, { "type": "air", "t": 20 }] });
    let out = kept(&v, &root());
    assert_eq!(
        out["blocks"][0],
        json!({ "type": "stop", "semi": 2.0, "aperture": { "type": "rect", "hx": 1.0, "hy": 2.0 } })
    );
    assert_eq!(
        out["blocks"][1],
        json!({ "type": "air", "t": 5.0, "medium": 1.33 })
    );
    // 絞りの要素がある系の先頭の空気
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "fnum", "value": 8 },
        "blocks": [{ "type": "air", "t": 4, "medium": "WATER" }, lens,
            { "type": "air", "t": 2 }, { "type": "stop", "id": "STO", "semi": 2 },
            { "type": "air", "t": 20 }] });
    assert_eq!(
        kept(&v, &root())["blocks"][0],
        json!({ "type": "air", "t": 4.0, "medium": "WATER" })
    );
    // 最後の検出器
    lensbench_project::detectors::register(lensbench_project::detectors::DetectorKind {
        name: "opened_test_det",
        doc: "",
        check: |_| Ok(()),
        schema: None,
    })
    .unwrap();
    let det = json!({ "type": "opened_test_det", "grid": { "pitch": 0.3 }, "bits": 12 });
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 5 }, lens,
            { "type": "air", "t": 20 }, det] });
    let out = opened(&v, &root());
    let blocks = out["blocks"].as_array().unwrap();
    assert_eq!(blocks.last().unwrap(), &det);
    assert_eq!(
        blocks[blocks.len() - 2],
        json!({ "type": "air", "t": 20.0 })
    );
}

/// 絞り・開口の要素はブロックをそのまま持つ。厚さ 0 の面 1 つに開口があっても、曲率・膜があれば開口の要素にしない
/// （ほかの欄を編集できるように）
#[test]
fn stop_and_aperture_elements() {
    use lensbench_docedit::elem::ApShape;
    let doc = |blocks: Value| {
        json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
            "blocks": blocks })
    };
    let v = doc(
        json!([{ "type": "stop", "semi": 2 }, { "type": "air", "t": 2 },
        { "type": "stop", "id": "STO1", "semi": 4.5 }, { "type": "air", "t": 0 },
        { "type": "surfaces", "id": "S1", "on": false,
          "surfaces": [{ "aperture": { "type": "rect", "hx": 3, "hy": 1.5, "dx": 0.5, "dy": -0.25 } }] },
        { "type": "air", "t": 0 }]),
    );
    kept(&v, Path::new("/"));
    let p = open(&v, Path::new("/")).unwrap();
    let k = picks(&p);
    assert_eq!(k[0].kind(), ElemKind::Stop);
    assert_eq!(k[0].raw_block(""), json!({ "type": "stop", "semi": 4.5 }));
    assert_eq!(k[1].kind(), ElemKind::Aperture);
    assert!(!k[1].on());
    assert_eq!(k[1].ap().shape, ApShape::Rect);
    assert_eq!(k[1].ap_dec(), [0.5, -0.25]);
    let kind = |extra: Value| {
        let mut sf = json!({ "t": 0, "aperture": { "type": "circular", "max": 3 }, "semi": 3 });
        for (k, v) in extra.as_object().unwrap() {
            sf[k] = v.clone();
        }
        let v = doc(
            json!([{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
            { "type": "surfaces", "id": "S1", "surfaces": [sf] }, { "type": "air", "t": 10 }]),
        );
        kinds(&open(&v, Path::new(".")).unwrap())[0]
    };
    assert_eq!(kind(json!({})), ElemKind::Aperture);
    assert_ne!(kind(json!({ "radius": 50 })), ElemKind::Aperture);
    assert_ne!(kind(json!({ "coating": "AR" })), ElemKind::Aperture);
}

/// 鏡の要素の欄（半径・傾き・往路を戻る・膜）を変えても、欄の無い項目（開口）は残る
#[test]
fn a_mirror_keeps_its_block() {
    use lensbench_docedit::elem::{MirrorData, StatePlace};
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
        {"type": "mirror", "id": "M", "fold": [10, 0], "surface": { "radius": -100, "semi": 8, "coating": "AL", "aperture": { "type": "rect", "hx": 6, "hy": 4 } } },
        { "type": "air", "t": 30 }] });
    let mut p = picks(&open(&v, Path::new("/")).unwrap()).remove(0);
    assert_eq!(p.kind(), ElemKind::Mirror);
    assert_eq!(
        p.mirror(),
        MirrorData {
            radius: -100.0,
            conic: 0.0,
            back: false,
            off_axis: [0.0; 2]
        }
    );
    assert_eq!(p.mirror_tilt(), [10.0, 0.0]);
    assert_eq!((p.mirror_semi(), p.mirror_coat()), (8.0, "AL"));
    p.set_mirror(MirrorData {
        radius: 0.0,
        back: true,
        ..p.mirror()
    });
    p.set_base_place(StatePlace {
        decenter: [0.0; 2],
        tilt: [0.0, 3.0, 0.0],
    });
    p.set_mirror_coat("");
    assert_eq!(
        p.block("M"),
        json!({"type": "mirror", "id": "M", "tilt": [0.0, 3.0, 0.0], "back": true, "surface": { "semi": 8.0, "aperture": { "type": "rect", "hx": 6.0, "hy": 4.0 } } })
    );
}

/// 軸外の鏡: 欄は軸外の距離を読み書きし、傾きは取り付けのずれ（置き方の tilt）。折り曲げの鏡を軸外にすると fold は消える
#[test]
fn an_off_axis_mirror_tilts_with_its_place() {
    use lensbench_docedit::elem::{MirrorData, StatePlace};
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
        {"type": "mirror", "id": "M", "fold": [45, 0], "surface": { "radius": -50.8, "conic": -1, "semi": 12.7 } },
        { "type": "air", "t": 50.8 }] });
    let mut p = picks(&open(&v, Path::new("/")).unwrap()).remove(0);
    p.set_mirror(MirrorData {
        off_axis: [0.0, 50.8],
        ..p.mirror()
    });
    assert_eq!(p.mirror().off_axis, [0.0, 50.8]);
    assert_eq!(p.mirror_tilt(), [0.0, 0.0]);
    p.set_base_place(StatePlace {
        decenter: [0.0; 2],
        tilt: [0.1, 0.0, 0.0],
    });
    assert_eq!(p.mirror_tilt(), [0.1, 0.0]);
    assert_eq!(
        p.block("M"),
        json!({"type": "mirror", "id": "M", "off_axis": [0.0, 50.8], "tilt": [0.1, 0.0, 0.0], "surface": { "radius": -50.8, "conic": -1.0, "semi": 12.7 } })
    );
    // 軸上に戻すと傾きは 0 からの折り曲げ
    p.set_mirror(MirrorData {
        off_axis: [0.0; 2],
        ..p.mirror()
    });
    assert_eq!(
        p.block("M"),
        json!({"type": "mirror", "id": "M", "surface": { "radius": -50.8, "conic": -1.0, "semi": 12.7 } })
    );
}

/// カタログの鏡は出どころ（品名）を持ち、半直径・膜は面の上書き。欄の半径・円錐係数は書かない
#[test]
fn a_catalog_mirror_keeps_its_source() {
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
        {"type": "mirror", "id": "M", "fold": [45, 0], "source": {"catalog": {"vendor": "V", "part": "PM-1"}},
         "surface_edits": [{"surface": 0, "set": {"semi": 6}}]},
        { "type": "air", "t": 30 }] });
    let mut p = picks(&open(&v, Path::new("/")).unwrap()).remove(0);
    assert_eq!((p.part_vendor(), p.part_no()), ("V".into(), "PM-1".into()));
    assert_eq!(p.mirror_semi(), 6.0);
    p.set_mirror_coat("HR");
    p.set_mirror(lensbench_docedit::elem::MirrorData {
        radius: -50.0,
        ..p.mirror()
    });
    let b = p.block("M");
    assert_eq!(
        b["source"],
        json!({"catalog": {"vendor": "V", "part": "PM-1"}})
    );
    assert!(b.get("surface").is_none(), "{b}");
    let sets: Vec<&Value> = b["surface_edits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["set"])
        .collect();
    assert!(sets.iter().any(|s| s["semi"] == 6.0), "{b}");
    assert!(sets.iter().any(|s| s["coating"] == "HR"), "{b}");
}

/// 自作の玉・平板の欄（R1・厚さなど）を変えても、面の欄の無い項目は残る。置き方・反転・ON/OFF はブロックの値
#[test]
fn a_lens_and_a_plate_keep_their_blocks() {
    use lensbench_docedit::elem::CustomLens;
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
        { "type": "lens", "id": "L", "reversed": true, "decenter": [0.1, 0], "on": false, "off": "air",
          "source": { "surfaces": [
            { "radius": 40, "t": 4, "medium": "N-BK7", "semi": 6, "coating": "AR", "comment": "front" },
            { "radius": -60, "semi": 6 }] } },
        { "type": "air", "t": 5 },
        { "type": "lens", "id": "P", "source": { "surfaces": [
            { "t": 3, "medium": "N-BK7", "semi": 6 }, { "semi": 6 }] } },
        { "type": "air", "t": 5 },
        {"type": "mirror", "id": "M", "on": false, "surface": { "semi": 8 } },
        { "type": "air", "t": 30 }] });
    kept(&v, Path::new("/"));
    let mut k = picks(&open(&v, Path::new("/")).unwrap());
    assert_eq!(
        k.iter().map(|p| p.kind()).collect::<Vec<_>>(),
        [ElemKind::Lens, ElemKind::Plate, ElemKind::Mirror]
    );
    assert!(!k[2].on());
    let l = &mut k[0];
    assert!(l.reversed() && !l.on() && l.off_air() && l.decenter() == [0.1, 0.0]);
    assert!(!l.lens_simple());
    l.set_custom(&CustomLens {
        r1: 45.0,
        ..l.custom()
    });
    let b = l.block("L");
    let s0 = &b["source"]["surfaces"][0];
    assert_eq!(
        (&s0["radius"], &s0["coating"]),
        (&json!(45.0), &json!("AR"))
    );
    assert_eq!(s0["comment"], "front");
    assert_eq!((&b["reversed"], &b["off"]), (&json!(true), &json!("air")));
    let p = &mut k[1];
    p.set_custom(&CustomLens {
        t: 5.0,
        ..p.custom()
    });
    assert_eq!(
        p.block("P")["source"]["surfaces"],
        json!([{ "t": 5.0, "medium": "N-BK7", "semi": 6.0 }, { "semi": 6.0 }])
    );
}
