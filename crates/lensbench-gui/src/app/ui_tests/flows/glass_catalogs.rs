//! 文書のガラスカタログに無いガラスを、面の表と右の設定の欄に入れる

use super::*;

/// 文書 v を、同梱のカタログのほかに AAA・ZZZ のカタログ（同じ名前のガラスがある）を足して開く
fn open_with_glasses(name: &'static str, v: &Value) -> Drive {
    let dir = std::env::temp_dir().join(format!(
        "lb-flow-glass-{}-{}",
        std::process::id(),
        name.replace(' ', "-")
    ));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("plate.json");
    lensbench_core::vfs::write(&f, v.to_string()).unwrap();
    // 分散式 1（Schott）の定数だけのガラス: nd² = a0
    let agf = |c: &str, glasses: &[(&str, f64)]| {
        let mut t = format!("CC {c}\n");
        for (n, nd) in glasses {
            let a0 = nd * nd;
            t += &format!("NM {n} 1 0 {nd} 60 0 1\nCD {a0:.9E} 0 0 0 0 0\nLD 0.3 2.5\n");
        }
        lensbench_core::vfs::write(dir.join(format!("{c}.AGF")), t).unwrap();
    };
    // SCHOTT より名前の順が先のカタログに、文書で使っている N-BK7 と同じ名前のガラス
    agf("AAA", &[("DUP", 1.6), ("N-BK7", 1.9)]);
    agf("ZZZ", &[("DUP", 1.7)]);
    let mut a = open("examples/projects/P6_states_focus_group.json");
    a.open = Some(f);
    a.glass_dirs.push(dir.to_string_lossy().into_owned());
    let mut d = Drive::new(name, a);
    d.settle_rest();
    if !d.app().c.browser.loaded {
        d.h.state_mut().c.refresh_catalog();
    }
    d.settle_rest();
    d
}

