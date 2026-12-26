//! カタログのパネル（[`Browser::ui`]）を egui_kittest で回し、AccessKit の木の文言で探して押す。返す操作と
//! 絞り込みの状態を確かめる（serve は呼ばない。品は選ばないので断面・STEP の取得は走らない）

use super::*;
use crate::combo::MechExt;
use egui_kittest::kittest::{by, NodeT as _, Queryable};
use egui_kittest::Harness;
use lensbench_docedit::elem::prelude::*;
use serde_json::{json, Value};

/// 言語はプロセスで 1 つなので、ほかの画面の試験と重ねない
fn serial() -> std::sync::MutexGuard<'static, ()> {
    let g = crate::serve_lock();
    crate::i18n::set(lensbench_gui_base::i18n::Lang::En);
    g
}

fn lens(v: &str, p: &str, efl: f64) -> LensRow {
    LensRow {
        vendor: v.into(),
        part: p.into(),
        efl,
        diameter: 25.4,
        thickness: 3.0,
        pieces: 1,
        ..Default::default()
    }
}

fn glass(c: &str, n: &str) -> GlassRow {
    GlassRow {
        name: n.into(),
        catalog: c.into(),
        nd: 1.5,
        vd: 60.0,
        dpgf: 0.0,
        range: None,
    }
}

/// ブラウザ・組合せと、これまでに返した操作（Action は比べられないので名前で持つ）
struct St {
    b: Browser,
    doc: ComboDoc,
    dirs: (usize, usize),
    acts: Vec<&'static str>,
}

fn name(a: &Action) -> &'static str {
    match a {
        Action::Refresh => "refresh",
        Action::Settings => "settings",
        Action::Notice(_) => "notice",
        Action::Fail(_) => "fail",
        Action::UseDevice { camera: true, .. } => "use_camera",
        Action::UseDevice { .. } => "use_source",
    }
}

fn harness(b: Browser, dirs: (usize, usize)) -> Harness<'static, St> {
    harness_w(b, dirs, 1100.0)
}

/// 幅 w の画面のブラウザ
fn harness_w(b: Browser, dirs: (usize, usize), w: f32) -> Harness<'static, St> {
    harness_size(b, dirs, egui::vec2(w, 900.0))
}

/// 大きさ size の画面のブラウザ
fn harness_size(b: Browser, dirs: (usize, usize), size: egui::Vec2) -> Harness<'static, St> {
    let mut h = Harness::builder()
        // 試験の機械には日本語のフォント（▲ ↑ などを持つ）が無いことがある。egui 0.37 の kittest は既定で欠けた字に panic する
        .allow_missing_glyphs()
        .with_size(size)
        .build_ui_state(
            |ui, st: &mut St| {
                if let Some(a) = st.b.ui(ui, &st.doc, st.dirs.0, st.dirs.1) {
                    st.acts.push(name(&a));
                }
                for e in std::mem::take(&mut st.b.edits) {
                    st.doc.apply_cat(e);
                }
            },
            St {
                b,
                doc: ComboDoc::default(),
                dirs,
                acts: Vec::new(),
            },
        );
    // 読み込み中は spinner が描き直しを頼み続けるので、決まった数だけ回す
    h.run_steps(4);
    h
}

/// 大きさ size のガラスのパネル。行き先は「L1」の欄（今は N-BK7）。返した操作は 2 つ目に
fn glass_harness(b: Browser, size: egui::Vec2) -> Harness<'static, (Browser, Vec<GlassAct>)> {
    let mut h = Harness::builder()
        .allow_missing_glyphs()
        .with_size(size)
        .build_ui_state(
            |ui, (b, acts): &mut (Browser, Vec<GlassAct>)| {
                acts.extend(b.glasses_ui(ui, (1, 0), Some(("Use for L1", "N-BK7@SCHOTT"))));
            },
            (b, Vec::new()),
        );
    h.run_steps(4);
    h
}

fn loaded() -> Browser {
    let mut b = Browser::default();
    b.list.set_lenses(vec![
        lens("Acme", "A-50", 50.0),
        lens("Acme", "A-m30", -30.0),
        lens("Bolt", "B-100", 100.0),
    ]);
    b.list
        .set_glasses(vec![glass("SCHOTT", "N-BK7"), glass("OHARA", "S-BSL7")]);
    b
}

/// 部品 ms の欄を全部並べる（右の設定は選んだ 1 つだけ）
fn all_mechs(ui: &mut Ui, ms: &mut [crate::combo::MechPlacement], ids: &[String], airs: &[String]) {
    let refs = mech_rows::MechRefs {
        ids,
        airs,
        lenses: &[],
        held: None,
    };
    for k in 0..ms.len() {
        ui.push_id(k, |ui| mech_rows::mech_ui(ui, ms, k, &refs, &mut None));
    }
}

/// 「…」の中の読み直し・フォルダが返す操作
#[test]
fn catalog_more_menu() {
    let _g = serial();
    let mut h = harness(loaded(), (2, 1));
    h.get_by_label("3 / 3");
    for item in ["⟳ Reload", "Catalog folders… (glass 2, lens 1)"] {
        assert!(
            h.query_by_label(item).is_none(),
            "{item} is behind the menu"
        );
        h.get_by_label("More catalog actions").click_accesskit();
        h.run_steps(4);
        h.get_by_label(item).click_accesskit();
        h.run_steps(4);
    }
    assert_eq!(h.state().acts, ["refresh", "settings"]);
}

