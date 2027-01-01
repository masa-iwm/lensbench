//! 実行の結果を文書に入れる決まりの試験: 最適化（置き換えたガラス）とズーム軌跡

use lensbench_design::views::{GlassChangeView, GlassView, OptimizeView};
use lensbench_gui_model::run_apply::opt::{
    glass_writes, plan_glass, result_glass_configs, result_resets, GlassApply,
};
use lensbench_gui_model::run_apply::opt_states::{refusal, state_values};
use lensbench_project::Project;
use serde_json::{json, Value};

/// 結果の置き換えたガラス: 面ごとに最後の材料、元に戻すときは最初の材料
#[test]
fn result_glasses_first_and_last() {
    let ch = |j: usize, from: &str, to: &str| GlassChangeView {
        surface: j,
        from: from.into(),
        to: to.into(),
        ..Default::default()
    };
    let r = OptimizeView {
        glass: Some(GlassView {
            changes: vec![
                ch(1, "1.6,58", "N-SK16"),
                ch(3, "F2", "N-F2"),
                ch(1, "N-SK16", "N-SK14"),
            ],
            materials: vec![(1, "N-SK14".into()), (3, "N-F2".into())],
            ..Default::default()
        }),
        ..Default::default()
    };
    let one = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    assert_eq!(
        result_glass_configs(&r, 0),
        vec![
            GlassApply {
                surface: 1,
                per: vec![one("1.6,58", "N-SK14")]
            },
            GlassApply {
                surface: 3,
                per: vec![one("F2", "N-F2")]
            },
        ]
    );
    assert!(result_glass_configs(&OptimizeView::default(), 1).is_empty());
}

/// 構成ごとの置き換え: 構成ごとの最後の材料と、置き換えなかった構成は None。固定の dn・disp は 0 にし、元に戻すときは前の値
#[test]
fn result_glasses_configs_and_resets() {
    let r = OptimizeView {
        glass: Some(GlassView {
            changes: vec![
                GlassChangeView {
                    surface: 3,
                    from: "1.7,30".into(),
                    to: "N-F2".into(),
                    configs: Some(vec![2]),
                    ..Default::default()
                },
                GlassChangeView {
                    surface: 6,
                    from: "N-SK16".into(),
                    to: "N-SK14".into(),
                    configs: Some(vec![1, 3]),
                    ..Default::default()
                },
            ],
            materials: vec![(3, "F2".into()), (6, "N-SK14".into())],
            config_materials: vec![(3, vec!["F2".into(), "N-F2".into(), "F2".into()])],
            reset: vec![("6.dn".into(), 0.01)],
            ..Default::default()
        }),
        ..Default::default()
    };
    let one = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    assert_eq!(
        result_glass_configs(&r, 3),
        vec![
            GlassApply {
                surface: 3,
                per: vec![None, one("1.7,30", "N-F2"), None]
            },
            GlassApply {
                surface: 6,
                per: vec![one("N-SK16", "N-SK14"), None, one("N-SK16", "N-SK14")]
            },
        ]
    );
    assert_eq!(result_resets(&r), vec![("6.dn".to_string(), 0.0)]);
}

