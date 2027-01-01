//! 結果を画面で見せる表

use lensbench_core::text::fmt_num;
use lensbench_gui_model::results::sheet::*;
use lensbench_gui_model::results::tables::Cell;

use serde_json::json;

#[test]
fn numbers_are_short() {
    assert_eq!(fmt_num(2.0), "2");
    assert_eq!(fmt_num(33.124650689903426), "33.124651");
    assert_eq!(fmt_num(4e-10), "4.00000e-10");
    assert_eq!(shown(&Cell::Num("0.001".into()), 1e3), "1");
    // 倍率の付く値の丸めの残りだけ 0 に（単位の無い値は小さくてもそのまま）
    assert_eq!(shown(&Cell::Num("-3.4e-17".into()), 1e3), "0");
    assert_eq!(shown(&Cell::Num("4e-13".into()), 1.0), "4.00000e-13");
    assert_eq!(shown(&Cell::Empty, 1.0), "—");
    assert_eq!(shown(&Cell::Text("N-BK7".into()), 1.0), "N-BK7");
}

/// 基点: 単位の行・木の見出しは出さず、項目の表と「物体側・像側」の表になる
#[test]
fn cardinal_points_are_two_tables() {
    let v = json!({"unit": "mm", "wave": 2, "efl": 50.0,
        "index": {"object": 1.0, "image": 1.0},
        "focal": {"object": -39.5, "image": 0.0}, "bfl": 0.0});
    let s = Sheets::new("cardinal", &v).sheets;
    assert_eq!(s.len(), 2);
    let rows: Vec<&str> = s[0].rows.iter().map(|r| r[0].as_str()).collect();
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(rows.contains(&"Effective focal length [mm]"), "{rows:?}");
    assert_eq!(s[1].cols[1].name, "Object side");
    let row: Vec<String> = (0..3).map(|c| s[1].text(1, c)).collect();
    assert_eq!(row, ["Focal point [mm]", "-39.5", "0"]);
}

/// どの行でも空の列は出さない
#[test]
fn empty_columns_are_hidden() {
    let v = json!({"rows": [{"part": "A", "note": ""}, {"part": "B", "note": null}]});
    let s = Sheets::new("bom", &v).sheets;
    assert_eq!(s[0].cols.len(), 1);
    assert_eq!(s[0].rows, [["A"], ["B"]]);
}

/// 品番・メモなど、数に読める文字は書き換えない
#[test]
fn text_that_reads_as_a_number_is_kept() {
    let v = json!({"rows": [{"part": "0123", "count": 2.50}, {"part": "49E3", "count": 1}, {"part": "nan", "count": 1}]});
    let s = Sheets::new("bom", &v).sheets;
    let part: Vec<String> = (0..3).map(|r| s[0].text(r, 0)).collect();
    assert_eq!(part, ["0123", "49E3", "nan"]);
    assert_eq!(s[0].text(0, 1), "2.5");
}

/// 並べ替えの順は、数・数に読める文字・ほかの文字・空が混ざっても矛盾しない（矛盾すると sort_by が panic する）
#[test]
fn the_sort_order_is_total() {
    let n = |t: &str| Cell::Num(t.into());
    let t = |t: &str| Cell::Text(t.into());
    let c = [
        n("9"),
        n("10"),
        n("-1e3"),
        t("10"),
        t("1a"),
        t("9"),
        t("nan"),
        t(""),
        Cell::Empty,
        Cell::Flag(true),
    ];
    let o = |a: &Cell, b: &Cell| order((a, 1.0), (b, 1.0));
    for a in &c {
        for b in &c {
            assert_eq!(o(a, b), o(b, a).reverse(), "{a:?} {b:?}");
            for d in &c {
                if o(a, b).is_le() && o(b, d).is_le() {
                    assert!(o(a, d).is_le(), "{a:?} {b:?} {d:?}");
                }
            }
        }
    }
    assert!(o(&n("9"), &n("10")).is_lt() && o(&n("10"), &t("1a")).is_lt());
}

