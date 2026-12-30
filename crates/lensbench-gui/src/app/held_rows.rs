//! 面の表で打った値を待たせる所の画面の側（覚え方と当てる面の決まりは [`lensbench_gui_model::doc_core`]）

use super::*;
use lens_data::Act;

impl Core {
    /// 面の表・状態の表の値の変更が、組み直しを待っているか
    pub(in crate::app) fn rows_waiting(&self) -> bool {
        !self.d.sys.held_rows.is_empty() || !self.d.p.states.pending.is_empty()
    }

    /// 組み直しを待つ間の値の変更 a を預かる。預かれない操作なら false
    pub(in crate::app) fn hold_rows(&mut self, a: &Act) -> bool {
        self.sync_names();
        self.d.hold_rows(a)
    }

    /// 組み直しが終わっていれば、待たせた変更を同じ面に当てる
    pub(in crate::app) fn held_rows_tick(&mut self) {
        if self.d.sys.held_rows.is_empty() {
            return;
        }
        self.sync_names();
        let waiting = self.busy_core() || self.busy_short() || self.d.load_stale;
        if waiting || self.d.sys.asked_back.is_some() || self.d.sys.paste.is_some() {
            return;
        }
        // 組めない系なら理由を出してやめる。まだ組んでいなければ rows_ready が組みに行く
        if let Err(why) = self.rows_ready() {
            if !self.rebuilding() {
                self.d.sys.held_rows.clear();
                self.drop_waiting();
                self.refuse_rows(why);
            }
            return;
        }
        // 書けなければ、待たせた保存・元に戻すもやめる（保存の知らせで、値が入らなかったことが隠れる）
        match self.d.take_held() {
            None => {}
            Some(Err(why)) => {
                self.drop_waiting();
                self.refuse_rows(why);
            }
            Some(Ok(act)) => {
                let fails = self.fails;
                self.write_rows(act);
                if self.fails != fails {
                    self.drop_waiting();
                }
            }
        }
    }

    /// 組み直しを待つ間の操作を、行が古いので断る（理由 why は、組み直しの知らせで消えないように残す）
    pub(in crate::app) fn refuse_rows(&mut self, why: String) {
        self.fail(why.clone());
        self.d.keep_refusal(why);
    }
}
