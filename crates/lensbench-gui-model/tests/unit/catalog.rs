//! カタログの部品とガラスの一覧（行・絞り込み・説明・断面の文書・足す要素）

use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::Block;
use lensbench_gui_base::parts::{FitFilter, FitMode, LensFilter, LensSort, Range, Sign};
use lensbench_gui_model::catalog::*;
use serde_json::{json, Value};

fn lens(v: &str, p: &str, efl: f64, d: f64) -> LensRow {
    LensRow {
        vendor: v.into(),
        part: p.into(),
        efl,
        diameter: d,
        thickness: 3.0,
        glasses: vec!["N-BK7".into()],
        pieces: 1,
        ..Default::default()
    }
}

fn glass(c: &str, n: &str) -> GlassRow {
    GlassRow {
        catalog: c.into(),
        name: n.into(),
        ..Default::default()
    }
}

/// 一覧の絞り込みの結果は使い回すが、条件・並べ方・一覧が変われば作り直す
#[test]
fn list_cache_follows_filter_and_rows() {
    let mut b = List::default();
    b.set_lenses(vec![
        lens("LB", "A", 50.0, 25.4),
        lens("TL", "B", -30.0, 12.7),
    ]);
    assert_eq!(*b.lens_idx(), [0, 1]);
    assert_eq!(*b.lens_meta().0, ["LB", "TL"]);
    b.parts.filter.sign = Sign::Negative;
    assert_eq!(*b.lens_idx(), [1]);
    b.parts.filter.sign = Sign::Any;
    b.parts.sort = LensSort::Efl;
    assert_eq!(*b.lens_idx(), [1, 0]);
    b.parts.desc = true;
    assert_eq!(*b.lens_idx(), [0, 1]);
    // 同じ件数の別の一覧に入れ替えても作り直す
    b.set_lenses(vec![lens("ZZ", "C", 10.0, 5.0), lens("ZZ", "D", 20.0, 5.0)]);
    assert_eq!(*b.lens_idx(), [1, 0]);
    assert_eq!(*b.lens_meta().0, ["ZZ"]);
    let g = |name: &str, catalog: &str| GlassRow {
        name: name.into(),
        catalog: catalog.into(),
        ..Default::default()
    };
    b.set_glasses(vec![g("N-BK7", "SCHOTT"), g("S-BSL7", "OHARA")]);
    assert_eq!(*b.glass_cats(), ["OHARA", "SCHOTT"]);
    assert_eq!(*b.glass_idx(), [0, 1]);
    b.glass_q.catalog = "OHARA".into();
    assert_eq!(*b.glass_idx(), [1]);
}

/// カタログの軸外放物面鏡: 品の軸外の距離をブロックに写し、折り曲げは無く（向きは面から）、後ろの空気は反射焦点距離。
/// 詳細の行も軸外の距離と角
#[test]
fn catalog_off_axis_mirror_is_placed_at_its_focus() {
    let r = LensRow {
        vendor: "TL".into(),
        part: "OAP".into(),
        efl: 50.8,
        diameter: 25.4,
        mirror: Some((-50.8, -1.0)),
        kind: RowKind::Mirror,
        raw: json!({ "off_axis": [0.0, 50.8], "off_axis_deg": 90.0, "specs": { "aoi_deg": 45 } }),
        ..Default::default()
    };
    let (p, air, _) = pick_from(&r);
    let b = serde_json::to_value(p.out_block("m")).unwrap();
    assert_eq!(b["off_axis"], json!([0.0, 50.8]), "{b}");
    assert!(b.get("fold").is_none(), "{b}");
    assert_eq!(air, 50.8);
    let t = row_detail(&r);
    assert!(t.contains("90") && t.contains("50.8"), "{t}");
    // 放物面でない軸外の鏡（一覧の行に off_axis_deg が無い）: efl は近軸の値なので空気にせず、軸外角も出さない
    let r = LensRow {
        efl: 25.4,
        mirror: Some((-50.8, 0.0)),
        raw: json!({ "off_axis": [0.0, 10.0] }),
        ..r
    };
    let (p, air, _) = pick_from(&r);
    let b = serde_json::to_value(p.out_block("m")).unwrap();
    assert_eq!(b["off_axis"], json!([0.0, 10.0]), "{b}");
    assert_ne!(air, 25.4);
    let t = row_detail(&r);
    assert!(
        !t.contains("NaN") && !t.contains('°') && t.contains("10"),
        "{t}"
    );
}

