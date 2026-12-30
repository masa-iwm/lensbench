//! 表の操作: レンズデータ・マルチコンフィグ

use super::*;

const P6: &str = "examples/projects/P6_states_focus_group.json";

/// レンズデータ: 升を押して厚さを打つ → 組合せが変わり、系を組み直す（誤りなし）
#[test]
fn flow_lens_data_cell() {
    let mut d = Drive::new("lens data", open(P6));
    let before = d.app().c.d.doc.mark_ref();
    let gen = d.app().c.d.sys_gen;
    d.press_where("the thickness of surface 4", |l| l == "Surface 4 Thickness");
    d.type_cell("7.25");
    let c = &d.app().c;
    assert!(
        !c.d.doc.is_at(&before),
        "[lens data] the combination did not change"
    );
    let v = c.d.doc.view();
    let air: Vec<f64> = (0..v.len()).filter_map(|i| v.air(i)).collect();
    assert!(air.contains(&7.25), "[lens data] {air:?}");
    assert!(c.d.sys_gen > gen, "[lens data] the system was not rebuilt");
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
}

/// マルチコンフィグ: 札を押して表を出す → 状態「far」の升を打つ → 組合せの状態の値が変わる
#[test]
fn flow_multi_config_cell() {
    let mut d = Drive::new("multi-config", open(P6));
    d.press_role("States", egui::accesskit::Role::Tab);
    let before = d.app().c.d.doc.mark_ref();
    d.press_where("row 1 of far", |l| l == "Row 1 far");
    d.type_cell("0.55");
    let doc = &d.app().c.d.doc;
    assert!(
        !doc.is_at(&before),
        "[multi-config] the combination did not change"
    );
    // 状態の値（群の移動・系の値）
    let states = serde_json::to_string(&doc.truth_ref().states).unwrap();
    assert!(states.contains("0.55"), "[multi-config] {states}");
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
}