/// 注意の文は題の行の印から見せるので、表には出さない。空の文字は値なしと同じに見せる
#[test]
fn notes_are_not_in_the_tables() {
    let v = json!({"rows": [{"glass": "", "x": 1}, {"glass": "F2", "x": 2}],
        "z": [0, 1, 2, 3, 4], "warnings": ["a long note"]});
    let all = Sheets::new("field-curvature", &v).sheets;
    assert_eq!(all.len(), 2);
    let texts = |s: &Sheet| -> Vec<String> {
        (0..s.rows.len())
            .flat_map(|r| (0..s.cols.len()).map(move |c| s.text(r, c)))
            .collect()
    };
    assert!(all.iter().flat_map(texts).all(|t| !t.contains("note")));
    assert!(all.iter().flat_map(texts).any(|t| t == "—"));
}

/// 見出しを押すたびに、小さい順・大きい順・元の順
#[test]
fn pressing_a_heading_turns_the_order() {
    let v = json!({"rows": [{"n": 2, "p": "b"}, {"n": 10, "p": "a"}, {"n": 1, "p": "c"}]});
    let s = &Sheets::new("bom", &v).sheets[0];
    let (mut sort, mut seen) = (None, Vec::new());
    for _ in 0..3 {
        sort = next_sort(sort, 0);
        seen.push((sort_mark(sort, 0), s.order(sort)));
    }
    assert_eq!(
        seen,
        [
            (" ▲", vec![2, 0, 1]),
            (" ▼", vec![1, 0, 2]),
            ("", vec![0, 1, 2])
        ]
    );
    assert_eq!(next_sort(Some((0, true)), 1), Some((1, false)));
}

/// 長い JSON は字の途中で切らず、断りを添える
#[test]
fn a_long_json_is_cut_with_a_note() {
    assert_eq!(json_text(&json!([1])), "[\n  1\n]");
    let t = json_text(&json!("長".repeat(100_000)));
    assert!(t.len() < 201_000 && t.contains("truncated"), "{}", t.len());
}

/// 部品表の CSV は人に渡す表: 画面の見出しと言葉の表 1 つに合計が続き、ファイルの頭に BOM がある。ほかの解析は鍵の名前のまま
#[test]
fn a_parts_list_is_one_table_for_people() {
    let v = json!({
        "by": "part",
        "rows": [
            {"kind": "lens", "origin": "catalog", "part": "AC254", "count": 2},
            {"kind": "lens", "origin": "custom", "part": "", "count": 1},
        ],
        "pieces": 3,
        "total_price": [{"currency": "JPY", "amount": 12000.0}],
        "states": [""],
        "notes": ["the total price leaves out 1 part(s) without a price"],
    });
    let t = csv_file("bom", &v);
    let t = t.strip_prefix('\u{feff}').expect("a BOM");
    let lines: Vec<&str> = t.lines().collect();
    assert!(!lines[0].contains("kind"), "{t}");
    assert!(
        lines[1].contains("Catalog") && lines[2].contains("Custom"),
        "{t}"
    );
    let gap = lines
        .iter()
        .position(|l| l.is_empty() || *l == "\"\"")
        .expect("a gap");
    assert_eq!(gap, 3, "{t}");
    assert!(t.contains("12000,JPY") && !t.contains("part\n"), "{t}");
    // 合計に入れていない品の注意が終わりに付き、値の無い行（状態を分けない表の「状態」）は無い
    assert!(
        t.ends_with("the total price leaves out 1 part(s) without a price\n"),
        "{t}"
    );
    assert!(!t.contains("State"), "{t}");
    let other = csv_file("spot", &json!({"rows": [{"rms_um": 1.25}]}));
    assert!(
        other.contains("rms_um") && !other.starts_with('\u{feff}'),
        "{other}"
    );
}