/// カタログの鏡の折り曲げの既定: 平面鏡は 45°、曲率のある鏡は 0°。品の仕様の入射角 aoi_deg があればそれ
/// （範囲は、平面鏡は 45° が入ればそのまま、ほかは下の端）
#[test]
fn catalog_mirror_fold_follows_curvature_and_aoi() {
    let fold = |radius: f64, aoi: Option<Value>| {
        let mut raw = json!({});
        if let Some(a) = aoi {
            raw["specs"] = json!({ "aoi_deg": a });
        }
        let r = LensRow {
            vendor: "TL".into(),
            part: "M".into(),
            mirror: Some((radius, 0.0)),
            kind: RowKind::Mirror,
            raw,
            ..Default::default()
        };
        let (p, ..) = pick_from(&r);
        // 0° は既定の値なので書かない
        match serde_json::to_value(p.out_block("m")).unwrap()["fold"].clone() {
            Value::Null => json!([0.0, 0.0]),
            f => f,
        }
    };
    // カタログの一覧は平面鏡を半径 0 で出す（無限大も平面）
    assert_eq!(fold(0.0, None), json!([45.0, 0.0]), "flat (radius 0)");
    assert_eq!(fold(f64::INFINITY, None), json!([45.0, 0.0]), "flat");
    assert_eq!(
        fold(0.0, Some(json!([45, 0]))),
        json!([45.0, 0.0]),
        "reversed range"
    );
    assert_eq!(
        fold(0.0, Some(json!(120))),
        json!([90.0, 0.0]),
        "out of 0–90°"
    );
    assert_eq!(fold(-50.0, None), json!([0.0, 0.0]), "concave");
    assert_eq!(fold(200.0, None), json!([0.0, 0.0]), "convex");
    assert_eq!(
        fold(f64::INFINITY, Some(json!(0))),
        json!([0.0, 0.0]),
        "flat at 0°"
    );
    assert_eq!(
        fold(f64::INFINITY, Some(json!([0, 45]))),
        json!([45.0, 0.0]),
        "flat 0–45°"
    );
    assert_eq!(
        fold(f64::INFINITY, Some(json!([0, 20]))),
        json!([0.0, 0.0]),
        "flat 0–20°"
    );
    assert_eq!(
        fold(-1000.0, Some(json!(5))),
        json!([5.0, 0.0]),
        "concave at 5°"
    );
    assert_eq!(
        fold(-1000.0, Some(json!([0, 20]))),
        json!([0.0, 0.0]),
        "concave 0–20°"
    );
}

#[test]
fn lens_filter_and_sort() {
    let rows = vec![
        lens("A", "P50", 50.0, 25.4),
        lens("A", "N25", -25.0, 12.7),
        lens("B", "P100", 100.0, 25.4),
        lens("B", "BAD", f64::NAN, 10.0),
    ];
    let mut q = LensFilter::default();
    assert_eq!(
        filter_lenses(&rows, &q, LensSort::Efl, false),
        vec![1, 0, 2, 3]
    );
    assert_eq!(
        filter_lenses(&rows, &q, LensSort::Efl, true),
        vec![3, 2, 0, 1]
    );
    q.sign = Sign::Positive;
    assert_eq!(
        filter_lenses(&rows, &q, LensSort::Vendor, false),
        vec![0, 2]
    );
    q.sign = Sign::Any;
    q.efl = Range {
        min: Some(40.0),
        max: None,
    };
    assert_eq!(
        filter_lenses(&rows, &q, LensSort::Vendor, false),
        vec![0, 2]
    );
    q.efl = Range::default();
    q.text = "b p1".into();
    assert_eq!(filter_lenses(&rows, &q, LensSort::Vendor, false), vec![2]);
    q.text = "bk7".into();
    q.vendor = "A".into();
    q.diameter = Range {
        min: None,
        max: Some(20.0),
    };
    assert_eq!(filter_lenses(&rows, &q, LensSort::Vendor, false), vec![1]);
}

