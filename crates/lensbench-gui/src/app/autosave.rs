//! 自動保存の時刻に描き直しを予約する。
//!
//! eframe は自動保存の時刻が来たかを、描いたフレームでしか見ない。変えた後に手を止めると次の操作まで描かれないので、
//! 描いたフレームごとに、次の保存の時刻に 1 回だけ描くよう頼む。保存の時刻のフレームでは頼まない（eframe がその
//! フレームの終わりに保存する）ので、止まっている画面を描き続けない。

use std::time::Duration;
use web_time::Instant;

/// 自動保存の間隔。Web 版は、ページを閉じるときに eframe（0.37 でも）が保存しない（"onbeforeunload" で待つので
/// 呼ばれない）ので、こまめに残す
pub(super) const EVERY: Duration =
    Duration::from_secs(if cfg!(target_arch = "wasm32") { 2 } else { 30 });

/// eframe の時計は保存の始め、こちらは保存の頼みを受けた時刻から測る。遅い側に寄せて、描いたときに必ず時刻を過ぎて
/// いるようにする
const LATE: Duration = Duration::from_millis(100);

/// 最後に自動保存した時刻（初めは起動した時刻）
pub(super) struct AutoSave(Instant);

impl Default for AutoSave {
    fn default() -> AutoSave {
        AutoSave(Instant::now())
    }
}

impl AutoSave {
    /// 保存した
    pub(super) fn saved(&mut self) {
        self.0 = Instant::now();
    }

    /// 保存の時刻に描くよう頼む（時刻を過ぎていれば、このフレームの終わりに保存される）
    pub(super) fn plan(&self, ctx: &egui::Context) {
        if let Some(left) = (EVERY + LATE).checked_sub(self.0.elapsed()) {
            ctx.request_repaint_after_for(left, egui::ViewportId::ROOT);
        }
    }

    #[cfg(test)]
    pub(super) fn set_age(&mut self, age: Duration) {
        self.0 = Instant::now() - age;
    }
}