/// 読み込み中は件数の所に「Loading…」。フォルダも品も無ければ足し方の案内と、フォルダを開くボタン
#[test]
fn catalog_loading_and_empty_hints() {
    let _g = serial();
    let b = Browser {
        lenses_pending: true,
        ..Default::default()
    };
    let h = harness(b, (0, 1));
    h.get_by_label("Loading…");
    drop(h);
    let mut h = harness(Browser::default(), (0, 0));
    h.get_by_label_contains("No lens catalog yet");
    h.get_by_label("Catalog folders…").click_accesskit();
    h.run_steps(2);
    assert_eq!(h.state().acts, ["settings"]);
}

/// 検索の欄に打つと一覧の絞り込みが変わり、符号の選びで負の玉だけになる
#[test]
fn catalog_search_and_sign_filter() {
    let _g = serial();
    let mut h = harness(loaded(), (1, 1));
    assert_eq!(h.state_mut().b.list.lens_idx().len(), 3);
    let q = h.get(
        by().role(egui::accesskit::Role::TextInput)
            .label("Part, vendor, glass"),
    );
    q.focus();
    q.type_text("Acme");
    h.run_steps(4);
    assert_eq!(h.state().b.list.parts.filter.text, "Acme");
    assert_eq!(h.state_mut().b.list.lens_idx().len(), 2);
    h.get_by_label("Filters").click_accesskit();
    h.run_steps(4);
    h.get_by_label("Negative").click_accesskit();
    h.run_steps(4);
    let st = h.state_mut();
    let idx = st.b.list.lens_idx();
    assert_eq!(idx.len(), 1);
    assert_eq!(st.b.list.lenses[idx[0]].part, "A-m30");
}

/// 絞り込みの欄は、選んで条件の数が変わっても横へずれない。1 件も残らなければ、どの条件を外せば出るかを出す
#[test]
fn catalog_filters_stay_put_and_say_why_none_is_left() {
    let _g = serial();
    let mut h = harness(loaded(), (1, 1));
    h.get_by_label("Filters").click_accesskit();
    h.run_steps(4);
    let at = |h: &Harness<'static, St>| h.get_by_label("Both signs").rect().min.x;
    let x0 = at(&h);
    h.get_by_label("Negative").click_accesskit();
    h.run_steps(4);
    assert_eq!(at(&h), x0);
    let q = &mut h.state_mut().b.list.parts.filter;
    q.efl.min = Some(29.0);
    q.efl.max = Some(31.0);
    // 「負」なら 29〜31 は大きさ（−30 の玉が残る）
    assert_eq!(h.state_mut().b.list.lens_idx().len(), 1);
    h.state_mut().b.list.parts.filter.text = "nothing-like-this".into();
    h.run_steps(4);
    assert_eq!(at(&h), x0);
    h.get_by_label(
        "No part meets all the filters. Parts are found without one of these: “nothing-like-this” (1)",
    );
    h.state_mut().b.list.parts.filter.efl.min = Some(50.0);
    h.run_steps(4);
    h.get_by_label("Focal length [mm]: Min is greater than Max");
}

/// 読めない仕様の条件は欄の横に誤りが出る（一覧は絞らない）
#[test]
fn catalog_bad_spec_shows_error() {
    let _g = serial();
    let bad = ["=", "a=..", ">1", "a>="]
        .into_iter()
        .find(|s| parse_spec_filters(s).is_err())
        .expect("読めない条件の例");
    let e = parse_spec_filters(bad).unwrap_err();
    let mut h = harness(loaded(), (1, 1));
    h.get_by_label("Filters").click_accesskit();
    h.run_steps(4);
    let s = h.get(
        by().role(egui::accesskit::Role::TextInput)
            .label("e.g. wavelength_nm=633"),
    );
    s.focus();
    s.type_text(bad);
    h.run_steps(4);
    // 開いている間は欄の中、閉じても外に、どちらも 1 つだけ
    let e = lensbench_core::i18n::tr(&e);
    assert_eq!(h.query_all_by_label(&e).count(), 1);
    h.get_by_label("Filters (1)").click_accesskit();
    h.run_steps(4);
    assert!(h.query_by_label("e.g. wavelength_nm=633").is_none());
    assert_eq!(h.query_all_by_label(&e).count(), 1);
}

/// ガラスマップの図は AccessKit の木に名前（件数つき）で出る
#[test]
fn catalog_glass_map_is_named() {
    let _g = serial();
    let h = glass_harness(loaded(), egui::vec2(900.0, 400.0));
    h.get(
        by().role(egui::accesskit::Role::Image)
            .label("Glass map (2 glasses)"),
    );
}