/// 状態への置き換えの書き方: 基本の系にも書く・状態だけに書く・前のガラスが分からない状態があるとき
#[test]
fn plan_glass_writes_base_and_states() {
    let s = |x: &str| x.to_string();
    let users = |v: &[(&str, usize)]| v.iter().map(|(n, c)| (s(n), *c)).collect::<Vec<_>>();
    let hits = |v: &[(&str, &str, &str)]| {
        v.iter()
            .map(|(n, a, b)| (s(n), s(a), s(b)))
            .collect::<Vec<_>>()
    };
    // 面の材料に従う状態がどれも同じガラスに: 面の材料だけ（上書きを持つ C はその上書き）
    let p = plan_glass(
        &users(&[("A", 1), ("B", 1)]),
        &hits(&[("A", "X", "Y"), ("B", "X", "Y"), ("C", "Z", "W")]),
        1,
        false,
    );
    assert_eq!(p.base, Some((s("X"), s("Y"))));
    assert_eq!(p.writes, vec![(s("C"), s("W"))]);
    // 違うガラスに: 面は基本の構成の最初の状態 A のガラス、B は上書き
    let u = users(&[("A", 1), ("B", 1)]);
    let h = hits(&[("A", "X", "Y"), ("B", "X", "V")]);
    let p = plan_glass(&u, &h, 1, false);
    assert_eq!(p.base, Some((s("X"), s("Y"))));
    assert_eq!(p.writes, vec![(s("B"), s("V"))]);
    // 状態だけに書く
    let p = plan_glass(&u, &h, 1, true);
    assert_eq!(p.base, None);
    assert_eq!(p.writes, vec![(s("A"), s("Y")), (s("B"), s("V"))]);
    assert!(!p.base_kept);
    // 置き換えなかった状態 D（同じ構成）は前のガラスで上書きして保つ
    let p = plan_glass(
        &users(&[("A", 1), ("D", 1)]),
        &hits(&[("A", "X", "Y")]),
        1,
        false,
    );
    assert_eq!(p.base, Some((s("X"), s("Y"))));
    assert_eq!(p.writes, vec![(s("D"), s("X"))]);
    // 置き換えなかった状態 E が別の構成: 前のガラスが分からないので状態だけ
    let p = plan_glass(
        &users(&[("A", 1), ("B", 2), ("E", 3)]),
        &hits(&[("A", "X", "Y"), ("B", "Z", "V")]),
        1,
        false,
    );
    assert_eq!(p.base, None);
    assert!(p.base_kept);
    assert_eq!(p.writes, vec![(s("A"), s("Y")), (s("B"), s("V"))]);
    // 基本の構成の状態を置き換えなかった: 基本の系はそのまま
    let p = plan_glass(
        &users(&[("A", 1), ("B", 2)]),
        &hits(&[("B", "Z", "V")]),
        1,
        false,
    );
    assert_eq!(p.base, None);
    assert!(!p.base_kept);
    assert_eq!(p.writes, vec![(s("B"), s("V"))]);
}

/// 玉 L1・群 G・玉 L2 と間隔 d1・d2。状態 a は基本のまま、b は G と d2 を、c は G を変えている
fn zoomed() -> Project {
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 50.0, "t": 3.0, "medium": "N-BK7"}, {"radius": -50.0}]}})
    };
    let set = json!({"G": {"shift": 2.0}, "d2": {"t": 7.0},
        "L2": {"surface_edits": [{"surface": 0, "set": {"radius": 40}}]}});
    let p = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [lens("L1"), {"type": "air", "id": "d1", "t": 5.0},
            {"type": "group", "id": "G", "blocks": [lens("L3")]},
            {"type": "air", "id": "d2", "t": 6.0}, lens("L2"), {"type": "air", "id": "back", "t": 40.0}],
        "states": [{"name": "a"}, {"name": "b", "set": set}, {"name": "c", "set": {"G": {"shift": 5.0}}}],
    });
    Project::from_json(&p.to_string()).unwrap()
}

/// 変数 (名前, 値, 効く状態の番号) の結果。開いている系に効くのは、状態 1 に効く物
fn result(vars: &[(&str, f64, Option<&[usize]>)]) -> OptimizeView {
    OptimizeView {
        names: vars.iter().map(|v| v.0.into()).collect(),
        own: vars.iter().map(|v| v.1).collect(),
        configs: vars.iter().map(|v| v.2.map(<[usize]>::to_vec)).collect(),
        applicable: vars
            .iter()
            .map(|v| v.2.is_none_or(|c| c.contains(&1)))
            .collect(),
        ..Default::default()
    }
}

