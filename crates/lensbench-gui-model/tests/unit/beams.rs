//! 光束の組（[`lensbench_gui_model::beams`]）

use lensbench_gui_model::beams::{add_stray, added, path_of, problems, renamed, TurnPlaces};
use lensbench_project::doc_ops::apply;
use lensbench_project::{Beam, BeamRole, Project, TurnFace};
use serde_json::{json, Value};

fn sample(name: &str) -> Project {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let t = std::fs::read_to_string(root.join(name)).unwrap();
    serde_json::from_str(&t).unwrap()
}

/// 光束はプロジェクトの形のまま持ち、文書に書いて読み戻せる。誤りは一覧に出る
#[test]
fn beams_round_trip_through_the_project() {
    let mut p = sample("P6_states_focus_group.json");
    p.beams.clear();
    assert_eq!(added(&p).0, "beam1");
    let v = vec![
        Beam {
            name: "test".into(),
            path: Some("TR".into()),
            state: None,
            role: Some(BeamRole::Sample),
            source: None,
            turn: Vec::new(),
            analyze: true,
        },
        Beam {
            name: "ghost".into(),
            path: None,
            state: None,
            role: Some(BeamRole::Stray),
            source: None,
            turn: vec![TurnFace::lens("L1", 1)],
            analyze: false,
        },
    ];
    p.beams = v.clone();
    let j = serde_json::to_value(&p).unwrap();
    assert_eq!(
        j["beams"][1]["turn"],
        serde_json::json!({"block": "L1", "surface": 1})
    );
    let e: Vec<Beam> = serde_json::from_value(j["beams"].clone()).unwrap();
    assert_eq!(e, v);
    assert!(problems(&p, &v).is_empty());
    let mut bad = v;
    bad[1].name = "test".into();
    bad[0].state = Some("nowhere".into());
    let e = problems(&p, &bad);
    assert_eq!(e.len(), 2, "{e:?}");
    p.beams.clear();
    assert!(serde_json::to_value(&p).unwrap().get("beams").is_none());
}
/// 非順次の表から足す迷光の光束: 名前は stray1…、同じ光束は二度足さない
#[test]
fn add_stray_appends_once() {
    let mut p = sample("P19_tube_cage.json");
    p.beams.clear();
    let t = TurnFace::lens("L1", 1);
    let add = |p: &mut Project, path: Option<&str>, turn: Vec<TurnFace>| {
        let (name, ops) = add_stray(p, path.map(String::from), turn).unwrap();
        let added = !ops.is_empty();
        *p = apply(p, &ops).unwrap();
        (name, added)
    };
    assert_eq!(
        add(&mut p, Some("TT"), vec![t.clone()]),
        ("stray1".into(), true)
    );
    assert_eq!(
        add(&mut p, Some("TT"), vec![t.clone()]),
        ("stray1".into(), false)
    );
    assert_eq!(add(&mut p, None, vec![t.clone()]), ("stray2".into(), true));
    // 2 回の折り返しは別の光束で、プロジェクトには並びで書く
    let two = vec![
        t.clone(),
        TurnFace {
            surface: Some(0),
            ..t.clone()
        },
    ];
    assert_eq!(add(&mut p, None, two.clone()), ("stray3".into(), true));
    assert_eq!(add(&mut p, None, two), ("stray3".into(), false));
    assert_eq!(
        serde_json::to_value(&p).unwrap()["beams"][2]["turn"],
        serde_json::json!([{"block": "L1", "surface": 1}, {"block": "L1", "surface": 0}])
    );
    let v = &p.beams;
    assert_eq!(v.len(), 3);
    assert_eq!(v[0].role, Some(BeamRole::Stray));
    assert_eq!(problems(&p, v), Vec::<String>::new());
}

