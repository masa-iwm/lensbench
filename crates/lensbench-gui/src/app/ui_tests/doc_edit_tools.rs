//! 道具（焦点合わせ・最適化の玉と群の動き）の編集が文書の操作で当たり、前の当て方（組合せに当てて文書にする）と
//! 同じ文書になる

use super::*;

/// 像面を近軸の焦点に合わせる（像面までの空気）は文書の操作で当たり、前の当て方（組合せの像面までの空気）と同じ
/// 文書になる
#[test]
fn image_gap_goes_through_document_ops() {
    let _g = serial();
    let r = root();
    let mut n = 0;
    // 群の最後の往路を戻る鏡（像面までの空気は群の後ろ）
    let dir = std::env::temp_dir().join(format!("lb-image-gap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(r.join("examples/projects/P4_double_pass.json")).unwrap(),
    )
    .unwrap();
    let b = v["blocks"].as_array().unwrap().clone();
    v["blocks"] =
        serde_json::json!([b[0], b[1], {"type": "group", "id": "G", "blocks": [b[2], b[3], b[4]]}]);
    let grouped = dir.join("mirror_in_group.json");
    std::fs::write(&grouped, v.to_string()).unwrap();
    let file = |f: &str| match f {
        "mirror_in_group" => grouped.clone(),
        _ => r.join(format!("examples/projects/{f}.json")),
    };
    for (f, state) in [
        ("mirror_in_group", None),
        ("P3_fold", None),
        ("P5_triplet_blocks", None),
        ("P6_states_focus_group", None),
        ("P6_states_focus_group", Some("near")),
        ("P7_zmx_groups", None),
        ("P8_catalog_two", None),
        ("P11_flat_double_pass", None),
        ("P12_tilted_flat_double_pass", None),
        ("P14_tilted_spherical_double_pass", None),
        ("P17_zoom_three_groups", None),
        ("P20_mach_zehnder", None),
    ] {
        let mut h = harness(Args {
            open: Some(file(f)),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        if let Some(s) = state {
            h.state_mut().c.d.doc.combo_mut().state = Some(s.into());
            h.run_steps(1);
            settle(&mut h);
        }
        let core = &mut h.state_mut().c;
        let t = core.d.doc.truth().expect("truth");
        let mut c = core.d.doc.combo().clone();
        {
            let Some(mut g) = c.image_gap() else {
                continue;
            };
            *g = 123.25;
        }
        c.freeze_ids();
        c.follow_base_edits(&t);
        let mut old = serde_json::to_value(crate::app::doc_file::doc_of(&c).unwrap()).unwrap();
        core.set_image_gap(123.25).expect(f);
        let mut new = serde_json::to_value(core.d.doc.truth().expect("truth")).unwrap();
        for v in [&mut old, &mut new] {
            v.as_object_mut().unwrap().remove("gui");
        }
        assert_eq!(old, new, "{f} {state:?}");
        n += 1;
    }
    assert!(n > 6, "{n}");
}

/// 最適化の玉・群の動きは文書の操作で当たり、組合せの要素・群の置き方に足したときと同じ文書になる。元に戻すと前の
/// 文書に戻る
#[test]
fn motions_go_through_document_ops() {
    let _g = serial();
    let r = root();
    let mut n = 0;
    for f in [
        "P5_triplet_blocks",
        "P6_states_focus_group",
        "P17_zoom_three_groups",
    ] {
        let mut h = harness(Args {
            open: Some(r.join(format!("examples/projects/{f}.json"))),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        let core = &mut h.state_mut().c;
        let t0 = core.d.doc.truth().expect("truth");
        let c0 = core.d.doc.combo().clone();
        let mut names: Vec<String> = c0.ids_all().into_iter().map(|(_, id)| id).collect();
        names.extend(c0.groups().iter().map(|g| g.name.clone()));
        for id in names {
            let d = [0.1, -0.2, 0.5, 0.0, 1.0];
            // 前の当て方: 組合せの要素・群の置き方に足す
            let mut c = c0.clone();
            let old = match c.ids_all().into_iter().find(|(_, x)| *x == id) {
                Some((l, _)) => {
                    let p = c.get(&l).unwrap();
                    let ok = p.has_state_place()
                        && p.kind() != combo::ElemKind::Mirror
                        && !c.has_state_place_values(&l);
                    let o = p.base_place();
                    let base = lensbench_project::Place {
                        decenter: o.decenter,
                        tilt: o.tilt,
                        ..Default::default()
                    };
                    let new = base.moved_by(d).filter(|_| ok);
                    new.map(|new| {
                        c.get_mut(&l).unwrap().set_base_place(combo::StatePlace {
                            decenter: new.decenter,
                            tilt: new.tilt,
                        })
                    })
                }
                None => {
                    let g = c.groups().iter().position(|g| g.name == id).unwrap();
                    let ok =
                        c.state_item_count(&id, "decenter") + c.state_item_count(&id, "tilt") == 0;
                    let new = c.groups()[g].place.moved_by(d).filter(|_| ok);
                    new.map(|new| c.group_at_mut(g).unwrap().place = new)
                }
            };
            let vals: Vec<(String, f64)> =
                ["decenter/0", "decenter/1", "tilt/0", "tilt/1", "tilt/2"]
                    .iter()
                    .zip(d)
                    .map(|(k, x)| (format!("{id}.{k}"), x))
                    .collect();
            let got = core.apply_motions(&vals);
            match (old, got) {
                (Some(()), Ok((_, undo))) => {
                    c.freeze_ids();
                    c.follow_base_edits(&t0);
                    let mut a =
                        serde_json::to_value(crate::app::doc_file::doc_of(&c).unwrap()).unwrap();
                    let mut b = serde_json::to_value(core.d.doc.truth().unwrap()).unwrap();
                    for v in [&mut a, &mut b] {
                        v.as_object_mut().unwrap().remove("gui");
                    }
                    assert_eq!(a, b, "{f} {id}");
                    core.undo_motions(&undo);
                    assert_eq!(core.d.doc.truth().unwrap(), t0, "{f} {id} undo");
                    n += 1;
                }
                (None, Err(_)) => {}
                (a, b) => panic!("{f} {id}: {a:?} / {b:?}"),
            }
        }
    }
    assert!(n > 5, "{n}");
}

/// 多重構成の表の見え方の編集（今の状態・コメント行・行の並び）とピックアップつきの構成を足す編集は、文書の操作と
/// 見え方で当たり、前の当て方（組合せに当てる）と同じ文書と見え方になる。元に戻すと前の文書に戻る
#[test]
fn table_view_edits_match_the_combo_path() {
    use crate::state_table::{Item, McEdit, Val};
    let _g = serial();
    let r = root();
    let l3 = || "L3".to_string();
    let rows = vec![Item::On(l3()), Item::Air(l3()), Item::Shift(0)];
    let cases: [(&str, Vec<McEdit>); 2] = [
        (
            "P6_states_focus_group",
            vec![
                McEdit::AddComment,
                McEdit::Set(Item::Comment(0), None, Val::Text("base".into())),
                McEdit::Set(Item::Comment(0), Some("near".into()), Val::Text("n".into())),
                McEdit::Set(
                    Item::Comment(0),
                    Some("far".into()),
                    Val::Text("base".into()),
                ),
                McEdit::AddComment,
                McEdit::Set(Item::Comment(1), Some("far".into()), Val::Text("f".into())),
                McEdit::Clear(Item::Comment(0), "near".into()),
                McEdit::Order(vec![
                    Item::Comment(1),
                    Item::Shift(0),
                    Item::Comment(0),
                    Item::On(l3()),
                ]),
                McEdit::RemoveComments(vec![0]),
                McEdit::Current(Some("near".into())),
                McEdit::Current(None),
                McEdit::WithPicks("far".into(), rows.clone()),
                McEdit::Current(Some("far".into())),
                McEdit::WithPicks("near".into(), rows),
                // 状態の列の編集はコメント行の値と今の状態も
                McEdit::AddState {
                    name: "far 3".into(),
                    from: Some("far".into()),
                    after: Some("far".into()),
                },
                McEdit::AddState {
                    name: "plain".into(),
                    from: None,
                    after: None,
                },
                McEdit::RenameState("far".into(), "distant".into()),
                McEdit::Current(Some("far 2".into())),
                McEdit::RemoveState("far 2".into()),
                McEdit::MoveState("near".into(), 1),
            ],
        ),
        // 状態の無い系にコメント行を足すと構成を 2 つ足す
        (
            "P5_triplet_blocks",
            vec![
                McEdit::AddComment,
                McEdit::Set(
                    Item::Comment(0),
                    Some("Config 2".into()),
                    Val::Text("x".into()),
                ),
            ],
        ),
    ];
    let strip = |mut v: Value| {
        v.as_object_mut().unwrap().remove("gui");
        v
    };
    for (f, edits) in cases {
        let mut h = harness(Args {
            open: Some(r.join(format!("examples/projects/{f}.json"))),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        let p0 = h.state_mut().c.d.doc.project();
        let n = edits.len();
        for e in edits {
            let core = &mut h.state_mut().c;
            assert!(core.d.doc.truth().is_some(), "{f}");
            // 前の当て方: 組合せの写しに当てる
            let mut c = core.d.doc.combo().clone();
            e.apply_combo(&mut c, &core.d.p.states, &|_| None);
            c.freeze_ids();
            let old =
                strip(serde_json::to_value(crate::app::doc_file::doc_of(&c).unwrap()).unwrap());
            let old_view = crate::gui_view::GuiView::of(&c);
            core.d.p.states.pending.push(e.clone());
            core.apply_mc_edits();
            settle(&mut h);
            let st = h.state().test_state();
            assert_eq!(st["status_error"], false, "{f} {e:?} {}", st["status"]);
            let core = &mut h.state_mut().c;
            let new = strip(serde_json::to_value(core.d.doc.truth().unwrap()).unwrap());
            assert_eq!(old, new, "{f} {e:?}");
            assert_eq!(&old_view, core.d.doc.gui_view(), "{f} {e:?}");
        }
        for _ in 0..n {
            h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
            settle(&mut h);
        }
        assert_eq!(h.state_mut().c.d.doc.project(), p0, "{f}");
    }
}

/// レンズデータの表の「多重構成の行にする」は表の「+ 行」と同じ編集（文書の操作）で、どの状態も今の値を持つ面の行を
/// 足し、元に戻せる。表の行の並びは見え方（`gui.view.mc_order`）から読む
#[test]
fn config_row_goes_through_the_table_edit() {
    use crate::state_table::{Item, McEdit};
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P6_states_focus_group.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let p0 = h.state_mut().c.d.doc.project();
    let core = &h.state().c;
    let view = core.d.doc.view();
    let spans = lens_data::elem_spans(
        &view.span_ids(),
        &core.d.sys.elem_blocks,
        view.lead_stop,
        &core.d.sys.ld_rows,
    );
    let rows = core.d.sys.ld_rows.clone();
    let j = spans
        .iter()
        .flatten()
        .find(|s| rows[s[0]].r.is_finite() && rows[s[0]].r != 0.0)
        .map(|s| s[0])
        .expect("a curved surface");
    // 前の当て方: 組合せの写しに行を足す
    let core = &mut h.state_mut().c;
    let faces = core.face_index();
    let ld = core.d.sys.ld_rows.clone();
    let now = |f: &crate::state_table::Face| -> Option<Value> {
        let j = *faces.get(&(f.id.clone(), f.surf))?;
        crate::app::ld_combo::face_value(ld.get(j)?, &f.field)
    };
    let mut c = core.d.doc.combo().clone();
    let mut v = core.d.p.states.clone();
    h.state_mut()
        .update(Msg::LensData(lens_data::Act::ConfigRow {
            j,
            col: lens_data::Col::R,
        }));
    settle(&mut h);
    let st = h.state().test_state();
    assert_eq!(st["status_error"], false, "{}", st["status"]);
    let core = &mut h.state_mut().c;
    let it = core
        .d
        .p
        .states
        .pinned
        .last()
        .cloned()
        .expect("a pinned row");
    assert!(matches!(it, Item::Face(_)), "{it:?}");
    crate::state_table::add_row(&mut c, &mut v, it.clone(), &now);
    c.freeze_ids();
    let strip = |mut v: Value| {
        v.as_object_mut().unwrap().remove("gui");
        v
    };
    let old = strip(serde_json::to_value(crate::app::doc_file::doc_of(&c).unwrap()).unwrap());
    let p1 = core.d.doc.project();
    assert_ne!(p0, p1);
    assert_eq!(old, strip(p1));
    // 並びを変えると、表は文書の見え方の順に行を並べる
    let order = vec![it.clone(), Item::On("L3".into())];
    core.d.p.states.pending.push(McEdit::Order(order.clone()));
    core.apply_mc_edits();
    settle(&mut h);
    let core = &h.state().c;
    let read = core.d.doc.mc_doc().expect("the document");
    let mut got = vec![Item::On("L3".into()), it.clone()];
    crate::state_table::picks::sort_rows(&crate::state_table::McRead::order(&*read), &mut got);
    assert_eq!(got, order);
    for _ in 0..2 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// 面の行のピックアップの先は、元の基本の値を変えると、表も系も新しい元の値から求めた値になる（組合せに当て直さない。
/// 文書は状態を当てるときにピックアップを当てる）。その後の構成の列の編集も文書の操作で当たる
#[test]
fn face_picks_follow_the_base_value() {
    use crate::state_table::{picks::Src, Face, Item, McEdit, Val};
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P6_states_focus_group.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let core = &h.state().c;
    let view = core.d.doc.view();
    let spans = lens_data::elem_spans(
        &view.span_ids(),
        &core.d.sys.elem_blocks,
        view.lead_stop,
        &core.d.sys.ld_rows,
    );
    let rows = core.d.sys.ld_rows.clone();
    let (k, s) = spans
        .iter()
        .enumerate()
        .find_map(|(k, s)| {
            s.as_ref()
                .filter(|s| rows[s[0]].r.is_finite() && rows[s[0]].r != 0.0)
                .map(|s| (k, *s))
        })
        .expect("a curved surface");
    let j = s[0];
    let id = view.span_ids()[k].clone();
    let face = Item::Face(Face {
        id,
        surf: 0,
        field: "r".into(),
        idx: None,
    });
    let r0 = rows[j].r;
    let edit = |h: &mut Harness<'static, App>, e: McEdit| {
        h.state_mut().c.d.p.states.pending.push(e);
        h.state_mut().c.apply_mc_edits();
        settle(h);
        let st = h.state().test_state();
        assert_eq!(st["status_error"], false, "{}", st["status"]);
    };
    edit(
        &mut h,
        McEdit::Pick(face.clone(), "far".into(), Some((Src::conf(""), 2.0, 1.0))),
    );
    // 基本の半径をレンズデータの表で変える
    h.state_mut().update(Msg::LensData(lens_data::Act::Edit {
        j,
        col: lens_data::Col::R,
        value: json!(r0 * 1.5),
    }));
    settle(&mut h);
    let want = r0 * 1.5 * 2.0 + 1.0;
    let core = &mut h.state_mut().c;
    let read = core.d.doc.mc_doc().expect("the document");
    let (faces, ld) = (core.face_index(), core.d.sys.ld_rows.clone());
    let now = |f: &Face| -> Option<Value> {
        let j = *faces.get(&(f.id.clone(), f.surf))?;
        crate::app::ld_combo::face_value(ld.get(j)?, &f.field)
    };
    let shown = crate::state_table::shown_value(&*read, &face, Some("far"), &core.d.p.states, &now);
    match shown {
        Some(Val::Num(x)) => assert!((x - want).abs() < 1e-9, "{x} {want}"),
        v => panic!("{v:?}"),
    }
    // 構成の列の編集は文書の操作で当たる
    let e = McEdit::Set(Item::On("L3".into()), Some("near".into()), Val::Bool(false));
    let t = core.d.doc.truth().unwrap();
    assert!(
        matches!(
            e.ops(
                &t,
                core.d.doc.combo(),
                core.d.doc.gui_view(),
                &core.d.p.states,
                &now
            ),
            Some(Ok(_))
        ),
        "{e:?}"
    );
    // 系（far を今の構成にした面の表）も新しい元の値から
    edit(&mut h, McEdit::Current(Some("far".into())));
    let r1 = h.state().c.d.sys.ld_rows[j].r;
    assert!((r1 - want).abs() < 1e-9, "{r1} {want}");
}

/// ガラスの置き換えの状態の材料の上書きは文書の操作で当たり、前の当て方（組合せの状態の面の上書き）と同じ文書に
/// なる。前の値に戻すと前の文書に戻る
#[test]
fn glass_state_writes_go_through_document_ops() {
    let _g = serial();
    let r = root();
    let mut n = 0;
    for f in [
        "P6_states_focus_group",
        "P7_zmx_groups",
        "P16_twyman_green",
        "P17_zoom_three_groups",
        "P23_stage_ranges",
        "P25_delay_line",
        "P26_arm_stops",
    ] {
        let mut h = harness(Args {
            open: Some(r.join(format!("examples/projects/{f}.json"))),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        let core = &mut h.state_mut().c;
        let ids = core.d.doc.view().span_ids();
        let chain = core.d.doc.combo().chain();
        let states: Vec<String> = core.d.doc.combo().state_names().map(String::from).collect();
        for (k, s) in chain.iter().enumerate() {
            let Some(id) = ids.get(k).filter(|x| !x.is_empty()) else {
                continue;
            };
            for st in &states {
                let t0 = core.d.doc.truth().expect("truth");
                let before = core.d.doc.combo().state_edit(&s.loc, st, 0, "material");
                let mut c = core.d.doc.combo().clone();
                c.set_state_edit(&s.loc, st, 0, "material", json!("N-SF5"));
                // 面の無い要素（絞り・BS など）は前の当て方でも書かない
                if c == *core.d.doc.combo() {
                    continue;
                }
                c.freeze_ids();
                c.follow_base_edits(&t0);
                let mut old =
                    serde_json::to_value(crate::app::doc_file::doc_of(&c).unwrap()).unwrap();
                let w = [(st.clone(), Some(json!("N-SF5")))];
                let got = core.state_materials(id, 0, &w).expect(f);
                assert_eq!(got, *id, "{f}");
                let mut new = serde_json::to_value(core.d.doc.truth().expect("truth")).unwrap();
                for v in [&mut old, &mut new] {
                    v.as_object_mut().unwrap().remove("gui");
                }
                assert_eq!(old, new, "{f} {id} {st}");
                // ガラスの置き換えの元に戻すの道で戻す
                core.undo_glass(&[crate::optim_panel::GlassUndo::State {
                    id: got,
                    face: 0,
                    state: st.clone(),
                    old: before,
                }]);
                let back = core.d.doc.truth().expect("truth");
                assert_eq!(
                    serde_json::to_value(&back).unwrap(),
                    serde_json::to_value(&t0).unwrap(),
                    "{f} {id} {st} undo"
                );
                n += 1;
            }
        }
    }
    assert!(n > 10, "{n}");
}

/// カタログのパネルの編集（選んだ要素の後・最後に玉を足す、玉を差し替える、機構部品を足す）は文書の操作で当たり、
/// 前の当て方（組合せに直接）と同じ文書になる
#[test]
fn catalog_edits_go_through_document_ops() {
    use crate::catalog::{LensRow, RowKind};
    use crate::combo_doc::CatEdit;
    let _g = serial();
    let r = root();
    let lens = LensRow {
        vendor: "V".into(),
        part: "X-50".into(),
        efl: 50.0,
        diameter: 25.4,
        thickness: 3.0,
        pieces: 1,
        kind: RowKind::Lens,
        ..Default::default()
    };
    let mech = LensRow {
        vendor: "V".into(),
        part: "TUBE".into(),
        diameter: 30.0,
        thickness: 20.0,
        kind: RowKind::Mech,
        ..Default::default()
    };
    let (mut n, mut replaced) = (0, 0);
    for f in [
        "P3_fold",
        "P5_triplet_blocks",
        "P6_states_focus_group",
        "P7_zmx_groups",
        "P8_catalog_two",
        "P11_flat_double_pass",
        "P17_zoom_three_groups",
        "P20_mach_zehnder",
    ] {
        let mut h = harness(Args {
            open: Some(r.join(format!("examples/projects/{f}.json"))),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        let core = &mut h.state_mut().c;
        let len = core.d.doc.combo().len();
        let mut cases: Vec<(Option<usize>, bool)> = vec![(None, false), (None, true)];
        cases.extend((0..len).flat_map(|k| [(Some(k), false), (Some(k), true)]));
        for (at, repl) in cases {
            let mark = core.d.doc.mark();
            core.d.doc.insert_after = at;
            let e = match (repl, at) {
                (true, Some(k)) => match core.d.doc.replace_row(k, &lens) {
                    Ok((_, e)) => e,
                    Err(_) => continue,
                },
                (true, None) => core.d.doc.add_row(&mech, &[]),
                (false, _) => core.d.doc.add_row(&lens, &[]),
            };
            let t0 = core.d.doc.truth().expect("truth");
            let mut c = core.d.doc.combo().clone();
            match &e {
                CatEdit::Fig { edits, .. } => {
                    for x in edits {
                        lensbench_combo::fig_edit::fig_on_combo(&mut c, x);
                    }
                }
                CatEdit::Mechanics(ms) => c.sys.mechanics = ms.clone(),
                CatEdit::Replace(k, p) => {
                    *c.el_mut(*k).unwrap() = (**p).clone();
                    replaced += 1;
                }
            }
            c.freeze_ids();
            c.follow_base_edits(&t0);
            let Ok(old) = crate::app::doc_file::doc_of(&c) else {
                continue;
            };
            let fails = core.fails;
            core.apply_cat(e);
            assert_eq!(core.fails, fails, "{f} {at:?} {repl}");
            let mut old = serde_json::to_value(old).unwrap();
            let mut new = serde_json::to_value(core.d.doc.truth().expect("truth")).unwrap();
            for v in [&mut old, &mut new] {
                v.as_object_mut().unwrap().remove("gui");
            }
            assert_eq!(old, new, "{f} {at:?} {repl}");
            core.back_to_doc(mark).expect(f);
            let back = serde_json::to_value(core.d.doc.truth().expect("truth")).unwrap();
            assert_eq!(back, serde_json::to_value(&t0).unwrap(), "{f} {at:?} back");
            n += 1;
        }
    }
    assert!(n > 40 && replaced > 5, "{n} {replaced}");
}

/// 像面の行に面を足す（経路の最後の要素の後の平面）と、群の端の要素を外す・入れ替える組合せの欄の編集は文書の操作で
/// 当たり、前の当て方（組合せの insert_plane・remove_chain・swap_chain）と同じ文書になる。元に戻すと前の文書
#[test]
fn image_plane_and_group_edges_go_through_document_ops() {
    use crate::catalog::ComboEdit as E;
    let _g = serial();
    let r = root();
    let mut n = 0;
    for f in [
        "P17_zoom_three_groups",
        "P6_states_focus_group",
        "P5_triplet_blocks",
    ] {
        let mut h = harness(Args {
            open: Some(r.join(format!("examples/projects/{f}.json"))),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        let p0 = h.state_mut().c.d.doc.project();
        let doc = |c: &crate::combo::Combo| {
            let mut v = serde_json::to_value(crate::app::doc_file::doc_of(c).unwrap()).unwrap();
            v.as_object_mut().unwrap().remove("gui");
            v
        };
        let now = |h: &mut Harness<'static, App>| {
            let mut v =
                serde_json::to_value(h.state_mut().c.d.doc.truth().expect("truth")).unwrap();
            v.as_object_mut().unwrap().remove("gui");
            v
        };
        // 像面の行の前に足す
        let mut old = h.state().c.d.doc.combo().clone();
        old.insert_plane(old.chain().len());
        old.freeze_ids();
        let last = h.state().c.d.sys.ld_rows.len() - 1;
        h.state_mut().update(Msg::LensData(lens_data::Act::Ops(vec![
            json!({"op": "insert_surface", "at": last}),
        ])));
        settle(&mut h);
        assert_eq!(h.state().test_state()["status_error"], false, "{f}");
        assert_eq!(now(&mut h), doc(&old), "{f} image plane");
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
        assert_eq!(h.state_mut().c.d.doc.project(), p0, "{f} undo");
        // 群の中の要素（群の端）を外す・前後と入れ替える
        let groups: Vec<bool> = (h.state().c.d.doc.view().rows.iter())
            .map(|r| !r.groups.is_empty())
            .collect();
        for (k, in_group) in groups.into_iter().enumerate() {
            if !in_group {
                continue;
            }
            for (e, d) in [(E::Remove(k), 0), (E::Swap(k, -1), -1), (E::Swap(k, 1), 1)] {
                let c0 = h.state().c.d.doc.combo().clone();
                if d != 0 && !c0.can_swap(k, d) {
                    continue;
                }
                let mut old = c0.clone();
                if d == 0 {
                    old.remove_chain(k);
                } else {
                    old.swap_chain(k, d);
                }
                old.freeze_ids();
                let r = h.state_mut().c.combo_edit(e);
                settle(&mut h);
                if r.is_ok() {
                    assert_eq!(now(&mut h), doc(&old), "{f} {k} {d}");
                    n += 1;
                }
                h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
                settle(&mut h);
                assert_eq!(h.state_mut().c.d.doc.project(), p0, "{f} {k} {d} undo");
            }
        }
    }
    assert!(n >= 6, "{n}");
}
