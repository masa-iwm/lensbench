//! 自動保存の時刻に描き直しを予約し、描かれない間は自分で保存する。
//!
//! eframe は自動保存の時刻が来たかを、描いたフレームでしか見ない。変えた後に手を止めると次の操作まで描かれないので、
//! 描いたフレームごとに、次の保存の時刻に 1 回だけ描くよう頼む。保存の時刻のフレームでは頼まない（eframe がその
//! フレームの終わりに保存する）ので、止まっている画面を描き続けない。
//!
//! ウィンドウを最小化している間や画面のロック中は、eframe は `App::logic` だけを呼び、保存の時刻を見ない。このときは
//! `logic` の中で保存する。

use std::time::Duration;
use web_time::Instant;

/// 自動保存の間隔。Web 版は、ページを閉じるときに eframe（0.37 でも）が保存しない（"onbeforeunload" で待つので
/// 呼ばれない）ので、こまめに残す
pub(super) const EVERY: Duration =
    Duration::from_secs(if cfg!(target_arch = "wasm32") { 2 } else { 30 });

/// eframe の時計は保存の始め、こちらは保存の頼みを受けた時刻から測る。遅い側に寄せて、描いたときに必ず時刻を過ぎて
/// いるようにする
const LATE: Duration = Duration::from_millis(100);

pub(super) struct AutoSave {
    /// 最後に自動保存した時刻（初めは起動した時刻）
    saved: Instant,
    /// 前に見たときの egui の入力の時刻
    seen: Option<f64>,
}

impl Default for AutoSave {
    fn default() -> AutoSave {
        AutoSave {
            saved: Instant::now(),
            seen: None,
        }
    }
}

impl AutoSave {
    /// 保存した
    pub(super) fn saved(&mut self) {
        self.saved = Instant::now();
    }

    /// `App::logic` のたびに呼ぶ。保存の時刻の前なら、その時刻にまた呼ばれるよう頼む。時刻を過ぎていて、このフレームが
    /// 描かれない（終わりに eframe が保存しない）なら true。呼んだ側が保存する
    pub(super) fn tick(&mut self, ctx: &egui::Context) -> bool {
        // 入力の時刻は描くフレームの始めにだけ進む。最小化かどうかだけでは、ロック中などの描かれないフレームが分からない
        let now = ctx.input(|i| i.time);
        let drawn = self.seen.replace(now) != Some(now);
        if let Some(left) = (EVERY + LATE).checked_sub(self.saved.elapsed()) {
            ctx.request_repaint_after_for(left, egui::ViewportId::ROOT);
            return false;
        }
        !drawn
    }

    #[cfg(test)]
    pub(super) fn set_age(&mut self, age: Duration) {
        self.saved = Instant::now() - age;
    }
}
