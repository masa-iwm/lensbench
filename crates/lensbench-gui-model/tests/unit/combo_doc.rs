//! 画面が持つ文書の試験

use lensbench_docedit::doc::Doc;
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::selection::Place;
use lensbench_gui_model::catalog::CatEdit;
use lensbench_gui_model::catalog::LensRow;
use lensbench_gui_model::combo_doc::{lens_doc, test_doc, test_lens};
use lensbench_gui_model::combo_doc::{ComboDoc, Snap};
use serde_json::json;

/// 文書 p（見え方は既定）
fn doc_of(p: lensbench_project::Project) -> ComboDoc {
    let mut d = ComboDoc::default();
    d.put_doc(p, &Default::default()).unwrap();
    d
}

/// 空の文書: 要素も状態も無く、見え方は既定。保存の形は空の文書の形
#[test]
fn the_empty_document_is_empty() {
    let mut d = ComboDoc::default();
    assert!(d.view().is_empty());
    assert_eq!(d.census(), [0; 3]);
    assert!(*d.gui_view() == lensbench_docedit::gui_view::GuiView::default());
    let want = serde_json::to_value(lensbench_docedit::doc_open::empty()).unwrap();
    assert_eq!(d.project_file(), want);
}

/// 基本の面の上書きを変えると、正の状態の並びの受け継いだ項目も付いていく（状態で変えた項目は残る）
#[test]
fn base_edits_follow_into_the_states_of_the_truth() {
    let mut l = test_lens("L1");
    l["surface_edits"] = json!([{"surface": 0, "set": {"conic": -0.5}}]);
    let mut v = serde_json::to_value(test_doc(
        json!({"type": "epd", "value": 5.0}),
        vec![l, json!({"type": "air", "t": 5.0})],
    ))
    .unwrap();
    v["states"] = json!([{"name": "S", "set": {"L1": {"surface_edits": [
        {"surface": 0, "set": {"conic": -0.5, "radius": 40.0}}]}}}]);
    let mut d = ComboDoc::of_json(&v, std::path::Path::new(""));
    // 面の表・要素の欄と同じ、ブロックの欄の書き換え
    let ops = [lensbench_project::doc_ops::DocOp::SetBlock {
        block: "L1".into(),
        fields: json!({"surface_edits": [{"surface": 0, "set": {"conic": -1.0}}]})
            .as_object()
            .unwrap()
            .clone(),
    }];
    d.apply_ops(&ops, None).unwrap();
    let t = serde_json::to_value(d.truth()).unwrap();
    let es = &t["states"][0]["set"]["L1"]["surface_edits"];
    assert_eq!(
        es,
        &json!([{"surface": 0, "set": {"conic": -1.0, "radius": 40.0}}])
    );
}

