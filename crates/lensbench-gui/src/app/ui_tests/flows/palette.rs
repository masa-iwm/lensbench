//! コマンドパレットの開け閉め: ポインタだけで開いて閉じられ、閉じるとフォーカスが元の部品に戻る

use super::*;

const A0: &str = "tests/refs/A0/system.zmx";

impl Drive {
    fn palette_open(&self) -> bool {
        self.app().palette.open
    }

    /// 上の帯の「探す」を押す
    fn press_search(&mut self) {
        let at = self.app().palette.anchor.expect("no search button");
        self.click_at(at.center());
        self.settle();
    }

    /// 欄の右の ✖ を押す
    fn press_close(&mut self) -> egui::Rect {
        let x = self.h.query_all_by_label("Close").last();
        let x = x.and_then(|n| rect_of(&n)).expect("no close button");
        self.click_at(x.center());
        self.settle();
        x
    }

    fn focus_id(&self) -> Option<egui::Id> {
        self.h.ctx.memory(|m| m.focused())
    }
}

/// 外を押す・探す欄をもう一度押す・✖ のどれでも閉じる。中を押しても閉じない。窓の幅によらない
#[test]
fn flow_palette_closes_by_pointer() {
    let mut d = Drive::quiet("palette pointer", open(A0));
    for (w, h) in [(1600.0, 900.0), (900.0, 600.0), (390.0, 700.0)] {
        d.h.set_size(egui::vec2(w, h));
        d.settle();
        // 携帯の幅の上の帯は横に送る
        d.h.hover_at(egui::pos2(60.0, 20.0));
        d.h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(-1000.0, 0.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        d.h.run_steps(30);
        d.press_search();
        assert!(d.palette_open(), "{w}: not opened");
        d.press_search();
        assert!(!d.palette_open(), "{w}: the button");
        d.press_search();
        // 中（下の説明の行）
        let foot = by().predicate(|n| n.value().is_some_and(|t| t.starts_with("↑↓ select")));
        let foot =
            d.h.query_all(foot)
                .last()
                .and_then(|n| rect_of(&n))
                .expect("no hint");
        d.click_at(foot.center());
        d.settle();
        assert!(d.palette_open(), "{w}: closed by a click inside");
        let x = d.press_close();
        assert!(x.right() <= w, "{w}: {x:?}");
        assert!(!d.palette_open(), "{w}: ✖");
        d.press_search();
        d.click_at(egui::pos2(w / 2.0, h - 4.0));
        d.settle();
        assert!(!d.palette_open(), "{w}: a click outside");
    }
}

/// 閉じると、フォーカスは開く前の部品に戻る
#[test]
fn flow_palette_gives_the_focus_back() {
    let mut d = Drive::quiet("palette focus", open(A0));
    d.h.key_press(Key::Tab);
    d.settle();
    let was = d.focus_id();
    assert!(was.is_some());
    let ctrl_k = |d: &mut Drive| {
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::K);
        d.settle();
    };
    ctrl_k(&mut d);
    assert!(d.palette_open() && d.focus_id() != was);
    d.hit(Key::Escape);
    d.settle();
    assert_eq!(d.focus_id(), was, "Esc");
    ctrl_k(&mut d);
    ctrl_k(&mut d);
    assert!(!d.palette_open());
    assert_eq!(d.focus_id(), was, "Ctrl+K");
    // 選んでいた表のセルには、そのまま打てる
    for by_close in [false, true] {
        d.press("Surface 2 Thickness");
        d.press_search();
        if by_close {
            d.press_close();
        } else {
            d.press_search();
        }
        assert!(!d.palette_open());
        let t = if by_close { "6.25" } else { "6.75" };
        d.type_cell(t);
        assert!(d.doc_text().contains(t), "by_close {by_close}");
    }
}
