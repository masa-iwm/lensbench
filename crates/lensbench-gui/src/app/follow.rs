//! 同じプロセスの serve の外から変わった場の文書を追う（app.rs から分けた）

use super::*;

impl Core {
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
    /// 組み直す（組合せの段にも積む）。GUI が組んでいる途中・組んだ後に変えて組み直す前なら、GUI の方を残す
    pub(super) fn followed(&mut self, v: &Value) {
        self.d.following = false;
        if let Some(r) = v["rev"].as_u64() {
            self.d.follow_rev = r;
        }
        let built = self.d.loc.built_combo.get();
        if self.busy_core() || built != Some(&self.d.doc.combo) {
            return;
        }
        // 組合せに書き戻せない変更（ブロックに当たらない面の値など）は追わない（窓は組合せのまま、図・表は場の系）
        if v["notes"].as_array().is_some_and(|n| !n.is_empty()) {
            self.info(tr(
                "Changed through serve in a way the combination can't hold; the window keeps the combination",
            ));
            return;
        }
        let Some(c) = self.doc_combo(&v["project"], true) else {
            return;
        };
        self.d
            .combo_hist
            .commit(&self.d.doc.combo, self.d.doc.synced_truth());
        self.d.combo_hist.kind = Some(tr("From serve"));
        self.d.doc.combo = c;
        // 場はもうこの組合せ（GUI の段にはこの後「serve から」で積み、serve の段には積まない）
        self.d.combo_hist.serve_step = None;
        self.d.combo_hist.from_serve = true;
        self.info(tr("The combination was changed through serve"));
        if !self.s.auto_build {
            {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
        }
    }

    /// 文書の操作を正に当て、組合せを当てた文書から作り直す（GUI だけの見る状態は今の組合せから引き継ぐ）。
    /// 正は当てた文書のまま（組合せとの差を取り直さない）
    pub(super) fn apply_doc_ops(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
    ) -> Result<(), String> {
        self.apply_doc_ops_to(ops, None)
    }

    /// [`Core::apply_doc_ops`]。next は窓が同じ編集を当てた組合せ（あれば合わせる代わりに使う）
    pub(super) fn apply_doc_ops_to(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
        next: Option<Combo>,
    ) -> Result<(), String> {
        let t = self
            .d
            .doc
            .truth()
            .ok_or_else(|| tr("The combination can't be written as a project").to_string())?;
        let q = lensbench_project::doc_ops::apply(&t, ops)?;
        // 変わった要素と空気だけを当てた文書から作り直す（できなければ組合せを丸ごと作り直す）
        let c = match next {
            Some(c) => c,
            None => {
                let mut c = self.d.doc.combo.clone();
                if !c.follow_doc(&q, ops) {
                    c = self.combo_of_truth(&q)?;
                }
                c
            }
        };
        // 試験だけ: 作り直した組合せと要素が同じ（面の上書きを付けたときの面の並びの印は、作り直すと付けない）
        #[cfg(test)]
        {
            let want = self.combo_of_truth(&q)?;
            let el = |c: &Combo| {
                let mut c = c.clone();
                for l in c.all() {
                    if let Some(p) = c.get_mut(&l) {
                        p.edits_for_mut().clear();
                    }
                }
                format!("{:?}", c.elems())
            };
            assert_eq!(el(&c), el(&want), "the combination doesn't follow {ops:?}");
        }
        self.d.doc.set_truth(c, q);
        Ok(())
    }

    /// 文書 q から作り直した組合せ（GUI だけの見る状態と、文書に出ない「状態だけの値を使う」の印は今の組合せから）
    fn combo_of_truth(&self, q: &lensbench_project::Project) -> Result<Combo, String> {
        let v = serde_json::to_value(q).map_err(|e| e.to_string())?;
        let mut c = Combo::from_project(&v, &self.d.work)?;
        let view = super::doc_file::view_of(&self.d.doc.combo);
        super::doc_file::apply_view(&mut c, Some(&json!({ "view": view })));
        c.set_sys_own(self.d.doc.combo.sys_own().clone());
        Ok(c)
    }

    /// 場の文書 p（プロジェクトの JSON）の組合せ（GUI だけの見る状態（ロック・品名・状態など）は今の組合せから
    /// 引き継ぐ）。文書が無い・組合せで書けない・changed で GUI の最後に組んだ文書と同じなら None
    pub(super) fn doc_combo(&self, p: &Value, changed: bool) -> Option<Combo> {
        if p.is_null() {
            return None;
        }
        let k = norm(p);
        if changed && k == self.d.loc.built.as_ref().and_then(norm) {
            return None;
        }
        // 前に作った文書なら、その組合せ
        if let Some((_, c)) = self.d.loc.made.iter().find(|(x, _)| Some(x) == k.as_ref()) {
            return Some(c.clone());
        }
        let mut c = Combo::from_project(p, &self.d.work).ok()?;
        let view = super::doc_file::project_file(&self.d.doc.combo);
        super::doc_file::apply_view(&mut c, view.get("gui"));
        Some(c)
    }
}

/// 型で読み直した JSON（書き方の違い（既定の値の有無・数の書き方）を比べない）
pub(super) fn norm(v: &Value) -> Option<Value> {
    let p = lensbench_project::Project::from_json(&v.to_string()).ok()?;
    serde_json::to_value(p).ok()
}
