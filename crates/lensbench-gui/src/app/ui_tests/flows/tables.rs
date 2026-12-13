//! 表の操作: レンズデータ・多重構成

use super::*;
use lensbench_combo::sys_parts::SysParts;

const P6: &str = "examples/projects/P6_states_focus_group.json";

/// レンズデータ: 升を押して厚さを打つ → 組合せが変わり、系を組み直す（誤りなし）
#[test]
fn flow_lens_data_cell() {
    let mut d = Drive::new("lens data", open(P6));
    let before = d.app().c.d.doc.combo().clone();
    let gen = d.app().c.d.sys_gen;
    d.press_where("the thickness of surface 4", |l| l == "Surface 4 Thickness");
    d.type_cell("7.25");
    let c = &d.app().c;
    assert!(
        *c.d.doc.combo() != before,
        "[lens data] the combination did not change"
    );
    let air: Vec<f64> = (0..c.d.doc.combo().elems().len())
        .map(|i| c.d.doc.combo().air_after(i))
        .collect();
    assert!(air.contains(&7.25), "[lens data] {air:?}");
    assert!(c.d.sys_gen > gen, "[lens data] the system was not rebuilt");
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
}

/// 多重構成: 札を押して表を出す → 状態「far」の升を打つ → 組合せの状態の値が変わる
#[test]
fn flow_multi_config_cell() {
    let mut d = Drive::new("multi-config", open(P6));
    d.press_role("Multi-Config", egui::accesskit::Role::Tab);
    let before = d.app().c.d.doc.combo().clone();
    d.press_where("row 1 of far", |l| l == "Row 1 far");
    d.type_cell("0.55");
    let c = d.app().c.d.doc.combo();
    assert!(
        *c != before,
        "[multi-config] the combination did not change"
    );
    assert!(
        format!(
            "{:?} {:?}",
            c.groups(),
            c.state_names()
                .map(|n| c.state_system(n))
                .collect::<Vec<_>>()
        )
        .contains("0.55"),
        "[multi-config] {:?}",
        c.groups()
    );
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
}

/// マクロのソルブ: プロジェクトにマクロを置く → 厚さのセルの欄で種類 macro_thick とマクロを選んでソルブにする →
/// 系の設定でマクロの名前を変えると、ソルブの指す名前も変わる
#[test]
fn flow_macro_solve() {
    use lensbench_project::edit_spec::{Ref, SurfaceOp};
    let mut d = Drive::new("macro solve", open(P6));
    d.h.state_mut().c.d.doc.combo_mut().sys.macros =
        vec![lensbench_core::zpl_solve::Macro::unparsed(
            "M1",
            "SOLVERETURN 3",
        )];
    d.h.run_steps(2);
    d.press_where("the thickness of surface 2", |l| l == "Surface 2 Thickness");
    d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    d.settle();
    d.press_where("the kind of the solve", |l| l.starts_with("Kind: "));
    d.press("macro_thick");
    d.press("+ Make solve");
    let solve_of = |d: &Drive| -> Option<Ref> {
        d.app()
            .c
            .d
            .doc
            .combo()
            .elems()
            .iter()
            .flat_map(|p| p.ops())
            .find_map(|o| match o {
                SurfaceOp::AddSolve(s) if s.kind.as_deref() == Some("macro_thick") => {
                    s.macro_ref.clone()
                }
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
            .combo()
            .elems()
            .iter()
            .flat_map(|p| p.ops())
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
    d.menu(&["Panels", "System settings"]);
    d.press("ZPL macros (1)");
    d.type_into("Macro name", 0, "FOCUS");
    assert_eq!(d.app().c.d.doc.combo().sys.macros[0].name, "FOCUS");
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
    let c0 = d.app().c.d.doc.combo().clone();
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
    assert_eq!(*d.app().c.d.doc.combo(), c0, "{}", d.app().test_state());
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
    assert_eq!(*d.app().c.d.doc.combo(), c0, "{}", d.app().test_state());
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
    assert_eq!(d.app().c.d.doc.combo().sys.object_distance, Some(250.0));
    assert_eq!(d.app().c.d.sys.ld_rows[0].t, 250.0);
    // 厚さの升から → で材料の升へ（キーボードだけで）
    d.h.key_press(egui::Key::ArrowRight);
    d.h.run_steps(2);
    d.type_cell("1.333,55.8");
    assert!(
        d.app().c.d.doc.combo().sys.object.is_some(),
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
    assert_eq!(d.app().c.d.doc.combo().sys.object_distance, None);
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
    let d = Drive::new("object and image rows (reopened)", a);
    let rows = &d.app().c.d.sys.ld_rows;
    assert_eq!(rows[0].t, 250.0);
    assert!(rows[0].material.starts_with("1.333"), "{:?}", rows[0]);
    assert_eq!(rows[rows.len() - 1].r, -120.0);
}

/// 動かす量の範囲: 見本 P6 に範囲（群 front の移動は −0.3〜0.5）を書いたプロジェクトを開く → 多重構成の表を出す →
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
    d.press_role("Multi-Config", egui::accesskit::Role::Tab);
    d.settle();
    let ranges = d.app().c.d.doc.ranges().to_vec();
    assert_eq!(ranges.len(), 1, "{}", d.app().test_state());
    let c = d.app().c.d.doc.combo();
    let g = c
        .groups()
        .iter()
        .position(|g| g.name == "front")
        .expect("front");
    let shift = c.group_state_shift(g, "near").expect("near shift");
    assert!(!ranges[0].contains(shift), "{shift}");
    d.expect("Row 1 near", "the multi-config table is not shown");
}
