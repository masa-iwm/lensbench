//! 感度の代理モデルで回すモンテカルロ（[`McMethod::Surrogate`]）
//!
//! 公称の系（補償子を合わせた後）で、重みを掛けない残差 r の、補償子と公差のパラメータについての 1 次の微分 J を
//! 1 回だけ求める（解析的なヤコビアン。ガラスの nd・vd は公差の大きさの割線）。試行・感度は r ≈ r0 + J_p Δp で
//! 残差を作り、補償子は重みつきの線形最小二乗 min ‖W (r + J_c Δc)‖² で合わせて評価する（試行 1 回が行列の計算だけ）。
//! 抜き取った試行と、代理で最も悪い試行・感度は全追跡でも評価して比べ、評価関数か項の値の差（[`SurrogateInfo::max_err`]）が
//! [`McSpec::surrogate_tol`] を超えたら、全部を全追跡で回し直す。超えなければ、確かめた評価も代理の値を結果にする。途中で止めたら、終わった評価だけを返す（等間隔の抜き取りは
//! 先に確かめるので、止めた結果も確かめてある。差が超えていれば、全追跡の評価だけを返す）。J・Δk は試行を [`BLOCK`] 個ずつまとめた行列の積。

use super::*;
use lensbench_optim::{Link, Var};
use std::collections::HashMap;

/// 代理モデル
struct Model {
    /// 補償子の数
    nc: usize,
    /// 公差のパラメータと効く構成 → ずれの与え方
    cols: HashMap<(Param, Acts), TolCols>,
    /// ガラスの nd・vd のずれの列: (面, abbe, 効く構成) → 列
    glass: HashMap<(usize, bool, Acts), usize>,
    /// 列の数
    nk: usize,
    m: usize,
    r0: Vec<f64>,
    /// 行優先 [残差][列]（列は補償子、パラメータ、ガラスの順）
    j: Vec<f64>,
    /// 行ごとの重みの 2 乗（項の重み）
    w2: Vec<f64>,
    /// 補償子の正規方程式 J_cᵀ W² J_c（減衰つき）の LU
    lu: Option<lensbench_core::linalg::Lu>,
    x_nom: Vec<f64>,
}

/// 公差の効く構成（[`Tol::configs`]）
type Acts = Option<Vec<usize>>;

/// 公差のパラメータ 1 つのずれの与え方（[`tol_columns`]）
struct TolCols {
    /// ずれを与える補償子の列
    comps: Vec<usize>,
    /// 足した列（[`tol_columns`] の vars の番号。[`Model::new`] で列の番号に直す）
    cols: Vec<usize>,
    /// 値にずれの入る補償子と、ずれに掛ける倍率
    shift: Vec<(usize, f64)>,
}

