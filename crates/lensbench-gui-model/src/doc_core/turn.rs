//! 組み直しの順番: 前の読み込みを待つ間に変えた文書をいつ読ませるか、serve の系と写しがいつ今の文書のものになるか、頼んだ
//! 後に文書が変わった返事を使うか。busy はどれも、系の読み込みなど（解析でない要求）の返事待ちか

use std::path::PathBuf;

use lensbench_gui_base::i18n::tr;

use super::DocCore;

impl DocCore {
    /// 書いた文書の読み込みを、前の読み込みの返事が来るまで待たせている
    pub fn load_stale(&self) -> bool {
        self.load_stale
    }

    /// 今の文書をファイルに書いた（[`DocCore::built_to`]）: すぐ読ませるか。前の返事を待っていれば、来てからいちばん新しい
    /// ファイルを 1 回だけ読む（[`DocCore::next_load`]）
    pub fn reads_now(&mut self, busy: bool) -> bool {
        self.load_stale = busy;
        !busy
    }

    /// 読み直すファイル。今の組合せの返事を待っていれば None で、来てから読む（返事を待つ段は 1 組だけ持つ）
    pub fn reload(&mut self, busy: bool) -> Option<PathBuf> {
        if self.serve_doc() && busy {
            self.load_stale = true;
            return None;
        }
        self.loc.file.clone()
    }

    /// 前の返事が来た後に、待たせていた読み込みで読むファイル。組んだ後に前へ戻ったなら、そのファイルは読まずに今の文書を
    /// 組む
    pub fn next_load(&mut self, busy: bool) -> Option<PathBuf> {
        if busy || !std::mem::take(&mut self.load_stale) {
            return None;
        }
        (self.loc.combo_path.clone()).filter(|_| self.combo_hist.can_read_built())
    }

    /// 待たせていた読み込みをやめる（文書を空にした）
    pub fn drop_waiting_load(&mut self) {
        self.load_stale = false;
    }

    /// 変わった文書を組み始めてよいか。drafting は図の下書きの返事待ちか（図は 1 枚ずつ作り、間の変更は次にまとめる）。
    /// 下書きでない文書の読み込みを待たせている間は、変更の途中の文書で上書きしない
    pub fn may_build(&self, drafting: bool) -> bool {
        !(drafting
            || self.doc.view().is_empty()
            || self.load_stale && self.combo_hist.holds_draft(&self.doc))
    }

    /// 系の読み込みを待っている（返事待ちか、待たせている）
    pub fn load_pending(&self, busy: bool) -> bool {
        busy || self.load_stale
    }

    /// serve の系が今の文書のもの
    pub fn caught_up(&self, busy: bool) -> bool {
        !self.load_pending(busy) && self.is_built()
    }

    /// 待てば系が今の文書のものになるか（組み直しの途中か、これから組む）。blocked は、設定の問題で組みに行けないか
    pub fn rebuilding(&self, busy: bool, blocked: bool) -> bool {
        self.load_pending(busy) || !blocked && !self.is_built()
    }

    /// 今の文書の系で答える要求を出してよいか。true なら、出す前に組む。組み直しの途中なら断る
    pub fn before_ask(&self, busy: bool) -> Result<bool, String> {
        let built = self.is_built();
        if self.load_stale || (!built && busy) {
            return Err(tr("The system is being rebuilt. Try again when it is done").into());
        }
        Ok(!built)
    }

    /// 面の操作を serve の write_back に頼んでよいか（前に頼んだ分を当てる前の文書から作った返事は、その分を消す）
    pub fn may_write_back(&self) -> Result<(), String> {
        match self.sys.asked_back {
            Some(_) => Err(tr(
                "The previous edit is still being applied. Try again when it is done",
            )
            .into()),
            None => Ok(()),
        }
    }

    /// 頼んだ後に文書が変わった write_back の返事か（面の上書き・操作の全部なので、当てるとその変更を消す）
    pub fn write_back_late(&self) -> bool {
        self.sys.asked_back.is_some_and(|r| r != self.doc.rev)
    }

    /// write_back の返事を当ててよいか（頼みは終わる）
    pub fn take_asked_back(&mut self) -> Result<(), String> {
        let late = self.write_back_late();
        self.sys.asked_back = None;
        match late {
            true => Err(tr("The system changed before the edit was finished, so the edit was not applied. Try again").into()),
            false => Ok(()),
        }
    }

    /// 文書の版 asked のときに頼んだ、文書から作る物の返事を使ってよいか（待つ間に文書が変わっていれば、前の文書の物）
    pub fn answer_fits(&mut self, asked: Option<u64>) -> Result<(), String> {
        self.doc.sync();
        match asked == Some(self.doc.rev) {
            true => Ok(()),
            false => Err(tr("The document has changed; try again").into()),
        }
    }
}
