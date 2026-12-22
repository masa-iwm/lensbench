//! カタログブラウザの試験

use super::*;
use crate::combo::MechExt;
use lensbench_docedit::selection::Place;
use serde_json::json;

fn lens(v: &str, p: &str, efl: f64, d: f64) -> LensRow {
    LensRow {
        vendor: v.into(),
        part: p.into(),
        efl,
        diameter: d,
        thickness: 3.0,
        glasses: vec!["N-BK7".into()],
        error: None,
        mirror: None,
        pieces: 1,
        ..Default::default()
    }
}

/// 一覧の絞り込みの結果は使い回すが、条件・並べ方・一覧が変われば作り直す
#[test]
fn list_cache_follows_filter_and_rows() {
    let mut b = Browser::default();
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

/// ダブルクリックで足す玉は、図で選んでいる要素の直後へ（続けて足すとその後ろへ）
#[test]
fn add_pick_goes_after_selected() {
    let mut b = Browser::default();
    let mut d = ComboDoc::default();
    for p in ["A", "B", "C"] {
        b.add_pick(&d, &lens("LB", p, 50.0, 25.4));
        flush(&mut b, &mut d);
    }
    (d.place, d.picked) = (Place::End, None);
    let order = |d: &ComboDoc| {
        let v = d.view();
        (0..v.len())
            .map(|k| v.catalog_part(k).map_or("", |(_, p)| p).to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(order(&d), ["A", "B", "C"]);
    (d.place, d.picked) = (Place::After(0), Some(0));
    b.add_pick(&d, &lens("LB", "X", 50.0, 25.4));
    flush(&mut b, &mut d);
    b.add_pick(&d, &lens("LB", "Y", 50.0, 25.4));
    flush(&mut b, &mut d);
    assert_eq!(order(&d), ["A", "X", "Y", "B", "C"]);
    assert_eq!(d.place, Place::After(2));
}

/// カタログの鏡は鏡のブロック（面は品から引く）として組合せに入る
#[test]
fn catalog_mirror_becomes_mirror_block() {
    let v = json!({ "lenses": [
        { "vendor": "TL", "part": "CM254-100", "efl": 100.0, "diameter": 25.4, "thickness": 0.0,
          "glasses": [], "mirror": true, "radius": -200.0, "conic": -1.0 },
    ] });
    let rows = parse_full(&v);
    assert_eq!(rows[0].mirror, Some((-200.0, -1.0)));
    let mut b = Browser::default();
    let mut d = ComboDoc::default();
    b.add_pick(&d, &rows[0]);
    flush(&mut b, &mut d);
    assert_eq!(d.view().kind(0), crate::combo::ElemKind::Mirror);
    assert_eq!(d.view().label(0), "TL CM254-100");
    let blocks = d.project_now()["blocks"].clone();
    let m = blocks
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["type"] == "mirror")
        .unwrap()
        .clone();
    assert_eq!(m["source"]["catalog"]["part"], "CM254-100");
    assert!(m.get("surface").is_none(), "{m}");
    // 凹面鏡は 0° で折り返す（光軸が反転して続く。既定の値なので書かない）
    assert!(m.get("fold").is_none() && m.get("back").is_none(), "{m}");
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
    let t = super::detail::row_detail(&r);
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
    let t = super::detail::row_detail(&r);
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

/// 機構部品の組・玉と機構部品の対応での絞り込み、素子に合わせて足すと保持する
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
        mode: FitMode::MechFor,
        d: 25.4,
        max: 0.0,
        label: "L25".into(),
    });
    assert_eq!(f(&q), vec![2]);
    q.fit = Some(FitFilter {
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
    let mut c = Browser::default();
    c.set_lenses(rows.clone());
    assert_eq!(*c.lens_fit(0, &rows[0]), [2]);
    assert_eq!(*c.lens_fit(3, &rows[3]), [1]);
    assert_eq!(*c.lens_fit(2, &rows[2]), [0]);
    let k = c.lens_meta().1;
    assert_eq!(
        (k.optics.clone(), k.mech.clone(), k.has_mech),
        (vec!["lens"], vec!["tube"], true)
    );
    // 組合せの玉に合わせて足すと、その玉に置いて保持し座に合わせる
    let mut b = Browser {
        lenses: rows.clone(),
        ..Default::default()
    };
    let mut d = ComboDoc::default();
    b.add_pick(&d, &rows[1]);
    flush(&mut b, &mut d);
    b.add_pick(&d, &rows[0]);
    flush(&mut b, &mut d);
    b.add_mech_for(&d, &rows[2], &rows[0]);
    flush(&mut b, &mut d);
    let mp = &d.truth_ref().mechanics[0];
    assert_eq!(
        (mp.at(), mp.holds.clone(), mp.seat),
        ("L25", vec!["L25".to_string()], true)
    );
    // 入らない玉の所に置くときは保持しない
    (d.place, d.picked) = (Place::After(0), Some(0));
    b.add_pick(&d, &rows[2]);
    flush(&mut b, &mut d);
    let mp = &d.truth_ref().mechanics[1];
    assert_eq!(
        (mp.at(), mp.holds.is_empty(), mp.seat),
        ("L12", true, false)
    );
}

/// カタログの機構部品は要素でなく機構部品として、選んでいる要素に置く
#[test]
fn catalog_mech_becomes_mechanics() {
    let v = json!({ "lenses": [
        { "vendor": "TL", "part": "SM1L10", "efl": null, "diameter": 30.5, "thickness": 25.4,
          "glasses": [], "kind": "mech", "source": { "catalog": "/c/items/tl_mech.json" } },
    ] });
    let rows = parse_full(&v);
    assert_eq!(rows[0].kind, RowKind::Mech);
    let mut b = Browser::default();
    let mut d = ComboDoc::default();
    b.add_pick(&d, &lens("LB", "A", 50.0, 25.4));
    flush(&mut b, &mut d);
    b.add_pick(&d, &lens("LB", "B", 50.0, 25.4));
    flush(&mut b, &mut d);
    (d.place, d.picked) = (Place::After(1), Some(1));
    b.add_pick(&d, &rows[0]);
    flush(&mut b, &mut d);
    assert_eq!(d.view().len(), 2);
    let m = &d.truth_ref().mechanics[0];
    assert_eq!((m.item(), m.at()), ("SM1L10", "B"));
    d.edit_truth(|p| p.mechanics[0].holds = vec!["A".into()]);
    let p = d.project_now();
    let j = &p["mechanics"][0];
    assert_eq!(
        j["source"],
        json!({ "catalog": { "vendor": "TL", "part": "SM1L10" } })
    );
    // 面 0 は既定なので書かない（プロジェクトの型と同じ）
    assert_eq!(j["on"], json!({ "block": "B" }));
    assert_eq!(j["holds"], json!(["A"]));
    // 置く要素が空なら on を書かない（系の最初の面）、保持なしなら holds は出さない
    d.edit_truth(|p| {
        p.mechanics[0].set_on("", 0);
        p.mechanics[0].holds.clear();
    });
    let j = &d.project_now()["mechanics"][0];
    assert!(j.get("on").is_none());
    assert!(j.get("holds").is_none());
    // 消した要素の id は古い id
    assert!(
        stale_id("B", &["A".to_string()])
            && !stale_id("", &[])
            && !stale_id("A", &["A".to_string()])
    );
    // 断面のプレビューにも部品が入る
    assert_eq!(
        preview_project(&rows[0])["mechanics"][0]["source"]["user"]["item"],
        "SM1L10"
    );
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

#[test]
fn glass_filter() {
    let g = |n: &str, nd: f64, vd: f64| GlassRow {
        name: n.into(),
        catalog: "SCHOTT".into(),
        nd,
        vd,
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

/// 同じ品を 2 つ足すと、id は型番と `型番#2`
#[test]
fn project_ids_are_unique() {
    let mut b = Browser::default();
    let mut d = ComboDoc::default();
    for _ in 0..2 {
        (d.place, d.picked) = (Place::End, None);
        b.add_pick(&d, &lens("LB", "PCX-100", 100.0, 25.4));
        flush(&mut b, &mut d);
    }
    assert_eq!(d.view().ids(), ["PCX-100", "PCX-100#2"]);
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
    let p = crate::combo::Block::catalog_splitter(lensbench_project::PartSource::User(u));
    assert_eq!((p.bs().size, p.bs().glass.as_str()), (12.7, "N-BK7"));
    assert!(p.block("BS1").get("size").is_none());
}

/// カタログから外した BS は、外す前と同じ系に展開される（中身は品から写し、使い方の項目は残す）
#[test]
fn detached_splitter_expands_the_same() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cat = root.join("examples/lenses/LBP/parts.json");
    let u = lensbench_project::UserRef {
        path: cat.display().to_string(),
        item: "BS-127".into(),
    };
    let mut p = crate::combo::Block::catalog_splitter(lensbench_project::PartSource::User(u));
    p.edit_bs(|b| b.bs_angle = [0.0, 0.0]);
    let env = lensbench_project::Env {
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let sys = |p: &crate::combo::Block| {
        let pr = crate::combo::test_doc(
            json!({"type": "epd", "value": 5.0}),
            vec![
                crate::combo::test_lens("L1"),
                json!({"type": "air", "t": 20.0}),
                p.block("P1"),
                json!({"type": "air", "t": 10.0}),
            ],
        );
        let s = lensbench_project::expand(&pr, &env, &Default::default())
            .unwrap()
            .system;
        serde_json::to_value(&s).unwrap()
    };
    let before = sys(&p);
    let mut q = p.clone();
    q.detach_splitter().unwrap();
    assert!(q.splitter_source().is_none());
    assert_eq!(q.bs(), p.bs());
    assert_eq!(sys(&q), before);
    // カタログのものでない BS は断る
    assert!(q.detach_splitter().is_err());
    // 品が使い方（angle・arm）を持つユーザーカタログ: 展開は品の使い方を使わないので、外しても写さない（前は写して系が
    // 変わった）
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&cat).unwrap()).unwrap();
    v["items"]["BS-127"]["blocks"][0]["angle"] = serde_json::json!([30.0, 0.0]);
    v["items"]["BS-127"]["blocks"][0]["arm"] = "r".into();
    let dir = std::env::temp_dir().join(format!("lb-detach-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat2 = dir.join("parts.json");
    std::fs::write(&cat2, v.to_string()).unwrap();
    // プロジェクトに使い方を書いていないカタログの BS
    let p = lensbench_docedit::elem::raw::read_block(
        &serde_json::json!({"type": "splitter", "id": "BS1",
            "source": {"user": {"path": cat2.display().to_string(), "item": "BS-127"}}}),
    )
    .unwrap();
    assert!(p.splitter_source().is_some());
    let before = sys(&p);
    let mut q = p.clone();
    q.detach_splitter().unwrap();
    assert_eq!(sys(&q), before);
    assert_ne!(q.block("BS1")["angle"], serde_json::json!([30.0, 0.0]));
    std::fs::remove_dir_all(&dir).ok();
}

/// カタログのプリズムの行は品を引くプリズムの要素（形は品から、ブロックは出どころだけ）。外すと同じ系に展開される
#[test]
fn catalog_prism_row_and_detach() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cat = root.join("examples/lenses/LBP/parts.json");
    let mut r = lens("X", "RAP-10", f64::NAN, 10.0);
    r.kind = RowKind::Prism;
    let (p, ..) = pick_from(&r);
    assert_eq!(p.kind(), crate::combo::ElemKind::Prism);
    assert_eq!(p.block("PR1")["source"]["catalog"]["part"], "RAP-10");
    // 登録されていないファイルの行はファイルの項目
    r.source = Some(cat.display().to_string().into());
    let (p, ..) = pick_from(&r);
    assert_eq!(
        p.block("PR1")["source"]["user"]["item"],
        "RAP-10",
        "{}",
        p.block("PR1")
    );
    assert_eq!(p.prism().map(|s| s.size), Some(10.0));
    assert!(p.block("PR1").get("size").is_none());
    let env = lensbench_project::Env {
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let sys = |p: &crate::combo::Block| {
        let pr = crate::combo::test_doc(
            json!({"type": "epd", "value": 5.0}),
            vec![
                crate::combo::test_lens("L1"),
                json!({"type": "air", "t": 20.0}),
                p.block("P1"),
                json!({"type": "air", "t": 10.0}),
            ],
        );
        let s = lensbench_project::expand(&pr, &env, &Default::default())
            .unwrap()
            .system;
        serde_json::to_value(&s).unwrap()
    };
    let mut p = p;
    let mut s = p.prism().unwrap();
    s.roll = 90.0;
    p.set_prism(&s);
    assert_eq!(p.block("PR1")["roll"], 90.0);
    let before = sys(&p);
    let mut q = p.clone();
    q.detach_prism().unwrap();
    assert!(q.prism_source().is_none());
    assert_eq!(q.prism(), p.prism());
    assert_eq!(sys(&q), before);
    // カタログのものでないプリズムは断る
    assert!(q.detach_prism().is_err());
}

/// カタログのプリズムの使い方: 品の mode（retro）が欄に見え、fold を選ぶとブロックに mode を書き、品と同じ retro に戻すと
/// ブロックから消える（品の既定に従う）
#[test]
fn catalog_prism_mode_follows_the_item() {
    use lensbench_project::prism::RightUse;
    let dir = std::env::temp_dir().join(format!("lensbench-gui-prism-mode-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat = dir.join("cat.json");
    std::fs::write(
        &cat,
        json!({"version": 1, "vendor": "T", "items": {"RE": {"kind": "prism", "glass_catalogs": ["SCHOTT"],
            "blocks": [{"type": "prism", "kind": "right_angle", "size": 10, "glass": "N-BK7", "mode": "retro"}]}}})
        .to_string(),
    )
    .unwrap();
    let mut p = lensbench_docedit::elem::raw::read_block(
        &json!({"type": "prism", "id": "P1", "source": {"user": {"path": cat.display().to_string(), "item": "RE"}}}),
    )
    .unwrap();
    assert_eq!(p.prism().unwrap().use_mode(), RightUse::Retro);
    let mut s = p.prism().unwrap();
    s.mode = Some(RightUse::Fold);
    p.set_prism(&s);
    assert_eq!(p.block("P1")["mode"], "fold");
    assert_eq!(p.prism().unwrap().use_mode(), RightUse::Fold);
    let mut s = p.prism().unwrap();
    s.mode = Some(RightUse::Retro);
    p.set_prism(&s);
    assert!(p.block("P1").get("mode").is_none(), "{}", p.block("P1"));
    assert_eq!(p.prism().unwrap().use_mode(), RightUse::Retro);
    std::fs::remove_dir_all(&dir).ok();
}

/// 試験だけ: パネルが返した編集を文書に当てる（GUI と同じ操作、[`ComboDoc::apply_cat`]）
fn flush(b: &mut Browser, d: &mut ComboDoc) {
    for e in std::mem::take(&mut b.edits) {
        d.apply_cat(e);
    }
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

/// 仕様の条件は、残りの欄を分けた行でも、CLI・serve の検索（[`lensbench_catalog::spec::CatalogRow`]）と同じ品に合う
#[test]
fn spec_conditions_match_the_search() {
    use lensbench_catalog::spec::{CatalogRow, SpecFilter};
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cats: Vec<_> = ["LB", "LBD", "LBP", "LBS"]
        .iter()
        .map(|d| root.join("examples/lenses").join(d).display().to_string())
        .collect();
    let v = lensbench_engine::Session::new()
        .browse(
            "lenses",
            &json!({ "lens_catalogs": cats, "glass_dirs": [root.join("tests/glass")] }),
        )
        .unwrap();
    let full = v["lenses"].as_array().unwrap();
    let rows = parse_full(&v);
    assert_eq!(rows.len(), full.len());
    // 行のどの欄・仕様の名前も（分けた欄、数・文字列・無い名前も）
    let mut names: std::collections::BTreeSet<String> = ["none", "catalog", "rest", "specs"]
        .map(String::from)
        .into();
    for l in full {
        names.extend(l.as_object().unwrap().keys().cloned());
        names.extend(
            l["specs"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|x| x.0.clone()),
        );
    }
    let mut conds: Vec<String> = ["qe@550>=0.1", "qe_g@550>0", "qe@633", "url=example"]
        .map(String::from)
        .into();
    for n in &names {
        conds.extend([
            n.clone(),
            format!("{n}>=10"),
            format!("{n}=l"),
            format!("{n}=0..50"),
        ]);
    }
    let mut hits = 0;
    for c in &conds {
        let f = SpecFilter::parse(c).unwrap();
        for (r, l) in rows.iter().zip(full) {
            let want = f.matches(&CatalogRow::new(l));
            assert_eq!(r.meets(&f), want, "{c}: {l}");
            hits += want as usize;
        }
    }
    assert!(hits > 500, "{hits}");
    // 残りの欄は使うときに読める
    let bs = rows.iter().find(|r| r.kind == RowKind::Splitter).unwrap();
    assert!(bs.splitter().is_some());
    let src = bs.source.as_deref().unwrap();
    assert_eq!(bs.rest["source"]["catalog"], src);
}

/// カメラ・光源の品の 1 行の説明は仕様（玉の値が無いので「f = NaN mm」と出さない）
#[test]
fn device_detail_shows_the_specs() {
    let v = json!({ "lenses": [{
        "vendor": "LB", "part": "CAM", "kind": "camera", "category": "camera", "efl": null,
        "diameter": null, "thickness": null, "specs": { "pixel_um": 3.45 },
    }] });
    let t = row_detail(&parse_full(&v)[0]);
    assert!(t.contains("3.45") && !t.contains("NaN"), "{t}");
}
