//! Hammer に当たる大域の探索: 今の解の変数を大きく振っては減衰最小二乗（[`dls`](crate::dls)）で詰めることを、
//! 回りの上限・時間の上限か中断まで繰り返し、評価関数の良い解を残す（OpticStudio の Hammer Optimization に当たる。
//! 始点を独立に振る [`global`](crate::global) の先で、良い解の近くを繰り返し探す）。
//!
//! 1. 試し 0: 今の値から局所の最適化（[`HammerOpts::local`]）。これが「今の解」と「最良の解」の始まり
//! 2. 回り g = 1, 2, …: 今の解から [`HammerOpts::batch`] 個の試しを作る。試しごとに変数を 1 つは必ず、残りはそれぞれ
//!    半分の確率で振り、局所の最適化で詰める（並列）。振る幅は、両側に範囲のある変数は 範囲 × 幅、それ以外は
//!    max(|値|, 種類ごとの目安) × 幅。範囲を出たら境界で折り返す（それでも出れば切り詰める）
//! 3. 回りの最良の試しが今の解より良ければ今の解にする。悪くても、確率 exp(−(悪くなった比) / 温度) で今の解にする
//!    （焼きなまし。温度は [`HammerOpts::temperature`] から回りごとに 0.8 倍）
//! 4. 最良の解が良くならない回りでは幅を 0.7 倍にする（下限は [`HammerOpts::spread`] / 32）。[`HammerOpts::patience`]
//!    回り続けて良くならなければ、最良の解へ戻り、幅と温度を初めに戻す
//!
//! 乱数は (種, 回りの番号, 試しの番号) で決まり、回りの終わりで試しを番号の順にまとめるので、並列の数・終わる順に
//! よらず同じ回りの数なら同じ結果になる。時間の上限（[`HammerOpts::seconds`]）は回りの終わりで見る（回した回りの数
//! [`HammerResult::rounds`] を回りの上限にすれば同じ結果を再現できる）。
//!
//! 試しが終わるたびに、それまでの最良の評価関数の値を [`lensbench_core::par::Event::Iter`] で知らせる（`iter` は終えた
//! 試しの数）。中断の印が倒れたら新しい試しを始めず、走っている試しはその反復の終わりで止め、そこまでの最良の解を
//! 返す（[`HammerResult::end`] が [`HammerEnd::Cancelled`]。止めた回りの終えた試しも含む）。追跡できない試しは
//! 数えて捨てる（[`HammerResult::failed`]）。

use crate::global::{same, start_problem, Rng};
use crate::{dls_inner, DlsOpts, DlsResult, Problem, Solution, Stop};
use lensbench_core::error::Result;
use lensbench_core::invalid;
use lensbench_core::par;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Hammer の設定
#[derive(Debug, Clone, Copy)]
pub struct HammerOpts {
    /// 回りの上限（0 は上限なし。時間の上限か中断で止める）
    pub rounds: usize,
    /// 時間の上限 [s]（0 は上限なし。回りの終わりで見る）
    pub seconds: f64,
    /// 1 回りの試しの数
    pub batch: usize,
    /// 残す解の数（評価関数の良い順、同じ解は 1 つに）
    pub keep: usize,
    /// 乱数の種
    pub seed: u64,
    /// 振る幅の初め（範囲か目安の大きさに対する比）
    pub spread: f64,
    /// 悪くなる解を受け入れる温度の初め（評価関数の悪くなった比に対して。0 は良くなる解だけ）
    pub temperature: f64,
    /// 最良の解が良くならない回りがこれだけ続いたら、最良の解へ戻って幅・温度を初めに戻す
    pub patience: usize,
    /// 試しごとの局所の最適化
    pub local: DlsOpts,
}

impl Default for HammerOpts {
    fn default() -> Self {
        HammerOpts {
            rounds: 20,
            seconds: 0.0,
            batch: 16,
            keep: 5,
            seed: 1,
            spread: 0.5,
            temperature: 0.05,
            patience: 6,
            local: DlsOpts::default(),
        }
    }
}