/// プロパティの値の横の印: 状態の無い文書で押すと状態が 2 つでき、状態の表のその行の、今の状態のセルが選ばれる。
/// 打った値は今の状態だけの値。もう一度押しても行も状態も増えない。元に戻すと元の文書
#[test]
fn flow_state_mark() {
    let mut d = Drive::quiet(
        "state mark",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    let id = d.app().c.d.doc.view().ids()[0].clone();
    let before = d.app().c.d.doc.mark_ref();
    assert!(before.project.states.is_empty());
    let tree = format!("{id} — ");
    d.press_where("the first element in the tree", move |l| {
        l.starts_with(&tree)
    });
    let air = |l: &str| l.starts_with("Change per state: ") && l.to_lowercase().contains("air");
    d.press_where("the mark of the gap after the element", air);
    // 状態がまだ無ければ、押しただけでは作らずに確かめる
    assert!(d.app().c.d.doc.truth_ref().states.is_empty());
    d.press("Change per state (makes 2 states)");
    let names = |d: &Drive| -> Vec<String> {
        let t = d.app().c.d.doc.truth_ref();
        t.states.iter().map(|s| s.name.clone()).collect()
    };
    assert_eq!(
        names(&d),
        ["State 1", "State 2"],
        "{}",
        d.app().test_state()
    );
    assert!(
        d.shown("Row 1 ▶ State 2"),
        "the row is not on the table: {:?}",
        d.labels()
    );
    d.type_cell("7.25");
    let gap = |d: &Drive, st: Option<&str>| {
        use lensbench_gui_model::state_table::McRead;
        d.app().c.d.doc.mc_doc().air(&id, st)
    };
    assert_eq!(gap(&d, Some("State 2")), Some(7.25));
    assert_ne!(gap(&d, Some("State 1")), Some(7.25));
    assert_eq!(gap(&d, Some("State 1")), gap(&d, None));
    d.press_where("the mark again", air);
    assert_eq!(names(&d).len(), 2);
    assert!(!d.shown("Row 2 ▶ State 2"));
    for _ in 0..4 {
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
    }
    assert!(
        d.app().c.d.doc.truth_ref().states.is_empty(),
        "{:?}",
        names(&d)
    );
}

/// システムの値の印: 開口の値の印で行が足され、状態の列の値を変えても基本の値は変わらない
#[test]
fn flow_state_mark_system() {
    let mut d = Drive::quiet("state mark, system", open(P6));
    let has = |d: &Drive| {
        let p = &d.app().c.d.p.states.pinned;
        p.contains(&lensbench_gui_model::state_table::Item::Sys(
            lensbench_gui_model::state_table::SysQ::ApValue,
        ))
    };
    assert!(!has(&d));
    let n = d.app().c.d.doc.truth_ref().states.len();
    let marks: Vec<String> = (d.labels().into_iter())
        .filter(|l| l.starts_with("Change per state: "))
        .collect();
    let name = lensbench_gui_model::state_table::SysQ::ApValue.label();
    d.press(&format!("Change per state: {name}"));
    assert!(has(&d), "{marks:?}");
    assert_eq!(d.app().c.d.doc.truth_ref().states.len(), n);
    assert_eq!(d.app().test_state()["status_error"], false);
}

/// 視野・波長の表、横に並べたレンズデータの表の右クリックから「状態ごとに変える」を選んで打つと、今の状態だけの値に
/// なる（右クリックした表がキーを受けたまま残って、基本の値を書き換えない）。続けて打っても同じ
#[test]
fn flow_state_from_cell_menu_then_type() {
    let base = |d: &Drive| {
        let v = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
        let base = [&v["fields"]["points"], &v["wavelengths"], &v["blocks"]].map(Value::clone);
        (base, v["states"].to_string())
    };
    for (split, cell) in [
        (false, "Row 2 x [°]"),
        (true, "Row 2 y [°]"),
        (false, "Row 1 Wavelengths [µm]"),
        (true, "Row 1 Wavelengths [µm]"),
        (true, "Surface 2 Radius"),
    ] {
        let mut d = Drive::quiet("state from a cell menu", open("tests/refs/A0/system.zmx"));
        if split {
            d.press("Split the tables in two");
        }
        let (was, _) = base(&d);
        if cell.starts_with("Row 2") {
            // 低い画面では、視野の表の 2 行目は送るまで描かれない
            d.press("Go to Fields");
        }
        d.right_click(cell);
        d.press("Change per state");
        for x in ["0.625", "0.75"] {
            d.type_cell(x);
            let (now, states) = base(&d);
            assert_eq!(now, was, "{cell}: the base changed");
            assert!(states.contains(x), "{cell}: {x} is not in {states}");
            assert_eq!(d.app().test_state()["status_error"], false);
            // Enter は下の行へ移るので戻す
            d.h.key_press(egui::Key::ArrowUp);
            d.settle();
        }
    }
}

/// 要素の最後の面の厚みを「状態ごとに変える」と、要素の後の空気の行になり、値を打った状態に切り替えても系が組める
#[test]
fn flow_state_of_the_last_thickness() {
    let p17 = "examples/projects/P17_zoom_three_groups.json";
    let mut d = Drive::quiet("state of the last thickness", open(p17));
    let base = d.app().c.d.sys.ld_rows[3].t;
    d.right_click("Surface 3 Thickness");
    d.press("Change per state");
    assert_eq!(
        d.app().c.d.p.states.pinned,
        [lensbench_gui_model::state_table::Item::Air("G1".into())]
    );
    d.press_where("row 1 of tele", |l| l == "Row 1 tele");
    d.type_cell("3.25");
    assert_eq!(d.app().c.d.sys.ld_rows[3].t, base, "the base changed");
    d.h.state_mut()
        .c
        .d
        .p
        .states
        .pending
        .push(lensbench_gui_model::state_table::McEdit::Current(Some(
            "tele".into(),
        )));
    d.h.state_mut().c.apply_mc_edits();
    d.settle();
    let st = d.app().test_state();
    assert_eq!(st["status_error"], false, "{}", st["status"]);
    // 状態 tele は、後の群を 5 mm 動かす
    let t = d.app().c.d.sys.ld_rows[3].t;
    assert!((t - 8.25).abs() < 1e-9, "{t}");
}

/// 「+ 行」: OFF の要素は面の数が分からないので、面の値を出さずに案内を出す。ON の状態に切り替えると面ごとの値を足せる
/// （前は番号を打てて、要素に無い面・最後の面の厚みの行で系が組めなくなった）
#[test]
fn flow_add_row_of_an_off_element() {
    use lensbench_gui_model::state_table::{Item, McEdit, Val};
    let p17 = "examples/projects/P17_zoom_three_groups.json";
    let mut d = Drive::quiet("rows of an off element", open(p17));
    let off = McEdit::Set(Item::On("G1".into()), Some("wide".into()), Val::Bool(false));
    d.press_role("States", egui::accesskit::Role::Tab);
    for (state, on) in [("wide", false), ("tele", true)] {
        let c = &mut d.h.state_mut().c;
        let cur = McEdit::Current(Some(state.into()));
        c.d.p.states.pending.extend([off.clone(), cur]);
        assert!(c.apply_mc_edits());
        d.settle();
        d.press("+ Row");
        d.press("G1 Custom lens");
        d.expect("Gap after", "the values of the element");
        // ラベルの字は読み上げの値にある
        let why = "The current system does not have this element";
        let told =
            (d.h.query_all(by().predicate(|n| n.value().is_some_and(|v| v.starts_with(why)))))
                .next()
                .is_some();
        assert_eq!(told, !on, "{state}");
        assert_eq!(d.shown("Surface 1  (r 62)"), on, "{state}");
        assert_eq!(d.shown("Surface 2  (r -62)"), on, "{state}");
        assert!(!d.shown("thickness"), "{state}");
        d.h.key_press(egui::Key::Escape);
        d.settle();
    }
}

/// プリズムは面の値を書けないので、「+ 行」の欄に面を出さず、「今の系に無い」の案内も出さない
#[test]
fn flow_add_row_of_a_prism() {
    let p25 = "examples/projects/P25_delay_line.json";
    let mut d = Drive::quiet("rows of a prism", open(p25));
    d.press_role("States", egui::accesskit::Role::Tab);
    d.press("+ Row");
    let c = &d.app().c;
    let elems = lensbench_gui_model::state_table::add::elem_rows(&*c.d.doc.mc_doc(), &|_| None);
    let name = elems.into_iter().find(|e| e.0 == "V1").unwrap().1;
    d.press(&name);
    // 後ろの間隔の行は、もう表にある（見本の状態が値を持つ）
    d.expect("ON / OFF", "the values of the prism");
    assert!(!d.shown("Surface 1") && !d.shown("Coordinate break 1"));
    let why = "The current system does not have this element";
    let told = by().predicate(|n| n.value().is_some_and(|v| v.starts_with(why)));
    assert!(d.h.query_all(told).next().is_none());
}

/// 値を打ちかけたまま別の表のセルを押すと、打ちかけの値は元のセルに確定し、次に打つ値は押したセルに入る
/// （視野・波長・並べたレンズデータと状態の表の、どの向きでも）
#[test]
fn flow_type_after_clicking_another_table() {
    let cells = [
        "Row 2 x [°]",
        "Row 1 Wavelengths [µm]",
        "Surface 2 Radius",
        "Row 3 ▶ State 2",
    ];
    // 4 つのセルの今の値（視野・波長は今の状態の値。状態の行は視野 3 の y）
    let vals = |d: &Drive| {
        let v = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
        let sys = &v["states"][1]["system"];
        let pts = &sys["fields"]["points"];
        let w = sys.get("wavelengths").unwrap_or(&v["wavelengths"]);
        [
            pts[1][0].clone(),
            w[0]["um"].clone(),
            v["blocks"][0]["source"]["surfaces"][1]["radius"].clone(),
            pts[2][1].clone(),
        ]
    };
    // 右の列は表の幅で切れているので、見えている左の端を押す
    let press = |d: &mut Drive, l: &str| {
        let mut r = d.find(l, None);
        // 割った表の右に隠れた列は、横に送って出す
        if l.contains('▶') {
            let right = d.find("Open Tables in a separate window", None).right();
            if r.right() > right {
                d.wheel(
                    egui::pos2(right - 60.0, r.center().y),
                    egui::vec2(right - r.right() - 40.0, 0.0),
                );
                r = d.find(l, None);
            }
        }
        d.click_at(r.left_center() + egui::vec2(12.0, 0.0));
    };
    for (i, a) in cells.iter().enumerate() {
        for (k, b) in cells.iter().enumerate().filter(|x| x.0 != i) {
            // レンズデータの面を選ぶと、プロパティは面の詳細に替わる（視野・波長の表は無い）
            if i == 2 && k < 2 {
                continue;
            }
            let mut d = Drive::quiet("type in another table", open("tests/refs/A0/system.zmx"));
            d.press("Split the tables in two");
            // 行は先に全部作る（確定で上に行が増えると、押したセルの番号が変わる）
            for c in ["Row 1 Wavelengths [µm]", "Row 2 x [°]", "Row 3 y [°]"] {
                d.right_click(c);
                d.press("Change per state");
            }
            d.type_cell("19");
            press(&mut d, a);
            let was = vals(&d);
            d.h.event(egui::Event::Text("0.61".into()));
            d.h.run_steps(2);
            press(&mut d, b);
            let mid = vals(&d);
            d.type_cell("0.73");
            let now = vals(&d);
            for c in 0..4 {
                assert_eq!(
                    was[c] != mid[c],
                    c == i,
                    "{a} -> {b}: commit, cell {c}: {mid:?}"
                );
                assert_eq!(
                    mid[c] != now[c],
                    c == k,
                    "{a} -> {b}: typed, cell {c}: {now:?}"
                );
            }
        }
    }
}

/// 境を引いて変えた列の幅は好みに残り、列を隠して並べ直しても同じ幅。引いていない列は覚えない
#[test]
fn flow_lens_data_column_width() {
    let mut d = Drive::quiet(
        "column width",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    d.go_to(crate::layout::Area::Table);
    let cell = |d: &Drive| d.h.get_by_label("Surface 1 Radius").rect();
    let widths = |d: &Drive| d.app().c.s.lens_table.widths.clone();
    assert!(widths(&d).is_empty());
    let was = cell(&d);
    // 見出しの高さで、曲率半径の列の右の境
    let y = d.h.get_by_label("Surface 0 Radius").rect().center().y;
    let p = egui::pos2(was.right() + 4.0, y);
    d.drag(p, p + egui::vec2(60.0, 0.0));
    let now = cell(&d).width();
    assert!(now > was.width() + 30.0, "{} -> {now}", was.width());
    let kept = widths(&d);
    assert_eq!(kept.keys().collect::<Vec<_>>(), ["r"]);
    assert!((kept["r"] - now).abs() < 1.0, "{kept:?} {now}");
    d.h.state_mut().c.s.lens_table.hide = vec!["coating".into()];
    d.settle();
    assert!((cell(&d).width() - now).abs() < 1.0);
    assert_eq!(widths(&d), kept);
    d.press("More lens data actions");
    d.press("Reset column widths");
    assert!(widths(&d).is_empty());
    assert!((cell(&d).width() - was.width()).abs() < 1.0);
}

/// 断られた複製の後で面を消しても、今のセルは消した所のまま（断った複製の先へ飛ばない）
#[test]
fn flow_lens_data_refused_duplicate() {
    let mut d = Drive::quiet("refused duplicate", Args::default());
    d.press("+ Add a surface");
    for _ in 0..5 {
        d.press("+ Surface");
    }
    let rows = |d: &Drive| d.app().c.d.sys.ld_rows.len();
    let n = rows(&d);
    d.press("Surface 1 Radius");
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
    d.settle();
    assert_eq!(rows(&d), n, "the leading stop was duplicated");
    assert_eq!(d.app().test_state()["status_error"], true);
    for _ in 0..4 {
        d.h.key_press(egui::Key::ArrowDown);
        d.settle();
    }
    let cur = d.app().c.d.p.ld.cur;
    assert_eq!(cur.map(|c| c.0), Some(5));
    d.h.key_press(egui::Key::Delete);
    d.settle();
    assert_eq!(rows(&d), n - 1);
    assert_eq!(d.app().c.d.p.ld.cur, cur);
}

/// マクロのソルブ: プロジェクトにマクロを置く → 厚さのセルの欄で種類「マクロ」とマクロを選んでソルブにする →
/// 系の設定でマクロの名前を変えると、ソルブの指す名前も変わる
#[test]
fn flow_macro_solve() {
    use lensbench_project::edit_spec::{Ref, SurfaceOp};
    let mut d = Drive::new("macro solve", open(P6));
    d.h.state_mut().c.d.doc.edit_truth(|p| {
        p.macros = vec![lensbench_core::zpl_solve::Macro::unparsed(
            "M1",
            "SOLVERETURN 3",
        )]
    });
    d.h.run_steps(2);
    d.press_where("the thickness of surface 2", |l| l == "Surface 2 Thickness");
    d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    d.settle();
    d.press_where("the kind of the solve", |l| l.starts_with("Kind: "));
    d.press("Macro");
    d.press("+ Make solve");
    let solve_of = |d: &Drive| -> Option<Ref> {
        d.app()
            .c
            .d
            .doc
            .picks()
            .iter()
            .flat_map(|p| p.ops().to_vec())
            .find_map(|o| match o {
                SurfaceOp::AddSolve(s) if s.kind.as_deref() == Some("macro_thick") => s.macro_ref,
                _ => None,
            })
    };
    assert_eq!(
        solve_of(&d),
        Some(Ref::Name("M1".into())),
        "{}",
        d.app().test_state()
    );
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
    // 半直径のマクロのソルブを置いて外す
    let semi = |d: &Drive| {
        d.app()
            .c
            .d
            .doc
            .picks()
            .iter()
            .flat_map(|p| p.ops().to_vec())
            .filter(|o| matches!(o, SurfaceOp::AddMacroSolve(m) if m.what == "semi"))
            .count()
    };
    // 半直径の列は表の右の方で隠れているので、厚さのセルから → で動く
    d.press_where("the thickness of surface 2", |l| l == "Surface 2 Thickness");
    for _ in 0..3 {
        d.h.key_press(egui::Key::ArrowRight);
        d.settle();
    }
    assert_eq!(d.app().c.d.p.ld.cur, Some((2, crate::lens_data::Col::Semi)));
    d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    d.settle();
    d.press("+ Make macro solve");
    assert_eq!(semi(&d), 1, "{}", d.app().test_state());
    d.expect(
        "Solve: macro M1",
        "the semi-diameter cell does not show the macro solve",
    );
    d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    d.settle();
    d.press("Remove");
    assert_eq!(semi(&d), 0, "{}", d.app().test_state());
    // 右の設定は選んだ面の詳細なので、システムの設定に戻す
    d.press("Back to the system properties");
    d.press("ZPL macros (1)");
    d.type_into("Macro name", 0, "FOCUS");
    assert_eq!(d.app().c.d.doc.truth_ref().macros[0].name, "FOCUS");
    assert_eq!(solve_of(&d), Some(Ref::Name("FOCUS".into())));
}

/// 複数の面を一度に: Shift+↑ で 3 行を選び（面 3 はクリア半径を変えられない行で、飛ばす）、クリア半径を打って Ctrl+Enter → 変えられる 2 面が同じ値になり、元に戻すは
/// 1 段で全部戻る。Ctrl+V の貼り付けも 1 段
#[test]
fn flow_lens_data_fill_selected_rows() {
    let mut d = Drive::new(
        "fill selected rows",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    let c0 = d.app().c.d.doc.mark_ref();
    let depth0 = d.app().c.undo_list(true).len();
    semi_cell(&mut d, 3);
    for _ in 0..2 {
        d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowUp);
        d.h.run_steps(1);
    }
    d.h.event(egui::Event::Text("4.5".into()));
    d.h.run_steps(2);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    d.settle();
    let rows = &d.app().c.d.sys.ld_rows;
    for j in 1..=2 {
        assert_eq!(rows[j].semi, 4.5, "surface {j}: {:?}", rows[j]);
        assert!(!rows[j].semi_auto, "surface {j}");
    }
    assert_eq!(
        d.app().c.undo_list(true).len(),
        depth0 + 1,
        "{:?}",
        d.app().c.undo_list(true)
    );
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(d.app().c.d.doc.is_at(&c0), "{}", d.app().test_state());
    // 1 つのセルに 1 つの値を貼ると、そのセルだけ（下の行には書かない。光線の切れない径）
    let semis =
        |d: &Drive| -> Vec<f64> { d.app().c.d.sys.ld_rows.iter().map(|r| r.semi).collect() };
    let mut want = semis(&d);
    want[2] = 9.0;
    semi_cell(&mut d, 2);
    d.h.event(egui::Event::Paste("9".into()));
    d.settle();
    assert_eq!(semis(&d), want);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    // 貼り付け（1 つの値を選んだ 3 行へ）も 1 段
    semi_cell(&mut d, 3);
    for _ in 0..2 {
        d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowUp);
        d.h.run_steps(1);
    }
    d.h.event(egui::Event::Paste("6".into()));
    d.settle();
    let rows = &d.app().c.d.sys.ld_rows;
    for j in 1..=2 {
        assert_eq!(rows[j].semi, 6.0, "surface {j}: {:?}", rows[j]);
    }
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(d.app().c.d.doc.is_at(&c0), "{}", d.app().test_state());
}

/// 面 j のクリア半径の升を今のセルにする（厚さの升を押して → で。右の列は押す前に横に送られないことがある）
fn semi_cell(d: &mut Drive, j: usize) {
    let t = format!("Surface {j} Thickness");
    d.press_where("a thickness cell", move |l| l == t);
    while d
        .app()
        .c
        .d
        .p
        .ld
        .cur
        .is_some_and(|c| c.1 != lens_data::Col::Semi)
    {
        d.h.key_press(egui::Key::ArrowRight);
        d.h.run_steps(1);
    }
    assert_eq!(d.app().c.d.p.ld.cur, Some((j, lens_data::Col::Semi)));
}

/// レンズデータの物体面・像面の行: 物体面の厚さ（物体距離）・材料（物体空間の媒質）と像面の曲率半径を表で打つ →
/// プロジェクトの object_distance・object・image に入り、保存して開き直しても残る
#[test]
fn flow_lens_data_object_image() {
    let mut d = Drive::quiet(
        "object and image rows",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    let img = d.app().c.d.sys.ld_rows.len() - 1;
    assert!(d.app().c.d.sys.ld_rows[0].t.is_infinite());
    d.press_where("the thickness of the object", |l| {
        l == "Surface 0 Thickness"
    });
    d.type_cell("250");
    assert_eq!(d.app().c.d.doc.truth_ref().object_distance, Some(250.0));
    assert_eq!(d.app().c.d.sys.ld_rows[0].t, 250.0);
    // 厚さの升から → で材料の升へ（キーボードだけで）
    d.h.key_press(egui::Key::ArrowRight);
    d.h.run_steps(2);
    d.type_cell("1.333,55.8");
    assert!(
        d.app().c.d.doc.truth_ref().object.is_some(),
        "{}",
        d.app().test_state()
    );
    // 材料の升から ↓ で像面の行、← で曲率半径の升へ（像面の行は画面の下で、表は見える行だけを描く）
    for _ in 0..img {
        d.h.key_press(egui::Key::ArrowDown);
        d.h.run_steps(1);
    }
    for _ in 0..2 {
        d.h.key_press(egui::Key::ArrowLeft);
        d.h.run_steps(1);
    }
    assert_eq!(d.app().c.d.p.ld.cur, Some((img, lens_data::Col::R)));
    d.type_cell("-120");
    let c = &d.app().c;
    assert_eq!(c.d.sys.ld_rows[img].r, -120.0, "{}", d.app().test_state());
    assert!(
        c.d.sys.ld_rows[0].material.starts_with("1.333"),
        "{:?}",
        c.d.sys.ld_rows[0]
    );
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
    // 無限遠に戻せる（↑ で物体面の行、→ で厚さの升へ）
    for _ in 0..img {
        d.h.key_press(egui::Key::ArrowUp);
        d.h.run_steps(1);
    }
    d.h.key_press(egui::Key::ArrowRight);
    d.h.run_steps(1);
    assert_eq!(d.app().c.d.p.ld.cur, Some((0, lens_data::Col::T)));
    d.type_cell("Infinity");
    assert_eq!(d.app().c.d.doc.truth_ref().object_distance, None);
    assert!(d.app().c.d.sys.ld_rows[0].t.is_infinite());
    d.type_cell("250");
    // 保存して開き直す
    let p = d.h.state_mut().c.d.doc.project();
    assert!(p["image"].is_object() && p["object"].is_object(), "{p}");
    let dir = std::env::temp_dir().join(format!("lensbench-endrows-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("p5.json");
    lensbench_core::vfs::write(&f, p.to_string()).unwrap();
    drop(d);
    let mut a = open("examples/projects/P5_triplet_blocks.json");
    a.open = Some(f);
    // 開き直しは行の値を見るだけなので解析を回さない（物体を水中 250 mm にした系は MTF の自動の点数が GUI の上限まで増える）
    let d = Drive::idle("object and image rows (reopened)", a);
    let rows = &d.app().c.d.sys.ld_rows;
    assert_eq!(rows[0].t, 250.0);
    assert!(rows[0].material.starts_with("1.333"), "{:?}", rows[0]);
    assert_eq!(rows[rows.len() - 1].r, -120.0);
}

/// 動かす量の範囲: 見本 P6 に範囲（群 front の移動は −0.3〜0.5）を書いたプロジェクトを開く → マルチコンフィグの表を出す →
/// 表が文書の範囲を受け取り、状態 near の移動（−0.4）のセルが範囲の外になる
#[test]
fn flow_multi_config_out_of_range() {
    let r = root();
    let text = std::fs::read_to_string(r.join(P6))
        .unwrap()
        // JSON の文字列に埋めるので / 区切りに（Windows の \ は JSON の誤ったエスケープになる）
        .replace(
            "../../tests/",
            &format!("{}/", r.join("tests").display()).replace('\\', "/"),
        );
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["ranges"] = serde_json::json!([{ "value": "front.shift", "min": -0.3, "max": 0.5 }]);
    let f = std::env::temp_dir().join(format!("lb_ranges_flow_{}.json", std::process::id()));
    std::fs::write(&f, v.to_string()).unwrap();
    let mut d = Drive::new(
        "multi-config out of range",
        Args {
            open: Some(f.clone()),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            ..Args::default()
        },
    );
    let _ = std::fs::remove_file(&f);
    d.press_role("States", egui::accesskit::Role::Tab);
    d.settle();
    let ranges = d.app().c.d.doc.ranges().to_vec();
    assert_eq!(ranges.len(), 1, "{}", d.app().test_state());
    let t = d.app().c.d.doc.truth_ref();
    let near = t.states.iter().find(|s| s.name == "near").expect("near");
    let shift = near.set["front"]["shift"].as_f64().expect("near shift");
    assert!(!ranges[0].contains(shift), "{shift}");
    d.expect("Row 1 near", "the multi-config table is not shown");
}

/// カタログの品の一覧: 行を押す → ↓・PageDown・End・Home で選択が動き、選んだ行が見える所へスクロールする。
/// 検索の欄に打っている間は ↓ を取らない。既定の並びの狭いカタログのパネルでも行が見える
#[test]
fn flow_catalog_list_keys() {
    let mut d = Drive::quiet("catalog list keys", open(P6));
    let rows = (0..300)
        .map(|k| lensbench_gui_model::catalog::LensRow {
            vendor: "Acme".into(),
            part: format!("P-{k:03}"),
            efl: 10.0 + k as f64,
            diameter: 25.4,
            thickness: 3.0,
            pieces: 1,
            ..Default::default()
        })
        .collect();
    // 部品の一覧は最初に出したときに読まれるので、出してから差し替える
    d.go_to(crate::layout::Area::Structure);
    d.settle();
    d.h.state_mut().c.browser.list.set_lenses(rows);
    d.settle();
    let sel = |d: &Drive| d.app().c.browser.list.parts.sel;
    // 列が広く横にはみ出すので、行の左の端を押す
    let r = d.find("Acme P-002", Some(egui::accesskit::Role::Row));
    d.click_at(egui::pos2(r.left() + 30.0, r.center().y));
    assert_eq!(sel(&d), Some(2), "[catalog list keys] click");
    let key = |d: &mut Drive, k: egui::Key| {
        d.h.key_press(k);
        d.settle();
    };
    key(&mut d, egui::Key::ArrowDown);
    assert_eq!(sel(&d), Some(3), "[catalog list keys] ↓");
    key(&mut d, egui::Key::ArrowUp);
    assert_eq!(sel(&d), Some(2), "[catalog list keys] ↑");
    key(&mut d, egui::Key::PageDown);
    let p = sel(&d).unwrap();
    assert!(p > 3, "[catalog list keys] PageDown moved only to {p}");
    d.expect(
        &format!("Acme P-{p:03}"),
        "PageDown scrolls to the selected row",
    );
    key(&mut d, egui::Key::End);
    assert_eq!(sel(&d), Some(299), "[catalog list keys] End");
    d.expect("Acme P-299", "End scrolls to the last row");
    key(&mut d, egui::Key::Home);
    assert_eq!(sel(&d), Some(0), "[catalog list keys] Home");
    d.expect("Acme P-000", "Home scrolls to the first row");
    // 検索の欄を押した後は欄のキー（表は選択を動かさない）
    let r = d.find(
        "Part, vendor, glass",
        Some(egui::accesskit::Role::TextInput),
    );
    d.click_at(r.center());
    key(&mut d, egui::Key::ArrowDown);
    assert_eq!(
        sel(&d),
        Some(0),
        "[catalog list keys] ↓ in the search field"
    );
}

/// 面の欄の開口: 中心をずらした穴のある円形の開口（自前のレンズの前の面）で最小半径を打つ → 穴のずれ（hole_dy）が残る。穴のずれの欄も打てる
#[test]
fn flow_surface_aperture_hole() {
    let v = serde_json::json!({
        "format": "lensbench-project", "format_version": 2, "name": "holed lens",
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "stop", "semi": 2},
            {"type": "air", "t": 50},
            {"type": "lens", "source": {"surfaces": [
                {"radius": 100, "semi": 12.7, "t": 4, "medium": "N-BK7",
                    "aperture": {"type": "circular", "min": 1.5, "max": 12.7, "hole_dy": 7}},
                {"radius": -100, "semi": 12.7}]}},
            {"type": "air", "t": 90}
        ]
    });
    let dir = std::env::temp_dir().join(format!("lb-flow-hole-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("hole.json");
    lensbench_core::vfs::write(&f, v.to_string()).unwrap();
    let mut a = open(P6);
    a.open = Some(f);
    let mut d = Drive::new("surface aperture hole", a);
    let ap = |d: &Drive| {
        let t = serde_json::to_value(&d.app().c.d.doc.truth_ref().blocks).unwrap();
        // 面の欄で変えた値は要素の面の上書き（surface_edits）に入る
        t[2]["surface_edits"]
            .as_array()
            .and_then(|v| v.iter().find(|e| e["surface"] == 0))
            .map_or_else(
                || t[2]["source"]["surfaces"][0]["aperture"].clone(),
                |e| e["set"]["aperture"].clone(),
            )
    };
    d.press_where("the thickness of surface 2", |l| l == "Surface 2 Thickness");
    d.type_into("Min radius", 0, "2");
    d.settle();
    let a1 = ap(&d);
    assert_eq!(
        a1["min"],
        2.0,
        "[surface aperture hole] {a1} {}",
        d.app().test_state()
    );
    assert_eq!(a1["hole_dy"], 7.0, "[surface aperture hole] {a1}");
    d.type_into("Hole decenter y", 0, "5");
    d.settle();
    let a2 = ap(&d);
    assert_eq!(a2["hole_dy"], 5.0, "[surface aperture hole] {a2}");
    assert_eq!(a2["min"], 2.0, "[surface aperture hole] {a2}");
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
}

/// 面の欄の光学濃度: 自前のレンズの前の面に「r OD; …」を打つ → 面の density の表になる（誤りなく組み直す）。空にすると外れる。
/// 組でない値は誤りを出して変えない
#[test]
fn flow_surface_density() {
    let v = serde_json::json!({
        "format": "lensbench-project", "format_version": 2, "name": "density plate",
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "stop", "semi": 2},
            {"type": "air", "t": 5},
            {"type": "lens", "source": {"surfaces": [
                {"semi": 12.5, "t": 1, "medium": "N-BK7"},
                {"semi": 12.5}]}},
            {"type": "air", "t": 10}
        ]
    });
    let dir = std::env::temp_dir().join(format!("lb-flow-density-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("density.json");
    lensbench_core::vfs::write(&f, v.to_string()).unwrap();
    let mut a = open(P6);
    a.open = Some(f);
    let mut d = Drive::quiet("surface density", a);
    let density = |d: &Drive| {
        // 自前のレンズの面の値は要素の面の上書き（surface_edits）に入る
        let t = serde_json::to_value(&d.app().c.d.doc.truth_ref().blocks).unwrap();
        t[2]["surface_edits"]
            .as_array()
            .and_then(|v| v.iter().rev().find(|e| e["surface"] == 0))
            .map_or_else(
                || t[2]["source"]["surfaces"][0]["density"].clone(),
                |e| e["set"]["density"].clone(),
            )
    };
    const NAME: &str = "Optical density (r mm OD; …)";
    d.press_where("the thickness of surface 2", |l| l == "Surface 2 Thickness");
    d.type_into(NAME, 0, "0 1; 5 0.5");
    let got = density(&d);
    assert_eq!(
        got,
        serde_json::json!([[0.0, 1.0], [5.0, 0.5]]),
        "[surface density] {got} {}",
        d.app().test_state()
    );
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
    // 組でない値は誤り（表は変わらない）
    d.type_into(NAME, 0, "0 1 2");
    assert_eq!(density(&d), serde_json::json!([[0.0, 1.0], [5.0, 0.5]]));
    assert_eq!(
        d.app().test_state()["status_error"],
        true,
        "{}",
        d.app().test_state()
    );
    // 空にすると外れる
    d.type_into(NAME, 0, "");
    assert!(density(&d).is_null(), "[surface density] {}", density(&d));
}

/// レンズデータの「ブロック」の見せ方: 1 行にたたみ、▶ でその場で開く。たたんだ行の Ctrl+D は要素の写し、Delete は要素を
/// 外す（どちらも元に戻すは 1 段）。木の「面を見る」はたたんだままその行を選ぶ
#[test]
fn flow_lens_data_blocks() {
    let mut d = Drive::quiet(
        "lens data blocks",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    let ids = d.app().c.d.doc.view().ids();
    let id = ids[0].clone();
    let surfs = (d.app().c.d.sys.ld_blocks.iter())
        .find(|b| b.name == id)
        .expect("the first element is a block")
        .surfs
        .clone();
    let (first, last) = (surfs[0], surfs[surfs.len() - 1]);
    let radius = format!("Surface {first} Radius");
    d.expect(&radius, "all surfaces");
    d.press_role("Blocks", egui::accesskit::Role::Button);
    assert!(!d.shown(&radius), "the block is not folded");
    d.press(&format!("▶ {id}"));
    assert!(d.shown(&radius), "the block did not open in place");
    d.press(&format!("▼ {id}"));
    assert!(!d.shown(&radius));
    let count = |d: &Drive| d.app().c.d.doc.view().len();
    let n = count(&d);
    let undo = |d: &mut Drive| {
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
    };
    let gap = format!("Surface {last} Thickness");
    d.press(&gap);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
    d.settle();
    assert_eq!(count(&d), n + 1, "{}", d.app().test_state());
    undo(&mut d);
    assert_eq!(d.app().c.d.doc.view().ids(), ids);
    d.press(&gap);
    d.h.key_press(egui::Key::Delete);
    d.settle();
    assert!(!d.app().c.d.doc.view().ids().contains(&id));
    undo(&mut d);
    assert_eq!(d.app().c.d.doc.view().ids(), ids);
}

/// たたんだ「ブロック」の見せ方への貼り付け: 見出しつきの表の全部は、たたんだ中の面も自分の面に当てる（直す前は見えている
/// 行に上から当て、玉の値が像面に入った）。たたんだ行にかかる行の並びは、値がずれるので何も書かずに理由を出す
#[test]
fn flow_lens_data_paste_over_folded_blocks() {
    let mut d = Drive::quiet(
        "paste over folded blocks",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    let rows = |d: &Drive| d.app().c.d.sys.ld_rows.clone();
    let radii = |d: &Drive| rows(d).iter().map(|r| r.r).collect::<Vec<_>>();
    let first = d.app().c.d.sys.ld_blocks[0].surfs.clone();
    let (a, b) = (first[0], first[first.len() - 1]);
    let copy = |d: &mut Drive| {
        d.h.event(egui::Event::Copy);
        d.h.step();
        let out = &d.h.output().platform_output.commands;
        let text = out.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        });
        text.expect("nothing copied")
    };
    let copy_all = |d: &mut Drive| {
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        d.h.run_steps(2);
        copy(d)
    };
    let paste = |d: &mut Drive, t: &str| {
        d.h.event(egui::Event::Paste(t.into()));
        d.settle();
    };
    d.press(&format!("Surface {a} Radius"));
    let whole = copy_all(&mut d);
    assert_eq!(whole.lines().count(), rows(&d).len() + 1);
    let part = format!("{}\n{}", rows(&d)[a].r, rows(&d)[b].r);
    d.press_role("Blocks", egui::accesskit::Role::Button);
    let doc = |d: &Drive| serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
    let (was, r0) = (doc(&d), radii(&d));
    d.press(&format!("Surface {b} Thickness"));
    // 同じ値なので何も変わらない
    paste(&mut d, &whole);
    assert_eq!(radii(&d), r0, "{}", d.app().test_state());
    assert_eq!(doc(&d), was);
    // たたんでいても、写すのは全部の面
    assert_eq!(copy_all(&mut d), whole);
    // 玉の両面の曲率半径を変えた表は、たたんだまま両面に入る（元に戻すは 1 段）
    let mut lines: Vec<String> = whole.lines().map(String::from).collect();
    for j in [a, b] {
        let mut c: Vec<&str> = lines[j + 1].split('\t').collect();
        c[2] = "77";
        lines[j + 1] = c.join("\t");
    }
    paste(&mut d, &lines.join("\n"));
    let mut want = r0.clone();
    (want[a], want[b]) = (77.0, 77.0);
    assert_eq!(radii(&d), want, "{}", d.app().test_state());
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!((radii(&d), doc(&d)), (r0, was.clone()));
    // 見出しの無い 2 行を、たたんだ行から
    d.press(&format!("Surface {b} Thickness"));
    paste(&mut d, &part);
    assert_eq!(doc(&d), was, "{}", d.app().test_state());
    assert_eq!(d.app().test_state()["status_error"], true);
    // 1 つの値は、たたんだ行の後の間隔に入る
    paste(&mut d, "3.25");
    assert_eq!(rows(&d)[b].t, 3.25, "{}", d.app().test_state());
}

/// レンズデータの帯: 「列」で隠した列は表から消え、好みに残る。「+ 面」は選んだ面の後ろに足し、Ctrl+D はその写し
#[test]
fn flow_lens_data_bar() {
    let mut d = Drive::quiet("lens data bar", Args::default());
    d.press("+ Add a surface");
    let rows = |d: &Drive| d.app().c.d.sys.ld_rows.len();
    let n = rows(&d);
    assert!(d.shown("Surface 1 Conic"));
    d.press("Columns");
    // 同じ名前の見出しではなく欄のチェック
    d.press_role("Conic", egui::accesskit::Role::CheckBox);
    d.h.key_press(egui::Key::Escape);
    d.settle();
    assert!(!d.shown("Surface 1 Conic"));
    assert_eq!(d.app().c.s.lens_table.hide, ["k"]);
    assert!(d.shown("Columns (1 hidden)"));
    d.press("Surface 2 Radius");
    d.type_cell("40");
    d.press("Surface 2 Radius");
    d.press("+ Surface");
    assert_eq!(rows(&d), n + 1, "{}", d.app().test_state());
    d.press("Surface 2 Radius");
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
    d.settle();
    let r: Vec<f64> = d.app().c.d.sys.ld_rows.iter().map(|r| r.r).collect();
    assert_eq!((r.len(), r[2], r[3]), (n + 2, 40.0, 40.0), "{r:?}");
    assert_eq!(d.app().c.d.p.ld.cur.map(|c| c.0), Some(3));
    d.press("More lens data actions");
    d.expect("Export the selected surfaces…", "the more menu is empty");
}

/// 描画が遅れて eframe が画面を描かない回を挟んでも、字の入る所を OS に伝え続ける（外すと IME の変換が切れる）
#[test]
fn flow_ime_stays_linked_without_a_frame() {
    let mut d = Drive::quiet("ime_no_frame", open("tests/refs/A0/system.zmx"));
    // eframe が、頼んだ描画が来ないときにすることと同じ
    let no_frame = |d: &mut Drive| {
        let ctx = d.h.ctx.clone();
        let app = d.h.state_mut();
        let out = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            eframe::App::logic(app, ctx, &mut eframe::Frame::_new_kittest());
        });
        out.platform_output
    };
    assert!(no_frame(&mut d).ime.is_none(), "nothing to type into");
    d.press("Surface 1 Comment");
    for at in ["selected", "editing"] {
        let drawn = d.h.output().platform_output.ime;
        assert!(drawn.is_some(), "{at}");
        for _ in 0..2 {
            assert_eq!(no_frame(&mut d).ime, drawn, "{at}");
        }
        d.h.key_press(egui::Key::F2);
        d.settle();
    }
}

/// IME を ON にして、選んだだけのセルに打ち始める: 1 文字目から変換になり、入力欄が開く間に変換が切れない。数の
/// セルは全角の数字・記号を半角に直して読む
#[test]
fn flow_type_with_ime_from_the_first_character() {
    use egui::ImeEvent::{Commit, Preedit};
    let mut d = Drive::quiet("ime", open("tests/refs/A0/system.zmx"));
    let ime = |d: &mut Drive, cell: &str, evs: &[egui::ImeEvent]| {
        d.press(cell);
        // IME をつないだまま（egui が伝えなくなる・変換を打ち切らせると、OS の変換が切れる）
        let linked = |d: &Drive, at: &str| {
            let o = &d.h.output().platform_output.ime;
            let ok = o.as_ref().is_some_and(|o| !o.should_interrupt_composition);
            assert!(ok, "{cell}: {at}: {o:?}");
        };
        linked(d, "selected");
        for e in evs {
            d.h.event(egui::Event::Ime(e.clone()));
            for _ in 0..3 {
                d.h.step();
                linked(d, &format!("{e:?}"));
            }
        }
        d.h.key_press(egui::Key::Enter);
        d.settle();
        assert_eq!(d.app().test_state()["status_error"], false, "{cell}");
        serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap()
    };
    let pre = |t: &str| Preedit {
        text: t.into(),
        active_range_chars: None,
    };
    // 確定だけが届いても（全角の数字の直接入力など）同じ
    let num = [pre("ー"), pre("ー２０"), Commit("ー２０．５".into())];
    let v = ime(&mut d, "Surface 2 Radius", &num);
    let radius = |v: &serde_json::Value| v["blocks"][0]["source"]["surfaces"][1]["radius"].clone();
    assert_eq!(radius(&v), -20.5);
    let v = ime(&mut d, "Surface 2 Radius", &[Commit("ー２１".into())]);
    assert_eq!(radius(&v), -21.0);
    let v = ime(
        &mut d,
        "Surface 1 Comment",
        &[pre("に"), pre("にほん"), Commit("日本".into())],
    );
    assert!(
        v["blocks"][0].to_string().contains("\"日本\""),
        "{}",
        v["blocks"][0]
    );
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    d.press("Go to Fields");
    let v = ime(
        &mut d,
        "Row 2 y [°]",
        &[pre("１"), Commit("１２。５".into())],
    );
    assert_eq!(v["fields"]["points"][1][1], 12.5);
    // 「行を足す」の行（視野・波長）でも同じ
    for (section, text) in [("Fields", "１３"), ("Wavelengths", "０．６")] {
        d.press(&format!("Go to {section}"));
        d.press_near("New row", section);
        d.settle();
        d.h.event(egui::Event::Ime(Commit(text.into())));
        for _ in 0..3 {
            d.h.step();
        }
        d.h.key_press(egui::Key::Enter);
        d.settle();
    }
    let v = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
    let last = |v: &serde_json::Value| v.as_array().and_then(|a| a.last().cloned()).unwrap();
    assert_eq!(last(&v["fields"]["points"])[0], 13.0);
    assert_eq!(last(&v["wavelengths"])["um"], 0.6);
}

/// 打ち始めの字が抜けない・入れ替わらない: 書き換えに入るフレーム・入力欄を開いたフレームに、続きの字・IME の字・
/// Enter が何個届いても（描画の遅い機械、速く打ったとき）、届いた順に全部入る
#[test]
fn flow_type_faster_than_the_frames() {
    use egui::{Event, ImeEvent, Key};
    let ime = |s: &str| Event::Ime(ImeEvent::Commit(s.into()));
    let pre = |s: &str| {
        Event::Ime(ImeEvent::Preedit {
            text: s.into(),
            active_range_chars: None,
        })
    };
    let t = |s: &str| Event::Text(s.into());
    let key = |key: Key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    // フレームごとに届くもの
    let cases = [
        vec![vec![t("1")], vec![t("2")], vec![t(".")], vec![t("5")]],
        vec![vec![t("1"), t("2")], vec![t("."), t("5")]],
        vec![vec![t("1")], vec![t("2"), t("."), t("5")]],
        vec![vec![t("1"), t("2"), t("."), t("5")]],
        vec![vec![t("1"), t("2"), t("."), t("5"), key(Key::Enter)]],
        vec![vec![t("1")], vec![t("2"), t("."), t("5"), key(Key::Enter)]],
        vec![vec![t("1"), t("3"), key(Key::Backspace), t("2.5")]],
        vec![vec![ime("1"), t("2")], vec![t(".5")]],
        vec![vec![t("1"), ime("2")], vec![t(".5")]],
        vec![vec![t("1")], vec![ime("2"), t(".")], vec![t("5")]],
        vec![vec![
            pre("１"),
            pre(""),
            ime("１"),
            t("2"),
            ime("．"),
            t("5"),
        ]],
        vec![
            vec![pre("１"), pre("１２")],
            vec![pre("１２．"), pre("１２．５")],
            vec![pre(""), ime("１２．５")],
        ],
        // 表のキーの後に続けて打った字は、移った先のセルに
        vec![
            vec![key(Key::ArrowUp)],
            vec![key(Key::ArrowDown), t("1"), t("2.5")],
        ],
    ];
    let mut d = Drive::quiet("fast typing", open("tests/refs/A0/system.zmx"));
    for field in [false, true] {
        if field {
            d.h.state_mut().update(Msg::SystemSettings);
            d.settle();
            d.press("Go to Fields");
        }
        for (k, frames) in cases.iter().enumerate() {
            d.press(if field {
                "Row 2 y [°]"
            } else {
                "Surface 2 Radius"
            });
            for f in frames {
                // step は event で積んだものを 1 つずつのフレームに分けるので、入力に直に入れる
                d.h.input_mut().events.extend(f.iter().cloned());
                d.h.step();
                let linked = d.h.output().platform_output.ime.is_some();
                assert!(linked, "{field} {k}: the IME is cut off");
            }
            d.h.step();
            if !frames.concat().contains(&key(Key::Enter)) {
                d.h.key_press(Key::Enter);
            }
            d.settle();
            let v = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
            let got = if field {
                v["fields"]["points"][1][1].clone()
            } else {
                v["blocks"][0]["source"]["surfaces"][1]["radius"].clone()
            };
            assert_eq!(got, 12.5, "{field} {k}");
            // 次に同じ値を打っても変わったと分かるように戻す
            d.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
            d.settle();
        }
    }
}

/// 打ってすぐ別のセルを押しても、打った字で決まる（入力欄が字を受ける前にフォーカスが外れても、元の値を消さない）。
/// 打った字とクリックが 1 フレームに重なっても（wait 0）、字は元のセルに入り、押したセルでは書き換えが始まらない
#[test]
fn flow_type_then_click_away_at_once() {
    use egui::{Event, ImeEvent};
    let mut d = Drive::quiet("click away", open("tests/refs/A0/system.zmx"));
    for (cell, away) in [
        ("Surface 2 Radius", "Surface 3 Radius"),
        ("Row 2 y [°]", "Row 3 y [°]"),
        ("Row 2 y [°]", "Surface 3 Radius"),
    ] {
        let field = cell.starts_with("Row");
        if field {
            d.h.state_mut().update(Msg::SystemSettings);
            d.settle();
            d.press("Go to Fields");
        }
        let cross = field && !away.starts_with("Row");
        if cross {
            // 欄と表が同じ画面に要る
            d.side_by_side();
        }
        d.find(away, None);
        for ev in [
            Event::Text("12.5".into()),
            Event::Ime(ImeEvent::Commit("１２．５".into())),
        ] {
            for (wait, split) in (0..12).map(|k| (k / 2, k % 2 == 1)) {
                if field && !d.shown(cell) {
                    // 面を押すと、プロパティは要素の欄に替わる
                    d.h.state_mut().update(Msg::SystemSettings);
                    d.settle();
                    d.press("Go to Fields");
                }
                d.press(cell);
                // 押したセルを見せるために送ることがあるので、外の位置はその後に見る
                let away_at = d.rects(&named(away, None))[0].center();
                d.h.input_mut().events.push(ev.clone());
                for _ in 0..wait {
                    d.h.step();
                }
                // 押すのと離すのが 1 フレームに届く・2 フレームに分かれる（split）
                for pressed in [true, false] {
                    d.h.input_mut().events.extend([
                        Event::PointerMoved(away_at),
                        Event::PointerButton {
                            pos: away_at,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ]);
                    if split || !pressed {
                        d.h.step();
                    }
                }
                d.settle();
                // 入力欄を開くフレームの中で押して離したときは、開いたまま残る
                if !cross && !d.shown(cell) {
                    assert_eq!((wait, split), (1, false), "{cell} {away} {ev:?}");
                    d.h.key_press(egui::Key::Enter);
                    d.settle();
                }
                let v = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
                let got = if field {
                    v["fields"]["points"][1][1].clone()
                } else {
                    v["blocks"][0]["source"]["surfaces"][1]["radius"].clone()
                };
                // 入力欄を開くフレームの中で面を押すと、欄ごと要素の欄に替わる。元の値のまま
                if (cross, wait, split) == (true, 1, false) {
                    assert_eq!(got, 14.0, "{ev:?}");
                    d.h.state_mut().update(Msg::SystemSettings);
                    d.settle();
                    d.h.key_press(egui::Key::Escape);
                    d.settle();
                    continue;
                }
                assert_eq!(got, 12.5, "{cell} {away} {ev:?} {wait} {split}");
                d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
                d.settle();
            }
        }
    }
}

/// レンズデータ: 面を足した・消した直後の字とほかのセルのクリックが 1 フレームに重なったら、ほかの面に入れず、入れなかったと知らせる
#[test]
fn flow_insert_type_and_click_at_once() {
    use egui::{Event, Key};
    let mut d = Drive::quiet("insert and click", open("tests/refs/A0/system.zmx"));
    let radii = |d: &Drive| {
        let v = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
        v["blocks"][2]["source"]["surfaces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["radius"].as_f64())
            .collect::<Vec<_>>()
    };
    let before = radii(&d);
    for (key, more) in [(Key::Insert, 1), (Key::Delete, 0)] {
        d.press("Surface 3 Radius");
        let at = d.rects(&named("Surface 2 Radius", None))[0].center();
        let ev = &mut d.h.input_mut().events;
        ev.extend([
            Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            },
            Event::Text("77".into()),
            Event::PointerMoved(at),
        ]);
        ev.extend([true, false].map(|pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }));
        d.settle();
        let got = radii(&d);
        assert_eq!(got.len() as i32, before.len() as i32 + more, "{key:?}");
        assert!(!got.contains(&Some(77.0)), "{key:?} {got:?}");
        let status = &d.app().c.d.status.text;
        assert!(status.contains("77 was not entered"), "{key:?} {status}");
    }
    assert_eq!(radii(&d), before);
}

/// レンズデータ: 半径のセルの欄（Shift+F10）からピックアップを作り、行を写して別の行に貼ると、数値と一緒にピックアップも付く
#[test]
fn flow_lens_data_copy_a_pickup() {
    let mut d = Drive::new("copy a pickup", open("tests/refs/A0/system.zmx"));
    d.press("Surface 3 Radius");
    d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    d.settle();
    d.press_role("Source surface", egui::accesskit::Role::TextInput);
    d.h.event(egui::Event::Text("1".into()));
    d.h.run_steps(2);
    d.press("+ Make pickup");
    d.settle();
    let rows = |d: &Drive| d.app().c.d.sys.ld_rows.clone();
    let link = |d: &Drive, j: usize| rows(d)[j].links.clone();
    let want = [("c".to_string(), "pickup 1".to_string())];
    assert_eq!(link(&d, 3), want, "{}", d.app().test_state());
    assert!((rows(&d)[3].r - rows(&d)[1].r).abs() < 1e-9);
    // 面の番号（帯の左端の下の列）を押して行の全部を写す。貼る所は、面の番号でも値のセルでも列はずれない
    let number = |d: &mut Drive, j: usize| {
        let (x, y) = (
            d.find("Blocks", Some(egui::accesskit::Role::Button)),
            d.find(&format!("Surface {j} Radius"), None),
        );
        d.click_at(egui::pos2(x.left() + 6.0, y.center().y));
    };
    number(&mut d, 3);
    d.h.event(egui::Event::Copy);
    d.h.step();
    let copied =
        d.h.output()
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t.clone()),
                _ => None,
            });
    let text = copied.expect("nothing copied");
    assert!(!text.contains("pickup"), "{text}");
    d.press("Surface 6 Thickness");
    d.h.event(egui::Event::Paste(text));
    d.settle();
    assert_eq!(link(&d, 6), want, "{}", d.app().test_state());
    assert_eq!(rows(&d)[6].material, rows(&d)[3].material);
    assert_eq!(d.app().test_state()["status_error"], false);
}