/// 文書のガラスカタログ（SCHOTT）に無いガラスを平板に入れる: 手入力・候補・貼り付け・右の設定の欄のどれでも
/// `名前@カタログ` で入って組める。同じ名前が複数のカタログにあれば候補で選んだ方。文書のガラスカタログと、ほかの面の
/// ガラスは変わらない
#[test]
fn flow_glass_outside_the_catalogs_of_the_document() {
    let v = json!({
        "format": "lensbench-project", "format_version": 2, "name": "plate",
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 100, "semi": 12.7, "t": 4, "medium": "N-BK7"},
                {"radius": -100, "semi": 12.7}]}},
            {"type": "air", "t": 10},
            {"type": "lens", "id": "P1", "source": {"surfaces": [
                {"semi": 12.7, "t": 3, "medium": "N-LAK9"}, {"semi": 12.7}]}},
            {"type": "air", "t": 80}
        ]
    });
    let mut d = open_with_glasses("glass outside the catalogs", &v);
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.material == "N-LAK9")
        .unwrap();
    let l1 = d.block_of("L1");
    let start = d.app().c.d.doc.mark_ref();
    let check = |d: &mut Drive, how: &str, want: &str| {
        d.settle();
        d.settle_rest();
        let c = &d.app().c;
        let what = format!("{how}: {}", c.d.status.text);
        let p = c.d.doc.truth_ref();
        assert_eq!(p.glass_catalogs, ["SCHOTT"], "{what}");
        assert_eq!(
            d.block_of("P1")["source"]["surfaces"][0]["medium"],
            want,
            "{what}"
        );
        assert_eq!(c.d.sys.ld_rows[j].material, want, "{what}");
        assert_eq!(d.block_of("L1"), l1, "{what}");
        assert!(c.d.rows_current() && !c.d.status.error, "{what}");
        // 1 回の Ctrl+Z で戻る
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
        d.settle_rest();
        assert!(d.app().c.d.doc.is_at(&start), "{how}: undo");
    };
    let cell = |d: &mut Drive| {
        let c = format!("Surface {j} Material");
        d.press_where("the material cell", move |l| l == c);
    };
    for (typed, want) in [
        ("S-FSL5", "S-FSL5@OHARA"),
        ("s-fsl5@ohara", "S-FSL5@OHARA"),
        // 同じ名前が 2 つのカタログ: 一覧の先の方
        ("DUP", "DUP@AAA"),
        // 文書のカタログにあるガラスは名前だけ（同じ名前のほかのカタログのガラスにならない）
        ("N-BK7", "N-BK7"),
    ] {
        cell(&mut d);
        d.type_cell(typed);
        check(&mut d, &format!("typed {typed}"), want);
    }
    // 候補の 2 つ目を選ぶ
    for (typed, want) in [("DUP", "DUP@ZZZ"), ("N-BK7", "N-BK7@AAA")] {
        cell(&mut d);
        d.h.event(egui::Event::Text(typed.into()));
        d.h.run_steps(2);
        d.h.key_press(egui::Key::ArrowDown);
        d.h.run_steps(2);
        d.h.key_press(egui::Key::Enter);
        check(&mut d, &format!("chosen {typed}"), want);
    }
    for (text, want) in [
        ("S-FSL5", "S-FSL5@OHARA"),
        ("DUP@ZZZ", "DUP@ZZZ"),
        ("N-BK7@SCHOTT", "N-BK7"),
    ] {
        cell(&mut d);
        d.h.event(egui::Event::Paste(text.into()));
        check(&mut d, &format!("pasted {text}"), want);
    }
    d.select_element("P1");
    d.settle();
    d.type_into("Glass", 0, "S-FSL5");
    check(&mut d, "the glass field", "S-FSL5@OHARA");
    // 打ち終えて欄を離れる前に組んでも、「ガラスが見つかりません」にならない
    let field: Match =
        std::rc::Rc::new(|l: &str, r| l == "Glass" && r == egui::accesskit::Role::TextInput);
    let r = d.target("the glass field", field, |v| (!v.is_empty()).then_some(0));
    d.click_at(r.center());
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    d.h.run_steps(1);
    d.h.event(egui::Event::Text("DUP".into()));
    d.settle();
    d.settle_rest();
    let c = &d.app().c;
    assert!(
        c.d.missing_glass.is_none() && !c.d.status.error,
        "{}",
        c.d.status.text
    );
    // 続けて打つ字は、打った字の後に付く
    d.h.event(egui::Event::Text("@ZZZ".into()));
    d.h.run_steps(1);
    d.h.key_press(egui::Key::Enter);
    d.settle();
    d.settle_rest();
    let now = d.block_of("P1")["source"]["surfaces"][0]["medium"].clone();
    assert_eq!(now, "DUP@ZZZ", "{}", d.app().c.d.status.text);
    assert!(!d.app().c.d.status.error, "{}", d.app().c.d.status.text);
}

