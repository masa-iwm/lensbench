//! `lensbench_engine::report` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::Cx;
use lensbench_core::System;

use lensbench_engine::report::*;

#[test]
fn dates_and_numbers() {
    // 今日は利用者の時間帯で（UTC だと、日本の朝に保存した品が前の日になる）
    let now = || chrono::Local::now().format("%Y-%m-%d").to_string();
    let (a, t, b) = (now(), today(), now());
    assert!(t == a || t == b, "{t}");
    assert_eq!(num(f64::INFINITY, 6), "∞");
    assert_eq!(num(f64::NAN, 6), "—");
    assert_eq!(num(-45.01872193800704, 7), "-45.01872");
    assert_eq!(num(1.5e-6, 4), "1.500e-6");
    assert_eq!(num(5.8e-15, 7), "0");
    assert_eq!(len(3.0), "3");
    assert_eq!(len(51.50000000000001), "51.5");
}

/// 状態の無い系
fn one() -> States {
    Ok((Vec::new(), Vec::new()))
}

fn a0() -> System {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap()
}

#[test]
fn report_has_every_section() {
    let s = a0();
    let r = html(
        &Cx::new(&s),
        &[],
        &Options {
            source: "tests/refs/A0/system.zmx".into(),
            date: "2026-12-01".into(),
            ..Default::default()
        },
        &one(),
    )
    .unwrap();
    assert!(r.notes.is_empty(), "{:?}", r.notes);
    let h = &r.html;
    for id in [
        "summary",
        "general",
        "fields",
        "surfaces",
        "lenses",
        "cardinal",
        "spot",
        "mtf",
        "curvature",
    ] {
        assert!(h.contains(&format!(r#"<h2 id="{id}">"#)), "{id}");
    }
    // カタログ品の無い系には節が無い
    assert!(!h.contains(r#"id="parts""#));
    // 図は中に書いた SVG（XML の宣言は除く）
    assert_eq!(
        h.matches("<svg").count(),
        4,
        "summary, spot, mtf, curvature and distortion"
    );
    assert!(h.contains("Distortion [%]"));
    assert!(!h.contains("<?xml"));
    assert!(h.contains("2026-12-01") && h.starts_with("<!doctype html>"));
    let r = html(
        &Cx::new(&s),
        &[],
        &Options {
            no_analyses: true,
            ..Default::default()
        },
        &one(),
    )
    .unwrap();
    assert_eq!(r.html.matches("<svg").count(), 1);
    assert!(!r.html.contains(r#"id="mtf""#));
}

/// 載せる図を選ぶ: 並べた順に、題は図の題（前からの 3 つは前の見出し）
#[test]
fn chosen_analyses_in_order() {
    let s = a0();
    let o = Options {
        analyses: vec!["wavefront".into(), "seidel".into(), "mtf".into()],
        ..Default::default()
    };
    let h = html(&Cx::new(&s), &[], &o, &one()).unwrap().html;
    let at = |id: &str| h.find(&format!(r#"<h2 id="{id}">"#)).unwrap();
    // 同じ名前を重ねても節は 1 つ
    let twice = Options {
        analyses: vec!["mtf".into(), "seidel".into(), "mtf".into()],
        ..Default::default()
    };
    let names: Vec<String> = twice
        .layout()
        .items
        .iter()
        .filter_map(|x| match x {
            ReportItem::Analysis(a) => Some(a.name.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["mtf", "seidel"]);
    assert!(at("wavefront") < at("seidel") && at("seidel") < at("mtf"));
    assert!(!h.contains(r#"id="spot""#) && !h.contains(r#"id="curvature""#));
    assert!(h.contains(r##"<a href="#seidel">"##));
    // 色の図は PNG で中に
    assert!(h.contains("data:image/png;base64,"));
    assert_eq!(h.matches("<svg").count(), 4, "summary and three figures");
    for bad in ["nope", "info"] {
        let o = Options {
            analyses: vec![bad.into()],
            ..Default::default()
        };
        let e = html(&Cx::new(&s), &[], &o, &one()).unwrap_err().to_string();
        assert!(e.contains(bad), "{e}");
    }
}

#[test]
fn parts_list_marks_the_lens_table() {
    use lensbench_engine::defs::bom::BomRow;
    use lensbench_project::bom::Origin;
    let s = a0();
    let row = |at: &str, part: &str, spans: Vec<[usize; 2]>| BomRow {
        state: String::new(),
        kind: "lens".into(),
        origin: Origin::Catalog,
        vendor: "LB".into(),
        part: part.into(),
        title: String::new(),
        count: 1,
        at: at.into(),
        positional: false,
        mass_g: Some(2.5),
        url: String::new(),
        reversed: Some(false),
        surfaces: None,
        spans,
        vertex: None,
        axis: None,
        price: None,
        currency: String::new(),
        amount: None,
        lead_time: String::new(),
        note: String::new(),
    };
    let placed = vec![
        row("L1", "X-1", vec![[1, 2]]),
        row("L2", "X-1", vec![[3, 4]]),
    ];
    let r = html(&Cx::new(&s), &placed, &Options::default(), &one()).unwrap();
    assert!(r.html.contains(r#"<h2 id="parts">"#));
    assert!(
        r.html.contains("<td>LB X-1</td>"),
        "the lens of surfaces 1–2"
    );
    // 同じ型番の 2 つは 1 行に、個数 2 と置いた所
    assert!(r.html.contains("<td>2</td><td>L1, L2</td>"), "{}", r.html);
    assert!(
        !r.html.contains("Lead time"),
        "no user columns without parts"
    );

    // 利用者の欄（価格・納期・メモ）を書いた品があれば列と通貨ごとの和
    let priced = |at: &str, price: f64, cur: &str| BomRow {
        price: Some(price),
        amount: Some(price),
        currency: cur.into(),
        lead_time: "2 weeks".into(),
        ..row(at, "X-1", vec![[1, 2]])
    };
    let placed = vec![priced("L1", 120.0, "USD"), priced("L2", 120.0, "USD")];
    let r = html(&Cx::new(&s), &placed, &Options::default(), &one()).unwrap();
    assert!(r.html.contains("<th>Lead time</th>"), "{}", r.html);
    assert!(
        r.html
            .contains("<td>120 USD</td><td>240 USD</td><td>2 weeks</td>"),
        "{}",
        r.html
    );
    assert!(r.html.contains("Total price: 240 USD"), "{}", r.html);
}

/// 回転対称でない系: 歪曲の図は出さず、求められない理由を Notes に
#[test]
fn tilted_system_has_no_distortion_chart() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s = lensbench_formats::zmx::load_with(&root.join("tests/huygens_refs/A0_tilt10.zmx"), &opt)
        .unwrap();
    let r = html(&Cx::new(&s), &[], &Options::default(), &one()).unwrap();
    assert!(
        r.notes
            .iter()
            .any(|n| n.starts_with("field-curvature:") && n.contains("rotationally symmetric")),
        "{:?}",
        r.notes
    );
    assert!(r.html.contains(r#"<h2 id="notes">"#));
    assert_eq!(
        r.html.matches("<svg").count(),
        4,
        "summary, spot, mtf, curvature"
    );
    assert!(!r.html.contains("Distortion [%]"));
}

/// 図をシートに: 横の値が同じ線は 1 列に、違う線は x・y の組、題の無いグラフは前の題、縦線は直に書いた 2 点の線（凡例なし）、
/// 縦横 1:1 のグラフは範囲を決める、色の図は見出しつきの PNG と y × x の値の表（NaN は空）、表のグラフは名前と値（数の字は数に）。グラフは見方の列の数で横に並ぶ
#[test]
fn figure_sheet_charts_and_values() {
    use lensbench_analysis::figure::*;
    use lensbench_export::xlsx::{Range, Sheet, Val};
    let ax = |t: &str| Axis::new(Text::raw(t));
    let mut a = Panel::new(ax("f"), ax("MTF"));
    a.title = Some(Text::raw("Field 1"));
    a.series = vec![
        Series::xy(Text::raw("T"), Tone::Field(1), &[0.0, 10.0], &[1.0, 0.5]),
        Series::xy(
            Text::raw("S"),
            Tone::Field(1),
            &[0.0, 10.0],
            &[1.0, f64::NAN],
        ),
    ];
    a.rules = vec![Rule {
        vertical: true,
        at: 5.0,
        ..Default::default()
    }];
    let mut b = Panel::new(ax("px"), ax("ey"));
    b.series = vec![
        Series::xy(Text::raw("w1"), Tone::Wave(1), &[0.0, 1.0], &[0.0, 0.1]),
        Series::xy(
            Text::raw("w2"),
            Tone::Wave(2),
            &[0.0, 0.5, 1.0],
            &[0.0, 0.0, 0.2],
        ),
    ];
    let im = Image {
        w: 2,
        h: 2,
        values: vec![1.0, 2.0, f64::NAN, 4.0],
        extent: [-1.0, 1.0, -1.0, 1.0],
        range: [1.0, 4.0],
        value: Text::raw("W"),
        ..Default::default()
    };
    let mut c = Panel::image(ax("x"), ax("y"), im);
    c.title = Some(Text::raw("F1"));
    // 色の図に重ねた線は Excel では描けないので省いた旨を書く
    c.series = vec![Series::xy(Text::raw("ring"), Tone::Ref, &[0.0], &[0.0])];
    let t = Panel::rows(vec![Row::new(Text::raw("RMS"), Text::raw("0.25"))]);
    let f = Figure {
        title: Text::raw("Fig"),
        views: vec![
            View {
                label: Text::raw("Curves"),
                columns: 2,
                panels: vec![a, b],
                ..Default::default()
            },
            View {
                label: Text::raw("Map"),
                columns: 1,
                panels: vec![c, t],
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let mut sh = Sheet::new("Fig");
    figure_sheet(&mut sh, &f);
    // グラフ 3 枚（a・b・c）は 2 列: 2 段 × 19 行の下から値の表
    assert_eq!(sh.charts.len(), 2);
    assert_eq!(sh.pictures.len(), 1);
    assert_eq!((sh.charts[0].row, sh.charts[0].dx), (0, 0));
    assert_eq!((sh.charts[1].row, sh.charts[1].dx), (0, 496));
    assert_eq!((sh.pictures[0].row, sh.pictures[0].dx), (19, 0));
    assert_eq!(sh.pictures[0].caption, "Map · F1 · W: 1 … 4");
    let r0 = 38;
    let txt = |v: &Val| match v {
        Val::Text(t) => t.clone(),
        _ => String::new(),
    };
    // a: x の列 1 つと T・S
    assert_eq!(txt(sh.get(r0, 0)), "Curves · Field 1");
    assert_eq!(txt(sh.get(r0 + 2, 0)), "f");
    assert_eq!(txt(sh.get(r0 + 1, 1)), "T");
    assert_eq!(*sh.get(r0 + 4, 0), Val::Num(10.0));
    assert_eq!(*sh.get(r0 + 4, 2), Val::Empty);
    let s0 = &sh.charts[0].series;
    assert_eq!(s0.len(), 3);
    assert_eq!(
        s0[1].x,
        Range::Cells {
            col: 0,
            rows: [r0 + 3, r0 + 4]
        }
    );
    assert_eq!(s0[2].x, Range::Lit(vec![5.0, 5.0]));
    assert!(!s0[2].legend);
    // b: 題は前のグラフの題、線ごとに x・y（3 列目の後に 1 列空けて 4 列目から）
    assert_eq!(txt(sh.get(r0, 4)), "Curves · Field 1");
    assert_eq!(txt(sh.get(r0 + 1, 6)), "w2");
    assert_eq!(*sh.get(r0 + 5, 6), Val::Num(1.0));
    assert_eq!(
        sh.charts[1].series[1].y,
        Range::Cells {
            col: 7,
            rows: [r0 + 3, r0 + 5]
        }
    );
    // c: y × x の値（行 0 が上 = +y）
    assert_eq!(txt(sh.get(r0 + 1, 9)), "W");
    assert_eq!(*sh.get(r0 + 2, 10), Val::Num(-0.5));
    assert_eq!(*sh.get(r0 + 3, 9), Val::Num(0.5));
    assert_eq!(*sh.get(r0 + 3, 11), Val::Num(2.0));
    assert_eq!(*sh.get(r0 + 4, 10), Val::Empty);
    assert!(txt(sh.get(r0, 10)).starts_with("The lines or bars over this figure are left out"));
    // 表のグラフ（題は前のグラフから継がない）
    assert_eq!(txt(sh.get(r0, 13)), "Map");
    assert_eq!(txt(sh.get(r0 + 1, 13)), "RMS");
    assert_eq!(*sh.get(r0 + 1, 14), Val::Num(0.25));
}

/// 像面を途中の面に置いた解析は、見出しに面と距離が出る（系の像面の値と読まれない）。題を付けた節では図の上の 1 行に
#[test]
fn a_section_at_an_intermediate_surface_says_so() {
    let s = a0();
    let at = serde_json::json!({"image_at": {"surface": 3, "offset": 1.1}});
    let v = serde_json::json!({"items": [
        {"kind": "analysis", "name": "spot", "params": at},
        {"kind": "analysis", "name": "spot"},
        {"kind": "analysis", "name": "spot", "title": "Behind the lens", "params": at}
    ]});
    let o = Options {
        layout: Some(ReportLayout::from_value(&v).unwrap()),
        ..Default::default()
    };
    let r = html(&Cx::new(&s), &[], &o, &one()).unwrap();
    assert!(r.notes.is_empty(), "{:?}", r.notes);
    assert!(r.html.contains(">Spot diagram @ 3 +1.1 mm</h2>"));
    assert!(r.html.contains(">Spot diagram</h2>"));
    assert!(r.html.contains(">Behind the lens</h2>"));
    assert_eq!(r.html.matches("Image plane: 3 +1.1 mm").count(), 1);
}

/// 節の並び: 並びの順に節（要約は 3 節、状態が 1 つ以下なら状態の節は無い）、同じ解析を重ねると目次の鍵に -2、見出しを変えられ、
/// 解析の設定を既定に重ねる、レイアウトの節は注記つきの断面図。並びの読みは知らない種類・キーを誤りに
#[test]
fn layout_orders_sections() {
    let s = a0();
    let v = serde_json::json!({"items": [
        {"kind": "analysis", "name": "mtf", "title": "MTF at 0.6 µm", "params": {"wave": 1}},
        {"kind": "states"},
        {"kind": "summary"},
        {"kind": "layout", "dims": true},
        {"kind": "analysis", "name": "mtf"},
        {"kind": "summary"}
    ]});
    let o = Options {
        layout: Some(ReportLayout::from_value(&v).unwrap()),
        ..Default::default()
    };
    let h = html(&Cx::new(&s), &[], &o, &one()).unwrap().html;
    let ids: Vec<&str> = h
        .match_indices(r#"<h2 id=""#)
        .map(|(i, m)| {
            let t = &h[i + m.len()..];
            &t[..t.find('"').unwrap()]
        })
        .collect();
    assert_eq!(
        ids[..6],
        ["mtf", "summary", "general", "fields", "layout", "mtf-2"]
    );
    assert!(h.contains(">MTF at 0.6 µm<"));
    assert!(!h.contains(r#"id="states""#) && !h.contains(r#"id="surfaces""#));
    assert!(h.contains(r#"<figure class="layout">"#));
    // 解析を省くと並びの解析も外す
    let no = Options {
        no_analyses: true,
        ..o.clone()
    };
    assert!(!html(&Cx::new(&s), &[], &no, &one())
        .unwrap()
        .html
        .contains(r#"id="mtf""#));
    for (bad, msg) in [
        (
            serde_json::json!({"items": [{"kind": "nope"}]}),
            "report layout item 1: ",
        ),
        (
            serde_json::json!({"items": [{"kind": "summary", "x": 1}]}),
            "report layout item 1: ",
        ),
        (
            serde_json::json!({"order": []}),
            "the report layout needs items",
        ),
        (
            serde_json::json!({"items": [], "x": 1}),
            "the report layout has an unknown key x",
        ),
    ] {
        let e = ReportLayout::from_value(&bad).unwrap_err();
        assert!(e.starts_with(msg), "{e}");
    }
    let bad = ReportLayout::from_value(
        &serde_json::json!({"items": [{"kind": "analysis", "name": "info"}]}),
    )
    .unwrap();
    assert!(check_layout(&bad).is_err());
    // 書いて読み戻すと同じ（既定から変えない欄は書かない）
    let l = o.layout.clone().unwrap();
    let back = l.to_value();
    assert_eq!(back["items"][1], serde_json::json!({"kind": "states"}));
    assert_eq!(ReportLayout::from_value(&back).unwrap(), l);
}

/// 状態の節（HTML）: 状態ごとの主な値の表と、状態で値の変わる面だけの表。面の数がそろわない状態の欄は空け、その旨を書く。
/// 表紙にどの状態の系か。状態が 1 つなら節も表紙の状態も無く、読めなければ理由を注意に
#[test]
fn states_stand_side_by_side_in_the_html() {
    let s = a0();
    let mut far = s.clone();
    far.edit(|p| {
        p.surfaces[2].t = 7.125;
        Ok(())
    })
    .unwrap();
    let mut cut = s.clone();
    cut.edit(|p| {
        p.surfaces.remove(2);
        Ok(())
    })
    .unwrap();
    let o = Options {
        no_analyses: true,
        state: "near".into(),
        ..Default::default()
    };
    let two = vec![("near".to_string(), s.clone()), ("far <1>".into(), far)];
    let sec = |h: &str| -> String {
        let i = h.find(r#"<h2 id="states">"#).unwrap();
        let t = &h[i + 1..];
        t[..t.find("<h2 ").unwrap()].to_string()
    };
    let h = html(
        &Cx::new(&s),
        &[],
        &o,
        &Ok((two.clone(), vec!["a note of a state".into()])),
    )
    .unwrap();
    assert!(h.html.contains(r##"<a href="#states">States</a>"##));
    assert!(h.html.contains("State: near"), "{}", h.html);
    assert!(h.notes.iter().any(|n| n == "a note of a state"));
    let t = sec(&h.html);
    let head = "<th>Item</th><th>near</th><th>far &lt;1&gt;</th>";
    assert_eq!(t.matches(head).count(), 2, "{t}");
    assert!(t.contains("Effective focal length [mm]"), "{t}");
    let d = len(s.surfaces[2].t);
    assert!(
        t.contains(&format!(
            "<td>Surface 2 Thickness [mm]</td><td>{d}</td><td>7.125</td>"
        )),
        "{t}"
    );
    // 像面までの間隔（面 7）はソルブで決まるので、面 2 と一緒に変わる
    assert!(t.contains("<td>Surface 7 Thickness [mm]</td>"), "{t}");
    assert_eq!(t.matches("<td>Surface ").count(), 2, "{t}");

    let mut three = two.clone();
    three.push(("cut".into(), cut));
    let t = sec(&html(&Cx::new(&s), &[], &o, &Ok((three, vec![])))
        .unwrap()
        .html);
    assert!(t.contains("<td>7.125</td><td></td>"), "{t}");
    assert!(t.contains("The surfaces of cut are not compared"), "{t}");

    let h = html(&Cx::new(&s), &[], &o, &Ok((two[..1].to_vec(), vec![]))).unwrap();
    assert!(!h.html.contains(r#"id="states""#) && !h.html.contains("State: near"));
    let h = html(&Cx::new(&s), &[], &o, &Err("no such file".into())).unwrap();
    assert!(!h.html.contains(r#"id="states""#));
    assert!(h.notes.iter().any(|n| n == "states: no such file"));
}

/// 状態が多いと、紙の幅に入る列ずつの表に分かれ、どの状態の値も 1 回ずつ出る。違いの小さい値は、違いの見える桁まで出す
#[test]
fn many_states_are_split_to_fit_the_paper() {
    let s = a0();
    let states: Vec<_> = (0..20)
        .map(|k| {
            let mut x = s.clone();
            x.edit(|p| {
                p.surfaces[2].t = 50.0 + 1e-5 * f64::from(k);
                Ok(())
            })
            .unwrap();
            (format!("zoom position {k:02}"), x)
        })
        .collect();
    let o = Options {
        no_analyses: true,
        ..Default::default()
    };
    let h = html(&Cx::new(&s), &[], &o, &Ok((states, vec![])))
        .unwrap()
        .html;
    let i = h.find(r#"<h2 id="states">"#).unwrap();
    let t = &h[i..i + 1 + h[i + 1..].find("<h2 ").unwrap()];
    let heads: Vec<usize> = (t.split("<thead>").skip(1))
        .map(|x| x[..x.find("</thead>").unwrap()].matches("<th>").count())
        .collect();
    assert!(heads.iter().all(|&n| (2..=8).contains(&n)), "{heads:?}");
    for k in 0..20 {
        let name = format!("<th>zoom position {k:02}</th>");
        assert_eq!(t.matches(&name).count(), 2, "{name}");
        let v = lensbench_core::text::fmt_num(50.0 + 1e-5 * f64::from(k));
        assert_eq!(t.matches(&format!("<td>{v}</td>")).count(), 1, "{v}: {t}");
    }
}
