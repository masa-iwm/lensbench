//! 動かす量の範囲のうち、ステージの品を引くもの

use lensbench_project::ranges::Range;
use lensbench_project::{Project, Registered};

/// p の範囲の、ステージの品を引く範囲にカタログ cat の品のストロークを入れたもの。品が引けなければ書いた側だけ
/// （ステージの誤りは解析の range-check が出す）
pub fn stage_ranges(p: &Project, cat: Option<&Registered>) -> Vec<Range> {
    if !p.has_stage_ranges() {
        return p.ranges.clone();
    }
    let mut q = p.clone();
    if cat.is_some_and(|c| q.resolve_stage_ranges(c).is_ok()) {
        return q.ranges;
    }
    p.ranges
        .iter()
        .map(|r| Range {
            stage: None,
            center: None,
            ..r.clone()
        })
        .collect()
}
