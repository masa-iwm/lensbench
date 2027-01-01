//! serve の `notices`: 読み込んだ文書の注意を 1 つの一覧に集める（合わせた値・カタログの品の値の出どころ・QE の無い
//! センサ・公称の波長だけの光源・機構部品・読んだときの注意）。注意ごとに指す物（ブロック・光源・光束・機構部品）が付く

use lensbench_engine::Session;
use lensbench_project::notices::{Notice, NoticesView, Target};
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

/// 状態がセンサを替えていれば、今の状態のセンサの注意だけが出る（替えられて使っていないセンサの注意は出ない）
#[test]
fn a_sensor_replaced_by_the_state_is_judged_as_replaced() {
    let mut p = project(cat_camera("CAM-2C-NOQE"), cat_source("SLD-840"));
    let good = json!({"pixel_um": 5, "pixels": [100, 100], "qe": 0.5});
    p["states"] = json!([{"name": "good", "set": {"cam": {"sensor": good}}}, {"name": "base"}]);
    let at = |p: &Value, state: Option<&str>| {
        let sv = Session::new();
        let mut q = json!({"project": p, "lens_catalogs": [path("examples/lenses/LBD")],
                           "glass_dirs": [path("tests/glass")]});
        if let Some(s) = state {
            q["state"] = json!(s);
        }
        call(&sv, "doc_set", q);
        notices(&sv)
    };
    let bad = [("no_qe", Some(&Target::Block("cam".into())))];
    assert_eq!(kinds(&at(&p, None)), bad);
    assert_eq!(kinds(&at(&p, Some("base"))), bad);
    assert_eq!(kinds(&at(&p, Some("good"))), []);
    // 逆に、状態だけが QE の無いカメラにするとき
    p["blocks"][4]["sensor"] = good;
    p["states"][0]["set"]["cam"]["sensor"] = cat_camera("CAM-2C-NOQE");
    assert_eq!(kinds(&at(&p, None)), []);
    assert_eq!(kinds(&at(&p, Some("good"))), bad);
}

/// カタログに無いガラスの代わりのモデルガラスは、使っている要素を指して出る。ガラスを替えれば消える
#[test]
fn model_glasses_standing_in_for_missing_ones_are_listed_while_used() {
    let mut p = project(
        json!({"pixel_um": 5, "pixels": [100, 100], "qe": 0.5}),
        cat_source("SLD-840"),
    );
    let model = json!({"n": 1.62, "v": 60.3});
    let surfaces = json!([{"radius": 50, "t": 3, "medium": model}, {"radius": -50}]);
    p["blocks"][2] = json!({"type": "lens", "id": "L", "source": {"surfaces": surfaces}});
    p["glass_stand_ins"] = json!([{"glass": "OLD9", "medium": model}]);
    let sv = Session::new();
    open(&sv, p.clone());
    let n = notices(&sv);
    assert_eq!(
        kinds(&n),
        [("model_glass", Some(&Target::Block("L".into())))],
        "{n:?}"
    );
    assert_eq!(
        n[0].text,
        "a model glass (1.62,60.3) stands in for glass OLD9, which was not in the catalogs"
    );
    p["blocks"][2]["source"]["surfaces"][0]["medium"] = json!("N-BK7");
    open(&sv, p);
    assert_eq!(notices(&sv), Vec::new());
}

