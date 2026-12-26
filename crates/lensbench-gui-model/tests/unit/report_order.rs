//! 系のまとめの並びを直す決まり（[`lensbench_gui_model::report_order`]）

use lensbench_gui_model::report_order::{
    builtin, fixed_items, has_section, item_label, params_text, read_params, Op,
};
use serde_json::{json, Map};

#[test]
fn params_field_reads_objects_only() {
    assert_eq!(read_params("  ").unwrap(), Map::new());
    assert_eq!(read_params(r#"{"rays": 5}"#).unwrap()["rays"], json!(5));
    assert!(read_params("[1]").is_err());
    assert!(read_params("{").is_err());
}

/// 行を動かす・外す。端を越える操作はしない。同じ節は 1 つだけ足せる
#[test]
fn sections_move_and_are_added_once() {
    let mut l = builtin();
    let first = item_label(&l.items[1]);
    Op::Up(1).apply(&mut l.items);
    assert_eq!(item_label(&l.items[0]), first);
    let before = l.clone();
    let n = l.items.len();
    for op in [Op::Up(0), Op::Down(n - 1), Op::Remove(n)] {
        op.apply(&mut l.items);
    }
    assert_eq!(l, before);
    for it in fixed_items() {
        while let Some(i) = l.items.iter().position(|x| *x == it) {
            assert!(has_section(&l, &it));
            Op::Remove(i).apply(&mut l.items);
        }
        assert!(!has_section(&l, &it), "{it:?}");
    }
    let m = Map::from_iter([("rays".to_string(), json!(5))]);
    assert_eq!(read_params(&params_text(&m)).unwrap(), m);
    assert_eq!(params_text(&Map::new()), "");
}
