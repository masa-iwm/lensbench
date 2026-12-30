//! 面の表からの変更の取り消し先。表の行は組んだ系のものなので、組めない文書を残すと、行から書く操作（値を直す・面を消す）を
//! [`DocCore::rows_refusal`] が断り続け、表では抜けられなくなる。組めなかったら変更の前へ戻す

use lensbench_docedit::doc::Doc;
use lensbench_gui_base::i18n::trf;

use super::sys::Loading;
use super::DocCore;
use crate::lens_data::Act;

/// 面の表からの、まだ組めていない変更の続き
pub struct RowEdits {
    /// 最後に組めた文書（変更の前）
    before: Doc,
    /// 変更の後の文書の版
    rev: u64,
    /// 組む前に続けて変えたか（戻すとまとめて戻る）
    many: bool,
}

/// 途中の、ソルブ・ピックアップつきの貼り付け
pub struct PasteRest {
    /// 組み直した後に当てる面の値
    pub then: Vec<Act>,
    /// 貼る前の文書（当てられなければここへ戻す）
    pub before: Doc,
    /// ソルブ・ピックアップを替えた文書の版（None は write_back の返事待ち）
    pub rev: Option<u64>,
}

/// 組めなかった変更の戻し先
pub struct TakeBack {
    pub before: Doc,
    /// 下の行に出す文
    pub text: String,
}

/// 面の表からの変更を当てる前の文書（[`DocCore::row_edit_start`]）
pub struct RowEdit {
    was: Doc,
    from: u64,
}

impl DocCore {
    /// 面の表からの変更を当てる前に呼び、当てた後に [`DocCore::row_edit_done`] に渡す
    pub fn row_edit_start(&mut self) -> RowEdit {
        RowEdit {
            was: self.doc.mark(),
            from: self.doc.rev,
        }
    }

    /// 面の表からの変更を当てた: 文書が変わっていれば、組めなかったときに戻す文書を覚える
    pub fn row_edit_done(&mut self, e: RowEdit) {
        self.doc.sync();
        let rev = self.doc.rev;
        if rev == e.from {
            return;
        }
        // 前の変更をまだ組んでいる間に続けて変えたら、戻す先は前のまま
        let (before, many) = match self.sys.row_edits.take().filter(|x| x.rev == e.from) {
            Some(x) => (x.before, true),
            None => (e.was, false),
        };
        self.sys.row_edits = Some(RowEdits { before, rev, many });
    }

    /// 読み込んでいた文書（[`super::SysCopy::loaded`]）を組めた
    pub(super) fn rows_built(&mut self) {
        self.sys.build_failed = None;
        let Loading::Combo(mark, rev) = &self.sys.loaded else {
            self.sys.row_edits = None;
            return;
        };
        match &mut self.sys.row_edits {
            // 続きの変更は、組めた文書へ戻す
            Some(e) if rev.is_some_and(|r| r < e.rev) => e.before = (**mark).clone(),
            e => *e = None,
        }
    }

    /// 文書を組めなかった（理由 why）。今の文書が面の表からの変更のままなら、変更の前の文書を返す。ほかの変更が続いて
    /// いれば（右の設定で直している途中など）None。stale は、続きの変更の読み込みを待たせているか（その返事で決める）
    pub fn rows_failed(&mut self, why: &str, stale: bool) -> Option<TakeBack> {
        self.sys.build_failed = Some(why.into());
        self.doc.sync();
        if stale || !self.is_built() {
            return None;
        }
        self.take_back(why)
    }

    /// 今の文書は設定の問題（絞りが無いなど。理由 why）で組みに行けない。面の表からの変更のままなら、変更の前の文書を返す
    pub fn rows_blocked(&mut self, why: &str) -> Option<TakeBack> {
        if self.sys.build_failed.as_deref() != Some(why) {
            self.sys.build_failed = Some(why.into());
        }
        self.doc.sync();
        self.take_back(why)
    }

    fn take_back(&mut self, why: &str) -> Option<TakeBack> {
        // 貼り付けの途中は、貼り付けが貼る前へ戻す
        if self.sys.paste.is_some() {
            return None;
        }
        let rev = self.doc.rev;
        let e = self.sys.row_edits.take().filter(|e| e.rev == rev)?;
        let text = if e.many {
            trf(
                "The changes in the table since the last update were taken back: {}",
                &[&why],
            )
        } else {
            trf("The change was taken back: {}", &[&why])
        };
        Some(TakeBack {
            before: e.before,
            text,
        })
    }

    /// 当てられなかった理由を覚えておく（系を組み直すと、状態の行が読み込みの知らせで上書きされるため）
    pub fn keep_refusal(&mut self, why: String) {
        self.doc.sync();
        self.sys.paste_refused = Some((self.doc.mark(), why));
    }

    /// 組み終わっていれば、当てられなかった理由を取り出す（その間に文書が変わっていれば捨てる）。building は組み直しの途中か
    pub fn take_refusal(&mut self, building: bool) -> Option<String> {
        let (mark, _) = self.sys.paste_refused.as_ref()?;
        let same = self.doc.is_at(mark);
        let asked = self.sys.asked_back.is_some();
        if same && (asked || building || !self.is_built()) {
            return None;
        }
        let (_, text) = self.sys.paste_refused.take()?;
        same.then_some(text)
    }
}