/// 狭いパネルでもガラスの表の行は 1 行の高さのまま（残りの波長の列が細くなって文字が折り返し、行が高くなっていた）
#[test]
fn catalog_glass_rows_stay_short_in_a_narrow_panel() {
    let _g = serial();
    let mut b = loaded();
    let mut g = vec![glass("SCHOTT", "N-BK7"), glass("OHARA", "S-BSL7")];
    for x in &mut g {
        x.range = Some([0.31, 2.5]);
    }
    b.list.set_glasses(g);
    let h = glass_harness(b, egui::vec2(280.0, 900.0));
    let y = |h: &Harness<'static, (Browser, Vec<GlassAct>)>, n: &str| {
        let r = h.get_by_label(n).accesskit_node().bounding_box().unwrap();
        (r.y0 + r.y1) / 2.0
    };
    let gap = y(&h, "S-BSL7") - y(&h, "N-BK7");
    // 1 行の高さ 20 ＋上下のセルの余白（既定の見た目で 2＋2）。折り返すと 1 行分以上高くなる
    assert!(gap > 0.0 && gap <= 24.5, "{gap}");
}

/// 組合せの機構部品の欄: 品番と種類・寸法が出て、狭くしてもチェックの字が縦に並ばず、部品の行が 2 行分と
/// 閉じた寸法の札 1 行に収まる
#[test]
fn mech_rows_show_item_and_stay_short_when_narrow() {
    let _g = serial();
    let cat = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lenses/LBP/parts.json")
        .display()
        .to_string();
    let ms = vec![
        {
            let mut m = lensbench_docedit::elem::mech::new_mech("tube", "", &cat, "TUBE-25-30");
            m.set_on("stop", 0);
            m.holds = vec!["L1".into()];
            m
        },
        {
            let mut m = lensbench_docedit::elem::mech::new_mech("cage", "", &cat, "CP-30");
            m.set_on("L1", 1);
            m
        },
        lensbench_docedit::elem::mech::new_mech("gone", "", &cat, "NO-SUCH"),
    ];
    let ids = vec!["stop".to_string(), "L1".to_string()];
    for w in [900.0, 320.0] {
        let mut h = Harness::builder()
            .allow_missing_glyphs()
            .with_size(egui::vec2(w, 600.0))
            .build_ui_state(
                |ui, ms: &mut Vec<crate::combo::MechPlacement>| {
                    all_mechs(ui, ms, &ids, &[]);
                },
                ms.clone(),
            );
        h.run_steps(2);
        h.get_by_label("TUBE-25-30");
        h.get_by_label("CP-30");
        h.get_by_label("⚠ NO-SUCH");
        let tube_info = "Tube: length 30 mm, bore 23 mm, outer diameter 30.5 mm, thread M25";
        h.get_by_label(tube_info);
        h.get_by_label(
            "Cage plate: length 8 mm, bore 22 mm, outer diameter 41 mm, cage rods 30 mm apart",
        );
        let rows: Vec<_> = h.query_all_by_label("Seat on element").collect();
        assert_eq!(rows.len(), 3);
        for r in &rows {
            let b = r.accesskit_node().bounding_box().unwrap();
            assert!(b.y1 - b.y0 < 30.0, "w {w}: {b:?}");
        }
        // 品番の行から次の部品の品番の行まで（部品 1 つ分の高さ）
        let y = |n: &str| {
            h.get_by_label(n)
                .accesskit_node()
                .bounding_box()
                .unwrap()
                .y0
        };
        let step = y("CP-30") - y("TUBE-25-30");
        // 値 1 つに 1 行（名前・品番・種類と寸法・置き方の節の 6 行・寸法の節の見出し）。細いときに折り返すのは説明の文だけ
        let max = 330.0;
        assert!(step > 0.0 && step < max, "w {w}: {step}");
    }
}

/// 寸法の欄: カタログの品は読むだけ（欄は押せない）。「カタログから外す」で寸法を部品の mech に写し、穴の z1 を
/// 変えられる。z1 を z0 より前にすると展開と同じ誤りを欄の下に出す。穴を足す・消す
#[test]
fn mech_dims_detach_and_edit_bores() {
    let _g = serial();
    let cat = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lenses/LBP/parts.json")
        .display()
        .to_string();
    let ms = vec![lensbench_docedit::elem::mech::new_mech(
        "tube",
        "",
        &cat,
        "TUBE-25-30",
    )];
    let ids = vec!["L1".to_string()];
    let mut h = Harness::builder()
        .allow_missing_glyphs()
        .with_size(egui::vec2(900.0, 700.0))
        .build_ui_state(
            |ui, ms: &mut Vec<crate::combo::MechPlacement>| {
                all_mechs(ui, ms, &ids, &[]);
            },
            ms,
        );
    h.run_steps(2);
    h.get_by_label("Dimensions").click_accesskit();
    h.run_steps(3);
    // カタログの品: 欄は品の値で押せない
    let z1 = h.get_by_label("z1");
    assert!(z1.accesskit_node().is_disabled());
    h.get_by_label("Detach from catalog").click();
    h.run_steps(3);
    assert!(h.state()[0].source.is_none());
    assert_eq!(h.state()[0].mech.as_ref().unwrap().bores[0].z1, 30.0);
    assert!(!h.get_by_label("z1").accesskit_node().is_disabled());
    assert!(h.query_by_label("Detach from catalog").is_none());
    // z1 を 12 に
    h.get_by_label("z1").focus();
    h.run_steps(1);
    h.get_by_label("z1").type_text("12");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let m = h.state()[0].mech.clone().unwrap();
    assert_eq!(m.bores[0].z1, 12.0, "{m:?}");
    // 同じ行のほかの欄は変わらない（欄ごとに id が違う）
    assert_eq!((m.bores[0].z0, m.bores[0].diameter), (0.0, 23.0), "{m:?}");
    h.get_by_label("z0").focus();
    h.run_steps(1);
    h.get_by_label("z0").type_text("2");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let m = h.state()[0].mech.clone().unwrap();
    assert_eq!(
        (m.bores[0].z0, m.bores[0].z1, m.bores[0].diameter),
        (2.0, 12.0, 23.0),
        "{m:?}"
    );
    // 穴を足すと前の穴の後ろ（z 12〜長さ 30、同じ内径）
    h.get_by_label("+ Add bore").click_accesskit();
    h.run_steps(3);
    let m = h.state()[0].mech.clone().unwrap();
    assert_eq!(m.bores.len(), 2);
    assert_eq!(
        (m.bores[1].z0, m.bores[1].z1, m.bores[1].diameter),
        (12.0, 30.0, 23.0)
    );
    h.get_by_label("Remove bore 2").click_accesskit();
    h.run_steps(3);
    assert_eq!(h.state()[0].mech.as_ref().unwrap().bores.len(), 1);
    // z1 を z0 より前にすると、展開と同じ誤り
    h.state_mut()[0].mech.as_mut().unwrap().bores[0].z1 = -1.0;
    h.run_steps(3);
    let errs: Vec<String> = h
        .query_all(by())
        .filter_map(|n| n.accesskit_node().label().or(n.accesskit_node().value()))
        .filter(|l| l.contains("z range"))
        .collect();
    assert!(
        errs.iter()
            .any(|l| l.starts_with("⚠ ") && l.contains("mechanism bore 1: z range 2 to -1")),
        "{errs:?}"
    );
}

