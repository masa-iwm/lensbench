//! serve の場の文書（`doc_get`・`doc_set`・`doc_edit`）: 場の文書は読み込んだプロジェクトに、その後の変更を書き戻した
//! もの。文書を置く・操作で変えると作業のファイルに書いて読み直し、元に戻す段に積む

use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn call(sv: &Session, m: &str, p: Value) -> Value {
    sv.call(m, &p, None)
        .unwrap_or_else(|e| panic!("{m}: {}", e.message))
}

fn path(f: &str) -> String {
    Path::new(ROOT).join(f).display().to_string()
}

/// 絞り・間隔・玉 1 枚・間隔のプロジェクト
fn sample() -> Value {
    json!({
        "name": "doc",
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{ "um": 0.5875618 }],
        "aperture": { "type": "epd", "value": 8 },
        "fields": { "type": "angle", "points": [[0, 0], [0, 3]] },
        "blocks": [
            { "type": "stop", "semi": 4 },
            { "type": "air", "t": 20 },
            { "type": "lens", "id": "L", "source": { "surfaces": [
                { "radius": 40, "t": 4, "medium": "N-BK7", "semi": 6 },
                { "radius": -60, "semi": 6 }] } },
            { "type": "air", "t": 60 }
        ]
    })
}

fn doc(sv: &Session) -> Value {
    call(sv, "doc_get", json!({}))["project"].clone()
}

/// 絞り（面 1）の後の間隔
fn gap(sv: &Session) -> f64 {
    call(sv, "get", json!({ "param": "1.t" }))["value"]
        .as_f64()
        .unwrap()
}

