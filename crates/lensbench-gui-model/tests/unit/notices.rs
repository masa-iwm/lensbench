//! 注意の一覧の行

use lensbench_gui_model::notices::{
    clipping, copy_text, head_text, new_macro_errors, result_notes, At, Clip, Found, Row,
};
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
        card_notes: vec![(8, "mtf", vec!["capped"])],
        figure_notes: vec![(9, "spot", vec!["other scale".into()])],
        doc: &doc,
        clipping: vec![Clip {
            name: "ring",
            part: "ring",
            pct: 5.0,
        }],
        unread: &[],
        kept_files: &[],
        written: &[],
        builtin: &glass,
    };
    let rows = f.rows(&|cmd| cmd.to_uppercase());
    let errors: Vec<&str> = (rows.iter().filter(|r| r.error))
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(errors, ["bad", "SPOT: no rays", "hits"]);
    assert!(rows[..3].iter().all(|r| r.error));
    // カードの結果の注意は一覧には並び、下の行の印の数には入らない
    let of_card: Vec<&Row> = (rows.iter().filter(|r| r.at == Some(At::Card(8)))).collect();
    assert_eq!(of_card.len(), 1);
    assert_eq!(of_card[0].text, "MTF: capped");
    // 図に付く注意（比べる相手との違いなど）も並ぶ
    assert!((rows.iter()).any(|r| r.at == Some(At::Card(9)) && r.text == "SPOT: other scale"));
    assert_eq!(f.counts(), (3, rows.len() - 5));
    assert_eq!(head_text(&rows), "3 errors · 3 notices · 2 from the cards");
    assert_eq!(rows[1].at, Some(At::Card(7)));
    assert_eq!(rows[2].at, Some(At::Doc(Target::Mech("ring".into()))));
    assert_eq!(Found::default().counts(), (0, 0));
}

/// 結果の注意は 2 つの鍵から集め、同じ文と、文書の注意にもある文（合わせた値の注意）は 1 度だけ
#[test]
fn result_notes_leave_out_the_ones_of_the_document() {
    let v = json!({"warnings": ["fitted", "capped", "capped"], "notes": ["n", 1], "z": [1.0]});
    let doc = [Notice {
        kind: "fit".into(),
        error: false,
        text: "fitted".into(),
        target: None,
    }];
    assert_eq!(result_notes(&v, &doc), ["capped", "n"]);
    assert_eq!(result_notes(&v, &[]), ["fitted", "capped", "n"]);
    assert!(result_notes(&json!({"error": "x"}), &[]).is_empty());
}

/// 新しく止まったマクロのソルブだけを下の行に出す。出した誤りは、文書の誤りと別には数えも並べもしない
#[test]
fn a_new_macro_error_is_told_once() {
    let notice = |kind: &str, text: &str| Notice {
        kind: kind.into(),
        error: true,
        text: text.into(),
        target: None,
    };
    let (a, b) = (notice("macro", "A stopped"), notice("macro", "B stopped"));
    let old = [a.clone(), notice("mech", "hits")];
    let now = [a, b, notice("mech", "hits more")];
    let said = new_macro_errors(&old, &now);
    assert_eq!(said.as_deref(), Some("B stopped"));
    assert_eq!(new_macro_errors(&now, &now), None);
    assert_eq!(new_macro_errors(&now, &[]), None);
    let both = new_macro_errors(&[], &now);
    assert_eq!(both.as_deref(), Some("A stopped\nB stopped"));
    let mut f = Found {
        last_error: both.as_deref(),
        doc: &now,
        ..Found::default()
    };
    assert_eq!((f.counts().0, f.rows(&|c| c.into()).len()), (3, 3));
    f.last_error = Some("another");
    assert_eq!((f.counts().0, f.rows(&|c| c.into()).len()), (4, 4));
}

/// .zmx に書けなかった物は、注意の行に残す
#[test]
fn what_a_written_file_left_out_stays_listed() {
    let written = ["Scheimpflug tilt is not in a .zmx".to_string()];
    let f = Found {
        written: &written,
        ..Found::default()
    };
    assert_eq!(f.counts(), (0, 1));
    let rows = f.rows(&|c| c.into());
    assert_eq!((rows[0].error, &rows[0].text), (false, &written[0]));
}

/// 読めなかった設定は誤りの行に出し、同じ文を下の行に出したものは重ねない
#[test]
fn unread_settings_are_errors() {
    let unread = ["design.zoom can't be read".to_string()];
    let mut f = Found {
        unread: &unread,
        ..Found::default()
    };
    assert_eq!((f.counts(), f.rows(&|c| c.into()).len()), ((1, 0), 1));
    f.last_error = Some(&unread[0]);
    assert_eq!((f.counts(), f.rows(&|c| c.into()).len()), ((1, 0), 1));
}
