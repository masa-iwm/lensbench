//! 表の見せ方の好み（アプリの設定として覚える。文書には入れない）

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Col;

/// 表の行の見せ方
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Show {
    /// 全部の面を並べる
    #[default]
    Surfaces,
    /// 玉・群を 1 行にたたむ（その場で開ける）
    Blocks,
}

/// 見せ方・隠す列・列の幅
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LensTable {
    pub show: Show,
    /// 隠す列（[`Col::field`] の名前。パラメータはまとめて `par`）
    pub hide: Vec<String>,
    /// 利用者が変えた列の幅（[`Col::key`] の名前）
    pub widths: BTreeMap<String, f32>,
}

impl LensTable {
    pub fn shown(&self, col: Col) -> bool {
        !col.can_hide() || !self.hide.iter().any(|h| h == col.field())
    }

    /// 出す列
    pub fn cols(&self, npar: u8) -> Vec<Col> {
        let mut v = Col::all(npar);
        v.retain(|c| self.shown(*c));
        v
    }

    /// 列の幅（変えていなければ既定の幅）
    pub fn width(&self, key: &str, usual: f32) -> f32 {
        self.widths.get(key).copied().unwrap_or(usual)
    }
}