#[test]
fn doc_is_the_loaded_project_with_its_changes() {
    let sv = Session::new();
    assert_eq!(doc(&sv), Value::Null);
    // 文書が無ければ doc_edit は誤り
    assert!(sv.call("doc_edit", &json!({ "ops": [] }), None).is_err());
    // .zmx を読んだ場には文書が無い
    call(
        &sv,
        "load",
        json!({ "file": path("tests/refs/A0/system.zmx"), "glass_dirs": [path("tests/glass")] }),
    );
    assert_eq!(doc(&sv), Value::Null);
    let r0 = sv.rev();
    let v = call(
        &sv,
        "doc_set",
        json!({ "project": sample(), "glass_dirs": [path("tests/glass")] }),
    );
    assert!(v["surfaces"].as_u64().unwrap() >= 4, "{v}");
    assert!(sv.rev() > r0);
    assert_eq!(doc(&sv)["blocks"][2]["id"], "L");
    assert_eq!(gap(&sv), 20.0);
    // 操作: 絞りの後の空気・玉の項目
    let r1 = sv.rev();
    call(
        &sv,
        "doc_edit",
        json!({ "ops": [
            { "op": "set_air", "fields": { "t": 25.0 } },
            { "op": "set_block", "block": "L", "fields": { "decenter": [0.1, 0.0] } },
        ] }),
    );
    assert!(sv.rev() > r1);
    assert_eq!(doc(&sv)["blocks"][1]["t"], json!(25.0));
    assert_eq!(doc(&sv)["blocks"][2]["decenter"], json!([0.1, 0.0]));
    assert_eq!(gap(&sv), 25.0);
    // 同じ値への操作は読み直さない
    let r2 = sv.rev();
    let v = call(
        &sv,
        "doc_edit",
        json!({ "ops": [{ "op": "set_air", "fields": { "t": 25.0 } }] }),
    );
    assert_eq!(v["changed"], json!(false));
    assert_eq!(sv.rev(), r2);
    // 無いブロック・読めない値・知らない操作は誤りで、何も変えない
    for ops in [
        json!([{ "op": "set_block", "block": "nope", "fields": { "decenter": [0, 0] } }]),
        json!([{ "op": "set_block", "block": "L", "fields": { "decenter": "x" } }]),
        json!([{ "op": "set_block", "block": "L", "fields": { "type": "mirror" } }]),
        json!([{ "op": "set_air", "fields": { "t": 1.0 } }, { "op": "remove_block", "block": "nope" }]),
        json!([{ "op": "rename" }]),
    ] {
        assert!(
            sv.call("doc_edit", &json!({ "ops": ops }), None).is_err(),
            "{ops}"
        );
        assert_eq!(sv.rev(), r2);
    }
    assert_eq!(gap(&sv), 25.0);
    // 足す・消す
    call(
        &sv,
        "doc_edit",
        json!({ "ops": [
            { "op": "insert_block", "after": "L", "block": { "type": "lens", "id": "L2", "source": { "surfaces": [
                { "radius": 50, "t": 3, "medium": "N-BK7", "semi": 6 }, { "radius": -50, "semi": 6 }] } } },
            { "op": "set_air", "after": "L", "fields": { "t": 2.0 } },
        ] }),
    );
    let ids = |sv: &Session| -> Vec<Value> {
        doc(sv)["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["id"].clone())
            .collect()
    };
    assert!(ids(&sv).contains(&json!("L2")), "{}", doc(&sv));
    let e = sv
        .call(
            "doc_edit",
            &json!({ "ops": [{ "op": "insert_block", "block": { "type": "air", "id": "L2", "t": 1 } }] }),
            None,
        )
        .unwrap_err();
    assert!(e.message.contains("already used"), "{}", e.message);
    call(
        &sv,
        "doc_edit",
        json!({ "ops": [{ "op": "remove_block", "block": "L2" }] }),
    );
    assert!(!ids(&sv).contains(&json!("L2")));
    // 系の値
    call(
        &sv,
        "doc_edit",
        json!({ "ops": [{ "op": "set_project", "fields": { "name": "renamed" } }] }),
    );
    assert_eq!(doc(&sv)["name"], "renamed");
    // 元に戻すと文書も戻り（返事に文書）、やり直すと進む
    let u = call(&sv, "undo", json!({}));
    assert_eq!(u["project"]["name"], "doc", "{u}");
    call(&sv, "undo", json!({}));
    assert!(ids(&sv).contains(&json!("L2")));
    call(&sv, "redo", json!({}));
    assert!(!ids(&sv).contains(&json!("L2")));
    // 読み直しは今の段の文書を読む（段を戻した後でも）
    call(&sv, "undo", json!({}));
    call(&sv, "reload", json!({ "history": "keep" }));
    assert!(ids(&sv).contains(&json!("L2")));
    // set・edit の面の値は文書に書き戻る（絞りの後の間隔）
    call(&sv, "set", json!({ "values": { "1.t": 30.0 } }));
    assert_eq!(
        doc(&sv)["blocks"][1]["t"],
        json!(30.0),
        "{}",
        call(&sv, "doc_get", json!({}))["notes"]
    );
    // 書き戻した文書に操作を当てる
    call(
        &sv,
        "doc_edit",
        json!({ "ops": [{ "op": "set_block", "block": "L", "fields": { "decenter": [0.2, 0.0] } }] }),
    );
    assert_eq!(gap(&sv), 30.0);
    assert_eq!(doc(&sv)["blocks"][2]["decenter"], json!([0.2, 0.0]));
    // 書き戻せない変更（波長）の後は doc_get の notes に出し、doc_edit は誤り
    call(&sv, "set", json!({ "values": { "wave1": 0.6 } }));
    let g = call(&sv, "doc_get", json!({}));
    assert!(!g["notes"].as_array().unwrap().is_empty(), "{g}");
    let e = sv
        .call(
            "doc_edit",
            &json!({ "ops": [{ "op": "set_air", "fields": { "t": 1.0 } }] }),
            None,
        )
        .unwrap_err();
    assert!(e.message.contains("save or undo"), "{}", e.message);
}

/// 群の反転: 大きさ（`sizes`）を渡さなければ場の側で測る
#[test]
fn doc_edit_reverses_a_group() {
    let sv = Session::new();
    let set = json!({ "project": sample(), "glass_dirs": [path("tests/glass")] });
    call(&sv, "doc_set", set);
    let group = json!({ "op": "group", "first": "L", "last": "L", "group": "G" });
    let edit = json!({ "op": "set_block", "block": "L", "fields": { "tilt": [2, 0, 0],
        "surface_edits": [{ "surface": 0, "set": { "conic": -1.0 } }] } });
    let turn = json!({ "op": "reverse_group", "group": "G" });
    call(&sv, "doc_edit", json!({ "ops": [group, edit, turn] }));
    let g = doc(&sv)["blocks"][2].clone();
    let l = (g["blocks"].as_array().unwrap().iter()).find(|b| b["id"] == "L");
    let l = l.unwrap();
    assert_eq!(l["reversed"], true);
    assert_eq!(l["tilt"][0], -2.0);
    assert_eq!(l["surface_edits"][0]["surface"], 1);
    let bad = json!({ "ops": [{ "op": "reverse_group", "group": "L" }] });
    assert!(sv.call("doc_edit", &bad, None).is_err());
}

/// 要素を消すと、その要素に置いた機構部品も消え、返事の `notes` に名前が出る
#[test]
fn doc_edit_names_the_mechanical_parts_it_removes() {
    let sv = Session::new();
    let tube = json!({ "outer_diameter": 30, "length": 4 });
    let mut p = sample();
    p["mechanics"] = json!([
        { "name": "tube", "mech": tube, "on": { "block": "L", "surface": 1 } },
        { "name": "front", "mech": tube },
    ]);
    let set = json!({ "project": p, "glass_dirs": [path("tests/glass")] });
    call(&sv, "doc_set", set);
    let ops = json!([{ "op": "remove_block", "block": "L", "air": true }]);
    let v = call(&sv, "doc_edit", json!({ "ops": ops }));
    let notes = v["notes"].to_string();
    assert!(notes.contains("tube") && !notes.contains("front"), "{v}");
    let left = doc(&sv)["mechanics"].clone();
    assert_eq!(left.as_array().unwrap().len(), 1, "{left}");
    assert_eq!(left[0]["name"], "front");
}

/// 読み込んだプロジェクトの相対パス（機構部品のカタログ）は、doc_edit の後も元のフォルダから
#[test]
fn doc_edit_keeps_relative_paths_of_the_loaded_file() {
    let sv = Session::new();
    call(
        &sv,
        "load",
        json!({ "file": path("examples/projects/P19_tube_cage.json"), "glass_dirs": [path("tests/glass")] }),
    );
    let d = doc(&sv);
    assert_eq!(
        d["mechanics"][0]["source"]["user"]["path"],
        "../lenses/LBP/parts.json"
    );
    call(
        &sv,
        "doc_edit",
        json!({ "ops": [{ "op": "set_air", "after": "L1", "fields": { "t": 45.0 } }] }),
    );
    let d = doc(&sv);
    assert!(
        Path::new(
            d["mechanics"][0]["source"]["user"]["path"]
                .as_str()
                .unwrap()
        )
        .is_absolute(),
        "{d}"
    );
    assert_eq!(d["blocks"][3]["t"], json!(45.0));
}

#[test]
fn doc_set_checks_its_input() {
    let sv = Session::new();
    let e = sv.call("doc_set", &json!({}), None).unwrap_err();
    assert_eq!(e.code, -32602);
    let e = sv
        .call("doc_set", &json!({ "project": { "blocks": 3 } }), None)
        .unwrap_err();
    assert_eq!(e.code, -32602, "{}", e.message);
    let e = sv
        .call("doc_edit", &json!({ "ops": [{ "op": "nope" }] }), None)
        .unwrap_err();
    assert_eq!(e.code, -32602, "{}", e.message);
    // ファイルを読み書きしない場（--allow-remote）では使えない
    let sv = Session::with_files(lensbench_engine::Files::Deny);
    let e = sv
        .call("doc_set", &json!({ "project": sample() }), None)
        .unwrap_err();
    assert!(e.message.contains("--allow-remote"), "{}", e.message);
}

/// --root の場では、文書の中のパス（.zmx の玉など）も root の下だけ（外なら読まずに誤り）
#[test]
fn doc_paths_stay_under_root() {
    let canon = |f: &str| Path::new(&path(f)).canonicalize().unwrap();
    let mut p = sample();
    p["blocks"][2] = json!({ "type": "lens", "id": "Z", "source": { "file": {
        "path": canon("examples/lenses/LB/BCX-50.zmx").display().to_string() } } });
    let glass = json!([canon("tests/glass").display().to_string()]);
    // root の下なら読める
    let sv = under(canon("."));
    let v = call(&sv, "doc_set", json!({ "project": p, "glass_dirs": glass }));
    assert!(v["surfaces"].as_u64().unwrap() >= 4, "{v}");
    // root の外の .zmx は読まない。作業のファイルのパスは誤りの文に出さない
    let sv = under(canon("tests/glass"));
    let e = sv
        .call(
            "doc_set",
            &json!({ "project": p, "glass_dirs": glass }),
            None,
        )
        .unwrap_err();
    assert!(e.message.contains("outside --root"), "{}", e.message);
    assert!(!e.message.contains("doc-"), "{}", e.message);
    // 置いた文書を変えて外を指すのも同じ
    call(
        &sv,
        "doc_set",
        json!({ "project": sample(), "glass_dirs": glass }),
    );
    let r = sv.rev();
    let e = sv
        .call(
            "doc_edit",
            &json!({ "ops": [{ "op": "remove_block", "block": "L" },
                             { "op": "insert_block", "block": p["blocks"][2] }] }),
            None,
        )
        .unwrap_err();
    assert!(e.message.contains("outside --root"), "{}", e.message);
    assert_eq!(sv.rev(), r);
}

/// root の下だけを読み書きする場
fn under(root: PathBuf) -> Session {
    Session::with_files(lensbench_engine::Files::Root {
        dir: root,
        remote: false,
    })
}

/// 場の root のフォルダ `<一時>/root` と、その隣の外のファイル `<一時>/secret.zmx`
fn root_and_outside(name: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lb-root-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("root/glass")).unwrap();
    let dir = dir.canonicalize().unwrap();
    std::fs::copy(
        path("examples/lenses/LB/BCX-50.zmx"),
        dir.join("secret.zmx"),
    )
    .unwrap();
    for g in ["OHARA.AGF", "SCHOTT.AGF"] {
        let from = Path::new(&path("tests/glass")).join(g);
        std::fs::copy(from, dir.join("root/glass").join(g)).unwrap();
    }
    (dir.join("root"), dir.join("secret.zmx"))
}

