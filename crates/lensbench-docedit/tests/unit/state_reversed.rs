//! 状態の `set` で向きを変えたレンズを、その状態で見て書き換える試験: 見ている面の値だけが変わり、面を足す・消す・写すと
//! 見ている所の面が動く。基本の系では同じ面（反対の端から数えた面）が同じに変わる

use super::doc_look::{glass, root, system};
use lensbench_core::surface::Surface;
use lensbench_docedit::doc_edit::{face_copy_ops, face_count_ops, face_ops, write_back_ops};
use lensbench_docedit::elem::state_face_ops;
use lensbench_docedit::face_edit::FaceWrite;
use lensbench_docedit::reshape::reshape_doc;
use lensbench_project::{doc_ops, Project};
use serde_json::{json, Value};

const N: usize = 3;

/// 3 面のレンズ K（extra はブロックに足す項目）を、状態 back が反対向きにする文書
fn doc(reversed: bool, extra: Value) -> Project {
    let mut k = json!({ "type": "lens", "id": "K", "reversed": reversed, "source": { "surfaces": [
        { "radius": 50, "conic": -0.1, "t": 3, "medium": "N-BK7", "semi": 9 },
        { "radius": 80, "conic": -0.2, "t": 2, "medium": "F2", "semi": 8 },
        { "radius": 70, "conic": -0.3, "semi": 7 }] } });
    for (key, v) in extra.as_object().unwrap() {
        k[key] = v.clone();
    }
    let v = json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 4},
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 }, k, { "type": "air", "t": 50 }],
        "states": [{ "name": "fwd" }, { "name": "back", "set": { "K": { "reversed": !reversed } } }]
    });
    Project::from_json(&v.to_string()).unwrap()
}

/// 状態 state（None は基本）で組んだ系の、レンズの面
fn faces(p: &Project, state: Option<&str>) -> Vec<Surface> {
    let q = state.map_or_else(|| p.clone(), |n| p.with_state(n).unwrap());
    let s = system(&q, &root(), &glass()).surfaces.clone();
    s[2..s.len() - 1].to_vec()
}

/// 面の (曲率, コーニック, 半径, 次の面までの厚さ, 後の媒質)。最後の面の後は見ない
fn look(v: &[Surface]) -> Vec<String> {
    (v.iter().enumerate())
        .map(|(i, s)| {
            let gap = (i + 1 < v.len()).then(|| format!("{:.9} {:?}", s.t, s.mat));
            format!("{:.9} {:.9} {:.9} {gap:?}", s.c, s.k, s.semi)
        })
        .collect()
}

fn write(p: &Project, state: Option<&str>, rel: usize, key: &str, value: Value) -> Project {
    let w = FaceWrite::Face {
        k: 0,
        rel,
        key: key.into(),
        value,
    };
    let ops = face_ops(p, &["K".to_string()], &[], state, &[w])
        .unwrap()
        .unwrap();
    doc_ops::apply(p, &ops).unwrap()
}

/// どの面のどの値も、見ている面に入り、ほかの面は変わらない。基本の系では同じ面が変わる
#[test]
fn values_go_to_the_shown_face() {
    for reversed in [false, true] {
        let p = doc(reversed, json!({}));
        for (key, v) in [
            ("r", json!(-33.0)),
            ("k", json!(-2.0)),
            ("semi", json!(4.0)),
            ("t", json!(6.5)),
            ("material", json!("N-LAK9")),
        ] {
            let gap = matches!(key, "t" | "material");
            for rel in 0..N - usize::from(gap) {
                let at = format!("base reversed {reversed}, face {rel} {key}");
                let q = write(&p, Some("back"), rel, key, v.clone());
                let (a, b) = (faces(&p, Some("back")), faces(&q, Some("back")));
                let f = &b[rel];
                match key {
                    "r" => assert!((f.c + 1.0 / 33.0).abs() < 1e-12, "{at}: {}", f.c),
                    "k" => assert_eq!(f.k, -2.0, "{at}"),
                    "semi" => assert_eq!(f.semi, 4.0, "{at}"),
                    "t" => assert_eq!(f.t, 6.5, "{at}"),
                    _ => assert!(format!("{:?}", f.mat).contains("N-LAK9"), "{at}"),
                }
                let changed = |a: &[Surface], b: &[Surface]| -> Vec<usize> {
                    let (a, b) = (look(a), look(b));
                    (0..N).filter(|&i| a[i] != b[i]).collect()
                };
                assert_eq!(changed(&a, &b), [rel], "{at}");
                let same = N - 1 - rel - usize::from(gap);
                assert_eq!(
                    changed(&faces(&p, None), &faces(&q, None)),
                    [same],
                    "{at}, base"
                );
            }
        }
    }
}

/// 面の上書きは、どの状態でも同じ面に付く。どの状態で見て書いても、見ている面だけが変わる
#[test]
fn overridden_values_stay_on_their_face() {
    let edits = json!({ "surface_edits": [{ "surface": 0, "set": { "radius": 40.0 } }] });
    let p = doc(false, edits);
    let c = |q: &Project, st| faces(q, st).iter().map(|s| s.c).collect::<Vec<_>>();
    assert_eq!(c(&p, None), [1.0 / 40.0, 1.0 / 80.0, 1.0 / 70.0]);
    assert_eq!(c(&p, Some("back")), [-1.0 / 70.0, -1.0 / 80.0, -1.0 / 40.0]);
    for (st, rel, r) in [
        (None, 0, 45.0),
        (Some("fwd"), 0, 45.0),
        (Some("back"), N - 1, -45.0),
    ] {
        let q = write(&p, st, rel, "r", json!(r));
        let turned = [-1.0 / 70.0, -1.0 / 80.0, -1.0 / 45.0];
        assert_eq!(c(&q, Some("back")), turned, "{st:?}");
        assert_eq!(c(&q, None), [1.0 / 45.0, 1.0 / 80.0, 1.0 / 70.0], "{st:?}");
    }
}

/// 状態が自分の値を持つ欄は、その状態で見て打つと状態の値が変わり、基本とほかの状態は変わらない（基本の中身だけが注意なしで
/// 変わり、表の値は状態の値のままだった）。同じ面でも、状態が値を持たない欄は基本へ
#[test]
fn values_a_state_owns_are_written_to_the_state() {
    let own = json!([
        { "surface": 0, "set": { "radius": 66, "conic": -0.5, "t": 4, "medium": "F2", "semi": 6 } },
        { "surface": 2, "set": { "radius": -90 } }
    ]);
    for back in [false, true] {
        let mut v = serde_json::to_value(doc(false, json!({}))).unwrap();
        // 状態の上書きは基本の向きで書く。どちらの向きでも、見ている面 0・2 が状態の値になる
        let mut own: Vec<_> = serde_json::from_value(own.clone()).unwrap();
        if back {
            own = lensbench_project::turn_edits::turned_edits(&own, N, true, &|_, _| None).unwrap();
        }
        v["states"][1]["set"]["K"] = json!({ "reversed": back, "surface_edits": own });
        let p = Project::from_json(&v.to_string()).unwrap();
        for (key, x) in [
            ("r", json!(45.0)),
            ("r", json!({"$f": "inf"})),
            ("c", json!(1.0 / 45.0)),
            ("k", json!(-2.0)),
            ("semi", json!(4.0)),
            ("t", json!(6.5)),
            ("material", json!("N-LAK9")),
        ] {
            let q = write(&p, Some("back"), 0, key, x.clone());
            let at = format!("{key} {x} {back}");
            for st in [None, Some("fwd")] {
                assert_eq!(look(&faces(&q, st)), look(&faces(&p, st)), "{at} {st:?}");
            }
            // 見ている面の、打った値だけが変わる
            let (a, b) = (faces(&p, Some("back")), faces(&q, Some("back")));
            assert_eq!(look(&a)[1..], look(&b)[1..], "{at}");
            let mut want = a[0].clone();
            match key {
                "r" => want.c = x.as_f64().map_or(0.0, |r| 1.0 / r),
                "c" => want.c = x.as_f64().unwrap(),
                "k" => want.k = -2.0,
                "semi" => want.semi = 4.0,
                "t" => want.t = 6.5,
                _ => want.mat = b[0].mat.clone(),
            }
            assert_eq!(look(&[want, a[1].clone()]), look(&b[..2]), "{at}");
            assert_ne!(look(&a), look(&b), "{at}");
        }
        // 状態の値の無い面・ほかの状態で見て打った値は基本へ
        let q = write(&p, Some("back"), 1, "k", json!(-3.0));
        assert_eq!(faces(&q, None)[1].k, -3.0);
        let q = write(&p, Some("fwd"), 0, "r", json!(45.0));
        assert_eq!(faces(&q, None)[0].c, 1.0 / 45.0);
        assert_eq!(faces(&q, Some("back"))[0].c, 1.0 / 66.0);
    }
}