impl HammerOpts {
    /// 設定の確かめ
    pub fn check(&self) -> Result<()> {
        if self.batch == 0 {
            invalid!("batch must be 1 or more");
        }
        if self.keep == 0 {
            invalid!("keep must be 1 or more");
        }
        if self.patience == 0 {
            invalid!("patience must be 1 or more");
        }
        if !(self.spread > 0.0 && self.spread.is_finite()) {
            invalid!("spread must be a positive number ({})", self.spread);
        }
        if !(self.seconds >= 0.0 && self.seconds.is_finite()) {
            invalid!("seconds must be 0 or more ({})", self.seconds);
        }
        if !(self.temperature >= 0.0 && self.temperature.is_finite()) {
            invalid!("temperature must be 0 or more ({})", self.temperature);
        }
        self.local.check()
    }
}

/// Hammer の止まった理由
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HammerEnd {
    /// 回りの上限
    Rounds,
    /// 時間の上限
    Time,
    /// 呼び出し側が止めた
    Cancelled,
    /// 変数がない（試し 0 の局所の最適化だけ）
    NoVars,
}

impl HammerEnd {
    /// 出力用の名前
    pub fn as_str(self) -> &'static str {
        match self {
            HammerEnd::Rounds => "rounds",
            HammerEnd::Time => "time",
            HammerEnd::Cancelled => "cancelled",
            HammerEnd::NoVars => "no_vars",
        }
    }
}

/// Hammer の結果
#[derive(Debug, Clone)]
pub struct HammerResult {
    /// 最良の解の局所の最適化の結果（x0・merit0 は今の値のもの、history は最良の解の試しからのもの）
    pub best: DlsResult,
    /// 最良の解の試しの番号（0 は今の値から。回り g の k 番目は (g − 1) × batch + k + 1）
    pub best_trial: usize,
    /// 残した解（評価関数の良い順。先頭が best。[`Solution::start`] は試しの番号）
    pub solutions: Vec<Solution>,
    /// 終えた回りの数（止めた回りは数えない）
    pub rounds: usize,
    /// 回した試しの数（試し 0 を含む。中断で止めた試しを除く）
    pub tried: usize,
    /// 追跡できずに捨てた試しの数
    pub failed: usize,
    /// 今の解を入れ替えた回りの数（悪くなる解を受け入れたものを含む）
    pub accepted: usize,
    /// 最良の解へ戻った数
    pub restarts: usize,
    /// 最良の評価関数の値の移り（試し 0 と終えた回りごと。最良の解がまだ無い間は入れない）
    pub history: Vec<f64>,
    /// 止まった理由
    pub end: HammerEnd,
    /// 経過 [s]
    pub elapsed: f64,
}

/// 試しの番号・始点・局所の最適化の結果
type Trial = (usize, Vec<f64>, Result<DlsResult>);

/// 回り g の乱数の種（global の (種, 始点) と別の列にする。差し替え探索の Hammer も使う）
pub fn round_seed(seed: u64, g: usize) -> u64 {
    seed.rotate_left(17)
        ^ (g as u64)
            .wrapping_add(1)
            .wrapping_mul(0xD1B5_4A32_D192_ED03)
}