/// 構成 acts（None なら全部）のパラメータ pp に同じずれ d を与えるときの列。問題 q の変数は補償子で、要る列は vars に足す。
/// 全追跡（ずらした系から補償子を当てる）と同じ系になるように、次の所を動かす:
/// - 値を pp から読む補償子は、値が（読む倍率）× d 動く。値をそのまま当てる所（[`Link::part`] でない所）も一緒に動く。
///   `part` の所は、読んだ値から動いた分だけを足すので、これでは動かない
/// - 補償子が値をそのまま当てない構成の pp は、d 動く（`part` で足すだけの所も）
///
/// 補償子が値を当てる構成で pp が値の出どころでなければ、ずれは補償子の値で上書きされるので、どの列にも入らない
///
/// 群の移動は前後の間隔の厚さも動かすので、その厚さを読む補償子の値も動く
fn tol_columns(q: &Problem, vars: &mut Vec<Var>, pp: Param, acts: &Acts) -> Result<TolCols> {
    let n = q.configs.len();
    let hit = |c: usize| acts.as_ref().is_none_or(|v| v.contains(&c));
    let mut shift: Vec<(usize, f64)> = Vec::new();
    for (k, v) in q.vars.iter().enumerate() {
        let (c, p, scale) = v.source(n);
        if p == pp && hit(c) {
            shift.push((k, scale));
        }
    }
    let free: Vec<usize> = (0..n)
        .filter(|&c| hit(c))
        .filter(|&c| {
            !q.vars
                .iter()
                .any(|v| v.values_in(c, 0.0).iter().any(|x| x.0 == pp))
        })
        .collect();
    let read_linked = shift.iter().any(|&(k, _)| !q.vars[k].links.is_empty());
    let added = |c: usize| {
        let mut p = q.vars.iter().flat_map(|v| v.params_in(c));
        p.any(|x| x.0 == pp)
    };
    if read_linked || free.iter().any(|&c| added(c)) {
        // 補償子のつないだ所に関わるなら、動く所を全部「今の値に足す」でつないだ列 1 つ（微分は差分）
        let part = |config: usize, param: Param, scale: f64| Link {
            config,
            param,
            scale,
            part: true,
        };
        let mut v = Var::new(pp).in_configs(Vec::new());
        v.links = free.iter().map(|&c| part(c, pp, 1.0)).collect();
        for &(k, s) in &shift {
            for c in 0..n {
                let places = q.vars[k].values_in(c, s);
                v.links.extend(places.iter().map(|x| part(c, x.0, x.1)));
            }
        }
        vars.push(v);
        return Ok(TolCols {
            comps: Vec::new(),
            cols: vec![vars.len() - 1],
            shift,
        });
    }
    let comps: Vec<usize> = shift.iter().map(|s| s.0).collect();
    if pp.kind == Kind::Unit(UnitKind::Shift) {
        for (k, v) in q.vars.iter().enumerate() {
            let (c, p, scale) = v.source(n);
            if p.kind != Kind::Thick || !hit(c) {
                continue;
            }
            // 厚さは群の移動の 1 次なので、1 mm の差が微分そのもの
            let s = &q.configs[c];
            let moved = s.with_params_fast(&[(pp, s.get_param(pp)? + 1.0)])?;
            let d = moved.get_param(p)? - s.get_param(p)?;
            if d.abs() > 1e-6 {
                shift.push((k, scale * d.round()));
            }
        }
    }
    // 関わらなければ、補償子の列と、pp だけを動かす列（1 つの列は構成に同じ値を当てるので、今の値ごとに分ける）
    let mut groups: Vec<(f64, Vec<usize>)> = Vec::new();
    for c in free {
        let x = q.configs[c].get_param(pp)?;
        match groups.iter_mut().find(|g| g.0 == x) {
            Some(g) => g.1.push(c),
            None => groups.push((x, vec![c])),
        }
    }
    let cols = (vars.len()..vars.len() + groups.len()).collect();
    for (_, cs) in groups {
        let v = Var::new(pp);
        vars.push(if cs.len() == n { v } else { v.in_configs(cs) });
    }
    Ok(TolCols { comps, cols, shift })
}