/// 枚数で絞る（3 は 3 枚以上）
#[test]
fn lens_filter_by_pieces() {
    let mut rows = vec![
        lens("A", "S", 50.0, 25.4),
        lens("A", "D", 50.0, 25.4),
        lens("A", "T", 50.0, 25.4),
    ];
    rows[1].pieces = 2;
    rows[2].pieces = 4;
    let mut q = LensFilter::default();
    let f = |q: &LensFilter| filter_lenses(&rows, q, LensSort::Part, false);
    assert_eq!(f(&q).len(), 3);
    q.pieces = 2;
    assert_eq!(f(&q), vec![1]);
    q.pieces = 3;
    assert_eq!(f(&q), vec![2]);
}

/// 選んだ玉の断面を見るプロジェクト: 玉 1 枚、像面は焦点距離の所
#[test]
fn preview_project_has_one_lens() {
    let mut r = lens("LB", "N", -25.0, 12.7);
    let p = preview_project(&r);
    let b = p["blocks"].as_array().unwrap();
    assert_eq!(b.iter().filter(|x| x["type"] == "lens").count(), 1);
    assert_eq!(b.last().unwrap()["t"], 25.0);
    r.efl = f64::NAN;
    assert_eq!(
        preview_project(&r)["blocks"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["t"],
        20.0
    );
}

/// メーカーと型番で引くナイフエッジも、稜をずらす量は一覧が読んだファイルから決める（登録されたカタログが、確かめた後に
/// 別の計算で替わっていても、稜が光軸に残らない）
#[test]
fn a_named_knife_edge_does_not_need_the_registered_catalog() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let r = LensRow {
        vendor: "Not Registered".into(),
        part: "KEM-10".into(),
        kind: RowKind::Prism,
        source: Some(format!("{root}/examples/lenses/LBP/parts.json").into()),
        ..Default::default()
    };
    let p = serde_json::to_value(prism_from(&r, true)).unwrap();
    assert_eq!(p["source"]["catalog"]["part"], "KEM-10", "{p}");
    let y = p["offset"][1].as_f64().expect("offset");
    assert!(
        (y + 10.0 * std::f64::consts::SQRT_2 / 4.0).abs() < 1e-12,
        "{p}"
    );
}

#[test]
fn glass_filter() {
    let g = |n: &str, nd: f64, vd: f64| GlassRow {
        name: n.into(),
        catalog: "SCHOTT".into(),
        nd,
        vd,
        dpgf: 0.0,
        range: None,
    };
    let rows = vec![
        g("N-BK7", 1.5168, 64.17),
        g("F2", 1.62, 36.37),
        g("N-SF11", 1.785, 25.68),
    ];
    let mut q = GlassFilter::default();
    q.nd.min = Some(1.6);
    q.vd.min = Some(30.0);
    assert_eq!(filter_glasses(&rows, &q), vec![1]);
    q = GlassFilter {
        text: "n-".into(),
        ..Default::default()
    };
    assert_eq!(filter_glasses(&rows, &q), vec![0, 2]);
}

/// 負の単レンズは曲率の強い面を後ろ（平行光の出る側）へ向ける
#[test]
fn negative_preview_orientation() {
    // 平凹で凹面が前 → 反転、凹面が後ろ → そのまま
    let (rev, z) = negative_preview_focus(-50.0, 3.0, Some([-0.0388, 0.0]));
    assert!(rev);
    // 反転後の後ろの面は凹（c = 0.0388）、前側焦点は |f| より少し後ろ
    assert!(z > 50.0 && z < 53.0, "{z}");
    let (rev, z) = negative_preview_focus(-50.0, 3.0, Some([0.0, 0.0388]));
    assert!(!rev);
    assert!(z > 50.0 && z < 53.0, "{z}");
    // 曲率が無ければ反転せず、主点は玉の中ほど
    assert_eq!(negative_preview_focus(-50.0, 3.0, None), (false, 51.5));
}

