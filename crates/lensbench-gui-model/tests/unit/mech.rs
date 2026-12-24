//! 機構部品の説明とケラレの行の試験

use lensbench_gui_model::mech::{check_lines, closed_lines};
use serde_json::{json, Value};

/// 部品の行: 計算中・誤り・視野と波長ごとの割合・収まりの注意。無い部品は空
#[test]
fn check_lines_of_one_part() {
    assert_eq!(
        check_lines("cage", &Value::Null),
        ["Mechanical vignetting: computing…"]
    );
    assert_eq!(
        check_lines("cage", &json!({ "error": "no mechanical parts" })),
        ["Mechanical vignetting: no mechanical parts"]
    );
    // 収まりの注意はその部品（part か other）の分だけ。誤りは ⚠
    let v = json!({
        "parts": [{ "name": "cage" }],
        "results": [],
        "fit": [
            { "part": "cage", "other": null, "error": true, "message": "cage: held element protrudes" },
            { "part": "tube", "other": "cage", "error": false, "message": "tube and cage overlap" },
            { "part": "tube", "other": null, "error": false, "message": "tube only" },
        ],
    });
    let lines = check_lines("cage", &v);
    assert_eq!(
        &lines[1..],
        ["⚠ cage: held element protrudes", "tube and cage overlap"]
    );
    let v = json!({
        "parts": [{"name": "A"}, {"name": "B"}],
        "results": [{"field": 1, "wave": 2, "passed_pct": 90.0, "parts": [
            {"first_pct": 0.0, "clipped_pct": 0.0}, {"first_pct": 10.0, "clipped_pct": 12.0}]}],
    });
    assert_eq!(check_lines("B", &v)[1..], ["⚠ 1, 2: 90.0 / 10.0 (12.0)"]);
    assert!(check_lines("C", &v).is_empty());
}

/// 穴の無い z の範囲ごとに閉じた壁の注意。穴が端まであれば無し。光軸を折る部品では出さない
#[test]
fn closed_walls_are_named() {
    let lines = |t: &str| closed_lines(&serde_json::from_str(t).unwrap());
    let tube =
        r#"{"bores": [{"z0": 0, "z1": 30, "diameter": 23}], "length": 30, "outer_diameter": 30.5}"#;
    assert!(lines(tube).is_empty());
    assert_eq!(
        lines(&tube.replace(r#""z1": 30"#, r#""z1": 12"#)),
        ["⚠ No bore from z 12 to 30 mm: a closed wall that blocks the light"]
    );
    let fold = r#"{"bores": [{"z0": 0, "z1": 12, "diameter": 23}], "length": 30, "outer_diameter": 30.5,
        "holds": {"diameter": 25.4}, "fold": {"z": 12, "angle": 90, "exit": {"bores": []}}}"#;
    assert!(lines(fold).is_empty());
}
