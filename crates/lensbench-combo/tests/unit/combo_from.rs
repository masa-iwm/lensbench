//! `lensbench_combo::combo_from` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_combo::combo::{Combo, ElemKind};
use lensbench_combo::sys_parts::SysParts;
use serde_json::{json, Value};
use std::path::Path;

fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// examples のプロジェクトは全部組合せになる
#[test]
fn examples_round_trip() {
    let dir = root().join("examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    names.sort();
    for f in names {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        // 読めるプロジェクトは全部開く（編めない所は要素のブロックのまま持つ）
        Combo::from_project(&v, &dir).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
    }
}

#[test]
fn keeps_ids_and_lead_stop() {
    let dir = root().join("examples/projects");
    let v: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("P6_states_focus_group.json")).unwrap(),
    )
    .unwrap();
    let c = Combo::from_project(&v, &dir).unwrap();
    let ids: Vec<String> = c.ids_all().into_iter().map(|x| x.1).collect();
    assert_eq!(ids, ["L1", "L2", "STO1", "L3"]);
    assert_eq!(c.air_id_at(&[1]), "d");
    assert_eq!(c.group_state_shift(0, "near"), Some(-0.4));
    assert!(c.elems()[3].off_air());
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("P8_catalog_two.json")).unwrap())
            .unwrap();
    let c = Combo::from_project(&v, &dir).unwrap();
    assert!(c.lead_stop());
    assert_eq!((c.sys.aperture.value, c.stop_gap()), (8.0, 5.0));
    assert!(c.elems()[1].reversed());
}

#[test]
fn refuses_what_it_cannot_write() {
    let base = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] } });
    let with = |blocks: Value| {
        let mut v = base.clone();
        v["blocks"] = blocks;
        Combo::from_project(&v, Path::new("/"))
    };
    let lens = json!({ "type": "lens", "id": "A", "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 }, { "radius": -20, "semi": 5 }] } });
    let stop = json!({ "type": "stop", "semi": 2 });
    let air = json!({ "type": "air", "t": 10 });
    assert!(with(json!([stop, air, lens, air])).is_ok());
    // 非球面の係数は面の more に持つ自作の玉
    let mut asph = lens.clone();
    asph["source"]["surfaces"][0]["asph"] = json!([0.0, 1e-5]);
    let c = with(json!([stop, air, asph, air])).unwrap();
    assert_eq!(c.elems()[0].kind(), ElemKind::Lens);
    assert_eq!(c.elems()[0].lens_rows()[0].more["asph"][1], 1e-5);
    // 玉の中の Jones 面は書けない: ブロックをそのまま持つ要素に（id も残る）
    let mut jones = lens.clone();
    jones["source"]["surfaces"][0]["action"] =
        json!({ "jones": { "matrix": [1, 0, 0, 0, 0, 0, 1, 0] } });
    let c = with(json!([stop, air, jones, air])).unwrap();
    assert_eq!(c.elems()[0].kind(), ElemKind::Raw);
    assert_eq!(c.elems()[0].id(), "A");
    // 前面を絞りにしたブロックは絞り（前の絞りを置かない）
    let mut sasph = jones.clone();
    sasph["stop"] = json!(0);
    assert!(!with(json!([air, sasph, air])).unwrap().lead_stop());
    // 鏡は欄の無い項目（開口）があっても鏡の要素で、ブロックの項目を残す
    let m = json!({"type": "mirror", "surface": { "semi": 5, "aperture": { "type": "rect", "hx": 3, "hy": 2 } } });
    let c = with(json!([stop, air, m, air])).unwrap();
    assert_eq!(c.elems()[0].kind(), ElemKind::Mirror);
    assert_eq!(c.elems()[0].block("M")["surface"]["aperture"]["hx"], 3.0);
    // 分岐のある BS の口の最初の空気の id は口の値
    let dir = root().join("examples/projects");
    let mut tg: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("P16_twyman_green.json")).unwrap())
            .unwrap();
    assert!(Combo::from_project(&tg, &dir).is_ok());
    tg["blocks"][2]["ports"]["b"][0]["id"] = json!("arm");
    let c = Combo::from_project(&tg, &dir).unwrap();
    assert!((0..c.elems().len()).any(|i| c.lead_air_id(&[i], 0) == "arm"));
    // 入れ子の群は外から内の群の道に（偏心・傾けた群は組合せにしない）
    let nest = json!({ "type": "group", "id": "G", "blocks": [{ "type": "group", "id": "H", "blocks": [lens] }] });
    assert_eq!(
        with(json!([stop, air, nest, air]))
            .unwrap()
            .group_path(&[0]),
        ["G", "H"]
    );
    // 偏心・傾けた群・OFF の群・id の無い群・空気で終わる群も群の欄で持ち、保存すると同じブロックに戻る
    // （id の無い群は開くときに振った id を書く）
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
        fn uniq(v: &mut serde_json::Value, n: &mut usize) {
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
        let c = with(blocks.clone()).unwrap();
        assert!(c.elems().iter().all(|p| p.kind() != ElemKind::Raw), "{g}");
        let out = &c.project()["blocks"];
        // 玉の id は比べない
        fn no_lens_id(v: &mut serde_json::Value) {
            if v["type"] == "lens" {
                v.as_object_mut().map(|o| o.remove("id"));
            }
            if let Some(a) = v.get_mut("blocks").and_then(|a| a.as_array_mut()) {
                a.iter_mut().for_each(no_lens_id);
            }
        }
        let block = |v: &serde_json::Value| {
            let b: lensbench_project::Block = serde_json::from_value(v.clone()).unwrap();
            let mut v = serde_json::to_value(b).unwrap();
            no_lens_id(&mut v);
            v
        };
        let mut want: Vec<lensbench_project::Block> =
            serde_json::from_value(blocks.clone()).unwrap();
        lensbench_project::name_groups(&mut want);
        let want = serde_json::to_value(&want[2]).unwrap();
        assert_eq!(block(&out[2]), block(&want), "{g}: {out}");
    }
    // 最上位に id の無い入れ子の群を 2 つ並べても開ける
    let n = json!({ "type": "group", "blocks": [{ "type": "group", "blocks": [lens2] }] });
    let mut lens3 = lens.clone();
    lens3["id"] = json!("C");
    let n2 = json!({ "type": "group", "blocks": [{ "type": "group", "blocks": [lens3] }] });
    let c = with(json!([stop, air, n, air, n2, air])).unwrap();
    assert!(c.elems().iter().all(|p| p.kind() != ElemKind::Raw));
    let out = c.project()["blocks"].clone();
    assert_eq!(out[4]["blocks"][0]["type"], "group", "{out}");
    // 群自身の面の上書きを持つ群は、群のブロックをそのまま持つ要素（2e まで）
    let faced = json!({ "type": "group", "id": "E", "surface_edits": [{"surface": 0, "set": {"semi": 4}}], "blocks": [lens] });
    assert_eq!(
        with(json!([stop, air, faced, air])).unwrap().elems()[0].kind(),
        ElemKind::Raw
    );
    // 最後の要素の後に空気が無い: 空気 0 と同じ
    assert_eq!(with(json!([stop, air, lens])).unwrap().air_after(0), 0.0);
    // 先頭の空気（前の絞りが無い系）は組合せの前の空気に
    let mut stopped = lens.clone();
    stopped["stop"] = json!(0);
    assert_eq!(
        with(json!([air, stopped, air])).unwrap().front_air(),
        Some(10.0)
    );
    // 口の先の往路を戻る鏡の後には何も置けない（展開と同じ誤り。前は空気をブロックのまま持っていた）
    let mut tg2 = tg.clone();
    tg2["blocks"][2]["ports"]["b"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "type": "air", "t": 2 }));
    let e = Combo::from_project(&tg2, &dir).unwrap_err();
    assert!(e.contains("goes back in a BS branch"), "{e}");
    // 空気が続く: 要素の後の空気のブロックの並びにそのまま持つ（最初の空気が空気の口の値）
    let c = with(json!([stop, air, lens, air, { "type": "air", "t": 4 }])).unwrap();
    assert_eq!(c.elems().len(), 1);
    assert_eq!(c.n_airs_at(&[0]), 2);
    assert_eq!(c.air_after(0), 10.0);
    // 要素の後に空気が無い形もそのまま（空気の口は 0、保存しても空気を足さない）
    let c = with(json!([stop, air, lens])).unwrap();
    assert!(!c.has_air_at(&[0]));
    assert_eq!(
        c.project()["blocks"].as_array().unwrap().last().unwrap()["type"],
        "lens"
    );
    // 並びの途中で続く空気も、保存すると同じブロックに戻る
    let blocks = json!([stop, air, lens, { "type": "air", "t": 10 }, { "type": "air", "t": 5 },
        { "type": "air", "t": 3 }, lens2, air]);
    let c = with(blocks.clone()).unwrap();
    let out = c.project()["blocks"].clone();
    let ts: Vec<_> = out
        .as_array()
        .unwrap()
        .iter()
        .map(|b| (b["type"].clone(), b["t"].clone()))
        .collect();
    let want: Vec<_> = blocks
        .as_array()
        .unwrap()
        .iter()
        .map(|b| (b["type"].clone(), b["t"].clone()))
        .collect();
    assert_eq!(ts.len(), want.len(), "{out}");
    for (a, b) in ts.iter().zip(&want) {
        assert_eq!(a.0, b.0, "{out}");
        assert_eq!(a.1.as_f64(), b.1.as_f64(), "{out}");
    }
    // 知らないキー（ふつうの読込と同じく誤り）
    let mut typo = lens.clone();
    typo["reversd"] = json!(true);
    assert!(with(json!([stop, air, typo, air])).is_err());
    let mut v = base.clone();
    v["apertur"] = json!(1);
    v["blocks"] = json!([stop, air, lens, air]);
    assert!(Combo::from_project(&v, Path::new("/")).is_err());
    // 重なった id は読込の誤り（id の決まり。前は指されていなければ組合せにして付け直していた）
    let e = with(json!([stop, air, lens, air, lens, air])).unwrap_err();
    assert!(e.contains("block id A is used twice or more"), "{e}");
}

