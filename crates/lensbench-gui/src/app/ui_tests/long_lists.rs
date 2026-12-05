//! メニュー・一覧の送り

use super::*;

/// 見本の一覧・パネルを足す一覧は窓の下を超える分を送って選べる（低い窓で下の項目が選べなかった）
#[test]
fn long_menus_scroll_to_the_last_item() {
    let _g = serial();
    let mut h = harness(Args::default());
    h.state_mut().c.samples = (0..80).map(|i| format!("/s/S{i:02}_sample.zmx")).collect();
    h.run_steps(2);
    h.get_by_label("File").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Samples").hover();
    h.run_steps(4);
    let bottom = |h: &Harness<'static, App>, l: &str| {
        h.query_by_label(l)
            .and_then(|n| n.accesskit_node().bounding_box())
            .map(|b| b.y1)
    };
    // 送る前: 最初の項目は窓の中、最後の項目は窓の中に無い
    assert!(bottom(&h, "S00_sample").is_some_and(|y| y <= 820.0));
    assert!(!bottom(&h, "S79_sample").is_some_and(|y| y <= 820.0));
    let at = h
        .get_by_label("S00_sample")
        .accesskit_node()
        .bounding_box()
        .unwrap();
    h.event(egui::Event::PointerMoved(egui::pos2(
        (at.x0 + at.x1) as f32 / 2.0,
        (at.y0 + at.y1) as f32 / 2.0,
    )));
    for _ in 0..40 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -200.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(2);
    }
    h.run_steps(10);
    let y = bottom(&h, "S79_sample");
    assert!(y.is_some_and(|y| y <= 820.0), "{y:?}");
}
