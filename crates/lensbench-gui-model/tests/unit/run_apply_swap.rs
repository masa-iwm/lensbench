//! 差し替え探索の組を文書に入れる操作と、差し替えの表に足す・消す操作の試験

use lensbench_design::swap::SwapResult;
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::runs::{Base, RunKind, Runs};
use lensbench_gui_model::run_apply::swap::{apply_ops, changed};
use lensbench_gui_model::run_set::swap::{doc::doc_project, edit::unknown_note, SwapSet, VarRow};
use lensbench_project::{doc_ops, Project};
use serde_json::{json, Value};

fn doc() -> Project {
    let lens = |id: &str| json!({"type": "lens", "id": id, "source": {"catalog": {"vendor": "LB", "part": "OLD"}}});
    let p = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [lens("L1"), {"type": "air", "t": 5.0}, lens("L2"), {"type": "air", "t": 40.0}],
        "states": [{"name": "a"}, {"name": "b"}],
    });
    Project::from_json(&p.to_string()).unwrap()
}

/// L1 を `part` に替え、間隔を `t` にした組
fn set(part: &str, t: f64) -> SwapResult {
    serde_json::from_value(json!({
        "i": 0, "merit": 0.1, "stop": "", "iterations": 1,
        "lenses": [{"block": "L1", "vendor": "LB", "part": part, "reversed": false}],
        "vars": [{"name": "L1_air.t", "param": "L1_air.t", "x": t}],
    }))
    .unwrap()
}

fn blocks(p: &Project) -> Value {
    serde_json::to_value(&p.blocks).unwrap()
}

/// 続けて別の組を入れると、始めの系に入れた形になる（前の組の値は残らない）。始めと違う系には入れない
#[test]
fn another_set_goes_into_the_system_before_the_first_one() {
    let start = doc();
    let mut runs: Runs<()> = Runs::default();
    let base = Base::of(&start, &GuiView::default());
    let id = runs.begin(RunKind::Swap, json!({}), false, Some(base));
    let ops = apply_ops(&runs, id, &set("A1", 11.0), &start).unwrap();
    let first = doc_ops::apply(&start, &ops).unwrap();
    assert_eq!(blocks(&first)[0]["source"]["catalog"]["part"], "A1");
    assert_eq!(blocks(&first)[1]["t"], 11.0);
    runs.applied(id, start.clone(), Some(0));
    runs.settle(&first);

    // 間隔の値が無い組: 前の組の 11 でなく、始めの 5 に戻る
    let mut other = set("B2", 0.0);
    other.fit.as_mut().unwrap().vars.clear();
    let ops = apply_ops(&runs, id, &other, &first).unwrap();
    let second = doc_ops::apply(&first, &ops).unwrap();
    assert_eq!(blocks(&second)[0]["source"]["catalog"]["part"], "B2");
    assert_eq!(blocks(&second)[1]["t"], 5.0);

    let mut edited = blocks(&first);
    edited[3]["t"] = json!(41.0);
    let mut p = first.clone();
    p.blocks = serde_json::from_value(edited).unwrap();
    let e = apply_ops(&runs, id, &other, &p).unwrap_err();
    assert!(e.contains("The system changed"), "{e}");
    // 画面のボタンも同じ決まりで無効になる。元に戻せばまた使える
    assert!(changed(&runs, id, &p));
    assert!(!changed(&runs, id, &first) && !changed(&runs, id, &start));
}

/// 物体面から最初の面までの長さ（`0.t`）は、最初の面の前の空気を引いて物体距離に入る。無限遠の物体では候補に出ない
#[test]
fn the_object_gap_goes_into_the_object_distance() {
    let (_, far) = doc_project(&doc());
    assert!(far.base.iter().all(|b| b.0 != "0.t"));
    // 先頭の空気 lead の系に vars の組を入れた文書
    let put = |lead: f64, vars: Value| {
        let mut v = serde_json::to_value(doc()).unwrap();
        v["object_distance"] = json!(100.0);
        if lead > 0.0 {
            let blocks = v["blocks"].as_array_mut().unwrap();
            blocks.insert(0, json!({"type": "air", "t": lead}));
        }
        let start = Project::from_json(&v.to_string()).unwrap();
        let (_, c) = doc_project(&start);
        assert_eq!(c.base[0], ("0.t".to_string(), 100.0 + lead));
        assert_eq!(c.gaps[0].0, "0");
        let mut runs: Runs<()> = Runs::default();
        let base = Base::of(&start, &GuiView::default());
        let id = runs.begin(RunKind::Swap, json!({}), false, Some(base));
        let mut row = set("A1", 11.0);
        row.fit.as_mut().unwrap().vars = serde_json::from_value(vars).unwrap();
        let ops = apply_ops(&runs, id, &row, &start).unwrap();
        doc_ops::apply(&start, &ops).unwrap()
    };
    let gap = |n: &str, x: f64| json!({"name": n, "param": n, "x": x});
    let p = put(0.0, json!([gap("0.t", 80.0), gap("L1_air.t", 11.0)]));
    assert_eq!(
        (p.object_distance, &blocks(&p)[1]["t"]),
        (Some(80.0), &json!(11.0))
    );
    let p = put(3.0, json!([gap("0.t", 80.0)]));
    assert_eq!(
        (p.object_distance, &blocks(&p)[0]["t"]),
        (Some(77.0), &json!(3.0))
    );
}

