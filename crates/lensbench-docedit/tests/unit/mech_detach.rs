//! 機構部品をカタログから外す（[`MechExt::detach`]）

use lensbench_docedit::elem::mech::new_mech;
use lensbench_docedit::elem::MechExt;

fn parts() -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lenses/LBP/parts.json")
        .display()
        .to_string()
}

/// 品の寸法を部品の mech に写し、置き方はそのまま。名前が空なら品の名前になる
#[test]
fn detach_copies_the_item_dimensions() {
    let mut m = new_mech("", "", &parts(), "TUBE-25-30");
    m.set_on("L1", 1);
    m.holds = vec!["L1".into()];
    m.seat = true;
    m.reversed = true;
    let want = m.lookup().unwrap().mech().cloned().unwrap();
    m.detach().unwrap();
    assert!(m.source.is_none());
    assert_eq!(m.mech.as_ref(), Some(&want));
    assert_eq!(m.name, "TUBE-25-30");
    assert_eq!((m.at(), m.face()), ("L1", 1));
    assert!(m.seat && m.reversed && m.holds == ["L1"]);
    // 外した部品は自分の寸法の品として引ける
    assert_eq!(m.lookup().unwrap().mech(), Some(&want));
    // もう一度は誤り（変えない）
    assert!(m.detach().is_err());
    assert_eq!(m.mech.as_ref(), Some(&want));
}

/// 寸法にねじの系列が無い品は、仕様の thread を写す（間隔環を同じ系列で探せるまま）。読めない品は誤りで変えない
#[test]
fn detach_keeps_the_thread_series_and_refuses_missing_items() {
    let dir = std::env::temp_dir().join(format!("lb-mech-detach-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("c.json");
    std::fs::write(
        &f,
        r#"{"version": 1, "items": {"T": {"kind": "tube",
            "mech": {"bores": [{"z0": 0, "z1": 10, "diameter": 20}], "length": 10},
            "specs": {"thread": "SM1"}}}}"#,
    )
    .unwrap();
    let mut m = new_mech("t", "", &f.display().to_string(), "T");
    m.detach().unwrap();
    assert_eq!(m.mech.as_ref().unwrap().thread, "SM1");
    assert_eq!(m.name, "t");
    let mut gone = new_mech("g", "", &f.display().to_string(), "NO-SUCH");
    let was = gone.clone();
    assert!(gone.detach().is_err());
    assert_eq!(gone, was);
    let _ = std::fs::remove_dir_all(&dir);
}