/// 回り g の k 番目の試しの始点: base の変数を 1 つは必ず、残りはそれぞれ確率 1/2 で ±幅 の中で一様に振る
pub fn trial_point(
    p: &Problem,
    base: &[f64],
    seed: u64,
    g: usize,
    k: usize,
    width: f64,
) -> Vec<f64> {
    let mut r = Rng::new(round_seed(seed, g), k as u64);
    let n = base.len();
    let must = if n == 0 {
        0
    } else {
        (r.next_u64() % n as u64) as usize
    };
    base.iter()
        .zip(&p.vars)
        .enumerate()
        .map(|(q, (&v, var))| {
            // 選ぶかどうかに関わらず 2 つ引く（列の並びを変数ごとに決める）
            let pick = r.uniform() < 0.5 || q == must;
            let u = 2.0 * r.uniform() - 1.0;
            if !pick {
                return v;
            }
            let w = if var.lo.is_finite() && var.hi.is_finite() {
                width * (var.hi - var.lo)
            } else {
                width * v.abs().max(crate::dls::typical_of(var.param.kind))
            };
            let mut y = v + u * w;
            if y > var.hi {
                y = 2.0 * var.hi - y;
            }
            if y < var.lo {
                y = 2.0 * var.lo - y;
            }
            y.clamp(var.lo, var.hi)
        })
        .collect()
}

/// 残す解の候補（試しの番号, 始点, 結果）を、良い順に同じ解を除いて keep 個まで
fn pick_solutions(p: &Problem, all: &mut Vec<Solution>, keep: usize) {
    all.sort_by(|a, b| a.merit.total_cmp(&b.merit).then(a.start.cmp(&b.start)));
    let mut out: Vec<Solution> = Vec::new();
    for s in all.drain(..) {
        if out.iter().any(|t| same(p, t, &s)) {
            continue;
        }
        out.push(s);
        if out.len() >= keep {
            break;
        }
    }
    *all = out;
}

fn solution(i: usize, xs: &[f64], d: &DlsResult) -> Solution {
    Solution {
        start: i,
        x_start: xs.to_vec(),
        x: d.x.clone(),
        merit: d.merit,
        stop: d.stop,
        iterations: d.iterations,
    }
}

