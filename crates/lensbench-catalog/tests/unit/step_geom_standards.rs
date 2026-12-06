//! `lensbench_catalog::step::geom::standards` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_catalog::step::geom::standards::*;

/// 同梱の表は前の定数と同じ値。足す表は同じ名前を置き換え、新しいねじ・間隔を足す
#[test]
fn built_in_table_and_extension() {
    let mut s = Standards::parse(include_str!("../../src/step/geom/standards.json"), "t").unwrap();
    let sm1 = s.threads.iter().find(|t| t.name == "SM1").unwrap();
    assert!((sm1.major - 1.035 * 25.4).abs() < 1e-12 && (sm1.pitch - 25.4 / 40.0).abs() < 1e-12);
    let c = s.threads.iter().find(|t| t.name == "C-Mount").unwrap();
    assert!((c.pitch - 25.4 / 32.0).abs() < 1e-12 && !c.female_major && c.holds == 0.0);
    assert_eq!(s.rod_spacings_mm, [16.0, 26.87, 30.0, 60.0]);
    let add = Standards::parse(
        r#"{"threads":[{"name":"SM1","major_mm":26.3,"pitch_mm":0.635,"holds_mm":25.4},
            {"name":"M27","major_mm":27,"pitch_mm":0.75}],"rod_spacings_mm":[30,40]}"#,
        "t",
    )
    .unwrap();
    s.extend(add);
    assert_eq!(s.threads.len(), 6);
    assert_eq!(
        s.threads.iter().find(|t| t.name == "SM1").unwrap().major,
        26.3
    );
    assert_eq!(s.rod_spacings_mm, [16.0, 26.87, 30.0, 60.0, 40.0]);
    assert!(Standards::parse(
        r#"{"threads":[{"name":"x","major_mm":0,"pitch_mm":1}]}"#,
        "t"
    )
    .is_err());
    assert!(Standards::parse(r#"{"thread":[]}"#, "t").is_err());
}