/// 置く所の一覧から「Spacer in air d」を選ぶと、部品は空気 d の間隔環になる（置く面・座は外れ、座のチェックは押せない）。
/// 一覧に無い空気を指す部品は ⚠ で選び直しを促す
#[test]
fn mech_placement_picks_a_spacer_air() {
    let _g = serial();
    let cat = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lenses/LBP/parts.json")
        .display()
        .to_string();
    let ms = vec![
        {
            let mut m = lensbench_docedit::elem::mech::new_mech("ring", "", &cat, "TUBE-25-30");
            m.set_on("L1", 1);
            m.holds = vec!["L1".into()];
            m.seat = true;
            m
        },
        {
            let mut m = lensbench_docedit::elem::mech::new_mech("old", "", &cat, "TUBE-25-30");
            m.gap = Some("gone".into());
            m
        },
    ];
    let ids = vec!["stop".to_string(), "L1".to_string(), "L2".to_string()];
    let airs = vec!["d".to_string()];
    let mut h = Harness::builder()
        .allow_missing_glyphs()
        .with_size(egui::vec2(900.0, 600.0))
        .build_ui_state(
            |ui, ms: &mut Vec<crate::combo::MechPlacement>| {
                all_mechs(ui, ms, &ids, &airs);
            },
            ms,
        );
    h.run_steps(2);
    let places: Vec<_> = h.query_all_by_label("Place at").collect();
    assert_eq!(places.len(), 2);
    assert_eq!(
        places[1].accesskit_node().value().as_deref(),
        Some("⚠ Spacer in air gone")
    );
    places[0].click_accesskit();
    h.run_steps(2);
    h.get_by_label("Spacer in air d").click_accesskit();
    h.run_steps(2);
    let m = &h.state()[0];
    assert_eq!(m.gap.as_deref(), Some("d"));
    assert!(m.on.is_none() && !m.seat && m.after.is_none());
    use crate::combo::MechExt;
    assert_eq!(m.placement(), "Spacer in air d, z 0 mm");
    assert!(m.out().on.is_none());
    let seat = h.query_all_by_label("Seat on element").next().unwrap();
    assert!(seat.accesskit_node().is_disabled());
}

/// 玉を選び（picked）、一覧でカタログの玉を選ぶと「⇄ Replace L1」が出て、押すと差し替えて
/// 知らせを返す。機構部品は選んだ部品を一覧の機構部品で差し替える
#[test]
fn replace_buttons_swap_the_selected_lens_and_part() {
    let _g = serial();
    let ex = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let dir = ex.join("projects");
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("P19_tube_cage.json")).unwrap())
            .unwrap();
    let doc = ComboDoc::of_json(&v, &dir);
    let k = doc.view().ids().iter().position(|x| x == "L1").unwrap();
    let cat = ex.join("lenses/LBP/parts.json").display().to_string();
    let mut b = Browser::default();
    let mut sl = lens("LB", "SL-254-50", 50.0);
    sl.source = Some(cat.clone().into());
    let cp = LensRow {
        vendor: "LB".into(),
        part: "CP-30".into(),
        source: Some(cat.clone().into()),
        kind: RowKind::Mech,
        ..Default::default()
    };
    b.list.set_lenses(vec![sl, cp]);
    b.list.parts.sel = Some(0);
    let mut doc = doc;
    doc.picked = Some(k);
    let mut h = Harness::builder()
        .allow_missing_glyphs()
        .with_size(egui::vec2(1100.0, 900.0))
        .build_ui_state(
            |ui, st: &mut St| {
                st.doc.picked = Some(k);
                if let Some(a) = st.b.ui(ui, &st.doc, st.dirs.0, st.dirs.1) {
                    st.acts.push(name(&a));
                }
                for e in std::mem::take(&mut st.b.edits) {
                    st.doc.apply_cat(e);
                }
            },
            St {
                b,
                doc,
                dirs: (1, 1),
                acts: Vec::new(),
            },
        );
    h.run_steps(4);
    h.get_by_label("⇄ Replace L1").click_accesskit();
    h.run_steps(2);
    assert_eq!(h.state().acts, ["notice"]);
    let t = h.state().doc.truth_ref();
    let p = lensbench_docedit::doc_edit::pick_in(t, "L1").unwrap();
    assert_eq!(
        (p.part_no().as_str(), h.state().doc.view().ids()[k].as_str()),
        ("SL-254-50", "L1")
    );
    // 機構部品: 選ばなければボタンは出ない。tube を選ぶと出て、押すと品番だけ替わる
    h.state_mut().b.list.parts.sel = Some(1);
    h.run_steps(2);
    assert!(h.query_by_label("⇄ Replace tube").is_none());
    crate::combo::mech::select(&h.ctx, Some("tube"));
    h.run_steps(2);
    h.get_by_label("⇄ Replace tube").click_accesskit();
    h.run_steps(2);
    let m = &h.state().doc.truth_ref().mechanics[0];
    assert_eq!((m.item(), m.at()), ("CP-30", "stop"));
    assert_eq!(h.state().acts, ["notice", "notice"]);
}