/// [`sample`] の玉を .zmx のファイル f からに
fn sample_with_file(f: &str) -> Value {
    let mut p = sample();
    p["blocks"][2] = json!({ "type": "lens", "id": "Z", "source": { "file": { "path": f } } });
    p
}

/// --root の場では、読み込むファイルの中のパスも root の下だけ（load・preview・reload。絶対パスでも `..` でも
/// シンボリックリンクでも）
#[test]
fn loaded_files_stay_under_root() {
    let (root, secret) = root_and_outside("load");
    let glass = json!([root.join("glass").display().to_string()]);
    let sv = under(root.clone());
    let outside = |r: Result<Value, lensbench_engine::CallError>| {
        let e = r.unwrap_err();
        assert!(e.message.contains("outside --root"), "{}", e.message);
    };
    let refs = [secret.display().to_string(), "../secret.zmx".to_string()];
    #[cfg(unix)]
    let link = {
        std::os::unix::fs::symlink(&secret, root.join("link.zmx")).unwrap();
        Some("link.zmx".to_string())
    };
    #[cfg(not(unix))]
    let link = None;
    for f in refs.iter().chain(&link) {
        std::fs::write(root.join("p.json"), sample_with_file(f).to_string()).unwrap();
        let load = json!({ "file": "p.json", "glass_dirs": glass });
        outside(sv.call("load", &load, None));
        outside(sv.preview_layout(&load, &json!({})));
    }
    // 読んだ後で書き換えたファイルを読み直すとき
    std::fs::copy(&secret, root.join("in.zmx")).unwrap();
    std::fs::write(root.join("p.json"), sample_with_file("in.zmx").to_string()).unwrap();
    let load = json!({ "file": "p.json", "glass_dirs": glass });
    call(&sv, "load", load.clone());
    sv.preview_layout(&load, &json!({})).unwrap();
    call(&sv, "reload", json!({}));
    std::fs::write(root.join("p.json"), sample_with_file(&refs[0]).to_string()).unwrap();
    outside(sv.call("reload", &json!({}), None));
    // 無いファイルは「無い」（外と言わない）
    std::fs::write(root.join("p.json"), sample_with_file("no.zmx").to_string()).unwrap();
    let e = sv.call("load", &load, None).unwrap_err();
    assert!(!e.message.contains("outside --root"), "{}", e.message);
    // 保存（新しいファイル）は root の下にできる
    std::fs::write(root.join("p.json"), sample_with_file("in.zmx").to_string()).unwrap();
    call(&sv, "load", load);
    call(&sv, "write", json!({ "path": "new.zmx" }));
    call(&sv, "save_project", json!({ "path": "new.json" }));
    assert!(root.join("new.zmx").is_file() && root.join("new.json").is_file());
    std::fs::remove_dir_all(root.parent().unwrap()).ok();
}