/// モデルガラスの数: 状態が持つ数はその状態だけ、ほかの数は基本へ。状態が数だけを持つ面に材料を丸ごと打つと、状態の材料に
/// なる。状態が材料を持つ面の数は、その材料の数
#[test]
fn model_glass_numbers_go_where_they_are_owned() {
    let base = |own: Value| {
        let mut v = serde_json::to_value(doc(false, json!({}))).unwrap();
        v["blocks"][2]["source"]["surfaces"][0]["medium"] = json!({ "n": 1.6, "v": 40 });
        v["states"][1]["set"]["K"] = json!({ "surface_edits": [{ "surface": 0, "set": own }] });
        Project::from_json(&v.to_string()).unwrap()
    };
    let mats = |q: &Project| [None, Some("back")].map(|st| faces(q, st)[0].mat.name());
    let nd = base(json!({ "nd": 1.7 }));
    assert_eq!(mats(&nd), ["1.6,40", "1.7,40"]);
    let q = |p: &Project, key: &str, v: Value| mats(&write(p, Some("back"), 0, key, v));
    assert_eq!(q(&nd, "nd", json!(1.75)), ["1.6,40", "1.75,40"]);
    assert_eq!(q(&nd, "vd", json!(50.0)), ["1.6,50", "1.7,50"]);
    assert_eq!(q(&nd, "material", json!("1.8,30")), ["1.6,40", "1.8,30"]);
    let own = base(json!({ "medium": { "n": 1.7, "v": 45 } }));
    assert_eq!(q(&own, "vd", json!(50.0)), ["1.6,40", "1.7,50"]);
    // 基本を見て打つ数は、状態が持たない数だけ状態にも効く
    let p = write(&nd, None, 0, "nd", json!(1.65));
    assert_eq!(mats(&p), ["1.65,40", "1.7,40"]);
}

/// 続けて打つ値（貼り付け）は、状態の値と基本の値が混ざっても、どれも打った値になる
#[test]
fn pasted_values_go_to_the_state_and_the_base() {
    let base = json!({ "surface_edits": [{ "surface": 2, "set": { "radius": 90 } }] });
    let mut v = serde_json::to_value(doc(false, base)).unwrap();
    v["states"][1]["set"]["K"] = json!({ "surface_edits": [
        { "surface": 0, "set": { "radius": 66, "conic": -0.5 } }, { "surface": 2, "set": { "radius": 90 } }] });
    let p = Project::from_json(&v.to_string()).unwrap();
    let cell = |rel: usize, key: &str, x: f64| FaceWrite::Face {
        k: 0,
        rel,
        key: key.into(),
        value: json!(x),
    };
    let w = [
        cell(0, "r", 45.0),
        cell(0, "k", -1.0),
        cell(1, "r", 85.0),
        cell(2, "r", 95.0),
    ];
    let ops = face_ops(&p, &["K".to_string()], &[], Some("back"), &w);
    let q = doc_ops::apply(&p, &ops.unwrap().unwrap()).unwrap();
    let c = |st| faces(&q, st).iter().map(|s| 1.0 / s.c).collect::<Vec<_>>();
    let near = |a: Vec<f64>, b: [f64; 3]| {
        let same = a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9);
        assert!(same, "{a:?} {b:?}");
    };
    near(c(Some("back")), [45.0, 85.0, 95.0]);
    near(c(None), [50.0, 85.0, 95.0]);
    assert_eq!(faces(&q, Some("back"))[0].k, -1.0);
    assert_eq!(faces(&q, None)[0].k, -0.1);
}

/// 状態がレンズの中身（`source`）を丸ごと替えているときも、打った値はその状態の中身に入る
#[test]
fn values_of_a_lens_the_state_swaps_are_written_to_the_state() {
    let mut v = serde_json::to_value(doc(false, json!({}))).unwrap();
    v["states"][1]["set"]["K"] = json!({ "source": { "surfaces": [
        { "radius": 30, "t": 5, "medium": "F2", "semi": 6 }, { "radius": -30, "semi": 6 }] } });
    let p = Project::from_json(&v.to_string()).unwrap();
    for reversed in [false, true] {
        let mut v = serde_json::to_value(&p).unwrap();
        v["states"][1]["set"]["K"]["reversed"] = json!(reversed);
        let p = Project::from_json(&v.to_string()).unwrap();
        for (key, x) in [("r", json!(45.0)), ("t", json!(6.5)), ("k", json!(-2.0))] {
            let q = write(&p, Some("back"), 0, key, x.clone());
            assert_eq!(look(&faces(&q, None)), look(&faces(&p, None)), "{key}");
            let f = &faces(&q, Some("back"))[0];
            let got = match key {
                "r" => 1.0 / f.c,
                "t" => f.t,
                _ => f.k,
            };
            assert!((got - x.as_f64().unwrap()).abs() < 1e-9, "{key} {got}");
        }
    }
}

/// 面を足す・消す・写すと、見ている所の面が動き、ほかの面はどちらの向きでも変わらない
#[test]
fn faces_are_counted_in_the_shown_order() {
    let curve = |v: &[Surface]| {
        v.iter()
            .map(|s| format!("{:.9}", s.c + 0.0))
            .collect::<Vec<_>>()
    };
    for reversed in [false, true] {
        let p = doc(reversed, json!({}));
        let shown = curve(&faces(&p, Some("back")));
        let check = |ops: Vec<doc_ops::DocOp>, want: &[String], at: &str| {
            let q = doc_ops::apply(&p, &ops).unwrap();
            assert_eq!(curve(&faces(&q, Some("back"))), want, "{at}");
            // 基本の系は同じ面を反対から見たもの
            let mut base: Vec<f64> = faces(&q, None).iter().map(|s| -s.c + 0.0).collect();
            base.reverse();
            let base: Vec<String> = base.iter().map(|c| format!("{c:.9}")).collect();
            assert_eq!(base, want, "{at}, base");
        };
        for pos in 0..=N {
            let mut want = shown.clone();
            // 端に足す面は端の面と同じ形、中は平面
            let new = match pos {
                0 => shown[0].clone(),
                N => shown[N - 1].clone(),
                _ => format!("{:.9}", 0.0),
            };
            want.insert(pos, new);
            let ops = face_count_ops(&p, Some("back"), "K", pos, false).unwrap();
            check(
                ops,
                &want,
                &format!("insert {pos}, base reversed {reversed}"),
            );
        }
        for pos in 0..N {
            let mut want = shown.clone();
            want.remove(pos);
            let ops = face_count_ops(&p, Some("back"), "K", pos, true).unwrap();
            check(
                ops,
                &want,
                &format!("delete {pos}, base reversed {reversed}"),
            );
            let mut want = shown.clone();
            want.insert(pos, shown[pos].clone());
            let ops = face_copy_ops(&p, Some("back"), "K", pos).unwrap();
            check(ops, &want, &format!("copy {pos}, base reversed {reversed}"));
        }
    }
}