/// 正のブロックの id は変わらない: 前に要素を足しても後の要素の id はずれず、状態の値も同じブロックに付いたまま。
/// カタログの玉の型番を替えると、id が前の型番なら新しい型番への id の変更になる
#[test]
fn ids_in_the_truth_stay() {
    use lensbench_docedit::fig_edit::FigEdit;
    let mut v = serde_json::to_value(test_doc(
        json!({"type": "epd", "value": 5.0}),
        vec![
            test_lens("L1"),
            json!({"type": "air", "id": "A1", "t": 5.0}),
        ],
    ))
    .unwrap();
    v["states"] = json!([{"name": "S", "set": {"A1": {"t": 7.0}}}]);
    let mut d = ComboDoc::of_json(&v, std::path::Path::new(""));
    let set0 = serde_json::to_value(d.truth()).unwrap()["states"][0]["set"].clone();
    let pick = lensbench_docedit::elem::Block::new(lensbench_docedit::elem::ElemKind::Plate);
    d.apply_cat(CatEdit::Fig {
        edits: vec![FigEdit::Insert {
            at: 0,
            pick: Box::new(pick),
            air: 5.0,
            split: true,
            lock: false,
        }],
        refocus: false,
    });
    let ids = d.view().ids();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[1], "L1", "{ids:?}");
    let t1 = serde_json::to_value(d.truth()).unwrap();
    assert_eq!(t1["states"][0]["set"], set0);
    // 型番の差し替え
    let row = |part: &str| LensRow {
        vendor: "V".into(),
        part: part.into(),
        efl: 50.0,
        diameter: 25.4,
        thickness: 3.0,
        ..Default::default()
    };
    d.place = Place::End;
    let e = d.target().add_row(&row("AAA"), &[]);
    d.apply_cat(e);
    let t2 = serde_json::to_value(d.truth()).unwrap();
    assert!(t2.to_string().contains("\"id\":\"AAA\""), "{t2}");
    let k = d.view().len() - 1;
    let (_, e) = d.target().replace_row(k, &row("BBB")).unwrap();
    d.apply_cat(e);
    let t3 = serde_json::to_value(d.truth()).unwrap();
    assert!(t3.to_string().contains("\"id\":\"BBB\""), "{t3}");
    assert!(!t3.to_string().contains("\"id\":\"AAA\""), "{t3}");
}

/// カタログの玉は足すと中身がロックされ（見え方）、差し替えた先もロック（位置のロックは元のまま）。カタログでない
/// 要素はロックしない
#[test]
fn catalog_lenses_come_locked() {
    use lensbench_docedit::fig_edit::FigEdit;
    let row = |part: &str| LensRow {
        vendor: "V".into(),
        part: part.into(),
        efl: 50.0,
        diameter: 25.4,
        thickness: 3.0,
        ..Default::default()
    };
    let mut d = ComboDoc::default();
    let e = d.target().add_row(&row("AAA"), &[]);
    d.apply_cat(e);
    assert!(d.gui_view().is_locked("AAA"), "{:?}", d.gui_view());
    assert!(!d.gui_view().place_locked("AAA"));
    // 中身のロックを外し位置だけロックして差し替えると、中身はロックし位置のロックは残る
    let mut v = d.gui_view().clone();
    v.set_lock("AAA", false, true);
    d.apply_ops(&[], Some(&v)).unwrap();
    let (_, e) = d.target().replace_row(0, &row("BBB")).unwrap();
    d.apply_cat(e);
    assert!(d.gui_view().is_locked("BBB"), "{:?}", d.gui_view());
    assert!(d.gui_view().place_locked("BBB"));
    assert!(!d.gui_view().is_locked("AAA"));
    d.apply_cat(CatEdit::Fig {
        edits: vec![FigEdit::Insert {
            at: 0,
            pick: Box::new(lensbench_docedit::elem::Block::new(
                lensbench_docedit::elem::ElemKind::Plate,
            )),
            air: 5.0,
            split: true,
            lock: false,
        }],
        refocus: false,
    });
    assert_eq!(d.gui_view().locked, vec!["BBB".to_string()]);
}

/// 型番に `/`・`:` を含む品も、型番から付いた id（`-` に替えたもの）なら差し替えで新しい型番の id に付け直す
#[test]
fn swapping_renames_ids_made_from_part_numbers() {
    let row = |part: &str| LensRow {
        vendor: "V".into(),
        part: part.into(),
        efl: 50.0,
        diameter: 25.4,
        thickness: 3.0,
        ..Default::default()
    };
    let mut d = ComboDoc::default();
    let e = d.target().add_row(&row("AB/12"), &[]);
    d.apply_cat(e);
    assert_eq!(d.view().ids(), vec!["AB-12".to_string()]);
    let (_, e) = d.target().replace_row(0, &row("CD:3")).unwrap();
    d.apply_cat(e);
    assert_eq!(d.view().ids(), vec!["CD-3".to_string()]);
    // 同じ品の 2 個目の `型番#2` も付け直し、人が付けた名前は残す
    let e = d.target().add_row(&row("CD:3"), &[]);
    d.apply_cat(e);
    assert_eq!(d.view().ids(), vec!["CD-3".to_string(), "CD-3#2".into()]);
    let (_, e) = d.target().replace_row(1, &row("EF/4")).unwrap();
    d.apply_cat(e);
    assert_eq!(d.view().ids(), vec!["CD-3".to_string(), "EF-4".into()]);
    let named = lensbench_project::doc_ops::DocOp::RenameBlock {
        block: "EF-4".into(),
        to: "EF-4#x".into(),
    };
    d.apply_ops(&[named], None).unwrap();
    let (_, e) = d.target().replace_row(1, &row("GH")).unwrap();
    d.apply_cat(e);
    assert_eq!(d.view().ids(), vec!["CD-3".to_string(), "EF-4#x".into()]);
}