/// 組合せにした examples は、元のファイルと同じ図（面の並び・光線）になる。.zmx・カタログの相対パスも読める
#[test]
fn examples_build_the_same() {
    let r = root();
    let dir = r.join("examples/projects");
    let tmp = lensbench_core::vfs::temp_dir()
        .join(format!("lensbench-combo-from-{}", std::process::id()));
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
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        let Ok(c) = Combo::from_project(&v, &dir) else {
            continue;
        };
        let g = tmp.join("combo.json");
        lensbench_core::vfs::write(&g, c.project().to_string()).unwrap();
        // 基本と各状態
        let names = c.state_list();
        for st in std::iter::once(None).chain(names.iter().map(Some)) {
            let (a, b) = (build(&f, st), build(&g, st));
            assert!(a.is_ok(), "{} {st:?}: {:?}", f.display(), a);
            // 玉の単位（units）・ブロックの範囲（blocks）は id の無かった要素に組合せが id を付けるので増える。立体の名前も
            // 要素の id から付くので変わる。系の面・図は同じ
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
                lensbench_combo::combo_from::first_diff(&a, &b, "")
            );
        }
        n += 1;
    }
    assert_eq!(n, 25);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// ブロックをそのまま持つ要素の系は、元のファイルと同じ図になる
#[test]
fn raw_blocks_build_the_same() {
    let r = root();
    let tmp =
        lensbench_core::vfs::temp_dir().join(format!("lensbench-combo-raw-{}", std::process::id()));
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
    let c = Combo::from_project(&v, &tmp).unwrap();
    let kinds: Vec<ElemKind> = c.elems().iter().map(|p| p.kind()).collect();
    // 非球面の玉は自作の玉、開口のある鏡は鏡の要素（ブロックをそのまま持つ）
    assert_eq!(kinds, [ElemKind::Lens, ElemKind::Mirror]);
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
    let (a, b) = (build("a.json", &v), build("b.json", &c.project()));
    assert!(
        a == b,
        "{}",
        lensbench_combo::combo_from::first_diff(&a, &b, "")
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// 試験用の .zmx は要素に分かれる（組合せから作った系が元と同じかは分けるときに確かめる）。まるごとの取り込み
/// （分けられない .zmx）も C0・C1 で、系が元と同じで、玉の表（units）は同じ玉に要素の id の群（.zmx の全体）が 1 つ加わるだけ
#[test]
fn zmx_files_become_combos() {
    let gd = vec![root().join("tests/glass")];
    let mut files: Vec<_> = std::fs::read_dir(root().join("tests/refs"))
        .unwrap()
        .map(|e| e.unwrap().path().join("system.zmx"))
        .filter(|p| p.exists())
        .collect();
    files.sort();
    let (mut ok, mut no, mut split) = (Vec::new(), Vec::new(), Vec::new());
    for f in &files {
        let name = f
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let c = match Combo::from_zmx(f, &gd, &[]) {
            Ok(c) => c,
            Err(e) => {
                no.push(format!("{name}: {e}"));
                continue;
            }
        };
        // 書ける .zmx は要素に分ける（同じ系かは分けるときに確かめる）
        if !c.elems().iter().any(|p| p.kind() == ElemKind::ZmxRange) {
            split.push(name.clone());
            // まるごとの取り込みは C0・C1 で確かめる（分けられない .zmx に使う）
            if !["C0", "C1"].contains(&name.as_str()) {
                continue;
            }
        }
        let o = lensbench_project::open::OpenSpec {
            glass_dirs: &gd,
            cfg: 1,
            ..Default::default()
        };
        let s = lensbench_project::open::open(f, &o).unwrap().system;
        let base = f.parent().unwrap();
        let p = lensbench_project::zmx_project(std::slice::from_ref(&s), "system.zmx").unwrap();
        let c = Combo::from_project(&p, base).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(c.elems().len(), 1, "{name}");
        assert_eq!(c.elems()[0].kind(), ElemKind::ZmxRange, "{name}");
        let t = lensbench_project::Project::from_json(&c.project().to_string())
            .and_then(|q| {
                lensbench_project::expand(
                    &q,
                    &lensbench_project::Env::in_dir(base, &gd, None),
                    &Default::default(),
                )
                .map_err(lensbench_core::Error::from)
            })
            .map(|x| x.system)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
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
        ok.push(name);
    }
    assert!(split.len() >= 30, "{ok:?} {split:?} {no:?}");
    assert!(
        ok.len() == 2 && split.contains(&"A0".to_string()),
        "{ok:?} {split:?}"
    );
    // 作業フォルダからの相対パスで開いても（GUI の引数）、取り込みの .zmx のパスは絶対パス。構成で玉が空気に
    // 変わる（要素の並びが変わる）多重構成は要素に分けずに取り込む
    let tmp = std::env::temp_dir().join(format!("lb_gui_relzmx_{}", std::process::id()));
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
        let c = Combo::from_zmx(&rel, &gd, &[]).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(c.elems()[0].kind(), ElemKind::ZmxRange);
        assert!(
            Path::new(c.elems()[0].source_file()).is_absolute(),
            "{}",
            c.elems()[0].source_file()
        );
    }
    std::fs::remove_dir_all(&tmp).ok();
    // A0 の GLRS 8 は要素の面で持つ（前に要素を足しても同じ面）。分けた A0 では像の前のダミー面
    let c = Combo::from_zmx(Path::new("../../tests/refs/A0/system.zmx"), &gd, &[]).unwrap();
    assert_eq!(
        c.sys.glrs,
        Some(
            serde_json::from_value::<lensbench_project::SurfAt>(
                json!({ "block": "S2", "surface": 0 })
            )
            .unwrap()
        )
    );
    // 像面を傾けた C0・C1 もプロジェクトの像面で書けるので、どの .zmx も組合せになる
    assert!(no.is_empty(), "{no:?}");
    for n in ["A0", "A6", "F2", "C0"] {
        assert!(ok.iter().chain(&split).any(|x| x == n), "{n}: {no:?}");
    }
}

/// 保存はブロックが元（文書モデル段階 4）: examples の組合せをブロックに書いて開き直すと、2 回目からは変わらない
/// （1 回目は id の無い要素に id が付く・状態の経路が基本と同じなら書かない）
#[test]
fn blocks_are_the_saved_form() {
    let r = root();
    let mut n = 0;
    for dir in ["examples/combos", "examples/projects"] {
        let dir = r.join(dir);
        for e in std::fs::read_dir(&dir).unwrap() {
            let f = e.unwrap().path();
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
            let Ok(c) = Combo::from_project(&v, &dir) else {
                continue;
            };
            let c1 = Combo::from_project(&c.project(), &dir).unwrap();
            let c2 = Combo::from_project(&c1.project(), &dir).unwrap();
            let (a, b) = (c1.project(), c2.project());
            assert!(c1 == c2, "{}", f.display());
            assert!(
                a == b,
                "{}: {}",
                f.display(),
                lensbench_combo::combo_from::first_diff(&a, &b, "")
            );
            n += 1;
        }
    }
    assert_eq!(n, 28);
}

/// 多重構成の .zmx は、構成ごとの状態「Config k」を持つ組合せになる（書ければ構成 1 で要素に分け、構成の違いを状態の
/// 値に。書けなければ .zmx の取り込み 1 つで、状態ごとに構成の番号）。組合せから書いたプロジェクトの状態 k は、構成 k の系と同じ
#[test]
fn multi_config_zmx_opens_with_states() {
    // tests/bs_configs の .zmx はガラスのカタログ LBSCH（試験の SCHOTT.AGF と同じもの）を使う
    let lb = std::env::temp_dir().join(format!("lb_gui_lbsch_{}", std::process::id()));
    std::fs::create_dir_all(&lb).unwrap();
    std::fs::copy(root().join("tests/glass/SCHOTT.AGF"), lb.join("LBSCH.AGF")).unwrap();
    let gd = vec![root().join("tests/glass"), lb.clone()];
    let mut seen = Vec::new();
    for name in [
        "mich",
        "p6",
        "tg",
        "p7",
        "p16",
        "cube",
        "plate",
        "plate_back",
    ] {
        let f = root().join(format!("tests/bs_configs/{name}.zmx"));
        let lo = lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: gd.clone(),
            ..Default::default()
        };
        let all = lensbench_formats::zmx::load_configs(&f, &lo, &[]).unwrap();
        if all.len() < 2 {
            continue;
        }
        let c = Combo::from_zmx(&f, &gd, &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(c.state_count(), all.len(), "{name}");
        let import = c.elems().iter().any(|p| p.kind() == ElemKind::ZmxRange);
        if import {
            assert_eq!(c.elems().len(), 1, "{name}");
            assert_eq!(c.config_in(&[0], Some("Config 2")), 2, "{name}");
        }
        let q = lensbench_project::Project::from_json(&c.project().to_string()).unwrap();
        let env = lensbench_project::Env::in_dir(f.parent().unwrap(), &gd, None);
        for (k, sk) in all.iter().enumerate() {
            let n = format!("Config {}", k + 1);
            let t =
                lensbench_project::expand(&q.with_state(&n).unwrap(), &env, &Default::default())
                    .unwrap_or_else(|e| panic!("{name} {n}: {e}"))
                    .system;
            lensbench_project::same_system(sk, &t).unwrap_or_else(|e| panic!("{name} {n}: {e}"));
        }
        if name == "p7" {
            // p7 は構成で座標ブレークの無視が変わる（座標ブレークの上書きの状態の値）
            let cb = c.all().into_iter().any(|l| {
                c.state_edits(&l)
                    .values()
                    .flatten()
                    .any(|e| e.field.starts_with(lensbench_combo::combo_tree::CB_FIELD))
            });
            assert!(cb, "{name}");
        }
        eprintln!("{name}: {}", if import { "import" } else { "split" });
        seen.push((name, import));
    }
    assert!(seen.len() >= 3, "{seen:?}");
    // どれも構成 1 で要素に分かれ、面・座標ブレークの無視や値・鏡の無視が状態の値になる
    assert!(seen.iter().all(|(_, import)| !import), "{seen:?}");
    let _ = std::fs::remove_dir_all(&lb);
}

/// examples と tests のブロックのプロジェクトは、全部が組合せになる（間に空気の無い要素も、空気 0 として）
#[test]
fn all_block_projects_become_combos() {
    let mut files = Vec::new();
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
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
    let (mut ok, mut no, mut n) = (0, Vec::new(), 0);
    for f in &files {
        let Ok(t) = std::fs::read_to_string(f) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else {
            continue;
        };
        if v.get("blocks").is_none() {
            continue;
        }
        n += 1;
        match std::panic::catch_unwind(|| Combo::from_project(&v, f.parent().unwrap())) {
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
    assert!(ok >= 30, "{ok} / {n}");
}

/// 状態で変える欄の無い系の値（温度・気圧）は、そのまま持って書き戻す
#[test]
fn state_values_without_fields_round_trip() {
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "stop" }, { "type": "air", "t": 5 },
          { "type": "lens", "id": "L", "source": { "surfaces": [{ "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8 }, { "radius": -60, "semi": 8 }] } },
          { "type": "air", "t": 30 }],
        "states": [{ "name": "hot", "system": { "environment": { "temperature_c": 40, "pressure_atm": 1, "adjust_index": true } } }] });
    let c = Combo::from_project(&v, &root()).unwrap();
    assert!(c.state_system("hot").unwrap().contains_key("environment"));
    assert!(c.has_state_more("hot"));
    let p = c.project();
    assert_eq!(
        p["states"][0]["system"]["environment"]["temperature_c"], 40,
        "{p}"
    );
}

/// 状態で取り込みの出どころの構成番号以外（範囲など）を変えるプロジェクトも開け、出どころをそのまま書き戻す。
/// 構成番号だけを変える状態は状態の構成の欄になる（レビュー指摘）
#[test]
fn state_import_sources_round_trip() {
    let z = root()
        .join("tests/refs/A0/system.zmx")
        .display()
        .to_string();
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "import", "id": "Z", "source": { "file": { "path": z } }, "stop": 4 }],
        "states": [{ "name": "short", "set": { "Z": { "source": { "file": { "path": z, "to": 3 } } } } },
                   { "name": "c2", "set": { "Z": { "source": { "file": { "path": z, "config": 2 } } } } }] });
    let c = Combo::from_project(&v, &root()).unwrap();
    let p = c.project();
    assert_eq!(p["states"][0]["set"]["Z"]["source"]["file"]["to"], 3, "{p}");
    assert_eq!(
        p["states"][1]["set"]["Z"]["source"]["file"]["config"], 2,
        "{p}"
    );
    assert!(
        p["states"][1]["set"]["Z"]["source"]["file"]["to"].is_null(),
        "{p}"
    );
}

