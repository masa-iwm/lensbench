//! 光線エイミング（絞りへの狙い・実光線エイミング・主光線の継続法）

use super::*;
use crate::newton2;
use crate::tol::{aim_scale, AIM_FAIL, AIM_LINE_MIN, AIM_STEP, AIM_TOL};

/// 1 本も解けなかった束を主光線から継続法で解き直す本数の上限（[`System::aim`]。1 本・数本だけを追う光線のため）
const LONE_MAX: usize = 16;
/// 縁を広げても解けない光線が残る束で、絞りの円の格子の解から継続法で解く光線の本数の上限（束ごと）
const SEED_TRIES: usize = 32;
/// 縁を広げるときの光線の間隔に数えない近さ（正規化した瞳座標。ずらした線の点などで丸めの差だけ違う同じ点が
/// 束に入ると、最近接の間隔がほぼ 0 になり、隣り合う光線が見つからずに縁が広がらなかった）
const DUP_GAP: f64 = 1e-9;
/// 解けなかった光線の初期値に使う、瞳の細かい正方格子の一辺の点数（[`System::aim_dense`]）
const DENSE_GRID: usize = 65;
/// 細かい格子の解けた点を初期値に使う距離の上限（格子の間隔に対して）
const DENSE_REACH: f64 = 1.5;
/// 縁を広げる継続法の刻みの下限（隣から光線までを 1 として。届かない光線に長くかけない。解ける光線はほとんど
/// 1/64 より粗い刻みで解ける）
const FRONT_DT_MIN: f64 = 1.0 / 128.0;
/// 種からの継続法の刻みの下限（種から光線までを 1 として。届かない光線に長くかけない）
const SEED_DT_MIN: f64 = 1.0 / 128.0;

/// 実光線エイミングの、絞りの円の格子の光線の解（[`System::aim_seeds`]）
#[derive(Debug)]
pub(super) struct AimSeeds {
    /// 解から作る q → v の当てはめ（初期値に使う）
    fit: Option<AimFit>,
    /// 解けた格子の点 (q, v)（束の光線が 1 本も解けないときの継続法の始点）
    solved: Vec<([f64; 2], [f64; 2])>,
    /// solved の q の最近傍を引く木
    grid: NearGrid,
    /// solved の q
    qs: Vec<[f64; 2]>,
    /// 細かい格子の解（[`System::aim_dense`]。初めに要ったときに作る。系のしまい場所と一緒に消える）
    dense: std::sync::OnceLock<Option<AimDense>>,
}

/// 瞳の細かい正方格子の光線の解（束によらない、解けなかった光線の初期値。束に解けた隣が無い光線（瞳の帯だけの
/// 束など）も、束の中身によらずに解ける）
#[derive(Debug)]
pub(super) struct AimDense {
    qs: Vec<[f64; 2]>,
    vs: Vec<[f64; 2]>,
    grid: NearGrid,
}

/// [`System::aim_with`] の初期値の使い方
#[derive(Clone, Copy, PartialEq)]
enum AimUse {
    /// 当てはめを使わない（当てはめの格子の光線を解くとき）
    NoFit,
    /// 当てはめを使い、細かい格子は使わない（細かい格子の光線を解くとき）
    Fit,
    /// 当てはめと、解けなかった光線に細かい格子の解も
    Dense,
}

/// 当てはめのしまい場所の鍵（物体の向き・点のビット）
fn aim_key(spec: ObjSpec) -> [u64; 3] {
    match spec {
        ObjSpec::Dir(d) => d.map(f64::to_bits),
        ObjSpec::Point(p) => [p[0].to_bits(), p[1].to_bits(), u64::MAX],
    }
}

impl System {
    /// 光線の狙いで光線がたどる長さの目安 [mm]（[`crate::tol::aim_scale`] の丸めの下限）: 物体面（有限のとき）から
    /// 絞りまでの厚さの大きさの和と、その間の面の半径の最大
    fn aim_len(&self) -> f64 {
        let s = self.stop();
        let sf = &self.surfaces;
        let j0 = if self.infinite() { 1 } else { 0 };
        let t: f64 = (j0..s)
            .map(|j| sf[j].t.abs())
            .filter(|v| v.is_finite())
            .sum();
        let semi = (1..=s)
            .map(|j| sf[j].semi.abs())
            .filter(|v| v.is_finite())
            .fold(0.0f64, f64::max);
        t + semi
    }

