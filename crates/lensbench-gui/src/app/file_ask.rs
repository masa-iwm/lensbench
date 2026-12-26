//! 参照しているファイルが無くて開けないプロジェクトの、ファイルの場所を聞く窓（[`MissingFiles`]）

use super::*;
use lensbench_gui_model::missing_files::MissingFiles;

/// 場所を選ぶ窓の id
const PICK: &str = "missing-file";

/// 場所を選ばずに「このまま開く」プロジェクトの、`doc_peek` の答えに付ける印
pub(super) const AS_IS: &str = "missing_files_as_is";

/// 場所を選び直したプロジェクトの答えに付ける、選び直す前の中身（保存したものとの違いを見る）
pub(super) const WAS: &str = "missing_files_was";

/// 場所を聞いているプロジェクト
pub(super) struct Asking {
    files: MissingFiles,
    /// 下書きの Worker の `doc_peek` の答え（場所が決まったら、中身を替えて開く）
    answer: Value,
    /// 場所を選ぶ窓を出したファイル
    from: Option<String>,
}

impl Asking {
    pub(super) fn new(files: MissingFiles, answer: Value) -> Asking {
        Asking {
            files,
            answer,
            from: None,
        }
    }
}

impl Core {
    pub(super) fn missing_files_window(&mut self, ctx: &egui::Context) {
        let Some(mut a) = self.d.missing_files.take() else {
            return;
        };
        if a.from.is_some() {
            if let Some(l) = crate::files::picked(PICK) {
                if let (Some(from), Some(to)) = (a.from.take(), l.first()) {
                    a.files.relink(&from, to);
                    if a.files.names().is_empty() {
                        return self.open_relinked(a);
                    }
                }
            }
        }
        let (mut open, mut as_is) = (true, false);
        egui::Window::new(MissingFiles::title())
            .open(&mut open)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(a.files.text());
                ui.label(RichText::new(MissingFiles::hint()).small());
                ui.add_space(6.0);
                for p in a.files.names() {
                    let b = ui.button(MissingFiles::button(&p)).on_hover_text(&p);
                    if b.clicked() {
                        let ext = MissingFiles::ext(&p);
                        let d = crate::files::FileDialog::new().add_filter(ext.as_str(), &[&ext]);
                        a.from = Some(p);
                        self.dialog(PICK, d);
                    }
                }
                ui.add_space(6.0);
                let b = ui.button(tr("Open as is"));
                as_is = b
                    .on_hover_text(tr("Opens the project without these files. It can't be computed until they are replaced or removed."))
                    .clicked();
            });
        if as_is {
            a.answer[AS_IS] = json!(true);
            return self.open_doc_peeked(&a.files.file, Some(&a.answer));
        }
        if open {
            self.d.missing_files = Some(a);
        }
    }

    /// 全部の場所が決まったプロジェクトを開く。場所を替えた分は、まだ保存していない変更になる
    fn open_relinked(&mut self, a: Asking) {
        let Asking {
            files, mut answer, ..
        } = a;
        answer["doc"] = files.content;
        answer[WAS] = files.was;
        self.open_doc_peeked(&files.file, Some(&answer));
    }
}
