//! 結果のボードの持ち方（`board`）の試験: JSON の行き来、留めた条件、比べる相手と控え、組、系のまとめの並びとの行き来

use lensbench_docedit::board::{builtin_sets, Board, BoardSet, Card, CardSize, CardView, Compare};
use lensbench_docedit::conditions::Conds;
use lensbench_project::report_layout::{AnalysisItem, ReportItem, ReportLayout};
use serde_json::json;

fn board() -> Board {
    let mut b = Board::default();
    let mut c = Card::new("mtf");
    c.analysis.params.insert("max_freq".into(), json!(100.0));
    c.pin = Some(Conds { field: 2, wave: 0 });
    c.size = CardSize::Wide;
    c.view = CardView::Table;
    c.live = false;
    c.look = json!({"log": true});
    b.add(Card::new("spot"));
    b.add(c);
    b.keep("before", json!({"blocks": [], "gui": {"view": {}}}))
        .unwrap();
    b.set_compare(Some(Compare::Keep("before".into()))).unwrap();
    b
}

#[test]
fn the_board_round_trips_through_json() {
    let b = board();
    let v = b.to_value();
    // 既定の値は書かない。控えは gui を持たない
    assert_eq!(v["cards"][0], json!({"analysis": {"name": "spot"}}));
    assert_eq!(v["cards"][1]["size"], "2x1");
    assert_eq!(v["cards"][1]["view"], "table");
    assert_eq!(v["cards"][1]["live"], false);
    assert_eq!(v["compare"], "before");
    assert!(v["keeps"][0]["project"].get("gui").is_none());
    assert_eq!(Board::from_value(&v).unwrap(), b);
    assert_eq!(Board::default().to_value(), serde_json::Value::Null);
}

#[test]
fn comparing_with_an_open_document_is_not_saved() {
    let mut b = board();
    b.set_compare(Some(Compare::Doc(3))).unwrap();
    assert!(b.to_value().get("compare").is_none());
    b.doc_closed(4);
    assert_eq!(b.compare, Some(Compare::Doc(3)));
    b.doc_closed(3);
    assert_eq!(b.compare, None);
}

#[test]
fn unknown_keys_and_missing_keeps_are_errors() {
    let e = Board::from_value(&json!({"cards": [], "layout": 1})).unwrap_err();
    assert!(e.contains("layout"), "{e}");
    let e = Board::from_value(&json!({"cards": [{"analysis": {"name": "spot"}, "pinned": 1}]}))
        .unwrap_err();
    assert!(e.contains("card 1") && e.contains("pinned"), "{e}");
    let e = Board::from_value(&json!({"cards": [{"analysis": {"name": "spot", "parms": {}}}]}))
        .unwrap_err();
    assert!(e.contains("card 1") && e.contains("parms"), "{e}");
    // 系のまとめの並びの解析の項目も同じ型なので、中の知らないキーは誤り
    let e = serde_json::from_value::<ReportItem>(
        json!({"kind": "analysis", "name": "spot", "parms": {}}),
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("parms"), "{e}");
    assert!(
        serde_json::from_value::<ReportItem>(json!({"kind": "analysis", "name": "spot"})).is_ok()
    );
    let e = Board::from_value(&json!({"compare": "nope"})).unwrap_err();
    assert!(e.contains("nope"), "{e}");
    let e = Board::from_value(&json!({"keeps": [
        {"name": "a", "project": {}}, {"name": "a", "project": {}}
    ]}))
    .unwrap_err();
    assert!(e.contains("two keeps"), "{e}");
}

#[test]
fn keeps_replace_by_name_and_dropping_the_compared_keep_stops_comparing() {
    let mut b = board();
    b.keep("before", json!({"blocks": [1]})).unwrap();
    assert_eq!(b.keeps.len(), 1);
    assert_eq!(b.keep_of("before").unwrap().project, json!({"blocks": [1]}));
    assert!(b.keep("  ", json!({})).is_err());
    b.drop_keep("before");
    assert!(b.keeps.is_empty());
    assert_eq!(b.compare, None);
}

#[test]
fn field_and_wave_in_the_settings_become_the_pin() {
    let mut a = AnalysisItem::new("psf");
    a.params.insert("field".into(), json!(3));
    a.params.insert("wave".into(), json!(2));
    a.params.insert("sampling".into(), json!(64));
    let c = Card::of_item(a.clone());
    assert_eq!(c.pin, Some(Conds { field: 3, wave: 2 }));
    assert!(!c.analysis.params.contains_key("field"));
    // 系のまとめへは留めた値を戻す
    assert_eq!(c.report_item(Conds::default()), a);
    // 帯に従うカードは帯の値を入れる。全部（0）は入れない
    let free = Card::new("psf");
    let r = free.report_item(Conds { field: 2, wave: 0 });
    assert_eq!(r.params.get("field"), Some(&json!(2)));
    assert!(!r.params.contains_key("wave"));
}

#[test]
fn the_board_and_the_report_layout_share_the_analysis_items() {
    let b = board();
    let l = b.report_layout(Conds { field: 0, wave: 1 });
    let ana: Vec<&AnalysisItem> = l
        .items
        .iter()
        .filter_map(|x| match x {
            ReportItem::Analysis(a) => Some(a),
            _ => None,
        })
        .collect();
    assert_eq!(ana.len(), 2);
    assert_eq!(ana[0].name, "spot");
    assert_eq!(ana[0].params.get("wave"), Some(&json!(1)));
    assert_eq!(ana[1].params.get("field"), Some(&json!(2)));
    assert!(!ana[1].params.contains_key("wave"));
    // 要約などの既定の節はそのまま、既定の解析は入らない
    assert_eq!(
        l.items.len(),
        ReportLayout::with_analyses(&[])
            .without_analyses()
            .items
            .len()
            + 2
    );
    // 並びの解析からカードへ
    let back = Board::cards_of_report(&l);
    assert_eq!(back.len(), 2);
    assert_eq!(back[1].pin, Some(Conds { field: 2, wave: 0 }));
    assert_eq!(back[1].analysis.params.get("max_freq"), Some(&json!(100.0)));
}

#[test]
fn sets_keep_order_and_size() {
    let mut b = board();
    let s = b.to_set(" mine ");
    assert_eq!(s.name, "mine");
    b.move_card(1, 0);
    assert_eq!(b.cards[0].analysis.name, "mtf");
    b.move_card(0, 9);
    assert_eq!(b.cards[0].analysis.name, "mtf");
    b.apply_set(&s);
    assert_eq!(b.cards, s.cards);
    assert_eq!(b.compare, Some(Compare::Keep("before".into())));
    let v = serde_json::to_value(&s).unwrap();
    assert_eq!(BoardSet::from_value(&v).unwrap(), s);
    assert!(BoardSet::from_value(&json!({"name": "", "cards": []})).is_err());
    assert!(BoardSet::from_value(&json!({"name": "x", "order": []})).is_err());
}

/// 最初から持つ組の解析は、どれも登録された解析でカードの図が描ける（系のまとめにも載る）
#[test]
fn builtin_sets_name_real_analyses() {
    let sets = builtin_sets();
    assert_eq!(sets.len(), 4);
    for s in &sets {
        assert!(!s.cards.is_empty());
        for c in &s.cards {
            lensbench_engine::report::check_analysis(&c.analysis.name)
                .unwrap_or_else(|e| panic!("{}: {e}", s.name));
        }
    }
}