/// 向きを変える状態の中の面の番号（面の上書き・ピックアップ）は、基本で面を消しても・足しても同じ面を指す
#[test]
fn numbers_in_the_state_follow_the_same_face() {
    let mut p = doc(false, json!({}));
    // 番号は基本の向き（中身の順）
    let edits = json!([{ "surface": 1, "set": { "conic": -9.0 } }]);
    let set = p.states[1].set.get_mut("K").unwrap();
    set.insert("surface_edits".into(), edits.clone());
    let edits_of = |ops: &[doc_ops::DocOp]| {
        let q = doc_ops::apply(&p, ops).unwrap();
        q.states[1].set["K"].get("surface_edits").cloned()
    };
    let count = |pos, remove| face_count_ops(&p, None, "K", pos, remove).unwrap();
    // 後の面を消しても・足しても番号はそのまま
    assert_eq!(edits_of(&count(2, true)), Some(edits.clone()));
    assert_eq!(edits_of(&count(3, false)), Some(edits));
    // その面を消すと外れ、前の面を消す・前に足すと 1 つずれる
    assert_eq!(edits_of(&count(1, true)), None);
    for (ops, to) in [(count(0, true), 0), (count(0, false), 2)] {
        assert_eq!(edits_of(&ops).unwrap()[0]["surface"], to);
    }
}

/// 基本の絞り・上書きの番号が、向きの違う状態で別の面へ移る足し方・消し方は断る。移らないものは通す
#[test]
fn counts_that_would_move_the_stop_in_a_state_are_refused() {
    let p = doc(false, json!({ "stop": 0 }));
    for state in [None, Some("back")] {
        let e = face_count_ops(&p, state, "K", 0, false).unwrap_err();
        assert!(e.contains("back"), "{e}");
    }
    // 中に足しても、どちらの向きでも前の面が絞り
    let ops = face_count_ops(&p, Some("back"), "K", 1, false).unwrap();
    let q = doc_ops::apply(&p, &ops).unwrap();
    assert_eq!(serde_json::to_value(&q).unwrap()["blocks"][2]["stop"], 0);
}

/// serve が返した面の値は基本の向きの番号で、どの状態を見ていても中身のその面に入る
#[test]
fn written_back_values_go_to_the_shown_face() {
    let old = json!({ "surface": 1, "set": { "conic": -5.0 } });
    let p = doc(false, json!({ "surface_edits": [old] }));
    let v = json!({ "blocks": [{ "id": "K", "faces": { "surface_edits": [
        old, { "surface": 0, "set": { "radius": -60.0 } }] } }] });
    let mut view = lensbench_docedit::gui_view::GuiView {
        state: Some("back".into()),
        ..Default::default()
    };
    let ops = write_back_ops(&p, &view, &v).unwrap();
    let q = doc_ops::apply(&p, &ops).unwrap();
    let b = &serde_json::to_value(&q).unwrap()["blocks"][2];
    assert_eq!(b["source"]["surfaces"][0]["radius"], -60.0, "{b}");
    assert_eq!(b["source"]["surfaces"][2]["radius"], 70.0, "{b}");
    assert_eq!(b["source"]["surfaces"][1]["conic"], -5.0, "{b}");
    assert!(b.get("surface_edits").is_none(), "{b}");
    // ロックした要素なら断る
    view.locked = vec!["K".into()];
    let e = write_back_ops(&p, &view, &v).unwrap_err();
    assert!(e.contains("locked"), "{e}");
    // 後ろの間隔（最後の面の厚さ）のソルブだけなら入る。ほかの面の厚さ・曲率は断る
    let solve = |surface: usize, kind: &str| {
        json!({ "blocks": [{ "id": "K", "last_surface": 2, "faces": { "surface_edits": [old],
            "surface_ops": [{ "op": "add_solve", "surface": surface, "kind": kind }] } }] })
    };
    let ops = write_back_ops(&p, &view, &solve(2, "marginal_height")).unwrap();
    let q = doc_ops::apply(&p, &ops).unwrap();
    let (was, b) = (
        serde_json::to_value(&p).unwrap()["blocks"][2].clone(),
        &serde_json::to_value(&q).unwrap()["blocks"][2],
    );
    assert_eq!(b["surface_ops"].as_array().unwrap().len(), 1, "{b}");
    assert_eq!(b["source"], was["source"]);
    assert_eq!(b["surface_edits"], was["surface_edits"]);
    for (i, kind) in [(1, "marginal_height"), (2, "marginal_angle")] {
        assert!(
            write_back_ops(&p, &view, &solve(i, kind)).is_err(),
            "{i} {kind}"
        );
    }
}

/// 状態が向きを変えるレンズは、中のガラスを空気にして分けない（分けた片方だけが反対を向く）
#[test]
fn a_lens_reversed_by_a_state_is_not_split() {
    let p = doc(false, json!({}));
    assert!(reshape_doc(&p, "K", 0, "", false).unwrap().is_err());
}

/// 状態が向きを書いているレンズを、その状態で見て反転すると、見ている向きが変わり、基本とほかの状態は変わらない（基本だけが
/// 変わり、見ている図はそのままだった）。基本と同じ向きになれば状態の値をやめる。図のキーと欄の「反転」で同じ
#[test]
fn reversing_turns_the_shown_orientation() {
    use lensbench_docedit::elem_doc::ElemDoc;
    use lensbench_docedit::fig_edit::{fig_ops, FigEdit};
    for reversed in [false, true] {
        let p = doc(reversed, json!({}));
        let shown = |q: &Project| {
            [None, Some("fwd"), Some("back")]
                .map(|st| ElemDoc::read(q, st, "K").unwrap().es.reversed)
        };
        assert_eq!(shown(&p), [reversed, reversed, !reversed]);
        let turn = |q: &Project, st: Option<&str>| {
            let ops = fig_ops(q, st, &FigEdit::Reverse { k: 0, faces: None })
                .unwrap()
                .unwrap();
            // 欄の「反転」も同じ操作
            let d = ElemDoc::read(q, st, "K").unwrap();
            let mut x = d.clone();
            x.es.reversed = !d.es.reversed;
            assert_eq!(x.ops(&d, q, st).unwrap(), ops, "{st:?}");
            doc_ops::apply(q, &ops).unwrap()
        };
        let q = turn(&p, Some("back"));
        assert_eq!(shown(&q), [reversed; 3]);
        assert_eq!(look(&faces(&q, None)), look(&faces(&p, None)));
        assert_eq!(look(&faces(&q, Some("back"))), look(&faces(&p, None)));
        assert!(q.states[1].set.get("K").is_none_or(|m| m.is_empty()));
        // 向きを書いていない状態と基本では、基本の向きが変わる（向きを書いた状態はそのまま）
        for st in [None, Some("fwd")] {
            assert_eq!(shown(&turn(&p, st)), [!reversed; 3], "{st:?}");
        }
    }
}

/// 基本の材料をモデルガラスでなくすと、数だけを変えていた状態には、それまでの材料が状態の値として残る（基本を見て打っても、
/// 基本が材料を上書きしていても、反転した玉でも）。基本をモデルガラスに替える間は、数だけの上書きのまま
#[test]
fn a_real_glass_in_the_base_keeps_the_model_glass_of_a_state() {
    let mats = |q: &Project, j: usize| [None, Some("back")].map(|st| faces(q, st)[j].mat.name());
    for reversed in [false, true] {
        for over in [false, true] {
            let mut v = serde_json::to_value(doc(reversed, json!({}))).unwrap();
            // 光の通る順で面 1 の後の媒質
            let k = usize::from(!reversed);
            let model = json!({ "n": 1.6, "v": 40, "dpgf": 0.01 });
            let mut own = vec![json!({ "surface": 1, "set": { "nd": 1.7 } })];
            if over {
                let e = json!({ "surface": 1, "set": { "medium": model } });
                v["blocks"][2]["surface_edits"] = json!([e.clone()]);
                own.insert(0, e);
            } else {
                v["blocks"][2]["source"]["surfaces"][k]["medium"] = model;
            }
            v["states"][1]["set"]["K"] = json!({ "surface_edits": own });
            let p = Project::from_json(&v.to_string()).unwrap();
            assert_eq!(
                mats(&p, 1),
                ["1.6,40,0.01", "1.7,40,0.01"],
                "{reversed} {over}"
            );
            let q = write(&p, None, 1, "material", json!("N-LAK9"));
            assert_eq!(mats(&q, 1), ["N-LAK9", "1.7,40,0.01"], "{reversed} {over}");
            let q = write(&p, None, 1, "material", json!("1.62,50"));
            assert_eq!(mats(&q, 1), ["1.62,50", "1.7,50"], "{reversed} {over}");
        }
    }
}