    /// 物体 spec から絞り面の局所座標 (x, y) を通る実光線を光線ごとに解く（[`Launch::Stop`]）。
    /// 未知数は、有限物体なら物点からの方向の傾き (l/n, m/n)（面 1 の変換の前の座標系）、無限遠物体なら
    /// 入射瞳面での位置。入射瞳が無限遠に近い系でも未知数の大きさが変わらない
    pub(super) fn aim_stop(
        &self,
        spec: ObjSpec,
        x: &[f64],
        y: &[f64],
        w: usize,
    ) -> (Vec<(V3, V3)>, Vec<bool>) {
        let s = self.stop();
        let fr = self.frames();
        let plan = batch::Plan::new(self, fr, w, s, false);
        let r0 = fr.obj.r;
        let geom = StartGeom::new(self, spec);
        let start = |v: [f64; 2]| -> (V3, V3) {
            match spec {
                ObjSpec::Dir(_) => geom.ray(v[0], v[1]),
                ObjSpec::Point(pt) => {
                    let f0 = fr.surf[0].expect("有限物体の座標系");
                    let p = add(f0.o, mv(&f0.r, [pt[0], pt[1], 0.0]));
                    (p, normalize(mv(&r0, [v[0], v[1], 1.0])))
                }
            }
        };
        let at_stop = |v: [f64; 2]| -> [f64; 2] {
            let (p, k) = start(v);
            let r = batch::trace_one_plain(&plan, p, k);
            if r.status.surf().is_some() {
                return [f64::NAN; 2];
            }
            [r.xyz[0], r.xyz[1]]
        };
        let h = match spec {
            ObjSpec::Point(_) => AIM_STEP,
            ObjSpec::Dir(_) => AIM_STEP * (self.paraxial().epd / 2.0).max(1.0),
        };
        let jac = |v: [f64; 2], q: [f64; 2]| -> [f64; 4] {
            let qx = at_stop([v[0] + h, v[1]]);
            let qy = at_stop([v[0], v[1] + h]);
            [
                (qx[0] - q[0]) / h,
                (qy[0] - q[0]) / h,
                (qx[1] - q[1]) / h,
                (qy[1] - q[1]) / h,
            ]
        };
        let nw = newton2::Newton2 {
            tol: 0.0,
            max_it: 40,
            diff: newton2::Diff::fwd(h),
            line: newton2::Line::Full,
        };
        let rs = self.stop_radius();
        let len = self.aim_len();
        let lim = |t: [f64; 2]| AIM_TOL * aim_scale(t, rs, len);
        // 絞りの中心を通る光線を解き、その点のヤコビアンで光線ごとの初期値を作る
        let v0 = match spec {
            ObjSpec::Dir(_) => [0.0, 0.0],
            ObjSpec::Point(_) => {
                let (_, k) = self.start_ray(spec, 0.0, 0.0);
                let kk = mtv(&r0, k);
                [kk[0] / kk[2], kk[1] / kk[2]]
            }
        };
        let [c] = nw.solve_lanes(
            |v: &[[f64; 2]; 1]| [at_stop(v[0])],
            [v0],
            [[0.0; 2]],
            [lim([0.0; 2])],
        );
        let vc = c.v;
        let jc = jac(vc, at_stop(vc));
        let guess = |t: [f64; 2]| -> [f64; 2] {
            let d = solve2(jc, t);
            if d[0].is_finite() && d[1].is_finite() {
                [vc[0] + d[0], vc[1] + d[1]]
            } else {
                vc
            }
        };
        let result = |t: [f64; 2], s: &newton2::Sol| -> ((V3, V3), bool) {
            let fail = !(t[0].is_finite() && t[1].is_finite())
                || !(s.err() <= AIM_FAIL * aim_scale(t, rs, len));
            (start(s.v), fail)
        };
        let one = |i: usize| -> ((V3, V3), bool) {
            let tgt = [x[i], y[i]];
            let [s] = nw.solve_lanes(
                |v: &[[f64; 2]; 1]| [at_stop(v[0])],
                [guess(tgt)],
                [tgt],
                [lim(tgt)],
            );
            result(tgt, &s)
        };
        let n = x.len().min(y.len());
        let par = n >= PAR_MIN_RAYS && !crate::par::sequential();
        // L 本ずつまとめて同じ反復をする（光線ごとの手順・結果は上の one と同じビット。収束・中断した光線は
        // そこで止め、残りの光線の反復だけを続ける）
        const L: usize = batch::L;
        if !batch::use_for(n) {
            let out: Vec<_> = if par {
                (0..n)
                    .into_par_iter()
                    .with_min_len(PAR_CHUNK)
                    .map(scoped(one))
                    .collect()
            } else {
                (0..n).map(one).collect()
            };
            return out.into_iter().unzip();
        }
        let at_stop_l = |v: &[[f64; 2]; L]| -> [[f64; 2]; L] {
            let st = v.map(start);
            let r =
                batch::trace_lanes::<batch::NoRec>(&plan, &st.map(|s| s.0), &st.map(|s| s.1), None);
            std::array::from_fn(|l| {
                if r[l].status.surf().is_some() {
                    [f64::NAN; 2]
                } else {
                    [r[l].xyz[0], r[l].xyz[1]]
                }
            })
        };
        let grp = |b: usize| -> [((V3, V3), bool); L] {
            // 端の組の足りない分は最後の光線を繰り返す（結果は捨てる）
            let idx: [usize; L] = std::array::from_fn(|l| (b * L + l).min(n - 1));
            let tgt: [[f64; 2]; L] = idx.map(|i| [x[i], y[i]]);
            let s = nw.solve_lanes(at_stop_l, tgt.map(guess), tgt, tgt.map(lim));
            std::array::from_fn(|l| result(tgt[l], &s[l]))
        };
        let nb = n.div_ceil(L);
        let g: Vec<_> = if par {
            (0..nb)
                .into_par_iter()
                .with_min_len(PAR_CHUNK / L)
                .map(scoped(grp))
                .collect()
        } else {
            (0..nb).map(grp).collect()
        };
        let mut out = g.into_iter().flatten().collect::<Vec<_>>();
        out.truncate(n);
        out.into_iter().unzip()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn aim(
        &self,
        spec: ObjSpec,
        px: &[f64],
        py: &[f64],
        ex: &mut [f64],
        ey: &mut [f64],
        fail: &mut [bool],
        w: usize,
    ) {
        self.aim_with(spec, px, py, ex, ey, fail, w, AimUse::Dense)
    }

    /// 物体 spec・波長 w の、絞りの円の格子の光線の解と、それから作る q → v の当てはめ（系に持つ）。格子の光線は
    /// 当てはめを使わずに [`Self::aim_with`] で解く（解けた隣からの継続法も含む。超広角の系では近軸の初期値から
    /// 直接解ける光線が瞳の一部だけのことがある）
    fn aim_seeds(&self, spec: ObjSpec, w: usize) -> Arc<AimSeeds> {
        let key = (aim_key(spec), w);
        if let Some(f) = self.cache.aim_fits.lock_ok().get(&key) {
            return f.clone();
        }
        let pts = AimFit::unit_grid();
        let (qx, qy): (Vec<f64>, Vec<f64>) = pts.iter().map(|p| (p[0], p[1])).unzip();
        let epd = self.paraxial().epd;
        let mut ex: Vec<f64> = qx.iter().map(|v| v * epd / 2.0).collect();
        let mut ey: Vec<f64> = qy.iter().map(|v| v * epd / 2.0).collect();
        let mut fail = vec![false; pts.len()];
        self.aim_with(
            spec,
            &qx,
            &qy,
            &mut ex,
            &mut ey,
            &mut fail,
            w,
            AimUse::NoFit,
        );
        let v: Vec<_> = (0..pts.len())
            .map(|i| (!fail[i] && ex[i].is_finite() && ey[i].is_finite()).then_some([ex[i], ey[i]]))
            .collect();
        let fit = AimFit::new(&pts, &v);
        let solved: Vec<([f64; 2], [f64; 2])> = pts
            .iter()
            .zip(&v)
            .filter_map(|(p, v)| v.map(|v| (*p, v)))
            .collect();
        let qs: Vec<[f64; 2]> = solved.iter().map(|x| x.0).collect();
        let grid = NearGrid::new(&qs, &(0..qs.len()).collect::<Vec<_>>());
        let f = Arc::new(AimSeeds {
            fit,
            solved,
            grid,
            qs,
            dense: std::sync::OnceLock::new(),
        });
        self.cache.aim_fits.lock_ok().insert(key, f.clone());
        f
    }

    /// 物体 spec・波長 w の、瞳の細かい正方格子（DENSE_GRID 点四方の円の中）の光線の解（[`Self::aim_with`] で、
    /// 当てはめの初期値・縁を広げる解き直しも含む）。系に持つ
    fn aim_dense<'a>(&self, spec: ObjSpec, w: usize, sd: &'a AimSeeds) -> Option<&'a AimDense> {
        sd.dense
            .get_or_init(|| {
                let m = DENSE_GRID;
                let node = |i: usize| -1.0 + 2.0 * i as f64 / (m - 1) as f64;
                let pts: Vec<[f64; 2]> = (0..m)
                    .flat_map(|j| (0..m).map(move |i| [node(i), node(j)]))
                    .filter(|p| p[0].hypot(p[1]) <= 1.0 + 1e-9)
                    .collect();
                let (qx, qy): (Vec<f64>, Vec<f64>) = pts.iter().map(|p| (p[0], p[1])).unzip();
                let epd = self.paraxial().epd;
                let mut ex: Vec<f64> = qx.iter().map(|v| v * epd / 2.0).collect();
                let mut ey: Vec<f64> = qy.iter().map(|v| v * epd / 2.0).collect();
                let mut fail = vec![false; pts.len()];
                self.aim_with(spec, &qx, &qy, &mut ex, &mut ey, &mut fail, w, AimUse::Fit);
                let ok: Vec<usize> = (0..pts.len())
                    .filter(|&i| !fail[i] && ex[i].is_finite() && ey[i].is_finite())
                    .collect();
                if ok.is_empty() {
                    return None;
                }
                let qs: Vec<[f64; 2]> = ok.iter().map(|&i| pts[i]).collect();
                let vs: Vec<[f64; 2]> = ok.iter().map(|&i| [ex[i], ey[i]]).collect();
                let grid = NearGrid::new(&qs, &(0..qs.len()).collect::<Vec<_>>());
                Some(AimDense { qs, vs, grid })
            })
            .as_ref()
    }

    /// [`Self::aim`] の本体。how は初期値の使い方
    #[allow(clippy::too_many_arguments)]
    fn aim_with(
        &self,
        spec: ObjSpec,
        px: &[f64],
        py: &[f64],
        ex: &mut [f64],
        ey: &mut [f64],
        fail: &mut [bool],
        w: usize,
        how: AimUse,
    ) {
        let use_fit = how != AimUse::NoFit;
        let (rx, ry) = self.stop_radius();
        let s = self.stop();
        let fr = self.frames();
        let plan = batch::Plan::new(self, fr, w, s, false);
        let tol = AIM_TOL;
        // 絞りの半径は符号つき（像が反転する向きなら負）なので大きさで
        let rmax = aim_scale([0.0; 2], (rx, ry), self.aim_len());
        let fail_tol = AIM_FAIL * rmax;
        // 差分の刻みは系で決まる大きさ（束の光線の座標の最大にすると、同じ光線の解が一緒に追う光線で変わった）
        let h = AIM_STEP * (self.paraxial().epd / 2.0).abs().max(1.0);
        let lim = tol * rmax;
        let geom = StartGeom::new(self, spec);
        let at_stop = |v: [f64; 2]| -> [f64; 2] {
            let (p, k) = geom.ray(v[0], v[1]);
            let r = batch::trace_one_plain(&plan, p, k);
            [r.xyz[0], r.xyz[1]]
        };
        // 1 本ずつの反復と、L 本ずつまとめた同じ反復（光線ごとの手順・結果は同じビット。
        // 収束した光線はそこで止め、残りの光線の反復だけを続ける）
        let one = |a: AimStart| -> AimSol {
            let [r] = aim_lanes([a], |v: &[[f64; 2]; 1]| [at_stop(v[0])], lim, h);
            r
        };
        const L: usize = batch::L;
        let at_stop_l = |v: &[[f64; 2]; L]| -> [[f64; 2]; L] {
            let st = v.map(|v| geom.ray(v[0], v[1]));
            let r =
                batch::trace_lanes::<batch::NoRec>(&plan, &st.map(|s| s.0), &st.map(|s| s.1), None);
            std::array::from_fn(|l| [r[l].xyz[0], r[l].xyz[1]])
        };
        // 光線は互いに独立なので、本数が多ければ並列に（組は入力の順に固定、スレッド数によらず同じビット）
        // 光線 i の初期状態 init(i) から解き、(v, 解けなかったか, 絞りに届かなかったか) を返す
        let res = |a: &AimSol| (a.v, a.failed(fail_tol), a.missed());
        let solve = |n: usize,
                     init: &(dyn Fn(usize) -> AimStart + Sync)|
         -> Vec<([f64; 2], bool, bool)> {
            let par = n >= PAR_MIN_RAYS && !crate::par::sequential();
            if plan.is_empty() || !batch::use_for(n) {
                let f = |i: usize| res(&one(init(i)));
                if par {
                    (0..n)
                        .into_par_iter()
                        .with_min_len(PAR_CHUNK)
                        .map(scoped(f))
                        .collect()
                } else {
                    (0..n).map(f).collect()
                }
            } else {
                // 端の組の足りない分は最後の光線を繰り返す（結果は捨てる）
                let nb = n.div_ceil(L);
                let grp = |b: usize| {
                    let a: [AimStart; L] = std::array::from_fn(|l| init((b * L + l).min(n - 1)));
                    aim_lanes(a, at_stop_l, lim, h).map(|a| res(&a))
                };
                let g: Vec<_> = if par {
                    (0..nb)
                        .into_par_iter()
                        .with_min_len(PAR_CHUNK / L)
                        .map(scoped(grp))
                        .collect()
                } else {
                    (0..nb).map(grp).collect()
                };
                let mut out = g.into_iter().flatten().collect::<Vec<_>>();
                out.truncate(n);
                out
            }
        };
        let n = px.len();
        let tgt = |q: [f64; 2]| [q[0] * rx, q[1] * ry];
        // 近軸の入射瞳から始めると光線が絞りまで届かない系（超広角など）: 主光線を視野の継続法で解き、
        // 初期値をその入射瞳上の点だけずらす（届く系はずらさない。結果は今までと同じビット）
        // 90° を超える視野（物体側の後ろから来る光）は、届いても光線を逆向きに進めた別の解のことがあるので必ず継続法で
        let behind = matches!(spec, ObjSpec::Dir(d) if d[2] < 0.0);
        let shift = if !behind && at_stop([0.0, 0.0]).iter().all(|v| v.is_finite()) {
            None
        } else {
            self.aim_chief_continuation(spec, w)
        };
        if let Some(c) = shift {
            ex.iter_mut().for_each(|v| *v += c[0]);
            ey.iter_mut().for_each(|v| *v += c[1]);
        }
        let sh = shift.unwrap_or([0.0, 0.0]);
        // 絞りの円の格子の光線の解から q → v を多項式で当てはめ、初期値と固定の逆ヤコビアンに使う（[`Self::aim_fit`]。
        // 束によらず同じ）。本数が多い束ははじめから、少ない束は近軸の初期値で解けなかった光線だけ
        let seeds_cell = std::cell::OnceCell::new();
        let seeds = || -> Option<Arc<AimSeeds>> {
            seeds_cell
                .get_or_init(|| use_fit.then(|| self.aim_seeds(spec, w)))
                .clone()
        };
        let from_fit = |f: &AimFit, i: usize| -> Option<AimStart> {
            let q = [px[i], py[i]];
            if !AimFit::covers(q) {
                return None;
            }
            let (v, d) = f.eval(q);
            let m = [d[0] / rx, d[1] / ry, d[2] / rx, d[3] / ry];
            v.iter()
                .chain(&m)
                .all(|x| x.is_finite())
                .then(|| AimStart::new(tgt(q), v, Some(m), [ex[i], ey[i]]))
        };
        let first = if n >= AIM_FIT_MIN { seeds() } else { None };
        let init = |i: usize| {
            first
                .as_ref()
                .and_then(|s| s.fit.as_ref())
                .and_then(|f| from_fit(f, i))
                .unwrap_or_else(|| {
                    let v0 = [ex[i], ey[i]];
                    AimStart::new(tgt([px[i], py[i]]), v0, None, v0)
                })
        };
        let mut out = solve(n, &init);
        // 解けなかった光線は、細かい格子の解けた光線のうち DENSE_REACH 区間以内で最も近いものを初期値に
        // ニュートン法で解き直す（束によらない初期値。瞳の帯だけの束などで、束の中に解けた隣が無い光線）
        if how == AimUse::Dense && out.iter().any(|o| o.1 || o.2) {
            let sd = seeds();
            if let Some(d) = sd.as_deref().and_then(|sd| self.aim_dense(spec, w, sd)) {
                let hd = 2.0 / (DENSE_GRID - 1) as f64;
                let redo: Vec<(usize, [f64; 2])> = (0..n)
                    .filter(|&i| out[i].1 || out[i].2)
                    .filter_map(|i| {
                        d.grid
                            .nearest(&d.qs, [px[i], py[i]], None)
                            .filter(|&(_, dd)| dd <= DENSE_REACH * hd)
                            .map(|(k, _)| (i, d.vs[k]))
                    })
                    .collect();
                let re = solve(redo.len(), &|k| {
                    let (i, v) = redo[k];
                    AimStart::new(tgt([px[i], py[i]]), v, None, v)
                });
                for (&(i, _), r) in redo.iter().zip(re) {
                    if !r.1 && !r.2 {
                        out[i] = r;
                    }
                }
            }
        }
        // 近軸の初期値で解けなかった光線は、当てはめの初期値から解き直す
        if n < AIM_FIT_MIN && out.iter().any(|o| o.1 || o.2) {
            if let Some(f) = seeds().as_ref().and_then(|s| s.fit.as_ref()) {
                let redo: Vec<(usize, AimStart)> = (0..n)
                    .filter(|&i| out[i].1 || out[i].2)
                    .filter_map(|i| from_fit(f, i).map(|a| (i, a)))
                    .collect();
                let re = solve(redo.len(), &|k| redo[k].1);
                for (&(i, _), r) in redo.iter().zip(re) {
                    if !r.1 && !r.2 {
                        out[i] = r;
                    }
                }
            }
        }
        // 解けなかった光線（絞りまで届かなかったものも）は、解けた光線のうち瞳座標の最も近いものから、目標を少しずつ
        // 動かす継続法で解き直す（近軸の初期値の光線が頂点面に平行になる折り曲げの系など）。継続法は 1 本で数百〜数千回の
        // 追跡になるので、解けた領域の縁に隣り合う光線（最も近い解けた光線が、どちらかの光線の最近接の光線の間隔の 1.5 倍
        // 以内）だけを解き直し、解けた光線を足して縁を広げる。縁に届かない光線（瞳の外の届かない領域の奥）は解き直さずに
        // 失敗とする（以前は全部を解き直し、届かない光線 1 本に約 7 ms かかった）
        let mut bad: Vec<usize> = (0..n).filter(|&i| out[i].1 || out[i].2).collect();
        let mut good: Vec<usize> = (0..n).filter(|&i| !out[i].1 && !out[i].2).collect();
        // 1 本も解けなかった（1 本だけ・数本だけを追うときに多い）: 隣の解けた光線が無いので、主光線（瞳の中心）を解いて
        // そこから継続法で解き直す。超広角の系では、近軸の初期値から始めると絞りまで届かない縁の光線が、まとめて追えば
        // 隣から解けるのに、1 本で追うと解けずに止まっていた（相対照度の縁の光線）
        // 本数の多い束（瞳の格子など）で 1 本も解けないときはしない（届かない視野の数十万本を 1 本ずつ継続法で
        // 解き直すと数分かかる。束の光線は隣どうしで解けるので、1 本も解けないのは届かない視野）
        if good.is_empty() && !bad.is_empty() && n <= LONE_MAX {
            let c0 = tgt([0.0, 0.0]);
            let [chief] = solve(1, &|_| AimStart::new(c0, sh, None, sh))[..] else {
                unreachable!()
            };
            if !chief.1 && !chief.2 {
                let redo =
                    |&i: &usize| self.aim_follow(spec, w, chief.0, c0, tgt([px[i], py[i]]), 1.0);
                let re: Vec<Option<[f64; 2]>> = if bad.len() > 1 && !crate::par::sequential() {
                    bad.par_iter().with_min_len(1).map(scoped(redo)).collect()
                } else {
                    bad.iter().map(redo).collect()
                };
                for (&i, r) in bad.iter().zip(re) {
                    if let Some(v) = r {
                        out[i] = (v, false, false);
                        good.push(i);
                    }
                }
                bad.retain(|&i| out[i].1 || out[i].2);
            }
        }
        // 解けなかった光線（絞りまで届かなかったものも）は、解けた光線から縁を広げて解き直す（下の説明）。縁を広げても
        // 届かない光線が残る束（瞳の一部だけの束で、近軸・当てはめの初期値から解ける所を含まない・離れている）は、絞りの
        // 円の格子の解けた光線（[`Self::aim_seeds`]、束によらない）のうち最も近いものから継続法で解き、そこからまた縁を
        // 広げる。種から解く光線は、種に近いものから束ごとに SEED_TRIES 本まで（瞳の外を狙う光線は種から解かない。
        // 届かないことが多く、継続法は 1 本で数百〜数千回の追跡）
        // 種から 1 本解く: 候補（解けなかった光線のうち alive のもの）を、最も近い格子の解けた点までの距離の順に、left 本
        // まで試す。順は初めに呼んだときの候補 cands で 1 度だけ決める（種は束によらず決まっていて、あとの候補はその部分
        // 集合なので、毎回並べ直しても同じ順。以前は縁が尽きるたびに種の格子を作り直して全部の候補の最近接を引き、
        // 並べ直していて、焦点の掃引のエイミングの半分近くの時間だった）
        let seed_order = std::cell::OnceCell::new();
        // 束の中で、継続法が失敗した種（同じ種の隣の候補はたいてい同じ届かない所にあるので、ほかの種の候補へ進む。
        // 以前は枠の全部を 1 つの種のすぐ隣の届かない光線に使い切り、束の光線が 1 本も解けなかった）
        let seed_dead = std::cell::RefCell::new(std::collections::HashSet::new());
        let seed_try = |cands: &mut dyn Iterator<Item = usize>,
                        alive: &dyn Fn(usize) -> bool,
                        left: &mut usize|
         -> Option<(usize, [f64; 2])> {
            if *left == 0 {
                return None;
            }
            let sd = seeds().filter(|s| !s.solved.is_empty())?;
            let order: &Vec<(f64, usize, usize)> = seed_order.get_or_init(|| {
                let mut order: Vec<(f64, usize, usize)> = cands
                    .filter(|&i| AimFit::covers([px[i], py[i]]))
                    .filter_map(|i| {
                        sd.grid
                            .nearest(&sd.qs, [px[i], py[i]], None)
                            .map(|(k, d)| (d, i, k))
                    })
                    .collect();
                order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                order
            });
            for &(_, i, k) in order {
                if !alive(i) || seed_dead.borrow().contains(&k) {
                    continue;
                }
                if *left == 0 {
                    break;
                }
                // 前に種から解けなかった光線は追い直さない（焦点の掃引などで同じ束を何度も追う）。枠は追ったときと同じに
                // 減らす（減らさずに飛ばすと、前に何を追ったかで次の候補まで進み、通る光線が変わる）
                *left -= 1;
                let key = ((aim_key(spec), w), px[i].to_bits(), py[i].to_bits());
                if self.cache.aim_seed_fail.lock_ok().contains(&key) {
                    seed_dead.borrow_mut().insert(k);
                    continue;
                }
                let (p, v) = sd.solved[k];
                match self.aim_follow_to(
                    spec,
                    w,
                    v,
                    tgt(p),
                    tgt([px[i], py[i]]),
                    1.0 / 8.0,
                    SEED_DT_MIN,
                ) {
                    Some(r) => return Some((i, r)),
                    None => {
                        self.cache.aim_seed_fail.lock_ok().insert(key);
                        seed_dead.borrow_mut().insert(k);
                    }
                }
            }
            None
        };
        let mut seed_left = SEED_TRIES;
        // 1 本も解けていない束は、種から 1 本解けたときだけ下の縁の解き直しをする（届かない視野・瞳の外の束で、
        // 光線ごとの最近接の距離を求めない）
        if good.is_empty() && !bad.is_empty() {
            if let Some((i, r)) = seed_try(&mut bad.iter().copied(), &|_| true, &mut seed_left) {
                out[i] = (r, false, false);
                good.push(i);
                bad.retain(|&j| j != i);
            }
        }
        if !bad.is_empty() && !good.is_empty() {
            let pts: Vec<[f64; 2]> = (0..n).map(|i| [px[i], py[i]]).collect();
            let all = NearGrid::new(&pts, &(0..n).collect::<Vec<_>>());
            // 光線ごとの最近接の（別の）光線までの距離（解けた・解けなかった光線とも。1 本だけなら 0）
            let gap_one = |i: usize| {
                all.nearest_beyond(&pts, pts[i], Some(i), DUP_GAP)
                    .map_or(0.0, |x| x.1)
            };
            let gap: Vec<f64> = if n >= PAR_MIN_RAYS && !crate::par::sequential() {
                (0..n)
                    .into_par_iter()
                    .with_min_len(PAR_CHUNK)
                    .map(scoped(gap_one))
                    .collect()
            } else {
                (0..n).map(gap_one).collect()
            };
            // 解けなかった光線 i ごとの、縁として隣り合う（距離が 1.5 · max(i の間隔, j の間隔) 以内の）解けた光線 j の
            // うち最も近いもの（同じ距離なら番号の小さい方）。初めは全部の解けた光線から、あとは新しく解けた光線だけで
            // 更新する。探す半径は点ごとの間隔で決める（点の間隔は場所で桁で違う: けられの縁の細かい点と粗い補間の格子の
            // 点。以前は全体の最大の間隔で探し、1 回に数千点を見て、W2 の PSF で数億回になっていた）
            let mut cur: Vec<Option<(usize, f64)>> = vec![None; n];
            {
                let near0 = GapGrids::new(&pts, &good, &gap);
                let first = |i: usize| near0.nearest_reach(&pts, &gap, pts[i], gap[i]);
                let c0: Vec<Option<(usize, f64)>> =
                    if bad.len() >= PAR_MIN_RAYS && !crate::par::sequential() {
                        bad.par_iter()
                            .copied()
                            .with_min_len(PAR_CHUNK)
                            .map(scoped(first))
                            .collect()
                    } else {
                        bad.iter().map(|&i| first(i)).collect()
                    };
                for (&i, c) in bad.iter().zip(c0) {
                    cur[i] = c;
                }
            }
            // 0: まだ試していない解けなかった光線、1: 解けた、2: 縁として解き直して失敗した（もう試さない）
            let mut state = vec![1u8; n];
            for &i in &bad {
                state[i] = 0;
            }
            let bad_grid = GapGrids::new(&pts, &bad, &gap);
            // 縁として失敗した光線の、そのときの隣までの距離（隣が半分より近くなったらニュートン法だけで試し直す）
            let mut tried = vec![f64::INFINITY; n];
            let mut cand = bad;
            loop {
                let front: Vec<(usize, usize)> = cand
                    .iter()
                    .filter_map(|&i| match cur[i] {
                        Some((j, _)) if state[i] == 0 => Some((i, j)),
                        Some((j, d)) if state[i] == 2 && d < 0.5 * tried[i] => Some((i, j)),
                        _ => None,
                    })
                    .collect();
                // まず隣の解を初期値にニュートン法で（まとめて追う。隣は最近接の光線の間隔の 1.5 倍以内なので、
                // ほとんどはこれで解ける）。解けなければ隣から目標を少しずつ動かす継続法で
                let quick = solve(front.len(), &|k| {
                    let (i, j) = front[k];
                    AimStart::new(tgt(pts[i]), out[j].0, None, out[j].0)
                });
                let redo = |k: usize| -> Option<[f64; 2]> {
                    let (i, j) = front[k];
                    let (v, f, miss) = quick[k];
                    if !f && !miss {
                        return Some(v);
                    }
                    if state[i] == 2 {
                        return None;
                    }
                    self.aim_follow_to(
                        spec,
                        w,
                        out[j].0,
                        tgt([px[j], py[j]]),
                        tgt([px[i], py[i]]),
                        1.0 / 8.0,
                        FRONT_DT_MIN,
                    )
                };
                // 光線ごとに独立なので結果はスレッド数によらず同じビット
                let re: Vec<Option<[f64; 2]>> = if front.len() > 1 && !crate::par::sequential() {
                    (0..front.len())
                        .into_par_iter()
                        .with_min_len(1)
                        .map(scoped(redo))
                        .collect()
                } else {
                    (0..front.len()).map(redo).collect()
                };
                let mut new = Vec::new();
                for (&(i, _), r) in front.iter().zip(re) {
                    // 失敗した縁の光線は、隣が半分より近くなるまで試さない（次の縁は新しく解けた光線の隣）
                    state[i] = 2;
                    tried[i] = cur[i].map_or(f64::INFINITY, |c| c.1);
                    if let Some(v) = r {
                        out[i] = (v, false, false);
                        state[i] = 1;
                        new.push(i);
                    }
                }
                if new.is_empty() {
                    // 縁が尽きた: 種から 1 本解く
                    match seed_try(
                        &mut (0..n).filter(|&i| state[i] == 0),
                        &|i| state[i] == 0,
                        &mut seed_left,
                    ) {
                        Some((i, r)) => {
                            out[i] = (r, false, false);
                            state[i] = 1;
                            new.push(i);
                        }
                        None => break,
                    }
                }
                // 新しく解けた光線と縁として隣り合う、まだ試していない光線の最近接を更新し、次の縁の候補にする
                let mut next = Vec::new();
                for &g in &new {
                    bad_grid.within_reach(&pts, &gap, pts[g], gap[g], |i, d| {
                        if state[i] == 1 {
                            return;
                        }
                        let better = match cur[i] {
                            None => true,
                            Some((bj, bd)) => d < bd || (d == bd && g < bj),
                        };
                        if better {
                            cur[i] = Some((g, d));
                        }
                        next.push(i);
                    });
                }
                next.sort_unstable();
                next.dedup();
                cand = next;
            }
        }
        for (i, (v, f, _)) in out.into_iter().enumerate() {
            fail[i] = f;
            (ex[i], ey[i]) = if f { (0.0, 0.0) } else { (v[0], v[1]) };
        }
    }

    /// 物体 spec の、絞り面の局所座標の点 t を通る光線の入射瞳の座標を、近くの光線（物体 from・入射瞳の座標 v0。
    /// 隣の視野・瞳の点）から、差分のヤコビアンのニュートン法で解く（収束の幅は [`Self::aim`] と同じ。主光線の
    /// 継続法・解き直しはしない）。初期値は、近くの光線が面 1 の頂点の面（物体の座標系の z = 0）を通る点を、spec の
    /// 向きで通る光線（入射瞳の座標をそのままにして物体だけを変えると、超広角の系では光線の通る所が大きく動き、
    /// 届く範囲の縁の光線は届かなくなる）。それで解けなければ v0 から。解けなければ None
    pub(super) fn aim_near(
        &self,
        from: ObjSpec,
        v0: [f64; 2],
        spec: ObjSpec,
        t: [f64; 2],
        w: usize,
        jac: Option<[f64; 4]>,
    ) -> Option<([f64; 2], [f64; 4])> {
        let (rx, ry) = self.stop_radius();
        let plan = batch::Plan::new(self, self.frames(), w, self.stop(), false);
        let rmax = aim_scale([0.0; 2], (rx, ry), self.aim_len());
        let h = AIM_STEP * v0[0].abs().max(v0[1].abs()).max(1.0);
        let geom = StartGeom::new(self, spec);
        let v1 = if from == spec {
            v0
        } else {
            // 近くの光線の z = 0 の点 c（物体の座標系）
            let (p0, k0) = StartGeom::new(self, from).ray(v0[0], v0[1]);
            let (q, kk) = (mtv(&geom.r0, sub(p0, geom.o1)), mtv(&geom.r0, k0));
            let c = add(q, scale(kk, -q[2] / kk[2]));
            // spec の向き（物体の座標系）で c を通る光線の、入射瞳の面 z の点
            let d = match geom.kind {
                super::launch::StartKind::Dir(d) => mtv(&geom.r0, d),
                super::launch::StartKind::Point(o) => sub(c, mtv(&geom.r0, sub(o, geom.o1))),
            };
            let e = add(c, scale(d, (geom.z - c[2]) / d[2]));
            if e[0].is_finite() && e[1].is_finite() {
                [e[0], e[1]]
            } else {
                v0
            }
        };
        let at_stop = |v: [f64; 2]| -> [f64; 2] {
            let (p, k) = geom.ray(v[0], v[1]);
            let r = batch::trace_one_plain(&plan, p, k);
            if r.status.surf().is_some() {
                return [f64::NAN; 2];
            }
            [r.xyz[0], r.xyz[1]]
        };
        let tol = AIM_TOL * rmax;
        let fail_tol = AIM_FAIL * rmax;
        // 1 歩が絞りまで届かなければ歩幅を半分に（届く範囲の縁の近くの光線）。反復は NEAR_ROUND 回ずつ区切り、
        // 区切りで残差が半分に縮んでいなければ止める（そのとき残差が fail_tol 以内なら届いたものとする。残差が丸めの
        // 大きさで止まって tol に届かない光線（超広角の系の縁の近く）を上限の 40 回まで回し、1 本に 100 回以上
        // 追跡していた）。近くの光線から始めるので、区切り 3 つ（12 回）で解けなければ届かないとし、歩幅も 1/1024
        // までしか縮めない（呼ぶ側が近くの光線との間を刻んで解き直す。届かない光線が呼び出しの大半だった）
        const NEAR_ROUND: usize = 4;
        const NEAR_ROUNDS: usize = 3;
        const NEAR_LINE_MIN: f64 = 1.0 / 1024.0;
        let nw = newton2::Newton2 {
            tol,
            max_it: NEAR_ROUND,
            diff: newton2::Diff::fwd(h),
            line: newton2::Line::FiniteGrow { min: NEAR_LINE_MIN },
        };
        let solve = |v: [f64; 2], j: [f64; 4]| -> Option<([f64; 2], [f64; 4])> {
            let (mut v, mut j, mut ne) = (v, j, f64::INFINITY);
            for _ in 0..NEAR_ROUNDS {
                let a = nw.solve(at_stop, v, t);
                if a.jac.iter().all(|x| x.is_finite()) {
                    j = a.jac;
                }
                let e = a.err();
                if a.ok() {
                    return Some((a.v, j));
                }
                if !(e <= 0.5 * ne) || !matches!(a.end, newton2::End::MaxIter) {
                    let best = if e <= ne { a.v } else { v };
                    return (e.min(ne) <= fail_tol).then_some((best, j));
                }
                (v, ne) = (a.v, e);
            }
            (ne <= fail_tol).then_some((v, j))
        };
        // 近くの光線のヤコビアン jac があれば、それを固定した反復（1 回 1 本の追跡）で。残差が半分に縮まなければ
        // 差分のヤコビアンのニュートン法（1 回 3 本）に切り替える（近くの光線を 1 本ずつ続けて追う解析では、たいてい
        // 1〜2 回で収束する）
        // 固定の反復で残差の最も小さかった点（v1 より小さくなったものだけ）
        let mut best: Option<([f64; 2], f64)> = None;
        if let Some(j) = jac.filter(|j| j.iter().all(|x| x.is_finite())) {
            let mut v = v1;
            let mut q = at_stop(v);
            let mut ne = f64::INFINITY;
            for k in 0..8 {
                let e = [q[0] - t[0], q[1] - t[1]];
                let n = e[0].abs().max(e[1].abs());
                if n <= tol {
                    return Some((v, j));
                }
                if !(n <= 0.5 * ne) {
                    break;
                }
                if k > 0 {
                    best = Some((v, n));
                }
                ne = n;
                let d = solve2(j, e);
                v = [v[0] - d[0], v[1] - d[1]];
                q = at_stop(v);
            }
            // 縮まなくなった所の残差が丸めの大きさなら届いたものとする
            if let Some((vb, _)) = best.filter(|b| b.1 <= fail_tol) {
                return Some((vb, j));
            }
        }
        let j0 = jac.unwrap_or([f64::NAN; 4]);
        // 解けなければ v0 から（固定の反復の点と v1 の両方からは解き直さない: 届かない光線に 3 回分かけていた）
        let start = best.map_or(v1, |b| b.0);
        solve(start, j0).or_else(|| if v1 != v0 { solve(v0, j0) } else { None })
    }

    /// 主光線（絞りの中心を通る光線）の入射瞳の座標を、物体（視野の角度・物点）を軸上から少しずつ動かす継続法で解く。
    /// 近軸の入射瞳から始めると絞りに届かない超広角の系の光線エイミングの初期値に使う。解けなければ None
    pub(super) fn aim_chief_continuation(&self, spec: ObjSpec, w: usize) -> Option<[f64; 2]> {
        let s = self.stop();
        let fr = self.frames();
        let plan = batch::Plan::new(self, fr, w, s, false);
        let (o1, r0) = (fr.obj.o, fr.obj.r);
        // 無限遠物体の未知数は、面 1 の原点を通り光線に垂直な面の上の位置（入射瞳の面の座標は視野 90° で決まらなく
        // なるので、90° を超える視野へもたどれるように）。光線はその面から十分前に戻した点から出し、各面まで光線の
        // 向きに進む（逆向きに進んで交わる解を採らない）ものだけを認める
        let n_path = match spec {
            ObjSpec::Dir(d) if d[0] != 0.0 || d[1] != 0.0 => {
                let ph = d[1].atan2(d[0]);
                [-ph.sin(), ph.cos(), 0.0]
            }
            _ => [1.0, 0.0, 0.0],
        };
        let basis = |d: V3| -> (V3, V3) {
            let u1 = normalize(sub(n_path, scale(d, dot(n_path, d))));
            (u1, cross(d, u1))
        };
        let back = 1e3
            + (1..self.image())
                .map(|j| self.surfaces[j].t.abs())
                .filter(|t| t.is_finite())
                .sum::<f64>();
        let nrec = (1..=s).filter(|&j| !self.surfaces[j].ignore).count();
        let at = |sp: ObjSpec, v: [f64; 2]| -> [f64; 2] {
            let (p, k) = match sp {
                ObjSpec::Dir(d) => {
                    let (u1, u2) = basis(d);
                    let q = add(scale(u1, v[0]), scale(u2, v[1]));
                    (add(o1, mv(&r0, sub(q, scale(d, back)))), mv(&r0, d))
                }
                ObjSpec::Point(_) => self.start_ray(sp, v[0], v[1]),
            };
            let mut rec = vec![trace::RecEntry::NAN; nrec];
            let r = batch::trace_one(&plan, p, k, Some(&mut rec[..]));
            if r.status.surf().is_some() {
                return [f64::NAN; 2];
            }
            // 光路長が面ごとに減らない（光線の向きに進む）
            let mut prev: f64 = 0.0;
            for e in &rec {
                if e.opl < prev - 1e-9 * prev.abs().max(1.0) {
                    return [f64::NAN; 2];
                }
                prev = e.opl;
            }
            [r.xyz[0], r.xyz[1]]
        };
        let (rx, ry) = self.stop_radius();
        let nw = newton2::Newton2 {
            tol: AIM_TOL * aim_scale([0.0; 2], (rx, ry), self.aim_len()),
            max_it: 60,
            diff: newton2::Diff::fwd(AIM_STEP * (self.paraxial().epd / 2.0).max(1.0)),
            // 光線が面から外れたら刻みを半分に
            line: newton2::Line::Finite { min: AIM_LINE_MIN },
        };
        let newton = |sp: ObjSpec, v: [f64; 2]| -> Option<[f64; 2]> {
            let s = nw.solve(|v| at(sp, v), v, [0.0; 2]);
            s.ok().then_some(s.v)
        };
        // 軸上（主光線は入射瞳の中心）から物体を動かす
        let step = |t: f64| -> ObjSpec {
            match spec {
                ObjSpec::Dir(d) => {
                    let th = d[2].clamp(-1.0, 1.0).acos() * t;
                    let ph = d[1].atan2(d[0]);
                    ObjSpec::Dir([th.sin() * ph.cos(), th.sin() * ph.sin(), th.cos()])
                }
                ObjSpec::Point(p) => ObjSpec::Point([p[0] * t, p[1] * t]),
            }
        };
        // 走査の範囲: 面 1 から絞りまでの面の半径の最大の 2 倍（なければ全長）
        let span = (1..=s)
            .map(|j| self.surfaces[j].semi)
            .filter(|v| v.is_finite())
            .fold(0.0f64, f64::max)
            .max(1.0)
            * 2.0;
        let scan = |sp: ObjSpec| -> Option<[f64; 2]> {
            let m = 400;
            let mut best: Option<(f64, [f64; 2])> = None;
            for i in 0..=m {
                let v = [0.0, -span + 2.0 * span * i as f64 / m as f64];
                let q = at(sp, v);
                let e = q[0].hypot(q[1]);
                if e.is_finite() && best.is_none_or(|b| e < b.0) {
                    best = Some((e, v));
                }
            }
            newton(sp, best?.1)
        };
        let mut v = [0.0, 0.0];
        let mut t: f64 = 0.0;
        let mut dt: f64 = 1.0 / 16.0;
        while t < 1.0 {
            let tn = (t + dt).min(1.0);
            match newton(step(tn), v) {
                Some(vn) => {
                    v = vn;
                    t = tn;
                    dt = (dt * 1.5).min(0.25);
                }
                None => {
                    dt *= 0.5;
                    if dt < 1e-4 {
                        // 解の枝が途切れた（視野 90° を越えると、光線が面 1 に当たる所が飛ぶ）: 少し先の視野で、
                        // 継続法の面の中の直線（v1 = 0）を走査して初期値を探し直す
                        let tn = (t + 1.0 / 64.0).min(1.0);
                        v = scan(step(tn))?;
                        t = tn;
                        dt = 1.0 / 64.0;
                    }
                }
            }
        }
        match spec {
            // 入射瞳の面（物体の座標系の z = 近軸の入射瞳の位置）での座標に直す
            ObjSpec::Dir(d) => {
                let (u1, u2) = basis(d);
                let q = add(scale(u1, v[0]), scale(u2, v[1]));
                let zp = self.paraxial().enpp.min(ENPP_MAX);
                let t = (zp - q[2]) / d[2];
                let e = [q[0] + t * d[0], q[1] + t * d[1]];
                (e[0].is_finite() && e[1].is_finite()).then_some(e)
            }
            ObjSpec::Point(_) => Some(v),
        }
    }

    /// 入射瞳の座標 v0 で絞りの点 t0 を通る光線から、目標を t1 まで少しずつ動かして（継続法、各点はニュートン法）
    /// t1 を通る光線の入射瞳の座標を解く。dt0 は初めの刻み（t0 から t1 までを 1 として。解けなければ半分にする）。解けなければ None
    pub(super) fn aim_follow(
        &self,
        spec: ObjSpec,
        w: usize,
        v0: [f64; 2],
        t0: [f64; 2],
        t1: [f64; 2],
        dt0: f64,
    ) -> Option<[f64; 2]> {
        self.aim_follow_to(spec, w, v0, t0, t1, dt0, 1e-4)
    }

    /// [`Self::aim_follow`] の刻みの下限 dt_min を決めるもの（刻みがそれより小さくなれば諦める）
    #[allow(clippy::too_many_arguments)]
    fn aim_follow_to(
        &self,
        spec: ObjSpec,
        w: usize,
        v0: [f64; 2],
        t0: [f64; 2],
        t1: [f64; 2],
        dt0: f64,
        dt_min: f64,
    ) -> Option<[f64; 2]> {
        let s = self.stop();
        let fr = self.frames();
        let plan = batch::Plan::new(self, fr, w, s, false);
        let at = |v: [f64; 2], tg: [f64; 2]| -> [f64; 2] {
            let (p, k) = self.start_ray(spec, v[0], v[1]);
            let r = batch::trace_one_plain(&plan, p, k);
            if r.status.surf().is_some() {
                return [f64::NAN; 2];
            }
            [r.xyz[0] - tg[0], r.xyz[1] - tg[1]]
        };
        let (rx, ry) = self.stop_radius();
        let nw = newton2::Newton2 {
            tol: AIM_TOL * aim_scale([0.0; 2], (rx, ry), self.aim_len()),
            max_it: 60,
            diff: newton2::Diff::fwd(AIM_STEP * (self.paraxial().epd / 2.0).abs().max(1.0)),
            line: newton2::Line::Finite { min: AIM_LINE_MIN },
        };
        let newton = |v: [f64; 2], tg: [f64; 2]| -> Option<[f64; 2]> {
            let s = nw.solve(|v| at(v, tg), v, [0.0; 2]);
            s.ok().then_some(s.v)
        };
        let mut v = v0;
        let mut t: f64 = 0.0;
        let mut dt: f64 = dt0;
        while t < 1.0 {
            let tn = (t + dt).min(1.0);
            let tg = [t0[0] + tn * (t1[0] - t0[0]), t0[1] + tn * (t1[1] - t0[1])];
            match newton(v, tg) {
                Some(vn) => {
                    v = vn;
                    t = tn;
                    dt = (dt * 1.5).min(0.25);
                }
                None => {
                    dt *= 0.5;
                    if dt < dt_min {
                        return None;
                    }
                }
            }
        }
        Some(v)
    }
}