/// 取り込みの群に基本の移動・傾きがあっても組合せとして開き、書き戻すと同じ値（前はブロックのまま開いた）
#[test]
fn import_group_shift_round_trips() {
    let z = root()
        .join("tests/refs/A0/system.zmx")
        .display()
        .to_string();
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "import", "id": "Z", "source": { "file": { "path": z } }, "stop": 4,
            "groups": [{ "id": "G", "from": 2, "to": 3, "shift": 0.5, "tilt": [0.1, 0, 0] }] }] });
    let c = Combo::from_project(&v, &root()).unwrap();
    let l = c
        .all()
        .into_iter()
        .find(|l| c.get(l).is_some_and(|p| p.kind() == ElemKind::ZmxRange))
        .expect("the import is an element");
    assert_eq!(c.get(&l).unwrap().zgroup_shift(0), Some(0.5));
    let p = c.project();
    let g = &p["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["type"] == "import")
        .unwrap()["groups"][0];
    assert_eq!(
        (g["shift"].as_f64(), g["tilt"][0].as_f64()),
        (Some(0.5), Some(0.1)),
        "{p}"
    );
}

/// 書き出しの場面の立体の名前を消す（名前は要素の id から付き、組合せが id を付けると変わる）
fn unname_solids(v: &mut Value) {
    if let Some(a) = v.get_mut("solids").and_then(Value::as_array_mut) {
        for x in a {
            x.as_object_mut().map(|o| o.remove("name"));
        }
    }
}