impl Model {
    fn new(spec: &McSpec, x_nom: &[f64]) -> Result<Model> {
        let p = &spec.problem;
        // 比で与える公差は、構成ごとの今の値が同じでないと 1 つの列にできない
        for t in spec.tols.iter().filter(|t| t.relative) {
            for &q in &t.params {
                let mut at = (p.configs.iter().enumerate()).filter(|(c, _)| t.acts(*c));
                let first = at.next().map(|(_, s)| s.get_param(q)).transpose()?;
                for (_, s) in at {
                    if Some(s.get_param(q)?) != first {
                        invalid!("surrogate: a relative tolerance of a parameter that differs between configurations");
                    }
                }
            }
        }
        let cfgs = p.systems(x_nom)?;
        let mut q = p.with_configs(cfgs.clone());
        let nc = q.vars.len();
        let mut cols: Vec<((Param, Acts), TolCols)> = Vec::new();
        let mut vars: Vec<Var> = Vec::new();
        let mut glass: Vec<((usize, bool, Acts), usize)> = Vec::new();
        for t in &spec.tols {
            if let Some(g) = &t.glass {
                let key = (g.surf, g.abbe, t.configs.clone());
                if !glass.iter().any(|x| x.0 == key) {
                    glass.push((key, 0));
                }
                continue;
            }
            for &pp in &t.params {
                let key = (pp, t.configs.clone());
                if cols.iter().any(|x| x.0 == key) {
                    continue;
                }
                let c = tol_columns(&q, &mut vars, pp, &t.configs)?;
                cols.push((key, c));
            }
        }
        // 列を問題に分ける: 同じ所を動かす列（群の移動とその前後の間隔など）は 1 つの問題に入れられないので、入る最初の
        // 問題へ。最初の問題は補償子から始める
        let mut parts: Vec<(Problem, Vec<usize>)> = vec![(q.clone(), Vec::new())];
        for (k, v) in vars.iter().enumerate() {
            let fits = |(part, _): &(Problem, Vec<usize>)| {
                part.vars.iter().all(|u| part.clash(u, v).is_none())
            };
            let at = match parts.iter().position(fits) {
                Some(at) => at,
                None => {
                    let mut part = q.clone();
                    part.vars.clear();
                    parts.push((part, Vec::new()));
                    parts.len() - 1
                }
            };
            parts[at].0.vars.push(v.clone());
            parts[at].1.push(nc + k);
        }
        for (_, t) in &mut cols {
            t.cols.iter_mut().for_each(|c| *c += nc);
            t.cols.splice(0..0, t.comps.iter().copied());
        }
        let nv = nc + vars.len();
        let ng = glass.len();
        for (k, g) in glass.iter_mut().enumerate() {
            g.1 = nv + k;
        }
        let nk = nv + ng;
        let mut r0 = Vec::new();
        let mut j = Vec::new();
        for (i, (part, to)) in parts.iter().enumerate() {
            let mut x = part.x0()?;
            let mut to = to.clone();
            if i == 0 {
                // 補償子の値は公称の値（倍率つきのつないだ所から読み直すと、±1 でない倍率では変わる）
                x[..nc].copy_from_slice(x_nom);
                to.splice(0..0, 0..nc);
            }
            let (r, jv) = part.jacobian_raw(&x)?;
            if i == 0 {
                j = vec![0.0; r.len() * nk];
                r0 = r;
            }
            for (row, from) in j
                .chunks_exact_mut(nk.max(1))
                .zip(jv.chunks_exact(to.len().max(1)))
            {
                for (&c, &d) in to.iter().zip(from) {
                    row[c] = d;
                }
            }
        }
        let m = r0.len();
        q.vars.truncate(nc);
        let x0 = x_nom.to_vec();
        // ガラス: 公差の大きさの割線（中心差分）
        let gcols = par::try_map(&glass, |((surf, abbe, acts), _)| -> Result<Vec<f64>> {
            let (surf, abbe) = (*surf, *abbe);
            let h = spec
                .tols
                .iter()
                .filter(|t| {
                    t.glass
                        .as_ref()
                        .is_some_and(|g| g.surf == surf && g.abbe == abbe && t.configs == *acts)
                })
                .map(|t| t.lo.abs().max(t.hi.abs()))
                .fold(0.0, f64::max);
            let h = if h > 0.0 {
                h
            } else if abbe {
                0.1
            } else {
                1e-4
            };
            let at = |d: f64| -> Result<Vec<f64>> {
                let gl = [if abbe { (surf, 0.0, d) } else { (surf, d, 0.0) }];
                let cs: Vec<System> = cfgs
                    .iter()
                    .enumerate()
                    .map(
                        |(c, s)| match acts.as_ref().is_none_or(|v| v.contains(&c)) {
                            true => apply_changes(s, &[], &gl),
                            false => Ok(s.clone()),
                        },
                    )
                    .collect::<Result<_>>()?;
                q.with_configs(cs).raw_residuals(&x0)
            };
            let (a, b) = (at(h)?, at(-h)?);
            Ok(a.iter().zip(&b).map(|(x, y)| (x - y) / (2.0 * h)).collect())
        })?;
        for (k, g) in gcols.iter().enumerate() {
            if g.len() != m {
                invalid!("surrogate: the glass offset changes the number of residuals");
            }
            for i in 0..m {
                j[i * nk + nv + k] = g[i];
            }
        }
        if r0.iter().chain(&j).any(|v| !v.is_finite()) {
            invalid!("surrogate: derivatives are not finite");
        }
        let rows = p.term_rows();
        let mut w2 = Vec::with_capacity(m);
        for (t, &n) in p.terms.iter().zip(&rows) {
            w2.extend(std::iter::repeat_n(t.weight, n));
        }
        let lu = if nc > 0 && spec.comp_mode == CompMode::Optimize {
            let mut a = vec![0.0; nc * nc];
            for i in 0..m {
                let row = &j[i * nk..i * nk + nc];
                for a1 in 0..nc {
                    for b1 in 0..nc {
                        a[a1 * nc + b1] += w2[i] * row[a1] * row[b1];
                    }
                }
            }
            // ほとんど効かない補償子で解が暴れないように、対角に相対 1e-9 の減衰
            let dmax = (0..nc).map(|k| a[k * nc + k]).fold(0.0, f64::max);
            for k in 0..nc {
                a[k * nc + k] += 1e-9 * dmax.max(f64::MIN_POSITIVE);
            }
            lensbench_core::linalg::Lu::new(a, nc)
        } else {
            None
        };
        Ok(Model {
            nc,
            cols: cols.into_iter().collect(),
            glass: glass.into_iter().collect(),
            nk,
            m,
            r0,
            j,
            w2,
            lu,
            x_nom: x_nom.to_vec(),
        })
    }

