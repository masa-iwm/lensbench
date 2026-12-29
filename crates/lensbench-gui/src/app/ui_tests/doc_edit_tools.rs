//! 道具（焦点合わせ・最適化の玉と群の動き・ガラスの置き換え・カタログ・表）の編集が文書の操作で当たる。結果の文書は
//! 期待値（[`crate::expect`]、前の当て方＝組合せに当てて文書にしたのと同じだった結果から作った）と比べる

use super::*;

/// 像面を近軸の焦点に合わせる（像面までの空気）は文書の操作で当たり、期待値の文書になる
#[test]
fn image_gap_goes_through_document_ops() {
    let _g = serial();
    let r = root();
    let mut n = 0;
    let mut ex = crate::expect::Expect::new("image_gap");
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
        if state.is_some() {
            pick_state(&mut h, state);
        }
        let core = &mut h.state_mut().c;
        let got = core.set_image_gap(123.25).map(|()| {
            let mut v = serde_json::to_value(core.d.doc.truth()).unwrap();
            v.as_object_mut().unwrap().remove("gui");
            v
        });
        ex.line(format_args!("{f} {state:?}"), crate::expect::outcome(&got));
        n += usize::from(got.is_ok());
    }
    assert!(n > 6, "{n}");
    ex.check();
}

/// 最適化の玉・群の動きは文書の操作で当たり、期待値の文書になる（動かせない要素・群は断る）。元に戻すと前の文書に戻る
#[test]
fn motions_go_through_document_ops() {
    let _g = serial();
    let r = root();
    let mut n = 0;
    let mut ex = crate::expect::Expect::new("motions");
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
        let t0 = core.d.doc.truth();
        let mut names = lensbench_docedit::beam_doc::elem_ids(&t0);
        names.extend(crate::app::doc_reads_tests::group_ids(&t0));
        for id in names {
            let d = [0.1, -0.2, 0.5, 0.0, 1.0];
            let vals: Vec<(String, f64)> =
                ["decenter/0", "decenter/1", "tilt/0", "tilt/1", "tilt/2"]
                    .iter()
                    .zip(d)
                    .map(|(k, x)| (format!("{id}.{k}"), x))
                    .collect();
            let before = core.d.doc.mark();
            let got = core.apply_motions(&vals);
            match got {
                Ok(_) => {
                    let mut b = serde_json::to_value(core.d.doc.truth()).unwrap();
                    b.as_object_mut().unwrap().remove("gui");
                    ex.line(format_args!("{f} {id}"), crate::expect::digest(&b));
                    core.back_to_doc(before).unwrap();
                    assert_eq!(core.d.doc.truth(), t0, "{f} {id} undo");
                    n += 1;
                }
                Err(_) => ex.line(format_args!("{f} {id}"), "refused"),
            }
        }
    }
    assert!(n > 5, "{n}");
    ex.check();
}

/// マルチコンフィグの表の見え方の編集（今の状態・コメント行・行の並び）とピックアップつきの構成を足す編集は、文書の操作と
/// 見え方で当たり、期待値の文書と見え方になる。元に戻すと前の文書に戻る
#[test]
fn table_view_edits_match_the_expected_documents() {
    use lensbench_gui_model::state_table::{Item, McEdit, Val};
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
                    Some("State 2".into()),
                    Val::Text("x".into()),
                ),
            ],
        ),
    ];
    let strip = |mut v: Value| {
        v.as_object_mut().unwrap().remove("gui");
        v
    };
    let mut ex = crate::expect::Expect::new("table_view_edits");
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
            core.d.p.states.pending.push(e.clone());
            core.apply_mc_edits();
            settle(&mut h);
            let st = h.state().test_state();
            assert_eq!(st["status_error"], false, "{f} {e:?} {}", st["status"]);
            let core = &mut h.state_mut().c;
            let new = strip(serde_json::to_value(core.d.doc.truth()).unwrap());
            ex.line(
                format_args!("{f} {e:?}"),
                format_args!(
                    "{} {}",
                    crate::expect::digest(&new),
                    crate::expect::digest(core.d.doc.gui_view())
                ),
            );
        }
        for _ in 0..n {
            h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
            settle(&mut h);
        }
        assert_eq!(h.state_mut().c.d.doc.project(), p0, "{f}");
    }
    ex.check();
}

