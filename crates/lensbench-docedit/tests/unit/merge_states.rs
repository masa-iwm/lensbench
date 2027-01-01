//! `lensbench_docedit::merge_states` の試験: 位置ごとのファイルを 1 つの文書の状態にまとめる

use std::path::{Path, PathBuf};

use lensbench_docedit::doc::Doc;
use lensbench_docedit::merge_states::{merge, sort_by_number, state_names, Dirs, Merged, Part};
use lensbench_project::Project;
use serde_json::{json, Value};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lb-merge-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// ファイルを読んでまとめる（1 つ目が基本）
fn merged(files: &[PathBuf]) -> Result<Merged, String> {
    let docs: Vec<Doc> = files
        .iter()
        .map(|f| Doc::open_file(f, &[], &[]).unwrap().0)
        .collect();
    let parts: Vec<Part> = files
        .iter()
        .zip(&docs)
        .map(|(file, d)| Part {
            file,
            project: &d.project,
        })
        .collect();
    merge(&parts[0], &parts[1..], Dirs::default())
}

/// 2 枚玉のズーム: 間隔 g・後ろの間隔 b・絞りの半径 s・視野 y・後ろの玉の半径 r の位置
fn zmx(g: f64, b: f64, s: f64, y: f64, r: f64, extra: &str) -> String {
    let surf = |n: usize, c: f64, t: &str, more: &str| {
        format!("SURF {n}\n  TYPE STANDARD\n  CURV {c} 0 0 0 0 \"\"\n{more}  DISZ {t}\n")
    };
    let glass = "  GLAS ___BLANK 1 0 1.6 50 0 0 0 0 0 0\n";
    let stop = format!("  STOP\n  DIAM {s} 1 0 0 1 \"\"\n");
    [
        "VERS 140124 258 36214\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nFLOA\nFTYP 0 0 2 1 0 0 0\n"
            .to_string(),
        format!("XFLN 0 0\nYFLN 0 {y}\nFWGN 1 1\nWAVM 1 0.55 1\nPWAV 1\n"),
        surf(0, 0.0, "INFINITY", ""),
        surf(1, 0.02, "3", glass),
        surf(2, -0.01, &g.to_string(), "  DIAM 9 1 0 0 1 \"\"\n"),
        surf(3, 0.0, "1.5", &stop),
        surf(4, 1.0 / r, "2", glass),
        surf(5, -0.02, &b.to_string(), extra),
        surf(6, 0.0, "0", ""),
    ]
    .concat()
}

fn write(d: &Path, name: &str, text: &str) -> PathBuf {
    let f = d.join(name);
    std::fs::write(&f, text).unwrap();
    f
}

/// 状態 name で変えた値（ブロックの id → 値、と系の値）
fn state<'a>(p: &'a Project, name: &str) -> &'a lensbench_project::State {
    p.states.iter().find(|s| s.name == name).unwrap()
}