/// 状態の表の「ガラス」の行にも、文書のガラスカタログに無いガラスが名前だけで `名前@カタログ` で入り、その状態で組める。
/// どのカタログにも無い名前は断って、文書を変えない
#[test]
fn flow_glass_of_a_state_outside_the_catalogs_of_the_document() {
    let v = json!({
        "format": "lensbench-project", "format_version": 2, "name": "plate",
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "lens", "id": "P1", "source": {"surfaces": [
                {"radius": 100, "semi": 12.7, "t": 3, "medium": "N-LAK9"}, {"semi": 12.7}]}},
            {"type": "air", "t": 80}
        ],
        "states": [{"name": "A"}, {"name": "B"}]
    });
    let mut d = open_with_glasses("glass of a state", &v);
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.material == "N-LAK9")
        .unwrap();
    d.right_click(&format!("Surface {j} Material"));
    d.press("Change per state");
    let states = |d: &Drive| serde_json::to_value(&d.app().c.d.doc.truth_ref().states).unwrap();
    let block = d.block_of("P1");
    let cell = |d: &mut Drive| d.press_where("row 1 of B", |l| l == "Row 1 B" || l == "Row 1 ▶ B");
    for (typed, want) in [
        ("S-FSL5", "S-FSL5@OHARA"),
        ("DUP@ZZZ", "DUP@ZZZ"),
        ("n-bk7", "N-BK7"),
    ] {
        cell(&mut d);
        d.type_cell(typed);
        let now = states(&d);
        assert!(
            now[1].to_string().contains(&format!("\"{want}\"")),
            "{typed}: {now} {}",
            d.app().c.d.status.text
        );
        assert!(!now[0].to_string().contains(want), "{typed}: {now}");
        assert_eq!(d.block_of("P1"), block, "{typed}");
    }
    let was = states(&d);
    cell(&mut d);
    d.type_cell("NOSUCH");
    let c = &d.app().c;
    assert!(
        c.d.status.error
            && c.d
                .status
                .text
                .contains("Glass NOSUCH is not in the catalogs"),
        "{}",
        c.d.status.text
    );
    assert_eq!(states(&d), was);
    // その状態に切り替えて、カタログを付けたガラスで組める
    cell(&mut d);
    d.type_cell("S-FSL5");
    let now = states(&d);
    assert!(now[1].to_string().contains("S-FSL5@OHARA"), "{now}");
    let to = lensbench_gui_model::state_table::McEdit::Current(Some("B".into()));
    let c = &mut d.h.state_mut().c;
    c.d.p.states.pending.push(to);
    assert!(c.apply_mc_edits());
    d.settle();
    d.settle_rest();
    let c = &d.app().c;
    let got = &c.d.sys.ld_rows[j].material;
    assert_eq!(got, "S-FSL5@OHARA", "{}", d.app().test_state());
    assert!(!c.d.status.error, "{}", c.d.status.text);
}

