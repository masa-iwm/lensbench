//! 動き（プロジェクトの `motions`）を作る操作

use super::*;

const P6: &str = "examples/projects/P6_states_focus_group.json";

/// 状態から動きを作る: 使えない状態を外す → 状態の表の「…」から → 動きが文書に入る → 元に戻す・もう一度作ると置き換わる
#[test]
fn flow_states_become_a_motion() {
    let mut d = Drive::new("states to motion", open(P6));
    d.press_role("States", egui::accesskit::Role::Tab);
    let before = d.app().c.d.doc.truth_ref().clone();
    let make = "Make a focus motion from the states";
    d.press("More state table actions");
    d.press(make);
    // 要素を外した状態は、間をつなげない
    assert_eq!(d.app().test_state()["status_error"], true);
    assert!(*d.app().c.d.doc.truth_ref() == before);
    d.h.state_mut().c.d.p.states.toggle_used("no L3");
    for _ in 0..2 {
        d.press("More state table actions");
        d.press(make);
        assert_eq!(
            d.app().test_state()["status_error"],
            false,
            "{}",
            d.app().test_state()
        );
        let m = &d.app().c.d.doc.truth_ref().motions;
        assert_eq!((m.len(), m[0].at.len(), m[0].marks.len()), (1, 12, 2));
        assert_eq!(m[0].values["front.shift"][0], Some(0.3));
        // 組み直した後も、作った動きの知らせ（計算の注意も入る）が下の行に残る
        d.settle_rest();
        let said = d.app().c.d.status.text.clone();
        assert!(said.starts_with("Made the motion"), "{said}");
    }
    // 間隔の下限は、打ってもメニューが閉じず、そのまま作れる
    d.press("More state table actions");
    d.type_into("Smallest gap [mm]", 0, "90");
    assert_eq!(d.app().c.d.p.states.min_gap, 90.0);
    d.press(make);
    d.settle_rest();
    let said = d.app().c.d.status.text.clone();
    assert!(said.contains("less than the limit 90 mm"), "{said}");
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 3));
    d.settle();
    assert!(*d.app().c.d.doc.truth_ref() == before);
}
