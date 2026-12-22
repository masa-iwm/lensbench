//! レンズデータの表の見せ方の好み（アプリの設定として覚える。文書には入れない）

use std::collections::BTreeMap;

use egui::Ui;
use serde::{Deserialize, Serialize};

use super::Col;

/// 表の行の見せ方
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Show {
    /// 全部の面を並べる
    #[default]
    Surfaces,
    /// 玉・群を 1 行にたたむ（その場で開ける）
    Blocks,
}

/// 見せ方・隠す列・列の幅
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct LensTable {
    pub show: Show,
    /// 隠す列（[`Col::field`] の名前。パラメータはまとめて `par`）
    pub hide: Vec<String>,
    /// 利用者が変えた列の幅（[`Col::key`] の名前）
    pub widths: BTreeMap<String, f32>,
}

impl LensTable {
    pub(super) fn shown(&self, col: Col) -> bool {
        !col.can_hide() || !self.hide.iter().any(|h| h == col.field())
    }

    /// 出す列
    pub(super) fn cols(&self, npar: u8) -> Vec<Col> {
        let mut v = Col::all(npar);
        v.retain(|c| self.shown(*c));
        v
    }

    /// 列の幅（変えていなければ既定の幅）
    pub(super) fn width(&self, key: &str, usual: f32) -> f32 {
        self.widths.get(key).copied().unwrap_or(usual)
    }
}

impl Col {
    /// 隠せる列か（曲率半径と厚みはいつも出す）
    fn can_hide(self) -> bool {
        !matches!(self, Col::R | Col::T)
    }

    /// 幅を覚える名前（パラメータは番号ごと）
    pub(super) fn key(self) -> String {
        match self {
            Col::Par(i) => format!("par{i}"),
            c => c.field().into(),
        }
    }
}

/// 出す列を選ぶ欄
pub(super) fn columns_menu(ui: &mut Ui, pf: &mut LensTable) {
    let par = lensbench_gui_base::i18n::tr("Parameters").to_string();
    for c in Col::all(1) {
        let label = match c {
            Col::Par(_) => par.clone(),
            c => c.header(None),
        };
        let mut on = pf.shown(c);
        if ui
            .add_enabled(c.can_hide(), egui::Checkbox::new(&mut on, label))
            .changed()
        {
            pf.hide.retain(|h| h != c.field());
            if !on {
                pf.hide.push(c.field().to_string());
            }
        }
    }
}