/// 状態の材料を基本に戻すと、基本がモデルガラスの数だけを変えている面でも、基本と同じ材料になる
#[test]
fn a_state_material_goes_back_to_the_changed_numbers_of_the_base() {
    let edits = json!([{ "surface": 0, "set": { "nd": 1.65 } }]);
    let mut v =
        serde_json::to_value(doc(false, json!({ "surface_edits": edits.clone() }))).unwrap();
    v["blocks"][2]["source"]["surfaces"][0]["medium"] = json!({ "n": 1.6, "v": 40 });
    v["states"][1]["set"] = json!({});
    let p = Project::from_json(&v.to_string()).unwrap();
    let mats = |q: &Project| [None, Some("back")].map(|st| faces(q, st)[0].mat.name());
    let set = |p: &Project, x: Option<Value>| {
        let ops = state_face_ops(p, "back", "K", 0, "material", x).unwrap();
        doc_ops::apply(p, &ops).unwrap()
    };
    let q = set(&p, Some(json!("1.8,30")));
    assert_eq!(mats(&q), ["1.65,40", "1.8,30"]);
    let q = set(&q, None);
    assert_eq!(mats(&q), ["1.65,40", "1.65,40"]);
    assert!(q.states[1].set.is_empty(), "{:?}", q.states[1].set);
    // 状態の材料は、基本が数だけを変えても変わらない。その形の文書は開ける
    let mut v = serde_json::to_value(&p).unwrap();
    v["blocks"][2]
        .as_object_mut()
        .unwrap()
        .remove("surface_edits");
    v["states"][1]["set"] = json!({ "K": { "surface_edits": [
        { "surface": 0, "set": { "medium": { "n": 1.8, "v": 30 } } }] } });
    let bare = Project::from_json(&v.to_string()).unwrap();
    let ops = [doc_ops::DocOp::SetBlock {
        block: "K".into(),
        fields: serde_json::Map::from_iter([("surface_edits".to_string(), edits)]),
    }];
    let q = doc_ops::apply(&bare, &ops).unwrap();
    assert_eq!(mats(&q), ["1.65,40", "1.8,30"]);
    let v = serde_json::to_value(&q).unwrap();
    lensbench_docedit::doc_open::open(&v, &root()).unwrap();
}

/// 材料とモデルガラスの数を 1 つの上書きに両方書いた面: 状態が受け継いだ数は、基本の材料を替えると一緒に替わる。状態の数は、
/// 書いた順によらず、ほかの値を書いても材料を基本に戻しても残る
#[test]
fn a_material_and_its_numbers_in_one_edit() {
    let mats = |q: &Project| [None, Some("back")].map(|st| faces(q, st)[0].mat.name());
    let glass = |n: f64, v: f64| json!({ "n": n, "v": v });
    let make = |base: Value, own: Value| {
        let mut v = serde_json::to_value(doc(false, json!({}))).unwrap();
        v["blocks"][2]["surface_edits"] = json!([{ "surface": 0, "set": base }]);
        v["states"][1]["set"] = json!({ "K": { "surface_edits": [{ "surface": 0, "set": own }] } });
        Project::from_json(&v.to_string()).unwrap()
    };
    let both = json!({ "medium": glass(1.7, 30.0), "nd": 1.66 });
    let mut own = both.clone();
    own["radius"] = json!(33);
    let p = make(both, own);
    assert_eq!(mats(&p), ["1.66,30", "1.66,30"]);
    for (m, name) in [(glass(1.62, 50.0), "1.62,50"), (json!("F2"), "F2")] {
        let edits = json!([{ "surface": 0, "set": { "medium": m } }]);
        let ops = [doc_ops::DocOp::SetBlock {
            block: "K".into(),
            fields: serde_json::Map::from_iter([("surface_edits".to_string(), edits)]),
        }];
        assert_eq!(mats(&doc_ops::apply(&p, &ops).unwrap()), [name, name]);
    }
    let set = |p: &Project, key: &str, x: Option<Value>| {
        let ops = state_face_ops(p, "back", "K", 0, key, x).unwrap();
        doc_ops::apply(p, &ops).unwrap()
    };
    let base = json!({ "medium": glass(1.6, 40.0) });
    let p = make(base, json!({ "nd": 1.55, "medium": glass(1.7, 30.0) }));
    assert_eq!(mats(&p), ["1.6,40", "1.55,30"]);
    let q = set(&p, "r", Some(json!(33.0)));
    assert_eq!(mats(&q), ["1.6,40", "1.55,30"]);
    assert_eq!(mats(&set(&q, "material", None)), ["1.6,40", "1.55,40"]);
}

/// 基本の面の種類を替えると、前の種類だけの値はどの状態からも外れる（ほかの値は残る）
#[test]
fn a_type_change_drops_the_values_of_the_old_type_from_the_states() {
    let edits = |c: f64| {
        json!([{ "surface": 0, "set": {
            "shape": "biconic_xy", "xy": { "norm": 6.0, "terms": [[2, 1, c]] }, "biconic": { "cx": 0.01, "conic_x": -1.0 }
        }}])
    };
    let mut v = serde_json::to_value(doc(false, json!({ "surface_edits": edits(0.0) }))).unwrap();
    let mut own = edits(1e-3);
    own[0]["set"]["conic"] = json!(-0.7);
    v["states"][0]["set"]["K"] = json!({ "surface_edits": own });
    let p = Project::from_json(&v.to_string()).unwrap();
    let q = write(&p, None, 0, "type", json!("STANDARD"));
    let st = serde_json::to_value(&q.states[0]).unwrap().to_string();
    assert!(
        !st.contains("xy") && !st.contains("biconic") && st.contains("-0.7"),
        "{st}"
    );
    assert_eq!(faces(&q, Some("fwd"))[0].k, -0.7);
    // トロイダルからほかの種類へ（前の種類の x の曲率が残ると組めない）
    let t = write(
        &write(&q, None, 1, "type", json!("TOROIDAL")),
        None,
        1,
        "cx",
        json!(0.02),
    );
    assert_eq!(faces(&t, None)[1].cx(), 0.02);
    let t = write(&t, None, 1, "type", json!("STANDARD"));
    assert_eq!(look(&faces(&t, None)), look(&faces(&q, None)));
}

