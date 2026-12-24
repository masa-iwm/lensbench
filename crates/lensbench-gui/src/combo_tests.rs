//! [`crate::combo`] の試験

use super::*;
use serde_json::json;

#[test]
fn focus_distance() {
    // 鏡が奇数枚の後（像の空間の屈折率が負）は局所の z が逆向き
    let v = serde_json::json!({"bfl": -3.5, "index": {"object": 1.0, "image": -1.0}});
    assert_eq!(paraxial_focus(&v), Some(3.5));
    let v = serde_json::json!({"bfl": 12.0, "index": {"object": 1.0, "image": 1.0}});
    assert_eq!(paraxial_focus(&v), Some(12.0));
    // アフォーカル（無限は JSON で null）
    let v = serde_json::json!({"bfl": null, "index": {"object": 1.0, "image": 1.0}});
    assert_eq!(paraxial_focus(&v), None);
}

/// 構成を重ねた layout では光線の色は構成ごと、1 つなら視野ごと
#[test]
fn ray_color_by_config() {
    let ray = |f: u64, c: u64| json!({ "field": f, "cfg": c, "pts": [[0.0, 0.0], [1.0, 0.0]] });
    let one = LayoutData::parse(&json!({ "rays": [ray(2, 0)], "configs": [] }));
    assert_eq!(one.rays[0].0, 2);
    let two = LayoutData::parse(&json!({
        "rays": [ray(2, 0), ray(2, 1)], "configs": ["TT", "RR"]
    }));
    assert_eq!(two.rays.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(two.configs, ["TT", "RR"]);
}
/// 前の絞り（半径 2、後の間隔 gap）の後に要素のブロック（後の空気の厚さと）を並べた開いた文書
fn elems_doc(gap: f64, elems: Vec<(Value, f64)>) -> lensbench_project::Project {
    let mut blocks = vec![
        json!({"type": "stop", "semi": 2.0}),
        json!({"type": "air", "t": gap}),
    ];
    for (b, t) in elems {
        blocks.push(b);
        blocks.push(json!({"type": "air", "t": t}));
    }
    test_doc(json!({"type": "epd", "value": 4.0}), blocks)
}

/// 文書 p の serve の layout（試験はスレッドで並べて回るので、ファイルは呼ぶたびに別の名前）
fn layout_of(p: &lensbench_project::Project) -> Result<Value, String> {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let f = std::env::temp_dir().join(format!("lensbench-ct-{}-{n}.json", std::process::id()));
    lensbench_core::vfs::write(&f, serde_json::to_string(p).unwrap()).unwrap();
    let gd = crate::expect::root().join("tests/glass");
    let v = lensbench_engine::Session::new()
        .preview_layout(
            &json!({ "file": f.display().to_string(), "glass_dirs": [gd.display().to_string()] }),
            &json!({}),
        )
        .map_err(|e| e.to_string());
    lensbench_core::vfs::remove_file(&f).ok();
    v
}

/// 文書 p の頭が前の絞り（id の無い絞り）
fn has_lead(p: &lensbench_project::Project) -> bool {
    matches!(p.blocks.first(), Some(lensbench_project::Block::Stop { id, .. }) if id.is_empty())
}

/// 文書 p の要素ごとの図の面の範囲
fn spans_of(p: &lensbench_project::Project) -> Vec<Option<[usize; 2]>> {
    let d = LayoutData::parse(&layout_of(p).unwrap());
    d.spans_for(&TestWin::new(p.clone()).win().rows.ids(), has_lead(p))
}

/// 寸法 g を図・欄・キーで変えられるか（[`View::gap_to`] が編集を積むか）
fn can_gap(w: &TestWin, solved: &[SolvedGap], g: usize) -> bool {
    let mut v = View {
        solved: solved.to_vec(),
        ..Default::default()
    };
    v.gap_to(w.win(), g, w.gap(g).unwrap_or(0.0) + 1.0);
    !v.edits.is_empty()
}

/// 玉 2 枚（後の空気 5 mm）の窓
fn two_lenses() -> TestWin {
    TestWin::new(lens_doc(2.5, 2.0, &[5.0, 5.0]))
}

/// xz 面の図: plane で縦が x と分かり、矢印・ドラッグの偏心・傾きは x の向き
#[test]
fn xz_plane_moves_x() {
    let d = LayoutData::parse(&json!({ "plane": "xz" }));
    assert!(d.xz && !LayoutData::parse(&json!({})).xz);
    let mut w = TestWin::new(lens_doc(2.5, 2.0, &[5.0]));
    let mut v = View {
        xz: true,
        ..Default::default()
    };
    v.nudge_key(0, 0.5, 2.0);
    w.take(&mut v);
    let place = |w: &TestWin| (w.item("L1", "decenter"), w.item("L1", "tilt"));
    assert_eq!(place(&w), (json!([0.5, 0.0]), json!([0.0, -2.0, 0.0])));
    let mut v = View::default();
    v.nudge_key(0, 0.5, 2.0);
    w.take(&mut v);
    assert_eq!(place(&w), (json!([0.5, 0.5]), json!([2.0, -2.0, 0.0])));
}
/// 要素の面の範囲はブロックの id で引く（名前の無い BS が続いても、群の中でも）。OFF の要素（空の id）は None、
/// 往路で 2 度通るブロックは前の要素より後の通り
#[test]
fn spans_for_uses_block_ids() {
    let d = LayoutData {
        blocks: vec![
            ("L1".into(), vec![[2, 3]]),
            ("BS1".into(), vec![[4, 8]]),
            ("BS2".into(), vec![[10, 14]]),
            ("M1".into(), vec![[15, 15], [1, 1]]),
        ],
        ..Default::default()
    };
    let ids: Vec<String> = ["L1", "", "BS1", "BS2", "M1"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(
        d.spans_for(&ids, false),
        vec![
            Some([2, 3]),
            None,
            Some([4, 8]),
            Some([10, 14]),
            Some([15, 15])
        ]
    );
}

#[test]
fn cube_from_prism_with_repeated_corner() {
    let p = [
        [16.0, -39.05],
        [28.7, -26.35],
        [16.0, -26.35],
        [16.0, -26.35 + 1e-12],
    ];
    assert!(cube_of_prism(&p).is_some());
}
/// 開口・遮蔽: 空気中の面の開口になり、serve で系にできて図の要素に当たる
#[test]
fn aperture_block_builds() {
    let mut elems = vec![(test_lens("L1"), 10.0)];
    for (k, (shape, dy)) in [
        (ApShape::Obscuration, 0.0),
        (ApShape::Rect, 0.5),
        (ApShape::Circle, 0.0),
        (ApShape::Spider, 0.0),
    ]
    .into_iter()
    .enumerate()
    {
        let mut a = Block::new(ElemKind::Aperture);
        let ap = ApData {
            shape,
            half: [3.0, 1.5],
            ..ApData::DEFAULT
        };
        a.set_ap(ap, 1.0, [0.0, dy]);
        elems.push((a.block(&format!("A{}", k + 1)), 5.0));
    }
    let p = elems_doc(2.0, elems);
    let proj = serde_json::to_value(&p).unwrap();
    let b = proj["blocks"].as_array().unwrap();
    let ap: Vec<&Value> = b.iter().filter(|x| x["type"] == "surfaces").collect();
    assert_eq!(ap.len(), 4);
    assert_eq!(ap[0]["surfaces"][0]["aperture"]["type"], "obscuration");
    let sp = &ap[3]["surfaces"][0]["aperture"];
    assert_eq!(sp["type"], "spider");
    assert_eq!(
        (sp["width"].as_f64(), sp["arms"].as_u64()),
        (Some(1.0), Some(4))
    );
    assert_eq!(ap[1]["surfaces"][0]["aperture"]["dy"], 0.5);
    assert_eq!(ap[1]["surfaces"][0]["aperture"]["hx"], 3.0);
    let spans = spans_of(&p);
    assert_eq!(spans.len(), 5);
    assert!(spans.iter().all(Option::is_some), "{spans:?}");
}

/// 組合せの要素で作れなかったブロック: 3 面の自作の玉（貼り合わせ）、面の並び（Jones 面・座標ブレーク）、
/// .zmx の面の範囲の取り込み。どれも系になり、要素ごとに図の面の範囲が当たる
#[test]
fn multi_surface_blocks_build() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut l = Block::new(ElemKind::Lens);
    l.set_custom(&CustomLens {
        r1: 40.0,
        r2: -30.0,
        t: 5.0,
        ..l.custom()
    });
    let mut rows = l.lens_rows();
    rows[1].t = 2.0;
    rows[1].glass = "F2".into();
    rows.push(SurfRow {
        radius: -100.0,
        semi: 12.7,
        glass: "ignored".into(),
        t: 9.0,
        ..Default::default()
    });
    l.set_lens_rows(&rows);
    let mut sf = Block::new(ElemKind::Surfaces);
    sf.set_surf_rows(&[
        SurfRow {
            kind: SurfKind::Jones,
            jones: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            t: 1.0,
            ..Default::default()
        },
        SurfRow {
            kind: SurfKind::Coordbrk,
            cb: [0.0, 0.0, 1.0, 0.0, 0.0],
            order: 1,
            ..Default::default()
        },
    ]);
    let z = Block::new_zmx_range(&root.join("tests/refs/A0/system.zmx").display().to_string());
    let doc = |z: &Block| {
        let blocks = [
            (l.block("L1"), 10.0),
            (sf.block("S1"), 10.0),
            (z.block("Z1"), 30.0),
        ]
        .into_iter()
        .flat_map(|(b, t)| [b, json!({"type": "air", "t": t})])
        .collect();
        test_doc(json!({"type": "epd", "value": 4.0}), blocks)
    };
    let p = doc(&z);
    let proj = serde_json::to_value(&p).unwrap();
    let b = proj["blocks"].as_array().unwrap();
    // 範囲に絞りのある .zmx の取り込みを前の絞りなしで並べた文書: doc_open::open は前の絞りを足さずに開く
    // （取り込みの絞りを使う）
    assert!(!has_lead(&p));
    let lens = &b[0]["source"]["surfaces"];
    assert_eq!(lens.as_array().unwrap().len(), 3);
    assert_eq!(lens[1]["medium"], "F2");
    // 最後の面の後は空気（ガラス・厚さは書かない）
    assert!(lens[2]["medium"].is_null() && lens[2]["t"].is_null());
    assert_eq!(b[2]["surfaces"][0]["action"]["jones"]["matrix"][0], 1.0);
    assert_eq!(b[2]["surfaces"][1]["coordinate_break"]["tilt"][0], 1.0);
    // 偏光子・波長板の行は project の書き方で読める
    let pol = SurfRow {
        kind: SurfKind::Polarizer,
        axis_deg: 30.0,
        extinction_ratio: 1000.0,
        ..Default::default()
    };
    let wp = SurfRow {
        kind: SurfKind::Waveplate,
        ..Default::default()
    };
    let none = SurfRow {
        kind: SurfKind::Polarizer,
        ..Default::default()
    };
    // 複屈折材の波長板（1 材・2 材の組）
    let mut quartz = SurfRow {
        kind: SurfKind::Waveplate,
        wp_material: "QUARTZ".into(),
        ..Default::default()
    };
    let wp_of = |r: &SurfRow| {
        let q: lensbench_project::SurfSpec = serde_json::from_value(r.json()).unwrap();
        match q.action {
            Some(lensbench_project::SurfAction::Waveplate(w)) => w,
            a => panic!("{a:?}"),
        }
    };
    let w = wp_of(&quartz);
    assert_eq!(
        (w.material.as_deref(), w.thickness_mm),
        (Some("QUARTZ"), None)
    );
    quartz.wp_thickness = 0.4;
    quartz.wp_material2 = "MGF2".into();
    quartz.wp_thickness2 = 0.3;
    let w = wp_of(&quartz);
    assert!(w.material.is_none());
    assert_eq!(w.plates.len(), 2);
    assert_eq!(
        (w.plates[1].material.as_str(), w.plates[1].axis_deg),
        ("MGF2", 90.0)
    );
    assert_eq!(
        pol.json()["action"]["polarizer"]["extinction_ratio"],
        1000.0
    );
    assert!(none.json()["action"]["polarizer"]
        .get("extinction_ratio")
        .is_none());
    for r in [&pol, &wp, &none] {
        let q: lensbench_project::SurfSpec = serde_json::from_value(r.json()).unwrap();
        assert!(
            matches!(
                q.action,
                Some(
                    lensbench_project::SurfAction::Polarizer(_)
                        | lensbench_project::SurfAction::Waveplate(_)
                )
            ),
            "{:?}",
            r.json()
        );
    }
    assert_eq!(b[2]["surfaces"][1]["coordinate_break"]["order"], 1);
    assert_eq!(b[4]["type"], "import");
    let f = &b[4]["source"]["file"];
    assert!(f["from"].is_null() && f["config"].is_null());
    assert_eq!(b[4]["stop"], 4);
    // 範囲に .zmx の絞り（A0 は面 5）が無い取り込みも系になる
    assert_eq!(zmx_stop_info(z.source_file()).map(|x| x.0), Some(5));
    let mut short = z.clone();
    short.set_range([1, 3]);
    assert!(!short.range_has_stop());
    let spans = spans_of(&p);
    assert!(spans.iter().all(Option::is_some), "{spans:?}");
    let ps = doc(&short);
    assert!(layout_of(&ps).is_ok(), "{:?}", layout_of(&ps));
    // 貼り合わせの玉は 3 面
    let s0 = spans[0].unwrap();
    assert_eq!(s0[1] - s0[0], 2, "{spans:?}");
}

mod lock_tests {
    use super::*;

    /// ロックは中身だけ、「位置も」を付けると後の間隔も変えられない
    #[test]
    fn lock_place_blocks_gap() {
        let mut w = two_lenses();
        w.apply(FigAct::Lock(0)).unwrap();
        assert!(can_gap(&w, &[], 0));
        let mut v = w.v.clone();
        v.set_lock("L1", true, true);
        let w = TestWin::with_view(w.p.clone(), v);
        assert!(w.win().rows.fixed(0));
        assert!(!can_gap(&w, &[], 0));
        assert!(can_gap(&w, &[], 1));
    }
}

/// 像空間がガラスの .zmx（液浸など）は要素に分かれ、最後の間隔を像空間の媒質で満たす（空気の間隔の medium）。像空間のガラスは
/// 展開した系に残り、後ろに要素を足すと「その媒質の中」の注意が出る。まるごとの .zmx の取り込みは反転できない（反転の欄を
/// 出さず、R キーでも反転の印を立てない）
#[test]
fn image_space_glass_zmx_fills_the_last_gap() {
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let b = std::fs::read(root.join("tests/refs/A0/system.zmx")).unwrap();
    let u: Vec<u16> = b[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let t = String::from_utf16(&u).unwrap();
    let at = t.find("SURF 8\r\n").unwrap();
    let k = at + t[at..].find("  DISZ 0\r\n").unwrap() + "  DISZ 0\r\n".len();
    let t = format!(
        "{}  GLAS N-SK16 0 0 1.5 40 0 0 0 0 0 0 \r\n{}",
        &t[..k],
        &t[k..]
    );
    let dir = std::env::temp_dir().join(format!("lb-gui-ima-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.zmx");
    let mut out = vec![0xff, 0xfe];
    out.extend(t.encode_utf16().flat_map(u16::to_le_bytes));
    std::fs::write(&f, out).unwrap();
    let gd = vec![root.join("tests/glass")];
    let (pr, _) = lensbench_docedit::doc_from::zmx_doc(&f, &gd, &[]).unwrap();
    let mut w = TestWin::new(pr.clone());
    assert!(w.win().len() > 1);
    let types: Vec<Value> = pr
        .blocks
        .iter()
        .map(|b| serde_json::to_value(b).unwrap())
        .collect();
    assert!(!types.iter().any(|b| b["type"] == "import"));
    assert_eq!(types.last().unwrap()["medium"], "N-SK16");
    let env = lensbench_project::Env::in_dir(&dir, &gd, None);
    let e = lensbench_project::expand(&pr, &env, &Default::default()).unwrap();
    let in_medium = |e: &lensbench_project::Expansion| {
        e.notes
            .iter()
            .any(|n| n.text.contains("sits in that medium"))
    };
    assert!(!in_medium(&e), "{:?}", e.notes);
    let s = e.system;
    // 後ろに玉を足すと、玉はガラスの中にある（空気を入れない）ので注意
    let at = w.win().len();
    w.apply(FigAct::Edit(FigEdit::Insert {
        at,
        pick: Box::new(Block::new(ElemKind::Lens)),
        air: 5.0,
        split: false,
        lock: false,
    }))
    .unwrap();
    let ed = lensbench_project::expand(&w.p, &env, &Default::default()).unwrap();
    assert!(in_medium(&ed), "{:?}", ed.notes);
    assert!(s.surfaces[s.image() - 1].mat.is_medium() && !s.surfaces[s.image() - 1].mat.is_air());
    // まるごとの取り込み（分けられない .zmx に使う）は反転できない
    let s0 = lensbench_formats::zmx::load_with(
        &f,
        &lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: gd.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    let p0 = lensbench_project::zmx_project(std::slice::from_ref(&s0), "a.zmx").unwrap();
    let w = TestWin::new(lensbench_docedit::doc_open::open(&p0, &dir).unwrap());
    let b =
        w.p.blocks
            .iter()
            .map(|b| serde_json::to_value(b).unwrap())
            .find(|b| b["type"] == "import")
            .expect("import");
    let z = lensbench_docedit::doc_from::block_of(&b).unwrap();
    assert_eq!(z.kind(), ElemKind::ZmxRange);
    assert!(!z.can_reverse());
    // R キー: 反転できない要素は印を立てない
    let mut view = View::default();
    view.select(0);
    let ctx = egui::Context::default();
    let mut input = egui::RawInput::default();
    input.events.push(egui::Event::Key {
        key: egui::Key::R,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = ctx.run_ui(input, |root| {
        egui::CentralPanel::default().show(root, |ui| keys(ui, w.win(), &mut view));
    });
    assert!(view.edits.is_empty(), "{:?}", view.edits.len());
}

/// 欄で書けない玉（中に Jones の面）は R のキーでも反転しない（窓の「反転」と同じ）
#[test]
fn r_key_skips_blocks_the_fields_cannot_write() {
    let v = serde_json::json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "fields": { "points": [[0, 0]] }, "blocks": [
        { "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
        { "type": "lens", "id": "A", "source": { "surfaces": [
            { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5,
              "action": { "jones": { "matrix": [0, 0, 1, 0, 1, 0, 0, 0] } } },
            { "radius": -20, "semi": 5 }] } },
        { "type": "air", "t": 30 }] });
    let w = TestWin::new(lensbench_docedit::doc_open::open(&v, std::path::Path::new("/")).unwrap());
    let k = w
        .win()
        .rows
        .rows
        .iter()
        .position(|r| r.id == "A")
        .expect("row A");
    let mut view = View::default();
    view.select(k);
    let ctx = egui::Context::default();
    let mut input = egui::RawInput::default();
    input.events.push(egui::Event::Key {
        key: egui::Key::R,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = ctx.run_ui(input, |root| {
        egui::CentralPanel::default().show(root, |ui| keys(ui, w.win(), &mut view));
    });
    assert!(view.edits.is_empty(), "{:?}", view.edits.len());
}

/// ソルブ・ピックアップで決まる寸法は変えない（欄・キー・ドラッグとも View::gap_to を通る）。前の間隔が決まる要素は
/// 光軸に沿って動かさない
#[test]
fn solved_gaps_are_not_edited() {
    let w = two_lenses();
    let solved = vec![SolvedGap {
        gap: 0,
        value: 45.6,
        mark: 'S',
        what: "Solve: marginal_height 0".into(),
    }];
    assert!(!can_gap(&w, &solved, 0));
    assert!(can_gap(&w, &solved, 1));
    assert!(can_gap(&w, &[], 0));
    let mut v = View {
        solved,
        ..Default::default()
    };
    assert!(v.before_solved(1) && !v.before_solved(0));
    // 数字のクリックでも書き換えの欄を出さない（選ぶだけ）
    v.start_edit(w.win(), 0);
    assert_eq!((v.dim, v.edit.is_none()), (Some(0), true));
    v.start_edit(w.win(), 1);
    assert!(v.edit.is_some());
    assert!(SolvedGap::find(&v.solved, 0)
        .unwrap()
        .reason()
        .contains("Solve: marginal_height 0"));
}

/// 自作の玉・平板の半径は 0（径を書かない）まで下げられる（Alt+↓ で下限に止まる）。絞りなどは今のまま 0.001 が下限
#[test]
fn custom_semi_diameter_can_go_back_to_zero() {
    use egui_kittest::kittest::{by, Queryable};
    let _g = crate::serve_lock();
    crate::i18n::set(lensbench_gui_base::i18n::Lang::En);
    let w = two_lenses();
    let mut e = ef::draft(&w.p, &w.v, "L1").unwrap();
    let mut c = e.pick.custom();
    c.semi = 0.05;
    e.pick.set_custom(&c);
    let mut h = egui_kittest::Harness::builder()
        // 試験の機械には日本語のフォント（▲ ↑ などを持つ）が無いことがある。egui 0.37 の kittest は既定で欠けた字に panic する
        .allow_missing_glyphs()
        .with_size(egui::vec2(400.0, 120.0))
        .build_ui_state(
            |ui, e: &mut ElemDoc| {
                let cx = RowCx {
                    k: 0,
                    id: "L1",
                    coats: &[],
                };
                let semi = |e: &ElemDoc| {
                    let all = ef::kind_rows(e).into_iter();
                    all.filter(|r| r.name == "Semi-diameter").collect()
                };
                rows_ui::list(ui, e, &cx, semi);
            },
            e,
        );
    h.run_steps(1);
    h.get(by().role(egui::accesskit::Role::SpinButton)).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(h.state().pick.custom().semi, 0.0);
}

/// 座標ブレークの状態の値は、状態の表の行に座標ブレークの番号で出る（無視と、0 でない偏心の並びだけ）
#[test]
fn state_coordbrk_rows() {
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
          { "type": "surfaces", "id": "S", "surfaces": [{ "coordinate_break": { "decenter": [0, 0], "tilt": [0, 0, 0] } }] },
          { "type": "air", "t": 30 }],
        "states": [
          { "name": "A", "set": { "S": { "surface_edits": [
              { "coordinate_break": 0, "set": { "ignore": true } },
              { "coordinate_break": 0, "set": { "coordinate_break": {"decenter": [0.5, 0], "tilt": [0, 0, 0]} } }] } } },
          { "name": "B" }] });
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let p = lensbench_docedit::doc_open::open(&v, &root).unwrap();
    // 表の行: 座標ブレークの無視と、偏心 dx（0 でない並びの番号だけ）
    let d = lensbench_gui_model::state_table::McDoc::of(&p, None, &Default::default());
    let rows: Vec<String> =
        lensbench_gui_model::state_table::add::shown_rows(&d, &Default::default())
            .iter()
            .map(|it| it.label(&d))
            .collect();
    assert!(
        rows.iter().any(|r| r.contains("coordinate break 1 ignore")),
        "{rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.contains("coordinate break 1 dx")),
        "{rows:?}"
    );
    assert!(
        !rows.iter().any(|r| r.contains("coordinate break 1 dy")),
        "{rows:?}"
    );
}

/// 同じフレームで動かす・寸法のキーが続いても、寸法は前に積んだ編集の後の値から足す
#[test]
fn gap_keys_see_edits_of_the_same_frame() {
    let mut w = two_lenses();
    let g0 = w.gap(0).unwrap();
    let mut v = View::default();
    v.push(FigEdit::Shift { k: 0, d: 1.0 });
    v.gap_by(w.win(), 0, 0.5);
    w.take(&mut v);
    assert!((w.gap(0).unwrap() - (g0 - 0.5)).abs() < 1e-12);
}

/// 「＋」で足した要素の後の空気は種類の初めの値（`ElemKind::new_air`）。空の文書に種類ごとに 1 つ
#[test]
fn inserted_elements_start_with_their_kind_air() {
    use crate::combo::{Block, ElemKind};
    for k in [
        ElemKind::Mirror,
        ElemKind::ZmxRange,
        ElemKind::Stop,
        ElemKind::Splitter,
        ElemKind::Aperture,
        ElemKind::Lens,
    ] {
        let mut w = TestWin::new(lensbench_docedit::doc_open::empty());
        let mut v = View::default();
        let doc = lensbench_docedit::doc_view::DocView::default();
        let place = lensbench_docedit::selection::Place::End;
        let (edits, _) =
            lensbench_docedit::fig_edit::add_edits(&doc, place, Block::new(k), k.new_air(), false);
        v.edits.extend(edits.into_iter().map(FigAct::Edit));
        w.take(&mut v);
        assert_eq!(w.win().rows.air(0), Some(k.new_air()), "{k:?}");
    }
}

/// 玉 2 枚の組合せの 3D の図の答え
fn layout3d_answer() -> lensbench_engine::Answer {
    let p = lens_doc(2.5, 2.0, &[5.0, 5.0]);
    let f = std::env::temp_dir().join(format!("lensbench-ct3d-{}.json", std::process::id()));
    lensbench_core::vfs::write(&f, serde_json::to_string(&p).unwrap()).unwrap();
    let load = lensbench_engine::LoadReq {
        file: f.clone(),
        glass_dirs: vec![crate::expect::root().join("tests/glass")],
        ..Default::default()
    };
    let opts = lensbench_engine::LayoutReq {
        plane: lensbench_engine::layout::View::D3,
        ..Default::default()
    };
    let a = lensbench_engine::Session::new()
        .preview(&load, &opts)
        .unwrap();
    lensbench_core::vfs::remove_file(&f).ok();
    a
}

/// 型のままの 3D の図と、serve の JSON から読んだ図は同じ（座標は JSON の丸め 0.1 µm まで）
#[test]
fn layout3d_typed_matches_json() {
    let a = layout3d_answer();
    let v = a.clone().into_json().unwrap();
    let (typed, json) = (
        LayoutAnswer::new(Value::Null, Some(a)),
        LayoutAnswer::new(v.clone(), None),
    );
    assert_eq!(typed.json(), json.json());
    let (typed, json) = (typed.data, json.data);
    assert_eq!(typed.plates, json.plates);
    assert_eq!(typed.blocks, json.blocks);
    assert_eq!(typed.stop, json.stop);
    assert!(typed.rays.is_empty() && json.rays.is_empty());
    let (s, t) = (typed.d3.unwrap(), json.d3.unwrap());
    assert!(!s.meshes.is_empty() && !s.rays.is_empty());
    assert_eq!(s.meshes.len(), t.meshes.len());
    let close = |a: &[[f32; 3]], b: &[[f32; 3]]| {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(p, q)| (0..3).all(|i| (p[i] - q[i]).abs() < 1e-4))
    };
    for (m, n) in s.meshes.iter().zip(&t.meshes) {
        assert_eq!(
            (&m.kind, &m.name, m.surfaces, &m.tris),
            (&n.kind, &n.name, n.surfaces, &n.tris)
        );
        assert!(close(&m.pos, &n.pos), "{}", m.name);
    }
    assert_eq!(s.rays.len(), t.rays.len());
    for (r, q) in s.rays.iter().zip(&t.rays) {
        assert_eq!(r.0, q.0);
        assert!(close(&r.1, &q.1));
    }
    assert!((0..3).all(|i| (s.center[i] - t.center[i]).abs() < 1e-4));
}

/// P19 の L1（自作の玉）をカタログの玉に、tube を別の長さのチューブに差し替える。id・後の空気・保持・座・置く所は
/// 残り、文書は手で書いたプロジェクト（L1 をカタログの品、tube の item を替えたもの）を開いたものと同じ
#[test]
fn replace_keeps_settings_and_matches_hand_written() {
    use crate::combo_doc::ComboDoc;
    let _g = crate::serve_lock();
    crate::i18n::set(lensbench_gui_base::i18n::Lang::En);
    let ex = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let dir = ex.join("projects");
    let text = std::fs::read_to_string(dir.join("P19_tube_cage.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut d = ComboDoc::of_json(&v, &dir);
    // 長さ 50 のチューブを足したカタログ（試験ごとに別の名前）
    let tmp = std::env::temp_dir().join(format!("lensbench-replace-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut cat: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(ex.join("lenses/LBP/parts.json")).unwrap())
            .unwrap();
    let mut t50 = cat["items"]["TUBE-25-30"].clone();
    t50["mech"]["length"] = 50.into();
    t50["mech"]["bores"][0]["z1"] = 50.into();
    cat["items"]["TUBE-25-50"] = t50;
    let cat_path = tmp.join("parts.json");
    std::fs::write(&cat_path, cat.to_string()).unwrap();
    let cat_s = cat_path.display().to_string();

    let ids = d.view().ids();
    let k = ids.iter().position(|x| x == "L1").unwrap();
    let air = d.view().air(k);
    let lens = LensRow {
        vendor: "LB".into(),
        part: "SL-254-50".into(),
        source: Some(cat_s.clone().into()),
        kind: RowKind::Lens,
        efl: 50.0,
        diameter: 25.4,
        thickness: 5.0,
        pieces: 1,
        ..Default::default()
    };
    let (msg, e) = d.target().replace_row(k, &lens).unwrap();
    d.apply_cat(e);
    assert!(
        msg.starts_with("Replaced ") && msg.ends_with("LB SL-254-50"),
        "{msg}"
    );
    let b = lensbench_project::doc_ops::find_block(&d.truth_ref().blocks, "L1");
    let b = serde_json::to_value(b.expect("block")).unwrap();
    assert_eq!(
        (&b["type"], &b["source"]["user"]["item"], d.view().air(k)),
        (&json!("import"), &json!("SL-254-50"), air)
    );
    let tube = LensRow {
        part: "TUBE-25-50".into(),
        source: Some(cat_s.clone().into()),
        kind: RowKind::Mech,
        ..Default::default()
    };
    let (_, e) = d.target().replace_mech("tube", &tube).unwrap();
    d.apply_cat(e);
    // 機構部品でない行・玉でない要素は差し替えない
    assert!(d.target().replace_mech("tube", &lens).is_err());
    assert!(d.target().replace_mech("nope", &tube).is_err());
    let stop = ids.iter().position(|x| x == "stop").unwrap();
    assert!(d.target().replace_row(stop, &lens).is_err());

    let mut hand = v.clone();
    let b = hand["blocks"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|b| b["id"] == "L1")
        .unwrap();
    *b = json!({ "type": "import", "id": "L1", "source": {"user": {"path": cat_s, "item": "SL-254-50"}} });
    hand["mechanics"][0]["source"] = json!({ "user": { "path": cat_s, "item": "TUBE-25-50" } });
    let want = ComboDoc::of_json(&hand, &dir);
    assert_eq!(d.project_now(), want.project_now());
    let m = &d.truth_ref().mechanics[0];
    assert_eq!((m.at(), m.holds.clone()), ("stop", vec!["L1".to_string()]));
    // 差し替えた文書で系ができる（保持する L1 はユーザーカタログの品になった）
    let f = tmp.join("p.json");
    std::fs::write(&f, d.project_now().to_string()).unwrap();
    let gd = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass");
    let lay = lensbench_engine::Session::new()
        .preview_layout(
            &json!({ "file": f.display().to_string(), "glass_dirs": [gd.display().to_string()] }),
            &json!({}),
        )
        .unwrap();
    assert_eq!(lay["mechs"].as_array().map(Vec::len), Some(2), "{lay}");
    std::fs::remove_dir_all(&tmp).ok();
}
