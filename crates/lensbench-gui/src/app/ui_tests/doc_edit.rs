//! GUI の編集が文書の操作で当たる。結果の文書は期待値（[`crate::expect`]、前の当て方＝組合せに当てて文書にしたのと
//! 同じだった結果から作った）と比べる

use super::*;
use lensbench_docedit::face_edit::FaceWrite;

/// 面の表の行ごと・値ごとに、操作にした変更の文書が期待値と同じ（当てられない変更は断る）
#[test]
fn face_ops_match_the_expected_documents() {
    let _g = serial();
    let r = root();
    let mut native = 0;
    let (mut ends, mut state_gaps, mut docs, mut splits, mut bs, mut back) = (0, 0, 0, 0, 0, 0);
    let mut ex = crate::expect::Expect::new("face_ops");
    for (f, state) in [
        ("P3_fold", None),
        ("P5_triplet_blocks", None),
        ("P6_states_focus_group", None),
        ("P6_states_focus_group", Some("near")),
        ("P7_zmx_groups", None),
        ("P8_catalog_two", None),
        ("P11_flat_double_pass", None),
        ("P13_spherical_fold", None),
        ("P17_zoom_three_groups", None),
        ("P19_tube_cage", None),
        ("P20_mach_zehnder", None),
        // 往路を戻って BS の口 D へ出る系（状態で経路を変える）
        ("P16_twyman_green", None),
        ("P16_twyman_green", Some("test arm")),
        ("P16_twyman_green", Some("reference arm")),
        ("P21_dispersion_balance", None),
        ("P26_arm_stops", None),
        ("P26_arm_stops", Some("test arm")),
        ("P26_arm_stops", Some("reference arm")),
        // 合成の系: BS の口の先の群と状態
        ("syn3", None),
        ("syn3", Some("x")),
    ] {
        let file = if f.starts_with("syn") {
            r.join(format!(
                "crates/lensbench-docedit/tests/data/doc_edit/{f}.json"
            ))
        } else {
            r.join(format!("examples/projects/{f}.json"))
        };
        let mut h = harness(Args {
            open: Some(file),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        if state.is_some() {
            pick_state(&mut h, state);
        }
        let core = &mut h.state_mut().c;
        let t = core.d.doc.truth();
        let view = core.d.doc.view();
        let spans = lens_data::elem_spans(
            &view.span_ids(),
            &core.d.sys.elem_blocks,
            view.lead_stop,
            &core.d.sys.ld_rows,
        );
        let m = core.face_map(&spans);
        let st_name = core.d.doc.gui_view().state.clone();
        let st = st_name.as_deref();
        let rows = core.d.sys.ld_rows.clone();
        assert!(rows.len() > 2, "{f}");
        // 往路を戻って口 D へ出る分岐した BS（1 回目の後の間隔は出る口、戻りに通った後の間隔は D の先の頭の空気）と出る口
        let on_path = match st {
            Some(n) => t.with_state(n).unwrap(),
            None => t.clone(),
        };
        let back_d: Vec<(String, usize)> = lensbench_project::rows::rows(&on_path)
            .into_iter()
            .filter(|r| r.back_to_d)
            .filter_map(|r| Some((r.id, r.port?)))
            .collect();
        let kind = |k: usize| {
            use lensbench_docedit::block_read::BlockRead;
            lensbench_docedit::doc_edit::find_block(&t.blocks, m.ids.get(k)?).map(|b| b.elem_kind())
        };
        // 物体面（0）と像面（最後）の行も
        // 追跡で求めた値（自動の半直径・ソルブの厚さ）は OS の数学ライブラリで末尾の桁が違うので、10 桁に丸めて当てる
        // （場合の名前と文書が OS によらない）
        let r10 = |x: f64| -> f64 { format!("{x:.9e}").parse().unwrap() };
        // 傾けたレンズ・折った後のレンズも、向きが逆の厚みを断る。ビームスプリッターのガラスの中の折りは断らない
        for &(j, refused) in super::doc_edit_tools::turned_glass(f, state) {
            assert!(!rows[j].material.is_empty(), "{f} surface {j}");
            let t = Map::from_iter([("t".to_string(), json!(-rows[j].t))]);
            let r = m.route(j, t, &|_, _| None, &kind);
            assert_eq!(r.is_err(), refused, "{f} surface {j}");
        }
        for (j, row) in rows.iter().enumerate() {
            let mut tries = vec![
                (
                    "r",
                    json!(if row.r == 0.0 { 50.0 } else { r10(row.r * 1.1) }),
                ),
                ("c", json!(0.01)),
                ("k", json!(-0.5)),
                ("semi", json!(r10(row.semi + 0.5))),
                ("semi", json!("auto")),
                ("t", json!(r10(row.t.abs() + 0.25))),
                ("material", json!("N-BK7")),
                ("material", json!("")),
                ("t", json!(120.0)),
                ("coating", json!("AR")),
                ("asph", json!([0.0, 1e-5])),
                ("comment", json!("x")),
            ];
            // 戻りの光の厚さは負の数が光の進む向き（ガラスの厚みは、向きが逆の正の数を断る）
            if row.t < 0.0 {
                tries.push(("t", json!(r10(row.t - 0.25))));
            }
            for (key, value) in tries {
                let mut fields = Map::new();
                fields.insert(key.into(), value.clone());
                let Ok((writes, _)) = m.route(j, fields, &|_, _| None, &kind) else {
                    continue;
                };
                // 行の厚さのうち空気の分だけを変える（当てる側と同じ）。空気が負になる値は断る
                let on = core.d.doc.gui_view().on_path(&t);
                let Ok(writes) = m.to_air(j, row.t, writes, &on, st) else {
                    continue;
                };
                let mut via_doc = false;
                let new = match lensbench_docedit::doc_edit::face_ops(
                    // 当てる側（`Core::apply_writes`）と同じく、今の経路で見た写しから
                    &core.d.doc.gui_view().on_path(&t),
                    &m.ids,
                    &m.counts(),
                    st,
                    &writes,
                ) {
                    Some(ops) => ops.and_then(|ops| lensbench_project::doc_ops::apply(&t, &ops)),
                    None => {
                        // ブロックの操作にならない当て先は文書の写しに当てる
                        let own = &core.d.doc.gui_view().sys_own;
                        let locked = |id: &str| core.d.doc.gui_view().is_locked(id);
                        let sd = lensbench_docedit::doc_edit::face_doc(
                            &t, &m.ids, st, own, &locked, &writes,
                        );
                        let Some(sd) = sd else {
                            panic!("{f} {st:?} surface {j} {key}: {writes:?} falls back");
                        };
                        docs += 1;
                        via_doc = true;
                        sd.map(|sd| sd.doc())
                    }
                };
                let port_of = |k: &usize| Some(back_d.iter().find(|(id, _)| *id == m.ids[*k])?.1);
                let to_port = writes.iter().find_map(|w| match w {
                    FaceWrite::Gap { k, t: x } => Some((k, port_of(k)?, *x)),
                    FaceWrite::BackGap { k, t: x } => Some((k, 2, *x)),
                    _ => None,
                });
                if let Some((k, port, x)) = to_port {
                    let q = new.expect("the gap after the BS");
                    let d = match lensbench_docedit::doc_edit::find_block(&q.blocks, &m.ids[*k]) {
                        Some(lensbench_project::Block::Splitter { spec, .. }) => {
                            match [&spec.ports.b, &spec.ports.c, &spec.ports.d][port].first() {
                                Some(lensbench_project::Block::Air { t, .. }) => Some(*t),
                                _ => None,
                            }
                        }
                        _ => None,
                    };
                    assert_eq!(d, Some(x), "{f} {st:?} surface {j} {key}={value}");
                    ex.line(
                        format_args!("{f} {st:?} surface {j} {key}={value} back"),
                        crate::expect::digest(&q),
                    );
                    back += usize::from(port == 2);
                    continue;
                }
                let new = new.map(|p| {
                    let mut b = serde_json::to_value(p).unwrap();
                    if via_doc {
                        b.as_object_mut().unwrap().remove("gui");
                    }
                    b
                });
                ex.line(
                    format_args!("{f} {st:?} surface {j} {key}={value}"),
                    crate::expect::outcome(&new),
                );
                if new.is_ok() {
                    splits += usize::from(
                        writes
                            .iter()
                            .any(|w| matches!(w, FaceWrite::Reshape { .. })),
                    );
                    native += 1;
                    bs += usize::from(writes.iter().any(|w| match w {
                            FaceWrite::Face { k, .. } | FaceWrite::Gap { k, .. } => {
                                lensbench_docedit::doc_edit::find_block(&t.blocks, &m.ids[*k])
                                    .is_some_and(|b| matches!(b, lensbench_project::Block::Splitter { spec, .. } if !spec.ports.is_empty()))
                            }
                            _ => false,
                        }));
                    ends += usize::from(writes.iter().any(|w| matches!(w, FaceWrite::End { .. })));
                    state_gaps += usize::from(
                        st.is_some() && writes.iter().any(|w| matches!(w, FaceWrite::Gap { .. })),
                    );
                }
            }
        }
    }
    assert!(native > 300, "{native}");
    // 物体面・像面の値と、状態を選んだときの間隔も操作になる
    assert!(ends > 20 && state_gaps > 0, "{ends} {state_gaps}");
    // 物体距離・前の絞りの後の間隔・要素の分け直しは文書の写しで
    assert!(docs > 20 && splits > 1, "{docs} {splits}");
    // 分岐した BS の面と、口の先の頭の空気も操作になる
    assert!(bs > 5, "{bs}");
    // 戻りに BS を通った後の間隔は D の先の頭の空気に書く（P16・P26 の状態ごと）
    assert!(back >= 5, "{back}");
    ex.check();
}

/// 組合せの系で表の値を変えると元に戻す段が 1 つ積まれ、元に戻す・やり直すで文書の正が前・後に戻る
#[test]
fn face_edit_undoes_and_redoes() {
    let _g = serial();
    let r = root();
    for (f, state) in [
        ("P6_states_focus_group", Some("near")),
        ("P20_mach_zehnder", None),
    ] {
        let mut h = harness_quiet(Args {
            open: Some(r.join(format!("examples/projects/{f}.json"))),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        if state.is_some() {
            pick_state(&mut h, state);
        }
        // 要素の中の面の半径と、要素の最後の面の厚さ（後の空気）
        let core = &h.state().c;
        let view = core.d.doc.view();
        let spans = lens_data::elem_spans(
            &view.span_ids(),
            &core.d.sys.elem_blocks,
            view.lead_stop,
            &core.d.sys.ld_rows,
        );
        let rows = core.d.sys.ld_rows.clone();
        // 曲率を持つ面のある要素（BS・鏡の面は平面）
        let s = spans
            .iter()
            .flatten()
            .find(|s| rows[s[0]].r.is_finite() && rows[s[0]].r != 0.0)
            .or(spans.iter().flatten().next())
            .copied()
            .expect("an element");
        let mut edits = vec![(s[1], lens_data::Col::T, json!(rows[s[1]].t.abs() + 0.5))];
        if rows[s[0]].r.is_finite() && rows[s[0]].r != 0.0 {
            edits.insert(0, (s[0], lens_data::Col::R, json!(rows[s[0]].r * 1.2)));
        }
        for (j, col, value) in edits {
            let p0 = h.state_mut().c.d.doc.project();
            let depth0 = h.state().c.undo_list(true).len();
            h.state_mut().update(Msg::LensData(lens_data::Act::Edit {
                j,
                col,
                value: value.clone(),
            }));
            settle(&mut h);
            let p1 = h.state_mut().c.d.doc.project();
            assert_ne!(p0, p1, "{f} surface {j} {col:?}={value}");
            assert_eq!(
                h.state().c.undo_list(true).len(),
                depth0 + 1,
                "{f} surface {j}"
            );
            h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
            settle(&mut h);
            assert_eq!(h.state_mut().c.d.doc.project(), p0, "{f} surface {j}: undo");
            h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
            settle(&mut h);
            assert_eq!(h.state_mut().c.d.doc.project(), p1, "{f} surface {j}: redo");
        }
    }
}

/// 自作の玉に面を足す・消すと、ほかの所の面の参照（ここでは機構部品の `on`）も番号が付いて来て、元に戻せる
#[test]
fn face_insert_follows_face_references() {
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P19_tube_cage.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let core = &h.state().c;
    let view = core.d.doc.view();
    let ids = view.span_ids();
    let spans = lens_data::elem_spans(
        &ids,
        &core.d.sys.elem_blocks,
        view.lead_stop,
        &core.d.sys.ld_rows,
    );
    let k = ids.iter().position(|id| id == "L1").expect("L1");
    let s = spans[k].expect("L1 rows");
    let p0 = h.state_mut().c.d.doc.project();
    assert_eq!(
        p0["mechanics"][1]["on"],
        json!({"block": "L1", "surface": 1})
    );
    h.state_mut().update(Msg::LensData(lens_data::Act::Ops(vec![
        json!({"op": "insert_surface", "at": s[0]}),
    ])));
    settle(&mut h);
    let p1 = h.state_mut().c.d.doc.project();
    assert_eq!(
        p1["mechanics"][1]["on"],
        json!({"block": "L1", "surface": 2})
    );
    h.state_mut().update(Msg::LensData(lens_data::Act::Ops(vec![
        json!({"op": "delete_surfaces", "surfaces": [s[0]]}),
    ])));
    settle(&mut h);
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
    // 機構部品が載る面は消せない
    h.state_mut().update(Msg::LensData(lens_data::Act::Ops(vec![
        json!({"op": "delete_surfaces", "surfaces": [s[0] + 1]}),
    ])));
    settle(&mut h);
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(h.state_mut().c.d.doc.project(), p1);
}

/// 面を足せない要素の前に平面を置き、その平面を消すと元の文書。絞りを要素の面にして、元に戻せる
#[test]
fn plane_and_stop_edits_go_through_document_ops() {
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P5_triplet_blocks.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let spans = |h: &Harness<'static, App>| {
        let core = &h.state().c;
        let view = core.d.doc.view();
        let ids = view.span_ids();
        let s = lens_data::elem_spans(
            &ids,
            &core.d.sys.elem_blocks,
            view.lead_stop,
            &core.d.sys.ld_rows,
        );
        (ids, s)
    };
    let ops = |h: &mut Harness<'static, App>, o: serde_json::Value| {
        h.state_mut()
            .update(Msg::LensData(lens_data::Act::Ops(vec![o])));
        settle(h);
        assert_eq!(h.state().test_state()["status_error"], false);
    };
    let p0 = h.state_mut().c.d.doc.project();
    let (ids, s) = spans(&h);
    // 面を足せない L2（.zmx の玉）の前。消すと間隔は前の Z1 の後の空気に戻る
    let k = ids.iter().position(|id| id == "L2").expect("L2");
    ops(
        &mut h,
        json!({"op": "insert_surface", "at": s[k].unwrap()[0]}),
    );
    let p1 = h.state_mut().c.d.doc.project();
    let (ids, s) = spans(&h);
    let k = ids.iter().position(|id| id == "S1").expect("S1 placed");
    let order: Vec<_> = p1["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].clone())
        .collect();
    assert!(order.contains(&json!("S1")), "{order:?}");
    ops(
        &mut h,
        json!({"op": "delete_surfaces", "surfaces": [s[k].unwrap()[0]]}),
    );
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
    // 絞りを L2 の表の 2 行目の面に（絞りの要素 STO1 があるので前の絞りは出入りしない）
    let (ids, s) = spans(&h);
    let k = ids.iter().position(|id| id == "L2").expect("L2");
    ops(
        &mut h,
        json!({"op": "set_stop", "surface": s[k].unwrap()[0] + 1}),
    );
    let p2 = h.state_mut().c.d.doc.project();
    let l2 = p2["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "L2")
        .unwrap();
    // L2 は裏返しなので、表の 2 行目は玉の面 0
    assert_eq!(l2["stop"], 0, "{l2}");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// 並びの編集（裏返し・後の空気・入れ替え・外す）が文書の操作で当たり、元に戻せる
#[test]
fn element_list_edits_go_through_document_ops() {
    use crate::combo::FigAct;
    use lensbench_docedit::fig_edit::FigEdit as E;
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P8_catalog_two.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    let ids = h.state().c.d.doc.view().span_ids();
    let k = ids.iter().position(|x| !x.is_empty()).expect("an element");
    let order = |p: &serde_json::Value| -> Vec<String> {
        p["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|b| b["type"] != "air")
            .map(|b| b["id"].as_str().unwrap_or("").to_string())
            .collect()
    };
    let edits = [
        E::Reverse { k, faces: None },
        E::Gap { k: Some(k), t: 7.5 },
        E::Swap { k, dir: 1 },
        E::Remove(k),
    ];
    for e in edits {
        let before = h.state_mut().c.d.doc.project();
        h.state_mut().c.apply_fig(FigAct::Edit(e.clone()));
        settle(&mut h);
        assert_eq!(h.state().test_state()["status_error"], false, "{e:?}");
        let after = h.state_mut().c.d.doc.project();
        assert_ne!(before, after, "{e:?}");
        match &e {
            E::Swap { .. } => assert_ne!(order(&before), order(&after)),
            E::Remove(_) => assert_eq!(order(&after).len() + 1, order(&before).len()),
            _ => {}
        }
    }
    // 全部元に戻すと開いたときの文書
    for _ in 0..4 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// マルチコンフィグの表の編集（列の操作と、ON/OFF・後の空気・群の移動・系の値・置き方のセル）が文書の操作で当たり、元に戻せる
#[test]
fn table_edits_go_through_document_ops() {
    use lensbench_gui_model::state_table::{Item, McEdit, SysQ, Val};
    let _g = serial();
    let r = root();
    let mut h = harness_quiet(Args {
        open: Some(r.join("examples/projects/P6_states_focus_group.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    assert!(h.state().c.d.doc.view().ids().iter().any(|x| x == "L3"));
    let l3 = "L3".to_string();
    let edits = [
        McEdit::Set(Item::Shift(0), Some("near".into()), Val::Num(0.7)),
        McEdit::Set(Item::On(l3.clone()), Some("far".into()), Val::Bool(false)),
        McEdit::Set(Item::Air(l3.clone()), Some("near".into()), Val::Num(40.0)),
        McEdit::Clear(Item::On(l3.clone()), "no L3".into()),
        McEdit::Set(
            Item::Sys(SysQ::ObjDist),
            Some("near".into()),
            Val::Text("800".into()),
        ),
        McEdit::Set(
            Item::Place(l3.clone(), 0),
            Some("near".into()),
            Val::Num(0.2),
        ),
        McEdit::Clear(Item::Sys(SysQ::ObjDist), "far".into()),
        McEdit::AddState {
            name: "far 2".into(),
            from: Some("far".into()),
            after: Some("far".into()),
        },
        McEdit::MoveState("near".into(), 1),
        McEdit::RenameState("far".into(), "distant".into()),
        McEdit::RemoveState("no L3".into()),
    ];
    let n = edits.len();
    for e in edits {
        let before = h.state_mut().c.d.doc.project();
        // 操作にできる編集（ピックアップの無い表）
        let d = &mut h.state_mut().c.d.doc;
        let t = d.truth();
        let view = lensbench_gui_model::state_table::View::default();
        assert!(
            e.ops(&t, &*d.mc_doc(), d.gui_view(), &view, &|_| None)
                .is_some(),
            "{e:?}"
        );
        h.state_mut().c.d.p.states.pending.push(e.clone());
        h.state_mut().c.apply_mc_edits();
        settle(&mut h);
        assert_eq!(h.state().test_state()["status_error"], false, "{e:?}");
        let after = h.state_mut().c.d.doc.project();
        assert_ne!(before, after, "{e:?}");
    }
    let p = h.state_mut().c.d.doc.project();
    let names: Vec<&str> = p["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["distant", "far 2", "near"]);
    assert_eq!(p["states"][2]["set"]["L3_air"]["t"], json!(40.0), "{p}");
    assert_eq!(
        p["states"][2]["system"]["object_distance"],
        json!(800.0),
        "{p}"
    );
    assert!(p["states"][0].get("system").is_none(), "{p}");
    assert_eq!(
        p["states"][2]["set"]["L3"]["decenter"][0],
        json!(0.2),
        "{p}"
    );
    for _ in 0..n {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// マルチコンフィグの表のピックアップを置く・外す編集と、ピックアップのある表の状態の列の編集が文書の操作で当たり、元に戻せる
#[test]
fn table_picks_go_through_document_ops() {
    use lensbench_gui_model::state_table::{picks::Src, Item, McEdit, Val};
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P6_states_focus_group.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    let l3 = "L3".to_string();
    let air = Item::Air(l3.clone());
    let edits = [
        McEdit::Pick(
            air.clone(),
            "far".into(),
            Some((Src::conf("near"), 2.0, 1.0)),
        ),
        McEdit::Set(Item::On(l3.clone()), Some("near".into()), Val::Bool(false)),
        McEdit::Pick(air.clone(), "far".into(), None),
    ];
    let n = edits.len();
    let mut seen = Vec::new();
    for e in edits {
        let d = &mut h.state_mut().c.d.doc;
        let t = d.truth();
        let view = lensbench_gui_model::state_table::View::default();
        assert!(
            matches!(
                e.ops(&t, &*d.mc_doc(), d.gui_view(), &view, &|_| None),
                Some(Ok(_))
            ),
            "{e:?}"
        );
        h.state_mut().c.d.p.states.pending.push(e.clone());
        h.state_mut().c.apply_mc_edits();
        settle(&mut h);
        assert_eq!(h.state().test_state()["status_error"], false, "{e:?}");
        seen.push(h.state_mut().c.d.doc.project());
    }
    let far = |p: &Value| {
        p["states"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "far")
            .unwrap()
            .clone()
    };
    assert_eq!(
        far(&seen[0])["picks"],
        json!([{"to": {"block": "L3_air", "item": "t"}, "from": "near", "scale": 2.0, "offset": 1.0}]),
        "{}",
        seen[0]
    );
    // 文書の写しの値もピックアップを当てた値
    let p: lensbench_project::Project = serde_json::from_value(seen[0].clone()).unwrap();
    let near = p.with_state("near").unwrap();
    let farp = p.with_state("far").unwrap();
    let t = |q: &lensbench_project::Project| {
        let v = serde_json::to_value(&q.blocks).unwrap();
        fn find(v: &Value) -> Option<f64> {
            v.as_array()?.iter().find_map(|b| {
                if b["id"] == "L3_air" {
                    return b["t"].as_f64();
                }
                find(&b["blocks"])
            })
        }
        find(&v).unwrap()
    };
    assert_eq!(t(&farp), 2.0 * t(&near) + 1.0);
    assert!(far(&seen[2]).get("picks").is_none(), "{}", seen[2]);
    for _ in 0..n {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// マルチコンフィグの表の行を足す（面の行はどの状態も今の値を持つ）・消す（どの状態の値も基本に戻す）編集が文書の操作で
/// 当たり、元に戻せる
#[test]
fn table_rows_go_through_document_ops() {
    use lensbench_gui_model::state_table::{Face, Item, McEdit};
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P6_states_focus_group.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    let face = Item::Face(Face {
        id: "L3".into(),
        surf: 0,
        field: "r".into(),
        idx: None,
    });
    let edits = [
        McEdit::AddRow(face.clone()),
        McEdit::RemoveRows(vec![Item::On("L3".into()), face]),
    ];
    let n = edits.len();
    let mut seen = Vec::new();
    for e in edits {
        let d = &mut h.state_mut().c.d.doc;
        let t = d.truth();
        let view = lensbench_gui_model::state_table::View::default();
        let now = |_: &Face| Some(json!(25.0));
        assert!(
            matches!(
                e.ops(&t, &*d.mc_doc(), d.gui_view(), &view, &now),
                Some(Ok(_))
            ),
            "{e:?}"
        );
        h.state_mut().c.d.p.states.pending.push(e.clone());
        h.state_mut().c.apply_mc_edits();
        settle(&mut h);
        assert_eq!(h.state().test_state()["status_error"], false, "{e:?}");
        seen.push(h.state_mut().c.d.doc.project());
    }
    // 足すと、どの状態も L3 の面 0 の曲率半径を持つ
    for st in seen[0]["states"].as_array().unwrap() {
        let e = &st["set"]["L3"]["surface_edits"];
        assert!(
            e.as_array()
                .is_some_and(|a| a.iter().any(|x| x["surface"] == 0)),
            "{st}"
        );
    }
    // 消すと、どの状態も L3 の ON/OFF と面の値を持たない
    for st in seen[1]["states"].as_array().unwrap() {
        let l3 = &st["set"]["L3"];
        assert!(
            l3.get("on").is_none() && l3.get("surface_edits").is_none(),
            "{st}"
        );
    }
    for _ in 0..n {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// 系の設定の窓の下書き（基本の物体距離・状態の物体距離・ガラスカタログ・状態だけの値をやめる・この状態だけの値を
/// 使う）が文書の操作と見え方で当たり、元に戻せる
#[test]
fn system_settings_go_through_document_ops() {
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P6_states_focus_group.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    use lensbench_docedit::sys_doc::SysDoc;
    use lensbench_docedit::sys_parts::SysParts;
    type Edit = Box<dyn Fn(&mut SysDoc)>;
    let edits: Vec<Edit> = vec![
        Box::new(|c| {
            let mut s = c.snap();
            s.object_distance = Some(2000.0);
            c.set_base_snap(&s);
        }),
        Box::new(|c| {
            let mut s = c.state_snap("near").unwrap();
            s.object_distance = Some(700.0);
            c.set_state_snap("near", &s);
        }),
        Box::new(|c| c.sys_mut().glass_catalogs.push("OHARA".into())),
        Box::new(|c| c.set_state_has_sys("far", false)),
        Box::new(|c| {
            let mut own = c.sys_own().clone();
            own.insert("far".into());
            c.set_sys_own(own);
        }),
    ];
    let n = edits.len();
    for (k, e) in edits.into_iter().enumerate() {
        let before = h.state_mut().c.d.doc.project();
        let view0 = h.state().c.d.doc.gui_view().clone();
        let d = &mut h.state_mut().c.d.doc;
        let v = d.gui_view().clone();
        let mut sd = SysDoc::new(&d.truth(), v.state.as_deref(), &v.sys_own);
        e(&mut sd);
        h.state_mut().c.apply_sys_doc(&sd, Vec::new()).unwrap();
        settle(&mut h);
        assert_eq!(h.state().test_state()["status_error"], false, "{k}");
        let changed =
            before != h.state_mut().c.d.doc.project() || view0 != *h.state().c.d.doc.gui_view();
        assert!(changed, "{k}");
    }
    assert!(h.state().c.d.doc.gui_view().sys_own.contains("far"));
    let p = h.state_mut().c.d.doc.project();
    assert_eq!(p["object_distance"], json!(2000.0), "{p}");
    assert_eq!(
        p["states"][1]["system"]["object_distance"],
        json!(700.0),
        "{p}"
    );
    assert!(p["states"][0].get("system").is_none(), "{p}");
    assert!(p["glass_catalogs"]
        .as_array()
        .unwrap()
        .contains(&json!("OHARA")));
    for _ in 0..n {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// 要素の欄の下書き（偏心・後の空気・状態の ON/OFF・群の道・ロック）が文書の操作と見え方で当たり、元に戻せる
#[test]
fn element_drafts_go_through_document_ops() {
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P6_states_focus_group.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    fn draft(h: &Harness<'static, App>) -> lensbench_docedit::elem_doc::ElemDoc {
        let d = &h.state().c.d.doc;
        let k = d.view().ids().iter().position(|x| x == "L3").expect("L3");
        crate::combo::element::draft_of(d.truth_ref(), d.gui_view(), "L3", k, false)
            .expect("draft")
            .0
    }
    type Edit = fn(&mut lensbench_docedit::elem_doc::ElemDoc);
    let edits: [Edit; 5] = [
        |d| d.es.place.decenter[1] = 0.2,
        |d| d.air = 44.0,
        |d| d.group = vec!["back".into()],
        |d| d.locked = true,
        |d| d.es.on = !d.es.on,
    ];
    for (k, e) in edits.iter().enumerate() {
        let before = h.state_mut().c.d.doc.project();
        let d0 = draft(&h);
        let mut d = d0.clone();
        e(&mut d);
        h.state_mut().c.apply_elem((d0, d));
        settle(&mut h);
        assert_eq!(h.state().test_state()["status_error"], false, "{k}");
        if k == 3 {
            assert!(h.state().c.d.doc.gui_view().is_locked("L3"));
        } else {
            assert_ne!(before, h.state_mut().c.d.doc.project(), "{k}");
        }
    }
    let d = draft(&h);
    assert_eq!((d.es.place.decenter[1], d.air), (0.2, 44.0));
    assert_eq!(d.group, ["back"]);
    for _ in 0..edits.len() {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
    assert!(!h.state().c.d.doc.gui_view().is_locked("L3"));
}

/// 図のキーとドラッグの編集（寸法・動かす・偏心と傾き・反転・ロック）が文書の操作と見え方で当たり、元に戻せる
#[test]
fn figure_keys_go_through_document_ops() {
    use crate::combo::FigAct;
    use lensbench_docedit::fig_edit::FigEdit;
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P6_states_focus_group.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    let k = h
        .state()
        .c
        .d
        .doc
        .view()
        .ids()
        .iter()
        .position(|x| x == "L3")
        .expect("L3");
    let (from, dec) =
        lensbench_docedit::fig_edit::drag_from_doc(h.state().c.d.doc.truth_ref(), None, k, 1)
            .unwrap();
    let acts = [
        FigAct::Edit(FigEdit::Gap {
            k: Some(k),
            t: 30.0,
        }),
        FigAct::Edit(FigEdit::Shift { k, d: 0.5 }),
        FigAct::Edit(FigEdit::Nudge {
            k,
            vert: 1,
            xz: false,
            d: 0.1,
            a: 0.5,
        }),
        FigAct::Edit(FigEdit::Reverse { k, faces: None }),
        // 図のドラッグ（始めの値から置き直す）
        FigAct::Edit(FigEdit::Drag { k, from, d: 1.5 }),
        FigAct::Edit(FigEdit::Decenter {
            k,
            vert: 1,
            from: dec,
            d: 0.3,
        }),
        FigAct::Lock(k),
    ];
    for (i, a) in acts.iter().enumerate() {
        let before = h.state_mut().c.d.doc.project();
        // 前と同じく組合せの写しで当てる形ではない
        if let FigAct::Edit(e) = a {
            let t = h.state_mut().c.d.doc.truth();
            assert!(
                lensbench_docedit::fig_edit::fig_ops(&t, None, e).is_some(),
                "{i}"
            );
        }
        h.state_mut().c.apply_fig(a.clone());
        settle(&mut h);
        assert_eq!(h.state().test_state()["status_error"], false, "{i}");
        if matches!(a, FigAct::Lock(_)) {
            assert!(h.state().c.d.doc.gui_view().is_locked("L3"));
        } else {
            assert_ne!(before, h.state_mut().c.d.doc.project(), "{i}");
        }
    }
    for _ in 0..acts.len() {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
    assert!(!h.state().c.d.doc.gui_view().is_locked("L3"));
}

/// まとめた表の編集（貼り付けなど）の途中で断られたら、先に当てた操作も戻す: 組合せだけでなく正の文書も前のまま
#[test]
fn refused_batch_restores_the_document() {
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P5_triplet_blocks.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let truth = |h: &mut Harness<'static, App>| {
        serde_json::to_value(h.state_mut().c.d.doc.truth()).unwrap()
    };
    let (p0, t0) = (h.state_mut().c.d.doc.project(), truth(&mut h));
    let rows = h.state().c.d.sys.ld_rows.len();
    let edit = lens_data::Act::Edit {
        j: rows - 2,
        col: lens_data::Col::T,
        value: json!(7.77),
    };
    // 1 つ目だけなら当たる
    h.state_mut()
        .update(Msg::LensData(lens_data::Act::Batch(vec![edit.clone()])));
    settle(&mut h);
    assert_ne!(truth(&mut h), t0);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(truth(&mut h), t0);
    h.state_mut()
        .update(Msg::LensData(lens_data::Act::Batch(vec![
            edit,
            lens_data::Act::Refused("x".into()),
        ])));
    settle(&mut h);
    assert_eq!(h.state().test_state()["status_error"], true);
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
    assert_eq!(truth(&mut h), t0);
}

/// 組合せの窓の機構部品の欄は、写しに描いた並びを編集として返し、正の文書に当たる（組合せを直接書かない）。
/// 元に戻すと前の並びに戻る
#[test]
fn mechanics_field_edits_the_document() {
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P19_tube_cage.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let truth = |h: &mut Harness<'static, App>| {
        serde_json::to_value(h.state_mut().c.d.doc.truth()).unwrap()
    };
    let t0 = truth(&mut h);
    let n = t0["mechanics"].as_array().map_or(0, Vec::len);
    assert!(n >= 2, "{t0}");
    let mut ms = h.state().c.d.doc.truth_ref().mechanics.clone();
    ms.pop();
    h.state_mut().c.set_mechanics(ms).unwrap();
    settle(&mut h);
    let t1 = truth(&mut h);
    assert_eq!(
        t1["mechanics"].as_array().map_or(0, Vec::len),
        n - 1,
        "{t1}"
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(truth(&mut h), t0);
}

/// Web 版の別の窓は文書を自分では変えない: 窓が当てようとした操作は 1 つずつ元のタブへ送る形になり、元のタブで
/// 当たる
#[test]
fn a_follower_window_forwards_document_edits() {
    use super::super::copy_panel::Fwd;
    let _g = serial();
    let r = root();
    let args = || Args {
        open: Some(r.join("examples/projects/P19_tube_cage.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    };
    let mut h = harness(args());
    settle(&mut h);
    let c = &mut h.state_mut().c;
    c.d.popup_doc.copies.follower = true;
    c.msgs.clear();
    let t0 = c.d.doc.truth();
    let name = lensbench_project::doc_ops::DocOp::SetProject {
        fields: Map::from_iter([("name".to_string(), json!("forwarded"))]),
        rows: None,
    };
    c.apply_doc_ops(std::slice::from_ref(&name)).unwrap();
    // 2 つ目の操作: 機構部品を 1 つ外す
    let mut mech = serde_json::to_value(&t0.mechanics).unwrap();
    mech.as_array_mut().unwrap().pop();
    let fewer = lensbench_project::doc_ops::DocOp::SetProject {
        fields: Map::from_iter([("mechanics".to_string(), mech)]),
        rows: None,
    };
    c.apply_doc_ops(std::slice::from_ref(&fewer)).unwrap();
    assert_eq!(c.d.doc.truth(), t0, "the follower changed its own document");
    let fwd: Vec<Fwd> = c.msgs.iter().filter_map(Fwd::from_msg).collect();
    assert_eq!(fwd.len(), 2, "{:?}", c.msgs);
    // 元のタブが受けると当たる
    let mut m = harness(args());
    settle(&mut m);
    let n = m.state().c.d.doc.truth_ref().mechanics.len();
    for f in fwd {
        let f: Fwd = serde_json::from_value(serde_json::to_value(f).unwrap()).unwrap();
        m.state_mut().c.msgs.push(f.into_msg().expect("a message"));
    }
    settle(&mut m);
    let t = m.state_mut().c.d.doc.truth();
    assert_eq!((t.name.as_str(), t.mechanics.len()), ("forwarded", n - 1));
}

/// 要素を足す・落とす・入れ替える・消す・前の絞りを要素にする（図の下のボタンと＋足す）が文書の操作で当たり、
/// 足した・入れ替えた要素を選び、元に戻せる
#[test]
fn element_buttons_go_through_document_ops() {
    use crate::combo::FigAct;
    use lensbench_docedit::elem::{Block, ElemKind};
    use lensbench_docedit::fig_edit::FigEdit;
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P18_swap_two.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    let ids = |h: &Harness<'static, App>| h.state().c.d.doc.view().ids();
    let n = ids(&h).len();
    assert!(n >= 2, "{:?}", ids(&h));
    let acts = [
        FigEdit::Insert {
            at: 1,
            pick: Box::new(Block::new(ElemKind::Plate)),
            air: 4.0,
            split: true,
            lock: false,
        },
        FigEdit::Insert {
            at: 99,
            pick: Box::new(Block::new(ElemKind::Lens)),
            air: 5.0,
            split: false,
            lock: false,
        },
        FigEdit::Swap { k: 0, dir: 1 },
        FigEdit::Remove(1),
        FigEdit::MakeStop,
    ];
    for (i, e) in acts.iter().enumerate() {
        let before = h.state_mut().c.d.doc.project();
        let t = h.state_mut().c.d.doc.truth();
        // 前と同じく組合せの写しで当てる形ではない
        assert!(
            lensbench_docedit::fig_edit::fig_ops(&t, None, e).is_some(),
            "{i}"
        );
        let want = match e {
            FigEdit::Insert { pick, .. } => Some(lensbench_docedit::fig_edit::new_id(&t, pick)),
            FigEdit::Swap { k, .. } => ids(&h).get(*k).cloned(),
            _ => None,
        };
        h.state_mut().c.apply_fig(FigAct::Edit(e.clone()));
        settle(&mut h);
        assert_eq!(h.state().test_state()["status_error"], false, "{i}");
        assert_ne!(before, h.state_mut().c.d.doc.project(), "{i}");
        if let Some(id) = want {
            let k = h.state().c.d.p.combo_view.sel();
            assert_eq!(k.and_then(|k| ids(&h).get(k).cloned()), Some(id), "{i}");
        }
    }
    assert_eq!(ids(&h).len(), n + 2, "{:?}", ids(&h));
    for _ in 0..acts.len() {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// 寸法（前の絞りの後も）を選んだまま図・キーで寸法を変えると、実際の窓で当たる（下の寸法の欄が、同じフレームに
/// 積んだ編集を欄の前の値で打ち消さない）
#[test]
fn figure_gap_edits_survive_the_selected_dimension_field() {
    use crate::combo::{FigAct, STOP_GAP};
    use lensbench_docedit::fig_edit::FigEdit;
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P18_swap_two.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let gap = |h: &Harness<'static, App>, g: usize| {
        let v = h.state().c.d.doc.view();
        if g == STOP_GAP {
            v.stop_gap()
        } else {
            v.gap_after(g)
        }
    };
    assert!(h.state().c.d.doc.view().lead_stop);
    for g in [0, STOP_GAP] {
        let v = gap(&h, g).expect("gap");
        let view = &mut h.state_mut().c.d.p.combo_view;
        if g == STOP_GAP {
            view.select_lead();
        } else {
            view.dim = Some(g);
        }
        h.run_steps(2);
        let k = (g != STOP_GAP).then_some(g);
        h.state_mut()
            .c
            .d
            .p
            .combo_view
            .edits
            .push(FigAct::Edit(FigEdit::Gap { k, t: v + 1.0 }));
        h.run_steps(1);
        settle(&mut h);
        let w = gap(&h, g).expect("gap");
        assert!((w - (v + 1.0)).abs() < 1e-9, "{g}: {v} → {w}");
    }
}

/// 光束・仕上げの窓は文書の操作で当て（組合せの写しを通らない）、元に戻すで戻る
#[test]
fn beams_and_finishes_go_through_document_ops() {
    use crate::combo::FigAct;
    use lensbench_docedit::beam_doc::{beam_ops, finish_ops, finishes, lens_ids};
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P18_swap_two.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    let t = h.state_mut().c.d.doc.truth();
    let lens = lens_ids(&t)[0].clone();
    let face = lensbench_project::edit_ops::BlockFace {
        block: lens.clone(),
        surface: 1,
        coordbrk: false,
        back: false,
        pass: 0,
    };
    let turn = lensbench_project::TurnFace::lens(lens.clone(), 1);
    let mut beams = t.beams.clone();
    beams.push(lensbench_project::Beam {
        name: "ghost".into(),
        path: None,
        state: None,
        role: Some(lensbench_project::BeamRole::Stray),
        source: None,
        turn: vec![turn],
        analyze: true,
    });
    h.state_mut().c.apply_fig(FigAct::Doc(beam_ops(&t, &beams)));
    settle(&mut h);
    let t = h.state_mut().c.d.doc.truth();
    assert_eq!(t.beams, beams);
    let mut list = finishes(&t).unwrap();
    // 縁の仕上げは面 0 で指す
    list.push(lensbench_project::finish::FinishSpec {
        edge: Some(lensbench_project::edit_ops::BlockFace { surface: 0, ..face }),
        reflect: Some(0.04),
        ..Default::default()
    });
    let (ops, back) = finish_ops(&t, &list).unwrap();
    assert_eq!(back, list);
    h.state_mut().c.apply_fig(FigAct::Doc(Ok(ops)));
    settle(&mut h);
    assert_eq!(h.state().test_state()["status_error"], false);
    let t = h.state_mut().c.d.doc.truth();
    assert_eq!(finishes(&t).unwrap(), list);
    for _ in 0..2 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// BS の中身・大域の置き方と合流の先の欄は要素の下書きに描き、文書の操作で当てて元に戻せる（組合せの写しを通らない）
#[test]
fn bs_and_join_drafts_go_through_document_ops() {
    use lensbench_docedit::elem::join::{at_values, clear_at};
    let _g = serial();
    let r = root();
    // P20 は平行光で MTF が誤りになる。解析の誤りが、見たい文書の操作の結果に混ざらないように閉じる
    let mut h = harness_quiet(Args {
        open: Some(r.join("examples/projects/P20_mach_zehnder.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    let join = lensbench_docedit::beam_doc::elem_types(h.state().c.d.doc.truth_ref())
        .into_iter()
        .find(|(_, ty)| ty == "join")
        .expect("join")
        .0;
    fn draft(h: &Harness<'static, App>, id: &str) -> lensbench_docedit::elem_doc::ElemDoc {
        let d = &h.state().c.d.doc;
        let k = d.view().ids().iter().position(|x| x == id).unwrap_or(0);
        crate::combo::element::draft_of(d.truth_ref(), d.gui_view(), id, k, false)
            .expect("draft")
            .0
    }
    type Edit = fn(&mut lensbench_docedit::elem_doc::ElemDoc);
    let edits: [(&str, Edit); 2] = [
        ("BS2", |d| {
            let mut b = d.pick.bs();
            b.ratio = 0.3;
            b.ar = "AR1".into();
            d.pick.set_bs(&b);
        }),
        ("BS2", |d| clear_at(&mut d.pick)),
    ];
    for (k, (id, e)) in edits.iter().enumerate() {
        let before = h.state_mut().c.d.doc.project();
        let d0 = draft(&h, id);
        let mut d = d0.clone();
        e(&mut d);
        assert_ne!(d, d0, "{k}");
        h.state_mut().c.apply_elem((d0, d));
        settle(&mut h);
        assert_eq!(
            h.state().test_state()["status_error"],
            false,
            "{k} {}",
            h.state().test_state()["status"]
        );
        assert_ne!(before, h.state_mut().c.d.doc.project(), "{k}");
    }
    let d = draft(&h, "BS2");
    assert_eq!((d.pick.bs().ratio, at_values(&d.pick)), (0.3, None));
    // 合流の先を変える: 文書の操作（合流のブロックの set_block）で当てる。光が向かわない口でも文書には書き、
    // 系を作るときに誤りになる（前の当て方と同じ）
    let d0 = draft(&h, &join);
    assert_eq!(d0.pick.join_target(), Some(("BS2".into(), "d".into())));
    let mut d = d0.clone();
    d.pick.set_join("BS2", "a");
    let t = h.state_mut().c.d.doc.truth();
    let ops = d.ops(&d0, &t, None).unwrap();
    assert!(
        matches!(&ops[..], [lensbench_project::doc_ops::DocOp::SetBlock { block, .. }] if *block == join),
        "{ops:?}"
    );
    h.state_mut().c.apply_elem((d0, d));
    settle(&mut h);
    assert_eq!(
        draft(&h, &join).pick.join_target(),
        Some(("BS2".into(), "a".into()))
    );
    for _ in 0..edits.len() + 1 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// BS の分岐の欄（口の先の空気・足す・消す・分岐をやめる）は文書の操作で当て、元に戻せる（組合せの写しを通らない）
#[test]
fn bs_port_edits_go_through_document_ops() {
    use crate::combo::FigAct;
    use lensbench_docedit::elem::{Block, ElemKind};
    use lensbench_docedit::port_edit::{port_ops, PortEdit};

    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P16_twyman_green.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    let bs = "BS".to_string();
    let ports = |h: &mut Harness<'static, App>| {
        let t = h.state_mut().c.d.doc.truth();
        match lensbench_docedit::doc_edit::find_block(&t.blocks, "BS") {
            Some(Block::Splitter { spec, .. }) => spec.ports.clone(),
            _ => panic!("BS"),
        }
    };
    let edits = [
        PortEdit::Air {
            bs: bs.clone(),
            port: 2,
            t: 12.5,
        },
        PortEdit::Add {
            bs: bs.clone(),
            port: 2,
            pick: Box::new(Block::new(ElemKind::Lens)),
            air: ElemKind::Lens.new_air(),
        },
        PortEdit::Remove {
            bs: bs.clone(),
            port: 0,
            id: "TEST".into(),
        },
        PortEdit::Branch {
            bs: bs.clone(),
            on: false,
        },
    ];
    for (k, e) in edits.iter().enumerate() {
        // どれも操作にできる形
        let t = h.state_mut().c.d.doc.truth();
        assert!(matches!(port_ops(&t, e), Some(Ok(_))), "{k}");
        h.state_mut().c.apply_fig(FigAct::Port(e.clone()));
        settle(&mut h);
        assert_eq!(
            h.state().test_state()["status_error"],
            false,
            "{k} {}",
            h.state().test_state()["status"]
        );
        let p = ports(&mut h);
        match k {
            0 => assert!(matches!(p.d.first(), Some(Block::Air { t, .. }) if *t == 12.5)),
            1 => assert!(matches!(p.d.get(1), Some(Block::Lens { .. }))),
            2 => assert!(p.b.iter().all(|b| b.id() != "TEST")),
            _ => assert!(p.is_empty()),
        }
    }
    // 分岐をやめると、口 B の先が BS の後の並びになる
    assert!(h.state().c.d.doc.view().ids().iter().any(|x| x == "M_TEST"));
    for _ in 0..edits.len() {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// 上の並び（状態を選ぶ・足す・消す、群の役割・移動、BS の経路）は文書の操作と見え方で当て、元に戻せる（組合せの
/// 写しを通らない）
#[test]
fn state_group_and_path_bar_goes_through_document_ops() {
    use crate::combo::FigAct;
    use lensbench_docedit::bar_edit::BarEdit;
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P6_states_focus_group.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    let shift = |h: &mut Harness<'static, App>, st: Option<&str>| -> serde_json::Value {
        let v = serde_json::to_value(h.state_mut().c.d.doc.truth()).unwrap();
        match st {
            None => v["blocks"][0]["shift"].clone(),
            Some(n) => v["states"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["name"] == n)
                .map(|s| s["set"]["front"]["shift"].clone())
                .unwrap_or_default(),
        }
    };
    let acts = [
        FigAct::Bar(BarEdit::GroupRole {
            group: "front".into(),
            role: "zoom".into(),
        }),
        FigAct::Bar(BarEdit::GroupShift {
            group: "front".into(),
            state: None,
            x: 0.25,
        }),
        FigAct::State(Some("near".into())),
        FigAct::Bar(BarEdit::GroupShift {
            group: "front".into(),
            state: Some("near".into()),
            x: -0.75,
        }),
        FigAct::Doc(Ok(vec![lensbench_project::doc_ops::DocOp::AddState {
            state: "extra".into(),
            from: None,
            after: None,
        }])),
        FigAct::State(Some("extra".into())),
        FigAct::Doc(Ok(vec![lensbench_project::doc_ops::DocOp::RemoveState {
            state: "no L3".into(),
        }])),
        FigAct::State(None),
    ];
    for (k, a) in acts.into_iter().enumerate() {
        h.state_mut().c.apply_fig(a);
        settle(&mut h);
        assert_eq!(
            h.state().test_state()["status_error"],
            false,
            "{k} {}",
            h.state().test_state()["status"]
        );
    }
    let t = h.state_mut().c.d.doc.truth();
    let v = serde_json::to_value(&t).unwrap();
    assert_eq!(v["blocks"][0]["role"], "zoom");
    assert_eq!(shift(&mut h, None), 0.25);
    assert_eq!(shift(&mut h, Some("near")), -0.75);
    assert_eq!(shift(&mut h, Some("far")), 0.3);
    assert_eq!(
        lensbench_docedit::bar_edit::state_names(&t),
        ["far", "near", "extra"]
    );
    // 選んだ状態は見え方で、組合せも従う
    assert_eq!(h.state().c.d.doc.gui_view().state, None);
    h.state_mut()
        .c
        .apply_fig(FigAct::State(Some("near".into())));
    settle(&mut h);
    assert_eq!(h.state().c.d.doc.gui_view().state.as_deref(), Some("near"));
    // 元に戻すの段は文書の操作と、状態を選ぶ見え方の変更
    for _ in 0..9 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// BS の経路は基本・状態の経路を文書の操作で変え、選んでいた要素を新しい経路の中で選び直す
#[test]
fn path_bar_goes_through_document_ops() {
    use crate::combo::FigAct;
    use lensbench_docedit::bar_edit::BarEdit;
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P16_twyman_green.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    // 試しの腕の要素を選んで、経路を参照の腕に変えると選びが外れる
    let k = h
        .state()
        .c
        .d
        .doc
        .view()
        .ids()
        .iter()
        .position(|x| x == "TEST");
    h.state_mut().c.select_elem(k.expect("TEST"));
    h.state_mut().c.apply_fig(FigAct::Bar(BarEdit::Path {
        state: None,
        path: Some("RT".into()),
    }));
    settle(&mut h);
    let t = h.state_mut().c.d.doc.truth();
    assert_eq!(t.path.as_deref(), Some("RT"));
    assert!(h.state().c.d.doc.view().ids().iter().all(|x| x != "TEST"));
    assert_eq!(h.state().c.d.p.combo_view.sel(), None);
    h.state_mut().c.apply_fig(FigAct::Bar(BarEdit::Path {
        state: Some("reference arm".into()),
        path: None,
    }));
    settle(&mut h);
    let v = serde_json::to_value(h.state_mut().c.d.doc.truth()).unwrap();
    assert_eq!(v["states"][1]["system"]["path"], serde_json::Value::Null);
    for _ in 0..2 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}
