//! `lensbench_docedit::steps` の試験: 元に戻す段の名前

use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::steps::{describe_docs, history_rows, Step};
use lensbench_project::Project;
use serde_json::{json, Value};

/// 自作の玉のブロック（両凸 R50・N-BK7）
fn lens(id: &str) -> Value {
    json!({"type": "lens", "id": id, "source": {"surfaces": [
        {"radius": 50.0, "semi": 12.7, "t": 4.0, "medium": "N-BK7"},
        {"radius": -50.0, "semi": 12.7}]}})
}

/// 前の絞りと玉 L1・L2（後の空気は 1 mm）
fn sample() -> Value {
    let v = json!({
        "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}],
        "primary": 2,
        "aperture": {"type": "epd", "value": 5.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0], [0.0, 1.0], [0.0, 2.0]]},
        "blocks": [{"type": "stop", "semi": 2.5}, {"type": "air", "t": 5.0},
            lens("L1"), {"type": "air", "t": 1.0}, lens("L2"), {"type": "air", "t": 1.0}],
    });
    let p = lensbench_docedit::doc_open::open(&v, "/".as_ref()).unwrap();
    serde_json::to_value(p).unwrap()
}

/// 文書 a（見え方 va）から b（vb）への段
fn describe(a: &Value, va: &GuiView, b: &Value, vb: &GuiView, kind: Option<&str>) -> Step {
    let side = |v: &Value, view: &GuiView| {
        let p: Project = serde_json::from_value(v.clone()).unwrap();
        let rows = DocView::build(&p, None, view);
        (p, rows)
    };
    let ((pa, ra), (pb, rb)) = (side(a, va), side(b, vb));
    describe_docs([Some(&pa), Some(&pb)], [&ra, &rb], kind, &|_, _, _| 1.0)
}

/// 段の名前: 系の値・要素の値・面の上書きは「何: 前 → 後」、変わった所が多いと「ほか N か所」、操作の種類を頭に
#[test]
fn steps_name_what_changed() {
    let v0 = GuiView::default();
    let d = |a: &Value, b: &Value, kind| describe(a, &v0, b, &v0, kind);
    let a = sample();
    let mut b = a.clone();
    b["wavelengths"][0]["um"] = json!(0.6563);
    let s = d(&a, &b, None);
    assert!(
        s.title.contains("Wavelength 1") && s.title.contains("→ 0.6563"),
        "{s:?}"
    );
    let mut b = a.clone();
    b["blocks"][5]["t"] = json!(12.5);
    let s = d(&a, &b, Some("Optimize"));
    assert!(s.title.starts_with("Optimize: Element 2 ("), "{s:?}");
    assert!(
        s.title.ends_with("air: 1 → 12.5") || s.title.contains("→ 12.5"),
        "{s:?}"
    );
    // 面の上書き（面の表・マルチコンフィグの表の面の行）
    let mut b = a.clone();
    b["blocks"][2]["surface_edits"] = json!([{"surface": 0, "set": {"t": 6.0}}]);
    let s = d(&a, &b, None);
    assert!(s.title.contains("surface 1 thickness: — → 6"), "{s:?}");
    let mut c = b.clone();
    c["blocks"][2]["surface_edits"][0]["set"]["t"] = json!(7.0);
    let s = d(&b, &c, None);
    assert!(s.title.contains("surface 1 thickness: 6 → 7"), "{s:?}");
    // 群の中の要素も、群をまたいで数えた要素の番号で
    let mut g = a.clone();
    let bl = g["blocks"].as_array().unwrap().clone();
    g["blocks"] = json!([bl[0], bl[1], {"type": "group", "id": "G1",
        "blocks": [bl[2], bl[3], bl[4]]}, bl[5]]);
    let mut h = g.clone();
    h["blocks"][2]["blocks"][2]["surface_edits"] = json!([{"surface": 0, "set": {"t": 6.0}}]);
    let s = d(&g, &h, None);
    assert!(
        s.title.starts_with("Element 2 (") && s.title.contains("surface 1 thickness: — → 6"),
        "{s:?}"
    );
    // 多くの所: 1 行目＋ほか、中身は全部
    let mut b = a.clone();
    b["wavelengths"][0]["um"] = json!(0.5);
    b["fields"]["points"][1][1] = json!(9.0);
    b["aperture"]["value"] = json!(3.0);
    let s = d(&a, &b, None);
    assert_eq!(s.details.len(), 3, "{s:?}");
    assert!(s.title.contains("2 more"), "{s:?}");
    assert!(s.tip().lines().count() == 4);
    // ロックだけ変えたら、その要素の変更
    let mut v1 = GuiView::default();
    v1.set_lock("L2", true, false);
    assert!(describe(&a, &v0, &a, &v1, None)
        .title
        .starts_with("Change element 2 ("));
    // 要素の追加・削除は今までの名前
    let mut b = a.clone();
    b["blocks"]
        .as_array_mut()
        .unwrap()
        .extend([lens("L3"), json!({"type": "air", "t": 1.0})]);
    assert!(d(&a, &b, None).title.starts_with("Add element"));
    assert!(Step::new("x", Vec::new()).age().contains('s'));
}