/// ズームの位置ごとの .zmx は、間隔・絞りの半径・視野・曲率の違いだけが状態の値になる。状態ごとの系が元のファイルと
/// 同じこと（焦点距離も）は、まとめる側の確かめと別に、ここでも見る
#[test]
fn zoom_positions_become_states() {
    let d = dir("zoom");
    let files = [
        write(
            &d,
            "lens-wide-inf.zmx",
            &zmx(12.0, 40.0, 3.0, 10.0, 30.0, ""),
        ),
        write(&d, "lens-tele-inf.zmx", &zmx(4.0, 55.5, 3.5, 6.0, 30.0, "")),
        write(
            &d,
            "lens-bent-inf.zmx",
            &zmx(12.0, 40.0, 3.0, 10.0, 31.0, ""),
        ),
    ];
    let m = merged(&files).unwrap();
    assert_eq!(m.states, ["wide", "tele", "bent"]);
    let p = &m.project;
    assert_eq!(
        state(p, "wide"),
        &lensbench_project::State {
            name: "wide".into(),
            ..Default::default()
        }
    );
    let t = state(p, "tele");
    assert_eq!(
        serde_json::to_value(&t.set).unwrap(),
        json!({
            "L1_air": { "t": 4.0 },
            "L2_air": { "t": 55.5 },
            "S1": { "surface_edits": [{ "surface": 0, "set": { "semi": 3.5 } }] },
        })
    );
    assert_eq!(t.system.keys().collect::<Vec<_>>(), ["fields"]);
    let b = state(p, "bent");
    assert!(b.system.is_empty());
    assert_eq!(b.set.keys().collect::<Vec<_>>(), ["L2"]);
    // 焦点距離は元のファイルを 1 つずつ読んだときと同じ
    let f = write(&d, "merged.json", &serde_json::to_string(p).unwrap());
    let open = |f: &Path, state: Option<&str>| {
        let o = lensbench_project::open::OpenSpec {
            cfg: 1,
            state,
            ..Default::default()
        };
        lensbench_project::open::open(f, &o).unwrap().system
    };
    for (g, n) in files.iter().zip(&m.states) {
        let (a, b) = (open(g, None), open(&f, Some(n)));
        lensbench_project::same_system(&a, &b).unwrap();
        let efl = |s: &lensbench_core::System| lensbench_core::report::cardinal(s, s.primary).efl;
        assert!((efl(&a) - efl(&b)).abs() < 1e-9);
    }
    std::fs::remove_dir_all(&d).ok();
}

/// 面の数・要素の数が違うファイル、状態で持てない値の違うファイルは、どこが違うかを出して断る
#[test]
fn differences_a_state_cannot_hold_are_refused() {
    let d = dir("refuse");
    let a = zmx(12.0, 40.0, 3.0, 10.0, 30.0, "");
    let f = write(&d, "a.zmx", &a);
    // 玉 L2 を 1 面だけの屈折に（最後の面を空気に）
    let no_l1 = a.replacen("  GLAS ___BLANK 1 0 1.6 50 0 0 0 0 0 0\n", "", 1);
    let g = write(&d, "b.zmx", &no_l1);
    let e = merged(&[f.clone(), g]).unwrap_err();
    assert!(e.contains("b.zmx can't be a state of a.zmx"), "{e}");
    assert!(e.contains("elements instead of"), "{e}");
    // 後ろの面にソルブ
    let solved = zmx(12.0, 40.0, 3.0, 10.0, 30.0, "  MAZH 0 0\n");
    let g = write(&d, "c.zmx", &solved);
    let e = merged(&[f, g]).unwrap_err();
    assert!(e.contains("L2 has different solves"), "{e}");
    std::fs::remove_dir_all(&d).ok();
}

fn project(blocks: Value, more: Value) -> Value {
    let mut v = json!({
        "wavelengths": [{ "um": 0.55 }],
        "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] },
        "blocks": blocks,
    });
    for (k, x) in more.as_object().into_iter().flatten() {
        v[k] = x.clone();
    }
    v
}

fn lens(id: &str, r: f64) -> Value {
    json!({ "type": "lens", "id": id, "source": { "surfaces": [
        { "radius": r, "t": 3, "medium": 1.5 }, { "radius": -r }
    ] } })
}

