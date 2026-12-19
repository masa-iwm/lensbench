//! serve のユーザーカタログの操作（GUI の保存）: 読み込んだプロジェクトのブロック・範囲・機構部品の保存、一覧、
//! 名前・説明の変更、削除。系の読み込みはプロセスで 1 つなので、このファイルのテストは 1 つにまとめる

use lensbench_engine::Session;
use serde_json::{json, Value};

fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn call(sv: &Session, m: &str, p: Value) -> Result<Value, String> {
    sv.call(m, &p, Some(1)).map_err(|e| format!("{e:?}"))
}

#[test]
fn save_list_rename_delete() {
    let sv = Session::new();
    let dir = std::env::temp_dir().join(format!("lb-ucat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let proj = dir.join("combo.json");
    let parts = root().join("examples/lenses/LBP/parts.json");
    std::fs::write(
        &proj,
        json!({
            "glass_catalogs": ["SCHOTT"],
            "wavelengths": [{"um": 0.5875618}], "primary": 1,
            "aperture": {"type": "epd", "value": 8},
            "fields": {"type": "angle", "points": [[0, 0]]},
            "blocks": [
                {"type": "stop", "semi": 4}, {"type": "air", "t": 2},
                {"type": "lens", "id": "L1", "source": {"surfaces": [
                    { "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8 }, {"radius": -80, "semi": 8}]}},
                {"type": "air", "t": 3},
                {"type": "lens", "id": "L2", "source": {"surfaces": [
                    { "radius": -40, "t": 2, "medium": "F2", "semi": 8 }, {"radius": 200, "semi": 8}]},
                 "surface_edits": [{"surface": 0, "set": {"radius": -45.0}}]},
                {"type": "air", "t": 50}],
            "mechanics": [
                {"name": "ring", "on": {"block": "L1"},
                 "mech": {"bores": [{"z1": 5, "diameter": 18}], "length": 5, "outer_diameter": 24,
                          "front_thread": {"thread": "SM1", "male": true, "length": 2}}},
                {"name": "twin", "on": {"block": "L2"}, "mech": {"bores": [{"z1": 1, "diameter": 18}]}},
                {"name": "twin", "on": {"block": "L2"}, "mech": {"bores": [{"z1": 2, "diameter": 18}]}},
                {"name": "tube", "on": {"block": "L1"},
                 "source": {"user": {"path": parts, "item": "TUBE-25-30"}}}]
        })
        .to_string(),
    )
    .unwrap();
    let glass = root().join("tests/glass");
    call(&sv, "load", json!({ "file": proj, "glass_dirs": [glass] })).unwrap();
    let cat = dir.join("my.json").display().to_string();
    // 1 つ（面の表の変更を焼き込む）と範囲
    let v = call(&sv,
        "catalog_add",
        json!({ "catalog": cat, "name": "second", "blocks": ["L2"], "description": "edited", "vendor": "MY" }),
    )
    .unwrap();
    assert_eq!(v["added"], "second");
    assert_eq!(v["vendor"], "MY");
    let v = call(
        &sv,
        "catalog_add",
        json!({ "catalog": cat, "name": "pair", "blocks": ["L1", "L2"] }),
    )
    .unwrap();
    assert_eq!(v["items"].as_array().unwrap().len(), 2);
    let txt = std::fs::read_to_string(&cat).unwrap();
    let c: Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(
        c["items"]["second"]["blocks"][0]["source"]["surfaces"][0]["c"],
        -1.0 / 45.0
    );
    assert_eq!(c["items"]["pair"]["blocks"].as_array().unwrap().len(), 3);
    // 同じ名前は replace が要る
    let e = call(
        &sv,
        "catalog_add",
        json!({ "catalog": cat, "name": "pair", "blocks": ["L1"] }),
    )
    .unwrap_err();
    assert!(e.contains("already exists"), "{e}");
    call(
        &sv,
        "catalog_add",
        json!({ "catalog": cat, "name": "pair", "blocks": ["L1"], "replace": true }),
    )
    .unwrap();
    // 名前・説明の変更、削除
    let v = call(
        &sv,
        "catalog_edit",
        json!({ "catalog": cat, "name": "second", "rename": "L2 edited", "description": "d2" }),
    )
    .unwrap();
    let names: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["L2 edited", "pair"]);
    assert_eq!(v["items"][0]["description"], "d2");
    let e = call(
        &sv,
        "catalog_edit",
        json!({ "catalog": cat, "name": "pair", "rename": "L2 edited" }),
    )
    .unwrap_err();
    assert!(e.contains("already exists"), "{e}");
    let v = call(
        &sv,
        "catalog_edit",
        json!({ "catalog": cat, "name": "pair", "delete": true }),
    )
    .unwrap();
    assert_eq!(v["items"].as_array().unwrap().len(), 1);
    let v = call(&sv, "catalog_items", json!({ "catalog": cat })).unwrap();
    assert_eq!(v["items"][0]["name"], "L2 edited");
    // 機構部品の寸法を品に: その場の寸法はそのまま、カタログの品はその寸法。種類は与えたとおり（省略は種類なし）
    call(
        &sv,
        "catalog_add",
        json!({ "catalog": cat, "name": "my ring", "mech": "ring", "kind": "spacer", "description": "r" }),
    )
    .unwrap();
    call(
        &sv,
        "catalog_add",
        json!({ "catalog": cat, "name": "my tube", "mech": "tube", "kind": "tube" }),
    )
    .unwrap();
    call(
        &sv,
        "catalog_add",
        json!({ "catalog": cat, "name": "bare tube", "mech": "tube" }),
    )
    .unwrap();
    let c: Value = serde_json::from_str(&std::fs::read_to_string(&cat).unwrap()).unwrap();
    let ring = &c["items"]["my ring"];
    assert_eq!(ring["kind"], "spacer");
    assert_eq!(ring["description"], "r");
    assert_eq!(ring["mech"]["bores"][0]["diameter"], 18.0);
    assert_eq!(ring["mech"]["front_thread"]["thread"], "SM1");
    assert!(ring
        .get("blocks")
        .is_none_or(|b| b.as_array().is_some_and(|a| a.is_empty())));
    let tube = &c["items"]["my tube"];
    let src: Value = serde_json::from_str(&std::fs::read_to_string(&parts).unwrap()).unwrap();
    assert_eq!(tube["kind"], "tube");
    let spec =
        |v: &Value| -> lensbench_project::MechSpec { serde_json::from_value(v.clone()).unwrap() };
    assert_eq!(
        spec(&tube["mech"]),
        spec(&src["items"]["TUBE-25-30"]["mech"])
    );
    assert!(
        c["items"]["bare tube"].get("kind").is_none(),
        "{}",
        c["items"]["bare tube"]
    );
    // 保存した品は読める（機構部品として並ぶ）
    let back = lensbench_project::UserCatalog::load(std::path::Path::new(&cat)).unwrap();
    assert!(back.items["my ring"].mech().is_some());
    // 誤り: 無い部品、機構部品でない種類、blocks と一緒、mech の無い kind
    for (p, want) in [
        (json!({ "mech": "nope" }), "no mechanical part named nope"),
        (
            json!({ "mech": "twin" }),
            "two or more mechanical parts named twin",
        ),
        (
            json!({ "mech": "ring", "kind": "lens" }),
            "not a mechanical part kind",
        ),
        (json!({ "mech": "ring", "blocks": ["L1"] }), "not both"),
        (json!({ "blocks": ["L1"], "kind": "tube" }), "only for mech"),
        (json!({ "mech": "ring", "kind": "wheel" }), "unknown kind"),
    ] {
        let mut q = p.clone();
        q["catalog"] = json!(cat);
        q["name"] = json!("x");
        let e = call(&sv, "catalog_add", q).unwrap_err();
        assert!(e.contains(want), "{p}: {e}");
    }
    std::fs::remove_dir_all(&dir).ok();
}
