//! 注意の一覧の行

use lensbench_gui_model::notices::{clipping, copy_text, At, Clip, Found, Row};
use lensbench_project::notices::{Notice, Target};
use serde_json::json;

/// ケラレの行は、光線を切っている部品だけ
#[test]
fn clipping_keeps_the_parts_that_cut() {
    let v = json!({"parts": [
        {"name": "tube", "first_max_pct": 0.0},
        {"name": "ring", "first_max_pct": 12.0},
        {"name": "H exit", "part_of": "H", "first_max_pct": 5.0},
    ]});
    let clip = |name, part, pct| Clip { name, part, pct };
    let want = [clip("ring", "ring", 12.0), clip("H exit", "H", 5.0)];
    assert_eq!(clipping(&v), want);
    assert!(clipping(&json!({"error": "x"})).is_empty());
}

/// 写す文は 1 行 1 件（文の中の改行・タブは空白に）
#[test]
fn copied_rows_stay_on_one_line() {
    let r = Row {
        error: true,
        kind: "Glass",
        text: "a\nb\tc".into(),
        at: None,
    };
    assert_eq!(copy_text(&[r]), "Level\tType\tText\nError\tGlass\ta b c");
}

/// 誤りが先に並び、数は行の数と合う
#[test]
fn errors_come_first_and_the_counts_match() {
    let notice = |error, text: &str| Notice {
        kind: "mech".into(),
        error,
        text: text.into(),
        target: Some(Target::Mech("ring".into())),
    };
    let doc = [notice(false, "close"), notice(true, "hits")];
    let glass = ["N-BK7".to_string()];
    let f = Found {
        last_error: Some("bad"),
        cards: vec![(7, "spot", "no rays")],
        doc: &doc,
        clipping: vec![Clip {
            name: "ring",
            part: "ring",
            pct: 5.0,
        }],
        model_glass: Some("X1"),
        builtin: &glass,
    };
    let rows = f.rows(&|cmd| cmd.to_uppercase());
    let errors: Vec<&str> = (rows.iter().filter(|r| r.error))
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(errors, ["bad", "SPOT: no rays", "hits"]);
    assert!(rows[..3].iter().all(|r| r.error));
    assert_eq!(f.counts(), (3, rows.len() - 3));
    assert_eq!(rows[1].at, Some(At::Card(7)));
    assert_eq!(rows[2].at, Some(At::Doc(Target::Mech("ring".into()))));
    assert_eq!(Found::default().counts(), (0, 0));
}
