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
        if self.busy_core() || built != Some(self.d.doc.combo()) {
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
        self.d.combo_hist.commit(&mut self.d.doc);
        self.d.combo_hist.kind = Some(tr("From serve"));
        self.adopt_project(&v["project"], c);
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
        // Web 版の別の窓は文書を自分では変えず、操作を元のタブへ送る（当てた結果が写しで戻る）
        if self.d.popup_doc.copies.follower {
            self.msgs.push(Msg::DocOps(ops.to_vec()));
            return Ok(());
        }
        self.d.doc.apply_ops(ops, next, &self.d.work, |_| {})
    }

    /// serve の場の文書 p（プロジェクトの JSON）を今の文書にする: 正との差を操作にして当てる（組合せは正から
    /// 合わせ、見え方は今のまま）。操作にできなければ、p から作った組合せ c をそのまま置く
    pub(super) fn adopt_project(&mut self, p: &Value, c: Combo) {
        let ops = match (
            self.d.doc.truth(),
            lensbench_project::Project::from_json(&p.to_string()),
        ) {
            (Some(t), Ok(q)) => lensbench_project::doc_ops::diff(&t, &q).ok(),
            _ => None,
        };
        let done = match ops {
            Some(ops) if ops.is_empty() => true,
            Some(ops) => self
                .d
                .doc
                .apply_ops(&ops, None, &self.d.work, |_| {})
                .is_ok(),
            None => false,
        };
        if !done {
            self.d.doc.replace(c);
        }
    }

    /// 組合せの写しに f を当て、正との差の操作で当てる（[`Core::apply_combo`]）。f が断れば何も変えない
    pub(super) fn edit_combo<R>(
        &mut self,
        f: impl FnOnce(&mut Combo) -> Result<R, String>,
    ) -> Result<R, String> {
        let mut c = self.d.doc.combo().clone();
        let r = f(&mut c)?;
        self.apply_combo(c)?;
        Ok(r)
    }

    /// [`crate::combo_doc::ComboDoc::draft`] が返した変更（前, 後）を当てる（後と正の差の操作で）。当てられなければ
    /// 誤りを出す
    pub(super) fn apply_draft(&mut self, ch: Option<(Combo, Combo)>) {
        if let Some((_, after)) = ch {
            if let Err(why) = self.apply_combo(after) {
                self.fail(format!("{}: {why}", tr("The change could not be applied")));
            }
        }
    }

    /// 窓が描いた組合せの写し a を、正との差の操作で当てる（組合せを直接置かない）。文書が同じなら見え方だけを
    /// 替える。組合せが文書に書けない（正が無い）ときだけ組合せをそのまま置く
    pub(super) fn apply_combo(&mut self, mut a: Combo) -> Result<(), String> {
        if a == *self.d.doc.combo() {
            return Ok(());
        }
        // Web 版の別の窓は元のタブへ送る（[`Core::apply_doc_ops_to`] と同じ）
        if self.d.popup_doc.copies.follower {
            let e = super::edit::Edit::between(self.d.doc.combo(), &a);
            self.msgs.extend(e.map(Msg::Edit));
            return Ok(());
        }
        let Some(t) = self.d.doc.truth() else {
            self.d.doc.replace(a);
            return Ok(());
        };
        // 正に合わせるときと同じ整え（[`crate::combo_doc::ComboDoc::sync`]）
        a.freeze_ids();
        a.follow_base_edits(&t);
        let q = match super::doc_file::doc_of(&a) {
            Ok(q) => q,
            Err(_) => {
                self.d.doc.replace(a);
                return Ok(());
            }
        };
        let ops = lensbench_project::doc_ops::diff(&t, &q)?;
        if ops.is_empty() {
            self.d.doc.set_truth(a, t);
            return Ok(());
        }
        // 組合せは正から合わせる（写しの組合せの、文書に出ない値は持ち込まない）。見え方は写しのもの
        let view = super::doc_file::view_of(&a);
        self.d.doc.apply_ops(&ops, None, &self.d.work, |c| {
            super::doc_file::set_view(c, &view)
        })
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
        let view = super::doc_file::project_file(self.d.doc.combo());
        super::doc_file::apply_view(&mut c, view.get("gui"));
        Some(c)
    }
}

/// 型で読み直した JSON（書き方の違い（既定の値の有無・数の書き方）を比べない）
pub(super) fn norm(v: &Value) -> Option<Value> {
    let p = lensbench_project::Project::from_json(&v.to_string()).ok()?;
    serde_json::to_value(p).ok()
}
