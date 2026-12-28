//! 未完の品を補う値（欄の読み書き、仕様表・STEP から入れる決まり、保存する値、裏の読み取りのタイミング）

use lensbench_catalog::fill::FillFrom;
use lensbench_gui_model::catalog::fill::*;
use lensbench_gui_model::catalog::{parse_lenses, LensRow};
use serde_json::{json, Value};

fn row(missing: &[&str]) -> LensRow {
    let raw = json!({
        "vendor": "V", "part": "F-1", "incomplete": true, "missing": missing,
        "specs": { "diameter": 25 }, "source": { "catalog": "/x/V.json", "item": "F-1" },
    });
    parse_lenses(json!({ "lenses": [raw] })).remove(0)
}

/// ページの文字から一通りに決まる値（厚さ・径）
fn sure_values(missing: &[String], page: &str) -> Option<(Option<f64>, Option<Value>)> {
    let v = Values::of_page(missing, page)?;
    assert_eq!(v.from, FillFrom::Page);
    Some((v.thickness, v.diameter))
}

#[test]
fn diameter_text() {
    assert_eq!(parse_diameter("25"), Some(json!(25.0)));
    assert_eq!(parse_diameter(" 25 x 35 "), Some(json!([25.0, 35.0])));
    assert_eq!(parse_diameter("25×35"), Some(json!([25.0, 35.0])));
    assert_eq!(parse_diameter(""), None);
    assert_eq!(parse_diameter("-1"), None);
    assert_eq!(parse_diameter("abc"), None);
    assert_eq!(value_text(&json!([25.0, 35.0])), "25 x 35");
    assert_eq!(value_text(&json!(12.5)), "12.5");
}

#[test]
fn page_text_fills_empty_fields() {
    let mut w = Draft::new(row(&["thickness"]));
    assert_eq!(w.diameter, "25");
    assert!(w.thickness.is_empty());
    w.take_page("u".into(), "Thickness (mm):\n3.00 ±0.10\n");
    assert_eq!(w.thickness, "3");
    assert_eq!(w.from, FillFrom::Page);
    // 値の無いページでは欄を変えない
    w.thickness = "2".into();
    w.from = FillFrom::Manual;
    w.take_page("u".into(), "Access denied");
    assert_eq!(w.thickness, "2");
    assert!(w.read.as_ref().unwrap().1.found.is_empty());
}

/// 測った STEP の返事（serve の catalog_step）は、頼んだファイルの分だけ欄に入れる。品を替えた後・別のファイルの
/// 返事は捨てる
#[test]
fn step_reply_fills_only_the_asked_item() {
    let reply = |t: f64| {
        json!({ "files": [{ "file": "a.step", "thickness": t, "diameter": 25.0, "unit_mm": 1.0,
            "note": "", "frame": null, "merged": false, "mech": false, "retaining_rings": [] }] })
    };
    let ask = json!({ "files": ["a.step"] });
    let mut w = Draft::new(row(&["thickness"]));
    w.take_step("a.step".into());
    assert_eq!(w.take_step_call(), Some(ask.clone()));
    // 別のファイルの返事は捨てる
    w.stepped(&json!({ "files": ["b.step"] }), Ok(&reply(9.0)));
    assert!(w.thickness.is_empty() && w.step_wait.is_some());
    w.stepped(&ask, Ok(&reply(3.0)));
    assert_eq!((w.thickness.as_str(), w.from), ("3", FillFrom::Step));
    assert!(w.step_wait.is_none());
    // 品を替えた後に届いた前の品の返事は捨てる
    w.take_step("a.step".into());
    let mut w = Draft::new(row(&["thickness"]));
    w.stepped(&ask, Ok(&reply(4.0)));
    assert!(w.thickness.is_empty() && w.step.is_none());
}

