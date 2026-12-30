//! 文書の所在: 開いた系のファイル・保存先・最後に組んだ文書と保存した文書

use std::path::{Path, PathBuf};

use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::trail::Trail;
use serde_json::Value;

use super::key::{norm, norm_serialized, DocKey};
use crate::combo_doc::Snap;
use crate::run_set::extras::Extras;

/// 文書の所在
#[derive(Default)]
pub struct DocLoc {
    /// 読み込んだ系のファイル
    pub file: Option<PathBuf>,
    /// 今の系（組合せ）を保存するファイル（開いた・保存したプロジェクトの .json。Ctrl+S の書き先）
    pub doc_path: Option<PathBuf>,
    /// [`Self::doc_path`] を開いた・保存したときの中身の印（[`lensbench_docedit::doc_save::file_mark`]）
    pub doc_mark: Option<String>,
    /// 保存先の無い組合せを作った元のファイル（.zmx から作った組合せ）。題名・保存の既定の名前に使う
    pub doc_from: Option<PathBuf>,
    /// 組合せの系のファイル（開いている系が組合せか）
    pub combo_path: Option<PathBuf>,
    /// 最後に組合せから作ったプロジェクト
    pub built: Option<Value>,
    /// [`Self::built`] の比べの鍵（`doc_mark` が毎回作り直さないため）
    pub built_key: Option<DocKey>,
    /// 組んだプロジェクト（型で読み直した形）と、そのときの見え方・名前の付け替えの跡（新しい順、[`MADE_MAX`] まで）。
    /// serve の段から戻った・追った文書が前に組んだものなら、それに戻す
    made: std::collections::VecDeque<(DocKey, (GuiView, Trail))>,
    /// 最後に系を作った文書（今の文書と違えば作り直す）
    pub built_combo: Snap,
    /// 最後に保存した・開いた文書（今の文書と違えば未保存の変更あり）
    pub saved_combo: Snap,
    /// 最後に保存した・開いたときの、系に入らない設定（今の設定と違えば未保存の変更あり）
    pub saved_sets: Extras,
}

/// [`DocLoc::made`] に残す数（serve の元に戻す段の数と同じ）
const MADE_MAX: usize = 100;

impl DocLoc {
    /// 見え方・跡 seen の文書から組んだプロジェクト project（あるいは既に計算した鍵 key）を覚える
    pub fn remember_or(&mut self, project: &Value, key: Option<DocKey>, seen: (&GuiView, &Trail)) {
        let Some(k) = key.or_else(|| norm(project)) else {
            self.built_key = None;
            return;
        };
        self.built_key = Some(k.clone());
        self.keep_view(k, seen);
    }

    /// 組まずに段として渡した文書 project の見え方・跡 seen を覚える（組んだ文書と同じなら、組んだときの見え方のまま）
    pub fn passed(&mut self, project: &Value, seen: (&GuiView, &Trail)) {
        let k = norm_serialized(project);
        if self.built_key.as_ref() != Some(&k) {
            self.keep_view(k, seen);
        }
    }

    fn keep_view(&mut self, k: DocKey, seen: (&GuiView, &Trail)) {
        self.made.retain(|(x, _)| *x != k);
        self.made.push_front((k, (seen.0.clone(), seen.1.clone())));
        self.made.truncate(MADE_MAX);
    }

    /// 保存の窓を始めるフォルダ: 保存先・元のファイル・読み込んだ系のフォルダ（下書きの置き場 work は除く）
    pub fn dir(&self, work: &Path) -> Option<PathBuf> {
        [&self.doc_path, &self.doc_from, &self.file]
            .into_iter()
            .flatten()
            .filter_map(|p| p.parent())
            .find(|d| !d.starts_with(work) && d.is_dir())
            .map(Path::to_path_buf)
    }

    /// 題名に出すファイル（保存先か、組合せを作った元）
    pub fn shown(&self) -> Option<&PathBuf> {
        self.doc_path.as_ref().or(self.doc_from.as_ref())
    }

    /// 前に組んだ文書 k の、組んだときの見え方と名前の付け替えの跡
    pub(super) fn made(&self, k: Option<&DocKey>) -> Option<&(GuiView, Trail)> {
        self.made.iter().find(|(x, _)| Some(x) == k).map(|x| &x.1)
    }

    /// 文書を替えるときに、今の文書の所在を取り出す。組んだ文書の覚え（`made`）は残す
    pub fn leave(&mut self) -> DocLoc {
        let made = std::mem::take(&mut self.made);
        std::mem::replace(
            self,
            DocLoc {
                made,
                ..Default::default()
            },
        )
    }

    /// 取り出した所在 was（[`DocLoc::leave`]）に戻す。読み込んだ系のファイルは今のままで、was の物を返す
    pub fn rejoin(&mut self, mut was: DocLoc) -> Option<PathBuf> {
        let file = std::mem::replace(&mut was.file, self.file.take());
        was.made = std::mem::take(&mut self.made);
        *self = was;
        file
    }
}
