//! 一度きりの変換（`lensbench project upgrade`、`lensbench_project::upgrade`）

use lensbench_project::sysfile;
use lensbench_project::upgrade::upgrade;
use serde_json::{json, Value};

/// 版 2 のシステムファイル（無限遠の物体、モデルガラス）
fn v2_system() -> Value {
    json!({
        "format": "lensbench-system", "format_version": 2, "hash": "sha256:0000",
        "system": {
            "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 10.0},
            "fields": {"points": [[0.0, 0.0], [0.0, 3.0]]},
            "surfaces": [
                {"object": true, "t": {"$f": "inf"}},
                {"stop": true, "shape": {"conic": {"c": 0.02}}, "semi": 6.0, "t": 5.0,
                 "medium": {"model": {"nd": 1.5168, "vd": 64.17}}},
                {"shape": {"conic": {"c": -0.02}}, "semi": "auto", "t": 40.0},
                {"image": true}
            ]
        }
    })
}

/// 版 2 のシステムファイルを版 3 に: 無限遠（`{"$f": "inf"}`）を保ち、hash を作り直すので注意なしで読める
#[test]
fn system_v2_with_an_infinite_object_reads_without_warnings() {
    let mut v = v2_system();
    assert!(upgrade(&mut v).unwrap());
    assert_eq!(v["format_version"], 3);
    let s = &v["system"]["surfaces"];
    assert_eq!(s[0]["t"], json!({"$f": "inf"}));
    assert_eq!(
        (&s[1]["c"], &s[1]["medium"]["n"]),
        (&json!(0.02), &json!(1.5168))
    );
    // 半直径 auto は省略（自動）
    assert!(s[2].get("semi").is_none(), "{}", s[2]);
    let (sys, meta, warn) = sysfile::from_str(&v.to_string()).unwrap();
    assert!(warn.is_empty(), "{warn:?}");
    assert_eq!(v["hash"], json!(meta.hash));
    assert!(sys.surfaces[0].t.is_infinite());
    // 2 度目は変えない
    assert!(!upgrade(&mut v).unwrap());
}

/// 版 1 のプロジェクト: 面の綴りを書き換え、形式の版を付ける
#[test]
fn project_v1_surfaces_take_the_new_spelling() {
    let mut v = json!({
        "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 6},
        "blocks": [
            {"type": "stop"},
            {"type": "air", "t": 5},
            {"type": "lens", "source": {"surfaces": [
                {"radius": 50, "t": 4, "glass": "N-BK7", "semi": 8, "coat": "AR"},
                {"radius": null, "semi": 8, "tilt": [0.05, 0]}]}},
            {"type": "surfaces", "surfaces": [{"coordbrk": [0, 0, 1, 0, 0], "order": 1}]},
            {"type": "air", "t": 30}
        ]
    });
    assert!(upgrade(&mut v).unwrap());
    assert_eq!(
        (&v["format"], &v["format_version"]),
        (&json!("lensbench-project"), &json!(2))
    );
    let l = &v["blocks"][2]["source"]["surfaces"];
    assert_eq!(
        (&l[0]["medium"], &l[0]["coating"]),
        (&json!("N-BK7"), &json!("AR"))
    );
    assert!(l[1].get("radius").is_none());
    assert_eq!(l[1]["before"]["tilt"], json!([0.05, 0.0, 0.0]));
    assert_eq!(l[1]["after"], "reverse");
    let cb = &v["blocks"][3]["surfaces"][0]["coordinate_break"];
    assert_eq!((&cb["tilt"][0], &cb["order"]), (&json!(1.0), &json!(1)));
    lensbench_project::Project::from_json(&v.to_string()).unwrap();
    assert!(!upgrade(&mut v).unwrap());
}