/// 「品を変える…」の候補: 同じ種類の品だけ、保持する要素が入るものを先に
#[test]
fn change_item_candidates_are_same_kind() {
    let cat = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lenses/LBP/parts.json")
        .display()
        .to_string();
    let m = lensbench_docedit::elem::mech::new_mech("cage", "", &cat, "CP-30");
    // 同じファイルに他のケージ板は無い。一覧のケージ板の行は候補、チューブの行は候補でない
    assert!(candidates(&m, &[], None).is_empty());
    let row = |part: &str, cat_kind: &str, hold: f64| LensRow {
        vendor: "X".into(),
        part: part.into(),
        source: Some("/x/other.json".into()),
        kind: RowKind::Mech,
        category: cat_kind.into(),
        raw: json!({ "mech": { "holds": { "diameter": hold } } }),
        ..Default::default()
    };
    let rows = vec![
        row("CP-B", "cage_plate", 12.7),
        row("CP-A", "cage_plate", 25.4),
        row("T-1", "tube", 25.4),
    ];
    let c = candidates(&m, &rows, Some(25.4));
    let names: Vec<(&str, Option<bool>)> = c.iter().map(|x| (x.item.as_str(), x.fits)).collect();
    assert_eq!(names, [("CP-A", Some(true)), ("CP-B", Some(false))]);
}

/// 一覧の「⇄ 差し替え」で機構部品を替えたとき、保持する要素が新しい品の保持径に入らなければ知らせに ⚠。
/// カタログのファイルの無い行は誤り
#[test]
fn replace_mech_from_list_warns_when_held_element_does_not_fit() {
    let _g = serial();
    let ex = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let dir = ex.join("projects");
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("P19_tube_cage.json")).unwrap())
            .unwrap();
    let row = |hold: f64, src: Option<&str>| LensRow {
        part: "T-X".into(),
        source: src.map(Into::into),
        kind: RowKind::Mech,
        raw: json!({ "mech": { "holds": { "diameter": hold } } }),
        ..Default::default()
    };
    // L1 は径 25.4。保持径 12.7 の品には入らない、25.4 なら入る
    for (r, warn) in [
        (row(12.7, Some("/x/c.json")), Some(true)),
        (row(25.4, Some("/x/c.json")), Some(false)),
        (row(25.4, None), None),
    ] {
        let mut h = Harness::builder()
            .allow_missing_glyphs()
            .with_size(egui::vec2(600.0, 200.0))
            .build_ui_state(
                |ui, st: &mut (ComboDoc, LensRow, Option<Action>)| {
                    crate::combo::mech::select(ui.ctx(), Some("tube"));
                    let mut edits = Vec::new();
                    if let Some(a) = replace::replace_ui(ui, &st.0, &st.1, &[], &mut edits) {
                        st.2 = Some(a);
                    }
                    for e in edits {
                        st.0.apply_cat(e);
                    }
                },
                (ComboDoc::of_json(&v, &dir), r, None),
            );
        h.run_steps(2);
        h.get_by_label("⇄ Replace tube").click_accesskit();
        h.run_steps(2);
        match (&h.state().2, warn) {
            (Some(Action::Notice(t)), Some(w)) => assert_eq!(t.contains('⚠'), w, "{t}"),
            (Some(Action::Fail(_)), None) => {}
            (a, w) => panic!("{a:?} {w:?}"),
        }
    }
}

#[test]
fn held_diameter_of_a_stop_is_its_block_semi() {
    let p = crate::combo::test_doc(
        json!({"type": "epd", "value": 5.0}),
        vec![
            json!({"type": "stop", "id": "S1", "semi": 4.0}),
            json!({"type": "air", "t": 5.0}),
        ],
    );
    let mut m = lensbench_docedit::elem::mech::new_mech("M", "", "", "");
    m.holds = vec!["S1".into()];
    let mut p = p;
    p.mechanics.push(m);
    assert_eq!(held_diameter(&p, &p.mechanics[0], &[]), Some(8.0));
}

