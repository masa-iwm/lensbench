//! ズーム軌跡: 状態として並べたズーム位置ごとに、群の位置（移動・間隔）を解き、状態の間を細かくたどる。
//!
//! 状態ごとに、動かすパラメータ（[`ZoomSpec::moving`]。`G2.shift` などの群の移動や間隔）を変数にして、
//! [`crate`] の減衰最小二乗で解く。評価関数は既定の像の項（全視野・多色の RMS スポットか RMS 波面）と、
//! 目標があれば近軸量（焦点距離か倍率、[`ParaxQ`]）の項。近軸量の項の重みは、像の項の重みの合計の
//! [`ZoomSpec::target_weight`] 倍から始め、目標との差が [`ZoomSpec::target_tol`] に収まるまで上げて解き直す
//! （目標をほぼ拘束として満たす。重みを初めから大きくすると条件が悪く反復が遅い）。
//!
//! 状態の間（[`ZoomSpec::steps`] 点ずつ）は継続法でたどる: 目標を前の状態の値から次の状態の値へ少しずつ動かし
//! （同じ符号なら等比、違えば等差）、一つ前の点の解に、両端の状態の解の差の分を足した所から解く。
//! 目標のない状態では、解いた後の近軸量の値を間の点の目標に使う。間の点の系は前の状態の系に変数の値を入れたもの
//! （状態どうしが動かすパラメータのほかにも違うときは警告を返す）。
//!
//! たどった先が次の状態の解とは別の解だと、軌跡がとぶ。最後の間の点から次の状態の目標まで解いて、着いた解が状態の解と違えば
//! 警告する。途中で別の解へ移った所は、隣の点への動きが近くの点の間の動きに比べて大きすぎることで見つける。
//!
//! 1 点が解けなかった（追跡できない系になったなど）ときは、その点を [`PointStop::Failed`] として残し（変数は解き始めの値、
//! 近軸量・評価関数は NaN）、警告を足して残りの点を続ける。設定の誤り（問題の確かめを通らない: 動かすパラメータが
//! 状態の系にない、範囲が逆など）と中断（[`lensbench_core::Error::Cancelled`]）は全体を止めて誤りを返す。
//!
//! 目標の満たし方（[`TargetMethod`]）: [`TargetMethod::Penalty`] は上の重みを上げる方法。
//! 既定の [`TargetMethod::Lagrange`] は拡大ラグランジュ法（重みは [`ZoomSpec::target_weight`] のまま、解いた近軸量と目標の差だけ
//! 項の目標をずらして解き直す。重みを上げないので条件が悪くならず、目標に正確に合う。P17 の目標 70・100・170 mm では
//! 像の評価関数が罰金より小さく（0.2075 → 0.2048、0.0079 → 0.0061）、時間も半分。2026-11-16 決定で既定に）。
//!
//! 動くパラメータで変わる要素の間隔は、縁まで見て [`ZoomSpec::min_gap`] より狭くしない（[`crate::gap_hold`]）。守れない点は警告する。
//!
//! 状態を持たないので、一括実行のタスクの中からも呼べる。

use crate::gap_hold::{GapHold, Next, GAP_TOL, GAP_TRIES};
use crate::{DefaultMerit, DlsOpts, ParaxQ, Problem, Stop, Term, TermKind, Var};
use lensbench_analysis::sweep::RmsRef;
use lensbench_core::error::{Error, Result};
use lensbench_core::invalid;
use lensbench_core::param::Param;
use lensbench_core::system::System;

/// 近軸量の目標の満たし方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TargetMethod {
    /// 罰金: 近軸量の項の重みを、目標に届くまで 100 倍ずつ 3 回まで上げて解き直す
    Penalty,
    /// 拡大ラグランジュ法: 重みはそのまま、解いた近軸量と目標の差だけ項の目標をずらして解き直す（最大 8 回）
    #[default]
    Lagrange,
}