/// 状態ごとの面の値（多重構成の表の面の行）: 状態の set の surface_edits（基本の上書き＋状態の上書き）を
/// 状態の上書きに読み、書き戻すと同じ形。展開した系では状態ごとに面の値が変わり、基本の上書きも残る
#[test]
fn state_surface_edits_round_trip() {
    use lensbench_project::{expand, Env, ExpandOpts, Project};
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
    let c = Combo::from_project(&v, &root()).unwrap();
    assert_eq!(c.state_edit(&[0], "A", 0, "r"), Some(json!(50.0)));
    assert_eq!(c.state_edit(&[0], "A", 0, "material"), Some(json!("F2")));
    assert_eq!(c.state_edit(&[0], "A", 1, "k"), None);
    assert!(!c.state_edits(&[0]).contains_key("B"));
    let back = c.project();
    assert_eq!(
        back["states"][0]["set"]["L"]["surface_edits"]
            .as_array()
            .map(Vec::len),
        Some(3),
        "{back}"
    );
    let c2 = Combo::from_project(&back, &root()).unwrap();
    assert_eq!(c2.state_edits(&[0]), c.state_edits(&[0]));
    // 展開した系
    let pj = Project::from_json(&back.to_string()).unwrap();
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

/// 座標ブレークの状態の値（surface_edits の coordbrk）: 要素の上書きの「cb:」の項目に読み、書き戻すと同じ形。
/// 展開した系では状態ごとに座標ブレークの無視・偏心が変わる（表の行は GUI の state_table の試験）
#[test]
fn state_coordbrk_edits_round_trip() {
    use lensbench_project::{expand, Env, ExpandOpts, Project};
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
          { "type": "surfaces", "id": "S", "surfaces": [{ "coordinate_break": { "decenter": [0, 0], "tilt": [0, 0, 0] } }] },
          { "type": "air", "t": 30 }],
        "states": [
          { "name": "A", "set": { "S": { "surface_edits": [
              { "coordinate_break": 0, "set": { "ignore": true } },
              { "coordinate_break": 0, "set": { "coordinate_break": {"decenter": [0.5, 0], "tilt": [0, 0, 0]} } }] } } },
          { "name": "B" }] });
    let c = Combo::from_project(&v, &root()).unwrap();
    assert_eq!(c.state_edit(&[0], "A", 0, "cb:ignore"), Some(json!(true)));
    let back = c.project();
    let es = &back["states"][0]["set"]["S"]["surface_edits"];
    assert!(
        es.as_array()
            .is_some_and(|a| a.len() == 2 && a.iter().all(|e| e.get("coordinate_break").is_some())),
        "{back}"
    );
    let c2 = Combo::from_project(&back, &root()).unwrap();
    assert_eq!(c2.state_edits(&[0]), c.state_edits(&[0]));
    let pj = Project::from_json(&back.to_string()).unwrap();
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