/// 前の鏡の書き方（radius・semi・coat・row、2 つの tilt）は面 surface・fold・置き方の tilt に。状態の set の鏡も。
/// 版 2 のファイルでも直し、2 度目は変えない
#[test]
fn mirrors_take_surface_and_fold() {
    let mut v = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 6},
        "blocks": [
            {"type": "stop"},
            {"type": "air", "t": 5},
            {"type": "mirror", "id": "M1", "radius": -80, "semi": 10, "coat": "AL", "tilt": [45, 0]},
            {"type": "air", "t": 5},
            {"type": "mirror", "id": "M2", "back": true, "tilt": [0.5, 0], "row": {"c": 0.01, "action": "reflect"}}
        ],
        "states": [{"name": "a", "set": {"M1": {"tilt": [30, 0]}, "M2": {"tilt": [0, 0.2]}}},
                   {"name": "b", "set": {"M1": {"semi": 12}}}]
    });
    assert!(upgrade(&mut v).unwrap());
    let b = &v["blocks"];
    assert_eq!(
        b[2]["surface"],
        json!({"radius": -80, "semi": 10, "coating": "AL"})
    );
    assert_eq!(b[2]["fold"], json!([45, 0]));
    assert!(b[2].get("tilt").is_none() && b[2].get("radius").is_none());
    assert_eq!(b[4]["surface"], json!({"c": 0.01, "action": "reflect"}));
    assert_eq!(b[4]["tilt"], json!([0.5, 0, 0]));
    let st = &v["states"];
    assert_eq!(st[0]["set"]["M1"], json!({"fold": [30, 0]}));
    assert_eq!(st[0]["set"]["M2"], json!({"tilt": [0, 0.2, 0]}));
    // 状態の面の値は元の面に重ねる（状態の set は鍵ごとに置き換える）
    assert_eq!(
        st[1]["set"]["M1"],
        json!({"surface": {"radius": -80, "semi": 12, "coating": "AL"}})
    );
    lensbench_project::Project::from_json(&v.to_string()).unwrap();
    assert!(!upgrade(&mut v).unwrap());
}

/// 玉の `stop: true`・`surface_ops` の `set_stop`・.zmx の取り込みの `stop` は、ブロックの `stop: i` に（状態の set も）
#[test]
fn stops_become_block_faces() {
    let lens = |stop: Value| {
        json!({"type": "lens", "id": "L", "stop": stop, "source": {"surfaces": [
            {"radius": 50, "t": 4, "medium": "N-BK7", "semi": 6}, {"radius": -50, "semi": 6}]}})
    };
    let mut v = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [lens(json!(true)), {"type": "air", "t": 5},
                   {"type": "zmx", "id": "Z", "path": "A0/system.zmx", "stop": false}],
        "states": [{"name": "a", "set": {"L": {"stop": false},
            "Z": {"surface_ops": [{"op": "set_stop", "surface": 2}, {"op": "remove_solve", "surface": 1}]}}}]
    });
    let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/refs");
    let (changed, notes) = lensbench_project::upgrade::upgrade_at(&mut v, Some(&base)).unwrap();
    assert!(changed && notes.is_empty(), "{notes:?}");
    assert_eq!(v["blocks"][0]["stop"], 0);
    assert!(v["blocks"][2].get("stop").is_none());
    let set = &v["states"][0]["set"];
    assert_eq!(set["L"]["stop"], Value::Null);
    assert_eq!(set["Z"]["stop"], 2);
    assert_eq!(
        set["Z"]["surface_ops"],
        json!([{"op": "remove_solve", "surface": 1}])
    );
    lensbench_project::Project::from_json(&v.to_string()).unwrap();
    // 絞りがほかに無ければ、.zmx の取り込みは .zmx の絞り（A0 は面 5 = ブロックの面 4）を使っていた
    let mut v = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "zmx", "path": "A0/system.zmx", "from": 2}]
    });
    let (changed, _) = lensbench_project::upgrade::upgrade_at(&mut v, Some(&base)).unwrap();
    assert!(changed);
    assert_eq!(v["blocks"][0]["stop"], 3);
    // フォルダーが分からなければ注意を出して書かない
    let mut w = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "zmx", "path": "A0/system.zmx"}]
    });
    let (_, notes) = lensbench_project::upgrade::upgrade_at(&mut w, None).unwrap();
    assert!(
        w["blocks"][0].get("stop").is_none() && notes.len() == 1,
        "{notes:?}"
    );
    // ほかのブロックの面への set_stop は変換できない
    let mut x = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "stop"}, {"type": "air", "t": 5}, lens(json!(false))],
        "states": [{"name": "a", "set": {"L": {"surface_ops": [
            {"op": "set_stop", "surface": {"block": "M", "surface": 0}}]}}}]
    });
    assert!(lensbench_project::upgrade::upgrade_at(&mut x, None)
        .unwrap_err()
        .contains("another block"));
}