impl TargetMethod {
    /// 名前（"penalty"・"lagrange"）から
    pub fn parse(s: &str) -> Option<TargetMethod> {
        match s {
            "penalty" => Some(TargetMethod::Penalty),
            "lagrange" => Some(TargetMethod::Lagrange),
            _ => None,
        }
    }

    /// 名前
    pub fn name(self) -> &'static str {
        match self {
            TargetMethod::Penalty => "penalty",
            TargetMethod::Lagrange => "lagrange",
        }
    }
}

/// ズーム軌跡の設定
#[derive(Debug, Clone)]
pub struct ZoomSpec {
    /// 状態ごとに解くパラメータ（群の移動・間隔など）
    pub moving: Vec<Param>,
    /// 状態ごとの、動かすパラメータの範囲（外は状態の順、中は moving の順。空なら ±∞）。状態の間の点は前の状態の範囲
    pub bounds: Vec<Vec<(f64, f64)>>,
    /// 動かすパラメータで変わる要素の間隔の下限 [mm]（縁まで見たいちばん狭い所。像面の前は光軸の上）
    pub min_gap: f64,
    /// 間隔の下限を、像面の前では見ない変数（負の下限を書いた像面の前の間隔。像面が要素より前に来てよい）
    pub behind: Vec<Param>,
    /// 近軸量の種類
    pub q: ParaxQ,
    /// 状態ごとの近軸量の目標（None は目標なし: 像の項だけで解く）。長さは状態の数
    pub targets: Vec<Option<f64>>,
    /// 近軸量の項の重みの初め（像の項の重みの合計に対する比）。目標との差が target_tol を超えれば 100 倍ずつ
    /// 3 回まで上げて解き直す
    pub target_weight: f64,
    /// 近軸量の目標との差の許し（目標に対する比）
    pub target_tol: f64,
    /// 目標の満たし方
    pub method: TargetMethod,
    /// 像の項
    pub merit: DefaultMerit,
    pub rings: usize,
    pub reference: RmsRef,
    /// 隣り合う状態の間にとる点の数
    pub steps: usize,
    pub opts: DlsOpts,
    /// 止まった光線（全反射・面に届かない）をけられた光線と同じく除く（[`Problem::stopped_as_vignetted`]）
    pub stopped_as_vignetted: bool,
}

impl ZoomSpec {
    /// 軌跡の位置 pos（状態 k は k、状態の間は k + 割合）での、動かすパラメータ i の範囲
    fn bound(&self, pos: f64, i: usize) -> Option<(f64, f64)> {
        self.bounds.get(pos as usize)?.get(i).copied()
    }

    pub fn new(moving: Vec<Param>, targets: Vec<Option<f64>>) -> ZoomSpec {
        ZoomSpec {
            moving,
            bounds: Vec::new(),
            min_gap: 0.0,
            behind: Vec::new(),
            q: ParaxQ::Efl,
            targets,
            target_weight: 10.0,
            target_tol: 1e-8,
            method: TargetMethod::Lagrange,
            merit: DefaultMerit::Spot,
            rings: 3,
            reference: RmsRef::Centroid,
            steps: 0,
            opts: DlsOpts::default(),
            stopped_as_vignetted: false,
        }
    }
}

/// 1 点の止まり方
#[derive(Debug, Clone, PartialEq)]
pub enum PointStop {
    /// 解いた（DLS の止まった理由）
    Solved(Stop),
    /// 解けなかった（理由）。点は解き始めの値のまま
    Failed(String),
}

impl PointStop {
    /// 出力用の名前（DLS の止まった理由か `failed`）
    pub fn as_str(&self) -> &'static str {
        match self {
            PointStop::Solved(s) => s.as_str(),
            PointStop::Failed(_) => "failed",
        }
    }
    /// 解けなかった理由
    pub fn error(&self) -> Option<&str> {
        match self {
            PointStop::Solved(_) => None,
            PointStop::Failed(e) => Some(e),
        }
    }
}

