//! 取り込んだ .zmx を空気の所で 2 つの取り込みに分ける操作（`split_block`）は、系の面を変えず、面を指す所は同じ面に付いて行く
use lensbench_project::doc_ops::{apply, measured, DocOp};
use lensbench_project::{expand, zmx_project, Env, ExpandOpts, Project};
use serde_json::{json, Value};

fn env() -> Env<'static> {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        base: root.join("tests"),
        glass_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    }
}

fn split(p: &Project, after: usize) -> Result<Project, String> {
    let o = json!({"op": "split_block", "block": "zmx", "after": after, "to": "R"});
    let o: DocOp = serde_json::from_value(o).unwrap();
    let o = measured(p, &env(), o).map_err(|e| e.to_string())?;
    // 操作は字で往復する
    let o = serde_json::from_value(serde_json::to_value(o).unwrap()).unwrap();
    apply(p, &[o])
}

/// .zmx をまるごと取り込むプロジェクト
fn import(path: &str) -> Value {
    let e = env();
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: e.glass_dirs.clone(),
        ..Default::default()
    };
    let s = lensbench_formats::zmx::load_with(&e.base.join(path), &opt).unwrap();
    let mut v = zmx_project(&[s], path).unwrap();
    v["blocks"][0]["id"] = json!("zmx");
    v
}

fn project(v: &Value) -> Project {
    Project::from_json(&v.to_string()).unwrap()
}

/// 展開したときの注意
fn notes(p: &Project) -> Vec<String> {
    let x = expand(p, &env(), &ExpandOpts::default()).unwrap();
    x.notes.iter().map(|n| n.to_string()).collect()
}

/// 展開した系の面（つながりの欄を除く）
fn faces(p: &Project, state: Option<&str>) -> Vec<String> {
    let o = ExpandOpts {
        state,
        ..Default::default()
    };
    let x = expand(p, &env(), &o).unwrap_or_else(|e| panic!("{state:?}: {e}"));
    let mut sf = x.system.surfaces.clone();
    sf.iter_mut().for_each(|d| d.coord_return = None);
    sf.iter().map(|d| format!("{d:?}")).collect()
}

/// 座標ブレーク・鏡・折り返し・ピックアップ・ソルブのある .zmx の、分けられる所の全部で、系の面が 1 ビットも変わらない。
/// 断るのは、ガラスの中・最後の面の後・光が逆向きに進む所だけ
#[test]
fn every_gap_splits_without_changing_a_surface() {
    let mut done = 0;
    for path in [
        "projects/P0/expanded.zmx",
        "double_pass/P4_double_pass.zmx",
        "double_pass/P12_tilted_flat_double_pass.zmx",
        "double_pass/pickups.zmx",
        "splitter/plate_back_R.zmx",
        "splitter/cube_R.zmx",
        "pop_beam_refs/fold.zmx",
    ] {
        let p = project(&import(path));
        let was = faces(&p, None);
        for after in 0..was.len() {
            let q = match split(&p, after) {
                Ok(q) => q,
                Err(e) => {
                    let known = ["there is glass", "has no surface", "light runs backwards"];
                    assert!(known.iter().any(|k| e.contains(k)), "{path}: {e}");
                    continue;
                }
            };
            assert_eq!(q.blocks.len(), p.blocks.len() + 1);
            let now = faces(&q, None);
            assert_eq!(was.len(), now.len(), "{path} after {after}");
            for (k, (a, b)) in was.iter().zip(&now).enumerate() {
                assert_eq!(a, b, "{path} after {after}: surface {k}");
            }
            done += 1;
        }
    }
    assert!(done >= 12, "{done}");
}

/// 同じファイルの構成を選ぶ状態・面の上書き・絞り・変数・解析の設定・空気のある文書
fn doc() -> Value {
    let path = "projects/P0/expanded.zmx";
    let mut v = import(path);
    let b = &mut v["blocks"][0];
    b["surface_edits"] = json!([
        {"surface": 0, "set": {"conic": -0.1}},
        {"surface": 5, "set": {"conic": -0.2}},
        {"surface": 7, "set": {"semi": 4.0}},
        {"coordinate_break": 0, "set": {"coordinate_break": {"tilt": [0.5, 0, 0]}}},
    ]);
    b["stop"] = json!(1);
    v["blocks"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "air", "t": 2.0}));
    v["states"] = json!([
        {"name": "a", "set": {"zmx": {"stop": 6}}},
        {"name": "b", "set": {"zmx": {"surface_edits": [{"surface": 6, "set": {"c": 0.01}}]}}},
        {"name": "c", "set": {"zmx": {"source": {"file": {"path": path}}}}},
        {"name": "d", "picks": [{"to": {"block": "zmx", "surface": 5, "field": "conic"}, "scale": 2.0}]},
    ]);
    v["design"] = json!({"optimize": {
        "vars": [{"name": "zmx:1.c"}, {"name": "zmx:5.c=-1:1"}, {"name": "zmx_air.t"}],
        "terms": [{"type": "ray", "surf": "zmx:6"}]}});
    v["gui"] = json!({"view": {"locked": ["zmx"]}});
    v
}