/// 厚みのセルを選んで Ctrl+C すると、行ではなくそのセルだけを写し、物体面の厚みに貼れる（直す前は行の全部を写し、厚みに
/// 種類の「STANDARD」が当たって断られ、物体面のクリア半径に厚みが入った）
#[test]
fn flow_lens_data_copy_one_cell() {
    let mut d = Drive::quiet("copy one cell", open("tests/refs/A0/system.zmx"));
    let rows = |d: &Drive| d.app().c.d.sys.ld_rows.clone();
    let copy = |d: &mut Drive| {
        d.h.event(egui::Event::Copy);
        d.h.step();
        let out = &d.h.output().platform_output.commands;
        let text = out.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        });
        text.expect("nothing copied")
    };
    let was = rows(&d);
    d.press("Surface 2 Thickness");
    let text = copy(&mut d);
    assert_eq!(text, lens_data::Col::T.edit_text(&was[2]));
    d.press("Surface 0 Thickness");
    d.h.event(egui::Event::Paste(text));
    d.settle();
    let now = rows(&d);
    assert_eq!(now[0].t, was[2].t, "{}", d.app().test_state());
    assert_eq!(
        (now[0].semi_auto, now[0].typ.clone()),
        (was[0].semi_auto, was[0].typ.clone())
    );
    assert_eq!(d.app().test_state()["status_error"], false);
    // ソルブで決まる厚みは、ソルブを置けない物体面には値だけ（物体距離が変わると、ソルブの厚みは変わる）
    let was = rows(&d);
    assert!(
        !was[7].link(lens_data::Col::T).is_empty(),
        "{:?}",
        was[7].links
    );
    d.press("Surface 7 Thickness");
    let text = copy(&mut d);
    d.press("Surface 0 Thickness");
    d.h.event(egui::Event::Paste(text));
    d.settle();
    let first = rows(&d)[0].clone();
    assert!(
        (first.t - was[7].t).abs() < 1e-9,
        "{}",
        d.app().test_state()
    );
    assert!(first.links.is_empty(), "{:?}", first.links);
    assert_eq!(d.app().test_state()["status_error"], false);
    // 平面の曲率半径も写せる
    d.press("Surface 0 Radius");
    let flat = copy(&mut d);
    d.press("Surface 1 Radius");
    d.h.event(egui::Event::Paste(flat));
    d.settle();
    assert!(rows(&d)[1].r.is_infinite(), "{}", d.app().test_state());
}