/// カタログの鏡・BS は品を引くブロック
#[test]
fn coat_goes_to_block() {
    let mut r = lens("X", "M", f64::NAN, 25.4);
    (r.kind, r.mirror) = (RowKind::Mirror, Some((0.0, 0.0)));
    let (p, ..) = pick_from(&r);
    assert_eq!(p.block("M1")["source"]["catalog"]["part"], "M");
    // BS の中身は品から（欄は品の値、ブロックは出どころだけ）
    let cat = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lenses/LBP/parts.json");
    (r.kind, r.part) = (RowKind::Splitter, "BS-127".into());
    r.rest = json!({ "splitter": { "form": "cube", "size": 12.7 } }).into();
    let b = pick_from(&r).0.block("BS1");
    assert_eq!(b["source"]["catalog"]["part"], "BS-127");
    let (path, item) = (cat.display().to_string(), "BS-127".into());
    let u = lensbench_project::UserRef { path, item };
    let p = Block::catalog_splitter(lensbench_project::PartSource::User(u));
    assert_eq!((p.bs().size, p.bs().glass.as_str()), (12.7, "N-BK7"));
    assert!(p.block("BS1").get("size").is_none());
}

/// 寸法の出どころが見積り（仕様の `<名前>_source` が assumed）の品だけ、一覧の寸法に印を付ける
#[test]
fn assumed_dimensions_are_marked() {
    let mut r = lens("EDMUND_OPTICS", "EST", f64::INFINITY, 9.5);
    r.raw = serde_json::json!({"specs": {"clear_aperture": 9.5, "clear_aperture_source": "assumed",
        "thickness": 2.0, "thickness_source": "step"}});
    assert!(r.assumed(&["diameter", "clear_aperture"]));
    assert!(!r.assumed(&["thickness"]));
    r.raw["specs"]["clear_aperture_source"] = "page".into();
    assert!(!r.assumed(&["diameter", "clear_aperture"]));
}

/// 機構部品の組・玉と機構部品の対応での絞り込み
#[test]
fn mech_group_and_fit_filters() {
    let mut m = lens("TL", "SM1L05", f64::NAN, 30.5);
    m.kind = RowKind::Mech;
    m.category = "tube".into();
    m.source = Some("/c/items/tl_mech.json".into());
    m.raw =
        json!({ "mech": { "outer_diameter": 30.5, "holds": { "diameter": 25.4, "seat_z": 3.0 } } });
    let mut small = m.clone();
    small.part = "SM05L05".into();
    small.raw["mech"]["holds"]["diameter"] = json!(12.7);
    let mut rows = vec![
        lens("A", "L25", 50.0, 25.4),
        lens("A", "L12", 50.0, 12.7),
        m,
        small,
    ];
    rows[0].category = "lens".into();
    rows[1].category = "lens".into();
    let f = |q: &LensFilter| filter_lenses(&rows, q, LensSort::Part, false);
    let mut q = LensFilter {
        kind_group: Some(true),
        ..Default::default()
    };
    assert_eq!(f(&q), vec![3, 2]);
    q.kind_group = Some(false);
    assert_eq!(f(&q), vec![1, 0]);
    q.kind_group = None;
    q.fit = Some(FitFilter {
        of_element: false,
        mode: FitMode::MechFor,
        d: 25.4,
        max: 0.0,
        label: "L25".into(),
    });
    assert_eq!(f(&q), vec![2]);
    q.fit = Some(FitFilter {
        of_element: false,
        mode: FitMode::OpticsFor,
        d: 12.7,
        max: 0.0,
        label: "SM05L05".into(),
    });
    assert_eq!(f(&q), vec![1]);
    assert!(row_detail(&rows[2]).contains("25.4"));
    let mut threaded = rows[2].clone();
    threaded.raw["mech"]["rod_spacing"] = json!(30.0);
    threaded.raw["mech"]["front_thread"] = json!({ "thread": "SM1", "male": true, "length": 3.0 });
    threaded.raw["mech"]["back_thread"] =
        json!({ "thread": "SM1", "male": false, "length": 4.0, "recess": 1.5 });
    let d = row_detail(&threaded);
    assert!(d.contains("cage rods 30 mm apart"), "{d}");
    assert!(d.contains("front end: SM1 male thread (3 mm long)"), "{d}");
    assert!(
        d.contains("back end: SM1 female thread (4 mm long), recessed 1.5 mm"),
        "{d}"
    );
    // 選んだ品と対応する品（キャッシュ）: 素子なら入る機構部品、機構部品なら入る素子
    let mut c = List::default();
    c.set_lenses(rows.clone());
    assert_eq!(*c.lens_fit(0, &rows[0]), [2]);
    assert_eq!(*c.lens_fit(3, &rows[3]), [1]);
    assert_eq!(*c.lens_fit(2, &rows[2]), [0]);
    let k = c.lens_meta().1;
    assert_eq!(
        (k.optics.clone(), k.mech.clone(), k.has_mech),
        (vec!["lens"], vec!["tube"], true)
    );
}