/// 状態ごとの絞りの面（多重構成の STPS）: 状態の set のブロックに stop を書き、読み戻すと同じ。
/// 展開した系では状態ごとに絞りの面が変わる
#[test]
fn state_stop_round_trip() {
    use lensbench_project::{expand, Env, ExpandOpts, Project};
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "float" },
        "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
          { "type": "lens", "id": "L", "source": { "surfaces": [{ "radius": 60, "t": 4, "medium": "F2", "semi": 8 }, { "radius": -60, "semi": 8 }] } },
          { "type": "air", "t": 30 }],
        "states": [{ "name": "A" }, { "name": "B" }] });
    let mut c = Combo::from_project(&v, &root()).unwrap();
    assert_eq!(c.stop_in(Some("A")), c.base_stop());
    let at = Some((c.all()[0].clone(), 1));
    c.set_state_stop("A", at.clone());
    assert_eq!(c.stop_in(Some("A")), at);
    assert_eq!(c.stop_in(Some("B")), c.base_stop());
    let back = c.project();
    assert_eq!(back["states"][0]["set"]["L"]["stop"], json!(1), "{back}");
    let c2 = Combo::from_project(&back, &root()).unwrap();
    assert_eq!(c2.stop_in(Some("A")), c.stop_in(Some("A")));
    let pj = Project::from_json(&back.to_string()).unwrap();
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

/// 硝材置換のテンプレート（glass_template）とマクロの文は組合せを通しても残る（GUI の欄で編めるので落とさない）
#[test]
fn keeps_glass_template_and_macros() {
    let dir = root().join("examples/projects");
    let mut v: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("P8_catalog_two.json")).unwrap())
            .unwrap();
    let g = json!({ "enabled": true, "max": [2.0, 3.0, 100.0, 100.0, 100.0, 100.0],
        "exclude_incomplete": true, "status": [true, false, false, false],
        "check": [true, true, false, false, false, false] });
    v["glass_template"] = g.clone();
    v["macros"] = json!([{ "name": "M1", "source": "SOLVETYPE = 1\n" }]);
    let c = Combo::from_project(&v, &dir).unwrap();
    assert!(c.sys.glass_template.enabled);
    let p = c.project();
    assert_eq!(p["glass_template"], g);
    assert_eq!(p["macros"][0]["source"], "SOLVETYPE = 1\n");
    // 既定のテンプレートは書かない
    v["glass_template"] =
        serde_json::to_value(lensbench_core::system::GlassTemplate::default()).unwrap();
    let c = Combo::from_project(&v, &dir).unwrap();
    assert!(c.sys.glass_template.is_default());
    assert!(c.project().get("glass_template").is_none());
}

/// 型で読み直したプロジェクト（空気・絞りにも空の id、既定の値も書く。serve の場の文書の形）からも同じ組合せになる
#[test]
fn a_typed_round_trip_gives_the_same_combination() {
    let mut c = Combo::default();
    c.insert_plane(0);
    c.insert_plane(1);
    let p = lensbench_project::Project::from_json(&c.project().to_string()).unwrap();
    let v = serde_json::to_value(&p).unwrap();
    let back = Combo::from_project(&v, std::path::Path::new("/")).unwrap();
    assert_eq!(back.project(), c.project());
}