/// プロジェクトどうし: id が違っても並びの順で突き合わせる。前の絞りの大きさ・群の移動・偏心・基本の上書きを持つ
/// 玉の値も状態になり、状態を持つファイルは状態ごとに足す
#[test]
fn projects_merge_by_position() {
    let d = dir("project");
    let air = |t: f64| json!({ "type": "air", "t": t });
    let mut edited = lens("L1", 20.0);
    edited["surface_edits"] = json!([{ "surface": 0, "set": { "conic": -1 } }]);
    let a = project(
        json!([edited, air(5.0), { "type": "group", "id": "G", "blocks": [lens("L2", 30.0)] }, air(20.0)]),
        json!({}),
    );
    let mut moved = lens("L1", 30.0);
    moved["decenter"] = json!([0.0, 0.2]);
    let b = project(
        json!([lens("L2", 21.0), air(6.0), { "type": "group", "id": "H", "shift": 0.5, "blocks": [moved] }, air(20.0)]),
        json!({
            "aperture": { "type": "epd", "value": 5 },
            "states": [
                { "name": "near", "system": { "object_distance": 100 } },
                { "name": "far", "set": { "H": { "shift": 1.5 } } },
            ],
        }),
    );
    let files = [
        write(&d, "one.json", &a.to_string()),
        write(&d, "two.json", &b.to_string()),
    ];
    let m = merged(&files).unwrap();
    assert_eq!(m.states, ["one", "two near", "two far"]);
    let near = state(&m.project, "two near");
    assert_eq!(near.system["object_distance"], json!(100.0));
    assert_eq!(near.set["STO1"]["semi"], json!(2.5));
    assert_eq!(near.set["L1_air"]["t"], json!(6.0));
    assert_eq!(near.set["G"]["shift"], json!(0.5));
    assert_eq!(near.set["L2"]["decenter"], json!([0.0, 0.2]));
    assert_eq!(
        near.set["L1"]["surface_edits"],
        json!([
            { "surface": 0, "set": { "radius": 21.0, "conic": null } },
            { "surface": 1, "set": { "radius": -21.0 } },
        ])
    );
    assert_eq!(state(&m.project, "two far").set["G"]["shift"], json!(1.5));
    // まとめた文書にもう 1 つ足す: 前の状態は残り、基本の状態は足さない
    let more = Part {
        file: &files[0],
        project: &Doc::open_file(&files[0], &[], &[]).unwrap().0.project,
    };
    let whole = Part {
        file: Path::new("whole.json"),
        project: &m.project,
    };
    let again = merge(&whole, &[more], Dirs::default()).unwrap();
    assert_eq!(again.states, ["one (2)"]);
    assert_eq!(again.project.states.len(), 4);
    std::fs::remove_dir_all(&d).ok();
}

/// Zernike の係数・正規化半径の違いは、面の上書きの、違う項目だけに
#[test]
fn zernike_terms_become_surface_edits() {
    let d = dir("zernike");
    let p = |c: f64, norm: f64| {
        let z = json!({ "type": "lens", "id": "Z", "source": { "surfaces": [
            { "radius": 40, "t": 3, "medium": 1.5, "shape": "zernike_standard",
              "zernike": { "fringe": false, "norm": norm, "coef": [0, 0, 0, c], "extrapolate": true,
                           "dx": 0, "dy": 0 }, "semi": 8 },
            { "radius": -40 } ] } });
        project(json!([z, { "type": "air", "t": 9 }]), json!({})).to_string()
    };
    let files = [
        write(&d, "a_1.json", &p(1e-4, 10.0)),
        write(&d, "a_2.json", &p(2e-4, 10.0)),
        write(&d, "a_3.json", &p(2e-4, 9.0)),
    ];
    let m = merged(&files).unwrap();
    let set = |n: &str| state(&m.project, n).set["Z"]["surface_edits"][0]["set"]["zernike"].clone();
    assert_eq!(set("2"), json!({ "coef": [0.0, 0.0, 0.0, 2e-4] }));
    assert_eq!(
        set("3"),
        json!({ "coef": [0.0, 0.0, 0.0, 2e-4], "norm": 9.0 })
    );
    std::fs::remove_dir_all(&d).ok();
}

/// 裏返した玉・面の上書きで書けない値（Irregular の係数）の違いは、玉の中身をまるごと状態の値に
#[test]
fn lenses_edits_cannot_write_take_the_whole_source() {
    let d = dir("whole");
    let z = |c: f64| {
        json!({ "type": "lens", "id": "Z", "source": { "surfaces": [
            { "radius": 40, "t": 3, "medium": 1.5, "shape": "irregular",
              "irregular": { "zs": c }, "semi": 8 },
            { "radius": -40 } ] } })
    };
    let flipped = |r: f64| {
        let mut l = lens("L", r);
        l["source"]["surfaces"][1]["radius"] = json!(-50);
        l["reversed"] = json!(true);
        l
    };
    let p = |c: f64, r: f64| {
        let air = json!({ "type": "air", "t": 9 });
        project(json!([z(c), air, flipped(r), air]), json!({})).to_string()
    };
    let files = [
        write(&d, "a_1.json", &p(1e-4, 25.0)),
        write(&d, "a_2.json", &p(2e-4, 26.0)),
    ];
    let m = merged(&files).unwrap();
    assert_eq!(m.states, ["1", "2"]);
    let s = state(&m.project, "2");
    assert!(s.set["Z"].contains_key("source") && s.set["L"].contains_key("source"));
    std::fs::remove_dir_all(&d).ok();
}