/// 次の STEP を測ると、前の STEP から入れた値と枠は残らない（ガラスの無い STEP でも）。打った値は残る
#[test]
fn another_step_replaces_the_first() {
    let frame = json!({ "kind": "lens_tube", "length": 8.0, "outer_diameter": 30.0,
        "bores": [{ "z1": 8.0, "diameter": 23.0 }], "holds": { "diameter": 25.0, "seat_z": 2.0 } });
    let measure = |w: &mut Draft, file: &str, t: f64, frame: Value, mech: bool| {
        w.take_step(file.into());
        let ask = w.take_step_call().unwrap();
        let got = json!({ "files": [{ "file": file, "thickness": t, "diameter": 25.0, "unit_mm": 1.0,
            "note": "", "frame": frame, "merged": false, "mech": mech, "retaining_rings": [] }] });
        w.stepped(&ask, Ok(&got));
    };
    let mut w = Draft::new(row(&["thickness"]));
    measure(&mut w, "a.step", 3.0, frame.clone(), false);
    assert!(w.thickness == "3" && w.frame().is_some() && w.keep_frame);
    // 枠の無い品
    measure(&mut w, "b.step", 4.0, Value::Null, false);
    assert_eq!((w.thickness.as_str(), w.from), ("4", FillFrom::Step));
    assert!(w.frame().is_none() && w.values().unwrap().frame.is_none());
    // ガラスの無い部品
    measure(&mut w, "a.step", 3.0, frame.clone(), false);
    measure(&mut w, "tube.step", 9.0, Value::Null, true);
    assert!(w.thickness.is_empty() && w.frame_text().is_none() && w.values().is_none());
    // 打った値は残り、読んである仕様表の値で空の欄を埋める
    measure(&mut w, "a.step", 3.0, frame.clone(), false);
    (w.thickness, w.from) = ("2.5".into(), FillFrom::Manual);
    measure(&mut w, "tube.step", 9.0, Value::Null, true);
    assert_eq!((w.thickness.as_str(), w.from), ("2.5", FillFrom::Manual));
    let mut w = Draft::new(row(&["thickness"]));
    measure(&mut w, "a.step", 3.0, frame, false);
    w.take_page("u".into(), "Thickness (mm):\n3.10\n");
    assert_eq!(w.thickness, "3");
    measure(&mut w, "tube.step", 9.0, Value::Null, true);
    assert_eq!((w.thickness.as_str(), w.from), ("3.1", FillFrom::Page));
}

/// 仕様表から作る枠は、ガラスの座がいつも欄の厚さから決まる（STEP を測り直しても、厚さを打ち替えても）
#[test]
fn the_mount_of_the_page_follows_the_thickness() {
    let page = "Mount Thickness (mm):\n8.00\nMount Diameter (mm):\n30.50\nClear Aperture CA (mm):\n22.90\n";
    let mut w = Draft::new(row(&["thickness"]));
    let measure = |w: &mut Draft, t: f64| {
        w.take_step("a.step".into());
        let ask = w.take_step_call().unwrap();
        let got = json!({ "files": [{ "file": "a.step", "thickness": t, "diameter": 25.0, "unit_mm": 1.0,
            "note": "", "frame": null, "merged": false, "mech": false, "retaining_rings": [] }] });
        w.stepped(&ask, Ok(&got));
    };
    let seat = |w: &Draft| w.values().unwrap().frame.unwrap().0.holds.unwrap().seat_z;
    measure(&mut w, 2.0);
    w.take_page("u".into(), page);
    assert_eq!(seat(&w), 3.0);
    measure(&mut w, 6.0);
    assert_eq!(seat(&w), 1.0);
    w.thickness = "4".into();
    assert_eq!(seat(&w), 2.0);
    // 「マウントも保存する」を外したら、測り直しても外したまま。ページのほかの所を見ても枠は残る
    w.keep_frame = false;
    measure(&mut w, 6.0);
    w.take_page("u".into(), "Overview");
    assert!(w.values().unwrap().frame.is_none() && w.frame().is_some());
}

#[test]
fn sure_values_only_when_unambiguous() {
    let m = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let r = "Thickness (mm):\n3.00\nDiameter (mm):\n25.00\n";
    assert_eq!(
        sure_values(&m(&["thickness", "diameter"]), r),
        Some((Some(3.0), Some(json!(25.0))))
    );
    // 欄が無い（ボットの判定のページなど）
    assert_eq!(
        sure_values(&m(&["thickness"]), "Verify you are human"),
        None
    );
    // 同じ値の欄に違う値
    let r = "Thickness (mm): 3.00\nSubstrate Thickness (mm): 2.00\n";
    assert_eq!(sure_values(&m(&["thickness"]), r), None);
    // 決められない欄だけ
    let r = "Substrate Thickness (mm):\n2.00 & 3.00\n";
    assert_eq!(sure_values(&m(&["thickness"]), r), None);
    // ありえない大きさ
    let r = "Thickness (mm): 3000\n";
    assert_eq!(sure_values(&m(&["thickness"]), r), None);
}