/// レンズデータの表の「マルチコンフィグの行にする」は表の「+ 行」と同じ編集（文書の操作）で、どの状態も今の値を持つ面の行を
/// 足し、元に戻せる。表の行の並びは見え方（`gui.view.mc_order`）から読む
#[test]
fn config_row_goes_through_the_table_edit() {
    use lensbench_gui_model::state_table::{Item, McEdit};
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
    let strip = |mut v: Value| {
        v.as_object_mut().unwrap().remove("gui");
        v
    };
    let p1 = core.d.doc.project();
    assert_ne!(p0, p1);
    let mut ex = crate::expect::Expect::new("config_row");
    ex.line(format_args!("{it:?}"), crate::expect::digest(&strip(p1)));
    ex.check();
    // 並びを変えると、表は文書の見え方の順に行を並べる
    let order = vec![it.clone(), Item::On("L3".into())];
    core.d.p.states.pending.push(McEdit::Order(order.clone()));
    core.apply_mc_edits();
    settle(&mut h);
    let core = &h.state().c;
    let read = core.d.doc.mc_doc();
    let mut got = vec![Item::On("L3".into()), it.clone()];
    lensbench_gui_model::state_table::picks::sort_rows(
        &lensbench_gui_model::state_table::McRead::order(&*read),
        &mut got,
    );
    assert_eq!(got, order);
    for _ in 0..2 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().c.d.doc.project(), p0);
}

