//! 軸の目盛りの置き方と、目盛りの字

use crate::scale::nice_up;
use lensbench_core::text::fmt_sig;

/// 目盛りの間隔（およそ n 個）
pub(crate) fn step([lo, hi]: [f64; 2], n: f32) -> f64 {
    nice_up((hi - lo) / n.max(2.0) as f64).unwrap_or(1.0)
}

pub(crate) fn ticks(r: [f64; 2], st: f64) -> Vec<f64> {
    let first = (r[0] / st - 1e-9).ceil();
    let n = ((r[1] - r[0]) / st).floor() as i64 + 2;
    (0..n.clamp(0, 100))
        .map(|i| (first + i as f64) * st)
        .filter(|v| *v <= r[1] + st * 1e-9)
        .collect()
}

/// 対数の軸（値は log10）の範囲 r の目盛りと、元の値の字（およそ n 個）。広ければ 10 のべき・1 2 5 の並び、1 2 5 が 2 つも
/// 入らないほど狭ければ等間隔の値
pub(crate) fn log_ticks(r: [f64; 2], n: f32) -> Vec<(f64, String)> {
    let inside = |v: &f64| r[0] - 1e-9 <= *v && *v <= r[1] + 1e-9;
    let decades = r[0].floor() as i64..=r[1].ceil() as i64;
    let at = |m: &'static [f64]| {
        let of = decades
            .clone()
            .flat_map(|e| m.iter().map(move |x| e as f64 + x.log10()));
        of.filter(inside).collect::<Vec<f64>>()
    };
    let sets: [&'static [f64]; 2] = [&[1.0, 2.0, 5.0], &[1.0]];
    let fit = sets
        .iter()
        .map(|m| at(m))
        .find(|v| v.len() as f32 <= n.max(2.0) + 1.0);
    let v = match fit {
        Some(v) if v.len() >= 2 => v,
        _ if r[1] - r[0] > 2.0 => {
            let st = step(r, n).ceil();
            ticks(r, st)
        }
        _ => {
            let r = r.map(|v| 10f64.powf(v));
            let v = ticks(r, step(r, n)).into_iter().filter(|v| *v > 0.0);
            v.map(f64::log10).collect()
        }
    };
    let text = |v: f64| {
        let t = fmt_sig(10f64.powf(v), 4);
        match t.split_once('e') {
            Some((m, e)) if m.contains('.') => {
                format!("{}e{e}", m.trim_end_matches('0').trim_end_matches('.'))
            }
            _ => t,
        }
    };
    v.into_iter().map(|v| (v, text(v))).collect()
}

/// 目盛りの数の字（間隔の桁まで。大きすぎる・小さすぎる値は指数で）
pub(crate) fn tick_text(v: f64, st: f64, big: f64) -> String {
    if v.abs() < st * 1e-6 {
        return "0".into();
    }
    if !(1e-3..1e5).contains(&big) {
        let d = (v.abs().log10().floor() - st.log10().floor()).clamp(0.0, 6.0) as usize;
        return format!("{v:.d$e}");
    }
    let d = (-(st.log10() + 1e-9).floor()).max(0.0) as usize;
    format!("{v:.d$}")
}
