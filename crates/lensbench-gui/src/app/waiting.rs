//! 文書を開いてから系が組めるまでの「読み込み中」の表示（開く前の案内や、前の文書の図を出したままにしない）

use super::*;

/// 中身がまだ無い間、その代わりに出す: 真ん中に回る輪と、何を待っているか
pub(crate) fn show(ui: &mut Ui, text: &str) {
    let weak = theme::weak_text(ui.visuals());
    let h = ui.available_height().min(ui.clip_rect().height());
    ui.vertical_centered(|ui| {
        ui.add_space((h * 0.5 - 28.0).max(8.0));
        ui.add(egui::Spinner::new().size(24.0));
        ui.label(RichText::new(text).color(weak));
    });
}

impl Core {
    /// 開いた文書の系がまだ無く、ファイルを読んでいるか系を組んでいるなら、その文。前の文書を見せたまま次のファイルを
    /// 読み始めた間（読めなければ前の文書のまま）は None
    pub(super) fn opening(&self) -> Option<String> {
        if self.d.sys.summary.is_some() {
            return None;
        }
        if let Some(p) = &self.d.reading {
            return Some(trf("Reading {}…", &[&file_name(p)]));
        }
        let building = self.busy_core() || self.d.load_stale;
        (building && !self.d.doc.view().is_empty()).then(|| tr("Building the system…").into())
    }

    /// [`Self::opening`] なら待ちの表示を出して true（中身は描かない）
    pub(super) fn opening_ui(&self, ui: &mut Ui) -> bool {
        let t = self.opening();
        if let Some(t) = &t {
            show(ui, t);
        }
        t.is_some()
    }
}

/// パスの終わりの名前（無ければパスのまま）
pub(super) fn file_name(p: &Path) -> String {
    p.file_name()
        .map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into())
}