#[test]
fn reload_keeps_selected_lens_by_vendor_and_part() {
    let mut b = List::default();
    b.set_lenses(vec![
        lens("A", "1", 50.0, 25.4),
        lens("B", "2", 50.0, 25.4),
        lens("C", "3", 50.0, 25.4),
    ]);
    b.parts.sel = Some(1);
    // 並びが変わっても同じ品を指す
    b.set_lenses(vec![
        lens("C", "3", 50.0, 25.4),
        lens("X", "9", 50.0, 25.4),
        lens("A", "1", 50.0, 25.4),
        lens("B", "2", 50.0, 25.4),
    ]);
    assert_eq!(b.parts.sel, Some(3));
    // 無くなったら外す
    b.set_lenses(vec![lens("A", "1", 50.0, 25.4)]);
    assert_eq!(b.parts.sel, None);
}

#[test]
fn reload_keeps_selected_glass_by_catalog_and_name() {
    let mut b = List::default();
    b.set_glasses(vec![glass("S", "N-BK7"), glass("O", "S-BSL7")]);
    b.glass_sel = Some(1);
    b.set_glasses(vec![glass("O", "S-BSL7"), glass("S", "N-BK7")]);
    assert_eq!(b.glass_sel, Some(0));
    // 同じ名前でもカタログが違えば別のガラス
    b.set_glasses(vec![glass("S", "S-BSL7")]);
    assert_eq!(b.glass_sel, None);
}

/// 登録されたカタログの品は、引いたファイルが同じかで見分ける
#[test]
fn registered_items_are_found_by_the_same_file() {
    let root =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/lenses/LBP");
    let reg = lensbench_project::Registered::load(std::slice::from_ref(&root)).unwrap();
    let f = root.join("parts.json").display().to_string();
    assert!(same_file(&reg, "LB", "SL-254-50", &f));
    assert!(same_file(&reg, "lb", "sl-254-50", &f));
    // 別のファイルの同じ型番・無い品は登録された品でない（ファイルの項目のまま書く）
    assert!(!same_file(&reg, "LB", "SL-254-50", "other/parts.json"));
    assert!(!same_file(&reg, "LB", "SL-999", &f));
}

/// 一覧のマス: 見積りの寸法は「≈」と注意の色、値の無い寸法は「—」、置けない品はガラスの列に理由
#[test]
fn list_cells_mark_estimates_and_reasons() {
    let mut r = lens("LB", "A", f64::NAN, 9.5);
    r.raw = json!({ "specs": { "diameter_source": "assumed" } });
    let cell = |r: &LensRow, c: LensCol| {
        let c = c.cell(r);
        (c.text, c.tone, c.right)
    };
    assert_eq!(cell(&r, LensCol::Efl), ("—".into(), Tone::Plain, true));
    assert_eq!(
        cell(&r, LensCol::Diameter),
        ("≈ 9.5".into(), Tone::Warn, true)
    );
    assert_eq!(
        cell(&r, LensCol::Thickness),
        ("3".into(), Tone::Plain, true)
    );
    assert_eq!(
        cell(&r, LensCol::Glass),
        ("N-BK7".into(), Tone::Plain, false)
    );
    r.category = "filter".into();
    assert_eq!(cell(&r, LensCol::Glass).0, "Filter N-BK7");
    r.raw["incomplete"] = true.into();
    r.raw["missing"] = json!(["thickness"]);
    assert_eq!(
        cell(&r, LensCol::Glass),
        ("⚠ Incomplete (Thickness)".into(), Tone::Warn, false)
    );
    r.error = Some("bad".into());
    assert_eq!(cell(&r, LensCol::Glass), ("bad".into(), Tone::Error, false));
}