/// 状態の set の .zmx の取り込みの stop: true は、その .zmx の絞りの面（範囲の from は状態の値も見る）
#[test]
fn a_state_zmx_stop_true_takes_the_zmx_stop_face() {
    let mut v = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "stop"}, {"type": "air", "t": 5},
                   {"type": "zmx", "id": "Z", "path": "A0/system.zmx", "stop": false}],
        "states": [{"name": "a", "set": {"Z": {"stop": true}}},
                   {"name": "b", "set": {"Z": {"stop": true, "from": 2}}}]
    });
    let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/refs");
    let (_, notes) = lensbench_project::upgrade::upgrade_at(&mut v, Some(&base)).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(v["states"][0]["set"]["Z"]["stop"], 4);
    assert_eq!(v["states"][1]["set"]["Z"]["stop"], 3);
}

/// 取り込みの zmx・user は import の source.file・source.user に。状態の set の出どころの項目は、ブロックの出どころに
/// 重ねた source に
#[test]
fn zmx_and_user_blocks_become_imports() {
    let mut v = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "stop"}, {"type": "air", "t": 5},
                   {"type": "zmx", "id": "Z", "path": "A0/system.zmx", "config": 2, "stop": 4,
                    "groups": [{"name": "G", "from": 1, "to": 2}]},
                   {"type": "air", "t": 1},
                   {"type": "user", "id": "U", "catalog": "my.json", "item": "L1", "decenter": [0, 1]}],
        "states": [{"name": "a", "set": {"Z": {"from": 2, "on": false}, "U": {"item": "L2"}}}]
    });
    assert!(upgrade(&mut v).unwrap());
    let z = &v["blocks"][2];
    assert_eq!(z["type"], "import");
    assert_eq!(
        z["source"],
        json!({"file": {"path": "A0/system.zmx", "config": 2}})
    );
    assert_eq!(z["stop"], 4);
    assert_eq!(z["groups"][0]["name"], "G");
    let u = &v["blocks"][4];
    assert_eq!(
        u["source"],
        json!({"user": {"path": "my.json", "item": "L1"}})
    );
    assert_eq!(u["decenter"], json!([0, 1]));
    let set = &v["states"][0]["set"];
    assert_eq!(
        set["Z"],
        json!({"on": false, "source": {"file": {"path": "A0/system.zmx", "config": 2, "from": 2}}})
    );
    assert_eq!(
        set["U"],
        json!({"source": {"user": {"path": "my.json", "item": "L2"}}})
    );
    // 版 2 で読める
    lensbench_project::Project::from_json(&v.to_string()).unwrap();
}

/// 系の値: プロジェクト・状態の afocal の単位の文字列は afocal: true と afocal_unit に、システムファイルの温度・気圧・
/// 屈折率の補正は system.environment に
#[test]
fn afocal_and_environment_move_to_their_keys() {
    let mut v = json!({
        "format": "lensbench-project", "format_version": 2, "afocal": "as",
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "stop"}, {"type": "air", "t": 5}],
        "states": [{"name": "a", "project": {"afocal": "mr"}}]
    });
    assert!(upgrade(&mut v).unwrap());
    assert_eq!(v["afocal"], true);
    assert_eq!(v["afocal_unit"], "arc_seconds");
    // 状態の系の値は `system` に
    assert_eq!(v["states"][0]["system"], json!({"afocal": true}));
    assert!(v["states"][0].get("project").is_none());
    lensbench_project::Project::from_json(&v.to_string()).unwrap();
    let mut s = v2_system();
    s["system"]["temperature_c"] = json!(25.0);
    s["system"]["adjust_index"] = json!(false);
    assert!(upgrade(&mut s).unwrap());
    assert_eq!(
        s["system"]["environment"],
        json!({"temperature_c": 25.0, "adjust_index": false})
    );
    assert!(s["system"].get("temperature_c").is_none());
    let txt = s.to_string();
    let (sys, _, _) = sysfile::from_str(&txt).unwrap();
    assert_eq!(sys.temperature, 25.0);
    assert!(!sys.adjust_index);
}