    /// ずれ deltas の、列ごとのずれ（補償子・パラメータ・ガラスの順）と、補償子の値に入るずれ
    fn dk(&self, spec: &McSpec, deltas: &[f64]) -> Result<(Vec<f64>, Vec<f64>)> {
        let mut dk = vec![0.0; self.nk];
        let mut dx = vec![0.0; self.nc];
        for (i, tol) in spec.tols.iter().enumerate() {
            let c = tol.configs.as_ref().map_or(0, |v| v[0]);
            let (ch, gl) = tol_changes(spec, i, &spec.problem.configs[c], deltas)?;
            for (pp, dv) in ch {
                let t = self
                    .cols
                    .get(&(pp, tol.configs.clone()))
                    .expect("columns for every tolerance parameter");
                for &c in &t.cols {
                    dk[c] += dv;
                }
                for &(k, scale) in &t.shift {
                    dx[k] += scale * dv;
                }
            }
            if let Some((surf, a, b)) = gl {
                for (abbe, d) in [(false, a), (true, b)] {
                    if d != 0.0 {
                        let c = *self
                            .glass
                            .get(&(surf, abbe, tol.configs.clone()))
                            .expect("a column for every glass tolerance");
                        dk[c] += d;
                    }
                }
            }
        }
        Ok((dk, dx))
    }

    /// ずれの組の代理の評価。J・Δk は BLOCK 個ずつまとめて行列の積にする（J を 1 回読むだけで済む）。
    /// 試行ごとの和の順は列の順で、まとめ方によらない
    fn eval_many(&self, spec: &McSpec, deltas: &[&[f64]]) -> Vec<Result<Eval>> {
        let (m, nk) = (self.m, self.nk);
        let mut out = Vec::with_capacity(deltas.len());
        for blk in deltas.chunks(BLOCK) {
            let mut dks: Vec<Result<(Vec<f64>, Vec<f64>)>> =
                blk.iter().map(|d| self.dk(spec, d)).collect();
            // 列 k ごとに試行を BLOCK 個並べる（足りない分は 0。内側の回りが試行でベクトルになる）
            let mut dt = vec![0.0; nk * BLOCK];
            for (t, d) in dks.iter().enumerate() {
                if let Ok((d, _)) = d {
                    for k in 0..nk {
                        dt[k * BLOCK + t] = d[k];
                    }
                }
            }
            let mut rs = vec![0.0; m * BLOCK];
            jd(&self.j, nk, &dt, &mut rs);
            for (i, &r0) in self.r0.iter().enumerate() {
                for v in &mut rs[i * BLOCK..(i + 1) * BLOCK] {
                    *v += r0;
                }
            }
            for (t, d) in dks.iter_mut().enumerate() {
                out.push(match std::mem::replace(d, Ok(Default::default())) {
                    Ok((_, dx)) => {
                        let r = (0..m).map(|i| rs[i * BLOCK + t]).collect();
                        self.finish(spec, &dx, r)
                    }
                    Err(e) => Err(e),
                });
            }
        }
        out
    }