/// ガラスの一覧: 行を押した後、↓・End・Home で選ぶ行が動く（品の一覧と同じ部品）。行は読み上げの名前で探せる
#[test]
fn glass_list_keys_move_the_selection() {
    let _g = serial();
    let mut b = loaded();
    b.list.set_glasses(
        (0..40)
            .map(|k| glass("SCHOTT", &format!("G{k:02}")))
            .collect(),
    );
    let mut h = glass_harness(b, egui::vec2(900.0, 700.0));
    h.get_by_label("G02").click();
    h.run_steps(4);
    let sel = |h: &Harness<'static, (Browser, Vec<GlassAct>)>| h.state().0.list.glass_sel;
    assert_eq!(sel(&h), Some(2));
    for (k, want) in [
        (egui::Key::ArrowDown, 3),
        (egui::Key::End, 39),
        (egui::Key::Home, 0),
    ] {
        h.key_press(k);
        h.run_steps(4);
        assert_eq!(sel(&h), Some(want), "{k:?}");
    }
    assert!(h.query_by_label("SCHOTT G00").is_some());
}

/// 欄から開いたときのガラスは、一覧を読み終わってから選び、その行が見える所まで送る。マップはパネルに収まる
#[test]
fn glass_panel_shows_the_wanted_glass_after_loading() {
    let _g = serial();
    let mut b = loaded();
    b.glasses_pending = true;
    b.pick_glass(" g30 ");
    let mut h = glass_harness(b, egui::vec2(480.0, 200.0));
    assert_eq!(h.state().0.list.glass_sel, None);
    let b = &mut h.state_mut().0;
    b.list
        .set_glasses((0..40).map(|i| glass("SCHOTT", &format!("G{i}"))).collect());
    b.glasses_pending = false;
    h.run_steps(4);
    assert_eq!(h.state().0.list.glass_sel, Some(30));
    let r = |l: &str| h.get_by_label(l).accesskit_node().bounding_box().unwrap();
    assert!(r("SCHOTT G30").y1 <= 200.0);
    let m = r("Glass map (40 glasses)");
    assert!(m.x1 <= 480.0 && m.y1 <= 200.0, "{m:?}");
    // 前の絞り込みに残っているガラスなら絞り込みはそのまま、隠れているガラスなら外して行を見せる
    let b = &mut h.state_mut().0;
    b.list.glass_q.text = "G1".into();
    b.pick_glass("G12");
    h.run_steps(4);
    assert_eq!(h.state().0.list.glass_q.text, "G1");
    h.state_mut().0.pick_glass("G35");
    h.run_steps(4);
    assert_eq!(h.state().0.list.glass_sel, Some(35));
    assert_eq!(h.state().0.list.glass_q.text, "");
    assert!(h.query_by_label("SCHOTT G35").is_some());
}

/// 幅があれば一覧を左、選んだ品を右に並べる。境はドラッグで動き、両側が残る
#[test]
fn wide_panel_puts_the_item_beside_the_list() {
    let _g = serial();
    let mut b = many(40);
    b.list.parts.sel = Some(0);
    let mut h = harness_size(b, (1, 1), egui::vec2(900.0, 300.0));
    let at = |h: &Harness<'static, St>| {
        let r = h.get_by_label("Acme P-01").accesskit_node();
        let (row, add) = (r.bounding_box().unwrap(), rect(h, "➕ Add"));
        assert!(
            add.left() > row.x0 as f32 + 300.0 && add.top() < 200.0,
            "{add:?}"
        );
        assert!(rows_seen(h, 300.0) >= 6);
        add.left()
    };
    let x0 = at(&h);
    let y = 150.0;
    h.drag_at(egui::pos2(x0 - 4.0, y));
    h.run_steps(1);
    h.hover_at(egui::pos2(880.0, y));
    h.run_steps(1);
    h.drop_at(egui::pos2(880.0, y));
    h.run_steps(3);
    let x1 = at(&h);
    assert!(x1 > x0 + 100.0 && x1 < 680.0, "{x0} {x1}");
}

/// 低い表の区画でも一覧の行と「使う」が見え、選んだガラスを欄へ返す（今と同じガラスは押せない）
#[test]
fn glass_panel_gives_the_picked_glass() {
    let _g = serial();
    let mut h = glass_harness(loaded(), egui::vec2(480.0, 170.0));
    h.get_by_label("SCHOTT N-BK7").click();
    h.run_steps(3);
    let b = h.get_by_label("Use for L1");
    assert!(b.accesskit_node().is_disabled());
    let r = h.get_by_label("OHARA S-BSL7");
    assert!(r.accesskit_node().bounding_box().unwrap().y1 <= 170.0);
    r.click();
    h.run_steps(3);
    h.get_by_label("Use for L1").click();
    h.run_steps(3);
    let used = GlassAct::Use("S-BSL7@OHARA".into());
    assert_eq!(h.state().1, std::slice::from_ref(&used));
    // 行を押した後の Enter でも返す
    h.get_by_label("OHARA S-BSL7").click();
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().1, [used.clone(), used]);
}

/// 部品 n 個の一覧
fn many(n: usize) -> Browser {
    let mut b = Browser::default();
    b.list.set_lenses(
        (0..n)
            .map(|k| lens("Acme", &format!("P-{k:02}"), 50.0))
            .collect(),
    );
    b
}

