//! 行を選ぶだけの表（カタログの品・ガラスの一覧など、セルを書き換えない表）の選択のキー操作。
//! 表の行を押した後は、書き換える表（[`super::sheet`]）と同じく ↑↓ で 1 行、Home・End（Ctrl もよい）で先頭・末尾へ
//! 選択が動く。PageUp・PageDown は見えている行の数だけ動く（書き換える表では数を増減するキー）。キーで動いたら、
//! 選んだ行が見える所まで表をスクロールする。検索の欄などにフォーカスがある間と、表の外を押した後はキーを取らない。
//!
//! 使い方: 描く前に [`PickRows::keys`] で動いた先を受け取り、[`PickRows::table`] で表にスクロールを足し、
//! 描いた後に [`PickRows::after`] で表の場所と行を押したかを渡す。位置はどれも表に並べた順（絞り込み・並べ替えの後）

use egui::{Key, Modifiers, Rect, Ui};
use egui_extras::TableBuilder;

/// 選ぶ表のキーの状態（パネルが表ごとに持つ）
#[derive(Debug, Clone, Default)]
pub struct PickRows {
    /// 表の行を押した後（キーを受ける）。表の外を押すと外れる
    active: bool,
    /// 次に描くとき、この位置の行が見える所までスクロールする
    reveal: Option<usize>,
    /// 前に描いたときに見えていた行の数（PageUp・PageDown で動く行の数）
    page: usize,
}

impl PickRows {
    /// 描く前に呼ぶ。n は並べる行の数、pos は選んだ行の位置（キーを押したときだけ呼ぶ。何万行の一覧で毎フレーム
    /// 探さない）。キーで選択が動いたら、動いた先の位置
    pub fn keys(
        &mut self,
        ui: &Ui,
        n: usize,
        pos: impl FnOnce() -> Option<usize>,
    ) -> Option<usize> {
        if !self.active || n == 0 || ui.memory(|m| m.focused().is_some()) {
            return None;
        }
        let key = ui.input_mut(|i| {
            // Shift・Alt 付きはほかの操作に渡す
            if i.modifiers.shift || i.modifiers.alt {
                return None;
            }
            [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::PageUp,
                Key::PageDown,
                Key::Home,
                Key::End,
            ]
            .into_iter()
            .find(|&k| {
                i.consume_key(Modifiers::NONE, k)
                    || (matches!(k, Key::Home | Key::End) && i.consume_key(Modifiers::COMMAND, k))
            })
        })?;
        let (last, page) = (n - 1, self.page.max(1));
        // 選んでいなければ、どのキーでも先頭（End は末尾）から
        let p = pos().map(|p| p.min(last));
        let to = match key {
            Key::Home => 0,
            Key::End => last,
            _ => match (p, key) {
                (None, _) => 0,
                (Some(p), Key::ArrowUp) => p.saturating_sub(1),
                (Some(p), Key::ArrowDown) => (p + 1).min(last),
                (Some(p), Key::PageUp) => p.saturating_sub(page),
                (Some(p), _) => (p + page).min(last),
            },
        };
        self.reveal = Some(to);
        (Some(to) != p).then_some(to)
    }

    /// 次に描くとき、位置 p の行が見える所までスクロールする（ほかの所で選んだとき）
    pub fn show(&mut self, p: usize) {
        self.reveal = Some(p);
    }

    /// 表の行を押した後に Enter を押したか（選んだ行を使う）。欄に入っているとき・メニューを開いているときは取らない
    pub fn enter(&self, ui: &Ui) -> bool {
        self.active
            && ui.memory(|m| m.focused().is_none())
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
    }

    /// キーで動いた後なら、表を動いた先の行が見える所までスクロールさせる
    pub fn table<'a>(&mut self, tb: TableBuilder<'a>) -> TableBuilder<'a> {
        match self.reveal.take() {
            // 動きながら近づけない（続けて押したときに行き先がずれる）
            Some(p) => tb.scroll_to_row(p, None).animate_scrolling(false),
            None => tb,
        }
    }

    /// 描いた後に呼ぶ。rect は表（見出しを含む）の見えている場所、head は見出しの高さ、row_h は行の高さ（中身）、
    /// clicked は行を押したか
    pub fn after(&mut self, ui: &Ui, rect: Rect, head: f32, row_h: f32, clicked: bool) {
        let t = &ui.visuals().table;
        let stride = row_h + t.cell_margin.sum().y + t.row_stroke.width;
        self.page = (((rect.height() - head) / stride).floor() as usize)
            .saturating_sub(1)
            .max(1);
        if clicked {
            self.active = true;
            // 前にフォーカスを取った欄（検索の欄など）から外す。残すとキーを取らない
            if let Some(f) = ui.memory(|m| m.focused()) {
                ui.memory_mut(|m| m.surrender_focus(f));
            }
        } else if ui.input(|i| i.pointer.any_click())
            && !ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| rect.contains(p))
        {
            self.active = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// キーを 1 つ押したフレームで keys を回す
    fn press(
        p: &mut PickRows,
        n: usize,
        pos: Option<usize>,
        key: Key,
        mods: Modifiers,
    ) -> Option<usize> {
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.events.push(egui::Event::ModifiersChanged(mods));
        raw.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: mods,
        });
        let mut out = None;
        let _ = ctx.run_ui(raw, |ui| out = p.keys(ui, n, || pos));
        out
    }

    #[test]
    fn keys_move_the_selection_only_after_a_click() {
        let mut p = PickRows::default();
        let n = Modifiers::NONE;
        assert_eq!(
            press(&mut p, 100, Some(5), Key::ArrowDown, n),
            None,
            "not active yet"
        );
        p.active = true;
        p.page = 10;
        assert_eq!(press(&mut p, 100, Some(5), Key::ArrowDown, n), Some(6));
        assert_eq!(press(&mut p, 100, Some(5), Key::ArrowUp, n), Some(4));
        assert_eq!(
            press(&mut p, 100, Some(0), Key::ArrowUp, n),
            None,
            "already at the top"
        );
        assert_eq!(press(&mut p, 100, Some(5), Key::PageDown, n), Some(15));
        assert_eq!(press(&mut p, 100, Some(95), Key::PageDown, n), Some(99));
        assert_eq!(press(&mut p, 100, Some(5), Key::PageUp, n), Some(0));
        assert_eq!(press(&mut p, 100, Some(5), Key::End, n), Some(99));
        assert_eq!(
            press(&mut p, 100, Some(5), Key::Home, Modifiers::COMMAND),
            Some(0)
        );
        assert_eq!(
            press(&mut p, 100, None, Key::ArrowDown, n),
            Some(0),
            "nothing selected"
        );
        assert_eq!(press(&mut p, 100, None, Key::End, n), Some(99));
        assert_eq!(
            press(&mut p, 0, None, Key::ArrowDown, n),
            None,
            "empty table"
        );
        // Shift・Alt 付きは取らない（ほかの操作に渡す）
        assert_eq!(
            press(&mut p, 100, Some(5), Key::ArrowDown, Modifiers::ALT),
            None
        );
    }
}