/// 状態ごとの変数の値は、その状態の値になる（基本の間隔とほかの状態は変えない）。ほかの状態から写して
/// いる値には入れず、理由を出す。共通の変数は、値を変えている状態にも入る
#[test]
fn per_state_gaps_go_into_the_states() {
    let gap =
        |s: &str, x: f64| json!({"name": "L1_air.t", "param": "L1_air.t", "state": s, "x": x});
    let put = |start: &Project, vars: Value| {
        let mut runs: Runs<()> = Runs::default();
        let base = Base::of(start, &GuiView::default());
        let id = runs.begin(RunKind::Swap, json!({}), false, Some(base));
        let mut row = set("A1", 0.0);
        row.fit.as_mut().unwrap().vars = serde_json::from_value(vars).unwrap();
        let ops = apply_ops(&runs, id, &row, start)?;
        doc_ops::apply(start, &ops)
    };
    let mut v = serde_json::to_value(doc()).unwrap();
    let states = v["states"].as_array_mut().unwrap();
    states.push(json!({"name": "c"}));
    let start = Project::from_json(&v.to_string()).unwrap();
    let vars = json!([gap("a", 11.0), gap("b", 22.0)]);
    let p = put(&start, vars.clone()).unwrap();
    assert_eq!(blocks(&p)[0]["source"]["catalog"]["part"], "A1");
    let air = &blocks(&p)[1];
    assert_eq!((&air["id"], &air["t"]), (&json!("L1_air"), &json!(5.0)));
    let t = |k: usize| serde_json::to_value(&p.states[k].set).unwrap()["L1_air"]["t"].clone();
    assert_eq!([t(0), t(1), t(2)], [json!(11.0), json!(22.0), Value::Null]);

    v["blocks"][1]["id"] = json!("L1_air");
    let picks = json!([{"to": {"block": "L1_air", "item": "t"}, "from": "a"}]);
    v["states"][1]["picks"] = picks;
    let picked = Project::from_json(&v.to_string()).unwrap();
    let e = put(&picked, vars).unwrap_err();
    assert!(e.contains("picks this value up"), "{e}");
    // a を写している b に、a と同じ値なら入る
    let same = json!([gap("a", 11.0), gap("b", 11.0)]);
    let p = put(&picked, same).unwrap();
    assert_eq!(blocks(&p.with_state("b").unwrap())[1]["t"], 11.0);

    // 共通の変数: 見ていた状態 a が値を変えていれば a だけ、変えていなければ基本
    v["states"] = json!([{"name": "a", "set": {"L1_air": {"t": 7.0}}}, {"name": "b"}]);
    let over = Project::from_json(&v.to_string()).unwrap();
    for (state, want) in [("a", [5.0, 11.0]), ("b", [11.0, 7.0])] {
        let view = GuiView {
            state: Some(state.into()),
            ..Default::default()
        };
        let mut runs: Runs<()> = Runs::default();
        let base = Base::of(&over, &view);
        let id = runs.begin(RunKind::Swap, json!({}), false, Some(base));
        let ops = apply_ops(&runs, id, &set("A1", 11.0), &over).unwrap();
        let p = doc_ops::apply(&over, &ops).unwrap();
        let of_a = &p.states[0].set["L1_air"]["t"];
        assert_eq!(
            [&blocks(&p)[1]["t"], of_a],
            [&json!(want[0]), &json!(want[1])]
        );
    }
}