/// 状態の名前は、ファイルの名前の前と後ろの共通の部分を除いた所
#[test]
fn state_names_drop_the_common_words() {
    let names = |v: &[&str]| state_names(&v.iter().map(Path::new).collect::<Vec<_>>());
    let canon = |x: &str| format!("canon-rf-7-14mm-stm-{x}mm-inf.zmx");
    assert_eq!(
        names(&[&canon("6.81"), &canon("9.58"), &canon("13.6")]),
        ["6.81mm", "9.58mm", "13.6mm"]
    );
    assert_eq!(names(&["zoom.zmx", "zoom_tele.zmx"]), ["zoom", "zoom_tele"]);
    assert_eq!(names(&["a b.zmx", "a c d.zmx"]), ["b", "c d"]);
    assert_eq!(names(&["p-.zmx", "p-1.zmx"]), ["p-", "p-1"]);
    assert_eq!(names(&["same.zmx", "x/same.zmx"]), ["same", "same"]);
}

/// 数で始まる名前は数の順。そうでない名前があれば、渡した順のまま
#[test]
fn numbered_files_are_sorted_by_number() {
    let sorted = |v: &[&str]| {
        let mut l: Vec<PathBuf> = v.iter().map(PathBuf::from).collect();
        sort_by_number(&mut l);
        l.iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        sorted(&["z-13.6mm.zmx", "z-6.81mm.zmx", "z-9.58mm.zmx"]),
        ["z-6.81mm.zmx", "z-9.58mm.zmx", "z-13.6mm.zmx"]
    );
    assert_eq!(
        sorted(&["z-wide.zmx", "z-50.zmx"]),
        ["z-wide.zmx", "z-50.zmx"]
    );
}

/// 2 つ目のファイルのレンズだけが反対向きでも、値の違いごとまとまる。2 つ目だけにある代わりのガラスの印も残る
#[test]
fn a_lens_turned_in_the_second_file_and_its_stand_in_glass() {
    let d = dir("turned");
    let p = |r: f64, back: bool, extra: Value| {
        let mut l = lens("L", r);
        l["source"]["surfaces"][1]["radius"] = json!(-50);
        l["reversed"] = json!(back);
        project(json!([l, { "type": "air", "t": 9 }]), extra).to_string()
    };
    let glass = json!({ "glass_stand_ins": [{ "glass": "OLD-1", "medium": 1.5 }] });
    let files = [
        write(&d, "a_1.json", &p(25.0, false, json!({}))),
        write(&d, "a_2.json", &p(26.0, true, glass)),
    ];
    let m = merged(&files).unwrap();
    let s = &state(&m.project, "2").set["L"];
    assert!(s["reversed"] == true && s.contains_key("source"), "{s:?}");
    assert_eq!(m.project.glass_stand_ins[0].glass, "OLD-1");
    std::fs::remove_dir_all(&d).ok();
}