/// 軌跡の 1 点
#[derive(Debug, Clone)]
pub struct ZoomPoint {
    /// 状態の番号（0 始まり）。間の点は None
    pub state: Option<usize>,
    /// 軌跡の上の位置（状態 k なら k、状態 k と k+1 の間は k + 割合）
    pub pos: f64,
    /// 近軸量の目標（None は目標なし）
    pub target: Option<f64>,
    /// 解いた系の近軸量
    pub value: f64,
    /// 動かすパラメータの値
    pub x: Vec<f64>,
    /// 像の項だけの評価関数の値（視野の重みで平均した RMS）
    pub merit: f64,
    pub stop: PointStop,
    pub iterations: usize,
    /// 間隔の下限を守れなかったときの、一番足りない所（前の面, 間隔 [mm]）
    pub short: Option<(usize, f64)>,
}

/// ズーム軌跡の結果
#[derive(Debug, Clone)]
pub struct ZoomResult {
    /// 状態ごとの解
    pub states: Vec<ZoomPoint>,
    /// 状態と間の点を順に並べたもの（steps 0 なら states と同じ）
    pub path: Vec<ZoomPoint>,
    /// 状態ごとの解いた系
    pub systems: Vec<System>,
    pub warnings: Vec<String>,
}

fn problem(
    s: &System,
    spec: &ZoomSpec,
    target: Option<f64>,
    weight: f64,
    pos: f64,
    hold: &GapHold,
) -> Result<(Problem, Problem)> {
    let mut img = Problem::single(s.clone());
    img.stopped_as_vignetted = spec.stopped_as_vignetted;
    for (i, &p) in spec.moving.iter().enumerate() {
        let mut v = Var::new(p);
        if let Some((lo, hi)) = spec.bound(pos, i) {
            v = v.bounds(lo, hi);
        }
        img.vars.push(v);
    }
    img.add_default(spec.merit, spec.rings, spec.reference);
    let mut full = img.clone();
    if let Some(t) = target {
        let w: f64 = img.terms.iter().map(|t| t.weight).sum();
        full.terms.push(Term {
            side: Default::default(),
            config: 0,
            weight: weight * w,
            kind: TermKind::Paraxial {
                q: spec.q,
                wave: None,
                target: t,
            },
        });
    }
    hold.add(&mut full)?;
    Ok((full, img))
}

/// 系 s（変数の初期値は s の値）で 1 点を解く。解けなければ [`PointStop::Failed`] の点（と s）を返す。
/// 設定の誤り（問題の確かめ [`Problem::check`] を通らない: 動かすパラメータが系にない、範囲が逆など）と
/// 中断は誤りで返す
fn solve_point(
    s: &System,
    spec: &ZoomSpec,
    hold: &GapHold,
    target: Option<f64>,
    state: Option<usize>,
    pos: f64,
) -> Result<(ZoomPoint, System)> {
    match try_point(s, spec, hold, target, state, pos)? {
        Ok(v) => Ok(v),
        Err(e) => {
            let x = spec
                .moving
                .iter()
                .map(|&p| s.get_param(p))
                .collect::<Result<Vec<f64>>>()?;
            Ok((
                ZoomPoint {
                    state,
                    pos,
                    target,
                    value: f64::NAN,
                    x,
                    merit: f64::NAN,
                    stop: PointStop::Failed(e.to_string()),
                    iterations: 0,
                    short: None,
                },
                s.clone(),
            ))
        }
    }
}

/// 解けない点の誤り（追跡できない系など）は内側の Err、設定の誤りと中断は外側の Err
fn unsolved<T>(r: Result<T>) -> Result<std::result::Result<T, Error>> {
    match r {
        Ok(v) => Ok(Ok(v)),
        Err(Error::Cancelled) => Err(Error::Cancelled),
        Err(_) if lensbench_core::par::cancelled() => Err(Error::Cancelled),
        Err(e) => Ok(Err(e)),
    }
}