/// --root の場では、選んでいない状態の中のパスも、その状態を読むとき（文書を置いた後の解析）に確かめる
#[test]
fn other_states_stay_under_root() {
    let (root, secret) = root_and_outside("state");
    let glass = json!([root.join("glass").display().to_string()]);
    let set = |sv: &Session, f: &Path| {
        let mut p = sample();
        p["states"] =
            json!([{ "name": "S", "set": { "L": { "source": { "file": { "path": f } } } } }]);
        p["beams"] = json!([{ "name": "a" }, { "name": "b", "state": "S" }]);
        call(sv, "doc_set", json!({ "project": p, "glass_dirs": glass }));
    };
    std::fs::copy(&secret, root.join("in.zmx")).unwrap();
    // 光束ごとの状態の系を読む解析
    let beams = json!({ "cmd": "beams" });
    let sv = under(root.clone());
    set(&sv, &root.join("in.zmx"));
    call(&sv, "analyze", beams.clone());
    set(&sv, &secret);
    let e = sv.call("analyze", &beams, None).unwrap_err();
    assert!(e.message.contains("outside --root"), "{}", e.message);
    std::fs::remove_dir_all(root.parent().unwrap()).ok();
}

/// 起動の引数で与えた系は root の外でも読め、その読み方で読み直せる（中のパスも、別の腕も）
#[test]
fn the_startup_file_may_be_outside_root() {
    let (root, secret) = root_and_outside("startup");
    let dir = root.parent().unwrap();
    std::fs::rename(root.join("glass"), dir.join("glass")).unwrap();
    std::fs::write(
        dir.join("p.json"),
        sample_with_file("secret.zmx").to_string(),
    )
    .unwrap();
    let sv = under(root.clone());
    let spec = lensbench_engine::load::SysSpec {
        file: dir.join("p.json"),
        glass_dir: vec![dir.join("glass")],
        cfg: 1,
        ..Default::default()
    };
    sv.open(spec, None).unwrap();
    call(&sv, "analyze", json!({ "cmd": "spot" }));
    call(&sv, "reload", json!({}));
    // 起動の引数のガラスのフォルダは、置き換えた文書でも使える（文書が指す別の外のファイルは読まない）
    call(&sv, "doc_set", json!({ "project": sample() }));
    std::fs::copy(&secret, dir.join("other.zmx")).unwrap();
    let e = sv
        .call(
            "doc_set",
            &json!({ "project": sample_with_file(&dir.join("other.zmx").display().to_string()) }),
            None,
        )
        .unwrap_err();
    assert!(e.message.contains("outside --root"), "{}", e.message);
    std::fs::remove_dir_all(dir).ok();
}