    /// 残差 r = r0 + J Δk から補償子を合わせて評価する（dx は公差で動いた補償子の値）
    fn finish(&self, spec: &McSpec, dx: &[f64], mut r: Vec<f64>) -> Result<Eval> {
        let (m, nk, nc) = (self.m, self.nk, self.nc);
        let mut x = self.x_nom.clone();
        // 補償子が値を公差のパラメータから読むなら、そのずれは補償子の値に入る
        for k in 0..nc {
            x[k] += dx[k];
        }
        if let Some(lu) = &self.lu {
            let mut g = vec![0.0; nc];
            for i in 0..m {
                let row = &self.j[i * nk..i * nk + nc];
                for k in 0..nc {
                    g[k] -= self.w2[i] * row[k] * r[i];
                }
            }
            let mut dc = lu.solve(&g);
            for k in 0..nc {
                let v = &spec.problem.vars[k];
                // comp_moved の範囲は、公差で動いた分を除いた値にかける
                let by = if spec.comp_moved { dx[k] } else { 0.0 };
                let xn = (x[k] + dc[k]).clamp(v.lo + by, v.hi + by);
                dc[k] = xn - x[k];
                x[k] = xn;
            }
            for (i, ri) in r.iter_mut().enumerate() {
                let row = &self.j[i * nk..i * nk + nc];
                for k in 0..nc {
                    *ri += row[k] * dc[k];
                }
            }
        }
        if spec.comp_moved {
            for k in 0..nc {
                x[k] -= dx[k];
            }
        }
        eval_raw(&spec.problem, &r, x)
    }
}

/// [`Model::eval_many`] でまとめる試行の数
const BLOCK: usize = 16;

