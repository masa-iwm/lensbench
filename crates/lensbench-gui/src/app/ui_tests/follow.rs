//! serve の要求で変えた場の文書を GUI が追う

use super::*;

/// serve の外（同じプロセスの serve の要求）で組合せを変えると、GUI はそれを今の組合せにして組み直し、元に戻せる
#[test]
fn gui_follows_combination_changed_through_serve() {
    let _g = serial();
    let mut h = harness(Args::default());
    click(&mut h, "+ Add a surface");
    let gap = h.state().c.d.doc.view().stop_gap().unwrap();
    lensbench_engine::global()
        .call(
            "doc_edit",
            &serde_json::json!({ "ops": [{ "op": "set_air", "fields": { "t": gap + 3.0 } }] }),
            None,
        )
        .unwrap();
    settle(&mut h);
    let app = h.state();
    assert_eq!(
        app.c.d.doc.view().stop_gap().unwrap(),
        gap + 3.0,
        "{}",
        app.test_state()
    );
    assert!(app.c.d.loc.built_combo.same(&app.c.d.doc));
    // serve の set も文書に書き戻り、GUI が追う（絞りの後の間隔）
    lensbench_engine::global()
        .call(
            "set",
            &serde_json::json!({ "values": { "1.t": gap + 4.0 } }),
            None,
        )
        .unwrap();
    settle(&mut h);
    assert_eq!(h.state().c.d.doc.view().stop_gap().unwrap(), gap + 4.0);
    // GUI の元に戻すで戻る
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(h.state().c.d.doc.view().stop_gap().unwrap(), gap + 3.0);
    // 外の変更の後、追う前に GUI の読むだけの要求の返事を受けても追う（返事で版を見たことにしない）
    let r = lensbench_engine::session::global().rev();
    lensbench_engine::global()
        .call(
            "doc_edit",
            &serde_json::json!({ "ops": [{ "op": "set_air", "fields": { "t": gap + 6.0 } }] }),
            None,
        )
        .unwrap();
    assert!(lensbench_engine::session::global().rev() > r);
    h.state_mut()
        .c
        .call(Tag::Info, Call::json("system", serde_json::json!({})));
    settle(&mut h);
    assert_eq!(
        h.state().c.d.doc.view().stop_gap().unwrap(),
        gap + 6.0,
        "{}",
        h.state().test_state()
    );
}

/// serve の外から変わった文書を頼んでいる間に GUI で編集すると、後から届いた前の文書で編集を消さない
#[test]
fn an_edit_made_while_asking_serve_is_kept() {
    let _g = serial();
    let mut h = harness(Args::default());
    click(&mut h, "+ Add a surface");
    let gap = h.state().c.d.doc.view().stop_gap().unwrap();
    let air = |t: f64| json!({ "op": "set_air", "fields": { "t": t } });
    let ext = json!({ "ops": [air(gap + 3.0)] });
    lensbench_engine::global()
        .call("doc_edit", &ext, None)
        .unwrap();
    let op = serde_json::from_value(air(gap + 5.0)).unwrap();
    h.state_mut().c.apply_doc_ops(&[op]).unwrap();
    // 同じ画面の中で、場の文書を頼み、編集した文書を組む（読み込みはその返事の後）
    h.run_steps(1);
    let c = &h.state().c;
    assert!(c.d.following && c.d.load_stale);
    assert!(c.d.loc.built_combo.same(&c.d.doc));
    settle(&mut h);
    let app = h.state();
    let now = app.c.d.doc.view().stop_gap().unwrap();
    assert_eq!(now, gap + 5.0, "{}", app.test_state());
    // 場も編集した文書になり、外の変更はその後も追う
    let served = lensbench_engine::global()
        .call("doc_get", &json!({}), None)
        .unwrap();
    let key = |v: &Value| super::super::follow::norm(v);
    assert_eq!(key(&served["project"]), app.c.d.loc.built_key);
    let ext = json!({ "ops": [air(gap + 7.0)] });
    lensbench_engine::global()
        .call("doc_edit", &ext, None)
        .unwrap();
    settle(&mut h);
    assert_eq!(h.state().c.d.doc.view().stop_gap().unwrap(), gap + 7.0);
}