fn rect(h: &Harness<'static, St>, label: &str) -> egui::Rect {
    let b = (h.get_by_label(label).accesskit_node().bounding_box()).unwrap();
    egui::Rect::from_min_max(
        egui::pos2(b.x0 as f32, b.y0 as f32),
        egui::pos2(b.x1 as f32, b.y1 as f32),
    )
}

/// 一覧で見えている行の数（表は見える行だけを描く。区画の下端より下は数えない）
fn rows_seen(h: &Harness<'static, St>, bottom: f32) -> usize {
    (h.query_all_by_label_contains("Acme P-"))
        .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Row)
        .filter(|n| (n.accesskit_node().bounding_box()).is_some_and(|b| b.y1 as f32 <= bottom))
        .count()
}

/// 高さ 600 の窓の部品の区画（幅 190・高さ 260）でも、検索・一覧の 3 行・「追加」が送らずに見える。
/// 条件の札が出ていても同じ
#[test]
fn low_panel_keeps_search_rows_and_add() {
    let _g = serial();
    let mut b = many(40);
    b.list.parts.sel = Some(0);
    b.list.parts.filter.vendor = "Acme".into();
    let h = harness_size(b, (1, 1), egui::vec2(190.0, 260.0));
    for l in [
        "Part, vendor, glass",
        "Filters (1)",
        "➕ Add",
        "More catalog actions",
    ] {
        let r = rect(&h, l);
        assert!(r.max.x <= 190.0 && r.max.y <= 260.0, "{l}: {r:?}");
    }
    let add = rect(&h, "➕ Add");
    assert!(rows_seen(&h, add.top()) >= 3);
}

/// 種類の札は、ふつうのホイールで横に送れる
#[test]
fn kind_chips_scroll_with_the_wheel() {
    let _g = serial();
    let mut b = Browser::default();
    let cats = [
        "lens", "mirror", "splitter", "window", "filter", "prism", "tube",
    ];
    let rows = cats.iter().enumerate().map(|(k, c)| {
        let mut l = lens("Acme", &format!("P-{k}"), 50.0);
        l.category = (*c).into();
        l
    });
    b.list.set_lenses(rows.collect());
    let mut h = harness_size(b, (1, 1), egui::vec2(360.0, 420.0));
    let chip = |h: &Harness<'static, St>| {
        let n = h.get_by_role_and_label(egui::accesskit::Role::Button, "All");
        n.accesskit_node().bounding_box().unwrap()
    };
    let r = chip(&h);
    h.hover_at(egui::pos2(r.x0 as f32 + 4.0, (r.y0 + r.y1) as f32 / 2.0));
    h.run_steps(1);
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -80.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::default(),
    });
    h.run_steps(20);
    let x = chip(&h).x0;
    assert!(x < r.x0 - 40.0, "{} -> {x}", r.x0);
}

/// 効いている条件は札になり、押すと 1 つずつ外れる
#[test]
fn active_filters_are_removable_chips() {
    let _g = serial();
    let mut b = loaded();
    b.list.parts.filter.vendor = "Acme".into();
    b.list.parts.filter.sign = Sign::Negative;
    let mut h = harness_size(b, (1, 1), egui::vec2(300.0, 420.0));
    h.get_by_label("Filters (2)");
    h.get_by_label("1 / 3");
    h.get_by_label("Negative  ✖").click();
    h.run_steps(3);
    h.get_by_label("2 / 3");
    h.get_by_label("Acme  ✖").click();
    h.run_steps(3);
    h.get_by_label("Filters");
    h.get_by_label("3 / 3");
}

/// 種類の札で絞る（同じ札は 1 つだけ選べる）
#[test]
fn kind_chips_filter_the_list() {
    let _g = serial();
    let mut b = Browser::default();
    let mut tube = lens("Acme", "T-1", f64::NAN);
    (tube.kind, tube.category) = (RowKind::Mech, "tube".into());
    let mut l = lens("Acme", "L-1", 50.0);
    l.category = "lens".into();
    b.list.set_lenses(vec![l, tube]);
    let mut h = harness_size(b, (1, 1), egui::vec2(500.0, 420.0));
    for (chip, n) in [
        ("Tube", 1),
        ("Mechanics (all)", 1),
        ("Lenses", 1),
        ("All", 2),
    ] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, chip)
            .click();
        h.run_steps(3);
        h.get_by_label(&format!("{n} / 2"));
    }
}

/// パネルが狭く札が並ばないときも、名前のボタンと「絞り込み」の中から種類を選べる（種類が見えず、選べないように見えた）
#[test]
fn kinds_can_be_picked_in_a_narrow_panel() {
    use egui::accesskit::Role::Button;
    let _g = serial();
    let mut b = Browser::default();
    let mut tube = lens("Acme", "T-1", f64::NAN);
    (tube.kind, tube.category) = (RowKind::Mech, "tube".into());
    let mut l = lens("Acme", "L-1", 50.0);
    l.category = "lens".into();
    b.list.set_lenses(vec![l, tube]);
    let mut h = harness_size(b, (1, 1), egui::vec2(190.0, 420.0));
    let seen = |h: &Harness<'static, St>, s: &str| {
        let r = h.get_by_role_and_label(Button, s).rect();
        assert!(r.left() >= 0.0 && r.right() <= 190.0, "{s} {r:?}");
    };
    seen(&h, "All ⏷");
    h.get_by_role_and_label(Button, "All ⏷").click();
    h.run_steps(3);
    h.get_by_role_and_label(Button, "Tube").click();
    h.run_steps(3);
    h.get_by_label("1 / 2");
    seen(&h, "Tube ⏷");
    assert!(h
        .query_by_role_and_label(Button, "Mechanics (all)")
        .is_none());
    h.get_by_label("Filters").click();
    h.run_steps(3);
    h.get_by_role_and_label(Button, "Lenses").click();
    h.run_steps(3);
    assert_eq!(
        h.state().b.list.parts.filter.category.as_deref(),
        Some("lens")
    );
    h.get_by_label("Clear all").click();
    h.run_steps(3);
    h.get_by_label("2 / 2");
}

