//! 光線エイミング（絞りへの狙い・実光線エイミング・主光線の継続法）

use super::*;
use crate::aim::{Branch, Follow, Origin, NEAR};
use crate::newton2::{self, Line};
use crate::tol::{aim_scale, AIM_FAIL, AIM_LINE_MIN, AIM_STEP, AIM_TOL};

/// 1 本も解けなかった束を主光線から継続法で解き直す本数の上限（[`System::aim`]。1 本・数本だけを追う光線のため）
const LONE_MAX: usize = 16;
/// 縁を広げても解けない光線が残る束で、絞りの円の格子の解から継続法で解く光線の本数の上限（束ごと）
const SEED_TRIES: usize = 32;
/// 縁を広げるときの光線の間隔に数えない近さ（正規化した瞳座標。ずらした線の点などで丸めの差だけ違う同じ点が
/// 束に入ると、最近接の間隔がほぼ 0 になり、隣り合う光線が見つからずに縁が広がらなかった）
const DUP_GAP: f64 = 1e-9;
/// 解けなかった光線の初期値に使う、瞳の細かい正方格子の一辺の点数（[`System::aim_dense`]）
const DENSE_GRID: usize = 49;
/// 細かい格子の解けた点を初期値に使う距離の上限（格子の間隔に対して）
const DENSE_REACH: f64 = 1.5;
/// 細かい格子で、縁を広げる前に解く点: 解けた絞りの円の格子の点が、解けなかった点までの距離のこの倍より近い
const LIT: f64 = 0.5;
/// 細かい格子の解けた点がこの距離の中に無い光線は、光の届かない所にあるとみなして、それ以上解き直さない（格子の間隔に
/// 対して。全反射の縁の近くでは、格子の点が解けていない所にも、少し先まで届く光線がある）
const DARK: f64 = 3.0;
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
    /// 解けなかった格子の点の q と、最近傍を引く木
    dark: (Vec<[f64; 2]>, NearGrid),
    /// 細かい格子の解（[`System::aim_dense`]。初めに要ったときに作る。系のしまい場所と一緒に消える）
    dense: std::sync::OnceLock<Option<AimDense>>,
}

impl AimSeeds {
    /// 格子の点の一部だけが解けたか（絞りの一部に光が届かない）
    fn partial(&self) -> bool {
        !self.solved.is_empty() && !self.dark.0.is_empty()
    }

    /// 点 q の最も近い格子の点が解けているか。解けた光線は瞳の中心の枝にあるので、その間の当てはめの値も同じ枝にあると
    /// みなす。解けない点の側では、当てはめは外挿でどこへ行くか分からない
    fn inside(&self, q: [f64; 2]) -> bool {
        self.nearer(q, 1.0)
    }

