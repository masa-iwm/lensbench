//! 評価関数の行が指す波長
use lensbench_core::configs::Configs;
use lensbench_core::param::Kind;
use lensbench_core::System;

/// 最短と最長の波長の番号（1 始まり）。マルチコンフィグの行が波長を変え、構成によって番号が違えば None
pub(super) fn ends(s: &System) -> Option<(usize, usize)> {
    let of = |s: &System| {
        let by = |a: &usize, b: &usize| s.wavelengths[*a].total_cmp(&s.wavelengths[*b]);
        let all = || 0..s.wavelengths.len();
        Some((all().min_by(by)? + 1, all().max_by(by)? + 1))
    };
    let ends = of(s)?;
    let varies = |c: &&Configs| {
        let wave = |k| matches!(k, Kind::Wave(_));
        c.rows.iter().any(|r| wave(r.param.kind))
    };
    let n = s.configs().filter(varies).map_or(0, |c| c.n);
    (1..=n)
        .all(|k| s.config(k).is_ok_and(|c| of(&c) == Some(ends)))
        .then_some(ends)
}
