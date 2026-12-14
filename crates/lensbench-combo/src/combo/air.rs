//! 要素の後の空気を組合せから読み書きする口。
//!
//! 空気は要素の後ろ（と BS の口の先）の空気のブロックの並び（[`Air`]、0 個以上。プロジェクトの `blocks` と同じく、
//! 空気が続く・空気が無い形もそのまま持つ）で、要素の場所（[`Loc`]）で指す。口が読み書きするのは最初の空気で、
//! 無ければ 0（書くときに作る）。要素そのもの（Pick）には読み書きの口を出さない

use lensbench_project::MediumSpec;
use serde::{Deserialize, Serialize};

use super::Pick;

/// 新しい要素の後の空気の初めの値 [mm]
pub const NEW_AIR: f64 = 5.0;

/// 空気のブロック 1 つ
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Air {
    /// 厚さ [mm]
    pub(crate) t: f64,
    /// id（パラメータ `id.t`・状態の値で指す。空なら名前なし）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) id: String,
    /// 満たす媒質（無ければ空気）。プロジェクトの空気のブロックと同じ型で持つ（屈折率分布も落とさない）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) medium: Option<MediumSpec>,
}

impl Air {
    pub(crate) fn new(t: f64) -> Air {
        Air {
            t,
            ..Default::default()
        }
    }

    /// プロジェクトの空気のブロックから（空気でなければ None）
    pub fn of_block(b: &lensbench_project::Block) -> Option<Air> {
        match b {
            lensbench_project::Block::Air { id, t, medium } => Some(Air {
                t: *t,
                id: id.clone(),
                medium: medium.clone(),
            }),
            _ => None,
        }
    }

    /// プロジェクトの空気のブロック
    pub fn block(&self) -> lensbench_project::Block {
        lensbench_project::Block::Air {
            id: self.id.clone(),
            t: self.t,
            medium: self.medium.clone(),
        }
    }

    /// 媒質の欄の文字（空気なら空）
    pub(crate) fn medium_text(&self) -> String {
        self.medium
            .as_ref()
            .map_or_else(String::new, MediumSpec::text)
    }
}

/// 媒質の欄の文字を型に（空は空気）
pub(crate) fn medium_of_text(t: &str) -> Option<MediumSpec> {
    let t = t.trim();
    (!t.is_empty()).then(|| MediumSpec::from_text(t))
}

/// 空気の並びの最初の空気を変える口（無ければ厚さ 0 で作る）
pub(crate) fn first_mut(v: &mut Vec<Air>) -> &mut Air {
    if v.is_empty() {
        v.push(Air::default());
    }
    &mut v[0]
}

impl Pick {
    /// 後の最初の空気の基本の値を t に（空気が 1 つも無く t が 0 なら作らない）
    pub(crate) fn set_air(&mut self, t: f64) {
        if t != 0.0 || !self.after.is_empty() {
            first_mut(&mut self.after).t = t;
        }
    }
}
