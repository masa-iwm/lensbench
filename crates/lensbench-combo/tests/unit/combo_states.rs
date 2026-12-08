//! `lensbench_combo::combo::states` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_combo::combo::*;

/// 状態を写して足すと状態ごとの値も写り、名前を変える・消すと値も付いていく
#[test]
fn add_copy_rename_remove_state() {
    let mut c = Combo::default();
    c.push_elem(Pick::new(ElemKind::Plate));
    c.states = vec!["A".into()];
    c.elem_mut(0).state_air_mut().insert("A".into(), 7.0);
    c.elem_mut(0)
        .set_state_edit("A", 0, "r", serde_json::json!(40.0));
    assert!(c.add_state("B", Some("A")));
    assert_eq!(c.states, ["A", "B"]);
    assert_eq!(c.state.as_deref(), Some("B"));
    assert_eq!(c.elems()[0].air_in(Some("B")), 7.0);
    assert_eq!(
        c.elems()[0].state_edit("B", 0, "r"),
        Some(&serde_json::json!(40.0))
    );
    assert!(!c.add_state("B", None));
    c.rename_state("B", "C").unwrap();
    assert!(c.rename_state("C", "A").is_err());
    assert_eq!(c.elems()[0].air_in(Some("C")), 7.0);
    assert!(!c.elems()[0].state_air().contains_key("B"));
    c.remove_state("C");
    assert_eq!(c.states, ["A"]);
    assert_eq!(c.state, None);
    assert!(!c.elems()[0].state_edits().contains_key("C"));
}