/// 基本の面の種類を替えると、向きの同じ状態でも反対向きの状態でも、同じ面の前の種類の値だけが外れる。非球面の係数は、
/// 新しい種類が持てなければ外れる（残ると、その状態が組めない）
#[test]
fn a_type_change_clears_the_same_face_in_a_turned_state() {
    let mut xy = vec![0.0; 20];
    xy[4] = 1e-3;
    let kinds = [
        ("BICONICXY", "xy_coef", json!(xy)),
        ("FZERNSAG", "zern_coef", json!([0.0, 0.0, 0.0, 1e-3])),
        ("DGRATING", "grating_lines", json!(600.0)),
        ("BINARY_1", "binary1_coef", json!([0.0, 20.0])),
        ("BICONICXY", "asph", json!([0.0, 1e-5])),
    ];
    let set = |p: &Project, st: &str, face: usize, key: &str, v: &Value| {
        let o = state_face_ops(p, st, "K", face, key, Some(v.clone())).unwrap();
        doc_ops::apply(p, &o).unwrap()
    };
    let typ = |p: &Project, st: Option<&str>, i: usize| faces(p, st)[i].typ();
    for reversed in [false, true] {
        for rel in 0..N {
            // 状態の値は基本の向きの番号で書く。at は状態の系での番号
            for (st, at) in [("fwd", rel), ("back", N - 1 - rel)] {
                for (to, key, val) in &kinds {
                    let why = format!("reversed {reversed} 面 {rel} {st} {key}");
                    // 値を持てる種類にして、状態だけの値を書く。持てない種類の面には書けない
                    let from = match *key {
                        "asph" => "FZERNSAG",
                        _ => to,
                    };
                    let p = write(&doc(reversed, json!({})), None, rel, "type", json!(from));
                    let p = set(&p, st, rel, key, val);
                    // 別の面の、残るはずの値
                    let other = (at + 1) % N;
                    let doc_no = if st == "back" { N - 1 - other } else { other };
                    let p = set(&p, st, doc_no, "k", &json!(-0.7));
                    let to = match *key {
                        "asph" => *to,
                        _ => "STANDARD",
                    };
                    let q = write(&p, None, rel, "type", json!(to));
                    let set = serde_json::to_string(&q.states).unwrap();
                    for gone in ["xy", "zern", "asph", "grating", "binary1"] {
                        assert!(!set.contains(gone), "{why}: {set}");
                    }
                    assert_eq!(typ(&q, Some(st), at), typ(&q, None, rel), "{why}: {set}");
                    assert_eq!(faces(&q, Some(st))[other].k, -0.7, "{why}: {set}");
                }
            }
        }
    }
}

/// 基本の面をトロイダル・偶数次・奇数次の非球面に替えて値を書くと、向きを変える状態でも同じ面（反対の端から数えた面）が
/// その種類・その形になる
#[test]
fn a_new_type_stays_on_its_face_in_a_turned_state() {
    let kinds = [
        ("TOROIDAL", "cx", json!(0.02)),
        ("EVENASPH", "asph", json!([1e-4, 1e-6])),
        ("ODDASPHE", "asph", json!([0.0, 1e-4, 1e-5])),
    ];
    for reversed in [false, true] {
        for rel in 0..N {
            for (to, key, val) in &kinds {
                let why = format!("reversed {reversed} 面 {rel} {to}");
                let p = write(&doc(reversed, json!({})), None, rel, "type", json!(to));
                let p = write(&p, None, rel, key, val.clone());
                let (a, b) = (faces(&p, None), faces(&p, Some("back")));
                for i in 0..N {
                    let (x, y) = (&a[i], &b[N - 1 - i]);
                    assert_eq!(x.typ(), y.typ(), "{why}: {i}");
                    let (u, v) = (x.shape().sag(1.5, 2.0).0, y.shape().sag(-1.5, 2.0).0);
                    assert!((u + v).abs() < 1e-15, "{why}: {i}: {u} {v}");
                }
                let typ = lensbench_core::edit::surf_type_parse(to).unwrap();
                assert_eq!(a[rel].typ(), typ, "{why}");
                let plain = faces(&doc(reversed, json!({})), None);
                let of = |s: &Surface| s.shape().sag(1.5, 2.0).0;
                assert!((of(&a[rel]) - of(&plain[rel])).abs() > 1e-6, "{why}");
            }
        }
    }
}

/// 面の (x, y) の位相 [rad]（回折しない面は None）
fn phase(s: &Surface, x: f64, y: f64) -> Option<f64> {
    match s.action() {
        lensbench_core::action::Action::Diffract(d) => d.map(|d| d.phase(x, y).0),
        _ => None,
    }
}

/// 基本の面を回折格子・Binary 1 に替えて値を書く、Binary 2 の次数を変えると、どの向きの状態で見て書いても、同じ面だけがその種類・
/// その値になる（向きを変える状態では、y 軸のまわりに 180° 回した位相）
#[test]
fn a_diffractive_type_stays_on_its_face_in_a_turned_state() {
    let binary2 = json!({ "binary2": { "phase": { "order": 1.0, "norm": 5.0, "coef": [-20.0] } } });
    let coef = json!([3.0, 20.0, 0.0, 7.0, -5.0]);
    type Case<'a> = (&'a str, &'a [(&'a str, Value)]);
    let grating = [
        ("grating_lines", json!(600.0)),
        ("grating_order", json!(-1.0)),
    ];
    let binary1 = [
        ("binary1_order", json!(2.0)),
        ("binary1_norm", json!(4.0)),
        ("binary1_coef", coef),
    ];
    let order = [("binary2_order", json!(3.0))];
    let cases: [Case; 3] = [
        ("DGRATING", &grating),
        ("BINARY_1", &binary1),
        ("BINARY_2", &order),
    ];
    for reversed in [false, true] {
        for seen in [None, Some("fwd"), Some("back")] {
            for rel in 0..N {
                for (to, vals) in &cases {
                    let why = format!("reversed {reversed} {seen:?} 面 {rel} {to}");
                    let mut p = doc(reversed, json!({}));
                    if *to == "BINARY_2" {
                        // 種類の替えでは作れないので、中身に書いておく
                        let turned = reversed != (seen == Some("back"));
                        let i = if turned { N - 1 - rel } else { rel };
                        let mut v = serde_json::to_value(&p).unwrap();
                        v["blocks"][2]["source"]["surfaces"][i]["action"] = binary2.clone();
                        p = Project::from_json(&v.to_string()).unwrap();
                    } else {
                        p = write(&p, seen, rel, "type", json!(to));
                    }
                    for (key, v) in vals.iter() {
                        p = write(&p, seen, rel, key, v.clone());
                    }
                    let v = serde_json::to_value(&p).unwrap();
                    assert!(v["blocks"][2].get("surface_edits").is_none(), "{why}");
                    let other = if seen == Some("back") {
                        None
                    } else {
                        Some("back")
                    };
                    let (a, b) = (faces(&p, seen), faces(&p, other));
                    let typ = lensbench_core::edit::surf_type_parse(to).unwrap();
                    for i in 0..N {
                        let (x, y) = (&a[i], &b[N - 1 - i]);
                        assert_eq!(x.typ(), y.typ(), "{why}: {i}");
                        assert_eq!(x.typ() == typ, i == rel, "{why}: {i}");
                        let (u, v) = (phase(x, 1.5, 2.0), phase(y, -1.5, 2.0));
                        assert_eq!(u.is_some(), i == rel, "{why}: {i}");
                        let gap = u.unwrap_or(0.0) - v.unwrap_or(0.0);
                        assert!(gap.abs() < 1e-9, "{why}: {i}: {u:?} {v:?}");
                    }
                    let s = &a[rel];
                    match *to {
                        "DGRATING" => {
                            let g = s.grating().unwrap();
                            assert_eq!((g.lines_per_mm, g.order), (600.0, -1.0), "{why}");
                        }
                        "BINARY_1" => {
                            let b = s.bin1().unwrap();
                            assert_eq!((b.order, b.poly.norm()), (2.0, 4.0), "{why}");
                            assert_eq!(b.poly.coef(), [3.0, 20.0, 0.0, 7.0, -5.0], "{why}");
                        }
                        _ => assert_eq!(s.bin2().unwrap().order, 3.0, "{why}"),
                    }
                }
            }
        }
    }
}

/// 理想レンズは空気の中だけに置ける。面の並びの面を替えると中身に書かれ、種類を戻すと、状態が持つ焦点距離も外れる
#[test]
fn a_paraxial_surface_is_written_in_a_surface_list() {
    let mut v = serde_json::to_value(doc(false, json!({}))).unwrap();
    v["blocks"][2] =
        json!({ "type": "surfaces", "id": "K", "surfaces": [{ "radius": 40, "conic": -1 }] });
    v["states"][1] = json!({ "name": "back" });
    let p = Project::from_json(&v.to_string()).unwrap();
    let p = write(&p, None, 0, "type", json!("PARAXIAL"));
    let p = write(&p, None, 0, "focal", json!(80.0));
    let v = serde_json::to_value(&p).unwrap();
    let action = json!({ "paraxial": { "f": 80.0 } });
    assert_eq!(v["blocks"][2]["surfaces"][0]["action"], action);
    assert!(v["blocks"][2].get("surface_edits").is_none(), "{v}");
    let focal = |p: &Project, st| faces(p, st)[0].focal();
    assert_eq!([None, Some("back")].map(|st| focal(&p, st)), [80.0; 2]);
    let own = state_face_ops(&p, "back", "K", 0, "focal", Some(json!(60.0))).unwrap();
    let p = doc_ops::apply(&p, &own).unwrap();
    assert_eq!([None, Some("back")].map(|st| focal(&p, st)), [80.0, 60.0]);
    let q = write(&p, None, 0, "type", json!("STANDARD"));
    let standard = lensbench_core::surface::SurfType::Standard;
    for st in [None, Some("back")] {
        assert_eq!(faces(&q, st)[0].typ(), standard, "{st:?}");
    }
}

