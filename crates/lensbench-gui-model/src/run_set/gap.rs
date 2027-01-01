//! 動く要素の間隔の下限 `min_gap` の欄（ズームカーブ・フォーカスカーブ・状態から作る動き）

use lensbench_gui_base::i18n::{tr, trf};
use std::ops::RangeInclusive;

/// 打てる値 [mm]
pub const RANGE: RangeInclusive<f64> = 0.0..=1000.0;

pub fn label() -> &'static str {
    tr("Smallest gap [mm]")
}

pub fn tip() -> &'static str {
    tr("The elements that the solved values move are kept at least this far apart, out to their edges. 0 only keeps them from overlapping")
}

/// 打った数を下限にする。範囲の外なら理由
pub fn read(x: Option<f64>) -> Result<f64, String> {
    let (lo, hi) = (RANGE.start(), RANGE.end());
    x.filter(|x| RANGE.contains(x))
        .ok_or_else(|| trf("{} must be from {} to {}", &[&label(), lo, hi]))
}