/// カタログの玉を最後に足すと、前の最後の玉の後（像面までだった空気）は 5 mm になり、像面は系ができたら近軸の
/// 焦点へ（refocus）。1 枚目の後の空気は焦点距離のまま残らない（2 枚目で像面が遠くに残らない）
#[test]
fn adding_at_the_end_refocuses() {
    let row = |part: &str, efl: f64| LensRow {
        vendor: "V".into(),
        part: part.into(),
        efl,
        diameter: 25.4,
        thickness: 3.0,
        pieces: 1,
        ..Default::default()
    };
    let mut d = ComboDoc::default();
    let e = d.target().add_row(&row("A", 45.0), &[]);
    d.apply_cat(e);
    assert!(d.refocus.take().is_some());
    let e = d.target().add_row(&row("B", 100.0), &[]);
    d.apply_cat(e);
    assert!(d.refocus.is_some());
    assert_eq!(d.view().len(), 2);
    assert_eq!(d.view().air(0), Some(5.0));
}

/// 保存するプロジェクト（正と見え方）を開き直しても、作業の保存から戻しても同じ文書。例題全部で
#[test]
fn the_saved_file_opens_as_the_same_document() {
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let dir = root.join("examples/projects");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let f = e.unwrap().path();
        if f.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        let Ok(opened) = lensbench_docedit::doc::Doc::open(&v, &dir, None) else {
            continue;
        };
        let mut d = ComboDoc::of_json(&v, &dir);
        // 画面の文書に置いても、開いた文書（正と見え方）のまま
        assert!(d.is_at(&opened), "{f:?}");
        let want = d.project_file();
        let mut again = ComboDoc::of_json(&want, &dir);
        assert_eq!(again.project_file(), want, "{f:?}");
        let mut back = ComboDoc::of_mark(Doc::of_stored(&want));
        assert_eq!(back.project_file(), want, "{f:?}");
        n += 1;
    }
    assert!(n > 20, "{n}");
}

