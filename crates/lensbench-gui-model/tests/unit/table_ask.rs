//! 処方の表から始める窓の中身（表は作り物のレンズ）

use lensbench_docedit::lens_table::ConicMeaning;
use lensbench_gui_model::table_ask::{is_table, TableAsk};

const TABLE: &str = "
1 50 5 1.5168 64.1 20
2 -50 2 - - 20
3(stop) 0 45 - - 10
[aspherical data]
1 50 1 0
Focal length 90
F-number 5
nonsense = 1 2 3
";

/// 読めた値を表の値と並べ、ずれ・読めない行を出す。読み方を変えると読み直す
#[test]
fn a_table_is_read_and_compared() {
    let mut a = TableAsk::of("single", String::new());
    assert!(a.read().is_none() && a.answer().is_none());
    a.text = TABLE.into();
    let r = a.read().unwrap().as_ref().unwrap();
    assert_eq!(r.summary(), "3 surfaces");
    let rows = r.checks();
    let f = rows.iter().find(|x| x.quantity == "Focal length [mm]");
    let f = f.unwrap();
    assert_eq!((f.stated.as_str(), f.differs), ("90", true), "{f:?}");
    assert!(
        (f.value.parse::<f64>().unwrap() - 49.2).abs() < 0.5,
        "{f:?}"
    );
    let w = r.warnings();
    assert!(
        w.iter().any(|w| w.starts_with("Line 9 was not read")),
        "{w:?}"
    );
    let v = a.answer().unwrap();
    assert!(v["doc"]["states"].is_null() && v["said"].is_string());
    // コーニックの 1 は、意味を選べば球面か放物面の側か変わる
    let conic = |a: &mut TableAsk, k| {
        a.conic = k;
        a.answer().unwrap()["doc"].to_string().contains("\"conic\"")
    };
    assert!(!conic(&mut a, ConicMeaning::OnePlusK));
    assert!(conic(&mut a, ConicMeaning::K));
    assert!(a.answer().unwrap()["doc"].to_string().contains("\"max\""));
    a.no_apertures = true;
    assert!(!a.answer().unwrap()["doc"].to_string().contains("\"max\""));
    a.text = "1 x".into();
    assert!(a.read().unwrap().is_err() && a.answer().is_none());
}

#[test]
fn text_files_are_tables() {
    assert!(is_table("a/B.TXT".as_ref()) && !is_table("a.zmx".as_ref()));
}