/// 絞りの要素はブロックをそのまま持つ: 欄はブロックの項目を書き、開き直しても同じ要素
#[test]
fn the_stop_element_holds_its_block() {
    let mut c = Combo::default();
    c.insert_plane(0);
    let mut st = lensbench_combo::combo::Pick::new(ElemKind::Stop);
    st.set_semi(4.5);
    c.insert_elem(0, st);
    let v = c.project();
    let b = v["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["type"] == "stop" && b["id"].as_str().is_some_and(|i| !i.is_empty()))
        .unwrap()
        .clone();
    assert_eq!(b["semi"], json!(4.5), "{b}");
    let back = Combo::from_project(&v, Path::new("/")).unwrap();
    assert_eq!(back.elems()[0].kind(), ElemKind::Stop);
    assert_eq!(
        back.elems()[0].raw_block(""),
        json!({ "type": "stop", "semi": 4.5 })
    );
    assert_eq!(back.project(), v);
}

#[test]
fn the_aperture_element_holds_its_block() {
    use lensbench_combo::combo::{ApData, ApShape, Pick};
    let mut c = Combo::default();
    c.insert_plane(0);
    let mut a = Pick::new(ElemKind::Aperture);
    let ap = ApData {
        shape: ApShape::Rect,
        half: [3.0, 1.5],
        ..ApData::DEFAULT
    };
    a.set_ap(ap, 1.0, [0.5, -0.25]);
    a.set_on(false);
    c.insert_elem(0, a);
    let v = c.project();
    let b = v["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["surfaces"][0]["aperture"]["type"] == "rect")
        .unwrap()
        .clone();
    assert_eq!(b["surfaces"][0]["aperture"]["hx"], json!(3.0), "{b}");
    assert_eq!(b["surfaces"][0]["aperture"]["dx"], json!(0.5), "{b}");
    assert_eq!(b["on"], json!(false), "{b}");
    let back = Combo::from_project(&v, Path::new("/")).unwrap();
    let p = &back.elems()[0];
    assert_eq!(p.kind(), ElemKind::Aperture);
    assert!(!p.on());
    assert_eq!(p.ap().shape, ApShape::Rect);
    assert_eq!(p.ap_dec(), [0.5, -0.25]);
    assert_eq!(back.project(), v);
}

/// 鏡の要素はブロックをそのまま持つ: 欄（半径・傾き・往路を戻る・膜）を変えても、欄の無い項目（開口）は残り、
/// 状態の傾きはブロックの id の値になる
#[test]
fn a_mirror_keeps_its_block() {
    use lensbench_combo::combo::{MirrorData, StatePlace};
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
        {"type": "mirror", "id": "M", "fold": [10, 0], "surface": { "radius": -100, "semi": 8, "coating": "AL", "aperture": { "type": "rect", "hx": 6, "hy": 4 } } },
        { "type": "air", "t": 30 }],
        "states": [{ "name": "S", "set": { "M": { "fold": [12, 1] } } }] });
    let mut c = Combo::from_project(&v, Path::new("/")).unwrap();
    let p = c.elem_mut(0);
    assert_eq!(p.kind(), ElemKind::Mirror);
    assert_eq!(
        p.mirror(),
        MirrorData {
            radius: -100.0,
            conic: 0.0,
            back: false
        }
    );
    assert_eq!(p.mirror_tilt(), [10.0, 0.0]);
    assert_eq!(c.place_in(&[0], Some("S")).tilt, [12.0, 1.0, 0.0]);
    let p = c.elem_mut(0);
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
    let b = p.block("M");
    assert_eq!(
        b,
        json!({"type": "mirror", "id": "M", "tilt": [0.0, 3.0, 0.0], "back": true, "surface": { "semi": 8.0, "aperture": { "type": "rect", "hx": 6.0, "hy": 4.0 } } })
    );
    // 状態の傾きは id の値
    let out = c.project();
    // 往路を戻る鏡にしたので、状態の傾きも鏡の傾き（置き方の tilt）
    assert_eq!(
        out["states"][0]["set"]["M"]["tilt"],
        json!([12.0, 1.0, 0.0])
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
    let mut c = Combo::from_project(&v, Path::new("/")).unwrap();
    let p = c.elem_mut(0);
    assert_eq!((p.part_vendor(), p.part_no()), ("V", "PM-1"));
    assert_eq!(p.mirror_semi(), 6.0);
    p.set_mirror_coat("HR");
    p.set_mirror(lensbench_combo::combo::MirrorData {
        radius: -50.0,
        ..p.mirror()
    });
    let b = &c.project()["blocks"][2];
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

/// 自作の玉・平板はブロックをそのまま持つ: 欄（R1・厚さなど）を変えても、面の欄の無い項目は残る。置き方・反転・
/// 前面の絞り・ON/OFF は要素の値
#[test]
fn a_lens_and_a_plate_keep_their_blocks() {
    use lensbench_combo::combo::CustomLens;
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
    let mut c = Combo::from_project(&v, Path::new("/")).unwrap();
    let kinds: Vec<ElemKind> = c.elems().iter().map(|p| p.kind()).collect();
    assert_eq!(kinds, [ElemKind::Lens, ElemKind::Plate, ElemKind::Mirror]);
    let l = c.elem_mut(0);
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
    let p = c.elem_mut(1);
    p.set_custom(&CustomLens {
        t: 5.0,
        ..p.custom()
    });
    assert_eq!(
        p.block("P")["source"]["surfaces"],
        json!([{ "t": 5.0, "medium": "N-BK7", "semi": 6.0 }, { "semi": 6.0 }])
    );
    let out = c.project();
    let d = Combo::from_project(&out, Path::new("/")).unwrap();
    assert!(!d.elems()[2].on() && d.elems()[0].off_air());
}

/// BS の口の最初の空気の id・媒質は口の値で、書き戻すと残る
#[test]
fn a_port_keeps_its_first_air() {
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
        { "type": "splitter", "id": "BS", "form": "ideal", "semi": 10, "ratio": 0.5,
          "ports": { "b": [{ "type": "air", "id": "X", "t": 5, "medium": 1.5 },
                {"type": "mirror", "id": "M", "back": true, "surface": { "semi": 8 } }],
          "c": [{ "type": "air", "t": 7 }], "d": [{ "type": "air", "t": 9 }] } }] });
    let c = Combo::from_project(&v, Path::new("/")).unwrap();
    assert_eq!(
        (
            c.lead_air(&[0], 0).unwrap(),
            c.lead_air_id(&[0], 0),
            c.lead_air_medium(&[0], 0)
        ),
        (5.0, "X", "1.5".to_string())
    );
    let out = c.project();
    let bs = out["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["type"] == "splitter")
        .unwrap();
    assert_eq!(
        bs["ports"]["b"][0],
        json!({ "type": "air", "t": 5.0, "id": "X", "medium": 1.5 })
    );
}

/// ブロックを持つ要素（絞り）の状態の値（semi など）はそのまま持ち、書き戻すと残る。基本と同じ面の上書きを
/// 状態に書いたものも開ける
#[test]
fn a_held_block_keeps_its_state_values() {
    let ap = json!({ "aperture": { "type": "circular", "max": 2.0 } });
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 3 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "id": "S", "semi": 2, "surface_edits": [{ "surface": 0, "set": ap }] },
        { "type": "air", "t": 10 }],
        "states": [
          { "name": "A", "set": { "S": { "semi": 1.5, "surface_edits": [{ "surface": 0, "set": ap }] } } },
          { "name": "B", "set": { "S": { "semi": 1.0 } } }] });
    let c = Combo::from_project(&v, Path::new("/")).unwrap();
    let p = &c.elems()[0];
    assert_eq!(p.kind(), ElemKind::Stop);
    assert_eq!(c.state_item("A", "S", "semi"), Some(&json!(1.5)));
    assert_eq!(c.state_item("B", "S", "semi"), Some(&json!(1.0)));
    let out = c.project();
    assert_eq!(out["states"][0]["set"]["S"]["semi"], json!(1.5), "{out}");
    assert_eq!(out["states"][1]["set"]["S"]["semi"], json!(1.0), "{out}");
    let mut d = c.clone();
    d.remove_state("B");
    assert!(!d.has_state("B"));
}

/// BS の口の最初の空気（id のあるもの）の状態の厚さは口の値で、書き戻すと残る
#[test]
fn a_port_air_keeps_its_state_thickness() {
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
        { "type": "splitter", "id": "BS", "form": "ideal", "semi": 10, "ratio": 0.5,
          "ports": { "b": [{ "type": "air", "id": "X", "t": 5 },
                {"type": "mirror", "id": "M", "back": true, "surface": { "semi": 8 } }],
          "c": [{ "type": "air", "t": 7 }], "d": [{ "type": "air", "t": 9 }] } }],
        "states": [{ "name": "A", "set": { "X": { "t": 6.5 } } }] });
    let c = Combo::from_project(&v, Path::new("/")).unwrap();
    assert_eq!(c.lead_state_air(&[0], 0, "A"), Some(6.5));
    let out = c.project();
    assert_eq!(out["states"][0]["set"]["X"], json!({ "t": 6.5 }), "{out}");
}

