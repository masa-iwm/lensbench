//! 同じプロセスの serve の外から変わった場の文書を追う（app.rs から分けた）

use super::*;

impl Core {
    /// 文書が変わったら（id の変更・面の足し引き・要素を消した・元に戻した）、実行の設定の名前を同じ物に付いて行かせる
    /// （[`lensbench_gui_model::run_set::follow`]）。指していた物が無くなった名前は、残したまま知らせる
    pub(super) fn follow_names(&mut self) {
        self.sync_names();
        let ops = std::mem::take(&mut self.d.doc.renames);
        let dropped = std::mem::take(&mut self.d.doc.dropped);
        let motions = std::mem::take(&mut self.d.doc.dropped_motions);
        let gone = std::mem::take(&mut self.d.doc.lost);
        let groups = std::mem::take(&mut self.d.doc.lost_groups);
        // Web 版の別の窓のパネルは元のタブの写し（元のタブが付け替えて送る）
        if self.d.popup_doc.copies.follower {
            return;
        }
        let rev = self.d.doc.rev;
        if self.d.name_rev.replace(rev) == Some(rev) {
            return;
        }
        let truth = self.d.doc.mark_ref().project;
        let undone = std::mem::take(&mut self.d.name_undone);
        // 書き換えは利用者の変更でないので、その前までの変更を先に積む
        self.commit_sets();
        let got = (self.d.set_hist).follow(&ops, undone, &truth, self.d.p.sets_mut());
        let mut lost = self.follow_card_names(&ops, undone, &truth).lost;
        lost.extend(got.lost);
        lost.sort();
        lost.dedup();
        let mut notes: Vec<String> = Vec::new();
        if !gone.is_empty() {
            notes.push(lensbench_gui_model::run_set::sets::lost_elems(&gone));
        }
        if !dropped.is_empty() {
            notes.push(lensbench_gui_model::run_set::sets::dropped_mechs(&dropped));
        }
        notes.extend(lensbench_gui_model::run_set::sets::dropped_motions(
            &motions,
        ));
        if !groups.is_empty() {
            notes.push(lensbench_gui_model::run_set::sets::lost_groups(&groups));
        }
        if !lost.is_empty() {
            notes.push(self.lost_note(&lost));
        }
        if !notes.is_empty() {
            let note = notes.join(" · ");
            self.d.load_note = Some(note.clone());
            self.info(note);
        }
    }

    /// 名前 lost を持つ種類・カードの知らせ
    fn lost_note(&mut self, lost: &[String]) -> String {
        use lensbench_gui_model::run_set::sets::{gone_in, KINDS};
        let sys = self.param_sys();
        let mut sets = self.d.p.sets().to_sets();
        let hit = |k: &RunKind| {
            (sets.muts().lost(*k, &sys))
                .iter()
                .any(|x| lost.contains(x))
        };
        let kinds = KINDS.into_iter().filter(hit);
        let mut of: Vec<String> = kinds.map(|k| tr(k.label()).to_string()).collect();
        of.extend(self.cards_with(lost));
        gone_in(&of.iter().map(String::as_str).collect::<Vec<_>>(), lost)
    }

    /// serve の場の版が、この GUI の知らない変更で進んだら場の文書を頼む（同じプロセスの serve の外からの
    /// set・edit・doc_edit。返事は [`Core::followed`]）。組合せを組んでいるときだけ
    pub(super) fn follow_serve(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let r = self.d.worker.engine().rev();
            if r == self.d.follow_rev
                || self.d.following
                || self.busy_core()
                || self.d.loc.combo_path.is_none()
            {
                return;
            }
            self.d.follow_rev = r;
            self.d.following = true;
            self.d.follow_from = self.d.loc.built_key.clone();
            self.call(Tag::Follow, Call::json("doc_get", json!({})));
        }
    }

    /// 今の場の版を見たことにする（GUI 自身の要求の返事を受けたとき）
    pub(super) fn absorb_rev(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.d.follow_rev = self.d.worker.engine().rev();
        }
    }

    /// 場の文書（`doc_get` の返事 v）が、GUI が最後に組んだ文書と違えば（serve の外で変えた）、それを今の組合せにして
    /// 組み直す（組合せの段にも積む）。GUI が組んでいる途中・組んだ後に変えて組み直す前・頼んだ後に別の文書を組んだ
    /// （読み込みはこの返事を待っている）なら、GUI の方を残す
    pub(super) fn followed(&mut self, v: &Value) {
        self.d.following = false;
        let from = self.d.follow_from.take();
        if let Some(r) = v["rev"].as_u64() {
            self.d.follow_rev = r;
        }
        if self.busy_core() || !self.d.is_built() || from != self.d.loc.built_key {
            return;
        }
        // 組合せに書き戻せない変更（ブロックに当たらない面の値など）は追わない（窓は組合せのまま、図・表は場の系）
        if v["notes"].as_array().is_some_and(|n| !n.is_empty()) {
            self.info(tr(
                "Changed through serve in a way the elements can't hold; the window keeps the system built from elements",
            ));
            return;
        }
        let Some(m) = self.doc_mark(&v["project"], true) else {
            return;
        };
        self.d.combo_hist.commit(&mut self.d.core.doc);
        self.d.combo_hist.kind = Some(tr("From serve"));
        self.adopt_mark(m);
        // 場はもうこの組合せ（GUI の段には「serve から」で積み、serve の段には積まない）
        self.d.combo_hist.from_serve = true;
        self.d.combo_hist.commit(&mut self.d.core.doc);
        self.d.combo_hist.from_serve = false;
        self.d.combo_hist.serve_step = None;
        self.info(tr("The system was changed through serve"));
    }

    /// 文書の操作を正に当てる（見え方は今の見え方を操作に合わせる）
    pub(super) fn apply_doc_ops(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
    ) -> Result<(), String> {
        // Web 版の別の窓は文書を自分では変えず、操作を元のタブへ送る（当てた結果が写しで戻る）
        if self.d.popup_doc.copies.follower {
            self.msgs.push(Msg::DocOps(ops.to_vec()));
            return Ok(());
        }
        self.d.doc.apply_ops(ops, None)
    }

    /// serve の場の文書 m を今の文書にする（見え方は今のまま）
    pub(super) fn adopt_mark(&mut self, m: lensbench_docedit::doc::Doc) {
        if let Err(e) = self.d.adopt(m) {
            self.fail(e);
        }
    }

    /// 場の文書 p（プロジェクトの JSON）の写し（[`lensbench_gui_model::doc_core::DocCore::mark_of`]）
    pub(super) fn doc_mark(&self, p: &Value, changed: bool) -> Option<lensbench_docedit::doc::Doc> {
        self.d.mark_of(p, &self.d.work, changed)
    }

    /// 組合せの文書からプロジェクトを組む（正規化済みの鍵を `Project::from_json` なしで作り直す）
    pub(super) fn build_doc(&mut self) {
        let p = self.d.doc.project();
        let k = lensbench_gui_model::doc_core::norm_serialized(&p);
        self.build_combo_with(p, Some(k));
    }
}