/// 状態を並べた結果は、開いている状態によらず、効いたどの状態でもその値になるように書く
#[test]
fn results_over_states_go_to_the_states_they_were_solved_for() {
    let t = zoomed();
    let all = ["a", "b", "c"].map(String::from);
    let at = |p: &Project, n: &str| {
        let q = p.with_state(n).unwrap();
        let v = serde_json::to_value(&q.blocks).unwrap();
        [&v[1]["t"], &v[2]["shift"], &v[3]["t"]].map(|x| x.as_f64().unwrap_or(0.0))
    };
    let put = |r: &OptimizeView, states: &[String], shown: Option<&str>| {
        let v = state_values(&t, r, states, shown)?;
        let p = lensbench_project::doc_ops::apply(&t, &v.ops)?;
        Ok::<_, String>((p, v.rest))
    };
    let r = result(&[
        ("d1.t", 8.0, None),
        ("G.shift", 0.5, Some(&[1])),
        ("G.shift", 2.5, Some(&[2])),
        ("G.shift", 5.5, Some(&[3])),
        ("d2.t", 6.5, Some(&[1, 3])),
        ("d2.t", 7.5, Some(&[2])),
        ("L1:0.c", 0.01, None),
    ]);
    for shown in [None, Some("a"), Some("b")] {
        let (p, rest) = put(&r, &all, shown).unwrap();
        assert_eq!(at(&p, "a"), [8.0, 0.5, 6.5]);
        assert_eq!(at(&p, "b"), [8.0, 2.5, 7.5]);
        assert_eq!(at(&p, "c"), [8.0, 5.5, 6.5]);
        // 共通の値は基本に書き、状態の値を増やさない
        assert!(p.states.iter().all(|s| !s.set.contains_key("d1")));
        assert_eq!(rest, [("L1:0.c".to_string(), 0.01)]);
    }
    // 並べたほかの状態も基本に従うなら、基本は変えずに、効いた状態の値にする
    let (p, _) = put(&result(&[("d1.t", 9.0, Some(&[2]))]), &all, None).unwrap();
    assert_eq!(["a", "b", "c"].map(|n| at(&p, n)[0]), [5.0, 9.0, 5.0]);
    // 開いている状態だけを回したときも、その状態の群の移動に入る（間隔は面の表と同じ所へ）
    let one = result(&[("G.shift", 3.0, None), ("d2.t", 6.0, None)]);
    let (p, rest) = put(&one, &[], Some("b")).unwrap();
    assert_eq!(["a", "b", "c"].map(|n| at(&p, n)[1]), [0.0, 3.0, 5.0]);
    assert_eq!(rest, [("d2.t".to_string(), 6.0)]);
    // 間隔は負の結果もそのまま入る（共通の値も、状態の値も）
    let neg = result(&[("d1.t", -1.5, None), ("d2.t", -2.5, Some(&[2]))]);
    let (p, _) = put(&neg, &all, None).unwrap();
    assert_eq!(["a", "b", "c"].map(|n| at(&p, n)[0]), [-1.5; 3]);
    assert_eq!(["a", "b", "c"].map(|n| at(&p, n)[2]), [6.0, -2.5, 6.0]);
}

/// 結果を入れられない変数は、回す前に理由を出す。群の移動・間隔は断らない
#[test]
fn variables_that_cannot_be_applied_are_refused_before_the_run() {
    let mut t = zoomed();
    t.states[2].set.insert(
        "L1".into(),
        serde_json::from_value(json!({"decenter": [1, 0]})).unwrap(),
    );
    let why = |v: Value, states: Value| refusal(&t, None, &json!({"vars": [v], "configs": states}));
    let all = json!(["a", "b", "c"]);
    for v in [
        json!("G.shift"),
        json!("d2.t=0:9"),
        json!({"name": "d1.t", "configs": [2]}),
        json!("L1:0.c"),
        json!("L2:1.c"),
        json!("7.t"),
    ] {
        assert_eq!(why(v.clone(), all.clone()), None, "{v}");
    }
    for (v, says) in [
        (json!("L2:0.c"), "the states change this value"),
        (
            json!({"name": "L1:0.c", "configs": [1]}),
            "in some of the states",
        ),
        (json!("L1.decenter/0"), "states change its decenter or tilt"),
    ] {
        let e = why(v.clone(), all.clone()).unwrap_or_default();
        assert!(e.contains(says), "{v}: {e}");
    }
    // 1 つの状態なら、面の表と同じ所に入る。.zmx のコンフィグの番号は文書の状態でない
    assert_eq!(why(json!("L2:0.c"), json!(["b"])), None);
    assert_eq!(why(json!("L2:0.c"), json!([1, 2])), None);
}