/// 基本のファイルだけが既定と違う系の値を持つとき、状態には既定の値を書く。主波長だけ違うファイルも、まとめた文書を
/// 開いて状態にできる
#[test]
fn system_values_left_out_of_the_second_file_are_written() {
    let d = dir("defaults");
    let blocks = || json!([lens("L", 30.0), { "type": "air", "t": 20 }]);
    let waves = json!([{ "um": 0.5 }, { "um": 0.6 }]);
    let a = json!({
        "wavelengths": waves, "primary": 2, "ropd": 1, "telecentric": true, "object_distance": 50,
        "floating_clip": false, "mech_clip": false, "input_pol": { "unpolarized": false },
        "aim_pupil": { "shift": [0, 0, 1] }, "glass_template": { "enabled": true },
        "environment": { "temperature_c": 30 },
    });
    let b = json!({ "wavelengths": waves, "object_distance": 50 });
    let files = [
        write(&d, "a.json", &project(blocks(), a).to_string()),
        write(&d, "b.json", &project(blocks(), b).to_string()),
    ];
    // 絞りの場所は同じ（玉の前の絞り）
    let m = merged(&files).unwrap();
    let sys = &state(&m.project, "b").system;
    assert_eq!(
        (&sys["ropd"], &sys["telecentric"], &sys["primary"]),
        (&json!(2), &json!(false), &json!(1))
    );
    let f = write(&d, "both.json", &m.project.to_json());
    let doc = Doc::open_file(&f, &[], &[]).unwrap().0;
    assert_eq!(doc.project.with_state("a").unwrap().primary, 2);
    assert_eq!(doc.project.with_state("b").unwrap().primary, 1);
    std::fs::remove_dir_all(&d).ok();
}

/// インポートの中の群の移動・傾き・面の値の違いも状態になる。id の無い群には id を付け、違う id は順で突き合わせる。
/// 群の数が違えば断る
#[test]
fn groups_inside_an_import_merge() {
    let d = dir("groups");
    write(&d, "lens.zmx", &zmx(12.0, 40.0, 3.0, 10.0, 30.0, ""));
    let p = |groups: Value| {
        let import = json!({ "type": "import", "id": "Z", "stop": 3, "groups": groups,
            "source": { "file": { "path": "lens.zmx" } } });
        project(json!([import]), json!({})).to_string()
    };
    let near = json!([
        { "id": "A", "from": 1, "to": 2, "shift": 0.5 },
        { "name": "rear", "from": 4, "to": 5 },
    ]);
    let far = json!([
        { "id": "B", "from": 1, "to": 2,
          "surface_edits": [{ "surface": 0, "set": { "radius": 48.0 } }] },
        { "id": "A", "from": 4, "to": 5, "shift": -1.5, "tilt": [0.2, 0.0, 0.0] },
    ]);
    let files = [
        write(&d, "z near.json", &p(near)),
        write(&d, "z far.json", &p(far)),
        write(
            &d,
            "z one.json",
            &p(json!([{ "id": "A", "from": 1, "to": 2 }])),
        ),
    ];
    let m = merged(&files[..2]).unwrap();
    assert_eq!(
        serde_json::to_value(&state(&m.project, "far").set).unwrap(),
        json!({
            "A": { "shift": 0.0, "surface_edits": [{ "surface": 0, "set": { "radius": 48.0 } }] },
            "G1": { "shift": -1.5, "tilt": [0.2, 0.0, 0.0] },
        })
    );
    let e = merged(&[files[0].clone(), files[2].clone()]).unwrap_err();
    assert!(e.contains("Z has 1 groups instead of 2"), "{e}");
    std::fs::remove_dir_all(&d).ok();
}

/// 往復する系で、前の絞りの後ろの空気だけが違うファイルもまとまる（空気に名前を付けると前の絞りも要素になり、戻りの面の
/// 半径が行きに従うようになる。値は同じ）
#[test]
fn the_space_after_the_front_stop_of_a_double_pass_merges() {
    let d = dir("double");
    let p = |t: f64| {
        let mirror = json!({ "type": "mirror", "id": "M", "back": true,
            "surface": { "radius": -80, "semi": 10 } });
        project(
            json!([{ "type": "stop", "semi": 4 }, { "type": "air", "t": t }, lens("L", 40.0),
                { "type": "air", "t": 30 }, mirror]),
            json!({ "aperture": { "type": "na", "value": 0.03 }, "object_distance": 100 }),
        )
        .to_string()
    };
    let files = [
        write(&d, "p 20.json", &p(20.0)),
        write(&d, "p 25.json", &p(25.0)),
    ];
    let m = merged(&files).unwrap();
    let set = &state(&m.project, "25").set;
    assert_eq!(set.values().collect::<Vec<_>>().len(), 1);
    assert_eq!(set.values().next().unwrap()["t"], json!(25.0));
    std::fs::remove_dir_all(&d).ok();
}