/// 要求のファイルを限る場（--root・--allow-remote だけ）で、起動の引数の系（root の外）の計算の間も、読むのは与えた系の
/// 物だけ: 選んでいない状態の .zmx と膜ファイルは読め、edit で外のパス（膜ファイル・機構部品の STEP）は入れられない
#[test]
fn requests_can_not_reach_files_through_the_startup_file() {
    use lensbench_engine::Files;
    let (root, secret) = root_and_outside("given");
    let dir = root.parent().unwrap();
    std::fs::copy(&secret, dir.join("other.zmx")).unwrap();
    std::fs::write(dir.join("own.dat"), "! own\n").unwrap();
    std::fs::write(dir.join("hidden.dat"), "! hidden\n").unwrap();
    std::fs::write(dir.join("hidden.step"), "ISO-10303-21;\n").unwrap();
    let mut p = sample();
    p["coating_file"] = json!("own.dat");
    p["states"] = json!([{ "name": "S",
        "set": { "L": { "source": { "file": { "path": "other.zmx" } } } } }]);
    p["beams"] = json!([{ "name": "a" }, { "name": "b", "state": "S" }]);
    p["blocks"][1]["id"] = json!("gap");
    p["motions"] = json!([{ "name": "push", "role": "zoom", "axis": "efl", "at": [40.0, 50.0], "values": { "gap.t": [20.0, 25.0] } }]);
    std::fs::write(dir.join("p.json"), p.to_string()).unwrap();
    let limited = Files::Root {
        dir: root.clone(),
        remote: true,
    };
    for (files, why) in [(limited, "outside --root"), (Files::Deny, "--allow-remote")] {
        let sv = Session::with_files(files);
        let spec = lensbench_engine::load::SysSpec {
            file: dir.join("p.json"),
            glass_dir: vec![root.join("glass")],
            cfg: 1,
            ..Default::default()
        };
        sv.open(spec, None).unwrap();
        let check = || {
            call(&sv, "analyze", json!({ "cmd": "beams" }));
            call(&sv, "analyze", json!({ "cmd": "coatings" }));
            // 位置を当てた系は、与えたファイルを読み直して作る
            call(&sv, "motion_at", json!({ "at": { "push": 45.0 } }));
            call(&sv, "analyze", json!({ "cmd": "beams" }));
            call(&sv, "motion_at", json!({ "at": {} }));
        };
        check();
        let part = |step: &Path| {
            json!({ "name": "M", "surface": 1, "step": step,
                "bores": [{ "z0": 0.0, "z1": 5.0, "radius": 10.0 }] })
        };
        for op in [
            json!({ "op": "set_system_data", "data": { "coating_file": dir.join("hidden.dat") } }),
            json!({ "op": "add_mech", "part": part(&dir.join("hidden.step")) }),
        ] {
            let e = sv.call("edit", &json!({ "ops": [op] }), None).unwrap_err();
            assert!(e.message.contains(why), "{}", e.message);
        }
        // 口そのものも外を読まない（edit を通らずに入ったパスでも）
        sv.enter(|| {
            use lensbench_core::vfs;
            assert!(vfs::read(dir.join("own.dat")).is_ok());
            assert!(vfs::read(dir.join("other.zmx")).is_ok());
            let e = vfs::read(dir.join("hidden.dat")).unwrap_err().to_string();
            assert!(e.contains(why), "{e}");
            assert!(vfs::write(dir.join("own.dat"), "x").is_err());
        });
        // 系が持つ膜ファイルは、読んだままの形で書き戻せる
        let own = call(&sv, "system_data", json!({}))["data"]["coating_file"].clone();
        assert!(own.is_string(), "{own}");
        let back = json!({ "op": "set_system_data", "data": { "coating_file": own } });
        call(&sv, "edit", json!({ "ops": [back] }));
        check();
        call(&sv, "reload", json!({}));
        check();
    }
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn work_file_goes_with_the_session() {
    let sv = Session::new();
    let v = call(
        &sv,
        "doc_set",
        json!({ "project": sample(), "glass_dirs": [path("tests/glass")] }),
    );
    let dir = PathBuf::from(v["file"].as_str().unwrap())
        .parent()
        .unwrap()
        .to_path_buf();
    assert!(dir.is_dir());
    // 場を動かしてから捨てても同じフォルダ
    let moved = vec![sv];
    drop(moved);
    assert!(!dir.exists());
}

/// 状態のあるプロジェクトの `write` は全部の状態を構成として書く（題名は状態の名前）。`current_state` なら今の状態だけ。
#[test]
fn write_keeps_every_state() {
    let dir = std::env::temp_dir().join(format!("lb_write_states_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ex = path("examples/projects/P6_states_focus_group.json");
    let p: Value = serde_json::from_str(&std::fs::read_to_string(&ex).unwrap()).unwrap();
    let names: Vec<&str> = (p["states"].as_array().unwrap().iter())
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert!(names.len() > 1);
    let sv = Session::new();
    let glass = json!([path("tests/glass")]);
    call(
        &sv,
        "load",
        json!({ "file": ex, "glass_dirs": glass, "state": names[1] }),
    );
    let f = dir.join("all.zmx");
    let r = call(&sv, "write", json!({ "path": f }));
    assert_eq!(r["configs"], json!(names), "{r}");
    let txt = lensbench_core::glass::read_text(&f).unwrap();
    assert!(txt.contains(&format!("MNUM {} 1", names.len())), "{txt}");
    for (k, n) in names.iter().enumerate() {
        assert!(txt.contains(&format!("LTTL 0 {} \"{n}\"", k + 1)), "{n}");
    }
    let r = call(&sv, "write", json!({ "path": f, "current_state": true }));
    assert!(r.get("configs").is_none(), "{r}");
    assert!(!lensbench_core::glass::read_text(&f)
        .unwrap()
        .contains("MNUM"));
    std::fs::remove_dir_all(&dir).ok();
}

/// 最適化の変数・評価関数と公差の設定は .zmx に入らないので、`write` の注意に出る。無ければ出ない
#[test]
fn write_says_which_settings_stay_out_of_the_zmx() {
    let dir = std::env::temp_dir().join(format!("lb_write_design_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let said = |design: Value| {
        let mut p = sample();
        p["design"] = design;
        let (f, out) = (dir.join("a.json"), dir.join("a.zmx"));
        std::fs::write(&f, p.to_string()).unwrap();
        let sv = Session::new();
        call(
            &sv,
            "load",
            json!({ "file": f, "glass_dirs": [path("tests/glass")] }),
        );
        // 温度の状態にして書くときも同じ注意が出る
        let notes = |p: Value| call(&sv, "write", p)["notes"].clone();
        let thermal = notes(json!({ "path": out, "thermal": { "temps": [40] } })).to_string();
        let plain = notes(json!({ "path": out }));
        for n in plain.as_array().unwrap() {
            assert!(thermal.contains(n.as_str().unwrap()), "{thermal}");
        }
        plain.to_string()
    };
    let r =
        said(json!({ "optimize": { "vars": [{ "name": "L.c" }] }, "tolerance": { "trials": 3 } }));
    assert!(
        r.contains("the optimization variables and merit function were not written"),
        "{r}"
    );
    assert!(r.contains("the tolerance settings were not written"), "{r}");
    assert_eq!(said(json!({})), "[]");
    std::fs::remove_dir_all(&dir).ok();
}

/// 文書の解析の誤りの文に、中で書いた作業のファイルの場所が出ない（状態の無い文書で状態 1 と 2 の干渉縞）
#[test]
fn analysis_errors_leave_out_the_work_file() {
    let sv = Session::new();
    let dirs = [path("tests/glass")];
    call(
        &sv,
        "doc_set",
        json!({ "project": sample(), "glass_dirs": dirs }),
    );
    let ask = json!({ "cmd": "interference", "beam1": "1", "beam2": "2" });
    let e = sv.call("analyze", &ask, None).unwrap_err().message;
    assert!(e.contains('1') && !e.contains("lensbench-serve"), "{e}");
}

/// 群を解く・ブロックを消して動きの表から外れた量と、表ごと外れた動きを `notes` に出す
#[test]
fn doc_edit_tells_what_left_the_motions() {
    let sv = Session::default();
    let mut p = sample();
    let lens = p["blocks"][2].take();
    p["blocks"][2] = json!({ "type": "group", "id": "G", "blocks": [lens] });
    p["blocks"][3]["id"] = json!("B");
    p["motions"] = json!([
        { "name": "zoom", "role": "zoom", "axis": "free", "at": [0, 1],
          "values": { "G.shift": [0, 2], "B.t": [60, 58] } },
        { "name": "focus", "role": "focus", "axis": "free", "at": [0, 1], "add": { "G.shift": [0, 1] } },
    ]);
    let set = json!({ "project": p, "glass_dirs": [path("tests/glass")] });
    call(&sv, "doc_set", set);
    let v = call(
        &sv,
        "doc_edit",
        json!({ "ops": [{ "op": "ungroup", "group": "G" }] }),
    );
    let notes: Vec<&str> = (v["notes"].as_array().unwrap().iter())
        .filter_map(Value::as_str)
        .filter(|n| n.starts_with("motions "))
        .collect();
    assert_eq!(
        notes,
        [
            "motions no longer move what was removed: zoom (G.shift)",
            "motions are gone with their tables, as what they move was removed: focus",
        ]
    );
}