#[test]
fn timings_per_site() {
    let t = Timings::parse(
        r#"{"default": {"gap_s": 6}, "sites": {"edmundoptics.com": {"gap_s": 12, "wait_s": 30}, "www.thorlabs.co.jp": {"dwell_s": 0.5}}}"#,
    )
    .unwrap();
    let (s, e) = t.for_url("https://www.edmundoptics.com/p/x/123/");
    assert_eq!(s, "edmundoptics.com");
    assert_eq!(
        e,
        Timing {
            dwell_s: 1.5,
            gap_s: 12.0,
            wait_s: 30.0
        }
    );
    let (s, th) = t.for_url("https://www.thorlabs.co.jp/a?b=1");
    assert_eq!(s, "www.thorlabs.co.jp");
    assert_eq!(
        th,
        Timing {
            dwell_s: 0.5,
            gap_s: 6.0,
            wait_s: 20.0
        }
    );
    // 設定に無いサイトはホスト名ごとに default
    let (s, o) = t.for_url("https://optosigma.com:443/us_en/x");
    assert_eq!(s, "optosigma.com");
    assert_eq!(
        o,
        Timing {
            dwell_s: 1.5,
            gap_s: 6.0,
            wait_s: 20.0
        }
    );
    // 似た名前のほかのサイトには当てない
    assert_eq!(
        t.for_url("https://notedmundoptics.com/").0,
        "notedmundoptics.com"
    );
    // 大きすぎる値は 1 日まで
    let t = r#"{"default": {"dwell_s": 1e20}, "sites": {"a.com": {"gap_s": 1e300}}}"#;
    let t = Timings::parse(t).unwrap();
    let (a, b) = (t.for_url("https://a.com/").1, t.for_url("https://b.com/").1);
    assert_eq!((a.dwell_s, a.gap_s, a.wait_s), (86400.0, 86400.0, 20.0));
    assert_eq!((b.dwell_s, b.gap_s), (86400.0, 5.0));
    // 誤り: 負の値・知らない項目
    assert!(Timings::parse(r#"{"sites": {"a.com": {"gap_s": -1}}}"#).is_err());
    assert!(Timings::parse(r#"{"default": {"gap": 1}}"#).is_err());
    assert_eq!(Timings::parse("{}").unwrap(), Timings::default());
}

/// 保存する値: 足りない値の欄が読めるまでは無い。STEP で測ったら枠と突き合わせる仕様も付き、仕様の径にすると
/// 枠に入る径も替わる
#[test]
fn values_wait_for_the_fields_and_carry_the_mount() {
    let mut w = Draft::new(row(&["thickness"]));
    assert!(w.asks("thickness") && !w.asks("diameter"));
    assert_eq!(w.values(), None);
    w.thickness = "0".into();
    assert_eq!(w.values(), None);
    w.thickness = "2.5".into();
    let v = w.values().unwrap();
    assert_eq!((v.thickness, v.diameter), (Some(2.5), Some(json!(25.0))));
    assert_eq!((v.from, v.frame, v.spec), (FillFrom::Manual, None, None));

    let frame = json!({ "kind": "lens_tube", "length": 8.0, "outer_diameter": 30.0,
        "bores": [{ "z1": 8.0, "diameter": 23.0 }], "holds": { "diameter": 23.0, "seat_z": 2.0 } });
    let step = json!({ "files": [{ "file": "a.stp", "thickness": 3.0, "diameter": 23.0, "unit_mm": 1.0,
        "note": "", "frame": frame, "merged": true, "mech": false, "retaining_rings": [] }] });
    w.take_step("a.stp".into());
    let ask = w.take_step_call().unwrap();
    w.stepped(&ask, Ok(&step));
    assert!(w.frame_text().unwrap().contains("smallest bore 23 mm"));
    w.use_spec_diameter(25.0);
    w.frame_reversed = true;
    let v = w.values().unwrap();
    let (f, reversed) = v.frame.unwrap();
    assert_eq!((f.holds.unwrap().diameter, reversed), (25.0, true));
    // 仕様の径にしたので、見えている径ではない
    assert!(!v.spec.unwrap().1);
    w.keep_frame = false;
    assert_eq!(w.values().unwrap().frame, None);
    // STEP でないファイルは測らない
    w.take_step("a.pdf".into());
    assert!(w.take_step_call().is_none() && w.step.unwrap().1.is_err());
}

/// 補足のカタログのファイルの名前には、パスに使えない字を残さない
#[test]
fn supplement_file_names() {
    assert_eq!(supplement_name("Edmund Optics/2"), "Edmund_Optics_2");
    assert_eq!(supplement_name(""), "vendor");
}
