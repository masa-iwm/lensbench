//! 画面を描かない回にも、IME とカーソルを前の画面のまま OS に伝える。
//!
//! eframe は、頼んだ描画が 250 ms 来ないと [`eframe::App::logic`] だけを回し、その回の出力を OS に渡す。何も
//! 入れないと「字の入る所は無い」になって IME が外れ、変換が途中で切れて続きのキーが素の字で届く。起動して最初の
//! 変換では Windows の IME の準備が長く、描画がこれだけ遅れる。

use egui::output::IMEOutput;
use egui::{Context, CursorIcon};

/// 最後に描いた画面が OS に伝えたこと
#[derive(Default)]
pub(super) struct HeldOutput {
    ime: Option<IMEOutput>,
    cursor: CursorIcon,
}

impl HeldOutput {
    /// 画面を描き終えたら呼ぶ
    pub(super) fn keep(&mut self, ctx: &Context) {
        ctx.output(|o| {
            self.ime = o.ime.map(|ime| IMEOutput {
                should_interrupt_composition: false,
                ..ime
            });
            self.cursor = o.cursor_icon;
        });
    }

    /// [`eframe::App::logic`] で呼ぶ。描く回にも呼ばれるので、描く回は初めに [`clear`] で消す
    pub(super) fn tell(&self, ctx: &Context) {
        ctx.output_mut(|o| {
            o.ime = self.ime;
            o.cursor_icon = self.cursor;
        });
    }
}

/// 画面を描く前に、[`HeldOutput::tell`] が入れたものを消す
pub(super) fn clear(ctx: &Context) {
    ctx.output_mut(|o| {
        o.ime = None;
        o.cursor_icon = CursorIcon::default();
    });
}