/// Hammer。説明はモジュールの頭
pub fn hammer(p: &Problem, o: &HammerOpts) -> Result<HammerResult> {
    p.check()?;
    o.check()?;
    let t0 = web_time::Instant::now();
    let x0 = p.x0()?;
    let reporting = par::reporting();
    let done = AtomicUsize::new(0);
    let best_now: Mutex<f64> = Mutex::new(f64::INFINITY);
    let report = |r: &Result<DlsResult>| {
        if !reporting {
            return;
        }
        let mut b = best_now.lock().unwrap_or_else(|e| e.into_inner());
        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
        if let Ok(d) = r {
            if d.merit.is_finite() && d.merit < *b {
                *b = d.merit;
            }
        }
        if b.is_finite() {
            par::report(&par::Event::Iter(par::Iter {
                iter: n,
                merit: *b,
                x: Vec::new(),
                damping: 0.0,
                evals: 0,
            }));
        }
    };
    let merit0 = p.merit(&x0).unwrap_or(f64::NAN);

    // 試し 0: 今の値から
    let r0 = dls_inner(p, &o.local);
    report(&r0);
    let mut tried = 0;
    let mut failed = 0;
    let mut first_err = None;
    let mut best: Option<(usize, DlsResult)> = None;
    let mut pool: Vec<Solution> = Vec::new();
    // 今の解（変数の値, 評価関数）
    let mut cur: (Vec<f64>, f64) = match r0 {
        Err(lensbench_core::Error::Cancelled) => (x0.clone(), merit0),
        Ok(d) if d.merit.is_finite() => {
            tried += 1;
            pool.push(solution(0, &x0, &d));
            let c = (d.x.clone(), d.merit);
            best = Some((0, d));
            c
        }
        Ok(_) => {
            tried += 1;
            failed += 1;
            (x0.clone(), merit0)
        }
        Err(e) => {
            tried += 1;
            failed += 1;
            first_err = Some(e);
            (x0.clone(), merit0)
        }
    };
    let mut history: Vec<f64> = best.iter().map(|b| b.1.merit).collect();
    let mut end = if p.vars.is_empty() {
        HammerEnd::NoVars
    } else {
        HammerEnd::Rounds
    };
    let mut rounds = 0;
    let mut accepted = 0;
    let mut restarts = 0;
    let mut width = o.spread;
    let mut temp = o.temperature;
    let mut stall = 0;
    let idx: Vec<usize> = (0..o.batch).collect();
    while end != HammerEnd::NoVars {
        if par::cancelled() {
            end = HammerEnd::Cancelled;
            break;
        }
        if o.rounds > 0 && rounds >= o.rounds {
            end = HammerEnd::Rounds;
            break;
        }
        if o.seconds > 0.0 && t0.elapsed().as_secs_f64() >= o.seconds {
            end = HammerEnd::Time;
            break;
        }
        let g = rounds + 1;
        let base = cur.0.clone();
        let runs: Vec<Option<Trial>> = par::map(&idx, |&k| {
            if par::cancelled() {
                return None;
            }
            let xs = trial_point(p, &base, o.seed, g, k, width);
            let r = start_problem(p, &xs).and_then(|q| dls_inner(&q, &o.local));
            if !matches!(r, Err(lensbench_core::Error::Cancelled)) {
                report(&r);
            }
            Some(((g - 1) * o.batch + k + 1, xs, r))
        });
        let mut stopped = runs.iter().any(|r| r.is_none());
        let before = best.as_ref().map_or(f64::INFINITY, |b| b.1.merit);
        // 回りの最良（番号の順に見るので同じ値なら小さい番号）
        let mut round_best: Option<(Vec<f64>, f64)> = None;
        for (i, xs, r) in runs.into_iter().flatten() {
            let d = match r {
                Err(lensbench_core::Error::Cancelled) => {
                    stopped = true;
                    continue;
                }
                Err(e) => {
                    tried += 1;
                    failed += 1;
                    first_err.get_or_insert(e);
                    continue;
                }
                Ok(d) if !d.merit.is_finite() => {
                    tried += 1;
                    failed += 1;
                    continue;
                }
                Ok(d) => d,
            };
            tried += 1;
            pool.push(solution(i, &xs, &d));
            if round_best.as_ref().is_none_or(|b| d.merit < b.1) {
                round_best = Some((d.x.clone(), d.merit));
            }
            if best.as_ref().is_none_or(|b| d.merit < b.1.merit) {
                best = Some((i, d));
            }
        }
        pick_solutions(p, &mut pool, o.keep);
        if stopped {
            end = HammerEnd::Cancelled;
            break;
        }
        rounds = g;
        let after = best.as_ref().map_or(f64::INFINITY, |b| b.1.merit);
        if after.is_finite() {
            history.push(after);
        }
        // 今の解の入れ替え（焼きなまし）
        let u = Rng::new(round_seed(o.seed, g), o.batch as u64).uniform();
        if let Some((x, m)) = round_best {
            let take = if !(cur.1.is_finite()) || m < cur.1 {
                true
            } else if temp > 0.0 && cur.1 > 0.0 {
                u < (-(m / cur.1 - 1.0) / temp).exp()
            } else {
                false
            };
            if take {
                cur = (x, m);
                accepted += 1;
            }
        }
        temp *= 0.8;
        if after < before {
            stall = 0;
        } else {
            stall += 1;
            width = (width * 0.7).max(o.spread / 32.0);
            if stall >= o.patience {
                if let Some((_, b)) = &best {
                    cur = (b.x.clone(), b.merit);
                }
                width = o.spread;
                temp = o.temperature;
                stall = 0;
                restarts += 1;
            }
        }
    }
    let Some((best_trial, mut best)) = best else {
        return Err(first_err.unwrap_or(lensbench_core::Error::Cancelled));
    };
    best.x0 = x0;
    best.merit0 = merit0;
    if end == HammerEnd::Cancelled {
        best.stop = Stop::Cancelled;
    }
    Ok(HammerResult {
        best,
        best_trial,
        solutions: pool,
        rounds,
        tried,
        failed,
        accepted,
        restarts,
        history,
        end,
        elapsed: t0.elapsed().as_secs_f64(),
    })
}
