//! 面の表からの変更で系を組めなくなったら、変更の前へ戻す。表の行は組んだ系のものなので、組めない文書を残すと、行から
//! 書く操作（値を直す・面を消す）を [`Core::rows_ready`] が断り続け、表では抜けられなくなる

use super::*;

/// 面の表からの、まだ組めていない変更の続き
pub(in crate::app) struct RowEdits {
    /// 最後に組めた文書（変更の前）
    before: lensbench_docedit::doc::Doc,
    /// 変更の後の文書の版
    rev: u64,
    /// 組む前に続けて変えたか（戻すとまとめて戻る）
    many: bool,
}

impl Core {
    /// 面の表からの変更 f を当て、組めなかったときに戻す文書を覚える
    pub(in crate::app) fn row_edit<R>(&mut self, f: impl FnOnce(&mut Core) -> R) -> R {
        let was = self.d.doc.mark();
        let from = self.d.doc.rev;
        let r = f(self);
        self.d.doc.sync();
        let rev = self.d.doc.rev;
        if rev != from {
            // 前の変更をまだ組んでいる間に続けて変えたら、戻す先は前のまま
            let (before, many) = match self.d.sys.row_edits.take().filter(|e| e.rev == from) {
                Some(e) => (e.before, true),
                None => (was, false),
            };
            self.d.sys.row_edits = Some(RowEdits { before, rev, many });
        }
        r
    }

    /// 文書 loaded を組めた
    pub(in crate::app) fn rows_built(&mut self, loaded: &sys_copy::Loading) {
        self.d.sys.build_failed = None;
        let sys_copy::Loading::Combo(mark, rev) = loaded else {
            self.d.sys.row_edits = None;
            return;
        };
        match &mut self.d.sys.row_edits {
            // 続きの変更は、組めた文書へ戻す
            Some(e) if rev.is_some_and(|r| r < e.rev) => e.before = (**mark).clone(),
            e => *e = None,
        }
    }

    /// 文書を組めなかった（理由 why）。今の文書が面の表からの変更のままなら、変更の前へ戻して true。ほかの変更が続いて
    /// いれば（右の設定で直している途中など）残す
    pub(in crate::app) fn rows_failed(&mut self, why: &str) -> bool {
        self.d.sys.build_failed = Some(why.into());
        self.d.doc.sync();
        // 続きの変更をこれから組む: その返事で決める
        if self.d.load_stale || !self.d.loc.built_combo.same(&self.d.doc) {
            return false;
        }
        self.take_back(why)
    }

    /// 今の文書は設定の問題（絞りが無いなど。理由 why）で組みに行けない。面の表からの変更のままなら、変更の前へ戻す
    pub(in crate::app) fn rows_blocked(&mut self, why: &str) {
        // 前の変更をまだ組んでいる間は待つ
        if self.d.load_stale || self.busy_core() {
            return;
        }
        if self.d.sys.build_failed.as_deref() != Some(why) {
            self.d.sys.build_failed = Some(why.into());
        }
        self.d.doc.sync();
        self.take_back(why);
    }

    /// 今の文書が面の表からの変更のままなら、変更の前へ戻して理由 why を出す
    fn take_back(&mut self, why: &str) -> bool {
        let rev = self.d.doc.rev;
        // 貼り付けの途中は、貼り付けが貼る前へ戻す
        if self.d.sys.paste.is_some() {
            return false;
        }
        let Some(e) = self.d.sys.row_edits.take().filter(|e| e.rev == rev) else {
            return false;
        };
        if let Err(e) = self.back_to_doc(e.before) {
            self.fail(e);
            return false;
        }
        if !self.s.auto_build {
            self.build_doc();
        }
        let text = if e.many {
            trf(
                "The changes in the table since the last update were taken back: {}",
                &[&why],
            )
        } else {
            trf("The change was taken back: {}", &[&why])
        };
        self.fail(text.clone());
        self.keep_refusal(text);
        true
    }
}