/// 媒質の数の文字列は数・{n, v} に（面・空気・状態の set の中も）。今の版では文字列の数は誤り
#[test]
fn media_written_as_strings_become_numbers() {
    let mut v = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "stop"}, {"type": "air", "t": 5, "id": "G", "medium": "1.33"},
                   {"type": "lens", "source": {"surfaces": [
                       {"radius": 40, "t": 4, "medium": "1.6,40"}, {"radius": -60, "medium": "N-BK7"}]},
                    "id": "L", "surface_edits": [{"surface": 0, "set": {"medium": "1.7,50"}}]},
                   {"type": "air", "t": 30}],
        "states": [{"name": "dry", "set": {"G": {"medium": "1.0003"}}}]
    });
    let bad = v.to_string();
    let e = lensbench_project::Project::from_json(&bad).unwrap_err();
    assert!(e.to_string().contains("1.33"), "{e}");
    assert!(upgrade(&mut v).unwrap());
    assert_eq!(v["blocks"][1]["medium"], json!(1.33));
    let s = &v["blocks"][2]["source"]["surfaces"];
    assert_eq!(s[0]["medium"], json!({"n": 1.6, "v": 40.0}));
    assert_eq!(s[1]["medium"], "N-BK7");
    assert_eq!(v["states"][0]["set"]["G"]["medium"], json!(1.0003));
    assert_eq!(
        v["blocks"][2]["surface_edits"][0]["set"]["medium"],
        json!({"n": 1.7, "v": 50.0})
    );
    let p = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    let e = lensbench_project::Env {
        step_files: None,
        base: std::path::PathBuf::from("."),
        glass_dirs: vec![
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass")
        ],
        catalog: None,
    };
    let s = lensbench_project::expand(&p, &e, &Default::default())
        .unwrap()
        .system;
    assert_eq!(s.surfaces[2].mat.name(), "1.7,50");
}

/// 仕上げの一覧 `finishes` は面の行・面の上書き・絞り・鏡の面・玉の縁・機構部品の項目に分ける（裏返した玉は光の
/// 進む順の面）。分けた仕上げは系の同じ面に付き、一覧へ戻せる
#[test]
fn finishes_move_to_the_surfaces_edges_and_parts() {
    let lam = json!({"model": "lambert"});
    let mut v = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "stop", "id": "S", "semi": 3}, {"type": "air", "t": 5},
                   {"type": "lens", "id": "L", "reversed": true, "source": {"surfaces": [
                       {"radius": 40, "t": 4, "medium": "N-BK7"}, {"radius": -60}]}},
                   {"type": "air", "t": 10},
                   {"type": "lens", "id": "C", "source": {"catalog": {"vendor": "thorlabs", "part": "LA1050"}}},
                   {"type": "air", "t": 10},
                   {"type": "mirror", "id": "M", "fold": [45, 0]},
                   {"type": "air", "t": 20}],
        "mechanics": [{"mech": {"bores": [{"z0": 5, "z1": 35, "diameter": 11}], "length": 30, "outer_diameter": 14}, "at": {"block": "S"}}],
        "finishes": [
            {"face": {"block": "S", "surface": 0}, "reflect": 0.5},
            {"face": {"block": "L", "surface": 0}, "scatter": lam},
            {"face": {"block": "C", "surface": 1}, "scatter": lam},
            {"face": {"block": "M", "surface": 0}, "scatter": lam},
            {"edge": {"block": "C", "surface": 0}, "reflect": 0.1},
            {"mech": "mech1", "reflect": 0.2}
        ]
    });
    assert!(upgrade(&mut v).unwrap());
    assert!(v.get("finishes").is_none());
    // 機構部品の at は on に
    assert_eq!(v["mechanics"][0]["on"], json!({"block": "S"}));
    assert!(v["mechanics"][0].get("at").is_none());
    assert_eq!(v["blocks"][0]["reflectance"], json!(0.5));
    // 裏返した玉の面 0（光が先に当たる面）は書いた順の最後の面
    assert_eq!(v["blocks"][2]["source"]["surfaces"][1]["scatter"], lam);
    assert_eq!(
        v["blocks"][4]["surface_edits"],
        json!([{"surface": 1, "set": {"scatter": lam}}])
    );
    assert_eq!(v["blocks"][4]["edge"], json!({"reflectance": 0.1}));
    assert_eq!(v["blocks"][6]["surface"]["scatter"], lam);
    assert_eq!(v["mechanics"][0]["reflectance"], json!(0.2));
    lensbench_project::Project::from_json(&v.to_string()).unwrap();
    // 一覧へ戻すと同じ仕上げ（順は木の順）
    let mut w = v.clone();
    let back = lensbench_project::finish_json::gather(&mut w);
    assert_eq!(back.len(), 6, "{back:?}");
    assert!(back.contains(&json!({"face": {"block": "L", "surface": 0}, "scatter": lam})));
    assert!(back.contains(&json!({"edge": {"block": "C", "surface": 0}, "reflect": 0.1})));
    assert!(w["blocks"][4].get("surface_edits").is_none());
    let notes = lensbench_project::finish_json::spread(&mut w, back);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(w, v);
}