/// 「足す」の行き先: 品の種類で、文書の編集・補う・検出器や光源に入れる・置かない
#[test]
fn adding_depends_on_the_kind() {
    use lensbench_docedit::{doc::Doc, doc_view::DocView, selection::Place};
    let doc = Doc::default();
    let t = Target {
        rows: std::rc::Rc::new(DocView::build(&doc.project, doc.view.shown(), &doc.view)),
        doc: &doc,
        place: Place::End,
        picked: None,
    };
    let mut r = lens("LB", "A", 50.0, 25.4);
    assert!(matches!(t.add(&r, &[]), AddAct::Edit(CatEdit::Fig { .. })));
    assert_eq!(
        add_button(&t, &r).unwrap(),
        ("➕ Add", "Adds it at the end".to_string())
    );
    assert_eq!(t.to_replace(&r, None), None, "nothing is selected");
    for (kind, camera) in [(RowKind::Camera, true), (RowKind::Source, false)] {
        r.kind = kind;
        assert!(matches!(t.add(&r, &[]), AddAct::Device { camera: c } if c == camera));
    }
    r.kind = RowKind::Stage;
    assert!(matches!(t.add(&r, &[]), AddAct::Nothing));
    assert_eq!(add_button(&t, &r), None);
    r.kind = RowKind::Lens;
    r.raw = json!({ "incomplete": true });
    assert!(matches!(t.add(&r, &[]), AddAct::Fill));
}

/// nd・νd が計算できないガラス（serve は null）は、一覧・選んだガラスの 1 行・欄の候補のどれも「—」
#[test]
fn glasses_without_nd_show_a_dash() {
    let v = json!({ "glasses": [
        {"name": "TI", "catalog": "IR", "nd": null, "vd": null, "range_um": [3.0, 12.0]},
        {"name": "N-BK7", "catalog": "S", "nd": 1.5168, "vd": 64.167336, "range_um": null},
    ]});
    let g = parse_glasses(&v);
    assert_eq!(g[0].cells(), ["—", "—", "3–12"]);
    assert!(g[0].values().starts_with("nd —, νd —"), "{}", g[0].values());
    assert_eq!(g[0].choice().desc, "IR  nd —  νd —");
    assert_eq!(g[1].cells(), ["1.517", "64.17", ""]);
    assert_eq!(g[1].values(), "nd 1.5168, νd 64.17");
    assert_eq!(g[1].choice().desc, "S  nd 1.51680  νd 64.17");
}

/// 焦点距離の無い品（efl が無い）の説明に「f = NaN mm」を出さない
#[test]
fn catalog_detail_omits_a_missing_focal_length() {
    let r = LensRow {
        vendor: "TL".into(),
        part: "WINDOW".into(),
        efl: f64::NAN,
        diameter: 25.4,
        thickness: 3.0,
        pieces: 1,
        glasses: vec!["N-BK7".into()],
        ..Default::default()
    };
    let t = row_detail(&r);
    assert!(!t.contains("NaN") && !t.contains("f ="), "{t}");
    assert!(t.contains("25.4") && t.contains("N-BK7"), "{t}");
}

/// 近いガラスの値は、面・カタログ・系の版・評価関数の設定のどれかが変わったときだけ頼み直す
#[test]
fn near_glasses_are_asked_again_when_the_merit_function_changes() {
    let mut n = Near::of("1.6,40").unwrap();
    let (spot, wave) = (json!({"merit": "spot"}), json!({"merit": "wavefront"}));
    let mut ask = |j, at, m| {
        n.ask("1.6,40", Some(j), at, Some(m))
            .map(|p| p["merit"].clone())
    };
    assert_eq!(ask(1, ("", 1), &spot), Some(spot.clone()));
    assert_eq!(ask(1, ("", 1), &spot), None);
    assert_eq!(ask(1, ("", 1), &wave), Some(wave.clone()));
    assert!(ask(1, ("OHARA", 1), &wave).is_some());
    assert!(ask(1, ("OHARA", 2), &wave).is_some());
    assert!(ask(3, ("OHARA", 2), &wave).is_some());
    assert_eq!(ask(3, ("OHARA", 2), &wave), None);
}

