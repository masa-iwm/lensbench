//! `lensbench_engine::report` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::System;

use lensbench_engine::report::*;

#[test]
fn dates_and_numbers() {
    assert_eq!(civil(0), (1970, 1, 1));
    assert_eq!(civil(20_788), (2026, 12, 1));
    assert_eq!(civil(11_016), (2000, 2, 29));
    assert_eq!(num(f64::INFINITY, 6), "∞");
    assert_eq!(num(f64::NAN, 6), "—");
    assert_eq!(num(-45.01872193800704, 7), "-45.01872");
    assert_eq!(num(1.5e-6, 4), "1.500e-6");
    assert_eq!(num(5.8e-15, 7), "0");
    assert_eq!(len(3.0), "3");
    assert_eq!(len(51.50000000000001), "51.5");
    assert_eq!(
        lensbench_analysis::analysis::hexapolar(2).0.len(),
        1 + 6 + 12
    );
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
        &s,
        &[],
        &Options {
            source: "tests/refs/A0/system.zmx".into(),
            date: "2026-12-01".into(),
            ..Default::default()
        },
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
        &s,
        &[],
        &Options {
            no_analyses: true,
            ..Default::default()
        },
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
    let h = html(&s, &[], &o).unwrap().html;
    let at = |id: &str| h.find(&format!(r#"<h2 id="{id}">"#)).unwrap();
    // 同じ名前を重ねても節は 1 つ
    let twice = Options {
        analyses: vec!["mtf".into(), "seidel".into(), "mtf".into()],
        ..Default::default()
    };
    assert_eq!(twice.analysis_names(), ["mtf", "seidel"]);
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
        let e = html(&s, &[], &o).unwrap_err().to_string();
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
    let r = html(&s, &placed, &Options::default()).unwrap();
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
    let r = html(&s, &placed, &Options::default()).unwrap();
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
    let r = html(&s, &[], &Options::default()).unwrap();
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