/// どの要素のどの面の厚みも、状態の表の行にして値を変えた状態で系が組める（最後の面は要素の後の空気。傾けた要素・
/// 面の並びの取り込みも）。ソルブで決まる厚みは断る。「+ 行」の面の値にも、最後の面の厚みは無い
#[test]
fn every_thickness_varied_by_state_builds() {
    use lensbench_gui_model::state_table::{add, Item, McEdit, McRead, Val};
    let _g = serial();
    let r = root();
    let mut solved = 0;
    for f in [
        "P1_tilted",
        "P4_double_pass",
        "P5_triplet_blocks",
        "P6_states_focus_group",
        "P7_zmx_groups",
        "P17_zoom_three_groups",
    ] {
        let mut h = harness(Args {
            open: Some(r.join(format!("examples/projects/{f}.json"))),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        let p0 = h.state_mut().c.d.doc.project();
        let rows = h.state().c.d.sys.ld_rows.clone();
        let (mut airs, mut inner) = (0, 0);
        for j in 1..rows.len() - 1 {
            let c = &h.state().c;
            let faces = c.sys_faces();
            let it = faces.item(&rows, &*c.d.doc.mc_doc(), j, lens_data::Col::T);
            // ソルブで決まる厚みは断る
            if !rows[j].link(lens_data::Col::T).is_empty() {
                assert!(it.is_err(), "{f} surface {j}: {it:?}");
                solved += 1;
                continue;
            }
            // 座標ブレークの行・先頭の絞り・後の間隔を書けない鏡
            let Ok(it) = it else { continue };
            if let Some(((id, i), _)) = faces.faces.iter().find(|x| *x.1 == j) {
                let no = |id: &str, i: usize, cb: bool| faces.surf_no(id, i, cb);
                let offered = add::face_rows_of(id, *i, &no, &|_| None);
                assert_eq!(
                    offered.iter().any(|x| x.0.field == "t"),
                    matches!(it, Item::Face(_)),
                    "{f} surface {j}"
                );
            }
            let was = it.id().and_then(|id| c.d.doc.mc_doc().air(id, None));
            h.state_mut()
                .update(Msg::LensData(lens_data::Act::ConfigRow {
                    j,
                    col: lens_data::Col::T,
                }));
            settle(&mut h);
            let c = &mut h.state_mut().c;
            assert_eq!(c.d.p.states.pinned.last(), Some(&it), "{f} surface {j}");
            let n = c.d.doc.mc_doc().states()[0].clone();
            // 空気は長く、中の厚みは少し厚く（薄い玉を潰さない）
            let x = match &it {
                Item::Air(_) => was.unwrap_or(0.0) + 1.5,
                _ => rows[j].t + 0.25,
            };
            c.d.p.states.pending.extend([
                McEdit::Set(it.clone(), Some(n.clone()), Val::Num(x)),
                McEdit::Current(Some(n.clone())),
            ]);
            assert!(c.apply_mc_edits(), "{f} surface {j}");
            settle(&mut h);
            let st = h.state().test_state();
            assert_eq!(st["status_error"], false, "{f} {j}: {}", st["status"]);
            let c = &h.state().c;
            match &it {
                Item::Air(id) => {
                    airs += 1;
                    assert_eq!(c.d.doc.mc_doc().air(id, Some(&n)), Some(x), "{f} {j}");
                }
                _ => {
                    inner += 1;
                    let t = c.d.sys.ld_rows[j].t;
                    assert!((t - x).abs() < 1e-9, "{f} {j}: {t} {x}");
                }
            }
            for _ in 0..8 {
                if h.state_mut().c.d.doc.project() == p0 {
                    break;
                }
                h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
                settle(&mut h);
            }
            assert_eq!(h.state_mut().c.d.doc.project(), p0, "{f} surface {j}");
        }
        assert!(airs > 0 && inner > 0, "{f}: {airs} {inner}");
    }
    assert!(solved > 0, "no thickness with a solve");
}

/// 折り返した後の要素の面の値を状態の行にしただけでは系が変わらず、状態の表の値の符号は面の表と同じ。打った値・
/// ピックアップのオフセットも面の表と同じ符号で当たる（文書は要素を光が進む向きの符号で持つ）
#[test]
fn values_after_a_fold_keep_their_sign_per_state() {
    use lens_data::Col;
    use lensbench_gui_base::sheet::Sheet as _;
    use lensbench_gui_model::state_table::{Item, McEdit, McSheet, Source, View};
    let _g = serial();
    // 鏡の後の要素の 1 面目
    const J: usize = 5;
    let r = root();
    let dir = r.join("examples/projects");
    let text = std::fs::read_to_string(dir.join("P3_fold.json")).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    let l = v["blocks"].as_array_mut().unwrap();
    let l = l.iter_mut().find(|b| b["id"] == "L").unwrap();
    l["source"]["surfaces"][0]["asph"] = json!([0.0, 1e-6]);
    let tmp = std::env::temp_dir().join(format!("lb_fold_asph_{}.json", std::process::id()));
    std::fs::write(&tmp, v.to_string()).unwrap();
    for (col, typed) in [
        (Col::R, -45.0),
        (Col::T, -4.5),
        (Col::Conic, 0.5),
        (Col::Par(2), -2e-6),
    ] {
        let mut h = harness(Args {
            open: Some(tmp.clone()),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        let val = |h: &Harness<'static, App>| {
            let r = &h.state().c.d.sys.ld_rows[J];
            match col {
                Col::R => r.r,
                Col::T => r.t,
                Col::Conic => r.k,
                _ => r.asph[1],
            }
        };
        let was = val(&h);
        assert!(was < 0.0 || matches!(col, Col::Conic), "{col:?}: {was}");
        // 状態の表に f を当て、貯めた操作を文書に当てる
        let sheet = |h: &mut Harness<'static, App>, f: &dyn Fn(&mut McSheet, usize)| {
            let c = &mut h.state_mut().c;
            let (faces, rows) = (c.sys_faces(), c.d.sys.ld_rows.clone());
            let mc = c.d.doc.mc_doc();
            let it = c.d.p.states.pinned.last().unwrap().clone();
            assert!(matches!(it, Item::Face(_)), "{it:?}");
            let mut view: View = c.d.p.states.clone();
            let src = Source {
                read: &*mc,
                now: &|f| faces.now(&rows, f),
                stops: &[],
                surf_no: &|id, i, cb| faces.surf_no(id, i, cb),
                sign: &|f| faces.sign(&rows, f),
                refused: &|it| faces.refused(&rows, it),
                row_now: &|it| faces.row_now(&rows, it),
                ranges: &[],
                sel: &lensbench_docedit::selection::Pick::None,
            };
            let mut sh = view.sheet(src, &|_| Vec::new());
            let k = (0..sh.rows()).find(|k| sh.cell(*k, 0).text == it.label(&*mc));
            f(&mut sh, k.expect("the row"));
            let done = sh.done();
            view.apply(&*mc, done);
            c.d.p.states = view;
            assert!(c.apply_mc_edits(), "{col:?}");
            settle(h);
        };
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-12 * b.abs().max(1.0);
        h.state_mut()
            .update(Msg::LensData(lens_data::Act::ConfigRow { j: J, col }));
        settle(&mut h);
        // 行を足すと状態が 2 つでき、State 2 が今の状態（基本の値は、一度基本に切り替えて系から読む）
        for st in [None, Some("State 1"), Some("State 2")] {
            let e = McEdit::Current(st.map(str::to_string));
            h.state_mut().c.d.p.states.pending.push(e);
            assert!(h.state_mut().c.apply_mc_edits());
            settle(&mut h);
            assert!(near(val(&h), was), "{col:?} {st:?}: {} {was}", val(&h));
            sheet(&mut h, &|sh, k| {
                for c in 1..=3 {
                    let t = sh.cell(k, c).text;
                    let t: f64 = t
                        .parse()
                        .unwrap_or_else(|_| panic!("{col:?} {st:?} {c}: {t:?}"));
                    assert!((t - was).abs() < 1e-9, "{col:?} {st:?} {c}: {t}");
                }
            });
        }
        // State 1 に打つ・State 2 は State 1 から 2 倍 + 0.5 のピックアップ
        sheet(&mut h, &|sh, k| sh.set(k, 2, &typed.to_string()).unwrap());
        // 元に戻すの説明も、打った値と同じ符号
        let step = h.state().c.d.combo_hist.sent.last().unwrap().clone();
        let to = match col {
            Col::Par(_) => "→ -2.00000e-6".to_string(),
            _ => format!("→ {typed}"),
        };
        assert!(step.tip().contains(&to), "{col:?}: {step:?}");
        sheet(&mut h, &|sh, k| {
            sh.cell_menu(k, 3).unwrap().pick_from("", Some("State 1"));
        });
        sheet(&mut h, &|sh, k| sh.cell_menu(k, 3).unwrap().scale(2.0, 0.5));
        sheet(&mut h, &|sh, k| {
            let p = sh.cell_menu(k, 3).unwrap().pick.clone().unwrap();
            assert_eq!((p.scale, p.offset), (2.0, 0.5), "{col:?}");
        });
        for (st, want) in [("State 1", typed), ("State 2", 2.0 * typed + 0.5)] {
            h.state_mut()
                .c
                .d
                .p
                .states
                .pending
                .push(McEdit::Current(Some(st.into())));
            assert!(h.state_mut().c.apply_mc_edits());
            settle(&mut h);
            assert_eq!(h.state().test_state()["status_error"], false, "{col:?}");
            assert!(near(val(&h), want), "{col:?} {st}: {} {want}", val(&h));
        }
    }
    let _ = std::fs::remove_file(&tmp);
}

/// 面の行のピックアップの先は、元の基本の値を変えると、表も系も新しい元の値から求めた値になる（組合せに当て直さない。
/// 文書は状態を当てるときにピックアップを当てる）。その後の構成の列の編集も文書の操作で当たる
#[test]
fn face_picks_follow_the_base_value() {
    use lensbench_gui_model::state_table::{picks::Src, Face, Item, McEdit, Val};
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
    let read = core.d.doc.mc_doc();
    let (faces, ld) = (core.sys_faces().faces, core.d.sys.ld_rows.clone());
    let now = |f: &Face| -> Option<Value> {
        let j = *faces.get(&(f.id.clone(), f.surf))?;
        crate::lens_data::face_value(ld.get(j)?, &f.field)
    };
    let shown = lensbench_gui_model::state_table::shown_value(
        &*read,
        &face,
        Some("far"),
        &core.d.p.states,
        &now,
    );
    match shown {
        Some(Val::Num(x)) => assert!((x - want).abs() < 1e-9, "{x} {want}"),
        v => panic!("{v:?}"),
    }
    // 構成の列の編集は文書の操作で当たる
    let e = McEdit::Set(Item::On("L3".into()), Some("near".into()), Val::Bool(false));
    let t = core.d.doc.truth();
    assert!(
        matches!(
            e.ops(
                &t,
                &*core.d.doc.mc_doc(),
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

/// ガラスの置き換えの状態の材料の上書きは文書の操作で当たり、期待値の文書になる（面の無い要素は書かない）。前の値に
/// 戻すと前の文書に戻る
#[test]
fn glass_state_writes_go_through_document_ops() {
    let _g = serial();
    let r = root();
    let mut n = 0;
    let mut ex = crate::expect::Expect::new("glass_state_writes");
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
        let states: Vec<String> = (core.d.doc.truth_ref().states.iter())
            .map(|s| s.name.clone())
            .collect();
        for id in ids.iter().filter(|x| !x.is_empty()) {
            for st in &states {
                let t0 = core.d.doc.truth();
                let glass = Some(json!("N-SF5"));
                let mark = core.d.doc.mark();
                let ops =
                    lensbench_docedit::elem::state_face_ops(&t0, st, id, 0, "material", glass);
                let got = ops.map(|ops| core.apply_doc_ops(&ops));
                let mut new = serde_json::to_value(core.d.doc.truth()).unwrap();
                new.as_object_mut().unwrap().remove("gui");
                // 面の無い要素（絞り・BS など）は書かない
                let mut was = serde_json::to_value(&t0).unwrap();
                was.as_object_mut().unwrap().remove("gui");
                if !matches!(got, Some(Ok(()))) || new == was {
                    ex.line(format_args!("{f} {id} {st}"), "refused");
                    continue;
                }
                ex.line(format_args!("{f} {id} {st}"), crate::expect::digest(&new));
                core.back_to_doc(mark).unwrap();
                let back = core.d.doc.truth();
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
    ex.check();
}

/// カタログのパネルの編集（選んだ要素の後・最後に玉を足す、玉を差し替える、機構部品を足す）は文書の操作で当たり、
/// 期待値の文書になる
#[test]
fn catalog_edits_go_through_document_ops() {
    use lensbench_gui_model::catalog::CatEdit;
    use lensbench_gui_model::catalog::{LensRow, RowKind};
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
    let mut ex = crate::expect::Expect::new("catalog_edits");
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
        let len = core.d.doc.view().span_ids().len();
        let mut cases: Vec<(Option<usize>, bool)> = vec![(None, false), (None, true)];
        cases.extend((0..len).flat_map(|k| [(Some(k), false), (Some(k), true)]));
        for (at, repl) in cases {
            let mark = core.d.doc.mark();
            let end = lensbench_docedit::selection::Place::End;
            core.d.doc.place = at.map_or(end, lensbench_docedit::selection::Place::After);
            core.d.doc.picked = at;
            let e = match (repl, at) {
                (true, Some(k)) => match core.d.doc.target().replace_row(k, &lens) {
                    Ok((_, e)) => e,
                    Err(_) => continue,
                },
                (true, None) => core.d.doc.target().add_row(&mech, &[]),
                (false, _) => core.d.doc.target().add_row(&lens, &[]),
            };
            let t0 = core.d.doc.truth();
            replaced += usize::from(matches!(e, CatEdit::Replace(..)));
            let fails = core.fails;
            core.apply_cat(e);
            if core.fails != fails {
                ex.line(format_args!("{f} {at:?} {repl}"), "refused");
                continue;
            }
            let mut new = serde_json::to_value(core.d.doc.truth()).unwrap();
            new.as_object_mut().unwrap().remove("gui");
            ex.line(
                format_args!("{f} {at:?} {repl}"),
                crate::expect::digest(&new),
            );
            core.back_to_doc(mark).expect(f);
            let back = serde_json::to_value(core.d.doc.truth()).unwrap();
            assert_eq!(back, serde_json::to_value(&t0).unwrap(), "{f} {at:?} back");
            n += 1;
        }
    }
    assert!(n > 40 && replaced > 5, "{n} {replaced}");
    ex.check();
}

/// 像面の行に面を足す（経路の最後の要素の後の平面）と、群の端の要素を外す・入れ替える編集は文書の操作で
/// 当たり、期待値の文書になる（外せない・入れ替えられない所は断る）。元に戻すと前の文書
#[test]
fn image_plane_and_group_edges_go_through_document_ops() {
    use crate::combo::FigAct;
    use lensbench_docedit::fig_edit::FigEdit as E;
    let _g = serial();
    let r = root();
    let mut n = 0;
    let mut ex = crate::expect::Expect::new("image_plane_and_group_edges");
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
        let now = |h: &mut Harness<'static, App>| {
            let mut v = serde_json::to_value(h.state_mut().c.d.doc.truth()).unwrap();
            v.as_object_mut().unwrap().remove("gui");
            v
        };
        // 像面の行の前に足す
        let last = h.state().c.d.sys.ld_rows.len() - 1;
        h.state_mut().update(Msg::LensData(lens_data::Act::Ops(vec![
            json!({"op": "insert_surface", "at": last}),
        ])));
        settle(&mut h);
        assert_eq!(h.state().test_state()["status_error"], false, "{f}");
        ex.line(
            format_args!("{f} image plane"),
            crate::expect::digest(&now(&mut h)),
        );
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
            let swap = |dir| (E::Swap { k, dir }, dir);
            for (e, d) in [(E::Remove(k), 0), swap(-1), swap(1)] {
                let fails = h.state().c.fails;
                h.state_mut().c.apply_fig(FigAct::Edit(e));
                let ok = h.state().c.fails == fails;
                settle(&mut h);
                if ok {
                    ex.line(
                        format_args!("{f} {k} {d}"),
                        crate::expect::digest(&now(&mut h)),
                    );
                    n += 1;
                } else {
                    ex.line(format_args!("{f} {k} {d}"), "refused");
                }
                h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
                settle(&mut h);
                assert_eq!(h.state_mut().c.d.doc.project(), p0, "{f} {k} {d} undo");
            }
        }
    }
    assert!(n >= 6, "{n}");
    ex.check();
}

/// 状態の表の「+ 行」に出る材質・厚み・後ろの間隔の行は、どれを足しても、状態を選んだ系が同じ値で組める。光束が往復する玉の
/// 最後の面の材質・往路を戻るミラーの材質（P4・P16）と、ソルブで決まる厚み（P7）は出さず、面の表の右クリックでも断る。屈折率を数で書いた材質
/// （P17）の行も組める
#[test]
fn rows_offered_for_a_state_build() {
    use lens_data::Col;
    use lensbench_gui_model::state_table::{add, Item, McEdit};
    let _g = serial();
    let r = root();
    // 見本と、出さない行（要素、面、列）
    for (f, kept) in [
        (
            "P4_double_pass",
            vec![("L", 1, Col::Material), ("M1", 0, Col::Material)],
        ),
        ("P7_zmx_groups", vec![("A0", 6, Col::T)]),
        (
            "P16_twyman_green",
            vec![("TEST", 1, Col::Material), ("M_TEST", 0, Col::Material)],
        ),
        ("P17_zoom_three_groups", vec![]),
    ] {
        let mut h = harness_quiet(Args {
            open: Some(r.join(format!("examples/projects/{f}.json"))),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        let first = |h: &mut Harness<'static, App>| {
            let p = h.state_mut().c.d.doc.project();
            let st = p["states"][0]["name"].as_str().map(String::from);
            h.state_mut().c.d.p.states.pending.push(McEdit::Current(st));
            assert!(h.state_mut().c.apply_mc_edits(), "{f}");
            settle(h);
        };
        first(&mut h);
        let c = &h.state().c;
        let (faces, mc, rows) = (c.sys_faces(), c.d.doc.mc_doc(), &c.d.sys.ld_rows);
        let surf_no = |id: &str, i: usize, cb: bool| faces.surf_no(id, i, cb);
        let refused = |it: &Item| faces.refused(rows, it);
        let mut items = Vec::new();
        for (id, _, own) in add::elem_rows(&*mc, &refused) {
            items.extend(own.into_iter().map(|x| x.0));
            for i in 0..add::faces(&*mc, &id, &|f| faces.now(rows, f), &|_| 1.0).len() {
                let of = add::face_rows_of(&id, i, &surf_no, &refused);
                items.extend(of.into_iter().map(|x| Item::Face(x.0)));
            }
        }
        items.retain(|it| match it {
            Item::Face(f) => matches!(f.field.as_str(), "t" | "material"),
            it => matches!(it, Item::Air(_)),
        });
        for (id, i, col) in kept {
            let field = if col == Col::T { "t" } else { "material" };
            assert!(!(items.iter()).any(
                |it| matches!(it, Item::Face(f) if f.id == id && f.surf == i && f.field == field)
            ));
            let j = surf_no(id, i, false).unwrap();
            assert!(faces.item(rows, &*mc, j, col).is_err(), "{f} {j}");
        }
        assert!(!items.is_empty(), "{f}");
        let vals = |h: &Harness<'static, App>| -> Vec<(String, String)> {
            let rows = h.state().c.d.sys.ld_rows.iter();
            rows.map(|r| (Col::T.text(r), r.material.clone())).collect()
        };
        let was = vals(&h);
        // 1 行ずつ全部足す（足した行の値は、組み直した系から読む。1 つでも組めなければ誤りが出る）
        for it in items {
            let add = McEdit::AddRow(it.clone());
            h.state_mut().c.d.p.states.pending.push(add);
            assert!(h.state_mut().c.apply_mc_edits(), "{f} {it:?}");
            settle(&mut h);
        }
        first(&mut h);
        let s = h.state().test_state();
        assert_eq!(s["status_error"], json!(false), "{f}: {}", s["status"]);
        assert_eq!(vals(&h), was, "{f}");
        let p = h.state_mut().c.d.doc.project().to_string();
        assert!(p.contains("medium"), "{f}: {p}");
    }
}

/// 復路に id のある要素が無い系（id の無い絞りと戻るミラーだけ）でも、戻るミラーの材質の行は状態の表に出さず、
/// 面の表からも断る（足すと系が組めない）
#[test]
fn a_lone_return_mirror_offers_no_material_row() {
    use crate::lens_data::Col;
    use lensbench_gui_model::state_table::{Face, Item, McEdit};
    let _g = serial();
    let tmp = std::env::temp_dir().join(format!("lb_lone_mirror_{}.json", std::process::id()));
    let doc = json!({
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 2},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [{"type": "stop", "semi": 1}, {"type": "air", "t": 5},
            {"type": "mirror", "id": "M", "back": true, "surface": {"semi": 20}}, {"type": "air", "t": 20}],
        "states": [{"name": "s"}]
    });
    std::fs::write(&tmp, doc.to_string()).unwrap();
    let mut h = harness_quiet(Args {
        open: Some(tmp.clone()),
        ..Args::default()
    });
    settle(&mut h);
    let edit = McEdit::Current(Some("s".into()));
    h.state_mut().c.d.p.states.pending.push(edit);
    assert!(h.state_mut().c.apply_mc_edits());
    settle(&mut h);
    let c = &h.state().c;
    let (faces, mc, rows) = (c.sys_faces(), c.d.doc.mc_doc(), &c.d.sys.ld_rows);
    let row = |field: &str| {
        Item::Face(Face {
            id: "M".into(),
            surf: 0,
            field: field.into(),
            idx: None,
        })
    };
    let j = faces.surf_no("M", 0, false).unwrap();
    assert!(faces.refused(rows, &row("material")).is_some());
    assert!(faces.item(rows, &*mc, j, Col::Material).is_err());
    // ほかの値は変えられる
    assert!(faces.refused(rows, &row("semi")).is_none());
    std::fs::remove_file(&tmp).ok();
}

/// ソルブで決まる厚みの行は、状態の表に今の系の値と印を出し、書いた値が使われないことを言う（書いた値を系の値のように
/// 見せない）。今の状態のほかの列は、値が分からないので出さない。ガラスの負の厚みは断る
#[test]
fn a_solved_thickness_is_marked_in_the_states_table() {
    use lensbench_gui_base::sheet::Sheet as _;
    use lensbench_gui_model::state_table::{Face, Item, McEdit, Row, Source, Val};
    let _g = serial();
    let mut h = super::turn_rows::open_sample("P6_states_focus_group");
    let edit = |h: &mut Harness<'static, App>, e: McEdit| {
        h.state_mut().c.d.p.states.pending.push(e);
        assert!(h.state_mut().c.apply_mc_edits());
        settle(h);
    };
    let names: Vec<String> = {
        let p = h.state_mut().c.d.doc.truth();
        p.states.iter().map(|s| s.name.clone()).collect()
    };
    let gap = Item::Air("L3".into());
    let set = |n: &str, x: f64| McEdit::Set(gap.clone(), Some(n.into()), Val::Num(x));
    edit(&mut h, set(&names[0], 17.5));
    edit(&mut h, McEdit::Current(Some(names[0].clone())));
    let j = h.state().c.sys_faces().surf_no("L3", 1, false).unwrap();
    // 行 it の、列（基本・状態の順）の字と断る理由
    let cells = |h: &mut Harness<'static, App>, it: &Item, typed: Option<&str>| {
        let c = &mut h.state_mut().c;
        let (faces, rows) = (c.sys_faces(), c.d.sys.ld_rows.clone());
        let mc = c.d.doc.mc_doc();
        let mut view = c.d.p.states.clone();
        let src = Source {
            read: &*mc,
            now: &|f| faces.now(&rows, f),
            stops: &[],
            surf_no: &|id, i, cb| faces.surf_no(id, i, cb),
            sign: &|f| faces.sign(&rows, f),
            refused: &|it| faces.refused(&rows, it),
            row_now: &|it| faces.row_now(&rows, it),
            ranges: &[],
            sel: &lensbench_docedit::selection::Pick::None,
        };
        let mut sh = view.sheet(src, &|_| Vec::new());
        sh.rows = vec![Row::It(it.clone())];
        let got: Vec<_> = (1..sh.cols())
            .map(|c| sh.cell(0, c))
            .map(|c| (c.text, c.ro))
            .collect();
        (got, typed.map(|t| sh.check(0, 1, t)))
    };
    let (was, _) = cells(&mut h, &gap, None);
    assert_eq!((was[1].0.as_str(), &was[1].1), ("17.5", &None));
    let solve = json!({"op": "add_solve", "surface": j, "kind": "marginal_height"});
    h.state_mut().c.on_ld(lens_data::Act::Ops(vec![solve]));
    settle(&mut h);
    let t = h.state().c.d.sys.ld_rows[j].t;
    assert!((t - 17.5).abs() > 1.0, "{t}");
    let (got, _) = cells(&mut h, &gap, None);
    assert_eq!(got[1].0, format!("{} S", lensbench_core::text::fmt_num(t)));
    let why = got[1].1.as_ref().unwrap();
    assert!(why.contains("17.5") && why.contains("not used"), "{why}");
    assert!(got[0].0 == "— S" && got[2].0 == "— S", "{got:?}");

    let glass = Item::Face(Face {
        id: "L3".into(),
        surf: 0,
        field: "t".into(),
        idx: None,
    });
    let (_, neg) = cells(&mut h, &glass, Some("-50"));
    assert!(neg.unwrap().unwrap_err().contains("0 or more"));
    let (_, pos) = cells(&mut h, &glass, Some("4"));
    assert!(pos.unwrap().is_ok());
}

/// 面の表の空気の間隔は負も入り、入った負の値を打ち直せる（仮の面・虚像。ガラスの厚みは断る）
#[test]
fn a_negative_gap_can_be_typed() {
    use super::turn_rows::{open_sample, type_cell};
    let _g = serial();
    let mut h = open_sample("P5_triplet_blocks");
    let rows = &h.state().c.d.sys.ld_rows;
    let n = rows.len();
    let gap = n - 2;
    let glass = (1..n).find(|&j| !rows[j].material.is_empty()).unwrap();
    assert!(rows[gap].material.is_empty() && rows[gap].t > 0.0);
    for t in [-4.0, -3.5, -3.5, 6.0] {
        assert!(type_cell(&mut h, gap, lens_data::Col::T, t), "{t}");
        settle(&mut h);
        assert_eq!(h.state().c.d.sys.ld_rows[gap].t, t);
    }
    assert!(!type_cell(&mut h, glass, lens_data::Col::T, -1.0));
}

/// 見本 f の、傾けた・折った後のレンズとビームスプリッターの面: (面, 向きが逆の厚みを断るか)
pub(super) fn turned_glass(f: &str, state: Option<&str>) -> &'static [(usize, bool)] {
    match f {
        "P3_fold" | "P13_spherical_fold" => &[(5, true)],
        "P5_triplet_blocks" => &[(4, true)],
        "P16_twyman_green" if state.is_none() => &[(2, false), (4, false)],
        _ => &[],
    }
}