/// 折り返しの選び: BS は最後だけ、玉どうしなら面の番号を残し、「＋」は次の向きでたどれる面（戻る道は手前の面、
/// 往路は先の面）
#[test]
fn turns_go_to_reachable_surfaces() {
    let p = sample("P18_swap_two.json");
    let at = TurnPlaces::of(&p);
    let lenses: Vec<String> = at.choices(&[], 0).iter().map(ToString::to_string).collect();
    let (a, b) = (lenses[0].as_str(), lenses[1].as_str());
    let f = |block: &str, surface| TurnFace {
        pass: 2,
        ..TurnFace::lens(block, surface)
    };
    let next = |v: &[TurnFace]| {
        let t = at.next(v).unwrap();
        (t.block, t.surface, t.pass)
    };
    assert_eq!(next(&[f(b, 1)]), (b.into(), Some(0), 0));
    assert_eq!(next(&[f(b, 0)]), (a.into(), Some(0), 0));
    // 前の玉が無ければ同じ面のまま
    assert_eq!(next(&[f(a, 0)]), (a.into(), Some(0), 0));
    // 2 つ折り返したあとは往路: 先の面
    assert_eq!(next(&[f(b, 0), f(a, 0)]), (a.into(), Some(1), 0));
    assert_eq!(at.next(&[]), None);
    let mut v = vec![f(b, 1)];
    at.choose(&mut v, 0, Some(a.into()));
    assert_eq!(v, [f(a, 1)]);
    at.choose(&mut v, 1, Some(b.into()));
    assert_eq!(v[1], TurnFace::lens(b, 0));
    at.choose(&mut v, 0, None);
    assert_eq!(v, [TurnFace::lens(b, 0)]);
}

/// 経路の字は T と R だけ残す。使えない名前へは変えない
#[test]
fn paths_and_names_are_checked() {
    assert_eq!(path_of(" t-r "), Some("TR".into()));
    assert_eq!(path_of("x"), None);
    let mut p = sample("P19_tube_cage.json");
    p.beams = Vec::new();
    p.beams = added(&p).1;
    p.beams = added(&p).1;
    for bad in ["", "ref", "beam2"] {
        assert!(renamed(&p, 0, bad).is_err(), "{bad}");
    }
    let q = apply(&p, &renamed(&p, 0, "probe").unwrap()).unwrap();
    assert_eq!(q.beams[0].name, "probe");
}

/// 干渉縞の 2 つの光束の欄は、文書の状態と光束から選ぶ（参照の側は参照球も）。選ぶ物の無い文書・ほかの解析では変えない
#[test]
fn arms_are_picked_from_the_states_and_beams() {
    use lensbench_gui_base::argform::ArgSpec;
    let spec = |name: &str| ArgSpec {
        name: name.into(),
        ty: "str".into(),
        ..Default::default()
    };
    let specs = ["beam1", "mode", "beam2"].map(spec);
    let of = |cmd: &str, states: Value| {
        let mut v = json!({
            "format": "lensbench-project", "format_version": 2, "name": "t",
            "wavelengths": [{"um": 0.55}], "blocks": [],
            "aperture": {"type": "epd", "value": 1.0}, "fields": {"type": "angle", "points": []},
        });
        v["states"] = states;
        v["beams"] = json!([{"name": "b", "path": "T"}]);
        if v["states"].as_array().unwrap().is_empty() {
            v["beams"] = json!([]);
        }
        let p: Project = serde_json::from_value(v).unwrap();
        lensbench_gui_model::beams::arm_specs(cmd, &specs, &p)
    };
    let two = of("interference", json!([{"name": "s"}]));
    let got: Vec<_> = two
        .iter()
        .map(|s| (&*s.name, &*s.ty, s.choices.join(" ")))
        .collect();
    let want = [("beam1", "choice", "s b"), ("beam2", "choice", "ref s b")];
    assert_eq!(got, want.map(|(a, b, c)| (a, b, c.to_string())));
    assert_ne!(two[1].choice_text("ref"), "ref");
    assert_eq!(two[1].choice_text("s"), "s");
    // 状態も光束も無い文書でも、参照球は選べる
    let none = of("interference", json!([]));
    assert_eq!(none.len(), 1);
    assert_eq!(
        (&*none[0].name, none[0].choices.join(" ")),
        ("beam2", "ref".into())
    );
    assert!(of("spot", json!([{"name": "s"}])).is_empty());
}