/// 前の型番から付けた名前の玉は、入れた品の型番の名前になり、状態・最適化の変数の参照も付いていく。続けて別の組を
/// 入れても同じ。人が付けた名前（L2）は変えない
#[test]
fn a_lens_named_after_its_part_takes_the_new_part_number() {
    let mut v = serde_json::to_value(doc()).unwrap();
    v["blocks"][0]["id"] = json!("OLD");
    v["states"][0]["set"] = json!({"OLD": {"reversed": true}});
    v["design"] = json!({"optimize": {"vars": [{"name": "OLD_air.t"}]}});
    let start = Project::from_json(&v.to_string()).unwrap();
    let put = |part: &str| -> SwapResult {
        serde_json::from_value(json!({
            "i": 0, "merit": 0.1, "stop": "", "iterations": 1,
            "lenses": [
                {"block": "OLD", "vendor": "LB", "part": part, "reversed": false},
                {"block": "L2", "vendor": "LB", "part": part, "reversed": false},
            ],
            "vars": [{"name": "OLD_air.t", "param": "OLD_air.t", "x": 9.0}],
        }))
        .unwrap()
    };
    let mut runs: Runs<()> = Runs::default();
    let base = Base::of(&start, &GuiView::default());
    let id = runs.begin(RunKind::Swap, json!({}), false, Some(base));
    let ops = apply_ops(&runs, id, &put("A/1"), &start).unwrap();
    let first = doc_ops::apply(&start, &ops).unwrap();
    let check = |p: &Project, id: &str| {
        let v = serde_json::to_value(p).unwrap();
        assert_eq!(
            (&v["blocks"][0]["id"], &v["blocks"][2]["id"]),
            (&json!(id), &json!("L2"))
        );
        assert_eq!(v["blocks"][1]["t"], 9.0);
        assert_eq!(v["states"][0]["set"], json!({id: {"reversed": true}}));
        let var = &v["design"]["optimize"]["vars"][0]["name"];
        assert_eq!(var, &json!(format!("{id}_air.t")));
    };
    check(&first, "A-1");
    runs.applied(id, start.clone(), Some(0));
    runs.settle(&first);
    let ops = apply_ops(&runs, id, &put("B2"), &first).unwrap();
    check(&doc_ops::apply(&first, &ops).unwrap(), "B2");
}

/// 足す候補は表に無い玉だけ。変数でない名前の出発点と、系に無い名前は注意に出る
#[test]
fn rows_are_added_from_the_system() {
    let (_, c) = doc_project(&doc());
    let mut s = SwapSet::default();
    assert_eq!(s.free_slots(&c).len(), 2);
    s.add_slot("L1");
    let left: Vec<&str> = s.free_slots(&c).iter().map(|b| b.0.as_str()).collect();
    assert_eq!(left, ["L2"]);

    s.add_var("L1_air.t");
    assert!(s.has_var("L1_air.t") && !s.has_var("L2_air.t"));
    s.add_project_start(&c);
    assert_eq!(
        serde_json::to_value(&s.starts[0]).unwrap(),
        json!({"L1_air.t": 5.0})
    );
    assert_eq!(s.stray_note(), None);
    s.vars.clear();
    assert!(s.stray_note().unwrap().ends_with("L1_air.t"));
    s.clear_strays();
    assert_eq!(s.stray_note(), None);
    assert!(s.starts[0].is_empty());

    let row = |n: &str| VarRow {
        name: n.into(),
        ..Default::default()
    };
    let known = [("L1_air.t".to_string(), String::new())];
    assert_eq!(unknown_note(&[row("L1_air.t"), row(" ")], &known), None);
    assert!(unknown_note(&[row("nope")], &known)
        .unwrap()
        .ends_with("nope"));
    // 候補がまだ無い（系を読んでいない）ときは言わない
    assert_eq!(unknown_note(&[row("nope")], &[]), None);
}

/// 状態は系の順に並ぶ。共通の変数と状態ごとの変数の両方にある名前は注意に出て、候補からは外れる
#[test]
fn states_keep_the_order_of_the_system() {
    let (_, c) = doc_project(&doc());
    let mut s = SwapSet::default();
    s.set_state(&c, "b", true);
    s.set_state(&c, "a", true);
    assert_eq!(s.states, ["a", "b"]);
    s.set_state(&c, "a", false);
    assert_eq!(s.states, ["b"]);

    s.add_var("d1.t");
    let all = ["d1.t", "d2.t"].map(|n| (n.to_string(), String::new()));
    assert_eq!(s.state_names(&all), [all[1].clone()]);
    assert_eq!(s.both_note(), None);
    s.state_vars.push(s.vars[0].clone());
    assert!(s.both_note().unwrap().ends_with("d1.t"));
}