/// 見え方は文書の操作に付いていく: id を変えた要素のロックは新しい id に、消した要素のロックは消え、名前を変えた
/// 状態は今の状態のまま、消した状態は基本に、足した状態は今の状態に
#[test]
fn the_view_follows_the_operations() {
    use lensbench_project::doc_ops::DocOp;
    let mut d = doc_of(lens_doc(2.5, 2.0, &[5.0, 5.0]));
    let add = [DocOp::AddState {
        state: "S".into(),
        from: None,
        after: None,
    }];
    d.apply_ops(&add, None).unwrap();
    let ids = d.view().ids();
    let (a, b) = (ids[0].clone(), ids[1].clone());
    let mut v = d.gui_view().clone();
    v.set_lock(&a, true, true);
    v.set_lock(&b, true, false);
    v.state = Some("S".into());
    d.apply_ops(&[], Some(&v)).unwrap();
    let ops = [DocOp::RenameBlock {
        block: a.clone(),
        to: "X".into(),
    }];
    d.apply_ops(&ops, None).unwrap();
    let g = d.gui_view();
    assert!(
        g.is_locked("X") && g.place_locked("X") && !g.is_locked(&a),
        "{g:?}"
    );
    assert!(d.view().locked(0));
    let ops = [DocOp::RemoveBlock {
        block: b.clone(),
        air: true,
    }];
    d.apply_ops(&ops, None).unwrap();
    assert_eq!(d.gui_view().locked, vec!["X".to_string()]);
    let ops = [DocOp::RenameState {
        state: "S".into(),
        to: "T".into(),
    }];
    d.apply_ops(&ops, None).unwrap();
    assert_eq!(d.gui_view().state.as_deref(), Some("T"));
    let ops = [DocOp::AddState {
        state: "U".into(),
        from: Some("T".into()),
        after: None,
    }];
    d.apply_ops(&ops, None).unwrap();
    assert_eq!(d.gui_view().state.as_deref(), Some("U"));
    let ops = [DocOp::RemoveState { state: "U".into() }];
    d.apply_ops(&ops, None).unwrap();
    assert_eq!(d.gui_view().state, None);
}

/// 別の文書から作った写しは、版が同じでも中身を比べる（作業の保存から戻した文書の未保存の印）
#[test]
fn a_snap_of_another_document_compares_the_content() {
    let saved = Snap::of_mark(doc_of(lens_doc(2.5, 2.0, &[5.0])).mark_ref());
    let d = doc_of(lens_doc(2.5, 2.0, &[5.0, 5.0]));
    assert!(!saved.same(&d));
    assert!(Snap::of(&d).same(&d));
}

#[test]
fn census_matches_json_walk_with_groups_splitters_detectors_and_edits() {
    use serde_json::json;
    fn json_census(p: &lensbench_project::Project) -> [usize; 3] {
        fn walk(bs: &serde_json::Value, top: bool, n: &mut [usize; 3]) {
            for (i, b) in bs.as_array().into_iter().flatten().enumerate() {
                let ty = b["type"].as_str().unwrap_or_default();
                let lead =
                    top && i == 0 && ty == "stop" && b["id"].as_str().unwrap_or("").is_empty();
                if lensbench_docedit::beam_doc::ELEMS.contains(&ty) && !lead {
                    n[0] += 1;
                    for k in ["surface_edits", "surface_ops"] {
                        n[2] += b[k].as_array().map_or(0, Vec::len);
                    }
                }
                for k in lensbench_project::BLOCK_LISTS {
                    if let Some(sub) = b.pointer(k) {
                        walk(sub, false, n);
                    }
                }
            }
        }
        let mut n = [0, p.states.len(), 0];
        let v = serde_json::to_value(&p.blocks).unwrap();
        walk(&v, true, &mut n);
        n
    }
    let raw = json!({
        "wavelengths": [{ "um": 0.5875618 }],
        "aperture": { "type": "epd", "value": 4.0 },
        "states": [
            { "name": "S1", "set": {} },
            { "name": "S2", "set": {} }
        ],
        "blocks": [
            { "type": "stop", "semi": 2.0 },
            { "type": "air", "t": 5.0 },
            {
                "type": "lens",
                "id": "L1",
                "source": { "surfaces": [
                    { "radius": 40.0, "t": 4.0, "medium": "BK7", "semi": 8.0 },
                    { "radius": -40.0, "semi": 8.0 }
                ]},
                "surface_edits": [{ "surface": 1, "set": { "radius": 45.0 } }]
            },
            {
                "type": "group",
                "id": "G1",
                "blocks": [
                    { "type": "stop", "id": "S_IN", "semi": 3.0 },
                    {
                        "type": "lens",
                        "id": "L2",
                        "source": { "surfaces": [{ "radius": 0.0, "t": 2.0, "semi": 5.0 }] },
                        "surface_ops": [{ "op": "add_solve", "surface": 0, "kind": "marginal_height", "value": 0.0 }]
                    }
                ]
            },
            {
                "type": "splitter",
                "id": "BS1",
                "form": "plate",
                "semi": 6.0,
                "thickness": 2.0,
                "glass": "BK7",
                "ports": {
                    "b": [
                        { "type": "air", "t": 10.0 },
                        {
                            "type": "lens",
                            "id": "LB",
                            "source": { "surfaces": [{ "radius": 50.0, "t": 3.0, "semi": 6.0 }] },
                            "surface_edits": [{ "surface": 1, "set": { "t": 3.5 } }]
                        },
                        { "type": "camera", "id": "CAM_B", "sensor": { "pixel_um": 5.0, "pixels": [100, 100], "qe": 0.5 }, "exposure_s": 0.01 }
                    ],
                    "c": [
                        { "type": "mirror", "id": "M1", "fold": [45.0, 0.0], "surface": { "semi": 6.0 } }
                    ],
                    "d": []
                }
            },
            { "type": "air", "t": 20.0 },
            { "type": "camera", "id": "CAM_TOP", "sensor": { "pixel_um": 5.0, "pixels": [100, 100], "qe": 0.5 }, "exposure_s": 0.01 }
        ]
    });
    let p = lensbench_project::Project::from_json(&raw.to_string()).unwrap();
    let expected = json_census(&p);
    let d = doc_of(p);
    assert_eq!(d.census(), expected);
    assert_eq!(expected, [6, 2, 3]);
}