/// 種類が働き（回折の位相）で決まる面を、形で決まる種類に替えると、働きが外れてその種類になる
#[test]
fn a_surface_with_a_phase_changes_to_a_shape() {
    let mut v = serde_json::to_value(doc(false, json!({}))).unwrap();
    let e = (v["blocks"].as_array_mut().unwrap().iter_mut())
        .find(|b| b["id"] == "K")
        .unwrap();
    e["source"]["surfaces"][1]["action"] =
        json!({ "binary2": { "phase": { "order": 1.0, "norm": 10.0, "coef": [-20.0] } } });
    let p = Project::from_json(&v.to_string()).unwrap();
    let name = |s: &Surface| lensbench_core::edit::surf_type_name(s.typ());
    assert_eq!(name(&faces(&p, None)[1]), "BINARY_2");
    for to in ["STANDARD", "EVENASPH", "ODDASPHE", "TOROIDAL"] {
        let q = write(&p, None, 1, "type", json!(to));
        assert_eq!(name(&faces(&q, None)[1]), to);
    }
}

/// 面の誤差の、状態が自分の値を持つ項目はその状態に、ほかの項目は基本に書く（同じ `figure_error` の中でも項目ごと）。状態が持つ
/// 誤差を基本で外しても、系は組める
#[test]
fn parts_of_a_figure_error_go_where_they_are_owned() {
    let e = json!({
        "zernike": {"fringe": true, "norm": 9.0, "coef": [0.0, 0.0, 0.0, 1e-3], "extrapolate": true,
            "dx": 0.0, "dy": 0.0},
        "grid": null, "added": null, "size": null, "scale": 1.0, "angle": 0.0, "on": true
    });
    let p = write(&doc(false, json!({})), None, 1, "figure_error", e);
    let ops = state_face_ops(&p, "fwd", "K", 1, "err_on", Some(json!(false))).unwrap();
    let p = doc_ops::apply(&p, &ops).unwrap();
    let on = |p: &Project, st, i: usize| {
        let f = faces(p, st)[i].figure_error.clone();
        f.map(|e| (e.on(), e.scale(), e.angle()))
    };
    assert_eq!(on(&p, None, 1), Some((true, 1.0, 0.0)));
    assert_eq!(on(&p, Some("fwd"), 1), Some((false, 1.0, 0.0)));
    // 一度に来た項目も分けて書く
    let q = write(
        &p,
        Some("fwd"),
        1,
        "figure_error",
        json!({"on": true, "scale": 3.0, "angle": 20.0}),
    );
    assert_eq!(on(&q, Some("fwd"), 1), Some((true, 3.0, 20.0)));
    assert_eq!(on(&q, None, 1), Some((true, 3.0, 20.0)));
    let q = write(&p, None, 1, "figure_error", json!({"scale": 2.0}));
    assert_eq!(on(&q, Some("fwd"), 1), Some((false, 2.0, 0.0)));
    let q = write(&p, None, 1, "figure_error", Value::Null);
    assert_eq!((on(&q, None, 1), on(&q, Some("fwd"), 1)), (None, None));
}

/// 状態だけにある面の誤差（上書き）の一部を変えても、ほかの項目は残る
#[test]
fn a_figure_error_of_a_state_keeps_its_other_parts() {
    let e = json!({ "zernike": {"fringe": true, "norm": 9.0, "coef": [0.0, 0.0, 0.0, 1e-3],
        "extrapolate": true, "dx": 0.0, "dy": 0.0} });
    let mut v = serde_json::to_value(doc(false, json!({}))).unwrap();
    v["states"][0]["set"] =
        json!({ "K": { "surface_edits": [{ "surface": 1, "set": { "figure_error": e } }] } });
    let mut p = Project::from_json(&v.to_string()).unwrap();
    for part in [
        json!({"zernike": {"dx": 0.5}}),
        json!({"size": {"measure": "rms", "value": 2.0, "unit": "um"}}),
        json!({"size": {"unit": "wave", "wavelength": 0.5}}),
    ] {
        p = write(&p, Some("fwd"), 1, "figure_error", part);
    }
    assert!(faces(&p, None)[1].figure_error.is_none());
    let e = faces(&p, Some("fwd"))[1].figure_error.clone().unwrap();
    let z = e.zern().unwrap();
    assert_eq!((z.coef[3], z.dx), (1e-3, 0.5));
    let s = e.size().unwrap();
    // 数を書かずに単位だけを替えると、大きさは 2 µm のまま
    assert_eq!((s.value, s.wavelength), (4.0, Some(0.5)));
}

/// 品や読んだファイルの面の誤差は上書きに持ち、状態の並びは基本の写しから始まる。状態で変えた項目だけが残り、ほかは基本に付いて行く。
/// 基本で誤差を外せば、状態からも消える（大きさの無い読めない誤差が残っていた）
#[test]
fn states_follow_the_other_parts_of_an_overridden_figure_error() {
    let e = json!({
        "zernike": {"fringe": true, "norm": 9.0, "coef": [0.0, 0.0, 0.0, 1e-3], "extrapolate": true,
            "dx": 0.0, "dy": 0.0},
        "grid": null, "added": null, "angle": 0.0, "on": true, "scale": null,
        "size": {"measure": "pv", "value": 1.0, "unit": "um", "wavelength": null, "radius": null}
    });
    let edits = json!([{ "surface": 1, "set": { "figure_error": e } }]);
    let p = doc(false, json!({ "surface_edits": edits }));
    let ops = state_face_ops(&p, "fwd", "K", 1, "err_on", Some(json!(false))).unwrap();
    let p = doc_ops::apply(&p, &ops).unwrap();
    let at = |p: &Project, st| faces(p, st)[1].figure_error.clone();
    let set = |v: Value| write(&p, None, 1, "figure_error", v);

    let q = set(json!({"size": {"value": 3.0}, "angle": 10.0, "zernike": {"dx": 0.5}}));
    let (a, b) = (at(&q, None).unwrap(), at(&q, Some("fwd")).unwrap());
    assert!(a.on() && !b.on());
    assert_eq!((b.size(), b.angle()), (a.size(), 10.0));
    assert_eq!(b.zern(), a.zern());
    // 大きさから倍率へ
    let q = set(json!({"size": null, "scale": 2.0}));
    let b = at(&q, Some("fwd")).unwrap();
    assert!(!b.on() && b.size().is_none() && b.scale() == 2.0);

    let q = set(Value::Null);
    assert!(at(&q, None).is_none() && at(&q, Some("fwd")).is_none());
    let v = serde_json::to_value(&q).unwrap();
    assert!(!v["states"].to_string().contains("figure_error"), "{v}");
}

/// 面 1 に PV 1.0 µm の誤差があり、状態 at が own（面の誤差の値の名前と値）を持つ文書。over なら誤差は上書きに
fn sized(over: bool, at: &str, own: (&str, Value)) -> Project {
    let e = json!({
        "zernike": {"fringe": true, "norm": 9.0, "coef": [0.0, 0.0, 0.0, 1e-3], "extrapolate": true,
            "dx": 0.0, "dy": 0.0},
        "size": {"measure": "pv", "value": 1.0, "unit": "um"}
    });
    let p = match over {
        true => {
            let edits = json!([{ "surface": 1, "set": { "figure_error": e } }]);
            doc(false, json!({ "surface_edits": edits }))
        }
        false => write(&doc(false, json!({})), None, 1, "figure_error", e),
    };
    let ops = state_face_ops(&p, at, "K", 1, own.0, Some(own.1)).unwrap();
    doc_ops::apply(&p, &ops).unwrap()
}

