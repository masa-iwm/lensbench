//! 検出器のブロック（登録した種類、`lensbench_project::detectors`）: 読込・書き出し・展開・誤り
use lensbench_core::ext;
use lensbench_project::detectors::{self, DetectorKind};
use lensbench_project::{expand, Block, Env, ExpandOpts, Project};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root().join("examples/projects"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

fn check_toy(m: &Map<String, Value>) -> lensbench_core::Result<()> {
    for k in m.keys() {
        if k != "pixel" {
            return Err(format!("知らない項目 {k}").into());
        }
    }
    Ok(())
}

/// 試しの検出器を足した表の中で f を回す（プロセスの既定の表は変えない）
fn with_toy<R>(f: impl FnOnce() -> R) -> R {
    let mut e = (*ext::current()).clone();
    detectors::add(
        &mut e,
        DetectorKind {
            name: "toy_camera",
            doc: "試しの検出器",
            check: check_toy,
            schema: Some(|| json!({"type": "object", "properties": {"pixel": {"type": "number"}}, "additionalProperties": false})),
        },
    )
    .unwrap();
    ext::with(std::sync::Arc::new(e), f)
}

fn project(blocks: Value) -> Value {
    json!({
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": blocks,
    })
}

fn lens() -> Value {
    json!({"type": "lens", "id": "L1", "source": {"surfaces": [
        { "radius": 51.68, "t": 4, "medium": "N-BK7", "semi": 8 },
        {"radius": -51.68, "semi": 8}]}})
}

#[test]
fn detector_is_read_written_and_adds_no_surface() {
    with_toy(detector_is_read_written);
    // 表の外には漏れない
    assert!(detectors::get("toy_camera").is_none());
}

fn detector_is_read_written() {
    let det = json!({"type": "toy_camera", "id": "C", "pixel": 0.005});
    let v = project(json!([{"type": "stop", "semi": 2}, lens(), {"type": "air", "t": 48}, det]));
    let p = Project::from_json(&v.to_string()).unwrap();
    let d = p.detector().unwrap();
    assert_eq!((d.kind.as_str(), d.id.as_str()), ("toy_camera", "C"));
    assert_eq!(d.params["pixel"], json!(0.005));
    // 書き出しは元の形（"type" は種類の名前）
    let w: Value = serde_json::from_str(&p.to_json()).unwrap();
    assert_eq!(
        w["blocks"][3],
        json!({"type": "toy_camera", "id": "C", "pixel": 0.005})
    );
    assert_eq!(
        Project::from_json(&p.to_json()).unwrap().detector(),
        Some(d)
    );
    // 検出器を除いても同じ系
    let a = expand(&p, &env(), &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap();
    let mut q = p.clone();
    assert!(matches!(q.blocks.pop(), Some(Block::Detector(_))));
    assert_eq!(
        a.surfaces.len(),
        expand(&q, &env(), &ExpandOpts::default())
            .map(|x| x.system)
            .unwrap()
            .surfaces
            .len()
    );
    // 登録した種類はスキーマに載る
    let sc = lensbench_project::schema::schema("project").unwrap();
    let blocks = sc
        .pointer("/$defs/Block/oneOf")
        .unwrap()
        .as_array()
        .unwrap();
    assert!(blocks
        .iter()
        .any(|b| b.pointer("/properties/type/const") == Some(&json!("toy_camera"))));
    // 状態で登録した種類の項目を変えられる（スキーマも読む側も）。知らない項目はスキーマで誤り
    let val = jsonschema::validator_for(&sc).unwrap();
    let mut st = v.clone();
    st["states"] = json!([{"name": "S", "set": {"C": {"pixel": 0.01}}}]);
    assert!(val.is_valid(&st));
    Project::from_json(&st.to_string()).unwrap();
    st["states"][0]["set"]["C"] = json!({"pixle": 0.01});
    assert!(!val.is_valid(&st));
}

#[test]
fn detector_errors() {
    with_toy(detector_errors_in);
}

fn detector_errors_in() {
    // 種類の項目の誤り（登録した確かめ）
    let v = project(json!([lens(), {"type": "toy_camera", "nosie": 1}]));
    let e = Project::from_json(&v.to_string()).unwrap_err();
    assert!(e.message().unwrap_or_default().contains("nosie"), "{e}");
    // 登録していない種類
    let v = project(json!([lens(), {"type": "no_such_camera"}]));
    let e = Project::from_json(&v.to_string()).unwrap_err();
    assert!(
        e.message()
            .unwrap_or_default()
            .contains("unknown block type")
            && e.message().unwrap_or_default().contains("toy_camera"),
        "{e}"
    );
    // 群の中も確かめる
    let v = project(json!([{"type": "group", "blocks": [{"type": "no_such_camera"}]}]));
    assert!(Project::from_json(&v.to_string()).is_err());
    // 組み込みのブロックの誤りは今までどおりの説明
    let v = project(json!([{"type": "air"}]));
    let e = Project::from_json(&v.to_string()).unwrap_err();
    assert!(
        e.message()
            .unwrap_or_default()
            .contains("missing field `t`"),
        "{e}"
    );
    // 最後のブロックだけ
    let v = project(json!([{"type": "toy_camera"}, lens()]));
    let p = Project::from_json(&v.to_string()).unwrap();
    let e = expand(&p, &env(), &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap_err();
    assert!(e.message().unwrap_or_default().contains("detector"), "{e}");
    // 組み込みの名前は登録できない
    let mut x = lensbench_core::ext::Ext::default();
    assert!(detectors::add(
        &mut x,
        DetectorKind {
            name: "lens",
            doc: "",
            check: check_toy,
            schema: None,
        }
    )
    .is_err());
}

/// 経路の光が終わる並び（`rows::exit`）の最後に検出器を足すと、その経路で展開した系の検出器になる（見本の全部の
/// プロジェクトの、一覧に出る全部の経路。BS の口・往復・合流）。並びの無い終わり（口 A へ戻る）では検出器が無い
#[test]
fn a_detector_put_where_the_light_ends_is_on_the_path() {
    use lensbench_project::rows::{exit, Exit};
    let dir = root().join("examples/projects");
    let (mut ports, mut nested, mut back) = (0, 0, 0);
    // 輪（出た BS へ合流で戻る）
    let mut docs = vec![("ring".to_string(), crate::ring::ring(1.0, "c", true))];
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|f| f.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    for f in files {
        let p = Project::from_json(&std::fs::read_to_string(&f).unwrap()).unwrap();
        docs.push((f.display().to_string(), p));
    }
    for (name, p) in docs {
        let Ok(paths) = lensbench_project::paths(&p, &env()) else {
            continue; // カタログの要る見本
        };
        for path in paths {
            let mut q = p.clone();
            q.path = (!path.is_empty()).then(|| path.clone());
            let at = format!("{name} {path}");
            let e = exit(&q);
            let det = json!({"type": "camera", "id": "probe",
                "sensor": {"pixel_um": 5, "pixels": [10, 10], "qe": 1}});
            let det: Block = serde_json::from_value(det).unwrap();
            match q.exit_list_mut(&e) {
                Some(l) => {
                    if let Some(Block::Detector(_)) = l.last() {
                        l.pop();
                    }
                    l.push(det);
                }
                None => {
                    assert_eq!(e, Exit::Back, "{at}");
                    back += 1;
                    continue;
                }
            }
            if let Exit::Port { node, .. } = &e {
                ports += 1;
                nested += usize::from(node.0.len() > 1);
            }
            let x =
                expand(&q, &env(), &ExpandOpts::default()).unwrap_or_else(|e| panic!("{at}: {e}"));
            assert_eq!(
                x.detector.map(|d| d.id).as_deref(),
                Some("probe"),
                "{at} {e:?}"
            );
            assert_eq!(q.detector().map(|d| d.id.as_str()), Some("probe"), "{at}");
        }
    }
    eprintln!("ports {ports} nested {nested} back {back}");
    assert!(
        ports >= 8 && nested >= 2,
        "ports {ports} nested {nested} back {back}"
    );
}

/// OFF の BS・戻る鏡・群は経路を変えない（展開と同じ）: 並びの最後の検出器が、展開した系の検出器と同じ
#[test]
fn blocks_that_are_off_do_not_steer_the_light() {
    let air = || json!({"type": "air", "t": 20});
    let cam = |id: &str| {
        json!({"type": "camera", "id": id,
            "sensor": {"pixel_um": 5, "pixels": [10, 10], "qe": 1}})
    };
    let bs = |id: &str, b: Value, c: Value| {
        json!({"type": "splitter", "id": id, "form": "ideal", "ratio": 0.5,
            "ports": {"b": b, "c": c}})
    };
    let two = || bs("BS", json!([air(), cam("cb")]), json!([air(), cam("cc")]));
    let plain = || json!({"type": "splitter", "id": "B0", "form": "ideal", "ratio": 0.5});
    let group = |b: Value| json!({"type": "group", "id": "G", "blocks": b});
    let back = || json!({"type": "mirror", "id": "M", "back": true});
    let off = |mut v: Value| {
        v["on"] = json!(false);
        v
    };
    // 並び（絞りと空気の後）、経路、検出器
    let cases = [
        (json!([plain(), air(), two()]), "TR", Some("cc")),
        (json!([off(plain()), air(), two()]), "R", Some("cc")),
        (json!([off(plain()), air(), two()]), "T", Some("cb")),
        (
            json!([off(group(json!([plain()]))), air(), two()]),
            "R",
            Some("cc"),
        ),
        (json!([off(group(json!([two()])))]), "", None),
        (
            json!([off(group(json!([two()]))), cam("end")]),
            "",
            Some("end"),
        ),
        (
            json!([off(group(json!([back()]))), air(), two()]),
            "R",
            Some("cc"),
        ),
        (json!([off(two())]), "", Some("cb")),
        // OFF の BS（口 B）の先の BS が、1 つ目の文字を使う
        (
            json!([off(bs("B1", json!([air(), two()]), json!([air()])))]),
            "R",
            Some("cc"),
        ),
        // 口の最後の OFF の戻る鏡の後ろには置けない（下）
        (
            json!([bs(
                "B1",
                json!([air(), off(group(json!([back()])))]),
                json!([air()])
            )]),
            "T",
            None,
        ),
        (
            json!([bs("B1", json!([air(), off(back())]), json!([air()]))]),
            "T",
            None,
        ),
    ];
    for (blocks, path, want) in cases {
        let mut list = vec![json!({"type": "stop", "semi": 1}), air()];
        list.extend(blocks.as_array().unwrap().iter().cloned());
        let mut v = project(json!(list));
        if !path.is_empty() {
            v["path"] = json!(path);
        }
        let p = Project::from_json(&v.to_string()).unwrap();
        let at = format!("{path} {blocks}");
        let x = expand(&p, &env(), &ExpandOpts::default()).unwrap_or_else(|e| panic!("{at}: {e}"));
        assert_eq!(x.detector.map(|d| d.id).as_deref(), want, "{at}");
        assert_eq!(p.detector().map(|d| d.id.as_str()), want, "{at}");
        let e = lensbench_project::rows::exit(&p);
        let mirror = at.contains("\"B1\"") && at.contains("\"M\"");
        assert_eq!(
            e == lensbench_project::rows::Exit::Mirror,
            mirror,
            "{at} {e:?}"
        );
    }
}

/// 戻る鏡から BS へ戻った後に、光が並びの最後で終わらない経路では、検出器を置く所を決めない
#[test]
fn paths_that_come_back_twice_or_leave_a_plain_splitter_have_no_place() {
    use lensbench_project::rows::{exit, Exit};
    let cam = json!({"type": "camera", "id": "cd",
        "sensor": {"pixel_um": 5, "pixels": [10, 10], "qe": 1}});
    let air = json!({"type": "air", "t": 20});
    let back = |id: &str| json!({"type": "mirror", "id": id, "back": true});
    let plain = json!({"type": "splitter", "id": "B0", "form": "ideal", "ratio": 0.5});
    let doc = |c: Value, d: Value, path: &str| {
        let mut v = project(json!([{"type": "stop", "semi": 1}, air,
            {"type": "splitter", "id": "BS", "form": "ideal", "ratio": 0.5,
             "ports": {"b": [air], "c": c, "d": d}}]));
        v["path"] = json!(path);
        Project::from_json(&v.to_string()).unwrap()
    };
    // 口 D の先にも ON の戻る鏡
    let p = doc(json!([air, back("M")]), json!([air, back("N")]), "RTR");
    assert_eq!(exit(&p), Exit::Unknown);
    // 口 C の分岐の無い BS を、行きと戻りで同じ側へ通れば D の検出器、違えば外へ抜ける
    let c = json!([air, plain, air, back("M")]);
    for (path, want) in [
        ("RTTT", Some("cd")),
        ("RRRT", Some("cd")),
        ("RR", None),
        ("RTR", None),
        ("RRT", None),
    ] {
        let p = doc(c.clone(), json!([air, cam]), path);
        assert_eq!(p.detector().map(|d| d.id.as_str()), want, "{path}");
        assert_eq!(exit(&p) == Exit::Unknown, want.is_none(), "{path}");
        let x = expand(&p, &env(), &ExpandOpts::default());
        let got = x.ok().and_then(|x| x.detector).map(|d| d.id);
        assert_eq!(got.as_deref(), want, "{path}");
    }
}