/// 直接指定した材料を、要素の欄と面の詳細で 1 つの数ずつ直す: ほかの数は .zmx から来た全部の桁のまま、1 回の Ctrl+Z で戻る。
/// 種類を替えると、モデルにはそのガラスの値、カタログのガラスには一番近いガラスが入る。表は短い桁で見せる
#[test]
fn flow_model_glass_is_edited_one_number_at_a_time() {
    let model = json!({"n": 1.8515, "v": 40.78228997348117, "dpgf": -0.005647402485059572});
    let v = json!({
        "format": "lensbench-project", "format_version": 2, "name": "model glass",
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 100, "semi": 12.7, "t": 4, "medium": model},
                {"radius": -100, "semi": 12.7}]}},
            {"type": "air", "t": 80}
        ]
    });
    let mut d = open_with_glasses("model glass fields", &v);
    let medium = |d: &Drive| d.block_of("L1")["source"]["surfaces"][0]["medium"].clone();
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.material.starts_with("1.8515"))
        .unwrap();
    let cell = format!("Surface {j} Material");
    let settle = |d: &mut Drive| {
        d.settle();
        d.settle_rest();
        let c = &d.app().c;
        assert!(
            c.d.rows_current() && !c.d.status.error,
            "{}",
            c.d.status.text
        );
    };
    let undo = |d: &mut Drive| {
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        settle(d);
        assert_eq!(medium(d), model, "undo");
    };
    let with = |k: &str, x: f64| {
        let mut m = model.clone();
        m[k] = json!(x);
        m
    };
    assert_eq!(d.app().c.d.sys.ld_rows[j].material.len(), 46);
    assert_eq!(
        lens_data::Col::Material.text(&d.app().c.d.sys.ld_rows[j]),
        "1.8515, 40.78"
    );

    for face in [false, true] {
        if face {
            let c = cell.clone();
            d.press_where("the material cell", move |l| l == c);
        } else {
            d.select_element("L1");
        }
        settle(&mut d);
        let kind = if face { "Material type" } else { "Glass type" };
        for (name, key, x) in [
            ("Glass nd", "n", 1.86),
            ("Glass νd", "v", 41.5),
            ("Glass ΔPgF", "dpgf", 0.01),
        ] {
            d.type_into(name, 0, &x.to_string());
            settle(&mut d);
            assert_eq!(medium(&d), with(key, x), "{name}, face {face}");
            undo(&mut d);
        }
        d.choose(kind, 0, "Catalog glass");
        settle(&mut d);
        // 試験のカタログの SCHOTT（4 種）で一番近いガラス
        assert_eq!(medium(&d), "N-LAK9");
        d.choose(kind, 0, "Model (nd, νd)");
        settle(&mut d);
        let m = medium(&d);
        assert_eq!(m, json!({"n": 1.691002, "v": 54.7084, "dpgf": -0.0071}));
        d.choose(kind, 0, "Index only");
        settle(&mut d);
        assert_eq!(medium(&d), m["n"]);
        for _ in 0..2 {
            d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
            settle(&mut d);
        }
        undo(&mut d);
    }
    // 面の詳細の「近いガラス」からも、選んだガラスがその面に入る（候補が選んだ材料に近い順に並び、替えたときの値が付く）
    d.press("Show candidates…");
    settle(&mut d);
    let near = |d: &Drive| d.app().c.browser.list.near.clone().unwrap();
    assert_eq!(near(&d).title(), "Closest to 1.8515, 40.78");
    assert!(
        near(&d).state().starts_with("Merit now "),
        "{}",
        near(&d).state()
    );
    let first = |d: &mut Drive| {
        let l = &mut d.h.state_mut().c.browser.list;
        let i = l.glass_idx()[0];
        l.glasses[i].clone()
    };
    let g = first(&mut d);
    let [dnd, dvd, merit] = near(&d).cells(&g);
    assert!(merit.parse::<f64>().unwrap() > 0.0, "{merit}");
    let to = format!("Use for Surface {j}");
    let row = format!("{} {}", g.catalog, g.name);
    d.press_where("the closest glass in the list", move |l| l == row);
    d.press(&to);
    settle(&mut d);
    assert_eq!(medium(&d), json!(g.name));
    // 替えた後も、前の値に近い順のまま選び比べられる
    assert_eq!(near(&d).title(), "Closest to 1.8515, 40.78");
    undo(&mut d);

    // 的の数を変えると、候補も変わる
    d.type_into("Glass nd", 0, "1.6");
    settle(&mut d);
    // 候補は、ガラスの一覧を出している間に新しくなる
    d.go_to(crate::layout::Area::Table);
    settle(&mut d);
    assert_eq!(near(&d).title(), "Closest to 1.6, 40.78");
    assert_ne!(first(&mut d), g);
    undo(&mut d);
    d.press("Show all the glasses");
    assert!(d.app().c.browser.list.near.is_none());

    // モデルガラスをまとめて: 一覧を見てから替える（元に戻すは 1 回）。Esc は替えずに閉じる
    d.press("Replace all model glasses…");
    settle(&mut d);
    d.h.key_press(egui::Key::Escape);
    settle(&mut d);
    assert!(d.app().c.glass_swaps.is_none());
    d.press("Replace all model glasses…");
    settle(&mut d);
    let rows = |d: &Drive| {
        let w = d.app().c.glass_swaps.as_ref().unwrap();
        w.got.clone().unwrap().unwrap().rows
    };
    let r = rows(&d);
    assert_eq!((r.len(), r[0].surface, &r[0].to), (1, j, &g.name));
    // 候補の一覧と同じ差
    assert_eq!(r[0].cells()[3..], [dnd, dvd]);
    d.press("Replace");
    settle(&mut d);
    assert_eq!(medium(&d), json!(g.name));
    undo(&mut d);
}