/// プロジェクトの状態のピックアップ（states[].picks）は、ほかの要素の行を元にするものも含めて、画面の文書の
/// 正（serve・操作の記録が読む）にそのまま入る
#[test]
fn state_picks_stay_in_the_document() {
    let picks = serde_json::json!([
        {"to": {"block": "L1", "item": "decenter/1"}, "from": "A", "scale": 2.0},
        {"to": {"block": "L1", "surface": 1, "field": "radius"}, "offset": 0.5},
        {"to": {"system": "wavelengths/0/um"}, "from": "A"},
        {"to": {"system": "fields/weights/0"}, "from": "A"},
        {"to": {"block": "L2", "surface": 1, "field": "radius"}, "src": {"block": "L1", "surface": 1, "field": "radius"}},
        {"to": {"system": "wavelengths/1/um"}, "src": {"block": "L1", "item": "decenter/0"}}
    ]);
    let mut v = serde_json::to_value(lensbench_gui_model::combo_doc::lens_doc(
        2.5,
        5.0,
        &[5.0, 5.0],
    ))
    .unwrap();
    v["states"] = serde_json::json!([{"name": "A"}, {"name": "B", "picks": picks}]);
    let mut cd = ComboDoc::of_json(&v, std::path::Path::new(""));
    let t = serde_json::to_value(cd.truth()).unwrap();
    let b = t["states"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "B")
        .unwrap();
    let mut got: Vec<String> = b["picks"]
        .as_array()
        .unwrap()
        .iter()
        .map(serde_json::Value::to_string)
        .collect();
    let mut want: Vec<String> = picks
        .as_array()
        .unwrap()
        .iter()
        .map(serde_json::Value::to_string)
        .collect();
    got.sort();
    want.sort();
    assert_eq!(got, want, "{t}");
}

