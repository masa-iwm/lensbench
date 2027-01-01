//! 表のキーの修飾キーの試験

use super::*;

impl Bench {
    /// 修飾キーつきで押し、同じフレームの中で修飾キーを離す（描画が遅いとき）
    fn quick_key(&mut self, k: Key, mods: Modifiers) {
        let key = Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: mods,
        };
        let released = Event::ModifiersChanged(Modifiers::NONE);
        self.frame_mods(vec![key, released], mods);
        self.frame(vec![]);
    }
}

/// 描画が遅く、修飾キーを離したのが同じフレームに届いても、押したときの修飾キーで決まる
#[test]
fn modifiers_released_in_the_same_frame_still_count() {
    let mut b = Bench::new(4);
    b.frame(vec![]);
    b.click(b.cell_pos(1, "Value"));
    b.quick_key(Key::ArrowDown, Modifiers::SHIFT);
    b.quick_key(Key::ArrowDown, Modifiers::SHIFT);
    assert_eq!(b.st.selection(), Some((1..=3, 1..=1)));
    b.text("0.1");
    b.quick_key(Key::Enter, Modifiers::COMMAND);
    b.frame(vec![]);
    let vals: Vec<_> = b.rows.0.iter().map(|r| r[1].as_str()).collect();
    assert_eq!(vals, ["0.5", "0.1", "0.1", "0.1"]);
    // Shift+Tab は前のセルへ（選んだだけのときも、打っているときも）
    b.click(b.cell_pos(1, "Value"));
    b.quick_key(Key::Tab, Modifiers::SHIFT);
    assert_eq!(b.st.cur, Some((1, 0)));
    b.click(b.cell_pos(2, "Value"));
    b.text("7");
    b.quick_key(Key::Tab, Modifiers::SHIFT);
    assert_eq!((b.st.cur, b.rows.0[2][1].as_str()), (Some((2, 0)), "7"));
}
