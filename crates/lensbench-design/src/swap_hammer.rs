//! 差し替え探索の Hammer（[`SwapSpec::hammer`]）: カタログ品の選び方を振っては、組ごとに変数（間隔など）を最適化して
//! 良い組へ移ることを、回りの上限・時間の上限か中断まで繰り返す（[`lensbench_optim::hammer`] の考えを品の入れ替えに）。
//!
//! 1. 試し 0: プロジェクトの玉（候補にあればその品と向き。無い所は種で決めた候補）の組。これが「今の組」と「最良の組」の始まり
//! 2. 回りごとに `batch` 個の試しを作る。試しごとに所を 1 つは必ず、残りはそれぞれ 1/4 の確率で選び直す（評価した組と同じなら
//!    引き直す）。選び直しは、所の候補を
//!    焦点距離の順（同じなら候補の順。向きの両方を試す所では向き違いが隣）に並べた中で、今の位置から ±(1 + 幅 × 候補の数) の中で
//!    一様に動かす（端で折り返す）。幅は `spread` から、最良の組が良くならない回りで 0.7 倍（下限は隣だけ）
//! 3. 回りの最良の試しが今の組より良ければ今の組にする。悪くても確率 exp(−(悪くなった比) / 温度) で今の組にする（温度は回りごとに 0.8 倍）
//! 4. `patience` 回り続けて最良の組が良くならなければ、最良の組へ戻り、幅と温度を初めに戻す
//!
//! 組ごとの最適化は総当たり・ビーム探索と同じ（[`SwapSearch::eval`] の組の結果と同じ）で、一度評価した組は覚えて評価し直さない。
//! 乱数は (種, 回り, 試し) で決まり、回りの終わりで試しを番号の順にまとめるので、同じ種・同じ回りの数なら並列の数によらず同じ結果になる。
//! 結果は評価したすべての組（評価関数の小さい順）。

use super::*;
use lensbench_optim::global::Rng;
use lensbench_optim::hammer::round_seed;
use lensbench_runs::Progress;
use std::sync::atomic::{AtomicUsize, Ordering};

/// 差し替え探索の Hammer の設定（[`SwapSpec::hammer`]）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SwapHammer {
    /// 回りの上限（0 は上限なし。時間の上限か中断で止める）
    #[serde(default = "twenty")]
    pub rounds: usize,
    /// 時間の上限 [s]（0 は上限なし。回りの終わりで見る）
    #[serde(default)]
    pub seconds: f64,
    /// 1 回りの試しの数（組ごとの最適化は並列）
    #[serde(default = "sixteen")]
    #[schemars(extend("x-min" = 1))]
    pub batch: usize,
    /// 乱数の種
    #[serde(default = "one")]
    pub seed: u64,
    /// 選び直す幅の初め（候補の数に対する比）
    #[serde(default = "half")]
    pub spread: f64,
    /// 悪くなる組を受け入れる温度の初め（評価関数の悪くなった比に対して。0 は良くなる組だけ）
    #[serde(default = "temp")]
    pub temperature: f64,
    /// 最良の組が良くならない回りがこれだけ続いたら、最良の組へ戻って幅・温度を初めに戻す
    #[serde(default = "six")]
    pub patience: usize,
}

fn twenty() -> usize {
    20
}
fn sixteen() -> usize {
    16
}
fn one() -> u64 {
    1
}
fn half() -> f64 {
    0.5
}
fn temp() -> f64 {
    0.05
}
fn six() -> usize {
    6
}

impl Default for SwapHammer {
    fn default() -> Self {
        SwapHammer {
            rounds: twenty(),
            seconds: 0.0,
            batch: sixteen(),
            seed: one(),
            spread: half(),
            temperature: temp(),
            patience: six(),
        }
    }
}

impl SwapHammer {
    /// 設定の確かめ
    pub(super) fn check(&self) -> lensbench_core::Result<()> {
        if self.batch == 0 || self.patience == 0 {
            return Err("hammer batch and patience must be 1 or more".into());
        }
        if !(self.spread > 0.0 && self.spread.is_finite()) {
            return Err(
                format!("hammer spread must be a positive number ({})", self.spread).into(),
            );
        }
        if !(self.seconds >= 0.0 && self.seconds.is_finite()) {
            return Err(format!("hammer seconds must be 0 or more ({})", self.seconds).into());
        }
        if !(self.temperature >= 0.0 && self.temperature.is_finite()) {
            return Err(format!(
                "hammer temperature must be 0 or more ({})",
                self.temperature
            )
            .into());
        }
        Ok(())
    }

    /// 評価する組の数の見込み（回りの上限なしなら None）
    pub(super) fn estimate(&self) -> Option<usize> {
        (self.rounds > 0).then(|| self.rounds.saturating_mul(self.batch).saturating_add(1))
    }
}

type Assign = Vec<Option<usize>>;

