//! 計算の条件（`conditions`）の試験: 留めたカードは帯を変えても変わらず、系の外の番号は全部に戻る

use lensbench_docedit::conditions::{effective, Conds};

#[test]
fn a_pinned_card_keeps_its_own_values() {
    let band = Conds { field: 2, wave: 1 };
    assert_eq!(effective(band, None), band);
    let pin = Conds { field: 3, wave: 0 };
    assert_eq!(effective(band, Some(pin)), pin);
    assert_eq!(effective(Conds::default(), Some(pin)), pin);
}

#[test]
fn numbers_outside_the_system_fall_back_to_all() {
    let c = Conds { field: 3, wave: 2 };
    assert_eq!(c.within(3, 2), c);
    assert_eq!(c.within(2, 2), Conds { field: 0, wave: 2 });
    assert_eq!(c.within(3, 1), Conds { field: 3, wave: 0 });
}

#[test]
fn the_saved_form_reads_missing_items_as_all() {
    let c: Conds = serde_json::from_str(r#"{"field": 2}"#).unwrap();
    assert_eq!(c, Conds { field: 2, wave: 0 });
}