/// 面の値は面の表の符号と面の番号で言う: 鏡の後の要素（文書は光が進む向きの符号）の上書き・状態の値・自作の玉の面と、
/// 裏返した玉（面は逆の順）
#[test]
fn surface_values_have_the_sign_of_the_table() {
    let v0 = GuiView::default();
    // L2 は鏡の後
    let sign = |id: &str, i: usize, (key, _): (&str, Option<usize>)| {
        assert!(i < 2, "{id} {i} {key}");
        let turned = id == "L2" && matches!(key, "r" | "t" | "asph");
        if turned {
            -1.0
        } else {
            1.0
        }
    };
    let details = |a: &Value, b: &Value| {
        let side = |v: &Value| -> (Project, DocView) {
            let p: Project = serde_json::from_value(v.clone()).unwrap();
            let rows = DocView::build(&p, None, &v0);
            (p, rows)
        };
        let ((pa, ra), (pb, rb)) = (side(a), side(b));
        describe_docs([Some(&pa), Some(&pb)], [&ra, &rb], None, &sign).details
    };
    let mut a = sample();
    let old = json!({"surface": 1, "set": {"conic": 0.5}});
    a["states"] = json!([{"name": "S", "set": {
        "L1": {"surface_edits": [old]}, "L2": {"surface_edits": [old]}}}]);
    let says = |a: &Value, b: &Value, want: &str| {
        let d = details(a, b);
        assert!(d.len() == 1 && d[0].ends_with(want), "{d:?} {want}");
    };
    // L1（鏡の前）は文書のまま、L2 は逆
    for (k, sign) in [(2, ""), (4, "-")] {
        let mut b = a.clone();
        b["blocks"][k]["source"]["surfaces"][0]["radius"] = json!(45.0);
        says(&a, &b, &format!("surface 1 radius: {sign}50 → {sign}45"));
        let mut b = a.clone();
        b["blocks"][k]["surface_edits"] = json!([{"surface": 0, "set": {"t": 6.0}}]);
        says(&a, &b, &format!("surface 1 thickness: — → {sign}6"));
        let mut b = a.clone();
        let id = ["L1", "L2"][k / 2 - 1];
        b["states"][0]["set"][id]["surface_edits"] =
            json!([{"surface": 0, "set": {"radius": 45.0}}, old]);
        says(&a, &b, &format!("surface 1 radius [S]: — → {sign}45"));
        // 符号の無い値
        let mut b = a.clone();
        b["blocks"][k]["source"]["surfaces"][0]["conic"] = json!(-1.0);
        says(&a, &b, "surface 1 conic: — → -1");
    }
    // 裏返した L1: 並びの 1 番目は表の 2 番目で、曲率の符号が逆。厚みとガラスは表の 1 番目
    a["blocks"][2]["reversed"] = json!(true);
    let set = |k: &str, v: Value| {
        let mut b = a.clone();
        b["blocks"][2]["source"]["surfaces"][0][k] = v;
        b
    };
    says(
        &a,
        &set("radius", json!(45.0)),
        "surface 2 radius: -50 → -45",
    );
    says(&a, &set("t", json!(5.0)), "surface 1 thickness: 4 → 5");
    says(&a, &set("medium", json!("F2")), "N-BK7 → F2");
}