/// システムファイルの `catalogs`・`coat_tables` は `glass_catalogs`・`coatings`（表の膜は位相も持つ）に
#[test]
fn system_file_catalogs_and_coat_tables_take_the_project_names() {
    let mut s = v2_system();
    assert!(upgrade(&mut s).unwrap());
    s["system"]["catalogs"] = json!([{"name": "SCHOTT", "hash": "sha256:00"}, {"name": "OHARA"}]);
    s["system"]["coat_tables"] = json!({"T1": [[0.0, [[0.55, 0.1, 0.1, 0.9, 0.9, 0.0, 0.0, 0.0, 0.0]]],
                                              [30.0, [[0.55, 0.2, 0.1, 0.8, 0.9, 10.0, 0.0, 0.0, 0.0]]]]});
    assert!(upgrade(&mut s).unwrap());
    assert!(s["system"].get("catalogs").is_none());
    assert_eq!(s["system"]["glass_catalogs"][1]["name"], "OHARA");
    let t = &s["system"]["coatings"]["T1"];
    assert_eq!(t["type"], "table");
    assert_eq!(t["rows"][1], json!([30.0, 0.55, 0.2, 0.1, 0.8, 0.9]));
    assert_eq!(t["phase"][1], json!([10.0, 0.0, 0.0, 0.0]));
    // カタログの検査は別の試験（ここでは表の膜だけを読み書きする）
    s["system"]
        .as_object_mut()
        .unwrap()
        .remove("glass_catalogs");
    s["hash"] = json!(sysfile::hash_value(&s["system"]));
    let (sys, _, _) = sysfile::from_str(&s.to_string()).unwrap();
    assert_eq!(sys.coat_tables["T1"][1].1[0][5], 10.0);
    let out = sysfile::to_string(&sys, &[]).unwrap();
    let w: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(w["system"]["coatings"]["T1"]["phase"][1][0], 10.0);
}

/// 機構部品を持つシステムファイル: 版 2 も、今の版の番号で前の綴り（傾き 2 つ）を書いたものも、傾きを 3 つにして読める
#[test]
fn system_mechanics_get_three_tilts() {
    let part = json!([{"name": "tube", "surface": 1, "offset": [0.0, 0.0, -1.0], "tilt": [1.0, 2.0],
        "bores": [{"z0": 0.0, "z1": 6.0, "radius": 7.0}]}]);
    let mut v = v2_system();
    v["system"]["mechanics"] = part.clone();
    assert!(upgrade(&mut v).unwrap());
    assert_eq!(v["system"]["mechanics"][0]["tilt"], json!([1.0, 2.0, 0.0]));
    let (sys, _, warn) = sysfile::from_str(&v.to_string()).unwrap();
    assert!(warn.is_empty(), "{warn:?}");
    assert_eq!(sys.mechanics[0].tilt, [1.0, 2.0, 0.0]);
    // 版 3 の番号で傾き 2 つ
    v["system"]["mechanics"] = part;
    assert!(upgrade(&mut v).unwrap());
    assert!(sysfile::from_str(&v.to_string()).is_ok());
    assert!(!upgrade(&mut v).unwrap());
}

/// 機構部品の `catalog`（ファイル）・`item` は `source.user` に。絶対パスはファイルのフォルダからの相対パスにし、
/// 相対パスはそのまま。寸法の `mech` はそのまま
#[test]
fn mechanics_catalog_becomes_source_user() {
    let base = std::env::temp_dir().join(format!("lb_up_mech_{}", std::process::id()));
    std::fs::create_dir_all(base.join("proj")).unwrap();
    // 実のパスにしない形で書く（一時フォルダがリンクでも、Windows の接頭辞でも相対にできる）
    let abs = base.join("cat/parts.json").display().to_string();
    let mut v = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "stop", "id": "S"}, {"type": "air", "t": 5}],
        "mechanics": [
            {"name": "a", "catalog": abs, "item": "T1", "on": {"block": "S"}},
            {"name": "b", "catalog": "parts.json", "item": "T2"},
            {"name": "c", "mech": {"bores": [{"z0": 0, "z1": 1, "diameter": 5}]}}
        ]
    });
    let (changed, notes) =
        lensbench_project::upgrade::upgrade_at(&mut v, Some(&base.join("proj"))).unwrap();
    assert!(changed && notes.is_empty(), "{notes:?}");
    let m = &v["mechanics"];
    assert_eq!(
        m[0]["source"],
        json!({"user": {"path": "../cat/parts.json", "item": "T1"}})
    );
    assert_eq!(
        m[1]["source"],
        json!({"user": {"path": "parts.json", "item": "T2"}})
    );
    assert!(m[0].get("catalog").is_none() && m[0].get("item").is_none());
    assert!(m[2].get("mech").is_some() && m[2].get("source").is_none());
    lensbench_project::Project::from_json(&v.to_string()).unwrap();
    // 相対パスで渡したファイル（フォルダが空）は今のフォルダから
    let here = std::env::current_dir().unwrap().join("cat/parts.json");
    let mut w = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "stop", "id": "S"}, {"type": "air", "t": 5}],
        "mechanics": [{"name": "a", "catalog": here.display().to_string(), "item": "T1"}]
    });
    let (_, notes) =
        lensbench_project::upgrade::upgrade_at(&mut w, Some(std::path::Path::new(""))).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        w["mechanics"][0]["source"]["user"]["path"],
        "cat/parts.json"
    );
    std::fs::remove_dir_all(&base).ok();
}