    /// 点 q の最も近い解けた格子の点が、最も近い解けなかった点までの距離の k 倍より近くにあるか
    fn nearer(&self, q: [f64; 2], k: f64) -> bool {
        let (dq, dark) = &self.dark;
        dq.is_empty()
            || match (
                self.grid.nearest(&self.qs, q, None),
                dark.nearest(dq, q, None),
            ) {
                (Some(a), Some(b)) => a.1 < k * b.1,
                (a, _) => a.is_some(),
            }
    }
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

/// 絞りの中心に光が届かない視野で、中心の代わりに基準にする光線を探す絞りの点: 視野の向きに沿って半径を刻む数と、
/// 斜めの向き（視野の向きから 45° ごと）の半径
const PIVOT_RADII: usize = 8;
const PIVOT_OBLIQUE: [f64; 2] = [0.5, 0.9];
/// 基準の光線を探す視野の継続法の刻みの下限（届かない点に長くかけない）
const PIVOT_DT_MIN: f64 = 1.0 / 256.0;
/// 1 本も解けなかった束で、基準の光線から継続法で解いてみる光線の本数の上限（基準の点に近い順）
const PIVOT_TRIES: usize = 32;

/// 絞りの中心に光が届かない視野の、基準の光線: 入射瞳の座標 v と、それが通る絞りの点 q（[`System::aim_pivot`]）
#[derive(Clone, Copy, Debug)]
pub(super) struct Pivot {
    v: [f64; 2],
    q: [f64; 2],
}

/// 当てはめのしまい場所の鍵（物体の向き・点のビット）
fn aim_key(spec: ObjSpec) -> [u64; 3] {
    match spec {
        ObjSpec::Dir(d) => d.map(f64::to_bits),
        ObjSpec::Point(p) => [p[0].to_bits(), p[1].to_bits(), u64::MAX],
    }
}

/// 物体 spec と同じ種類の、軸上の物点
fn on_axis(spec: ObjSpec) -> ObjSpec {
    match spec {
        ObjSpec::Dir(_) => ObjSpec::Dir([0.0, 0.0, 1.0]),
        ObjSpec::Point(_) => ObjSpec::Point([0.0; 2]),
    }
}

/// 光線の記録 rec（追う面ごと）で、光路長が面ごとに減らないか（光線の向きに進む）。光線の向きを変えない面 straight
/// （座標ブレーク・ダミー面、[`batch::Plan::straight`]）は見ない: 平面なので、隣の面のサグの深い所では、正しい光線でも
/// 行って戻る
fn runs_forward(rec: &[trace::RecEntry], straight: impl Iterator<Item = bool>) -> bool {
    let mut prev: f64 = 0.0;
    for (e, _) in rec.iter().zip(straight).filter(|x| !x.1) {
        if e.opl < prev - 1e-9 * prev.abs().max(1.0) {
            return false;
        }
        prev = e.opl;
    }
    true
}

impl System {
    /// 光線の狙いで光線がたどる長さの目安 [mm]（[`crate::tol::aim_scale`] の丸めの下限）: 物体面（有限のとき）から
    /// 絞りまでの厚さの大きさの和と、その間の面の半径の最大
    pub(super) fn aim_len(&self) -> f64 {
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
        if let Some(g) = &self.aim_by {
            return g.aim_stop(spec, x, y, w);
        }
        let s = self.stop();
        let fr = self.frames();
        let plan = batch::Plan::new(self, fr, w, s, false);
        let r0 = fr.obj.r;
        let geom = StartGeom::with(self, spec, true);
        let start_of = |spec: ObjSpec, geom: &StartGeom, v: [f64; 2]| -> (V3, V3) {
            match spec {
                ObjSpec::Dir(_) => geom.ray(v[0], v[1]),
                ObjSpec::Point(pt) => {
                    let f0 = fr.surf[0].expect("有限物体の座標系");
                    let p = add(f0.o, mv(&f0.r, [pt[0], pt[1], 0.0]));
                    (p, normalize(mv(&r0, [v[0], v[1], 1.0])))
                }
            }
        };
        let start = |v: [f64; 2]| start_of(spec, &geom, v);
        let hit = |(p, k): (V3, V3)| -> [f64; 2] {
            let r = batch::trace_one_plain(&plan, p, k);
            if r.status.surf().is_some() {
                return [f64::NAN; 2];
            }
            [r.xyz[0], r.xyz[1]]
        };
        let at_stop = |v: [f64; 2]| hit(start(v));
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
            line: Line::Full,
        };
        let rs = self.stop_radius();
        let len = self.aim_len();
        let lim = |t: [f64; 2]| AIM_TOL * aim_scale(t, rs, len);
        let slope = |k: V3| {
            let k = mtv(&r0, k);
            [k[0] / k[2], k[1] / k[2]]
        };
        // 絞りの中心を通る光線を解き、その点のヤコビアンで光線ごとの初期値を作る
        let pupil = |spec: ObjSpec| match spec {
            ObjSpec::Dir(_) => [0.0, 0.0],
            ObjSpec::Point(_) => {
                let (_, k) = self.start_ray(spec, 0.0, 0.0);
                slope(k)
            }
        };
        let v0 = pupil(spec);
        let [c] = nw.solve_lanes(
            |v: &[[f64; 2]; 1]| [at_stop(v[0])],
            [v0],
            [[0.0; 2]],
            [lim([0.0; 2])],
        );
        // 解けなければ、瞳座標で追うときの瞳の中心の光線を使う。それも解けなければ、近軸の入射瞳の中心の光線から始める
        let from_pupil = || -> Option<[f64; 2]> {
            let (mut ex, mut ey, mut fail) = ([0.0], [0.0], [false]);
            let o = [0.0];
            self.aim(spec, &o, &o, &mut ex, &mut ey, &mut fail, w);
            let (p, k) = StartGeom::new(self, spec).ray(ex[0], ey[0]);
            let v = match spec {
                ObjSpec::Dir(_) => geom.coords(mtv(&r0, sub(p, fr.obj.o))),
                ObjSpec::Point(_) => slope(k),
            };
            // 絞りまで届かなかった光線は fail にならない
            (!fail[0] && at_stop(v)[0].is_finite()).then_some(v)
        };
        let solved = if c.err() <= AIM_FAIL * aim_scale([0.0; 2], rs, len) {
            Some(c.v)
        } else {
            from_pupil()
        };
        // 絞りの中心に光が届かなければ、届く点の光線を基準にする
        let pivot = match solved {
            Some(_) => None,
            None => self.aim_pivot(spec, w).map(|a| {
                let (p, k) = StartGeom::new(self, spec).ray(a.v[0], a.v[1]);
                let v = match spec {
                    ObjSpec::Dir(_) => geom.coords(mtv(&r0, sub(p, fr.obj.o))),
                    ObjSpec::Point(_) => slope(k),
                };
                (v, a.q)
            }),
        };
        let (vc, qc) = match (solved, pivot) {
            (Some(v), _) => (v, [0.0; 2]),
            (None, Some(a)) => a,
            (None, None) => (v0, at_stop(v0)),
        };
        let jc = jac(vc, at_stop(vc));
        // 瞳の中心に光が届かない視野では、軸上の像の向きで見分ける。近軸の入射瞳の中心の光線（vc）が、初めから折り返しの
        // 向こう側にあることもある
        let upright = || {
            let axis = on_axis(spec);
            let g = StartGeom::with(self, axis, true);
            let va = pupil(axis);
            let q = |v: [f64; 2]| hit(start_of(axis, &g, [va[0] + v[0], va[1] + v[1]]));
            Branch::upright(q, h, geom.mirrored())
        };
        let branch = match Branch::new(at_stop, vc, h) {
            b if b.known() && (solved.is_some() || pivot.is_some() || b.same_side(&upright())) => b,
            _ => upright(),
        };
        let guess = |t: [f64; 2]| -> [f64; 2] {
            let d = solve2(jc, [t[0] - qc[0], t[1] - qc[1]]);
            if d[0].is_finite() && d[1].is_finite() {
                [vc[0] + d[0], vc[1] + d[1]]
            } else {
                vc
            }
        };
        let result = |t: [f64; 2], s: &newton2::Sol| -> ((V3, V3), bool) {
            if !(t[0].is_finite() && t[1].is_finite()) {
                return (start(s.v), true);
            }
            let a = AimSol {
                v: s.v,
                q: [t[0] + s.r[0], t[1] + s.r[1]],
                r: s.r,
                det: s.det,
                steady: s.steady,
                origin: Origin::Unknown,
                from: v0,
            };
            if s.err() <= AIM_FAIL * aim_scale(t, rs, len)
                && branch.holds(|v| v.iter().map(|&v| at_stop(v)).collect(), &a)
            {
                return (start(s.v), false);
            }
            // 中心の光線から目標を少しずつ動かして解き直す
            let v = branch.follow(at_stop, vc, [qc, t], lim(t), 1.0 / 8.0, FRONT_DT_MIN);
            (start(v.unwrap_or(s.v)), v.is_none())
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
            let r = batch::trace_lanes(&plan, &st.map(|s| s.0), &st.map(|s| s.1), None);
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
        let s = self.aim_by.as_deref().unwrap_or(self);
        s.aim_with(spec, px, py, ex, ey, fail, w, AimUse::Dense);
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
        let landed = self.aim_with(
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
            .map(|i| landed[i].then_some([ex[i], ey[i]]))
            .collect();
        let fit = AimFit::new(&pts, &v);
        let solved: Vec<([f64; 2], [f64; 2])> = pts
            .iter()
            .zip(&v)
            .filter_map(|(p, v)| v.map(|v| (*p, v)))
            .collect();
        let qs: Vec<[f64; 2]> = solved.iter().map(|x| x.0).collect();
        let grid = NearGrid::new(&qs, &(0..qs.len()).collect::<Vec<_>>());
        let dq: Vec<[f64; 2]> = pts
            .iter()
            .zip(&v)
            .filter_map(|(p, v)| v.is_none().then_some(*p))
            .collect();
        let dark = NearGrid::new(&dq, &(0..dq.len()).collect::<Vec<_>>());
        let f = Arc::new(AimSeeds {
            dark: (dq, dark),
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
        crate::par::get_or_make(&sd.dense, || {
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
            let landed = self.aim_with(spec, &qx, &qy, &mut ex, &mut ey, &mut fail, w, AimUse::Fit);
            let ok: Vec<usize> = (0..pts.len()).filter(|&i| landed[i]).collect();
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

    /// [`Self::aim`] の本体。how は初期値の使い方。光線ごとの、絞りの目標の点に着いたかを返す（fail は、絞りの手前で止まった
    /// 光線では立てない。追跡が止まった理由を付ける）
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
    ) -> Vec<bool> {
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
        let one = |a: AimStart, line: Line| -> AimSol {
            let [r] = aim_lanes([a], |v: &[[f64; 2]; 1]| [at_stop(v[0])], lim, h, line);
            r
        };
        const L: usize = batch::L;
        let at_stop_l = |v: &[[f64; 2]; L]| -> [[f64; 2]; L] {
            let st = v.map(|v| geom.ray(v[0], v[1]));
            let r = batch::trace_lanes(&plan, &st.map(|s| s.0), &st.map(|s| s.1), None);
            std::array::from_fn(|l| [r[l].xyz[0], r[l].xyz[1]])
        };
        // 座標の並びの絞りの点（まとめて追えるなら L 本ずつ。結果は 1 本ずつと同じビット）
        let at_stop_n = |v: &[[f64; 2]]| -> Vec<[f64; 2]> {
            if plan.is_empty() || !batch::use_for(v.len()) {
                return v.iter().map(|&v| at_stop(v)).collect();
            }
            v.chunks(L)
                .flat_map(|c| {
                    let q = at_stop_l(&std::array::from_fn(|l| c[l.min(c.len() - 1)]));
                    q.into_iter().take(c.len())
                })
                .collect()
        };
        let n = px.len();
        let tgt = |q: [f64; 2]| [q[0] * rx, q[1] * ry];
        // 近軸の入射瞳から始めると光線が絞りまで届かない系（超広角など）: 主光線を視野の継続法で解き、
        // 初期値をその入射瞳上の点だけずらす（届く系はずらさない。結果は今までと同じビット）
        // 90° を超える視野（物体側の後ろから来る光）は、届いても光線を逆向きに進めた別の解のことがあるので必ず継続法で
        // （面に沿う光も同じ）
        let behind = matches!(spec, ObjSpec::Dir(d) if d[2] < 0.0) || super::launch::is_steep(spec);
        // 絞りの円の外に届いたときと、途中で逆向きに進んで届いたときは、でたらめな道で届いただけのことがある（どの光線も
        // そこから解けない）ので、主光線がそこから解けるかを確かめる
        let forward = |v: [f64; 2]| {
            let (p, k) = geom.ray(v[0], v[1]);
            let mut rec = vec![trace::RecEntry::NAN; plan.straight().count()];
            batch::trace_one(&plan, p, k, Some(&mut rec));
            runs_forward(&rec, plan.straight())
        };
        // 軸上の物点の瞳の中心での、絞りの像の向き。瞳の中心が解けない視野で、向こう側の光線を見分ける
        let upright = || {
            let g = StartGeom::new(self, on_axis(spec));
            let q = |v: [f64; 2]| -> [f64; 2] {
                let (p, k) = g.ray(v[0], v[1]);
                let r = batch::trace_one_plain(&plan, p, k);
                [r.xyz[0], r.xyz[1]]
            };
            Branch::upright(q, h, geom.mirrored())
        };
        // 解ければ、その座標（近軸の初期値からずらさずに使えるとき。ずらす量ではなく、枝の基準の点）
        let from_paraxial = || -> Option<[f64; 2]> {
            let q = at_stop([0.0, 0.0]);
            if !(q[0].is_finite() && q[1].is_finite()) {
                return None;
            }
            if (q[0] / rx).hypot(q[1] / ry) <= 1.0 && forward([0.0; 2]) {
                return Some([0.0; 2]);
            }
            // 絞りの中心に光が届かなくなる辺りの視野では、遠いレンズの端の別の光線へ飛んで収束することがある。初めの点と
            // 折り返しを挟まずにつながる解だけを採る（外れれば、下の視野の継続法で解く）
            let c = one(AimStart::new([0.0; 2], [0.0; 2], None, [0.0; 2]), NEAR);
            let solved = !c.failed(fail_tol) && !c.missed() && c.steady;
            let b = solved.then(|| Branch::new(at_stop, c.v, h))?;
            (b.known() && b.same_side(&upright()) && b.beside(at_stop_n, [0.0; 2], c.v))
                .then_some(c.v)
        };
        // 視野の継続法も途切れたとき: 近軸の入射瞳の中心の光線が裏返らずに絞りに届いていれば、そこから絞りの中心まで、
        // 裏返さずにたどる
        let walk = || -> Option<[f64; 2]> {
            let b = Branch::new(at_stop, [0.0; 2], h);
            if behind || !b.known() || !b.same_side(&upright()) {
                return None;
            }
            b.walk(at_stop, lim)
        };
        let center = if behind { None } else { from_paraxial() };
        let shift = if center.is_some() {
            None
        } else {
            self.aim_chief_continuation(spec, w, behind).or_else(walk)
        };
        // 絞りの中心に光が届かない視野: 届く点の光線を、瞳の中心の光線の代わりに基準にする
        let pivot = match shift.or(center) {
            Some(_) => None,
            None => self.aim_pivot(spec, w),
        };
        let shift = shift.or(pivot.map(|a| {
            let r = self.paraxial().epd / 2.0;
            [a.v[0] - a.q[0] / rx * r, a.v[1] - a.q[1] / ry * r]
        }));
        if let Some(c) = shift {
            ex.iter_mut().for_each(|v| *v += c[0]);
            ey.iter_mut().for_each(|v| *v += c[1]);
        }
        let sh = shift.unwrap_or([0.0, 0.0]);
        // 瞳の中心とつながらない別の光線に着いた光線は、解けなかったものとして解き直す
        let branch = (pivot.map(|a| a.v).or(shift).or(center))
            .map(|c| Branch::new(at_stop, c, h))
            .filter(Branch::known)
            .unwrap_or_else(upright);
        // 光線は互いに独立なので、本数が多ければ並列に（組は入力の順に固定、スレッド数によらず同じビット）
        // 光線 i の初期状態 init(i) から解き、(v, 解けなかったか, 絞りに届かなかったか) を返す
        let res = |a: &AimSol| {
            let miss = a.missed();
            let f = a.failed(fail_tol) || !miss && !branch.holds(at_stop_n, a);
            (a.v, f, miss)
        };
        let solve = |n: usize,
                     init: &(dyn Fn(usize) -> AimStart + Sync)|
         -> Vec<([f64; 2], bool, bool)> {
            let par = n >= PAR_MIN_RAYS && !crate::par::sequential();
            if plan.is_empty() || !batch::use_for(n) {
                let f = |i: usize| res(&one(init(i), NEAR));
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
                    aim_lanes(a, at_stop_l, lim, h, NEAR).map(|a| res(&a))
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
        // 光線 idx の継続法（job(k) の光線をたどる）を、まとめて。結果は光線ごとに 1 本ずつと同じビット
        let follow = |idx: &[usize], job: &(dyn Fn(usize) -> Follow + Sync)| {
            // 途中で止まった光線は、絞りまで届かなかったもの
            let end = |r: &trace::RayOut| match r.status.surf() {
                Some(_) => [f64::NAN; 2],
                None => [r.xyz[0], r.xyz[1]],
            };
            let lanes = !plan.is_empty() && batch::use_for(idx.len());
            let grp = |idx: &[usize]| -> Vec<_> {
                let jobs: Vec<Follow> = idx.iter().map(|&k| job(k)).collect();
                if lanes {
                    let q = |v: &[[f64; 2]; L]| {
                        let st = v.map(|v| geom.ray(v[0], v[1]));
                        let r = batch::trace_lanes(&plan, &st.map(|s| s.0), &st.map(|s| s.1), None);
                        std::array::from_fn(|l| end(&r[l]))
                    };
                    branch.follow_many(q, &jobs, lim, 1.0 / 8.0, FRONT_DT_MIN)
                } else {
                    let q = |v: &[[f64; 2]; 1]| {
                        let (p, k) = geom.ray(v[0][0], v[0][1]);
                        [end(&batch::trace_one_plain(&plan, p, k))]
                    };
                    branch.follow_many(q, &jobs, lim, 1.0 / 8.0, FRONT_DT_MIN)
                }
            };
            if idx.len() > L && !crate::par::sequential() {
                let g: Vec<_> = idx.par_chunks(2 * L).map(scoped(grp)).collect();
                g.into_iter().flatten().collect()
            } else {
                grp(idx)
            }
        };
        // 絞りの円の格子の光線の解から q → v を多項式で当てはめ、初期値と固定の逆ヤコビアンに使う（[`Self::aim_fit`]。
        // 束によらず同じ）。本数が多い束ははじめから、少ない束は近軸の初期値で解けなかった光線だけ
        let seeds_cell = std::cell::OnceCell::new();
        let seeds = || -> Option<Arc<AimSeeds>> {
            seeds_cell
                .get_or_init(|| use_fit.then(|| self.aim_seeds(spec, w)))
                .clone()
        };
        let from_fit = |s: &AimSeeds, f: &AimFit, i: usize| -> Option<AimStart> {
            let q = [px[i], py[i]];
            if !AimFit::covers(q) {
                return None;
            }
            let (v, d) = f.eval(q);
            let m = [d[0] / rx, d[1] / ry, d[2] / rx, d[3] / ry];
            v.iter().chain(&m).all(|x| x.is_finite()).then(|| AimStart {
                origin: if s.inside(q) {
                    Origin::Near
                } else {
                    Origin::Unknown
                },
                ..AimStart::new(tgt(q), v, Some(m), [ex[i], ey[i]])
            })
        };
        let first = if n >= AIM_FIT_MIN { seeds() } else { None };
        let init = |i: usize| {
            first
                .as_ref()
                .and_then(|s| from_fit(s, s.fit.as_ref()?, i))
                .unwrap_or_else(|| {
                    let v0 = [ex[i], ey[i]];
                    AimStart::new(tgt([px[i], py[i]]), v0, None, v0)
                })
        };
        // 細かい格子では、解けた絞りの円の格子の点の近くだけを解き、残りは、下の縁を広げる解き直しに任せる（届かない点が
        // 多く、1 点ずつ確かめると、届く点を全部解くより長くかかる）。当てはめが無ければ、その解けた格子の点から解く
        let coarse = first
            .as_deref()
            .filter(|s| how == AimUse::Fit && !s.solved.is_empty());
        // 本数の多い束でも、細かい格子の解けた点が近くに無い光線は解かない（光の届かない所。解けない光線は、反復の上限
        // まで回るので、解ける光線より何倍も長くかかる）
        let hd = 2.0 / (DENSE_GRID - 1) as f64;
        let mut dark = vec![false; n];
        // 当てはめからは解かない光線。光の届く縁の外側の当てはめは外挿なので、ほとんどの光線が解けず、反復を重ねる
        // だけになる。細かい格子の解けた点が近くにあるものは、下でその点から解く
        let mut skip = vec![false; n];
        if how == AimUse::Dense {
            if let Some((s, d)) = (first.as_deref().filter(|s| s.partial()))
                .and_then(|s| Some((s, self.aim_dense(spec, w, s)?)))
            {
                // (光の届かない所か, 当てはめから解かないか)
                let look = |i: usize| -> (bool, bool) {
                    let q = [px[i], py[i]];
                    let dd = d
                        .grid
                        .nearest(&d.qs, q, None)
                        .map_or(f64::INFINITY, |x| x.1);
                    let out = dd > DARK * hd;
                    (out, out || dd <= DENSE_REACH * hd && !s.inside(q))
                };
                (dark, skip) = if n >= PAR_MIN_RAYS && !crate::par::sequential() {
                    (0..n)
                        .into_par_iter()
                        .with_min_len(PAR_CHUNK)
                        .map(scoped(look))
                        .unzip()
                } else {
                    (0..n).map(look).unzip()
                };
            }
        }
        // 解かなかった光線は、解けなかった光線と同じに扱う
        let some = |idx: Vec<usize>, start: &(dyn Fn(usize) -> AimStart + Sync)| {
            let mut out = vec![([0.0; 2], true, false); n];
            for (&i, r) in idx.iter().zip(solve(idx.len(), &|k| start(idx[k]))) {
                out[i] = r;
            }
            out
        };
        let mut out = match coarse {
            Some(s) => {
                let start = |i: usize| {
                    let q = [px[i], py[i]];
                    match s.grid.nearest(&s.qs, q, None) {
                        Some((m, _)) if s.fit.is_none() => {
                            AimStart::near(tgt(q), s.solved[m].1, Origin::Near)
                        }
                        _ => init(i),
                    }
                };
                let lit = |&i: &usize| s.nearer([px[i], py[i]], LIT);
                some((0..n).filter(lit).collect(), &start)
            }
            None if skip.contains(&true) => some((0..n).filter(|&i| !skip[i]).collect(), &init),
            None => solve(n, &init),
        };
        // 解けなかった光線は、細かい格子の解けた光線のうち DENSE_REACH 区間以内で最も近いものを初期値に
        // ニュートン法で解き直す（束によらない初期値。瞳の帯だけの束などで、束の中に解けた隣が無い光線）
        // 細かい格子の解けた点が近くに無い光線は、光の届かない所にあるので、ここで失敗と決める
        if how == AimUse::Dense && out.iter().any(|o| o.1 || o.2) {
            let sd = seeds();
            if let Some(d) = sd.as_deref().and_then(|sd| self.aim_dense(spec, w, sd)) {
                // 光線の番号、細かい格子の点の番号
                let redo: Vec<(usize, usize)> = (0..n)
                    .filter(|&i| out[i].1 || out[i].2)
                    .filter_map(|i| {
                        if dark[i] {
                            return None;
                        }
                        let near = d.grid.nearest(&d.qs, [px[i], py[i]], None);
                        dark[i] = near.is_none_or(|(_, dd)| dd > DARK * hd);
                        near.filter(|&(_, dd)| dd <= DENSE_REACH * hd)
                            .map(|(m, _)| (i, m))
                    })
                    .collect();
                let re = solve(redo.len(), &|k| {
                    let (i, m) = redo[k];
                    AimStart::near(tgt([px[i], py[i]]), d.vs[m], Origin::Neighbor)
                });
                // 1 歩で解けない光線（光の届く縁の近く）は、下の縁を広げる解き直しに任せる
                let check = |k: usize| -> Option<[f64; 2]> {
                    let (v, f, miss) = re[k];
                    let ok = !f && !miss && branch.beside(at_stop_n, d.vs[redo[k].1], v);
                    ok.then_some(v)
                };
                let ok: Vec<Option<[f64; 2]>> =
                    if redo.len() >= PAR_MIN_RAYS && !crate::par::sequential() {
                        (0..redo.len())
                            .into_par_iter()
                            .with_min_len(PAR_CHUNK / L)
                            .map(scoped(check))
                            .collect()
                    } else {
                        (0..redo.len()).map(check).collect()
                    };
                for (&(i, _), v) in redo.iter().zip(ok) {
                    if let Some(v) = v {
                        out[i] = (v, false, false);
                    }
                }
            }
        }
        // 細かい格子の点から解けなかった光線は、当てはめからも解いてみる（束の中で離れている光線は、下の縁を広げる
        // 解き直しにも当たらない）
        let late: Vec<usize> = (0..n)
            .filter(|&i| skip[i] && !dark[i] && (out[i].1 || out[i].2))
            .collect();
        for (&i, r) in late.iter().zip(solve(late.len(), &|k| init(late[k]))) {
            out[i] = r;
        }
        // 近軸の初期値で解けなかった光線は、当てはめの初期値から解き直す
        if n < AIM_FIT_MIN && out.iter().any(|o| o.1 || o.2) {
            if let Some((s, f)) = seeds().as_ref().and_then(|s| Some((s, s.fit.as_ref()?))) {
                let redo: Vec<(usize, AimStart)> = (0..n)
                    .filter(|&i| (out[i].1 || out[i].2) && !dark[i])
                    .filter_map(|i| from_fit(s, f, i).map(|a| (i, a)))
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
        let mut bad: Vec<usize> = (0..n)
            .filter(|&i| (out[i].1 || out[i].2) && !dark[i])
            .collect();
        let mut good: Vec<usize> = (0..n).filter(|&i| !out[i].1 && !out[i].2).collect();
        // 1 本も解けなかった（1 本だけ・数本だけを追うときに多い）: 隣の解けた光線が無いので、主光線（瞳の中心）を解いて
        // そこから継続法で解き直す。超広角の系では、近軸の初期値から始めると絞りまで届かない縁の光線が、まとめて追えば
        // 隣から解けるのに、1 本で追うと解けずに止まっていた（相対照度の縁の光線）
        // 本数の多い束（瞳の格子など）で 1 本も解けないときはしない（届かない視野の数十万本を 1 本ずつ継続法で
        // 解き直すと数分かかる。束の光線は隣どうしで解けるので、1 本も解けないのは届かない視野）
        if good.is_empty() && !bad.is_empty() && n <= LONE_MAX {
            let (c0, chief) = match pivot {
                Some(a) => (a.q, (a.v, false, false)),
                None => {
                    let c0 = tgt([0.0, 0.0]);
                    (c0, solve(1, &|_| AimStart::new(c0, sh, None, sh))[0])
                }
            };
            if !chief.1 && !chief.2 {
                let redo = |&i: &usize| {
                    self.aim_follow(
                        spec,
                        w,
                        chief.0,
                        c0,
                        tgt([px[i], py[i]]),
                        &branch,
                        1.0,
                        1e-4,
                    )
                };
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
        // 絞りの中心に光が届かない視野の格子では、近軸の初期値から 1 本も解けないことがある。基準の光線から 1 本解き、
        // 下で縁を広げる
        if let (true, Some(a), AimUse::NoFit) = (good.is_empty(), pivot, how) {
            let t = |i: usize| tgt([px[i], py[i]]);
            let d = |i: usize| (t(i)[0] - a.q[0]).hypot(t(i)[1] - a.q[1]);
            let mut near = bad.clone();
            near.sort_by(|&i, &j| d(i).total_cmp(&d(j)).then(i.cmp(&j)));
            let hit = near.iter().take(PIVOT_TRIES).find_map(|&i| {
                self.aim_follow(spec, w, a.v, a.q, t(i), &branch, 1.0 / 8.0, SEED_DT_MIN)
                    .map(|v| (i, v))
            });
            if let Some((i, v)) = hit {
                out[i] = (v, false, false);
                good.push(i);
                bad.retain(|&j| j != i);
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
                match self.aim_follow(
                    spec,
                    w,
                    v,
                    tgt(p),
                    tgt([px[i], py[i]]),
                    &branch,
                    1.0 / 8.0,
                    SEED_DT_MIN,
                ) {
                    Some(r)
                        if branch.rooted(at_stop_n, r, tgt([px[i], py[i]]), lim, SEED_DT_MIN) =>
                    {
                        return Some((i, r))
                    }
                    _ => {
                        self.cache.aim_seed_fail.lock_ok().insert(key);
                        seed_dead.borrow_mut().insert(k);
                    }
                }
            }
            None
        };
        // 細かい格子は、絞りの円の格子の解から始めるので、縁を広げた後に種から解き直さない
        let mut seed_left = match how {
            AimUse::Fit if !good.is_empty() => 0,
            _ => SEED_TRIES,
        };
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
            let gap: Vec<f64> = if how == AimUse::Fit {
                // 細かい格子は等間隔
                vec![2.0 / (DENSE_GRID - 1) as f64; n]
            } else if n >= PAR_MIN_RAYS && !crate::par::sequential() {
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
            let sd = seeds().filter(|_| how == AimUse::Dense);
            let dense = sd.as_deref().and_then(|s| self.aim_dense(spec, w, s));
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
                    AimStart::near(tgt(pts[i]), out[j].0, Origin::Neighbor)
                });
                let walk: Vec<usize> = (0..front.len())
                    .filter(|&k| (quick[k].1 || quick[k].2) && state[front[k].0] != 2)
                    .collect();
                // 細かい格子は初期値にするだけなので、隣から 1 歩で解けない点は解かない（束の光線は下で隣からたどる。光の届く縁の
                // 外の点を全部たどると、格子を解く時間の半分近くになる）
                let walk = if how == AimUse::Fit { Vec::new() } else { walk };
                let walked = follow(&walk, &|k| {
                    let (i, j) = front[k];
                    Follow {
                        v0: out[j].0,
                        t0: tgt(pts[j]),
                        t1: tgt(pts[i]),
                    }
                });
                // 着いた光線が、折り返しを飛び越したものや、別の枝を回って来たものでないか
                let check = |k: usize| -> Option<[f64; 2]> {
                    let (i, j) = front[k];
                    let (v, f, miss) = quick[k];
                    let v = if f || miss {
                        walked[walk.binary_search(&k).ok()?].ok()?
                    } else {
                        v
                    };
                    // 細かい格子の点から解いた光線と同じ見分けで済むものは、瞳の中心まで戻してたどらない（間に光の届かない所が
                    // ある光線では、途切れる所まで刻みを細かくするので、解くより何倍も重い）
                    let by_dense = || {
                        let d = dense?;
                        let (m, dd) = d.grid.nearest(&d.qs, pts[i], None)?;
                        (dd <= DENSE_REACH * hd && branch.steep(at_stop_n, v))
                            .then(|| branch.beside(at_stop_n, d.vs[m], v))
                    };
                    let ok = branch.beside(at_stop_n, out[j].0, v)
                        && (by_dense() == Some(true)
                            || branch.rooted(at_stop_n, v, tgt(pts[i]), lim, FRONT_DT_MIN));
                    ok.then_some(v)
                };
                // 光線ごとに独立なので結果はスレッド数によらず同じビット
                let re: Vec<Option<[f64; 2]>> = if front.len() > 1 && !crate::par::sequential() {
                    (0..front.len())
                        .into_par_iter()
                        .with_min_len(1)
                        .map(scoped(check))
                        .collect()
                } else {
                    (0..front.len()).map(check).collect()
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
        for (i, &(v, f, _)) in out.iter().enumerate() {
            fail[i] = f;
            (ex[i], ey[i]) = if f { (0.0, 0.0) } else { (v[0], v[1]) };
        }
        out.iter().map(|o| !o.1 && !o.2).collect()
    }

    /// 主光線（絞りの中心を通る光線）の入射瞳の座標を、物体（視野の角度・物点）を軸上から少しずつ動かす継続法で解く。
    /// 近軸の入射瞳から始めると絞りに届かない超広角の系の光線エイミングの初期値に使う。解けなければ None
    /// jumps は、解の枝が途切れても先の視野で探し直すか（視野 90° を越えると、光線が面 1 に当たる所が飛ぶので要る。それより
    /// 狭い視野で途切れるのは、絞りの中心に光が届かなくなったときで、探し直すとレンズの端の別の光線に着く）
    fn aim_chief_continuation(&self, spec: ObjSpec, w: usize, jumps: bool) -> Option<[f64; 2]> {
        self.aim_field_continuation(spec, w, [0.0; 2], 1e-4, jumps)
    }

    /// 絞りの中心に光が届かない視野の、基準の光線: 絞りの点を決めて（中心に近い順、[`PIVOT_RADII`]）、そこを通る光線を
    /// 軸上の物点から視野の継続法で解き、初めに解けたもの。軸上から同じ絞りの点でつながるので、瞳の中心の光線と同じ枝に
    /// ある。どの点も解けなければ None。系に持つ
    fn aim_pivot(&self, spec: ObjSpec, w: usize) -> Option<Pivot> {
        let key = (aim_key(spec), w);
        if let Some(a) = self.cache.aim_pivots.lock_ok().get(&key) {
            return *a;
        }
        let (rx, ry) = self.stop_radius();
        let [x, y] = match spec {
            ObjSpec::Dir(d) => [d[0], d[1]],
            ObjSpec::Point(p) => p,
        };
        let r = x.hypot(y);
        let u = if r > 0.0 { [x / r, y / r] } else { [0.0, 1.0] };
        let n = PIVOT_RADII as i32;
        let along = (1..=n).flat_map(|i| [i, -i]);
        let along = along.map(|i| f64::from(i) / f64::from(n));
        let along = along.map(|t| [t * u[0], t * u[1]]);
        let turns = [
            [1.0, 1.0],
            [1.0, -1.0],
            [-1.0, 1.0],
            [-1.0, -1.0],
            [0.0, 2f64.sqrt()],
            [0.0, -2f64.sqrt()],
        ];
        let oblique = PIVOT_OBLIQUE.into_iter().flat_map(|r| {
            turns.map(|[a, b]| {
                let (a, b) = (a * r / 2f64.sqrt(), b * r / 2f64.sqrt());
                [a * u[0] - b * u[1], a * u[1] + b * u[0]]
            })
        });
        let geom = StartGeom::new(self, spec);
        let plan = batch::Plan::new(self, self.frames(), w, self.stop(), false);
        let at = |v: [f64; 2]| -> [f64; 2] {
            let (p, k) = geom.ray(v[0], v[1]);
            let r = batch::trace_one_plain(&plan, p, k);
            match r.status.surf() {
                Some(_) => [f64::NAN; 2],
                None => [r.xyz[0], r.xyz[1]],
            }
        };
        let lim = AIM_FAIL * aim_scale([0.0; 2], (rx, ry), self.aim_len());
        let out = along.chain(oblique).find_map(|p| {
            let q = [p[0] * rx, p[1] * ry];
            let v = self.aim_field_continuation(spec, w, q, PIVOT_DT_MIN, false)?;
            let e = at(v);
            ((e[0] - q[0]).abs().max((e[1] - q[1]).abs()) <= lim).then_some(Pivot { v, q })
        });
        self.cache.aim_pivots.lock_ok().insert(key, out);
        out
    }

    /// 絞りの点 tgt を通る光線の入射瞳の座標を、[`Self::aim_chief_continuation`] の継続法で解く。dt_min は刻みの下限、
    /// jumps は、途切れたときに少し先の視野で初期値を探し直すか
    fn aim_field_continuation(
        &self,
        spec: ObjSpec,
        w: usize,
        tgt: [f64; 2],
        dt_min: f64,
        jumps: bool,
    ) -> Option<[f64; 2]> {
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
        let straight: Vec<bool> = plan.straight().collect();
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
            let r = batch::trace_one(&plan, p, k, Some(&mut rec));
            if r.status.surf().is_some() {
                return [f64::NAN; 2];
            }
            if !runs_forward(&rec, straight.iter().copied()) {
                return [f64::NAN; 2];
            }
            [r.xyz[0], r.xyz[1]]
        };
        let scale_q = aim_scale([0.0; 2], self.stop_radius(), self.aim_len());
        let fail = AIM_FAIL * scale_q;
        let nw = newton2::Newton2 {
            tol: AIM_TOL * scale_q,
            max_it: 60,
            diff: newton2::Diff::fwd(AIM_STEP * (self.paraxial().epd / 2.0).max(1.0)),
            // 光線が面から外れたら刻みを半分に
            line: Line::Finite { min: AIM_LINE_MIN },
        };
        let newton = |sp: ObjSpec, v: [f64; 2]| -> Option<[f64; 2]> {
            let s = nw.solve(|v| at(sp, v), v, tgt);
            // 全反射の縁の近くでは絞りの点が入射瞳の座標に敏感で、座標の丸めだけで許容差を超えることがある。
            // 反復が進まなくなっても、残差が解けたとみなす大きさなら採る（[`Self::aim_with`] と同じ線）
            (s.ok() || s.err() <= fail).then_some(s.v)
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
                let e = (q[0] - tgt[0]).hypot(q[1] - tgt[1]);
                if e.is_finite() && best.is_none_or(|b| e < b.0) {
                    best = Some((e, v));
                }
            }
            newton(sp, best?.1)
        };
        let mut v = [0.0, 0.0];
        let mut t: f64 = 0.0;
        if tgt != [0.0; 2] {
            v = newton(step(0.0), v)?;
        }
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
                    if dt < dt_min {
                        if !jumps {
                            return None;
                        }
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
            // 瞳座標の光線の座標（[`StartGeom::coords`]）に直す
            ObjSpec::Dir(d) => {
                let (u1, u2) = basis(d);
                let q = add(scale(u1, v[0]), scale(u2, v[1]));
                let e = StartGeom::new(self, spec).coords(q);
                (e[0].is_finite() && e[1].is_finite()).then_some(e)
            }
            ObjSpec::Point(_) => Some(v),
        }
    }

    /// 物体 spec・波長 w で、入射瞳の座標 v0 の光線（絞りの点 t0 を通る）から、t1 を通る光線の座標を継続法で解く
    /// （[`Branch::follow`]）
    #[allow(clippy::too_many_arguments)]
    fn aim_follow(
        &self,
        spec: ObjSpec,
        w: usize,
        v0: [f64; 2],
        t0: [f64; 2],
        t1: [f64; 2],
        branch: &Branch,
        dt0: f64,
        dt_min: f64,
    ) -> Option<[f64; 2]> {
        let plan = batch::Plan::new(self, self.frames(), w, self.stop(), false);
        let at = |v: [f64; 2]| -> [f64; 2] {
            let (p, k) = self.start_ray(spec, v[0], v[1]);
            let r = batch::trace_one_plain(&plan, p, k);
            if r.status.surf().is_some() {
                return [f64::NAN; 2];
            }
            [r.xyz[0], r.xyz[1]]
        };
        let tol = AIM_TOL * aim_scale([0.0; 2], self.stop_radius(), self.aim_len());
        branch.follow(at, v0, [t0, t1], tol, dt0, dt_min)
    }
}