/// 基本と 2 つの状態の、面 1 の誤差の中身に掛ける数
fn gains(p: &Project) -> Vec<f64> {
    [None, Some("fwd"), Some("back")]
        .map(|st| faces(p, st)[1].figure_error.as_ref().unwrap().gain())
        .to_vec()
}

fn assert_close(a: &[f64], b: &[f64], what: &str) {
    let near = |(a, b): (&f64, &f64)| (a - b).abs() <= 1e-8 * b.abs();
    assert!(a.iter().zip(b).all(near), "{what}: {a:?} {b:?}");
}

/// 大きさの決め方・単位を替えても、基本・状態の誤差の大きさは変わらない。誤差が面の行にあっても上書きにあっても、状態が大きさを
/// 持っても倍率を持っても、どの状態を見ながらでも、数を書いても書かなくても
#[test]
fn recasting_a_figure_error_keeps_its_size_in_every_state() {
    let steps = [
        json!({"unit": "wave", "wavelength": 0.5}),
        json!({"measure": "rms"}),
        json!({"measure": "pv", "unit": "fringe", "wavelength": 0.6328}),
        Value::Null,
        json!({"measure": "rms", "unit": "um"}),
        Value::Null,
        json!({"measure": "pv", "unit": "um"}),
    ];
    // 0.5 µm は波長 0.5 µm の波にすると 1.0 で、基本の前の数と同じになる。最後は、状態が自分の項を持つ
    let owns = [
        ("err_size", json!(0.5)),
        ("err_size", json!(2.0)),
        ("err_size", json!(0.0)),
        ("err_scale", json!(0.2)),
        (
            "figure_error",
            json!({"zernike": {"coef": [0.0, 0.0, 0.0, 0.0, 2e-3]}}),
        ),
    ];
    for i in 0..owns.len() * 2 * 2 * 3 * 2 {
        let (own, i) = (&owns[i % owns.len()], i / owns.len());
        let (over, i) = (i % 2 == 0, i / 2);
        let (at, i) = (["fwd", "back"][i % 2], i / 2);
        let (seen, numbers) = ([None, Some("fwd"), Some("back")][i % 3], i / 3 == 0);
        let mut p = sized(over, at, own.clone());
        let was = gains(&p);
        for size in &steps {
            let e = faces(&p, seen)[1].figure_error.clone().unwrap();
            // 倍率の誤差には単位の欄が無い
            if e.size().is_none() && size.get("measure").is_none() {
                continue;
            }
            let mut v = json!({ "size": size });
            if numbers {
                // GUI は、見ている面の大きさを新しい決め方で書く
                let x = lensbench_docedit::face_error::number_in(&e, &full(&e, size)).unwrap();
                match size.is_null() {
                    true => v["scale"] = json!(x),
                    false => v["size"]["value"] = json!(x),
                }
            }
            p = write(&p, seen, 1, "figure_error", v);
            let what = format!("{over} {at} {own:?} {seen:?} {numbers} {size}");
            assert_close(&gains(&p), &was, &what);
        }
    }
}

/// 誤差 e の大きさの決め方に size を重ねた値
fn full(e: &lensbench_core::figure::FigureError, size: &Value) -> Value {
    let mut v = serde_json::to_value(e).unwrap();
    match size.as_object() {
        None => v["size"] = Value::Null,
        Some(s) => {
            for (k, x) in s {
                v["size"][k] = x.clone();
            }
        }
    }
    v
}

/// 測った波長を替えると、波・縞で書いた数はそのままで、基本も状態も同じ比で変わる
#[test]
fn a_new_test_wavelength_keeps_the_numbers() {
    for over in [false, true] {
        let p = sized(over, "fwd", ("err_size", json!(0.5)));
        let p = write(
            &p,
            None,
            1,
            "figure_error",
            json!({"size": {"unit": "wave", "wavelength": 0.5}}),
        );
        let was = gains(&p);
        let q = write(
            &p,
            None,
            1,
            "figure_error",
            json!({"size": {"wavelength": 0.6}}),
        );
        let want: Vec<f64> = was.iter().map(|g| g * 1.2).collect();
        assert_close(&gains(&q), &want, "wavelength");
    }
}

/// 状態の大きさを換算できなければ、理由を出して断る
#[test]
fn a_size_of_a_state_that_cannot_be_converted_is_refused() {
    let p = write(
        &sized(false, "fwd", ("err_size", json!(0.5))),
        None,
        1,
        "figure_error",
        json!({"size": null}),
    );
    let ops = state_face_ops(&p, "fwd", "K", 1, "err_scale", Some(json!(-0.1))).unwrap();
    let p = doc_ops::apply(&p, &ops).unwrap();
    let w = FaceWrite::Face {
        k: 0,
        rel: 1,
        key: "figure_error".into(),
        value: json!({"size": {"measure": "pv", "unit": "um"}}),
    };
    let r = face_ops(&p, &["K".to_string()], &[], None, &[w]).unwrap();
    assert!(r.unwrap_err().contains("fwd"));
}

/// 回折格子・Binary 1 などの面に足した面の誤差は、どの向きの状態で見て書いても、中身のその面に付く（反対向きの状態では、y 軸の
/// まわりに 180° 回した形）。種類を後から替えても残る
#[test]
fn a_figure_error_stays_on_a_diffractive_face_in_a_turned_state() {
    let e = json!({
        "zernike": {"fringe": true, "norm": 9.0, "coef": [0.0, 1e-3, 5e-4, 2e-3, 7e-4], "extrapolate": true,
            "dx": 0.3, "dy": 0.0},
        "size": {"measure": "pv", "value": 2.0, "unit": "um"}, "angle": 20.0
    });
    for i in 0..2 * 3 * N * 4 * 2 {
        let (reversed, i) = (i % 2 == 1, i / 2);
        let (seen, i) = ([None, Some("fwd"), Some("back")][i % 3], i / 3);
        let (rel, i) = (i % N, i / N);
        let to = ["DGRATING", "BINARY_1", "SZERNSAG", "EVENASPH"][i % 4];
        let why = format!("reversed {reversed} {seen:?} 面 {rel} {to} {}", i / 4);
        let mut steps = [("type", json!(to)), ("figure_error", e.clone())];
        if i / 4 == 1 {
            steps.reverse();
        }
        let mut p = doc(reversed, json!({}));
        for (key, v) in steps {
            p = write(&p, seen, rel, key, v);
        }
        let unit = json!({"size": {"measure": "rms", "unit": "wave", "wavelength": 0.5}});
        let q = write(&p, seen, rel, "figure_error", unit);
        for p in [&p, &q] {
            let v = serde_json::to_value(p).unwrap();
            assert!(v["blocks"][2].get("surface_edits").is_none(), "{why}");
            let other = (seen != Some("back")).then_some("back");
            let (a, b) = (faces(p, seen), faces(p, other));
            for i in 0..N {
                let (x, y) = (&a[i].figure_error, &b[N - 1 - i].figure_error);
                assert_eq!(
                    (x.is_some(), y.is_some()),
                    (i == rel, i == rel),
                    "{why}: {i}"
                );
                let (Some(x), Some(y)) = (x, y) else { continue };
                let (u, v) = (x.eval(1.5, 2.0).0, y.eval(-1.5, 2.0).0);
                assert!(u != 0.0 && (u + v).abs() < 1e-12, "{why}: {u} {v}");
                assert!((x.angle() - 20.0).abs() < 1e-12, "{why}");
            }
        }
        let at = |p: &Project| faces(p, seen)[rel].figure_error.clone().unwrap();
        let (u, v) = (at(&p).eval(1.5, 2.0).0, at(&q).eval(1.5, 2.0).0);
        assert!((u - v).abs() < 1e-9 * u.abs(), "{why}: {u} {v}");
    }
}