/// 機構部品を差し替えると、型番から付いた名前は新しい型番に付け直し（後ろにつないだ部品と部品表の欄も付いていく）、
/// 前の品に入らなくて保持していなかった要素は、入る品なら保持して座に合わせる。人の付けた名前は残す
#[test]
fn a_replaced_mechanical_part_takes_the_new_name_and_holds() {
    use lensbench_docedit::elem::mech::new_mech;
    use lensbench_gui_model::catalog::RowKind;
    let lens = LensRow {
        vendor: "V".into(),
        part: "AAA".into(),
        efl: 50.0,
        diameter: 25.4,
        thickness: 3.0,
        ..Default::default()
    };
    let mech = |part: &str, hold: f64| LensRow {
        vendor: "V".into(),
        part: part.into(),
        kind: RowKind::Mech,
        source: Some("/x/parts.json".into()),
        raw: json!({ "mech": { "holds": { "diameter": hold } } }),
        ..Default::default()
    };
    let lenses = [lens.clone()];
    let mut d = ComboDoc::default();
    let e = d.target().add_row(&lens, &[]);
    d.apply_cat(e);
    // 同じ品を 2 つ（2 つ目は「M1 2」）。径 25.4 のレンズは入らない
    for name in ["M1", "M1 2"] {
        let e = d.target().add_row(&mech("M1", 12.7), &lenses);
        assert!(matches!(&e, CatEdit::Mech(_, n) if n == name), "{e:?}");
        d.apply_cat(e);
    }
    let mut p = d.truth();
    let mut tail = new_mech("tail", "V", "", "T1");
    tail.after = Some("M1 2".into());
    p.mechanics.push(tail);
    p.parts = vec![lensbench_project::PartInfo {
        at: "M1 2".into(),
        note: "spare".into(),
        ..Default::default()
    }];
    let mut d = doc_of(p);
    assert!(d.truth_ref().mechanics[1].holds.is_empty());
    let (_, e) = (d.target())
        .replace_mech("M1 2", &mech("SM1L10", 25.4), &lenses)
        .unwrap();
    assert!(matches!(&e, CatEdit::Mech(_, n) if n == "SM1L10"), "{e:?}");
    d.apply_cat(e);
    let t = d.truth();
    let m = &t.mechanics[1];
    assert_eq!((m.name.as_str(), m.seat), ("SM1L10", true));
    assert_eq!(m.holds, ["AAA"]);
    assert_eq!(t.mechanics[2].after.as_deref(), Some("SM1L10"));
    assert_eq!(t.parts[0].at, "SM1L10");
    assert_eq!(t.mechanics[0].name, "M1");
    // 人の付けた名前は残す。入らない品に替えても保持は残し、文に注意を付ける
    let mut p = t.clone();
    p.mechanics[1].name = "front tube".into();
    p.mechanics[2].after = Some("front tube".into());
    let d = doc_of(p);
    let (msg, e) = (d.target())
        .replace_mech("front tube", &mech("M1", 12.7), &lenses)
        .unwrap();
    assert!(msg.contains('⚠'), "{msg}");
    let CatEdit::Mech(p, name) = e else { panic!() };
    assert_eq!(name, "front tube");
    assert_eq!(p.mechanics[1].holds, ["AAA"]);
}

/// 待っている像面合わせは、像面までの間隔を決めたときだけやめる（ほかの値・要素の追加では残る）
#[test]
fn a_decided_image_gap_stops_the_waiting_refocus() {
    use lensbench_gui_model::refocus::Refocus;
    let air = |t: f64| json!({"type": "air", "t": t});
    let doc = |a: f64, last: f64, more: bool| {
        let mut b = vec![test_lens("L1"), air(a), test_lens("L2"), air(last)];
        if more {
            b.extend([test_lens("L3"), air(7.0)]);
        }
        test_doc(json!({"type": "epd", "value": 5.0}), b)
    };
    for asked in [false, true] {
        for (to, stays) in [
            (doc(5.0, 12.0, false), false),
            (doc(6.0, 50.0, false), true),
            (doc(5.0, 50.0, true), true),
        ] {
            let mut d = doc_of(doc(5.0, 50.0, false));
            match asked {
                true => d.focusing = Some(Refocus::Added),
                false => d.refocus = Some(Refocus::Added),
            }
            d.put_doc(to, &Default::default()).unwrap();
            let left = d.refocus.is_some() || d.focusing.is_some();
            assert_eq!(left, stays, "{:?}", d.view().ids());
        }
    }
}