type PointResult = std::result::Result<(ZoomPoint, System), Error>;

fn try_point(
    s: &System,
    spec: &ZoomSpec,
    hold: &GapHold,
    target: Option<f64>,
    state: Option<usize>,
    pos: f64,
) -> Result<PointResult> {
    let lagrange = spec.method == TargetMethod::Lagrange;
    // 罰金: 近軸量の項の重みを、目標に届くまで 100 倍ずつ上げて解き直す（重みを初めから大きくすると条件が悪く、
    // 反復が遅い）。拡大ラグランジュ法: 重みはそのまま、目標との差だけ項の目標をずらす
    let mut w = spec.target_weight;
    let mut shifted = target;
    let mut cur = s.clone();
    let mut iterations = 0;
    let mut tries = 0;
    let mut max_tries = if lagrange { 9 } else { 4 };
    // 罰金の重みを上げた回数
    let mut raised = 0;
    let mut hold = hold.clone();
    let (r, img) = loop {
        let (full, img) = problem(&cur, spec, shifted, w, pos, &hold)?;
        full.check()?;
        let r = match unsolved(crate::dls_inner(&full, &spec.opts))? {
            Ok(r) => r,
            Err(e) => return Ok(Err(e)),
        };
        // 最適化は止められるとその前の値を返す。解けた点と取り違えない
        lensbench_core::par::check_cancel()?;
        iterations += r.iterations;
        tries += 1;
        let sys = &r.systems[0];
        let miss = target.map(|t| spec.q.value(sys) - t);
        let ok = target.is_none_or(|t| {
            miss.expect("miss is set whenever there is a target").abs()
                <= spec.target_tol * t.abs().max(f64::MIN_POSITIVE)
        });
        let next = hold.update(sys);
        if next != Next::Done {
            max_tries = GAP_TRIES;
        }
        // 罰金は重みを上げきると、残りは項の力の分だけ外れる。下限が項と引き合うときは、目標もずらして合わせる
        let shift = lagrange || (raised == 3 && hold.is_on());
        let gave_up = next == Next::Done && !shift && raised == 3;
        if (ok && next == Next::Done) || tries >= max_tries || gave_up {
            break (r, img);
        }
        if next == Next::Restart {
            (cur, shifted, w, raised) = (s.clone(), target, spec.target_weight, 0);
            continue;
        }
        cur = sys.clone();
        if shift {
            shifted = shifted.zip(miss).map(|(a, m)| a - m);
        } else if !ok {
            w *= 100.0;
            raised += 1;
        }
    };
    let sys = r
        .systems
        .into_iter()
        .next()
        .expect("the optimizer returns one system per configuration");
    let merit = match unsolved(img.merit(&r.x))? {
        Ok(m) => m,
        Err(e) => return Ok(Err(e)),
    };
    Ok(Ok((
        ZoomPoint {
            state,
            pos,
            target,
            value: spec.q.value(&sys),
            x: r.x,
            merit,
            stop: PointStop::Solved(r.stop),
            iterations,
            short: hold.short(&sys, GAP_TOL),
        },
        sys,
    )))
}

/// 目標を a から b へ割合 f だけ動かした値（同じ符号なら等比）
fn interp(a: f64, b: f64, f: f64) -> f64 {
    if a * b > 0.0 {
        a * (b / a).powf(f)
    } else {
        a + (b - a) * f
    }
}

/// とびと見なす、近くの点の間の動きに対する比（[`jump`]）
const JUMP_RATIO: f64 = 5.0;

