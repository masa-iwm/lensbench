//! 計算の条件（視野・波長）: 文書に 1 つの「条件の帯」と、解析のカードごとに留めた値。画面に依らない。
//!
//! カードは留めていなければ帯に従い（[`effective`]）、留めると自分の値を持つ。番号は 1 始まりで、0 は全視野・多色
//! （serve の `analyze` に `field`・`wave` を渡さない）。状態は文書の見え方（`gui.view` の `state`）が全体で 1 つ持つ

use serde::{Deserialize, Serialize};

/// 視野と波長の選び
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conds {
    /// 視野の番号（1 始まり、0 は全視野）
    pub field: usize,
    /// 波長の番号（1 始まり、0 は多色）
    pub wave: usize,
}

impl Conds {
    /// 系の視野 nf 個・波長 nw 個の外の番号は全部（0）に戻す（視野・波長を消した後も計算できるように）
    pub fn within(self, nf: usize, nw: usize) -> Conds {
        Conds {
            field: if self.field <= nf { self.field } else { 0 },
            wave: if self.wave <= nw { self.wave } else { 0 },
        }
    }
}

/// カードが使う条件: 留めた値があればそれ、無ければ帯の値
pub fn effective(band: Conds, pin: Option<Conds>) -> Conds {
    pin.unwrap_or(band)
}
