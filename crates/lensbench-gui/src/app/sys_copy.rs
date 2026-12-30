//! 組んだ系の写し（[`lensbench_gui_model::doc_core::SysCopy`]）を読む前に、組み直しを頼む・待つ所

#[path = "paste_links.rs"]
pub(super) mod paste_links;
#[path = "row_edits.rs"]
mod row_edits;

use super::*;

impl Core {
    /// 今の文書で名前が付け替わっていれば、面の表・面の範囲・待たせた値（状態の表のも）の名前も付け替える
    pub(super) fn sync_names(&mut self) {
        let steps = self.d.sync_names();
        if !steps.is_empty() {
            let pending = &mut self.d.p.states.pending;
            pending.iter_mut().for_each(|e| e.rename(&steps));
        }
    }

    /// 行の番号・値をもとに文書を書く前に呼ぶ: 行が今の文書のものでなければ断る
    pub(super) fn rows_ready(&mut self) -> Result<(), String> {
        self.d.doc.sync();
        if self.d.rows_current() {
            return Ok(());
        }
        let waiting = self.rebuilding();
        Err(self.d.rows_refusal(waiting))
    }

    /// 待てば行が今の文書のものになるか（組み直しの途中か、これから組む）
    pub(super) fn rebuilding(&mut self) -> bool {
        let blocked = self.settings_problem().is_some();
        self.busy_core() || self.d.load_stale || !blocked && !self.d.is_built()
    }

    /// 面の操作 ops を serve の write_back に頼む（返事は [`Core::take_write_back`]）。serve の系が今の文書になってから
    /// 読むように、組んでいない変更があれば先に組む
    pub(super) fn ask_write_back(
        &mut self,
        ops: Vec<lensbench_project::edit_spec::EditOp>,
    ) -> Result<(), String> {
        self.d.doc.sync();
        // 前に頼んだ分を当てる前の文書から作った返事は、その分を消す
        if self.d.sys.asked_back.is_some() {
            return Err(
                tr("The previous edit is still being applied. Try again when it is done").into(),
            );
        }
        self.build_waiting()?;
        self.d.sys.asked_back = Some(self.d.doc.rev);
        self.call(Tag::WriteBack, Call::WriteBack { ops });
        Ok(())
    }

    /// 組んでいない変更があれば先に組む（この後に出す要求は今の文書の系で答える）。組み直しの途中なら断る
    fn build_waiting(&mut self) -> Result<(), String> {
        let built = self.d.is_built();
        if self.d.load_stale || (!built && self.busy_core()) {
            return Err(tr("The system is being rebuilt. Try again when it is done").into());
        }
        if !built {
            self.build_doc();
        }
        Ok(())
    }

    /// 今の文書の状態から動きを作るよう頼む（ask は [`lensbench_gui_model::run_apply::motion`] の頼み。返事は
    /// [`Core::take_motion`]）
    pub(super) fn ask_motion(&mut self, ask: serde_json::Value) {
        self.d.doc.sync();
        if let Err(e) = self.build_waiting() {
            return self.fail(e);
        }
        self.d.sys.asked_motion = Some(self.d.doc.rev);
        self.calc(Tag::MotionFromStates, ask);
    }

    /// できた動きを文書に入れる。待つ間に文書が変わっていれば、前の文書の状態から作った物なので入れない
    pub(super) fn take_motion(&mut self, v: &serde_json::Value) {
        self.d.doc.sync();
        if self.d.sys.asked_motion != Some(self.d.doc.rev) {
            return self.fail(tr("The document has changed; try again"));
        }
        let put = lensbench_gui_model::run_apply::motion::take(self.d.doc.truth_ref(), v)
            .and_then(|(ops, said)| self.apply_doc_ops(&ops).map(|()| said));
        match put {
            Ok(said) => self.info_built(said),
            Err(e) => self.fail(e),
        }
    }

    /// ズームカーブの設定の初めの値を、今の文書の状態から頼む（返事は [`Core::take_zoom_fill`]）
    pub(super) fn ask_zoom_fill(&mut self) {
        self.d.doc.sync();
        if let Err(e) = self.build_waiting() {
            return self.fail(e);
        }
        self.d.sys.asked_zoom = Some(self.d.doc.rev);
        self.calc(Tag::ZoomFromStates, serde_json::json!({}));
    }

    /// 頼んだ値を設定に入れる。待つ間に文書が変わっていれば、前の文書の値なので入れない
    pub(super) fn take_zoom_fill(&mut self, v: &serde_json::Value) {
        self.d.doc.sync();
        if self.d.sys.asked_zoom != Some(self.d.doc.rev) {
            return self.fail(tr("The document has changed; try again"));
        }
        let said = lensbench_gui_model::run_set::zoom::fill(&mut self.d.p.zoom, v);
        self.info(said);
    }

    /// 機構部品を選んでいる間、今の系の mech-check を（無ければ）頼み、結果を図の札へ渡す（[`crate::combo::mech::check`]）
    pub(super) fn mech_check_tick(&mut self, ctx: &egui::Context) {
        let want = crate::combo::mech::selected(ctx).is_some()
            && !self.d.doc.truth_ref().mechanics.is_empty()
            && self.d.sys.summary.is_some();
        if !want {
            return;
        }
        if self
            .d
            .sys
            .mech_check
            .as_ref()
            .is_none_or(|(g, _)| *g != self.d.sys_gen)
        {
            self.d.sys.mech_check = Some((self.d.sys_gen, None));
            self.calc(Tag::MechCheck, serde_json::json!({ "cmd": "mech-check" }));
        }
        let r = self.d.sys.mech_check.as_ref().and_then(|(_, r)| r.clone());
        crate::combo::mech::put_check(ctx, r);
    }
}