/// レンズデータの右クリックの欄: 中の字の欄を押しても閉じず、打ってピックアップを作れる。操作を選べば閉じる
#[test]
fn flow_lens_data_type_in_the_right_click_menu() {
    use egui::accesskit::Role;
    let mut d = Drive::new("type in the menu", open("tests/refs/A0/system.zmx"));
    d.right_click("Surface 3 Radius");
    d.press_role("Source surface", Role::TextInput);
    d.h.event(egui::Event::Text("1".into()));
    d.h.run_steps(2);
    d.press_role("Scale", Role::TextInput);
    d.h.event(egui::Event::Text("-1".into()));
    d.h.run_steps(2);
    d.press("+ Make pickup");
    d.settle();
    let rows = d.app().c.d.sys.ld_rows.clone();
    let want = [("c".to_string(), "pickup 1 scale=-1".to_string())];
    assert_eq!(rows[3].links, want, "{}", d.app().test_state());
    assert!((rows[3].r + rows[1].r).abs() < 1e-9);
    assert!(!d.shown("+ Make pickup"), "the menu stayed open");
    // 行の操作（貼り付け）でも閉じる
    d.right_click("Surface 3 Radius");
    d.press("Paste (overwrite, Ctrl+V)");
    assert!(!d.shown("+ Make pickup"), "the menu stayed open");
}