/// 玉 K（2 面）を、状態 back が反対向きにする文書。own は状態 back の面の上書き
fn turned(own: Value) -> Project {
    let v = json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "t": 5},
            {"type": "lens", "id": "K", "source": {"surfaces": [
                {"radius": 50, "t": 3, "medium": "N-BK7"}, {"radius": 60, "t": 2, "medium": "F2"}, {"radius": 70}]}},
            {"type": "air", "t": 50}],
        "states": [{"name": "fwd"}, {"name": "back", "set": {"K": {"reversed": true, "surface_edits": own}}}]
    });
    Project::from_json(&v.to_string()).unwrap()
}

/// 状態が要素を反転すると、同じ番号の面は別の面: 見ている系と向きの違う状態を並べた変数は断り、向きが同じなら、状態が変えている
/// 値を基本の向きの番号で見る
#[test]
fn variables_of_a_reversed_element_need_the_shown_direction() {
    let t = turned(json!([{"surface": 2, "set": {"radius": 77}}]));
    let why = |shown, v: &str, states: Value| {
        refusal(&t, shown, &json!({"vars": [v], "configs": states})).unwrap_or_default()
    };
    for (shown, states) in [
        (None, json!(["fwd", "back"])),
        (None, json!(["back"])),
        (Some("back"), json!(["fwd"])),
        (Some("back"), json!(["fwd", "back"])),
    ] {
        let e = why(shown, "K:0.c", states.clone());
        assert!(
            e.contains("reverses this element"),
            "{shown:?} {states}: {e}"
        );
    }
    assert_eq!(why(Some("back"), "K:0.c", json!(["back"])), "");
    assert_eq!(why(None, "K:0.c", json!(["fwd"])), "");
    let says = |v: &str| why(Some("back"), v, json!(["back", "back"]));
    assert!(says("K:0.c").contains("the states change this value"));
    assert_eq!(says("K:2.c"), "");
}

/// 置き換えたガラスは、状態が要素を反転していても、その状態で置き換えた間隔に入る
#[test]
fn replaced_glass_goes_to_the_gap_of_each_state() {
    let t = turned(json!([]));
    let one = |to: &str| Some(("x".to_string(), to.to_string()));
    let glass = |p: &Project, n: &str| -> Vec<String> {
        let env = lensbench_project::Env {
            step_files: None,
            base: ".".into(),
            glass_dirs: vec![concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/glass").into()],
            catalog: None,
        };
        let o = lensbench_project::ExpandOpts {
            state: Some(n),
            ..Default::default()
        };
        let s = lensbench_project::expand(p, &env, &o).unwrap().system;
        (2..4).map(|j| s.surfaces[j].mat.name()).collect()
    };
    assert_eq!(glass(&t, "back"), ["F2", "N-BK7"]);
    let gs = [GlassApply {
        surface: 2,
        per: vec![one("N-LAK9"), one("N-SK16")],
    }];
    let states = ["fwd", "back"].map(String::from);
    for shown in [None, Some("back")] {
        let face = |_| Some(("K".to_string(), 0, 3));
        let w = glass_writes(&t, &gs, &states, shown, true, &face).unwrap();
        let p = lensbench_project::doc_ops::apply(&t, &w.ops).unwrap();
        assert_eq!(glass(&p, "fwd"), ["N-LAK9", "F2"], "{shown:?}");
        assert_eq!(glass(&p, "back"), ["N-SK16", "N-BK7"], "{shown:?}");
    }
}