/// コンフィグの表を持つシステムの .json は、要素に分けられなくても、構成ごとの状態を持つ文書に開く
#[test]
fn a_system_file_with_a_config_table_opens() {
    let d = dir("table");
    // 玉の機械半径だけを書いた面は、要素に分けられない
    let text = zmx(12.0, 40.0, 3.0, 10.0, 30.0, "").replacen(
        "CURV 0.02 0 0 0 0 \"\"",
        "CURV 0.02 0 0 0 0 \"\"\n  MEMA 9 1 0 0 1 \"\"",
        1,
    ) + "MNUM 2 1\nCRVT 1 1 0.02 0 0 0 1 1 1 0 0 \"\" 0\n"
        + "CRVT 1 2 0.021 0 0 0 1 1 1 0 0 \"\" 0\n";
    let f = write(&d, "two.zmx", &text);
    let cfg = |k: usize| {
        let o = lensbench_project::open::OpenSpec {
            cfg: k,
            ..Default::default()
        };
        lensbench_project::open::open(&f, &o).unwrap().system
    };
    let g = d.join("two.json");
    // 構成 2 で書いても、状態は構成の番号のとおり
    lensbench_project::sysfile::save(&g, &cfg(2)).unwrap();
    let doc = Doc::open_file(&g, &[], &[]).unwrap().0;
    assert_eq!(doc.project.blocks[0].type_name(), "import");
    assert_eq!(doc.states(), ["Config 1", "Config 2"]);
    let h = write(&d, "doc.json", &doc.project.to_json());
    for k in [1, 2] {
        let name = format!("Config {k}");
        let o = lensbench_project::open::OpenSpec {
            cfg: 1,
            state: Some(&name),
            ..Default::default()
        };
        let got = lensbench_project::open::open(&h, &o).unwrap().system;
        lensbench_project::same_system(&cfg(k), &got).unwrap();
    }
    assert!(lensbench_project::same_system(&cfg(1), &cfg(2)).is_err());
    std::fs::remove_dir_all(&d).ok();
}

/// 主波長がコンフィグで変わる .zmx を開くと、どの状態も選べて、状態の系がコンフィグごとに読んだ系と同じ
#[test]
fn the_primary_wavelength_can_differ_by_config() {
    let d = dir("primary");
    let text = zmx(12.0, 40.0, 3.0, 10.0, 30.0, "")
        .replacen("WAVM 1 0.55 1", "WAVM 1 0.55 1\nWAVM 2 0.65 1", 1)
        .replacen("FTYP 0 0 2 1 0 0 0", "FTYP 0 0 2 2 0 0 0", 1)
        + "MNUM 2 1\nPRWV 0 1 1 0 0 0 1 1 1 0 0 \"\" 0\nPRWV 0 2 2 0 0 0 1 1 1 0 0 \"\" 0\n";
    let f = write(&d, "two.zmx", &text);
    let doc = Doc::open_file(&f, &[], &[]).unwrap().0;
    let g = write(&d, "doc.json", &doc.project.to_json());
    for k in [1, 2] {
        let name = format!("Config {k}");
        let open = |f: &Path, cfg: usize, state: Option<&str>| {
            let o = lensbench_project::open::OpenSpec {
                cfg,
                state,
                ..Default::default()
            };
            lensbench_project::open::open(f, &o).unwrap().system
        };
        let (a, b) = (open(&f, k, None), open(&g, 1, Some(&name)));
        assert_eq!(a.primary, k - 1);
        lensbench_project::same_system(&a, &b).unwrap();
    }
    std::fs::remove_dir_all(&d).ok();
}