/// serve --gui の窓は serve の gui_open を受け、頼まれたパネルを表に出す（解析は同じ解析のパネルがあればそれを）。
/// 知らないパネルは引数の誤り
#[test]
fn gui_open_shows_the_asked_panel() {
    let _g = serial();
    let mut h = harness(Args {
        serve: true,
        ..Args::default()
    });
    let open = |p: Value| lensbench_engine::global().call("gui_open", &json!({ "panel": p }), None);
    let count = |h: &Harness<'static, App>, f: &dyn Fn(&Kind) -> bool| {
        h.state()
            .c
            .d
            .lay
            .areas
            .tabs()
            .filter(|p| f(&p.kind))
            .count()
    };
    let active = |h: &mut Harness<'static, App>| h.state().focused_pane().map(|p| p.kind.clone());
    open(json!("Glasses")).unwrap();
    settle(&mut h);
    assert_eq!(active(&mut h), Some(Kind::Glasses));
    let spot = |k: &Kind| matches!(k, Kind::Analysis(a) if a.cmd == "spot");
    let n = count(&h, &spot);
    open(json!("spot")).unwrap();
    settle(&mut h);
    assert!(active(&mut h).is_some_and(|k| spot(&k)));
    assert_eq!(count(&h, &spot), n.max(1));
    open(json!("spot")).unwrap();
    settle(&mut h);
    assert_eq!(count(&h, &spot), n.max(1));
    // 設定の区画をたたんでおくと、帯に印が付く
    let settings = crate::layout::Area::Settings;
    h.state_mut().fold_area(settings, true);
    settle(&mut h);
    assert!(!h.state().areas_ui.marks.contains(&settings));
    // params は解析のパネルの設定を置き換える: 欄のある引数は欄に、視野は選びに、残りは追加の引数の JSON に
    lensbench_engine::global()
        .call(
            "gui_open",
            &json!({ "panel": "spot", "params": { "rings": 3, "field": 2, "extra_thing": { "a": 1 } } }),
            None,
        )
        .unwrap();
    settle(&mut h);
    assert_eq!(count(&h, &spot), n.max(1));
    assert!(h.state().areas_ui.marks.contains(&settings));
    assert!(h.state().c.d.p.sel.card().is_some());
    let Some(Kind::Analysis(a)) = active(&mut h) else {
        panic!("no spot panel")
    };
    assert_eq!(a.args.get("rings").map(String::as_str), Some("3"));
    assert_eq!(a.pin.map(|c| c.field), Some(2));
    assert_eq!(a.extra, r#"{"extra_thing":{"a":1}}"#);
    // 解析でないパネルに params は誤り
    let e = lensbench_engine::global()
        .call(
            "gui_open",
            &json!({ "panel": "Glasses", "params": {} }),
            None,
        )
        .unwrap_err();
    assert_eq!(e.code, -32602, "{}", e.message);
    // 窓だけ
    lensbench_engine::global()
        .call("gui_open", &json!({}), None)
        .unwrap();
    let e = open(json!("nope")).unwrap_err();
    assert_eq!(e.code, -32602, "{}", e.message);
    assert!(e.message.contains("lens data"), "{}", e.message);
    lensbench_engine::session::global().set_gui(None);
}