/// 開口は種類と値の組で、前の絞りの径は EPD なら入射瞳径、ほかの種類なら別に持つ。種類を替えても前の絞りの径は残る
#[test]
fn aperture_and_lead_stop_diameter() {
    use lensbench_combo::sysset::ApertureKind;
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "fnum", "value": 4 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "semi": 3 }, { "type": "air", "t": 10 },
        { "type": "surfaces", "id": "S", "surfaces": [{ "t": 0 }] }] });
    let mut c = Combo::from_project(&v, Path::new("/")).unwrap();
    assert!(c.lead_stop());
    assert_eq!(
        (c.sys.aperture.kind, c.sys.aperture.value, c.lead_semi()),
        (ApertureKind::FNum, 4.0, 3.0)
    );
    let out = c.project();
    assert_eq!(out["blocks"][0]["semi"], 3.0, "{out}");
    assert_eq!(out["aperture"], json!({ "type": "fnum", "value": 4.0 }));
    // EPD にすると入射瞳径は前の絞りの径、前の絞りは入射瞳径に従う
    c.set_aperture_kind(ApertureKind::Epd);
    assert_eq!((c.sys.aperture.value, c.lead_semi()), (6.0, 3.0));
    c.set_lead_dia(8.0);
    assert_eq!((c.sys.aperture.value, c.lead_semi()), (8.0, 4.0));
    // EPD から替えても前の絞りの径は入射瞳径のまま
    c.set_aperture_kind(ApertureKind::Na);
    assert_eq!((c.sys.aperture.value, c.lead_semi()), (0.1, 4.0));
    c.set_aperture_kind(ApertureKind::Float);
    let out = c.project();
    assert_eq!(out["aperture"], json!({ "type": "float" }), "{out}");
    assert_eq!(out["blocks"][0]["semi"], 4.0, "{out}");
}

/// 厚さ 0 の面 1 つに開口があっても、曲率・ガラスなどがあれば開口の要素にしない（ほかの欄を編集できるように）
#[test]
fn an_aperture_on_a_curved_face_stays_a_surface_list() {
    let blocks = |extra: serde_json::Value| {
        let mut sf =
            serde_json::json!({ "t": 0, "aperture": { "type": "circular", "max": 3 }, "semi": 3 });
        for (k, v) in extra.as_object().unwrap() {
            sf[k] = v.clone();
        }
        serde_json::json!({
            "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 4},
            "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
                { "type": "surfaces", "id": "S1", "surfaces": [sf] }, { "type": "air", "t": 10 }]
        })
    };
    let kind = |v| {
        Combo::from_project(&v, std::path::Path::new("."))
            .unwrap()
            .elems()[0]
            .kind()
    };
    assert_eq!(kind(blocks(serde_json::json!({}))), ElemKind::Aperture);
    assert_ne!(
        kind(blocks(serde_json::json!({ "radius": 50 }))),
        ElemKind::Aperture
    );
    assert_ne!(
        kind(blocks(serde_json::json!({ "coating": "AR" }))),
        ElemKind::Aperture
    );
}

/// 系の値は型つきのプロジェクト（`Combo::sys`）で持つ: 前の絞りの径・波長の重み・視野の正規化・環境が往復し、
/// 開口を EPD にした組合せは開き直したものと等しい（EPD では使わない前の絞りの半径を持ち越さない）
#[test]
fn system_values_are_held_as_a_project() {
    let v = json!({
        "wavelengths": [{"um": 0.55, "weight": 2.0}, {"um": 0.65}],
        "aperture": {"type": "float", "value": 0},
        "fields": {"type": "angle", "points": [[0, 0], [0, 3]], "norm": "rect"},
        "environment": {"temperature_c": 25.0},
        "blocks": [{"type": "stop", "semi": 3}, {"type": "air", "t": 5},
            {"type": "surfaces", "surfaces": [{"radius": 50, "t": 3, "medium": "N-BK7"}, {"t": 40}]}]
    });
    let mut c = Combo::from_project(&v, Path::new(".")).unwrap();
    assert_eq!(c.lead_semi(), 3.0);
    assert_eq!(c.sys.wavelengths[0].weight, 2.0);
    assert_eq!(c.sys.environment.temperature_c, 25.0);
    let p = c.project();
    assert_eq!(p["wavelengths"][0]["weight"], 2.0);
    assert_eq!(p["fields"]["norm"], "rect");
    assert_eq!(p["environment"]["temperature_c"], 25.0);
    c.set_aperture_kind(lensbench_combo::sysset::ApertureKind::Epd);
    assert_eq!(c.sys.aperture.value, 6.0);
    // 開き直すと id の無い要素は付けた id を持つ（GUI の文書と同じく固めて比べる）
    c.freeze_ids();
    let back = Combo::from_project(&c.project(), Path::new(".")).unwrap();
    assert!(back == c, "{:?} / {:?}", back.stop_semi(), c.stop_semi());
}

/// 機構部品はプロジェクトの形のまま持つ: 壁の反射率・散乱も組合せで開いて書き戻す（前は持てずブロックのまま開いた）
#[test]
fn mechanics_keep_their_wall_values() {
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
            { "type": "lens", "id": "L1", "source": { "surfaces": [
                { "radius": 20, "t": 3, "medium": "N-BK7" }, { "radius": -20 }] } },
            { "type": "air", "t": 20 }],
        "mechanics": [{ "name": "tube", "source": { "user": { "path": "parts.json", "item": "TUBE" } },
            "on": { "block": "L1", "surface": 1 }, "offset": [0, 0, 1.5], "tilt": [0, 0, 0],
            "holds": ["L1"], "reflectance": 0.04 }] });
    let c = Combo::from_project(&v, &root()).unwrap();
    assert_eq!(c.sys.mechanics.len(), 1);
    let m = &c.project()["mechanics"][0];
    assert_eq!(m["reflectance"], json!(0.04), "{m}");
    assert_eq!(m["on"], json!({ "block": "L1", "surface": 1 }), "{m}");
}

/// 空気のブロックの媒質は型のまま持つ（屈折率分布の媒質も、欄の文字 "GRIN" に落とさず書き戻す）
#[test]
fn an_air_keeps_a_grin_medium() {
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
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 5 },
            { "type": "lens", "id": "L1", "source": { "surfaces": [
                { "radius": 20, "t": 3, "medium": "N-BK7" }, { "radius": -20 }] } },
            { "type": "air", "id": "G", "t": 4, "medium": medium }] });
    let mut c = Combo::from_project(&v, &root()).unwrap();
    let last = c.elems().len() - 1;
    assert_eq!(c.air_medium_at(&[last]), "GRIN");
    // 欄の文字を変えずに書き戻しても屈折率分布のまま
    c.set_air_medium_at(&[last], "GRIN");
    let out = c.project();
    let air = out["blocks"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (&air["id"], &air["medium"]),
        (&json!("G"), &medium),
        "{air}"
    );
    // 欄で変えれば変えた媒質に
    c.set_air_medium_at(&[last], "1.5");
    let out = c.project();
    assert_eq!(
        out["blocks"].as_array().unwrap().last().unwrap()["medium"],
        json!(1.5)
    );
}