/// 状態の値の説明: 間隔は、状態の値のために付けた名前（要素の id_air）でなく、基本で変えたときと同じ要素の名前で言う。自分で
/// 付けた名前の間隔はその名前で。状態を足す・名前を変えるのは状態の並びの変更として出る
#[test]
fn state_steps_name_gaps_and_states() {
    let v0 = GuiView::default();
    let title = |a: &Value, b: &Value| describe(a, &v0, b, &v0, None).title;
    let a = sample();
    // 基本で変えた間隔の名前
    let mut b = a.clone();
    b["blocks"][3]["t"] = json!(1.5);
    let base = title(&a, &b);
    let name = base.strip_suffix(": 1 → 1.5").unwrap();
    assert!(
        name.starts_with("Element 1 (") && name.ends_with(" air"),
        "{base}"
    );
    for (id, name) in [
        ("L1_air", name),
        ("L1_air#2", name),
        ("d1", "d1 t"),
        ("L2_air", "L2_air t"),
    ] {
        let mut a = a.clone();
        a["blocks"][3]["id"] = json!(id);
        a["states"] = json!([{"name": "S", "set": {id: {"t": 2.0}}}, {"name": "T"}]);
        let mut b = a.clone();
        b["states"][0]["set"][id]["t"] = json!(3.0);
        assert_eq!(title(&a, &b), format!("{name} [S]: 2 → 3"));
        // 名前が付いた後に基本で変えても同じ
        let mut b = a.clone();
        b["blocks"][3]["t"] = json!(1.5);
        assert_eq!(title(&a, &b), format!("{name}: 1 → 1.5"));
        // 状態の値をやめる
        let mut b = a.clone();
        b["states"][0]["set"] = json!({});
        assert_eq!(title(&a, &b), format!("{name} [S]: 2 → —"));
        // 状態の系の値
        let mut b = a.clone();
        b["states"][1]["system"] = json!({"object_distance": 100.0});
        let t = title(&a, &b);
        assert!(t.ends_with(" [T]: — → 100") && !t.contains("states"), "{t}");
        // 名前の変更・状態の出し入れ
        let mut b = a.clone();
        b["states"][1]["name"] = json!("U");
        assert_eq!(title(&a, &b), "states 2 name: T → U");
        let mut b = a.clone();
        b["states"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name": "U"}));
        assert_eq!(title(&a, &b), "states: 2 items → 3 items");
    }
}

/// 履歴の行はその操作の直後の状態: 一番新しい段が今、一番下はどの段よりも前。文書を替えた段の下で区切る
#[test]
fn a_history_row_goes_to_the_system_right_after_its_step() {
    let s = |t: &str| Step::new(t, Vec::new());
    let undo = [s("c"), s("b"), Step::doc("Open")];
    let redo = [s("d"), s("e")];
    let rows = history_rows(&undo, &redo);
    let got: Vec<_> = (rows.iter())
        .map(|r| {
            let name = r.line.split("   ").next().unwrap();
            (name, r.jump, r.redo, r.end)
        })
        .collect();
    let want = [
        ("e", Some((false, 2)), true, false),
        ("d", Some((false, 1)), true, false),
        ("Now: c", None, false, false),
        ("b", Some((true, 1)), false, false),
        ("Open", Some((true, 2)), false, true),
        (
            "Start (before all the steps)",
            Some((true, 3)),
            false,
            false,
        ),
    ];
    assert_eq!(got, want);
    // 全部戻した後は、最初の状態が今
    let rows = history_rows(&[], &redo);
    assert_eq!(rows[2].line, "Now: Start (before all the steps)");
    assert_eq!(rows[2].jump, None);
    assert!(history_rows(&[], &[]).is_empty());
}

/// 面の欄（開口・チルト/偏心）の値は、変わった数の名前と前後の値で言う。開口の種類が変われば種類を言う
#[test]
fn surface_parts_are_named() {
    let v0 = GuiView::default();
    let with = |set: Value| {
        let mut p = sample();
        p["blocks"][2]["surface_edits"] = json!([{"surface": 0, "set": set}]);
        p
    };
    let ap = |min: f64| with(json!({"aperture": {"type": "circular", "min": min, "max": 5.0}}));
    let obsc = with(json!({"aperture": {"type": "obsc", "min": 0.0, "max": 2.0}}));
    let tilt = |dy: f64| with(json!({"before": {"decenter": [0.0, dy]}}));
    for (a, b, want) in [
        (ap(1.5), ap(2.5), "surface 1 aperture Min radius: 1.5 → 2.5"),
        (ap(1.5), obsc, "surface 1 aperture: circular → obsc"),
        (sample(), ap(1.5), "surface 1 aperture: — → circular"),
        (
            tilt(0.0),
            tilt(0.5),
            "surface 1 Tilt/decenter before dy: 0 → 0.5",
        ),
    ] {
        let s = describe(&a, &v0, &b, &v0, None);
        assert!(s.title.ends_with(want), "{s:?}");
    }
}

/// 面の行の種類の替えは、種類の名前で言う（形の名前や、0 だけの係数の出入りでなく）。値のある係数は続けて言う
#[test]
fn a_type_change_in_a_row_is_named() {
    let v0 = GuiView::default();
    let with = |set: Value| {
        let mut p = sample();
        let row = &mut p["blocks"][2]["source"]["surfaces"][0];
        for (k, v) in set.as_object().unwrap() {
            row[k] = v.clone();
        }
        p
    };
    let even = || with(json!({"asph": [0.0]}));
    let toroid = with(json!({"shape": "toroid", "toroid": {"cx": 0.02}}));
    for (a, b, want) in [
        (
            sample(),
            even(),
            vec!["surface 1 type: STANDARD → EVENASPH"],
        ),
        (
            even(),
            sample(),
            vec!["surface 1 type: EVENASPH → STANDARD"],
        ),
        (
            even(),
            with(json!({"shape": "odd_asphere", "asph": [0.0, 1e-4]})),
            vec!["surface 1 type: EVENASPH → ODDASPHE", "asphere"],
        ),
        (
            sample(),
            toroid,
            vec!["surface 1 type: STANDARD → TOROIDAL"],
        ),
    ] {
        let s = describe(&a, &v0, &b, &v0, None);
        let all = format!("{s:?}");
        for w in want {
            assert!(all.contains(w), "{w}: {all}");
        }
        assert!(!all.contains("shape"), "{all}");
    }
}

/// 面の行に書いた回折の値は、値の名前と、面の表の番号・符号で言う（裏返した玉では x について奇数次の位相の項の符号が逆）
#[test]
fn diffraction_values_in_a_row_are_named() {
    let v0 = GuiView::default();
    let with = |reversed: bool, action: Value| {
        let mut p = sample();
        p["blocks"][2]["reversed"] = json!(reversed);
        let row = &mut p["blocks"][2]["source"]["surfaces"][0];
        if !action.is_null() {
            row["action"] = action;
        }
        p
    };
    let n = sample()["blocks"][2]["source"]["surfaces"]
        .as_array()
        .unwrap()
        .len();
    let grating = |l: f64, m: f64| json!({ "grating": { "lines_per_mm": l, "order": m } });
    let binary = |norm: f64, terms: Value| json!({ "binary1": { "phase": { "order": 1.0, "norm": norm, "terms": terms } } });
    for reversed in [false, true] {
        let at = if reversed { n } else { 1 };
        let x = if reversed { "-3 → -4" } else { "3 → 4" };
        for (a, b, want) in [
            (
                Value::Null,
                grating(0.0, 1.0),
                "type: STANDARD → DGRATING".to_string(),
            ),
            (
                grating(0.0, 1.0),
                grating(600.0, 1.0),
                "lines per mm: 0 → 600".into(),
            ),
            (
                grating(600.0, 1.0),
                grating(600.0, -1.0),
                "diffraction order: 1 → -1".into(),
            ),
            (
                binary(5.0, json!([])),
                binary(6.0, json!([])),
                "phase normalization radius: 5 → 6".into(),
            ),
            (
                binary(5.0, json!([[1, 0, 3.0], [0, 1, 2.0]])),
                binary(5.0, json!([[1, 0, 4.0], [0, 1, 2.0]])),
                format!("phase x1y0: {x}"),
            ),
        ] {
            let s = describe(&with(reversed, a), &v0, &with(reversed, b), &v0, None);
            let want = format!("surface {at} {want}");
            assert!(s.title.ends_with(&want), "{want}: {s:?}");
        }
    }
}
