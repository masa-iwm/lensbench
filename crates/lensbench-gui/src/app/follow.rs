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
        if self.busy_core() || !self.d.loc.built_combo.same(&self.d.doc) {
            return;
        }
        // 組合せに書き戻せない変更（ブロックに当たらない面の値など）は追わない（窓は組合せのまま、図・表は場の系）
        if v["notes"].as_array().is_some_and(|n| !n.is_empty()) {
            self.info(tr(
                "Changed through serve in a way the combination can't hold; the window keeps the combination",
            ));
            return;
        }
        let Some(m) = self.doc_mark(&v["project"], true) else {
            return;
        };
        self.d.combo_hist.commit(&mut self.d.doc);
        self.d.combo_hist.kind = Some(tr("From serve"));
        self.adopt_mark(m);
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
        self.d.doc.apply_ops(ops, None, &self.d.work)
    }

    /// serve の場の文書 m を今の文書にする: 正との差を操作にして当てる（見え方は今のまま）。操作にできなければ、
    /// m をそのまま置く
    pub(super) fn adopt_mark(&mut self, m: crate::combo_doc::DocMark) {
        let ops = match (self.d.doc.truth(), &m.truth) {
            (Some(t), Some(q)) => lensbench_project::doc_ops::diff(&t, q).ok(),
            _ => None,
        };
        let done = match ops {
            Some(ops) if ops.is_empty() => true,
            Some(ops) => self.d.doc.apply_ops(&ops, None, &self.d.work).is_ok(),
            None => false,
        };
        if !done {
            if let Err(e) = self.d.doc.put_mark(m, &self.d.work) {
                self.fail(e);
            }
        }
    }

    /// 場の文書 p（プロジェクトの JSON）の写し（見え方は前にその文書を組んだときのもの、無ければ今のもの）。
    /// 文書が無い・組合せで書けない・changed で GUI の最後に組んだ文書と同じなら None
    pub(super) fn doc_mark(&self, p: &Value, changed: bool) -> Option<crate::combo_doc::DocMark> {
        if p.is_null() {
            return None;
        }
        let k = norm(p);
        if changed && k == self.d.loc.built.as_ref().and_then(norm) {
            return None;
        }
        // 前に組んだ文書なら、そのときの見え方
        let made = self.d.loc.made.iter().find(|(x, _)| Some(x) == k.as_ref());
        let view = made.map_or_else(|| self.d.doc.gui_view().clone(), |(_, v)| v.clone());
        // 開くのと同じく、id を付けた文書にする
        let truth = lensbench_combo::doc_open::open(p, &self.d.work).ok()?;
        Some(crate::combo_doc::DocMark {
            truth: Some(truth),
            view,
            raw: None,
        })
    }
}

/// 型で読み直した JSON（書き方の違い（既定の値の有無・数の書き方）を比べない）
pub(super) fn norm(v: &Value) -> Option<Value> {
    let p = lensbench_project::Project::from_json(&v.to_string()).ok()?;
    serde_json::to_value(p).ok()
}
