//! serve の `notices`: 読み込んだ文書の注意を 1 つの一覧に集める（合わせた値・カタログの品の値の出どころ・QE の無い
//! センサ・公称の波長だけの光源・機構部品・読んだときの注意）。注意ごとに指す物（ブロック・光源・光束・機構部品）が付く

use lensbench_engine::session::notices::{Notice, NoticesView, Target};
use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn path(f: &str) -> String {
    Path::new(ROOT).join(f).display().to_string()
}

fn call(sv: &Session, m: &str, p: Value) -> Value {
    sv.call(m, &p, None)
        .unwrap_or_else(|e| panic!("{m}: {}", e.message))
}

fn notices(sv: &Session) -> Vec<Notice> {
    let v = call(sv, "notices", json!({}));
    let r: NoticesView = serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{e}: {v}"));
    r.notices
}

/// 光源 → 理想レンズ → 像面のカメラ（センサ sensor）
fn project(sensor: Value, source: Value) -> Value {
    json!({
        "wavelengths": [{"um": 0.6328}],
        "aperture": {"type": "na", "value": 0.05},
        "fields": {"type": "object_height", "points": [[0, 0]]},
        "object_distance": 50,
        "glass_catalogs": ["SCHOTT"],
        "sources": [source],
        "blocks": [
            {"type": "stop", "semi": 10},
            {"type": "air", "t": 5},
            {"type": "surfaces", "id": "L", "surfaces": [{"action": {"paraxial": {"f": 25}}}]},
            {"type": "air", "t": 50},
            {"type": "camera", "id": "cam", "sensor": sensor}
        ]
    })
}

fn open(sv: &Session, p: Value) {
    call(
        sv,
        "doc_set",
        json!({"project": p, "lens_catalogs": [path("examples/lenses/LBD")],
               "glass_dirs": [path("tests/glass")]}),
    );
}

fn cat_source(part: &str) -> Value {
    json!({"id": "src", "power_w": 0.001, "catalog": {"vendor": "LB", "part": part}})
}

fn cat_camera(part: &str) -> Value {
    json!({"catalog": {"vendor": "LB", "part": part}})
}

fn kinds(n: &[Notice]) -> Vec<(&str, Option<&Target>)> {
    n.iter()
        .map(|x| (x.kind.as_str(), x.target.as_ref()))
        .collect()
}

/// 値を書いた光源とカメラ（QE あり）では注意が無い。システムは変えない
#[test]
fn a_plain_project_has_no_notices() {
    let sv = Session::new();
    open(
        &sv,
        project(
            json!({"pixel_um": 5, "pixels": [100, 100], "qe": 0.5}),
            json!({"id": "sld", "power_w": 0.01,
                   "spectrum": {"gaussian": {"center_um": 0.84, "fwhm_um": 0.03}}}),
        ),
    );
    let rev = sv.rev();
    assert_eq!(notices(&sv), Vec::new());
    assert_eq!(sv.rev(), rev);
}

/// 公称の波長だけの光源と QE の無いカメラ: 光源とカメラのブロックを指す注意。値を書いたセンサの QE を省いても同じ
#[test]
fn nominal_sources_and_sensors_without_qe_point_at_their_items() {
    let sv = Session::new();
    open(
        &sv,
        project(cat_camera("CAM-2C-NOQE"), cat_source("LD-785-NOM")),
    );
    let n = notices(&sv);
    assert_eq!(
        kinds(&n),
        [
            ("nominal_spectrum", Some(&Target::Source("src".into()))),
            ("no_qe", Some(&Target::Block("cam".into()))),
        ],
        "{n:?}"
    );
    assert!(
        n[0].text.starts_with("source src: ") && n[0].text.contains("0.785 µm"),
        "{n:?}"
    );
    assert_eq!(
        n[1].text,
        format!("detector cam: {}", lensbench_project::light::NO_QE_NOTE)
    );
    assert!(n.iter().all(|x| !x.error));
    open(
        &sv,
        project(
            json!({"pixel_um": 5, "pixels": [100, 100]}),
            json!({"id": "ld", "power_w": 0.01,
                   "spectrum": {"nominal": {"center_um": 0.633, "kind": "laser"}}}),
        ),
    );
    assert_eq!(
        kinds(&notices(&sv)),
        [
            ("nominal_spectrum", Some(&Target::Source("ld".into()))),
            ("no_qe", Some(&Target::Block("cam".into()))),
        ]
    );
}

/// id の無いカメラも注意は出る（指す物なし）
#[test]
fn a_camera_without_an_id_still_gets_its_notices() {
    let sv = Session::new();
    let mut p = project(cat_camera("CAM-2C-NOQE"), cat_source("SLD-840"));
    p["blocks"][4].as_object_mut().unwrap().remove("id");
    open(&sv, p);
    let n = notices(&sv);
    assert_eq!(kinds(&n), [("no_qe", None)], "{n:?}");
    assert!(n[0].text.starts_with("detector: "), "{n:?}");
}