/// 解いた点の並び seg（位置の順）で、動かすパラメータのどれかが、前後の 2 つずつの点の間の動きより
/// [`JUMP_RATIO`] 倍を超えて動く所: (手前の点の番号, パラメータの番号)。いくつもあれば比の一番大きい所。
/// 点の間が 3 つより少なければ、カーブの折り返しと見分けられないので見ない
fn jump(seg: &[&ZoomPoint]) -> Option<(usize, usize)> {
    if seg.len() < 4 {
        return None;
    }
    let mut worst: Option<(f64, usize, usize)> = None;
    for q in 0..seg[0].x.len() {
        let d: Vec<f64> = seg
            .windows(2)
            .map(|w| (w[1].x[q] - w[0].x[q]).abs())
            .collect();
        let size = seg.iter().fold(0.0_f64, |m, p| m.max(p.x[q].abs()));
        if let Some((k, r)) = step_jump(&d, size) {
            if worst.is_none_or(|w| r > w.0) {
                worst = Some((r, k, q));
            }
        }
    }
    worst.map(|(_, k, q)| (k, q))
}

/// 隣り合う点の間の動き d（絶対値）のうち、前後の 2 つずつの動きの [`JUMP_RATIO`] 倍を超える所: (番号, 比)。いくつもあれば
/// 比の一番大きい所。size は値の大きさ（それに対する丸めほどの動きは見ない）
pub fn step_jump(d: &[f64], size: f64) -> Option<(usize, f64)> {
    let floor = rounding(size);
    let mut worst: Option<(usize, f64)> = None;
    for (k, &x) in d.iter().enumerate() {
        let near = (k.saturating_sub(2)..(k + 3).min(d.len()))
            .filter(|&i| i != k)
            .fold(floor / JUMP_RATIO, |m, i| m.max(d[i]));
        let r = x / near;
        if r > JUMP_RATIO && worst.is_none_or(|w| r > w.1) {
            worst = Some((k, r));
        }
    }
    worst
}

/// 解の丸めほどの動き（値の大きさ size のパラメータ）。これより小さい違いは同じ値とみる
fn rounding(size: f64) -> f64 {
    (1e-3 * size).max(1e-6)
}

/// たどった軌跡 seg（最後は次の状態の点）の最後の間の点から、その系 s のまま次の状態の目標 target まで解いて着く解が、次の
/// 状態の解と違うか。違うパラメータのうち、点の間の平均の動きに比べて一番違う物の番号
fn lands_elsewhere(
    s: &System,
    seg: &[&ZoomPoint],
    spec: &ZoomSpec,
    hold: &GapHold,
    target: f64,
) -> Result<Option<usize>> {
    let Some((end, way)) = seg.split_last().filter(|(_, w)| w.len() > 1) else {
        return Ok(None);
    };
    // s は前の状態の系なので、範囲も前の状態のもの
    let pos = way[way.len() - 1].pos;
    let (got, _) = solve_point(s, spec, hold, Some(target), None, pos)?;
    if got.stop.error().is_some() {
        return Ok(None);
    }
    let mut worst: Option<(f64, usize)> = None;
    for q in 0..end.x.len() {
        let moved: f64 = seg.windows(2).map(|w| (w[1].x[q] - w[0].x[q]).abs()).sum();
        let size = way.iter().fold(end.x[q].abs(), |m, p| m.max(p.x[q].abs()));
        let same = (0.5 * moved / way.len() as f64).max(rounding(size));
        let r = (got.x[q] - end.x[q]).abs() / same;
        if r > 1.0 && worst.is_none_or(|w| r > w.0) {
            worst = Some((r, q));
        }
    }
    Ok(worst.map(|(_, q)| q))
}