/// 候補の一覧の Δnd・Δνd と並びは、答えが届いたら解析 `glass-near` の値になる（まとめて替える一覧と同じ値。直す前は欄の数と
/// カタログの値の差で、同じガラスの Δνd が 0.02〜0.03 違った）
#[test]
fn near_glasses_show_the_same_differences_as_the_replace_list() {
    let rows = parse_glasses(&json!({ "glasses": [
        {"name": "A", "catalog": "S", "nd": 1.6, "vd": 40.0, "range_um": null},
        {"name": "B", "catalog": "S", "nd": 1.6, "vd": 40.01, "range_um": null},
    ]}));
    let mut l = List::default();
    (l.glasses, l.near) = (rows, Near::of("1.6,40"));
    let near = |l: &List, i: usize| l.near.as_ref().unwrap().cells(&l.glasses[i]);
    assert_eq!(*l.glass_idx(), [0, 1]);
    assert_eq!(near(&l, 0), ["+0.00000", "+0.00", ""]);
    let glass = |name: &str, dvd: f64| {
        json!({"glass": name, "catalog": "S", "nd": 1.6, "vd": 40.02 + dvd, "dpgf": 0.0, "dnd": 0.00001,
            "dvd": dvd, "ddpgf": 0.0, "distance": dvd.abs(), "in_range": true, "range_um": null,
            "cost": null, "status": null, "merit": null})
    };
    let answer = json!({ "merit0": null, "merit_all": null, "notes": [], "surfaces": [{
        "surface": 1, "name": null, "also": [], "material": "1.6,40", "nd": 1.6, "vd": 40.02, "dpgf": 0.0,
        "glasses": [glass("B", -0.01), glass("A", -0.02)],
    }]});
    l.near.as_mut().unwrap().took(Ok(&answer));
    assert_eq!(*l.glass_idx(), [1, 0]);
    let swaps = Swaps::of(&answer).unwrap();
    assert_eq!(near(&l, 1)[..2], swaps.rows[0].cells()[3..]);
    assert_eq!(near(&l, 0)[..2], ["+0.00001", "-0.02"]);
}

/// 幅が足りなければ、直径の列まで入るように焦点距離・直径・品番の列を詰める。足りていれば変えない
#[test]
fn narrow_lists_keep_the_diameter_in_view() {
    let full: Vec<f32> = LensCol::ALL.iter().map(|c| c.width()).collect();
    let of = |room: f32| LensCol::widths(&LensCol::ALL, room, 8.0);
    assert_eq!(of(600.0), full);
    let w = of(220.0);
    assert_eq!(w[..3].iter().sum::<f32>() + 3.0 * 8.0, 220.0, "{w:?}");
    assert_eq!(w[3..], full[3..]);
    // 詰めるのは決まった幅まで
    let least = of(50.0);
    assert_eq!(
        (&least[..3], &least[3..]),
        (&[80.0, 56.0, 48.0][..], &full[3..])
    );
}

/// 非球面の面がある品だけに絞れ、品の名前に無くても検索の字で見つかる
#[test]
fn aspheric_lenses_are_found() {
    let mut rows = vec![lens("A", "P1", 50.0, 25.4), lens("A", "P2", 50.0, 25.4)];
    rows[1].aspheric = true;
    let f = |q: &LensFilter| filter_lenses(&rows, q, LensSort::Part, false);
    let only = LensFilter {
        aspheric: true,
        ..Default::default()
    };
    assert_eq!(f(&only), [1]);
    for text in ["asphere", "aspheric"] {
        let q = LensFilter {
            text: text.into(),
            ..Default::default()
        };
        assert_eq!(f(&q), [1], "{text}");
    }
}