/// 前の絞り（id の無い絞り）と、その後の空気・先頭の空気はブロックの型のまま持つ（絞りの開口の形・媒質も書き戻す）
#[test]
fn the_lead_stop_and_airs_keep_their_values() {
    let lens = json!({ "type": "lens", "id": "L1", "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7" }, { "radius": -20 }] } });
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "fnum", "value": 8 },
        "blocks": [{ "type": "stop", "semi": 2, "aperture": { "type": "rect", "hx": 1, "hy": 2 } },
            { "type": "air", "t": 5, "medium": 1.33 }, lens, { "type": "air", "t": 20 }] });
    let mut c = Combo::from_project(&v, &root()).unwrap();
    assert_eq!((c.stop_semi(), c.stop_gap()), (2.0, 5.0));
    *c.stop_gap_mut() = 6.0;
    let out = c.project();
    assert_eq!(
        out["blocks"][0],
        json!({ "type": "stop", "semi": 2.0, "aperture": { "type": "rect", "hx": 1.0, "hy": 2.0 } })
    );
    assert_eq!(
        out["blocks"][1],
        json!({ "type": "air", "t": 6.0, "medium": 1.33 })
    );
    // 絞りを要素にしても開口の形・空気の媒質は残る
    let mut e = c.clone();
    assert_eq!(e.make_stop_element(), Some(0));
    let out = e.project();
    assert_eq!(
        out["blocks"][0]["aperture"],
        json!({ "type": "rect", "hx": 1.0, "hy": 2.0 })
    );
    assert_eq!(
        out["blocks"][1],
        json!({ "type": "air", "t": 6.0, "medium": 1.33 })
    );
    // 絞りの要素がある系の先頭の空気
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "fnum", "value": 8 },
        "blocks": [{ "type": "air", "t": 4, "medium": "WATER" }, lens,
            { "type": "air", "t": 2 }, { "type": "stop", "id": "STO", "semi": 2 },
            { "type": "air", "t": 20 }] });
    let mut c = Combo::from_project(&v, &root()).unwrap();
    assert_eq!(c.front_air(), Some(4.0));
    c.set_front_air(Some(4.5));
    assert_eq!(
        c.project()["blocks"][0],
        json!({ "type": "air", "t": 4.5, "medium": "WATER" })
    );
}

/// 最後の検出器のブロックは組合せの検出器（ブロックの型のまま）で、書き戻すと同じ項目
#[test]
fn a_detector_block_is_the_combo_detector() {
    lensbench_project::detectors::register(lensbench_project::detectors::DetectorKind {
        name: "combo_test_det",
        doc: "",
        check: |_| Ok(()),
        schema: None,
    })
    .unwrap();
    let det = json!({ "type": "combo_test_det", "mla": { "pitch": 0.3 }, "bits": 12 });
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 5 },
            { "type": "lens", "id": "L1", "source": { "surfaces": [
                { "radius": 20, "t": 3, "medium": "N-BK7" }, { "radius": -20 }] } },
            { "type": "air", "t": 20 }, det] });
    let c = Combo::from_project(&v, &root()).unwrap();
    assert_eq!(c.elems().len(), 1);
    assert_eq!(
        c.detector.as_ref().map(|d| d.kind.as_str()),
        Some("combo_test_det")
    );
    let out = c.project();
    let blocks = out["blocks"].as_array().unwrap();
    assert_eq!(blocks.last().unwrap(), &det);
    assert_eq!(
        blocks[blocks.len() - 2],
        json!({ "type": "air", "t": 20.0 })
    );
}

/// 仕上げは要素の面・機構部品にあるまま持ち、一覧で消すと機構部品の反射率も消える（一覧を別に持っていた頃は残った）
#[test]
fn finishes_live_in_the_blocks_and_mechanics() {
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
            { "type": "lens", "id": "L1", "source": { "surfaces": [
                { "radius": 20, "t": 3, "medium": "N-BK7", "scatter": { "model": "lambert", "fraction": 0.02 } },
                { "radius": -20 }] } },
            { "type": "air", "t": 20 }],
        "mechanics": [{ "name": "tube", "source": { "user": { "path": "parts.json", "item": "TUBE" } },
            "on": { "block": "L1" }, "offset": [0, 0, 1.5], "tilt": [0, 0, 0],
            "holds": ["L1"], "reflectance": 0.04 }] });
    let mut c = Combo::from_project(&v, &root()).unwrap();
    assert_eq!(c.finishes().len(), 2, "{:?}", c.finishes());
    // 機構部品の仕上げだけ残す
    let keep: Vec<Value> = c
        .finishes()
        .into_iter()
        .filter(|f| f.get("mech").is_some())
        .collect();
    assert!(c.set_finishes(keep).is_empty());
    let out = c.project();
    assert!(
        out["blocks"][2]["source"]["surfaces"][0]
            .get("scatter")
            .is_none(),
        "{out}"
    );
    assert_eq!(out["mechanics"][0]["reflectance"], json!(0.04));
    assert!(c.set_finishes(Vec::new()).is_empty());
    assert!(c.project()["mechanics"][0].get("reflectance").is_none());
    assert!(c.finishes().is_empty());
}

/// その場で書いた寸法の機構部品も開き、そのまま書き戻す（品はその寸法）
#[test]
fn an_inline_mech_opens_and_is_kept() {
    use lensbench_combo::combo::MechExt;
    let mech = json!({ "bores": [{ "z0": 0.0, "z1": 5.0, "diameter": 13.0 }],
        "length": 5.0, "outer_diameter": 16.0 });
    let v = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 3 },
            { "type": "lens", "id": "L1", "source": { "surfaces": [
                { "radius": 30, "t": 4, "medium": "N-BK7", "semi": 6 }, { "radius": -40, "semi": 6 }] } },
            { "type": "air", "t": 10 }],
        "mechanics": [{ "name": "M", "mech": mech, "on": { "block": "L1" }, "holds": ["L1"] }] });
    let c = Combo::from_project(&v, &root()).unwrap();
    assert_eq!(c.project()["mechanics"][0]["mech"], mech);
    let m = &c.sys.mechanics[0];
    assert_eq!(m.lookup().unwrap().mech().map(|s| s.length), Some(5.0));
    // 品に替えると寸法は外れる
    let mut m = m.clone();
    m.set_part("", "parts.json", "TUBE");
    assert!(m.mech.is_none());
}

/// 部品表の利用者の欄（プロジェクトの `parts`）は組合せを通っても残る（GUI で開いて保存しても消えない）
#[test]
fn keeps_parts_list_user_columns() {
    let dir = root().join("examples/projects");
    let mut v: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("P10_catalog_four.json")).unwrap())
            .unwrap();
    let parts = json!([
        {"vendor": "LB", "part": "ACH-45", "price": 120.0, "currency": "USD", "lead_time": "2 weeks"},
        {"at": "BCX-50", "note": "spare"}
    ]);
    v["parts"] = parts.clone();
    let c = Combo::from_project(&v, &dir).unwrap();
    assert_eq!(c.project()["parts"], parts);
}