/// GUI で組合せを変えて組み直すと serve の段にも GUI の段の名前で積み、serve の undo で戻すと GUI が追う
#[test]
fn gui_changes_go_to_serve_history() {
    let _g = serial();
    let mut h = harness(Args::default());
    click(&mut h, "+ Add a surface");
    settle(&mut h);
    let call = |m: &str| {
        lensbench_engine::global()
            .call(m, &json!({}), None)
            .unwrap()
    };
    let gap = h.state().c.d.doc.view().stop_gap().unwrap();
    h.state_mut().c.d.doc.set_stop_gap(gap + 2.0);
    settle(&mut h);
    let st = h.state();
    assert!(
        st.c.d.loc.built_combo.same(&st.c.d.doc),
        "{}",
        st.test_state()
    );
    let hist = call("history");
    let top = &hist["undo_list"][0];
    assert!(top["gui"].is_string(), "{hist}");
    assert_eq!(call("doc_get")["project"]["blocks"][1]["t"], gap + 2.0);
    // serve の undo で GUI の変更が戻り、GUI が追う（追った組み直しは serve の段に積まない）
    let n = hist["undo"].as_u64().unwrap();
    call("undo");
    settle(&mut h);
    assert_eq!(
        h.state().c.d.doc.view().stop_gap().unwrap(),
        gap,
        "{}",
        h.state().test_state()
    );
    assert_eq!(call("history")["undo"].as_u64().unwrap(), n - 1);
}

/// GUI の元に戻す・やり直すは serve の段 1 本を動かす（GUI で戻すと serve の段も戻り、serve の一覧と GUI の一覧が同じ）
#[test]
fn gui_undo_moves_the_serve_history() {
    let _g = serial();
    let mut h = harness(Args::default());
    click(&mut h, "+ Add a surface");
    settle(&mut h);
    let call = |m: &str| {
        lensbench_engine::global()
            .call(m, &json!({}), None)
            .unwrap()
    };
    let gap = h.state().c.d.doc.view().stop_gap().unwrap();
    for d in [2.0, 4.0] {
        h.state_mut().c.d.doc.set_stop_gap(gap + d);
        settle(&mut h);
        // 次の変更を別の段に（落ち着いたところで 1 段）
        let st = &mut h.state_mut().c.d;
        st.combo_hist.commit(&mut st.doc);
        settle(&mut h);
    }
    let n = call("history")["undo"].as_u64().unwrap();
    assert_eq!(h.state().c.d.serve_hist.list(true).len(), n as usize);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    let st = h.state();
    assert_eq!(
        st.c.d.doc.view().stop_gap().unwrap(),
        gap + 2.0,
        "{}",
        st.test_state()
    );
    let hist = call("history");
    assert_eq!(hist["undo"].as_u64().unwrap(), n - 1, "{hist}");
    assert_eq!(hist["redo"].as_u64().unwrap(), 1, "{hist}");
    assert_eq!(call("doc_get")["project"]["blocks"][1]["t"], gap + 2.0);
    assert_eq!(h.state().c.d.serve_hist.list(false).len(), 1);
    // やり直すも serve の段で
    h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    settle(&mut h);
    assert_eq!(h.state().c.d.doc.view().stop_gap().unwrap(), gap + 4.0);
    assert_eq!(call("history")["undo"].as_u64().unwrap(), n);
}

/// serve --gui の窓は、serve の外で場の版が進むと入力が無くても画面を起こす（起こさないと次の入力まで追わない。
/// 11/29 Windows 実機で serve の外の変更が窓に出なかった）
#[test]
fn serve_changes_wake_the_window() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    let _g = serial();
    let mut h = harness(Args::default());
    click(&mut h, "+ Add a surface");
    settle(&mut h);
    let ctx = egui::Context::default();
    let woke = Arc::new(AtomicUsize::new(0));
    let w = woke.clone();
    ctx.set_request_repaint_callback(move |_| {
        w.fetch_add(1, Ordering::SeqCst);
    });
    App::wake_on_rev(&ctx, lensbench_engine::global().clone());
    std::thread::sleep(std::time::Duration::from_millis(200));
    let before = woke.load(Ordering::SeqCst);
    let gap = h.state().c.d.doc.view().stop_gap().unwrap();
    lensbench_engine::global()
        .call(
            "doc_edit",
            &json!({ "ops": [{ "op": "set_air", "fields": { "t": gap + 1.0 } }] }),
            None,
        )
        .unwrap();
    let t0 = std::time::Instant::now();
    while woke.load(Ordering::SeqCst) == before && t0.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(woke.load(Ordering::SeqCst) > before);
}