/// Hammer の記録（[`SwapSearch::hammer_run`]）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SwapHammerRun {
    /// 終えた回りの数
    pub rounds: usize,
    /// 試しの数（同じ組を含む）・評価した組の数
    pub tried: usize,
    pub evaluated: usize,
    /// 今の組を入れ替えた回りの数・最良の組へ戻った数
    pub accepted: usize,
    pub restarts: usize,
    /// 最良の評価関数の移り（試し 0 と終えた回りごと。最良の組がまだ無い間は入れない）
    pub history: Vec<f64>,
    /// 止まった理由（rounds・time・cancelled）
    pub end: String,
    pub elapsed: f64,
}

impl SwapSearch<'_> {
    /// 所ごとの、候補を焦点距離の順に並べた番号の並び
    fn efl_order(&self) -> Vec<Vec<usize>> {
        self.picks
            .iter()
            .map(|v| {
                let mut o: Vec<usize> = (0..v.len()).collect();
                o.sort_by(|&a, &b| {
                    let (x, y) = (v[a].efl, v[b].efl);
                    // 焦点距離の無い候補は後ろ
                    let key = |e: f64| if e.is_finite() { e } else { f64::INFINITY };
                    key(x).total_cmp(&key(y)).then(a.cmp(&b))
                });
                o
            })
            .collect()
    }

    /// 試し 0 の組: プロジェクトの玉が候補にあればその品と向き、無ければ種で決めた候補
    fn hammer_start(&self, seed: u64) -> Assign {
        let mut p = self.base.clone();
        self.spec
            .slots
            .iter()
            .enumerate()
            .map(|(k, sl)| {
                let found = match find_block_mut(&mut p.blocks, &sl.block) {
                    Some(Block::Lens {
                        source: LensSource::Catalog { vendor, part },
                        reversed,
                        ..
                    }) => self.picks[k].iter().position(|pk| {
                        pk.second.is_none()
                            && pk.lens.vendor == *vendor
                            && pk.lens.part == *part
                            && pk.reversed == *reversed
                    }),
                    _ => None,
                };
                Some(found.unwrap_or_else(|| {
                    (Rng::new(seed, u64::MAX - k as u64).next_u64() % self.picks[k].len() as u64)
                        as usize
                }))
            })
            .collect()
    }

    /// 試しの組: 所を 1 つは必ず、残りはそれぞれ 1/4 の確率で、焦点距離の順の中で ±(1 + 幅 × 候補の数) 動かす
    fn hammer_trial(
        order: &[Vec<usize>],
        pos: &[Vec<usize>],
        base: &Assign,
        r: &mut Rng,
        width: f64,
    ) -> Assign {
        let n = base.len();
        let must = (r.next_u64() % n as u64) as usize;
        base.iter()
            .enumerate()
            .map(|(q, c)| {
                let pick = r.uniform() < 0.25 || q == must;
                let u = r.uniform();
                let sign = r.uniform() < 0.5;
                let c = c.expect("Hammer combinations choose every place");
                let m = order[q].len();
                if !pick || m < 2 {
                    return Some(c);
                }
                let reach = 1 + (width * m as f64) as usize;
                let step = 1 + (u * reach as f64) as usize;
                let at = pos[q][c] as isize;
                let mut t = if sign {
                    at + step as isize
                } else {
                    at - step as isize
                };
                // 端で折り返す（それでも出れば端）
                let last = (m - 1) as isize;
                if t > last {
                    t = 2 * last - t;
                }
                if t < 0 {
                    t = -t;
                }
                Some(order[q][t.clamp(0, last) as usize])
            })
            .collect()
    }

    /// Hammer（[`SwapSpec::hammer`]）: (評価したすべての組の結果（評価関数の小さい順）, 記録, 止めたか, 結果が空のときの理由)。
    /// 進み具合は段 `"main"` の [`par::Event::Count`] で知らせ、`total` は評価する数の見込み（回りの上限なしなら終えた数 + 1 回り）
    pub fn hammer_run(
        &self,
        threads: Option<usize>,
    ) -> (Vec<SwapResult>, SwapHammerRun, bool, Option<String>) {
        let h = self.spec.hammer.clone().unwrap_or_default();
        let t0 = web_time::Instant::now();
        let order = self.efl_order();
        let pos: Vec<Vec<usize>> = order
            .iter()
            .map(|o| {
                let mut p = vec![0; o.len()];
                for (i, &c) in o.iter().enumerate() {
                    p[c] = i;
                }
                p
            })
            .collect();
        let done = AtomicUsize::new(0);
        let mut merit: HashMap<Assign, f64> = HashMap::new();
        let mut full: HashMap<usize, SwapResult> = HashMap::new();
        let mut last_err: Option<String> = None;
        let mut run = SwapHammerRun::default();
        // 組を並列に評価して覚える（覚えた組は評価し直さない）。止めたら false
        let mut eval_all = |todo: Vec<Assign>,
                            merit: &mut HashMap<Assign, f64>,
                            full: &mut HashMap<usize, SwapResult>|
         -> bool {
            let total = h
                .estimate()
                .unwrap_or_else(|| done.load(Ordering::Relaxed) + todo.len());
            let out = par::with_threads(threads, || {
                lensbench_runs::map_firsts(
                    &todo,
                    |a| self.canon(a),
                    |a| {
                        if par::cancelled() {
                            return None;
                        }
                        let r = self.optimize(a);
                        let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if par::reporting() {
                            let el = t0.elapsed().as_secs_f64();
                            par::report(&par::Event::Count(Progress {
                                stage: SwapStage::Main.name(),
                                done: d,
                                total: total.max(d),
                                ran: d,
                                elapsed: el,
                                eta: (h.rounds > 0 && d > 0)
                                    .then(|| el / d as f64 * total.saturating_sub(d) as f64),
                            }));
                        }
                        Some(r)
                    },
                )
            });
            let mut ok = true;
            for (a, r) in todo.into_iter().zip(out) {
                let Some(r) = r else {
                    ok = false;
                    continue;
                };
                if matches!(r, Err(lensbench_core::Error::Cancelled)) {
                    ok = false;
                    continue;
                }
                let m = match &r {
                    Ok(f) => f.merit.unwrap_or(f64::INFINITY),
                    Err(e) => {
                        last_err.get_or_insert_with(|| String::from(e.clone()));
                        f64::INFINITY
                    }
                };
                merit.insert(a.clone(), m);
                if let Some(i) = self.index_of(&a) {
                    full.insert(i, self.result(i, r));
                }
            }
            ok
        };
        let a0 = self.hammer_start(h.seed);
        run.tried = 1;
        let mut stopped = !eval_all(vec![a0.clone()], &mut merit, &mut full);
        let mut cur = (a0.clone(), merit.get(&a0).copied().unwrap_or(f64::INFINITY));
        let mut best = cur.clone();
        if best.1.is_finite() {
            run.history.push(best.1);
        }
        let mut width = h.spread;
        let mut temp = h.temperature;
        let mut stall = 0;
        let end = loop {
            if stopped || par::cancelled() {
                stopped = true;
                break "cancelled";
            }
            if h.rounds > 0 && run.rounds >= h.rounds {
                break "rounds";
            }
            if h.seconds > 0.0 && t0.elapsed().as_secs_f64() >= h.seconds {
                break "time";
            }
            let g = run.rounds + 1;
            // 試しは番号の順に作り、評価した組・この回りの前の試しと同じ組なら引き直す（8 回まで）
            let mut trials: Vec<Assign> = Vec::with_capacity(h.batch);
            for k in 0..h.batch {
                let mut r = Rng::new(round_seed(h.seed, g), k as u64);
                let mut a = Self::hammer_trial(&order, &pos, &cur.0, &mut r, width);
                for _ in 0..7 {
                    if !merit.contains_key(&a) && !trials.contains(&a) {
                        break;
                    }
                    a = Self::hammer_trial(&order, &pos, &cur.0, &mut r, width);
                }
                trials.push(a);
            }
            run.tried += trials.len();
            let mut todo: Vec<Assign> = Vec::new();
            for a in &trials {
                if !merit.contains_key(a) && !todo.contains(a) {
                    todo.push(a.clone());
                }
            }
            if !eval_all(todo, &mut merit, &mut full) {
                stopped = true;
                // 止めた回りの評価できた組も最良に数える
                for a in &trials {
                    if let Some(&m) = merit.get(a) {
                        if m < best.1 {
                            best = (a.clone(), m);
                        }
                    }
                }
                break "cancelled";
            }
            run.rounds = g;
            let before = best.1;
            // 回りの最良（試しの番号の順に見るので同じ値なら小さい番号）
            let mut rb: Option<(Assign, f64)> = None;
            for a in &trials {
                let m = merit[a];
                if m.is_finite() && rb.as_ref().is_none_or(|b| m < b.1) {
                    rb = Some((a.clone(), m));
                }
            }
            if let Some((a, m)) = rb {
                if m < best.1 {
                    best = (a.clone(), m);
                }
                let u = Rng::new(round_seed(h.seed, g), h.batch as u64).uniform();
                let take = !cur.1.is_finite()
                    || m < cur.1
                    || (temp > 0.0 && cur.1 > 0.0 && u < (-(m / cur.1 - 1.0) / temp).exp());
                if take && a != cur.0 {
                    cur = (a, m);
                    run.accepted += 1;
                }
            }
            if best.1.is_finite() {
                run.history.push(best.1);
            }
            temp *= 0.8;
            if best.1 < before {
                stall = 0;
            } else {
                stall += 1;
                width *= 0.7;
                if stall >= h.patience {
                    if best.1.is_finite() {
                        cur = best.clone();
                    }
                    width = h.spread;
                    temp = h.temperature;
                    stall = 0;
                    run.restarts += 1;
                }
            }
        };
        run.end = end.to_string();
        run.evaluated = merit.len();
        run.elapsed = t0.elapsed().as_secs_f64();
        let mut v: Vec<SwapResult> = full.into_values().collect();
        sort_results(&mut v);
        let why = v
            .iter()
            .all(|r| r.error.is_some())
            .then(|| {
                format!(
                    "hammer: no combination could be evaluated (first: {})",
                    last_err.unwrap_or_else(|| "the merit function is not finite".into())
                )
            })
            .filter(|_| !stopped || v.is_empty());
        (v, run, stopped, why)
    }
}