/// 面・向き・誤差の持ち方・状態の値・見る状態・新しい決め方を乱数で選んで続けて替えても、基本と 2 つの状態の、誤差のある面・大きさ・
/// 効くか・角度は変わらず、断られない（反対向きの状態を見て替えると、基本の別の面を見て基本の大きさが変わっていた）
#[test]
fn recasting_in_any_order_keeps_every_figure_error() {
    use lensbench_docedit::face_error::number_in;
    let mut s: u64 = 12345;
    let mut rnd = |n: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        ((s >> 11) % n as u64) as usize
    };
    const SEEN: [Option<&str>; 3] = [None, Some("fwd"), Some("back")];
    // 誤差のある面の番号と、その誤差
    let at = |p: &Project, st| {
        let f = faces(p, st);
        let i = f.iter().position(|f| f.figure_error.is_some()).unwrap();
        (i, f[i].figure_error.clone().unwrap())
    };
    for case in 0..200 {
        let (reversed, over, sized, rel) = (rnd(2) == 1, rnd(2) == 1, rnd(2) == 1, rnd(N));
        let mut e = json!({
            "zernike": {"fringe": true, "norm": 9.0, "coef": [0.0, 2e-4, 0.0, 1e-3, 3e-4], "extrapolate": true,
                "dx": 0.3, "dy": 0.0},
            "angle": 10.0
        });
        let num = match sized {
            true => {
                e["size"] = json!({"measure": "pv", "value": 1.0, "unit": "um"});
                "err_size"
            }
            false => {
                e["scale"] = json!(0.7);
                "err_scale"
            }
        };
        let mut p = match over {
            true => {
                let edits = json!([{ "surface": rel, "set": { "figure_error": e } }]);
                doc(reversed, json!({ "surface_edits": edits }))
            }
            false => write(&doc(reversed, json!({})), None, rel, "figure_error", e),
        };
        for st in ["fwd", "back"] {
            let (f, v) = match rnd(4) {
                0 => continue,
                1 => ("err_on", json!(false)),
                2 => (num, json!(0.5)),
                _ => (num, json!(0.31)),
            };
            let ops = state_face_ops(&p, st, "K", rel, f, Some(v)).unwrap();
            p = doc_ops::apply(&p, &ops).unwrap();
        }
        let all = |p: &Project| {
            SEEN.map(|st| {
                let (i, e) = at(p, st);
                (i, e.on(), e.angle(), e.gain())
            })
        };
        let was = all(&p);
        let mut log = vec![format!("{case}: {reversed} {over} {sized} {rel}")];
        for _ in 0..5 {
            let seen = SEEN[rnd(3)];
            let (i, e) = at(&p, seen);
            let v = match rnd(4) {
                0 => {
                    let scale = json!({ "size": null });
                    json!({ "size": null, "scale": number_in(&e, &scale).unwrap() })
                }
                k => {
                    let m = if k == 1 { "rms" } else { "pv" };
                    let unit = ["um", "wave", "fringe"][rnd(3)];
                    let mut v = json!({ "size": { "measure": m, "unit": unit, "wavelength": 0.6328, "radius": null } });
                    v["size"]["value"] = json!(number_in(&e, &v).unwrap());
                    v
                }
            };
            log.push(format!("{seen:?} {i} {v}"));
            let w = FaceWrite::Face {
                k: 0,
                rel: i,
                key: "figure_error".into(),
                value: v,
            };
            let ops = face_ops(&p, &["K".to_string()], &[], seen, &[w]).unwrap();
            p = doc_ops::apply(&p, &ops.unwrap_or_else(|e| panic!("{e} {log:?}"))).unwrap();
            for (a, b) in all(&p).iter().zip(&was) {
                assert_eq!((a.0, a.1, a.2), (b.0, b.1, b.2), "{log:?}");
                assert!((a.3 - b.3).abs() < 1e-7 * b.3.abs(), "{a:?} {b:?} {log:?}");
            }
        }
    }
}

/// 反対向きの状態を見ながら、倍率から PV へ、PV から倍率へ替えても、基本の大きさは変わらない（誤差は面 0 の行）
#[test]
fn recasting_in_a_turned_state_reads_the_base_at_its_own_face() {
    let e = json!({
        "zernike": {"fringe": true, "norm": 9.0, "coef": [0.0, 0.0, 0.0, 1e-3], "extrapolate": true,
            "dx": 0.0, "dy": 0.0},
        "scale": 0.7
    });
    let p = write(&doc(false, json!({})), None, 0, "figure_error", e);
    let ops = state_face_ops(&p, "back", "K", 0, "err_scale", Some(json!(0.31))).unwrap();
    let mut p = doc_ops::apply(&p, &ops).unwrap();
    for v in [
        json!({"size": {"measure": "pv", "unit": "um"}}),
        json!({"size": null}),
    ] {
        p = write(&p, Some("back"), N - 1, "figure_error", v.clone());
        let gain = |st, i: usize| faces(&p, st)[i].figure_error.as_ref().unwrap().gain();
        let got = [
            gain(None, 0),
            gain(Some("fwd"), 0),
            gain(Some("back"), N - 1),
        ];
        assert_close(&got, &[0.7, 0.7, 0.31], &v.to_string());
    }
}

/// 向きをほかの状態からピックアップで写した状態でも、打った値は見ている面に入る（反対の端の面に入っていた）
#[test]
fn a_state_that_picks_up_the_direction_writes_the_shown_face() {
    let e = json!({ "surface_edits": [{ "surface": 0, "set": { "radius": 40 } }] });
    let mut v = serde_json::to_value(doc(false, e)).unwrap();
    v["states"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "name": "pick",
        "picks": [{ "to": { "block": "K", "item": "reversed" }, "from": "back" }] }));
    let p = Project::from_json(&v.to_string()).unwrap();
    assert_eq!(
        look(&faces(&p, Some("pick"))),
        look(&faces(&p, Some("back")))
    );
    for (key, value) in [("r", json!(-33.0)), ("semi", json!(4.0))] {
        let [back, pick] = ["back", "pick"].map(|s| {
            let w = FaceWrite::Face {
                k: 0,
                rel: 2,
                key: key.into(),
                value: value.clone(),
            };
            let o = face_ops(&p, &["K".to_string()], &[3], Some(s), &[w]);
            faces(&doc_ops::apply(&p, &o.unwrap().unwrap()).unwrap(), Some(s))
        });
        match key {
            "r" => assert!((pick[2].c + 1.0 / 33.0).abs() < 1e-15),
            _ => assert_eq!(pick[2].semi, 4.0),
        }
        assert_eq!(look(&pick), look(&back), "{key}");
    }
}

/// 基本の向きを図・欄で替えても、自分で向きを書いた状態の要素は変わらず、上書きは面に付いたまま
#[test]
fn reversing_the_base_leaves_a_state_with_its_own_direction() {
    use lensbench_docedit::elem_doc::reverse_ops;
    for own in [false, true] {
        let e = json!({ "surface_edits": [{ "surface": 0, "set": { "radius": 40 } }] });
        let mut v =
            serde_json::to_value(doc(false, if own { json!({}) } else { e.clone() })).unwrap();
        if own {
            v["states"][1]["set"]["K"]["surface_edits"] = e["surface_edits"].clone();
        }
        let p = Project::from_json(&v.to_string()).unwrap();
        let ops = reverse_ops(&p, None, "K", None).unwrap().unwrap();
        let q = doc_ops::apply(&p, &ops).unwrap();
        let back = |q: &Project| look(&faces(q, Some("back")));
        assert_eq!(back(&q), back(&p), "{own}");
        let c = |q: &Project| faces(q, None).iter().map(|f| f.c).collect::<Vec<_>>();
        let (a, mut b) = (c(&p), c(&q));
        b.reverse();
        assert_eq!(a, b.iter().map(|x| 0.0 - x).collect::<Vec<_>>(), "{own}");
    }
}