/// serve --gui: 設定のレンズのフォルダに無いフォルダがあっても、serve が開いたファイルを GUI が組み直す（無いフォルダを
/// 渡すと系の読み込みが失敗し、serve は GUI を 30 秒待ってから空のまま始めていた）
#[test]
fn serve_gui_opens_the_served_file_with_a_missing_lens_folder() {
    let _g = serial();
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let file = root.join("examples/projects/P8_catalog_two.json");
    let r0 = lensbench_engine::global().rev();
    let h = harness(Args {
        open: Some(file.clone()),
        glass_dirs: vec![root.join("tests/glass").display().to_string()],
        lens_dirs: vec![
            root.join("examples/lenses/LB").display().to_string(),
            root.join("no/such/lens/dir").display().to_string(),
        ],
        serve: true,
        ..Args::default()
    });
    let app = h.state();
    assert!(
        lensbench_engine::global().rev() > r0,
        "the GUI did not rebuild the served file: {}",
        app.test_state()
    );
    assert_eq!(app.c.d.loc.doc_path.as_deref(), Some(file.as_path()));
    assert_eq!(
        app.test_state()["status_error"],
        false,
        "{}",
        app.test_state()
    );
    // 無いフォルダは設定に残す（カタログのフォルダの窓に ⚠ で出る）
    assert_eq!(app.c.s.lens_dirs.len(), 2);
    lensbench_engine::global().set_gui(None);
}

/// 文書で要素の id を変える・面を足す・消すと、パネルの変数の名前が付いて来る（無くなった面の変数は、印を付けて残す）
#[test]
fn panel_variables_follow_renamed_blocks_and_renumbered_faces() {
    use lensbench_project::doc_ops::DocOp;
    let _g = serial();
    let mut h = harness(Args::default());
    click(&mut h, "+ Add a surface");
    let id = h.state().c.d.doc.view().ids()[0].clone();
    let names = |h: &Harness<'static, App>| -> Vec<String> {
        let app = h.state();
        app.c.d.p.opt.vars.iter().map(|v| v.name.clone()).collect()
    };
    {
        let app = h.state_mut();
        for n in ["0.c", "1.c"] {
            app.c
                .d
                .p
                .opt
                .vars
                .push(lensbench_gui_model::run_set::opt::VarRow {
                    name: format!("{id}:{n}"),
                    ..Default::default()
                });
        }
        app.c
            .d
            .p
            .swap
            .slots
            .push(lensbench_gui_model::run_set::swap::SlotRow {
                block: id.clone(),
                ..Default::default()
            });
        let ops = [DocOp::RenameBlock {
            block: id.clone(),
            to: "M".into(),
        }];
        app.c.apply_doc_ops(&ops).unwrap();
    }
    settle(&mut h);
    assert_eq!(names(&h), ["M:0.c", "M:1.c"]);
    assert_eq!(h.state().c.d.p.swap.slots[0].block, "M");
    {
        let ops = [DocOp::RenumberSurfaces {
            block: "M".into(),
            at: 0,
            remove: true,
            coordbrk: false,
        }];
        h.state_mut().c.apply_doc_ops(&ops).unwrap();
    }
    settle(&mut h);
    assert_eq!(names(&h), ["M:0?.c", "M:0.c"]);
    // 下の行は、後から届いた解析の知らせに替わることがあるので、履歴を見る
    let log = &h.state().c.status_log;
    assert!(log.iter().any(|x| x.text.contains("M:0?.c")), "{log:?}");
}