#[test]
fn design_settings_move_out_of_gui() {
    let mut v = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "stop", "id": "S"}, {"type": "air", "t": 5}],
        "gui": {"view": {"state": "A"}, "optimize": {"vars": [{"name": "1.t"}]}, "tolerance": {"trials": 10}}
    });
    let (changed, _) = lensbench_project::upgrade::upgrade_at(&mut v, None).unwrap();
    assert!(changed);
    assert_eq!(v["gui"], json!({"view": {"state": "A"}}));
    assert_eq!(
        v["design"],
        json!({"optimize": {"vars": [{"name": "1.t"}]}, "tolerance": {"trials": 10}})
    );
    let p = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    assert_eq!(p.design.tolerance, Some(json!({"trials": 10})));
    // 2 回目は変えない。gui に設計の設定しか無ければ gui ごと外す
    assert!(
        !lensbench_project::upgrade::upgrade_at(&mut v, None)
            .unwrap()
            .0
    );
    let mut w = json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 5},
        "blocks": [],
        "gui": {"zoom": {"steps": 5}}
    });
    lensbench_project::upgrade::upgrade_at(&mut w, None).unwrap();
    assert!(w.get("gui").is_none() && w["design"]["zoom"]["steps"] == 5);
    // design の知らない項目は誤り
    let mut x = v.clone();
    x["design"]["optimise"] = json!({});
    assert!(lensbench_project::Project::from_json(&x.to_string()).is_err());
}

/// 版 1 の最上位の像面・物体面（システムファイルの行の綴り）も今の面の綴りに書き換え、変換後に読める。
/// 書き換えても読めないファイルは「変換した」と言わずに誤り
#[test]
fn image_and_object_rows_take_the_new_spelling() {
    let mut v = json!({
        "name": "t",
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 5},
        "blocks": [
            {"type": "stop", "id": "ST", "semi": 2.5},
            {"type": "air", "t": 1},
            {"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 50, "glass": "N-BK7", "t": 3}, {"radius": -50}]}},
            {"type": "air", "t": 50}
        ],
        "image": {"aperture": {"rect": {"hx": 4.0, "hy": 3.0}}, "shape": {"conic": {"c": 0.01}},
                  "coating": "AR"},
        "object": {"aperture": {"rect": {"hx": 10.0, "hy": 8.0}}}
    });
    assert!(upgrade(&mut v).unwrap());
    assert_eq!(v["image"]["aperture"]["type"], "rect", "{}", v["image"]);
    assert_eq!(v["image"]["aperture"]["hx"], json!(4.0));
    assert_eq!(
        (&v["image"]["c"], &v["image"]["coating"]),
        (&json!(0.01), &json!("AR"))
    );
    assert_eq!(v["object"]["aperture"]["hy"], json!(8.0));
    let p = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    assert!(p.image.is_some() && p.object.is_some());
    assert!(!upgrade(&mut v).unwrap());
    // 変換しても読めない（視野の点が並びでない）ファイルは誤り
    let mut bad = json!({
        "wavelengths": [{"um": 0.55}],
        "fields": {"points": "x"},
        "blocks": [{"type": "air", "t": 1}]
    });
    let e = upgrade(&mut bad).unwrap_err();
    assert!(e.contains("still doesn't read"), "{e}");
}
