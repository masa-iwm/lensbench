//! serve の要求で変えた組合せを GUI が追う

use super::*;

/// serve の外（同じプロセスの serve の要求）で組合せを変えると、GUI はそれを今の組合せにして組み直し、元に戻せる
#[test]
fn gui_follows_combination_changed_through_serve() {
    let _g = serial();
    let mut h = harness(Args::default());
    click(&mut h, "+ Add a surface");
    let gap = h.state().c.doc.combo.stop_gap;
    lensbench_engine::call(
        "combo_edit",
        &serde_json::json!({ "ops": [{ "path": ["stop_gap"], "value": gap + 3.0 }] }),
        None,
    )
    .unwrap();
    settle(&mut h);
    let app = h.state();
    assert_eq!(app.c.doc.combo.stop_gap, gap + 3.0, "{}", app.test_state());
    assert_eq!(app.c.loc.built_combo.get(), Some(&app.c.doc.combo));
    // serve の set も組合せに当たり、GUI が追う（絞りの後の間隔）
    lensbench_engine::call(
        "set",
        &serde_json::json!({ "values": { "1.t": gap + 4.0 } }),
        None,
    )
    .unwrap();
    settle(&mut h);
    assert_eq!(h.state().c.doc.combo.stop_gap, gap + 4.0);
    // GUI の元に戻すで戻る
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(h.state().c.doc.combo.stop_gap, gap + 3.0);
    // 外の変更の後、追う前に GUI の読むだけの要求の返事を受けても追う（返事で版を見たことにしない）
    let r = lensbench_engine::session::global().rev();
    lensbench_engine::call(
        "combo_edit",
        &serde_json::json!({ "ops": [{ "path": ["stop_gap"], "value": gap + 6.0 }] }),
        None,
    )
    .unwrap();
    assert!(lensbench_engine::session::global().rev() > r);
    h.state_mut()
        .c
        .call(Tag::Info, Call::json("system", serde_json::json!({})));
    settle(&mut h);
    assert_eq!(
        h.state().c.doc.combo.stop_gap,
        gap + 6.0,
        "{}",
        h.state().test_state()
    );
}