/// out[i][t] = Σ_k j[i][k] dt[k][t]（j は行優先で行の長さ nk、dt・out は BLOCK 列）。和は k の順で、試行 t ごとの
/// 値はまとめ方によらない。AVX2・FMA のある CPU では積和を融合する版（[`lensbench_core::fma`]）
fn jd(j: &[f64], nk: usize, dt: &[f64], out: &mut [f64]) {
    #[cfg(target_arch = "x86_64")]
    {
        if lensbench_core::fma::enabled() {
            // 安全: AVX2・FMA があることを上で確かめた
            return unsafe { jd_fma(j, nk, dt, out) };
        }
        if std::arch::is_x86_feature_detected!("avx") {
            // 安全: AVX があることを上で確かめた
            return unsafe { jd_avx(j, nk, dt, out) };
        }
    }
    jd_gen::<false>(j, nk, dt, out)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn jd_fma(j: &[f64], nk: usize, dt: &[f64], out: &mut [f64]) {
    jd_gen::<true>(j, nk, dt, out)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx")]
fn jd_avx(j: &[f64], nk: usize, dt: &[f64], out: &mut [f64]) {
    jd_gen::<false>(j, nk, dt, out)
}

/// [`jd`] の本体。行を 2 本ずつ（dt の 1 行を 2 回使う）
#[inline(always)]
fn jd_gen<const F: bool>(j: &[f64], nk: usize, dt: &[f64], out: &mut [f64]) {
    use lensbench_core::fma::madd;
    let m = out.len() / BLOCK;
    let mut i = 0;
    while i + 2 <= m {
        let (r0, r1) = (&j[i * nk..(i + 1) * nk], &j[(i + 1) * nk..(i + 2) * nk]);
        let mut a0 = [0.0; BLOCK];
        let mut a1 = [0.0; BLOCK];
        for k in 0..nk {
            let col = &dt[k * BLOCK..(k + 1) * BLOCK];
            let (x0, x1) = (r0[k], r1[k]);
            for t in 0..BLOCK {
                a0[t] = madd::<F>(x0, col[t], a0[t]);
                a1[t] = madd::<F>(x1, col[t], a1[t]);
            }
        }
        out[i * BLOCK..(i + 1) * BLOCK].copy_from_slice(&a0);
        out[(i + 1) * BLOCK..(i + 2) * BLOCK].copy_from_slice(&a1);
        i += 2;
    }
    if i < m {
        let r0 = &j[i * nk..(i + 1) * nk];
        let mut a0 = [0.0; BLOCK];
        for k in 0..nk {
            let col = &dt[k * BLOCK..(k + 1) * BLOCK];
            for t in 0..BLOCK {
                a0[t] = madd::<F>(r0[k], col[t], a0[t]);
            }
        }
        out[i * BLOCK..(i + 1) * BLOCK].copy_from_slice(&a0);
    }
}

/// 評価 e の、項 q の値（None は評価関数）
fn value_of(e: &Eval, q: Option<usize>) -> f64 {
    q.map_or(e.merit, |k| e.terms.get(k).copied().unwrap_or(f64::NAN))
}

/// 代理の評価 evals の、項 q（None は評価関数）のばらつき: 試行の標準偏差。試行が 2 つ未満（感度だけ）なら、感度の
/// 公称 v0 からの変化の二乗平均の平方根。代理と全追跡の差を比べる尺度の下限はこの半分にする（公称の近くの試行の小さな差で
/// 戻さない。分布の百分位がずれるのは標準偏差の 1 割まで）。公称の大きさは使わない（公称が大きくばらつきが小さい系で誤りを隠す）
fn spread(evals: &Evals, ns: usize, q: Option<usize>, v0: f64) -> f64 {
    let values = |r: std::ops::Range<usize>| {
        let v = evals.range(r).filter_map(|(_, e)| e.1.as_ref().ok());
        v.map(|e| value_of(e, q)).filter(|x| x.is_finite())
    };
    let t: Vec<f64> = values(ns..usize::MAX).collect();
    if t.len() >= 2 {
        return stats(&t, &[]).std;
    }
    let d: Vec<f64> = values(0..ns)
        .map(|x| (x - v0) * (x - v0))
        .filter(|d| d.is_finite())
        .collect();
    (d.iter().sum::<f64>() / d.len().max(1) as f64).sqrt()
}

/// 代理モデルで回す。モデルが作れない系（比の公差の値が構成で違うなど）や、確かめの差が許容を超えたときは
/// 全追跡（[`run_full`]）の結果を返す
pub(super) fn run_surrogate(spec: &McSpec, o: &runs::RunOpts) -> Result<McResult> {
    let nominal = match spec.comp_mode {
        CompMode::Optimize => eval_problem(&spec.problem, &spec.comp, true)?,
        _ => eval_fixed(&spec.problem)?,
    };
    let model = match Model::new(spec, &nominal.comp) {
        Ok(m) => m,
        Err(lensbench_core::Error::Cancelled) => return Err(lensbench_core::Error::Cancelled),
        Err(e) => {
            let mut r = run_full(spec, o)?;
            r.no_surrogate = Some(e.to_string());
            return Ok(r);
        }
    };
    let draws = spec.draws()?;
    let nt = spec.tols.len();
    let sens_tols: Vec<usize> = (0..nt).filter(|&i| !spec.tols[i].is_aux()).collect();
    let sens_deltas = |k: usize| -> Vec<f64> {
        let (i, hi) = (sens_tols[k / 2], k % 2 == 1);
        let mut d = vec![0.0; nt];
        d[i] = if hi { spec.tols[i].hi } else { spec.tols[i].lo };
        d
    };
    let ns = if spec.sensitivity {
        2 * sens_tols.len()
    } else {
        0
    };
    let wrap = |r: Result<Eval>| -> Outcome {
        match r {
            Ok(e) if e.merit.is_finite() => Ok(e),
            Ok(_) => Err("the merit function is not finite".into()),
            Err(e) => Err(e.to_string()),
        }
    };
    let deltas_of = |k: usize| -> Vec<f64> {
        if k < ns {
            sens_deltas(k)
        } else {
            draws.draw(k - ns)
        }
    };
    // 全追跡で確かめる評価。途中で止めたものは None
    let check = |picks: &[usize]| -> Vec<Option<Outcome>> {
        par::map(picks, |&k| {
            let r = wrap(evaluate(spec, &deltas_of(k)));
            (!par::cancelled()).then_some(r)
        })
    };
    // 先に、試行の 5 %（少なくとも 2 回、多くても 50 回、等間隔）を確かめる
    let nt_ = spec.trials;
    let mut picks: Vec<usize> = Vec::new();
    if nt_ > 0 {
        let n = (nt_ / 20).clamp(2.min(nt_), 50);
        picks.extend((0..n).map(|a| ns + a * nt_ / n));
    } else if ns > 0 {
        // 感度だけのときも、途中で止めた結果を確かめられるように 2 つ
        picks.extend([0, ns / 2]);
    }
    let mut full = check(&picks);
    let total = ns + spec.trials;
    let chunks: Vec<std::ops::Range<usize>> = (0..total.div_ceil(BLOCK))
        .map(|b| b * BLOCK..((b + 1) * BLOCK).min(total))
        .collect();
    let (t0, ran) = (
        web_time::Instant::now(),
        std::sync::atomic::AtomicUsize::new(0),
    );
    // 止めた後の塊は空
    let block = |ks: &std::ops::Range<usize>| -> Vec<(usize, Done)> {
        if par::cancelled() {
            return Vec::new();
        }
        let ds: Vec<Vec<f64>> = ks.clone().map(deltas_of).collect();
        let refs: Vec<&[f64]> = ds.iter().map(Vec::as_slice).collect();
        let rs = model.eval_many(spec, &refs);
        let k = ran.fetch_add(ks.len(), std::sync::atomic::Ordering::Relaxed) + ks.len();
        if par::reporting() {
            let el = t0.elapsed().as_secs_f64();
            par::report(&par::Event::Count(par::Count {
                stage: "",
                done: k,
                total,
                ran: k,
                elapsed: el,
                eta: Some(el / k as f64 * (total - k.min(total)) as f64),
            }));
        }
        ks.clone()
            .zip(ds.into_iter().zip(rs.into_iter().map(wrap)))
            .collect()
    };
    // 感度を終えてから試行を始める（途中で止めても、試行があれば感度はそろっている）
    let (sens, rest) = chunks.split_at(ns.div_ceil(BLOCK));
    let mut evals = Evals::new();
    for part in [sens, rest] {
        evals.extend(par::map(part, block).into_iter().flatten());
    }
    // 途中で止めたら、終わった評価だけを、終わった確かめで見る
    let stopped = par::cancelled();
    if stopped {
        // 代理の評価が抜き取りの試行まで進んでいなくても、残す値を確かめられるように、その分だけ評価する
        for (&k, f) in picks.iter().zip(&full) {
            if f.is_some() && !evals.contains_key(&k) {
                let d = deltas_of(k);
                let r = model.eval_many(spec, &[&d]).pop();
                if let Some(r) = r.filter(|r| !matches!(r, Err(lensbench_core::Error::Cancelled))) {
                    evals.insert(k, (d, wrap(r)));
                }
            }
        }
    }
    let merit = |e: &Done| e.1.as_ref().map_or(f64::INFINITY, |e| e.merit);
    let merit_of = |k: usize| evals.get(&k).map_or(f64::INFINITY, merit);
    if !stopped {
        // 代理で最も悪い試行・感度も 2 つずつ
        let mut worst: Vec<usize> = Vec::new();
        for range in [ns..ns + nt_, 0..ns] {
            let mut v: Vec<usize> = range.collect();
            v.sort_by(|&a, &b| merit_of(b).total_cmp(&merit_of(a)));
            worst.extend(v.into_iter().take(2).filter(|k| !picks.contains(k)));
        }
        full.extend(check(&worst));
        picks.extend(worst);
    }
    // 最後の確かめの間に止めても、回し直さない
    let stopped = stopped || par::cancelled();
    let mut full: Vec<(usize, Outcome)> = (picks.into_iter().zip(full))
        .filter_map(|(k, f)| Some((k, f?)))
        .collect();
    full.sort_unstable_by_key(|f| f.0);
    // 比べる値: 評価関数（None）と、項ごとの値（評価関数に重みが掛からない項も結果に分布を出す）。公称の値と尺度の下限つき
    let marks: Vec<(Option<usize>, f64, f64)> = std::iter::once(None)
        .chain((0..nominal.terms.len()).map(Some))
        .map(|q| {
            let v0 = value_of(&nominal, q);
            // 項は、変わらない量（近軸量の偏心など）の丸めの差で戻さないように、下限に絶対値も入れる
            let tiny = match q {
                None => 1e-9 * v0.abs(),
                Some(_) => (1e-6 * v0.abs()).max(1e-9),
            };
            let floor = 0.5 * spread(&evals, ns, q, v0);
            (q, v0, floor.max(tiny).max(f64::MIN_POSITIVE))
        })
        .collect();
    let mut checks = Vec::new();
    let mut max_err: f64 = 0.0;
    let mut worst_term = None;
    let mut bad = false;
    for (k, f) in &full {
        let k = *k;
        let (kind, n) = if k >= ns {
            ("trial", k - ns)
        } else if k % 2 == 1 {
            ("sens_hi", sens_tols[k / 2])
        } else {
            ("sens_lo", sens_tols[k / 2])
        };
        let Some((_, e)) = evals.get(&k) else {
            continue;
        };
        match (e, f) {
            (Ok(a), Ok(b)) => {
                for &(q, v0, floor) in &marks {
                    let (x, y) = (value_of(a, q), value_of(b, q));
                    if !(x.is_finite() && y.is_finite()) {
                        // 片方だけ値が無い
                        bad |= x.is_finite() != y.is_finite();
                        continue;
                    }
                    // 公称に値が無い項は、変わり方でなく尺度の下限だけで比べる
                    let change = if v0.is_finite() { (y - v0).abs() } else { 0.0 };
                    let e = (x - y).abs() / change.max(floor);
                    if e > max_err {
                        max_err = e;
                        worst_term = q;
                    }
                }
                checks.push(SurrogateCheck {
                    kind: kind.into(),
                    index: n,
                    model: a.merit,
                    full: b.merit,
                });
            }
            // 全追跡で追えない試行を代理が評価した（または逆）: 代理は使えない
            _ => bad = true,
        }
    }
    let off = bad || max_err > spec.surrogate_tol;
    if off && !stopped {
        let mut r = run_full(spec, o)?;
        r.surrogate = Some(SurrogateInfo {
            checks,
            max_err,
            worst_term,
            fell_back: true,
        });
        return Ok(r);
    }
    if off || checks.is_empty() && stopped {
        // 止めたので回し直さない。代理の値は使えない（か確かめていない）ので、全追跡で確かめた分だけを残す
        evals.clear();
        for (k, f) in full {
            evals.insert(k, (deltas_of(k), f));
        }
    }
    // 代理が使えるときは、確かめた評価も代理の値のまま（分布に 2 つの求め方を混ぜない）
    let (trials, sensitivity) = gather(evals, &sens_tols, ns);
    Ok(McResult {
        nominal,
        trials,
        sensitivity,
        cancelled: stopped,
        inverse: None,
        surrogate: Some(SurrogateInfo {
            checks,
            max_err,
            worst_term,
            fell_back: off,
        }),
        no_surrogate: None,
    })
}
