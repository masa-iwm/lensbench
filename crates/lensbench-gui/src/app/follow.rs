//! 同じプロセスの serve の外から変わった場の組合せを追う（app.rs から分けた）

use super::*;

impl Core {
    /// serve の場の版が、この GUI の知らない変更で進んだら場の組合せを頼む（同じプロセスの serve の外からの
    /// set・edit・combo_edit。返事は [`Core::followed`]）。組合せを組んでいるときだけ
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
            self.call(Tag::Follow, Call::json("combo_get", json!({})));
        }
    }

    /// 今の場の版を見たことにする（GUI 自身の要求の返事を受けたとき）
    pub(super) fn absorb_rev(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.d.follow_rev = self.d.worker.engine().rev();
        }
    }

    /// 場の組合せ（`combo_get` の返事 v）が、GUI が最後に組んだ組合せと違えば（serve の外で変えた）、それを今の組合せにして
    /// 組み直す（組合せの段にも積む）。GUI が組んでいる途中・組んだ後に変えて組み直す前なら、GUI の方を残す
    pub(super) fn followed(&mut self, v: &Value) {
        self.d.following = false;
        if let Some(r) = v["rev"].as_u64() {
            self.d.follow_rev = r;
        }
        let Ok(Some(c)) = serde_json::from_value::<Option<Combo>>(v["combo"].clone()) else {
            return;
        };
        let built = self.d.loc.built_combo.get();
        if self.busy_core() || built != Some(&self.d.doc.combo) || built == Some(&c) {
            return;
        }
        self.d.combo_hist.commit(&self.d.doc.combo);
        self.d.combo_hist.kind = Some(tr("From serve"));
        self.d.doc.combo = c;
        // 場はもうこの組合せ（GUI の段にはこの後「serve から」で積み、serve の段には積まない）
        self.d.combo_hist.serve_step = None;
        self.d.combo_hist.from_serve = true;
        self.info(tr("The combination was changed through serve"));
        if !self.s.auto_build {
            self.build_combo(self.d.doc.combo.project());
        }
    }
}