/// モデルガラスの数ごとの「状態ごとに変える」と「V」: 状態の表で打った nd はその状態だけに入り（ほかの数は基本のまま）、
/// 変数はその数だけが足される。材料のセルの右クリックには 3 つの数が出る
#[test]
fn flow_model_glass_numbers_vary_one_at_a_time() {
    let model = json!({"n": 1.8515, "v": 40.78228997348117});
    let v = json!({
        "format": "lensbench-project", "format_version": 2, "name": "model glass",
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 100, "semi": 12.7, "t": 4, "medium": model},
                {"radius": -100, "semi": 12.7}]}},
            {"type": "air", "t": 80}
        ],
        "states": [{"name": "A"}, {"name": "B"}]
    });
    let mut d = open_with_glasses("model glass per state", &v);
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.material.starts_with("1.8515"))
        .unwrap();
    let cell = format!("Surface {j} Material");
    let c = cell.clone();
    d.press_where("the material cell", move |l| l == c);
    d.settle();
    d.press_where("the mark of nd", |l| {
        l.starts_with("Change per state: ") && l.ends_with(" nd")
    });
    d.press_where("row 1 of B", |l| l == "Row 1 B" || l == "Row 1 ▶ B");
    d.type_cell("1.7");
    let set = |d: &Drive| {
        let p = d.app().c.d.doc.truth_ref();
        serde_json::to_value(&p.states[1].set["L1"]).unwrap()
    };
    assert_eq!(
        set(&d)["surface_edits"],
        json!([{"surface": 0, "set": {"nd": 1.7}}]),
        "{}",
        d.app().c.d.status.text
    );
    let block = d.block_of("L1")["source"]["surfaces"][0]["medium"].clone();
    assert_eq!(block, model);

    let vars = |d: &Drive| {
        let v = &d.app().c.d.p.opt.vars;
        v.iter().map(|v| v.name.clone()).collect::<Vec<_>>()
    };
    d.press("Lens Data");
    let c = cell.clone();
    d.press_where("the material cell", move |l| l == c);
    d.settle();
    let was = vars(&d).len();
    d.press_where("the variable of nd", |l| {
        l.starts_with("Make an optimization variable") && l.contains("nd")
    });
    d.settle();
    let now = vars(&d);
    assert_eq!(now.len(), was + 1, "{now:?}");
    assert!(now[was].ends_with(".nd"), "{now:?}");
    d.right_click(&cell);
    for k in ["nd", "vd", "dpgf"] {
        let item = format!("Make an optimization variable ({j}.{k})");
        assert!(d.shown(&item), "{item}: {:?}", d.labels());
    }
    // 足した変数で回して、結果を入れる
    d.h.key_press(egui::Key::Escape);
    d.settle();
    d.menu(&["Run", "Optimize"]);
    d.press_run();
    assert_eq!(d.run(RunKind::Optimize).error(), None);
    d.press("Apply");
    let medium = d.block_of("L1")["source"]["surfaces"][0]["medium"].clone();
    assert!(
        medium["n"] != model["n"] && medium["v"] == model["v"],
        "{medium}"
    );
    assert_eq!(
        set(&d)["surface_edits"],
        json!([{"surface": 0, "set": {"nd": 1.7}}])
    );
}

/// 基本の上書きを外した状態のあるファイルを開く: 状態の表のその状態の列に、戻った値（玉の元の値）が出て、保存した
/// ファイルにも残る
#[test]
fn flow_a_state_that_drops_a_base_edit_opens() {
    let v = json!({
        "format": "lensbench-project", "format_version": 2, "name": "dropped edit",
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 100, "semi": 12.7, "t": 4, "medium": 1.5},
                {"radius": -100, "semi": 12.7}]},
             "surface_edits": [{"surface": 0, "set": {"radius": 80}}]},
            {"type": "air", "t": 80}
        ],
        "states": [{"name": "A"}, {"name": "B", "set": {"L1": {"surface_edits": []}}}]
    });
    let mut d = open_with_glasses("dropped edit", &v);
    let set = |d: &Drive| {
        let p = d.app().c.d.doc.truth_ref();
        serde_json::to_value(&p.states[1].set["L1"]).unwrap()
    };
    let radius = |x: f64| json!([{"surface": 0, "set": {"radius": x}}]);
    assert_eq!(set(&d)["surface_edits"], radius(100.0));
    // 状態の表で打ち直し、元に戻す
    d.menu(&["View", "Tables", "States"]);
    d.press_where("row 1 of B", |l| l == "Row 1 B" || l == "Row 1 ▶ B");
    d.type_cell("90");
    assert_eq!(set(&d)["surface_edits"], radius(90.0));
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(set(&d)["surface_edits"], radius(100.0));
}
