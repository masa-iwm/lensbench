//! 画面の写しで刷る図の頼みと、届いた写しの受け取り（頼むのは [`super::ana_menu`]）

use super::*;

/// 印刷を頼んだ図（[`Core::print_shot`]）。図の記述のある図は描くときに SVG にし、ほかは画面の写しを待つ
pub(super) struct PrintShot {
    /// パネル
    pub(super) id: u64,
    /// 解析の名前
    pub(super) cmd: String,
    /// 見出し
    pub(super) doc: lensbench_gui_model::print::PrintDoc,
    /// 図を描いて、写しを頼んだか
    pub(super) asked: bool,
    /// 図が描かれるのを（頼んだ後は、写しが届くのを）待ったフレームの数
    pub(super) passes: u8,
}

impl PrintShot {
    /// 図が描かれるのを待つフレームの数
    pub(super) const WAIT: u8 = 3;
    /// 写しが届くのを待つフレームの数（描いていた窓が閉じると届かない）
    pub(super) const LATE: u8 = 60;
}

impl App {
    /// 印刷の図の写しが届いたら切り出して印刷のページを開く。写しを使ったら true
    pub(super) fn take_print_shot(&mut self, ctx: &egui::Context) -> bool {
        let Some(s) = &mut self.c.print_shot else {
            return false;
        };
        if !s.asked {
            // 図を描かなかった（送られて見えない・閉じた）なら、写しは来ない
            s.passes += 1;
            if s.passes > PrintShot::WAIT {
                self.c.print_shot = None;
                self.c.fail(tr("The figure is not on the screen"));
            }
            ctx.request_repaint();
            return false;
        }
        let Some(img) = image_util::take_screenshot(ctx) else {
            s.passes += 1;
            if s.passes > PrintShot::LATE {
                self.c.print_shot = None;
                self.c.fail(tr("The figure is not on the screen"));
            }
            ctx.request_repaint();
            return true;
        };
        let Some(PrintShot {
            id, cmd, mut doc, ..
        }) = self.c.print_shot.take()
        else {
            return true;
        };
        match self
            .c
            .fig_rects
            .get(&id)
            .and_then(|r| img.crop(*r))
            .ok_or_else(|| tr("The figure is not on the screen").to_string())
            .and_then(|part| image_util::png_bytes(&part))
        {
            Ok(b) => {
                doc.png = Some(b);
                doc.notes = self.c.figure_notes(ctx, id);
                self.c.finish_print(ctx, &cmd, doc);
            }
            Err(e) => self.c.fail(e),
        }
        // 同じ写しを待っていたほかの頼み（図の画像のコピーなど）は写しを頼み直す
        if self.c.shot.is_some() || widgets::fig_nav::pending_shot(ctx).is_some() {
            image_util::request_screenshot(ctx);
        }
        true
    }
}
