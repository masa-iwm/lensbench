//! 面の表からの変更で系を組めなくなったら、変更の前へ戻す（戻し先の決まりは [`lensbench_gui_model::doc_core`]）

use super::*;
use lensbench_gui_model::doc_core::TakeBack;

impl Core {
    /// 面の表からの変更 f を当て、組めなかったときに戻す文書を覚える
    pub(in crate::app) fn row_edit<R>(&mut self, f: impl FnOnce(&mut Core) -> R) -> R {
        let was = self.d.row_edit_start();
        let r = f(self);
        self.d.row_edit_done(was);
        r
    }

    /// 文書を組めなかった（理由 why）。面の表からの変更を戻したら true
    pub(in crate::app) fn rows_failed(&mut self, why: &str) -> bool {
        let stale = self.d.load_stale;
        let back = self.d.rows_failed(why, stale);
        back.is_some_and(|b| self.take_back(b))
    }

    /// 今の文書は設定の問題（理由 why）で組みに行けない。面の表からの変更のままなら、変更の前へ戻す
    pub(in crate::app) fn rows_blocked(&mut self, why: &str) {
        // 前の変更をまだ組んでいる間は待つ
        if self.d.load_stale || self.busy_core() {
            return;
        }
        if let Some(b) = self.d.rows_blocked(why) {
            self.take_back(b);
        }
    }

    /// 変更の前へ戻して理由を出す
    fn take_back(&mut self, b: TakeBack) -> bool {
        if let Err(e) = self.back_to_doc(b.before) {
            self.fail(e);
            return false;
        }
        self.fail(b.text.clone());
        self.d.keep_refusal(b.text);
        true
    }
}