/// 状態の表の右クリックの欄: ピックアップの倍率を押して打てる
#[test]
fn flow_state_pickup_scale_in_the_right_click_menu() {
    use egui::accesskit::Role;
    let mut d = Drive::new("scale in the menu", open(P6));
    d.press_role("States", Role::Tab);
    d.right_click("Row 1 far");
    d.press("Pick up from");
    d.press("near");
    d.settle();
    let picks = |d: &Drive| serde_json::to_string(d.app().c.d.doc.truth_ref()).unwrap();
    assert!(!picks(&d).contains("2.5"), "{}", picks(&d));
    d.right_click("Row 1 far");
    d.type_into("Scale", 0, "2.5");
    d.settle();
    assert!(picks(&d).contains("2.5"), "{}", picks(&d));
}

/// 状態の表の右クリックの「下へ」「上へ」で行を動かせる（行を足せない表でも、順は変えられる）
#[test]
fn flow_state_row_moves_in_the_right_click_menu() {
    use egui::accesskit::Role;
    let mut d = Drive::quiet("move a state row", open(P6));
    d.press_role("States", Role::Tab);
    let doc = |d: &Drive| d.app().c.d.doc.gui_view().mc_order.clone();
    let was = doc(&d);
    d.right_click("Row 1 far");
    d.press("Move down");
    d.settle();
    assert_ne!(doc(&d), was, "the row did not move down");
    let down = doc(&d);
    d.right_click("Row 2 far");
    d.press("Move up");
    d.settle();
    let up = doc(&d);
    assert_eq!(
        (&up[0], &up[1]),
        (&down[1], &down[0]),
        "the row did not move back"
    );
}