/// マクロのソルブのファイルが見つからないマルチコンフィグの .zmx も、保存された値で開く（読込の注意の違いは系の違いでない）
#[test]
fn a_config_file_without_its_macro_opens() {
    let d = dir("macro");
    let text = zmx(12.0, 40.0, 3.0, 10.0, 30.0, "").replacen(
        "CURV 0.02 0 0 0 0 \"\"",
        "CURV 0.02 12 0 0 0 \"NOFILE\"\n  MEMA 9 1 0 0 1 \"\"",
        1,
    ) + "MNUM 2 1\nTHIC 5 1 40 0 0 0 1 1 1 0 0 \"\" 0\n"
        + "THIC 5 2 41 0 0 0 1 1 1 0 0 \"\" 0\n";
    let f = write(&d, "two.zmx", &text);
    let doc = Doc::open_file(&f, &[], &[]).unwrap().0;
    assert_eq!(doc.states(), ["Config 1", "Config 2"]);
    std::fs::remove_dir_all(&d).ok();
}

/// 見本と照合の、状態・コンフィグのあるファイルを、状態ごとの文書に分けてからまとめ直す。状態ごとの系が分けた文書と
/// 同じこと（まとめる側が確かめる）。断ってよいのは、状態で持てない違いを書いたものだけ。別のフォルダを見るときは
/// LB_MERGE_ROOT
#[test]
fn documents_split_by_state_merge_back() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let glass = [root.join("tests/glass")];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for p in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = p.path();
            match p.is_dir() {
                true => walk(&p, out),
                false => out.push(p),
            }
        }
    }
    let mut files = Vec::new();
    match std::env::var_os("LB_MERGE_ROOT") {
        Some(d) => walk(Path::new(&d), &mut files),
        None => ["examples/projects", "tests"]
            .iter()
            .for_each(|d| walk(&root.join(d), &mut files)),
    }
    files.retain(|f| f.extension().is_some_and(|x| x == "zmx" || x == "json"));
    files.sort();
    let (mut ok, mut refused) = (0, Vec::new());
    for f in &files {
        let Ok((d, _)) = Doc::open_file(f, &glass, &[]) else {
            continue;
        };
        let names: Vec<String> = d.states().into_iter().take(4).collect();
        if names.is_empty() || d.project.beams.iter().any(|b| b.state.is_some()) {
            continue;
        }
        let split: Vec<Project> = names
            .iter()
            .map(|n| {
                let mut p = d.project.with_state(n).unwrap();
                p.states.clear();
                p
            })
            .collect();
        let at: Vec<PathBuf> = names
            .iter()
            .map(|n| f.with_file_name(format!("{}.json", n.replace(['/', '.'], " "))))
            .collect();
        let parts: Vec<Part> = at
            .iter()
            .zip(&split)
            .map(|(file, project)| Part { file, project })
            .collect();
        let dirs = Dirs {
            glass: &glass,
            lenses: &[],
        };
        match merge(&parts[0], &parts[1..], dirs) {
            Ok(_) => ok += 1,
            Err(e) => refused.push(format!("{}: {e}", f.display())),
        }
    }
    assert!(ok > 5 && refused.is_empty(), "{ok}\n{}", refused.join("\n"));
}

/// 2 つ目のファイルだけが反対向きに置いたレンズの面の上書きは、基本の向きの番号と符号で状態に入り、同じ系になる
#[test]
fn edits_of_a_lens_turned_in_the_second_file() {
    let d = dir("turned_edits");
    let p = |back: bool, edits: Value| {
        let mut l = lens("L", 25.0);
        l["reversed"] = json!(back);
        l["surface_edits"] = edits;
        project(json!([l, { "type": "air", "t": 9 }]), json!({})).to_string()
    };
    let files = [
        write(&d, "a_1.json", &p(false, json!([]))),
        write(
            &d,
            "a_2.json",
            &p(
                true,
                json!([{ "surface": 0, "set": { "radius": 33, "conic": -2 } }]),
            ),
        ),
    ];
    let m = merged(&files).unwrap();
    let s = &state(&m.project, "2").set["L"];
    assert_eq!(s["reversed"], true);
    let want = json!([{ "surface": 1, "set": { "radius": -33.0, "conic": -2 } }]);
    assert_eq!(s["surface_edits"], want);
    std::fs::remove_dir_all(&d).ok();
}