/// 面を指す所（面の上書き・絞り・状態・ピックアップ・変数・解析の設定）は同じ面に付いて行き、どの状態の系も変わらない
#[test]
fn what_names_a_surface_follows_it() {
    let p = project(&doc());
    let q = split(&p, 4).unwrap();
    for st in [None, Some("a"), Some("b"), Some("c"), Some("d")] {
        assert_eq!(faces(&p, st), faces(&q, st), "{st:?}");
    }
    let v = serde_json::to_value(&q).unwrap();
    let (a, b) = (&v["blocks"][0], &v["blocks"][1]);
    assert_eq!((&a["id"], &b["id"]), (&json!("zmx"), &json!("R")));
    let file = |from: usize, to: usize| match (from, to) {
        (0, to) => json!({"path": "projects/P0/expanded.zmx", "to": to}),
        (from, _) => json!({"path": "projects/P0/expanded.zmx", "from": from}),
    };
    assert_eq!(a["source"]["file"], file(0, 5));
    assert_eq!(b["source"]["file"], file(6, 0));
    assert_eq!(a["surface_edits"].as_array().unwrap().len(), 1);
    assert_eq!(b["surface_edits"][0]["surface"], 0);
    assert_eq!((&a["stop"], &b["stop"]), (&json!(1), &Value::Null));
    let set = &v["states"][0]["set"];
    assert_eq!(*set, json!({"zmx": {"stop": null}, "R": {"stop": 1}}));
    let set = &v["states"][2]["set"];
    assert_eq!(set["zmx"]["source"]["file"], file(0, 5));
    assert_eq!(set["R"]["source"]["file"], file(6, 0));
    let to = &v["states"][3]["picks"][0]["to"];
    assert_eq!(*to, json!({"block": "R", "surface": 0, "field": "conic"}));
    let o = &v["design"]["optimize"];
    let names: Vec<&str> = (o["vars"].as_array().unwrap().iter())
        .map(|x| x["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["zmx:1.c", "R:0.c=-1:1", "R_air.t"]);
    assert_eq!(o["terms"][0]["surf"], "R:1");
    assert_eq!(v["gui"]["view"]["locked"], json!(["zmx", "R"]));
}

/// 分けた所をまたぐピックアップは値になり、注意に出る
#[test]
fn links_across_the_cut_are_told() {
    let p = project(&import("double_pass/pickups.zmx"));
    assert_eq!(notes(&p), Vec::<String>::new());
    let told = notes(&split(&p, 2).unwrap());
    let n = told.iter().filter(|x| x.contains("outside the range"));
    assert_eq!(n.count(), 6, "{told:?}");
}

/// 分けると意味の変わる取り込みは、理由を出して断る。ファイルの面の番号の無い操作も断る
#[test]
fn what_cannot_be_split_is_refused_with_a_reason() {
    let refused = |f: &dyn Fn(&mut Value), why: &str| {
        let mut v = doc();
        f(&mut v);
        let e = split(&project(&v), 4).unwrap_err();
        assert!(e.contains(why), "{e}");
    };
    refused(
        &|v| v["blocks"][0]["decenter"] = json!([0.1, 0]),
        "decentered",
    );
    let groups = json!([{"id": "G", "from": 2, "to": 3}]);
    refused(&|v| v["blocks"][0]["groups"] = groups.clone(), "has groups");
    refused(
        &|v| v["states"][0]["set"]["zmx"]["decenter"] = json!([0.1, 0]),
        "state a changes decenter",
    );
    refused(
        &|v| v["states"][2]["set"]["zmx"]["source"]["file"]["to"] = json!(6),
        "state c changes source",
    );
    refused(
        &|v| v["design"]["tolerance"] = json!({"tols": [{"name": "zmx.decenter_x", "value": 0.1}]}),
        "as a whole element",
    );
    refused(
        &|v| v["blocks"][0]["source"]["file"]["path"] = json!("x.JSON"),
        "imports a .json file",
    );
    let bare = json!({"op": "split_block", "block": "zmx", "after": 4, "to": "R"});
    let bare: DocOp = serde_json::from_value(bare).unwrap();
    let e = apply(&project(&doc()), &[bare]).unwrap_err();
    assert!(e.contains("surface numbers"), "{e}");
}
