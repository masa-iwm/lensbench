//! 並びに足す: 構造の木の「＋」の一覧（[`crate::combo::add`]）で選んだ物を、木で選んでいる物の後ろに足す

use super::*;
use crate::combo::add::{self, Add};
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::{Block, ElemKind};

/// 取り込むファイルを選ぶ窓の id
fn file_key(k: ElemKind) -> String {
    format!("combo-zmx-{k:?}")
}

fn file_dialog() -> crate::files::FileDialog {
    // lensbench の系（系ファイル・プロジェクトの .json）も取り込める
    crate::files::FileDialog::new().add_filter(tr("System (.zmx / .json)"), &["zmx", "json"])
}

impl Core {
    /// 「＋」のボタンと一覧（text はボタンの字）
    pub(super) fn add_button(&mut self, ui: &mut Ui, text: &str) {
        let r = lensbench_gui_kit::widgets::menu::menu_button(ui, text, add::menu);
        r.response
            .accessible_name(tr("Add to the system"))
            .on_hover_text(tr(
                "Add an element after the selected one (at the end if nothing is selected), a beam, a light source or a surface finish",
            ));
        if let Some(a) = r.inner.flatten() {
            self.add_thing(a);
        }
    }

    pub(super) fn add_thing(&mut self, a: Add) {
        match a {
            Add::Element(k) => self.add_element(Block::new(k)),
            Add::File(k) => self.add_file(k, true),
            Add::Beam => self.add_beam(),
            Add::Source => self.add_source(),
            Add::Finish => self.add_finish(),
        }
    }

    /// 要素を、選んでいる物の後ろ（無ければ最後）に足して選ぶ。間隔の決め方はカタログの部品と同じ
    fn add_element(&mut self, pick: Block) {
        self.place_from_selection();
        let air = pick.kind().new_air();
        let v = self.d.doc.view();
        let place = self.d.doc.place;
        // 空の並びの最初の鏡・絞りなどは像を結ばないので、像面を焦点へ動かさない
        let focuses = !v.is_empty() || pick.is_lens_like();
        let (edits, refocus) = lensbench_docedit::fig_edit::add_edits(&v, place, pick, air, false);
        self.apply_cat(lensbench_gui_model::catalog::CatEdit::Fig {
            edits,
            refocus: refocus && focuses,
        });
    }

    /// ファイルを選び（start なら窓を出す）、選び終わっていれば取り込みを足す
    fn add_file(&mut self, k: ElemKind, start: bool) {
        if let Some(p) = crate::files::open(&file_key(k), start, file_dialog) {
            let file = p.display().to_string();
            self.add_element(if k == ElemKind::Zmx {
                Block::new_zmx_lens(&file, 1)
            } else {
                Block::new_zmx_range(&file)
            });
        }
    }

    /// 選び終わったファイルの取り込みを足す（毎フレーム）
    pub(super) fn poll_adds(&mut self) {
        for k in [ElemKind::Zmx, ElemKind::ZmxRange] {
            self.add_file(k, false);
        }
    }
}
