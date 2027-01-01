//! カードの図の画像: 画面の写しは見えている所だけなので、図の全体（スクロールで隠れた所も）を画面の外で描き直す

use super::*;
use lensbench_gui_kit::widgets::fig_nav;

/// カードの図の画像の頼み（[`Core::card_shot`]）
pub(super) enum CardShot {
    /// 次に図を描くときに作る: カード、写すか（false は保存）、ファイルの名前、待ったフレームの数
    Asked(u64, bool, String, u8),
    /// できた
    Made(egui::ColorImage, bool, String),
}

impl Core {
    /// カード id の図を画像にする（`copy` なら写す、ほかは名前 name で保存する）
    pub(super) fn ask_card_shot(&mut self, ctx: &egui::Context, id: u64, copy: bool, name: &str) {
        self.card_shot = Some(CardShot::Asked(id, copy, name.to_string(), 0));
        ctx.request_repaint();
    }

    /// カード id の図の画像を頼まれていれば、下に書き足す注意（図は画像だけで人に渡る）
    pub(super) fn card_shot_notes(&self, ctx: &egui::Context, id: u64) -> Option<Vec<String>> {
        let hit = matches!(&self.card_shot, Some(CardShot::Asked(x, ..)) if *x == id);
        hit.then(|| self.figure_notes(ctx, id))
    }

    /// できたカードの図の画像。頼んだ後に図が描かれなければ、やめて知らせる
    pub(super) fn card_picture(&mut self) -> Option<(egui::ColorImage, bool, String)> {
        /// 図が描かれるのを待つフレームの数
        const WAIT: u8 = 3;
        match self.card_shot.take()? {
            CardShot::Made(img, copy, name) => Some((img, copy, name)),
            CardShot::Asked(.., n) if n >= WAIT => {
                self.fail(tr("The figure is not on the screen"));
                None
            }
            CardShot::Asked(id, copy, name, n) => {
                self.card_shot = Some(CardShot::Asked(id, copy, name, n + 1));
                None
            }
        }
    }

    /// 図の画像を写す（`copy`）か、名前 `name` の PNG で保存する
    pub(super) fn deliver_image(
        &mut self,
        ctx: &egui::Context,
        img: egui::ColorImage,
        copy: bool,
        name: &str,
    ) {
        if copy {
            ctx.copy_image(img);
            self.info(tr("Copied the figure as an image"));
            return;
        }
        let d = crate::files::FileDialog::new()
            .add_filter("PNG", &["png"])
            .set_file_name(format!("{name}.png"));
        self.save_as(d, move |c, p| {
            match image_util::png_bytes(&img)
                .and_then(|b| lensbench_core::vfs::write(&p, b).map_err(|e| e.to_string()))
            {
                Ok(()) => c.info(trf("Saved to {}", &[&p.display()])),
                Err(e) => c.fail(format!("{}: {e}", p.display())),
            }
        });
    }
}

/// カードの図を `draw` で描く。画像を頼まれていれば（`notes` がある）、全体を画面の外でも描いて頼みに入れる。
/// 描けなければ（`draw` が false）何もしない
pub(super) fn with_shot(
    ui: &mut Ui,
    (shot, notes): (&mut Option<CardShot>, Option<&[String]>),
    mut draw: impl FnMut(&mut Ui) -> bool,
) -> bool {
    let card = ui.available_size();
    let done = draw(ui);
    let Some(notes) = notes.filter(|_| done) else {
        return done;
    };
    if let Some(CardShot::Asked(_, copy, name, _)) = shot.take() {
        let back = fig_nav::image_back(ui.ctx());
        let img = image_util::whole_figure(ui, card, back, notes, |ui| {
            draw(ui);
        });
        *shot = Some(CardShot::Made(img, copy, name));
        ui.ctx().request_repaint();
    }
    done
}