/// カタログの品の値の出どころ（ガウス近似のスペクトル）は注意、引けない品は誤り。どちらも品を指す
#[test]
fn catalog_items_tell_where_their_values_come_from() {
    let sv = Session::new();
    open(&sv, project(cat_camera("CAM-5M-GE"), cat_source("LED-530")));
    let n = notices(&sv);
    assert_eq!(
        kinds(&n),
        [("catalog", Some(&Target::Source("src".into())))],
        "{n:?}"
    );
    assert!(
        n[0].text.starts_with("source src (LB:LED-530): ") && n[0].text.contains("Gaussian"),
        "{n:?}"
    );
    // 品が引けなくても文書は開ける（品は解析で引く）。引けない品は誤りで、品を指す
    let p = project(cat_camera("NO-CAM"), cat_source("NO-SUCH"));
    open(&sv, p);
    let n = notices(&sv);
    assert_eq!(
        kinds(&n),
        [
            ("catalog", Some(&Target::Source("src".into()))),
            ("catalog", Some(&Target::Block("cam".into()))),
        ],
        "{n:?}"
    );
    assert!(n.iter().all(|x| x.error), "{n:?}");
    assert!(
        n[0].text.starts_with("source src: ") && n[0].text.contains("NO-SUCH"),
        "{n:?}"
    );
    assert!(
        n[1].text.starts_with("detector cam: ") && n[1].text.contains("NO-CAM"),
        "{n:?}"
    );
}

/// ボタンで合わせた値が光源・カメラに合わなくなった（fit_check と同じ判定）
#[test]
fn fits_that_no_longer_match_are_listed() {
    let sv = Session::new();
    let gauss = json!({"id": "sld", "power_w": 0.01,
                       "spectrum": {"gaussian": {"center_um": 0.84, "fwhm_um": 0.03}}});
    open(&sv, project(cat_camera("CAM-5M-GE"), gauss));
    let v = call(&sv, "waves_from_source", json!({"count": 3}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    assert_eq!(notices(&sv), Vec::new());
    let mut b = call(&sv, "doc_get", json!({}))["project"]["blocks"].clone();
    b[4]["sensor"]["catalog"]["part"] = json!("CAM-2M-SPEC");
    call(
        &sv,
        "doc_edit",
        json!({"ops": [{"op": "replace_blocks", "blocks": b}]}),
    );
    let n = notices(&sv);
    let want: Vec<Value> = call(&sv, "fit_check", json!({}))["notes"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(want.len(), 1);
    // 合わせた値の注意が頭に、替えたカメラの品の値の出どころがその後に
    assert_eq!(
        kinds(&n),
        [
            ("fit", None),
            ("catalog", Some(&Target::Block("cam".into())))
        ],
        "{n:?}"
    );
    assert_eq!(json!(n[0].text), want[0]);
}

/// 機構部品の当たり: 筒より太い玉は筒の壁に当たる（誤り）。部品を指す
#[test]
fn mechanical_parts_that_collide_point_at_the_part() {
    let text = std::fs::read_to_string(path("examples/projects/P19_tube_cage.json")).unwrap();
    let mut p: Value = serde_json::from_str(&text).unwrap();
    for m in p["mechanics"].as_array_mut().unwrap() {
        let f = m["source"]["user"]["path"]
            .as_str()
            .unwrap()
            .replace("../", "examples/");
        m["source"]["user"]["path"] = json!(path(&f));
    }
    let sv = Session::new();
    open(&sv, p.clone());
    let quiet = notices(&sv);
    assert!(
        quiet.iter().all(|x| x.kind != "mech" || !x.error),
        "{quiet:?}"
    );
    for s in p["blocks"][2]["source"]["surfaces"].as_array_mut().unwrap() {
        s["semi"] = json!(20.0);
    }
    open(&sv, p);
    let n = notices(&sv);
    let hit: Vec<_> = n.iter().filter(|x| x.kind == "mech" && x.error).collect();
    assert!(!hit.is_empty(), "{n:?}");
    assert!(
        hit.iter()
            .any(|x| x.target == Some(Target::Mech("tube".into()))),
        "{n:?}"
    );
}

/// 系の無い場では誤り
#[test]
fn notices_need_a_system() {
    let sv = Session::new();
    assert!(sv.call("notices", &json!({}), None).is_err());
    let sv = Session::new();
    open(&sv, project(cat_camera("CAM-5M-GE"), cat_source("SLD-840")));
    assert!(sv.call("notices", &json!({"x": 1}), None).is_err());
}