/// 状態（configs、ズーム位置ごとの系）ごとに群の位置を解き、間をたどる
pub fn solve(configs: &[System], spec: &ZoomSpec) -> Result<ZoomResult> {
    let n = configs.len();
    if n == 0 {
        invalid!("no states");
    }
    if spec.moving.is_empty() {
        invalid!("no parameters to move");
    }
    if spec.targets.len() != n {
        invalid!("{} targets for {n} states", spec.targets.len());
    }
    if !spec.bounds.is_empty() && spec.bounds.len() != n {
        invalid!("{} sets of ranges for {n} states", spec.bounds.len());
    }
    if let Some(b) = spec.bounds.iter().find(|b| b.len() != spec.moving.len()) {
        invalid!("{} ranges for {} parameters", b.len(), spec.moving.len());
    }
    if !(spec.target_weight > 0.0) {
        invalid!("weight of the paraxial term {}", spec.target_weight);
    }
    spec.opts.check()?;
    if !(spec.min_gap >= 0.0 && spec.min_gap.is_finite()) {
        invalid!("min_gap {} (0 or more)", spec.min_gap);
    }
    let mut holds = (configs.iter())
        .map(|s| {
            let moved = (spec.moving.iter())
                .map(|&p| s.with_params_fast(&[(p, s.get_param(p)? + 1e-3)]))
                .collect::<Result<Vec<System>>>()?;
            let mut hold = GapHold::new(s, &moved, configs, spec.min_gap);
            spec.behind.iter().for_each(|&p| hold.let_behind(s, p));
            Ok(hold)
        })
        .collect::<Result<Vec<GapHold>>>()?;
    let mut states = Vec::with_capacity(n);
    let mut systems = Vec::with_capacity(n);
    // 進み具合: 状態ごと・状態の間の点ごとに 1 つ（文脈の受け手へ、lensbench_core::par::with_progress）
    let total = n + n.saturating_sub(1) * spec.steps;
    let t0 = web_time::Instant::now();
    let mut done = 0;
    let mut tick = || {
        done += 1;
        if lensbench_core::par::reporting() {
            let el = t0.elapsed().as_secs_f64();
            lensbench_core::par::report(&lensbench_core::par::Event::Count(
                lensbench_core::par::Count {
                    stage: "",
                    done,
                    total,
                    ran: done,
                    elapsed: el,
                    eta: Some(el / done as f64 * total.saturating_sub(done) as f64),
                },
            ));
        }
    };
    for (k, s) in configs.iter().enumerate() {
        lensbench_core::par::check_cancel()?;
        let (p, sys) = solve_point(s, spec, &holds[k], spec.targets[k], Some(k), k as f64)?;
        tick();
        states.push(p);
        systems.push(sys);
    }
    holds.iter_mut().for_each(|h| h.widen(&systems));
    let mut warnings = Vec::new();
    for p in &states {
        let k = p
            .state
            .expect("every configuration has a state after the solve");
        if let Some(e) = p.stop.error() {
            warnings.push(format!("state {}: not solved ({e})", k + 1));
            continue;
        }
        if let Some(t) = p.target {
            let rel = (p.value - t).abs() / t.abs().max(1e-300);
            if rel > spec.target_tol {
                warnings.push(format!(
                    "state {}: {} does not reach the target ({} / target {t})",
                    k + 1,
                    spec.q.name(),
                    p.value
                ));
            }
        }
    }
    let mut path = Vec::new();
    for k in 0..n {
        path.push(states[k].clone());
        if k + 1 == n || spec.steps == 0 {
            continue;
        }
        // 状態 k の系に状態 k+1 の解を入れて、近軸量が状態 k+1 と同じか（動かすパラメータのほかの違い）
        let ch: Vec<(Param, f64)> = spec
            .moving
            .iter()
            .copied()
            .zip(states[k + 1].x.iter().copied())
            .collect();
        let probe = systems[k].with_params(&ch)?;
        let (va, vb) = (spec.q.value(&probe), states[k + 1].value);
        let solved = states[k].stop.error().is_none() && states[k + 1].stop.error().is_none();
        if solved && (va - vb).abs() > 1e-9 * vb.abs().max(1.0) {
            warnings.push(format!(
                "states {} and {} differ in more than the moved parameters (points between them were found with the system of state {})",
                k + 1,
                k + 2,
                k + 1
            ));
        }
        let (ta, tb) = (
            states[k].target.unwrap_or(states[k].value),
            states[k + 1].target.unwrap_or(states[k + 1].value),
        );
        if !(ta.is_finite() && tb.is_finite()) {
            // 目標のない状態が解けなかった: 間の点の目標が決まらない
            for _ in 0..spec.steps {
                tick();
            }
            warnings.push(format!(
                "points between states {} and {} were skipped (a state without a target was not solved)",
                k + 1,
                k + 2
            ));
            continue;
        }
        let nx = spec.moving.len();
        let dx: Vec<f64> = (0..nx)
            .map(|q| (states[k + 1].x[q] - states[k].x[q]) / (spec.steps + 1) as f64)
            .collect();
        let mut x = states[k].x.clone();
        let mut last = None;
        for j in 1..=spec.steps {
            let f = j as f64 / (spec.steps + 1) as f64;
            let start: Vec<(Param, f64)> = (0..nx)
                .map(|q| {
                    let mut v = x[q] + dx[q];
                    if let Some((lo, hi)) = spec.bound(k as f64, q) {
                        v = v.clamp(lo, hi);
                    }
                    (spec.moving[q], v)
                })
                .collect();
            lensbench_core::par::check_cancel()?;
            let s0 = systems[k].with_params(&start)?;
            let pos = k as f64 + f;
            let (p, sys) = solve_point(&s0, spec, &holds[k], Some(interp(ta, tb, f)), None, pos)?;
            tick();
            if let Some(e) = p.stop.error() {
                warnings.push(format!(
                    "between states {} and {} at {f:.3}: not solved ({e})",
                    k + 1,
                    k + 2
                ));
            }
            x = p.x.clone();
            last = p.stop.error().is_none().then_some(sys);
            path.push(p);
        }
        let from = path.len() - spec.steps - 1;
        let seg: Vec<&ZoomPoint> = (path[from..].iter().chain([&states[k + 1]]))
            .filter(|p| p.stop.error().is_none())
            .collect();
        // 最後の間の点が次の状態とは別の解に居るか、途中で別の解へ移ったか
        let mut at = None;
        if let Some(s) = last.filter(|_| states[k + 1].stop.error().is_none()) {
            lensbench_core::par::check_cancel()?;
            at = lands_elsewhere(&s, &seg, spec, &holds[k], tb)?.map(|q| (seg.len() - 2, q));
        }
        if let Some((i, q)) = at.or_else(|| jump(&seg)) {
            let (a, b) = (seg[i], seg[i + 1]);
            warnings.push(format!(
                "between states {} and {} at {:.3}: the path jumps to another solution ({} goes from {:.4} to {:.4})",
                k + 1,
                k + 2,
                a.pos - k as f64,
                systems[k].param_name(spec.moving[q]),
                a.x[q],
                b.x[q]
            ));
        }
    }
    // 間隔の下限を守れない所: 状態ごとと、間の点の初めの 1 つ
    let low = |(from, t): (usize, f64)| {
        format!(
            "the gap after surface {from} is {t:.4} mm at its narrowest, less than the limit {} mm",
            spec.min_gap
        )
    };
    for (k, p) in states.iter().enumerate() {
        if let Some(g) = p.short {
            warnings.push(format!("state {}: {}", k + 1, low(g)));
        }
    }
    let between = path.iter().filter(|p| p.state.is_none());
    if let Some((p, g)) = between.filter_map(|p| Some((p, p.short?))).next() {
        let k = p.pos as usize;
        warnings.push(format!(
            "between states {} and {} at {:.3}: {}",
            k + 1,
            k + 2,
            p.pos - k as f64,
            low(g)
        ));
    }
    Ok(ZoomResult {
        states,
        path,
        systems,
        warnings,
    })
}
