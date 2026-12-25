//! ソルブ・ピックアップつきの貼り付け（[`lens_data::Act::Paste`]）。ソルブ・ピックアップを serve の write_back で替え、
//! 組み直した系の行に面の値を当てる。値を後にするのは、ソルブで決まっていた厚みの行は、外して組み直すまで文書の空気との
//! 差が分からないため。元に戻す段は、値を当てるまで区切らない（像面合わせと同じ、[`Core::paste_tick`]）

use super::*;

/// 途中の貼り付け
pub(in crate::app) struct Rest {
    /// 組み直した後に当てる面の値
    then: Vec<lens_data::Act>,
    /// 貼る前の文書（当てられなければここへ戻す）
    before: lensbench_docedit::doc::Doc,
    /// ソルブ・ピックアップを替えた文書の版（None は write_back の返事待ち）
    rev: Option<u64>,
}

impl Core {
    /// ソルブ・ピックアップの操作 ops を頼み、面の値 then を後に回す
    pub(in crate::app) fn paste_links(
        &mut self,
        spans: &[Option<[usize; 2]>],
        ids: &[String],
        ops: &[Value],
        then: Vec<lens_data::Act>,
    ) {
        if self.d.sys.paste.is_some() {
            return self.fail(tr(
                "The previous edit is still being applied. Try again when it is done",
            ));
        }
        let before = self.d.doc.mark();
        match self.combo_ops(spans, ids, ops) {
            Ok(false) => self.do_ld(lens_data::Act::Batch(then)),
            Ok(true) => {
                self.d.sys.paste = Some(Rest {
                    then,
                    before,
                    rev: None,
                });
            }
            Err(e) => self.fail(e),
        }
    }

    /// write_back の返事を当てる（[`Core::take_write_back`]）。貼り付けなら、当てられない操作が 1 つでもあれば全部やめる
    pub(in crate::app) fn paste_back(&mut self, v: &Value) -> Result<bool, String> {
        let Some(mut rest) = self.d.sys.paste.take() else {
            // 頼んだ操作と一緒に出した理由は、当てた後の文書のものにして残す
            let kept = self.d.sys.paste_refused.take();
            let kept = kept.filter(|(mark, _)| self.d.doc.is_at(mark));
            let done = self.row_edit(|c| c.take_write_back(v));
            if let (Some((_, why)), Ok(_)) = (kept, &done) {
                self.keep_refusal(why);
            }
            return done;
        };
        let failed: Vec<String> = (v["notes"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .filter(|t| t.contains(" is not written back ("))
            .map(lensbench_core::i18n::tr)
            .collect();
        if !failed.is_empty() {
            self.d.sys.asked_back = None;
            return Err(failed.join("\n"));
        }
        // 頼んだ後に文書が変わっていれば何も当たらない
        let moved = self.d.sys.asked_back.is_some_and(|r| r != self.d.doc.rev);
        let changed = match self.take_write_back(v) {
            Ok(x) => x,
            Err(e) => {
                // ロックした要素のほかは当たっていることがある
                if !moved {
                    self.back_to_doc(rest.before)?;
                }
                self.keep_refusal(e.clone());
                return Err(e);
            }
        };
        self.d.doc.sync();
        rest.rev = Some(self.d.doc.rev);
        self.d.sys.paste = Some(rest);
        Ok(changed)
    }

    /// 貼り付けの残りをやめる（元に戻す・やり直すを押した）
    pub(in crate::app) fn drop_paste(&mut self) {
        self.d.sys.paste.take_if(|p| p.rev.is_some());
    }

    /// 組み直しが終わっていれば、貼り付けの面の値を当てる。まだ途中なら true
    pub(in crate::app) fn paste_tick(&mut self) -> bool {
        self.show_refusal();
        let Some(rest) = &self.d.sys.paste else {
            return false;
        };
        let Some(rev) = rest.rev else {
            return true;
        };
        self.d.doc.sync();
        if self.d.doc.rev != rev {
            self.d.sys.paste = None;
            let why = tr("The system changed before the paste was finished, so only the solves and pickups were pasted. Paste again");
            self.fail(why);
            self.keep_refusal(why.into());
            return false;
        }
        let built = self.d.loc.built_combo.same(&self.d.doc);
        if self.busy_core() || self.busy_short() || !built && !self.build_blocked() {
            return true;
        }
        let Some(rest) = self.d.sys.paste.take() else {
            return false;
        };
        let fails = self.fails;
        let ok = built && self.rows_current();
        if ok && !rest.then.is_empty() {
            self.row_edit(|c| c.do_ld(lens_data::Act::Batch(rest.then)));
        }
        // 組めない（理由はもう出ている）・値を当てられない: 貼る前に戻す
        if !ok || self.fails != fails {
            let why = self.d.status.text.clone();
            match self.back_to_doc(rest.before) {
                Ok(()) => self.keep_refusal(why),
                Err(e) => self.fail(e),
            }
        }
        false
    }

    /// 当てられなかった理由を覚えておく（系を組み直すと、状態の行が読み込みの知らせで上書きされるため）
    pub(in crate::app) fn keep_refusal(&mut self, why: String) {
        self.d.doc.sync();
        self.d.sys.paste_refused = Some((self.d.doc.mark(), why));
    }

    /// 系を組み終わっていれば、当てられなかった理由をもう一度出す（その間に文書が変わっていれば出さない）
    fn show_refusal(&mut self) {
        let Some((mark, _)) = &self.d.sys.paste_refused else {
            return;
        };
        let same = self.d.doc.is_at(mark);
        let built = !self.d.load_stale && self.d.loc.built_combo.same(&self.d.doc);
        let asked = self.d.sys.asked_back.is_some();
        if same && (asked || self.busy_core() || !built) {
            return;
        }
        if let Some((_, text)) = self.d.sys.paste_refused.take().filter(|_| same) {
            self.d.status = Status { text, error: true };
        }
    }
}