/// 読んだときの注意: 取り込んだファイルの面を言う注意は、その取り込みを指す（文の頭にも取り込みの名前）
#[test]
fn notes_of_an_imported_file_point_at_the_import() {
    let dir = std::env::temp_dir().join(format!("lb_notice_import_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.zmx");
    // 解けない厚みのソルブ（近軸の周辺光線が光軸と交わらない）
    let z = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
             XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
             SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 100\n\
             SURF 1\n  STOP\n  TYPE PARAXIAL\n  CURV 0.0\n  PARM 1 100\n  PARM 2 1\n  DISZ 30\n  MAZH 0 0\n\
             SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    std::fs::write(&f, z).unwrap();
    let mut p = project(
        json!({"pixel_um": 5, "pixels": [100, 100], "qe": 0.5}),
        cat_source("SLD-840"),
    );
    p["blocks"][2] = json!({"type": "import", "id": "front",
                            "source": {"file": {"path": f.display().to_string()}}});
    let sv = Session::new();
    open(&sv, p.clone());
    let n = notices(&sv);
    assert_eq!(
        kinds(&n),
        [("load", Some(&Target::Block("front".into())))],
        "{n:?}"
    );
    assert!(n[0].text.starts_with("import front: "), "{n:?}");
    // id の無い取り込みは、文の頭がファイル。指す物なし
    p["blocks"][2].as_object_mut().unwrap().remove("id");
    open(&sv, p);
    let n = notices(&sv);
    assert_eq!(kinds(&n), [("load", None)], "{n:?}");
    assert!(
        n[0].text.starts_with("import ") && n[0].text.contains("a.zmx: "),
        "{n:?}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// `.zmx` の一部を取り込んだとき、範囲の外からのピックアップと外に関わるソルブの注意は、ファイルの面の番号を言う。
/// システムの同じ番号の面（ここでは玉 L2）ではなく、取り込んだブロックを指す
#[test]
fn notes_of_an_imported_range_point_at_the_import() {
    let dir = std::env::temp_dir().join(format!("lb_notice_range_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("t.zmx");
    // 面 5 の曲率は面 1 から、面 4 の曲率は中心を面 1 の頂点に置くソルブで決まる
    let z = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 8\nFTYP 0 0 1 1 0 0 0\n\
             XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
             SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
             SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n\
             SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 30\n\
             SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 2\n\
             SURF 4\n  TYPE STANDARD\n  CURV -0.0277 9 1 0 0 \"\"\n  DISZ 3\n  GLAS ___BLANK 1 0 1.6 0 0 0 0 0 0\n\
             SURF 5\n  TYPE STANDARD\n  CURV 0.02 4 1 1 0 \"\"\n  DISZ 40\n\
             SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    std::fs::write(&f, z).unwrap();
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 50, "t": 3, "medium": "N-BK7"}, {"radius": -50}]}})
    };
    let mut p = project(
        json!({"pixel_um": 5, "pixels": [100, 100], "qe": 0.5}),
        cat_source("SLD-840"),
    );
    p["blocks"] = json!([
        {"type": "stop", "semi": 4},
        lens("L1"),
        {"type": "air", "t": 2},
        lens("L2"),
        {"type": "air", "t": 2},
        {"type": "import", "id": "Z",
         "source": {"file": {"path": f.display().to_string(), "from": 3, "to": 5}}},
        {"type": "air", "t": 20},
        p["blocks"][4].clone()
    ]);
    // ファイルの面の番号を言う注意（ピックアップとソルブ）
    let of_file = |sv: &Session| -> Vec<Notice> {
        let n = notices(sv);
        let n: Vec<_> = n
            .into_iter()
            .filter(|x| x.text.contains("outside the range"))
            .collect();
        assert!(n.iter().any(|x| x.text.contains("is a pickup")), "{n:?}");
        assert!(n.iter().any(|x| x.text.contains("the solve of")), "{n:?}");
        n
    };
    let sv = Session::new();
    open(&sv, p.clone());
    for x in of_file(&sv) {
        assert_eq!(x.target, Some(Target::Block("Z".into())), "{x:?}");
        assert!(
            x.text.starts_with("import Z: surface 5 ")
                || x.text.starts_with("import Z: the solve of surface 4 "),
            "{x:?}"
        );
    }
    // id の無い取り込みは指す物なし（L2 を指さない）
    p["blocks"][5].as_object_mut().unwrap().remove("id");
    open(&sv, p);
    for x in of_file(&sv) {
        assert_eq!(x.target, None, "{x:?}");
        assert!(x.text.contains("t.zmx: "), "{x:?}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// ミラーのクリア半径は光線を切らないので、縁の外で反射する光があれば、注意の一覧と解析の結果に注意を出す（そのミラーを
/// 指す）。足りる大きさ・自動の半径・開口を付けたミラー・縁で切らない設定では出さない
#[test]
fn light_reflected_outside_a_mirror_is_noted() {
    let sv = Session::new();
    let doc = |mirror: Value, clip: bool| {
        json!({
            "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "epd", "value": 50},
            "fields": {"type": "angle", "points": [[0, 0], [0, 1]]},
            "floating_clip": clip,
            "blocks": [
                {"type": "stop"},
                {"type": "air", "t": 100},
                {"type": "mirror", "id": "M", "fold": [45, 0], "surface": mirror},
                {"type": "air", "t": 100}
            ]
        })
    };
    let found = |mirror: Value, clip: bool| {
        open(&sv, doc(mirror, clip));
        let l: Vec<_> = (notices(&sv).into_iter())
            .filter(|n| n.kind == "spill")
            .collect();
        let v = call(&sv, "analyze", json!({"cmd": "spot"}));
        let w = v["warnings"].to_string();
        assert_eq!(!l.is_empty(), w.contains("outside the clear radius"), "{w}");
        assert!(l.iter().all(|n| w.contains(&n.text)), "{w}");
        assert!(l.len() <= 1, "{l:?}");
        (l.into_iter().next(), v["fields"].clone())
    };
    let (n, small) = found(json!({"semi": 5}), true);
    let n = n.expect("a note");
    assert!(!n.error);
    assert_eq!(n.target, Some(Target::Block("M".into())));
    // 45° の鏡の上の光束は 25·√2 = 35.36 mm まで広がる。視野 2（1°）はさらに外
    assert!(
        n.text.contains("of field 2 ") && n.text.contains("clear radius 5.0000 mm"),
        "{}",
        n.text
    );
    let far: f64 = n
        .text
        .split("out to ")
        .nth(1)
        .and_then(|t| t.split(' ').next())
        .unwrap()
        .parse()
        .unwrap();
    assert!(far > 36.0 && far < 40.0, "{far}");
    lensbench_lang::register();
    let ja = lensbench_core::i18n::translate(&n.text);
    assert!(ja.contains("クリア半径 5.0000 mm の外"), "{ja}");
    // 計算の約束は変えない: 大きいミラーと同じ結果
    let (none, large) = found(json!({"semi": 60}), true);
    assert_eq!(none, None);
    assert_eq!(small, large);
    assert_eq!(found(json!({"semi": "auto"}), true).0, None);
    assert_eq!(found(json!({}), true).0, None);
    assert_eq!(found(json!({"semi": 5}), false).0, None);
    let ap = json!({"semi": 5, "aperture": {"type": "circular", "max": 5}});
    assert_eq!(found(ap, true).0, None);
}

/// 中空のダハの面からはみ出す光の注意は、プリズムで直せること（大きさと `clip`）を言う。大きくするか `clip` を立てれば消える
#[test]
fn light_reflected_outside_a_hollow_roof_names_what_a_prism_has() {
    let sv = Session::new();
    let found = |size: f64, clip: bool| {
        let doc = json!({
            "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "epd", "value": 30},
            "blocks": [
                {"type": "stop"},
                {"type": "air", "t": 50},
                {"type": "prism", "id": "V", "kind": "roof", "size": size, "clip": clip},
                {"type": "air", "t": 50}
            ]
        });
        open(&sv, doc);
        (notices(&sv).into_iter())
            .filter(|n| n.kind == "spill")
            .collect::<Vec<_>>()
    };
    let l = found(15.0, false);
    assert!(!l.is_empty());
    lensbench_lang::register();
    for n in &l {
        assert_eq!(n.target, Some(Target::Block("V".into())));
        assert!(
            n.text.contains("make the prism larger") && !n.text.contains("clear radius"),
            "{}",
            n.text
        );
        let ja = lensbench_core::i18n::translate(&n.text);
        assert!(ja.contains("プリズムを大きくするか"), "{ja}");
    }
    assert_eq!(found(40.0, false), []);
    assert_eq!(found(15.0, true), []);
}

/// 光束が玉より太く、光線の多くが玉の縁で切れる系は、注意の一覧と解析の結果に注意を出す（一番多く切る要素を指す）。
/// 細い光束と、絞り・遮蔽でわざと切る系は出さない
#[test]
fn a_beam_wider_than_the_lens_is_noted() {
    let sv = Session::new();
    let doc = |epd: f64, before: Value| {
        json!({
            "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "epd", "value": epd},
            "glass_catalogs": ["SCHOTT"],
            "blocks": [
                before,
                {"type": "air", "t": 5},
                {"type": "lens", "id": "L", "source": {"surfaces": [
                    {"c": 0.01, "t": 5, "medium": "N-BK7", "semi": 12.7},
                    {"c": 0, "semi": 12.7}
                ]}},
                {"type": "air", "t": 190}
            ]
        })
    };
    let found = |sv: &Session| {
        let n = notices(sv).into_iter().find(|n| n.kind == "overfill");
        let v = call(sv, "analyze", json!({"cmd": "spot"}));
        let w = v["warnings"].to_string();
        let on = n.as_ref().is_some_and(|n| w.contains(&n.text));
        assert_eq!(on, n.is_some(), "{w}");
        assert_eq!(on, w.contains("don't get through"), "{w}");
        n
    };
    let stop = json!({"type": "stop", "semi": 60});
    open(&sv, doc(100.0, stop.clone()));
    let n = found(&sv).expect("a note");
    assert!(!n.error);
    assert_eq!(n.target, Some(Target::Block("L".into())));
    assert!(
        n.text.contains("diameter 25.4000 mm") && n.text.contains("diameter is 100.0000 mm"),
        "{}",
        n.text
    );
    // レンズの前の面が絞りでも、その縁で切れる分を数える
    let mut own = doc(100.0, stop.clone());
    own["blocks"].as_array_mut().unwrap().drain(..2);
    own["blocks"][0]["stop"] = json!(0);
    open(&sv, own);
    let n = found(&sv).expect("a note");
    assert_eq!(n.target, Some(Target::Block("L".into())));
    open(&sv, doc(20.0, stop));
    assert_eq!(found(&sv), None);
    // 前に置いた中心の遮蔽がほとんどを止める
    let block = json!({"type": "surfaces", "id": "O", "stop": 0, "surfaces": [
        {"c": 0, "aperture": {"type": "circular", "min": 9, "max": 60}}
    ]});
    open(&sv, doc(20.0, block));
    assert_eq!(found(&sv), None);
}

/// 光線が縁でなく、伝わらない回折の次数か全反射で止まる系の注意は、面の大きさ（光線が届かないと 0）でなくその理由を言う
#[test]
fn a_note_on_lost_rays_names_the_reason() {
    lensbench_lang::register();
    let sv = Session::new();
    let text = |surfaces: Value| {
        let doc = json!({
            "wavelengths": [{"um": 0.8}],
            "aperture": {"type": "epd", "value": 4},
            "glass_catalogs": ["SCHOTT"],
            "blocks": [
                {"type": "stop"},
                {"type": "air", "t": 5},
                {"type": "surfaces", "id": "G", "surfaces": surfaces},
                {"type": "air", "t": 10}
            ]
        });
        open(&sv, doc);
        let n = (notices(&sv).into_iter())
            .find(|n| n.kind == "overfill")
            .expect("a note");
        assert_eq!(n.target, Some(Target::Block("G".into())));
        assert!(!n.text.contains("diameter"), "{}", n.text);
        let v = call(&sv, "analyze", json!({"cmd": "spot"}));
        assert!(v["warnings"].to_string().contains(&n.text), "{v}");
        (lensbench_core::i18n::translate(&n.text), n.text)
    };
    // 1.3 本/µm × 0.8 µm > 1: 垂直に当てると 1 次は出ない
    let (ja, en) = text(json!([
        {"c": 0, "action": {"grating": {"lines_per_mm": 1300, "order": 1}}}
    ]));
    assert!(en.starts_with("100 %") && en.contains("evanescent"), "{en}");
    assert!(ja.contains("回折の次数が伝わりません"), "{ja}");
    // 平らな面から入り、出る面が 50° 傾いている（N-BK7 の臨界角は約 41°）
    let (ja, en) = text(json!([
        {"c": 0, "t": 5, "medium": "N-BK7"},
        {"c": 0, "shape": "tilted", "tilted": {"tan": [0, 1.19]}}
    ]));
    assert!(en.contains("total internal reflection"), "{en}");
    assert!(ja.contains("全反射します"), "{ja}");
}

/// 室温から遠い温度では、屈折率が外挿になる注意を注意の一覧と解析の結果に出す。ふつうの温度と、屈折率を環境に合わせない系には出さない
#[test]
fn a_far_temperature_is_noted() {
    let sv = Session::new();
    let found = |env: Value| -> Vec<Notice> {
        let mut p = project(
            json!({"pixel_um": 5, "pixels": [100, 100], "qe": 0.5}),
            cat_source("SLD-840"),
        );
        let lens = json!({"type": "lens", "id": "G", "source": {"surfaces": [
            {"radius": 50, "t": 5, "medium": "N-BK7"}, {"radius": -50}]}});
        p["blocks"].as_array_mut().unwrap().insert(2, lens);
        p["environment"] = env;
        open(&sv, p);
        let n = notices(&sv).into_iter();
        n.filter(|n| n.kind == "temperature").collect()
    };
    let n = found(json!({"temperature_c": 500, "adjust_index": true}));
    assert!(n.len() == 1 && n[0].text.contains("500 °C"), "{n:?}");
    let v = call(&sv, "analyze", json!({"cmd": "spot"}));
    assert!(v["warnings"].to_string().contains(&n[0].text), "{v}");
    assert!(found(json!({"temperature_c": 60, "adjust_index": true})).is_empty());
    assert!(found(json!({"temperature_c": 500, "adjust_index": false})).is_empty());
}

/// ガラスの厚みが負の系は計算が通ってしまうので、注意の一覧と解析の結果で、その面を持つ要素を指す。鏡で戻る系の負の
/// 厚み・ガラスの中で折る系には出さない
#[test]
fn a_negative_glass_thickness_is_noted() {
    let sv = Session::new();
    let found = |sv: &Session| -> Vec<Notice> {
        let n = notices(sv).into_iter();
        n.filter(|n| n.kind == "glass_thickness").collect()
    };
    let doc = |t: f64, surfaces: Value| {
        let mut p = project(
            json!({"pixel_um": 5, "pixels": [100, 100], "qe": 0.5}),
            cat_source("SLD-840"),
        );
        let lens = json!({"type": "lens", "id": "G", "source": {"surfaces": surfaces}});
        let blocks = p["blocks"].as_array_mut().unwrap();
        blocks.splice(2..2, [lens, json!({"type": "air", "t": t})]);
        p
    };
    let lens = |t: f64| json!([{"radius": 50, "t": t, "medium": "N-BK7"}, {"radius": -50}]);
    open(&sv, doc(10.0, lens(-5.0)));
    let n = found(&sv);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!(n[0].target, Some(Target::Block("G".into())));
    assert!(!n[0].error && n[0].text.contains("(-5 mm)"), "{n:?}");
    let v = call(&sv, "analyze", json!({"cmd": "spot"}));
    assert!(v["warnings"].to_string().contains(&n[0].text), "{v}");
    open(&sv, doc(10.0, lens(5.0)));
    assert!(found(&sv).is_empty());
    // 接合の 2 枚目だけが負なら、その面だけ
    let two = json!([
        {"radius": 50, "t": 5, "medium": "N-BK7"}, {"radius": -50, "t": -2, "medium": "F2"}, {"radius": -80}
    ]);
    open(&sv, doc(10.0, two));
    let n = found(&sv);
    assert!(n.len() == 1 && n[0].text.contains("(-2 mm)"), "{n:?}");

    let cats: Vec<_> = std::fs::read_dir(path("examples/lenses"))
        .unwrap()
        .map(|d| d.unwrap().path())
        .filter(|d| d.is_dir())
        .collect();
    // 空気は、次の玉までの合計が負のときだけ（虚像の側の像面までは見ない）
    let gaps = |a: f64, b: f64| {
        let mut p = doc(a, lens(5.0));
        let blocks = p["blocks"].as_array_mut().unwrap();
        let next = json!({"type": "lens", "id": "H", "source": {"surfaces": lens(5.0)}});
        let dummy = json!({"type": "surfaces", "id": "D", "surfaces": [{}]});
        blocks.splice(
            4..4,
            [
                dummy,
                json!({"type": "air", "t": b}),
                next,
                json!({"type": "air", "t": -30}),
            ],
        );
        open(&sv, p);
        let n = notices(&sv).into_iter();
        n.filter(|n| n.kind == "overlap").collect::<Vec<_>>()
    };
    assert!(gaps(-4.0, 14.0).is_empty());
    let n = gaps(-4.0, 1.0);
    assert!(n.len() == 1 && n[0].text.contains("(-3 mm)"), "{n:?}");
    assert_eq!(n[0].target, Some(Target::Block("G".into())));

    for f in std::fs::read_dir(path("examples/projects")).unwrap() {
        let f = f.unwrap().path();
        if f.extension().is_some_and(|x| x == "json") {
            let p = json!({"file": f, "lens_catalogs": cats,
                           "glass_dirs": [path("tests/glass")]});
            call(&sv, "load", p);
            let bad = |n: &Notice| ["glass_thickness", "overlap"].contains(&n.kind.as_str());
            assert!(!notices(&sv).iter().any(bad), "{}", f.display());
        }
    }
}

/// 要素に書いた膜の名前がどこにも無ければ、その要素を指して出る（黙って膜なしになるのでも、計算するまで分からないのでもない）
#[test]
fn coatings_without_data_are_listed() {
    let mut p = project(
        json!({"pixel_um": 5, "pixels": [100, 100], "qe": 0.5}),
        cat_source("SLD-840"),
    );
    let surfaces =
        json!([{"radius": 50, "t": 3, "medium": "N-BK7", "coating": "abc"}, {"radius": -50}]);
    p["blocks"][2] = json!({"type": "lens", "id": "L", "source": {"surfaces": surfaces}});
    let sv = Session::new();
    open(&sv, p.clone());
    let n = notices(&sv);
    assert_eq!(
        kinds(&n),
        [("coating", Some(&Target::Block("L".into())))],
        "{n:?}"
    );
    assert!(
        n[0].text.starts_with("coating abc has no data"),
        "{}",
        n[0].text
    );
    for c in ["-", "I.95", ""] {
        p["blocks"][2]["source"]["surfaces"][0]["coating"] = json!(c);
        open(&sv, p.clone());
        assert_eq!(notices(&sv), Vec::new(), "{c}");
    }
}

/// 途中で止まる ZPL マクロのソルブは誤りの行で、要素を指す。マクロを直すと消える。面の操作で付けたソルブでも（直す前は
/// .zmx を読んだときだけ、読んだときの注意として出た）
#[test]
fn a_macro_solve_that_stops_is_an_error_of_its_element() {
    let sv = Session::default();
    let doc = |source: &str| {
        let mut p = project(
            json!({"pixels": [100, 100], "pixel_um": 5, "qe": [[0.4, 0.5], [0.8, 0.5]]}),
            json!({"id": "src", "power_w": 0.001, "spectrum": {"gaussian": {"center_um": 0.6328, "fwhm_um": 0.001}}}),
        );
        p["macros"] = json!([{"name": "BAD", "source": source}]);
        p["blocks"][2] = json!({"type": "lens", "id": "L", "source": {"surfaces": [
            {"radius": 50, "t": 3, "medium": "N-BK7", "semi": 5}, {"radius": -40, "semi": 5}]},
            "surface_ops": [{"op": "add_solve", "surface": 1, "kind": "macro_curv", "param": 0}]});
        p
    };
    open(&sv, doc("x = nosuchvar\nSOLVERETURN 1\n"));
    let n = notices(&sv);
    let m: Vec<_> = (n.iter())
        .filter(|x| x.text.contains("stopped with an error"))
        .collect();
    assert_eq!(m.len(), 1, "{n:?}");
    assert_eq!((m[0].kind.as_str(), m[0].error), ("macro", true));
    assert_eq!(m[0].target, Some(Target::Block("L".into())));
    assert!(m[0].text.contains("BAD of surface"), "{}", m[0].text);
    open(&sv, doc("SOLVERETURN 0.01\n"));
    let n = notices(&sv);
    assert!(!n.iter().any(|x| x.kind == "macro"), "{n:?}");
}

/// 置き場から取れない膜は、同じ理由なら 1 行にまとめ、理由が違えば分ける
#[test]
fn coatings_lost_for_one_reason_share_a_line() {
    // この試験だけの名前の膜（ほかの試験の膜には答えない）
    lensbench_core::coating::set_remote_loader(|_, name| match name {
        "LOSTX" | "LOSTZ" => Err("no network".into()),
        "LOSTY" => Err("no space".into()),
        _ => Ok(None),
    });
    let dir = std::env::temp_dir().join(format!("lb_lost_coatings_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("own.dat");
    std::fs::write(&file, "").unwrap();
    let mut p = project(
        json!({"pixel_um": 5, "pixels": [100, 100], "qe": 0.5}),
        cat_source("SLD-840"),
    );
    p["coating_file"] = json!(file);
    let lens = |id: &str, a: &str, b: &str| {
        let s = json!([{"radius": 50, "t": 3, "medium": "N-BK7", "coating": a},
                       {"radius": -50, "coating": b}]);
        json!({"type": "lens", "id": id, "source": {"surfaces": s}})
    };
    p["blocks"][2] = lens("L", "LOSTX", "LOSTY");
    p["blocks"][3] = json!({"type": "air", "t": 2});
    let camera = p["blocks"][4].clone();
    p["blocks"][4] = lens("M", "LOSTZ", "LOSTX");
    let blocks = p["blocks"].as_array_mut().unwrap();
    blocks.push(json!({"type": "air", "t": 50}));
    blocks.push(camera);
    let sv = Session::new();
    open(&sv, p);
    let n = notices(&sv);
    std::fs::remove_dir_all(&dir).ok();
    let at = Target::Block("L".into());
    assert_eq!(kinds(&n), [("coating", Some(&at)); 2], "{n:?}");
    assert!(n[0].text.contains("(no network)") && n[0].text.contains(": LOSTX, LOSTZ."));
    assert!(n[1].text.contains("(no space)") && n[1].text.contains(": LOSTY."));
}