/// 標準の幅で隠れている列の中身（仕様）も、行のどこに乗っても 1 つのツールチップで読める
#[test]
fn row_tooltip_shows_the_hidden_columns() {
    let _g = serial();
    let mut b = Browser::default();
    let mut l = lens("Acme", "L-1", 50.0);
    l.category = "lens".into();
    l.raw = json!({"specs": {"coating": "AR-633", "note": "word ".repeat(60)}});
    b.list.set_lenses(vec![lens("Acme", "L-0", 20.0), l]);
    let mut h = harness_size(b, (1, 1), egui::vec2(190.0, 420.0));
    let row = h
        .get_by_role_and_label(egui::accesskit::Role::Row, "Acme L-1")
        .rect();
    for x in [10.0, 80.0, 150.0] {
        h.hover_at(egui::pos2(100.0, 5.0));
        h.run_steps(5);
        assert!(h.query_by_label("Coating").is_none());
        h.hover_at(egui::pos2(x, row.center().y));
        // 動きが止まってから出る
        for _ in 0..60 {
            h.step();
        }
        // ツールチップの仕様の表の見出し（値は、見えていない列のマスにもある）
        h.get_by_label("Coating");
        // 長い値は折り返す
        let mut note = h.query_all_by_label_contains("word word").map(|n| n.rect());
        assert!(note.any(|r| r.width() < 240.0 && r.height() > 40.0));
    }
}

/// 一覧と選んだ品の境: 上に引くと選んだ品の欄が広がり（一覧に 3 行残る）、下へ引くと 1 行にたたみ、ダブルクリックで既定に
#[test]
fn item_boundary_drags_folds_and_resets() {
    let _g = serial();
    let mut b = many(40);
    b.list.parts.sel = Some(0);
    let mut h = harness_size(b, (1, 1), egui::vec2(260.0, 700.0));
    let y = |h: &Harness<'static, St>| {
        let s = h.state().b.list.parts.prefs.split;
        let add = rect(h, "➕ Add");
        (s, add.top())
    };
    let (s0, y0) = y(&h);
    assert_eq!(s0, None);
    let drag = |h: &mut Harness<'static, St>, from: f32, to: f32| {
        h.drag_at(egui::pos2(130.0, from));
        h.run_steps(1);
        h.hover_at(egui::pos2(130.0, to));
        h.run_steps(1);
        h.drop_at(egui::pos2(130.0, to));
        h.run_steps(3);
    };
    // 境は、選んだ品の欄の一番上（開いているときは名前、たたむと「追加」）のすぐ上
    let grip = |h: &Harness<'static, St>| {
        let name = (h.query_all_by_label_contains("details of Acme P-00"))
            .filter_map(|n| n.accesskit_node().bounding_box())
            .map(|b| b.y0 as f32);
        name.fold(rect(h, "➕ Add").top(), f32::min) - 4.0
    };
    let g = grip(&h);
    drag(&mut h, g, 20.0);
    let (s1, y1) = y(&h);
    assert!(s1.unwrap() > 0.5 && y1 < y0 - 50.0, "{s1:?} {y1} {y0}");
    assert!(rows_seen(&h, y1 - 20.0) >= 3);
    let g = grip(&h);
    drag(&mut h, g, 695.0);
    let (s2, y2) = y(&h);
    assert!(s2 == Some(0.0) && y2 > 660.0, "{s2:?} {y2}");
    let g = grip(&h);
    drag(&mut h, g, 400.0);
    assert!(y(&h).0.unwrap() > 0.2);
}

/// 一覧が読めなかったときは、理由と読み直すボタンを出す（読み直している間は消す）
#[test]
fn catalog_shows_why_the_list_was_not_read() {
    let _g = serial();
    let b = Browser {
        lenses_error: Some("no wasm\n at worker.js".into()),
        glasses_error: Some("no wasm".into()),
        ..Default::default()
    };
    let mut h = harness(b, (1, 1));
    h.get_by_label("Cannot read the catalog: no wasm");
    h.get_by_label("Read again").click_accesskit();
    h.run_steps(2);
    assert_eq!(h.state().acts, ["refresh"]);
    h.state_mut().b.lenses_pending = true;
    h.run_steps(2);
    assert!(h.query_by_label("Read again").is_none());
    let b = Browser {
        glasses_error: Some("no wasm".into()),
        ..Default::default()
    };
    let h = glass_harness(b, egui::vec2(480.0, 200.0));
    h.get_by_label("Cannot read the catalog: no wasm");
}