/// 面を消す変更を元に戻す・やり直すと、パネルの変数の名前も前・後に戻る（元に戻す段は差の操作で、面の番号の
/// 付け替えの操作が来ない）。消えた面の変数も戻る
#[test]
fn panel_variables_follow_undo_of_face_removal() {
    let _g = serial();
    let mut h = harness(Args::default());
    click(&mut h, "+ Add a surface");
    let id = h.state().c.d.doc.view().ids()[0].clone();
    let names = |h: &Harness<'static, App>| -> Vec<String> {
        h.state()
            .c
            .d
            .p
            .opt
            .vars
            .iter()
            .map(|v| v.name.clone())
            .collect()
    };
    let faces = |h: &mut Harness<'static, App>, pos: usize, remove: bool| {
        let p = h.state().c.d.doc.truth_ref().clone();
        let ops = lensbench_docedit::doc_edit::face_count_ops(&p, None, &id, pos, remove).unwrap();
        h.state_mut().c.apply_doc_ops(&ops).unwrap();
        settle(h);
    };
    faces(&mut h, 0, false);
    {
        let app = h.state_mut();
        for n in ["0.c", "1.c"] {
            app.c
                .d
                .p
                .opt
                .vars
                .push(lensbench_gui_model::run_set::opt::VarRow {
                    name: format!("{id}:{n}"),
                    ..Default::default()
                });
        }
    }
    let p0 = h.state_mut().c.d.doc.project();
    faces(&mut h, 0, true);
    let p1 = h.state_mut().c.d.doc.project();
    assert_eq!(names(&h), [format!("{id}:0?.c"), format!("{id}:0.c")]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(h.state_mut().c.d.doc.project(), p0, "undo");
    assert_eq!(names(&h), [format!("{id}:0.c"), format!("{id}:1.c")]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    settle(&mut h);
    assert_eq!(h.state_mut().c.d.doc.project(), p1, "redo");
    assert_eq!(names(&h), [format!("{id}:0?.c"), format!("{id}:0.c")]);
    // 戻した後にパネルを書き換えたら、段に合わせて上書きしない
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    h.state_mut().c.d.p.opt.vars.clear();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    settle(&mut h);
    assert!(names(&h).is_empty(), "{:?}", names(&h));
}

/// 機構部品を置いた要素を消すと、部品も一緒に消えて名前を知らせる。元に戻すと部品も戻る
#[test]
fn removing_an_element_takes_its_mechanical_parts_and_says_so() {
    use lensbench_project::doc_ops::DocOp;
    let _g = serial();
    let mut h = harness(Args::default());
    click(&mut h, "+ Add a surface");
    let id = h.state().c.d.doc.view().ids()[0].clone();
    let ms = serde_json::from_value(json!([
        {"name": "tube", "mech": {"outer_diameter": 30, "length": 4}, "on": {"block": id}},
        {"name": "free", "mech": {"outer_diameter": 30, "length": 4}},
    ]));
    h.state_mut().c.set_mechanics(ms.unwrap()).unwrap();
    settle(&mut h);
    let names = |h: &Harness<'static, App>| -> Vec<String> {
        let p = h.state().c.d.doc.truth_ref();
        p.mechanics.iter().map(|m| m.name.clone()).collect()
    };
    assert_eq!(names(&h), ["tube", "free"]);
    let ops = [DocOp::RemoveBlock {
        block: id,
        air: true,
    }];
    h.state_mut().c.apply_doc_ops(&ops).unwrap();
    h.step();
    assert_eq!(names(&h), ["free"]);
    let said = h.state().c.d.load_note.clone().unwrap_or_default();
    assert!(said.contains("tube") && !said.contains("free"), "{said}");
    settle(&mut h);
    h.state_mut().c.undo(true, 1);
    settle(&mut h);
    assert_eq!(names(&h), ["tube", "free"]);
}
