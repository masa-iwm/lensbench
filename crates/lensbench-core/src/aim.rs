//! 実光線エイミングの反復の部品（[`crate::system::System`] の aim から使う）。
//!
//! 光線ごとに、入射瞳の座標 v から絞り面の局所座標 q(v) が目標 t になる v を解く。
//! 本数が多いときは、少数の格子の光線を先に解いて t → v を多項式で当てはめ（[`AimFit`]）、
//! その値を初期値に、その微分（逆ヤコビアンの近似）を固定した反復（1 回 1 本の追跡）で解く。
//! 縮小が遅い・外れた光線は、差分のヤコビアンのニュートン法（1 回 3 本）に切り替える。

use crate::newton2::{Diff, Line, Newton2};

/// 反復の回数の上限
pub(crate) const MAX_IT: usize = 40;

/// 瞳の光線を解くニュートン法の進め方: 残差が縮まない 1 歩が出たら諦め、近くの解けた光線から解き直す（[`Branch`]。
/// 届かない目標で反復の上限まで回ると、面に当たらない光線の交点を探し続けて、解ける光線の 10 倍以上かかる）
pub(crate) const NEAR: Line = Line::Steady { min: 1.0 / 64.0 };

/// 解き始めの点が、瞳の中心の枝（[`Branch`]）にあると分かっているか
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// 分からない（近軸の初期値）
    Unknown,
    /// 近くの光線がこの枝で解けている（当てはめの値・粗い格子の点）
    Near,
    /// 隣の解けた光線の点。着いた光線は、呼ぶ側が隣からの線分（[`Branch::beside`]）で確かめる
    Neighbor,
}

/// 1 本の光線の解き始め: 目標 tgt、初期値 v、固定の逆ヤコビアン dv/dq m（行優先。None ならはじめからニュートン法）、
/// 当てはめの初期値で追跡できなかったときに戻る初期値 v0（近軸）
#[derive(Clone, Copy)]
pub(crate) struct AimStart {
    pub tgt: [f64; 2],
    pub v: [f64; 2],
    pub m: Option<[f64; 4]>,
    pub v0: [f64; 2],
    pub origin: Origin,
}

impl AimStart {
    pub(crate) fn new(tgt: [f64; 2], v: [f64; 2], m: Option<[f64; 4]>, v0: [f64; 2]) -> Self {
        AimStart {
            tgt,
            v,
            m,
            v0,
            origin: Origin::Unknown,
        }
    }
    /// 瞳の中心の枝にある、解けた光線の座標 v から
    pub(crate) fn near(tgt: [f64; 2], v: [f64; 2], origin: Origin) -> Self {
        AimStart {
            origin,
            ..AimStart::new(tgt, v, None, v)
        }
    }
}

/// 解いた結果: 入射瞳の座標 v と、絞りの点 q(v)、残差 r = q(v) − tgt、解いた反復の様子（[`Branch::holds`] で使う）
#[derive(Clone, Copy)]
pub(crate) struct AimSol {
    pub v: [f64; 2],
    pub q: [f64; 2],
    pub r: [f64; 2],
    /// 使ったヤコビアン ∂q/∂v の行列式（符号だけを使う。初めの点で解けていて、求めていなければ NaN）
    pub det: f64,
    /// 反復がどの 1 歩でも十分に縮んだか（[`crate::newton2::Sol::steady`]）
    pub steady: bool,
    /// 始めた点と、それがこの枝にあると分かっているか
    pub origin: Origin,
    pub from: [f64; 2],
}

impl AimSol {
    /// 解けなかったか（残差が有限で fail_tol を超える。NaN は追跡の側で止まる）
    pub(crate) fn failed(&self, fail_tol: f64) -> bool {
        let e = self.r;
        e[0].is_finite() && e[1].is_finite() && e[0].abs().max(e[1].abs()) > fail_tol
    }
    /// 絞りまで届かなかったか
    pub(crate) fn missed(&self) -> bool {
        !(self.r[0].is_finite() && self.r[1].is_finite())
    }
}

/// [`Branch::mild`] の、1 次の写像からの位置のずれの上限（中心からの距離に対する比）
const MILD: f64 = 0.1;
/// [`Branch::joined`] の、初めの分割の数と、2 つに割っていく回数の上限
const PATH: usize = 4;
const PATH_DEPTH: u32 = 7;

/// [`Branch::follow_many`] でたどる光線: 絞りの点 t0 を通る座標 v0 から、t1 を通る座標まで
#[derive(Clone, Copy)]
pub(crate) struct Follow {
    pub v0: [f64; 2],
    pub t0: [f64; 2],
    pub t1: [f64; 2],
}

/// たどれなくなった所: 最後に解けた座標 v と、進んだ割合 t、その 1 つ前に解けた所（無ければ None）
#[derive(Clone, Copy)]
pub(crate) struct Stuck {
    v: [f64; 2],
    t: f64,
    prev: Option<([f64; 2], f64)>,
}

/// [`Branch::steep`] の、瞳の中心に対する行列式の比の下限（1 では、折り返しの陰の光線がわずかに混じる）
const STEEP: f64 = 10.0;

/// [`Branch::folds`] で折り返しとみなす、行列式が 0 になる所までの距離の上限（たどる刻みの下限に対して）
const FOLD_REACH: f64 = 8.0;

/// 入射瞳の座標 v から絞りの点 q(v) への写像の、瞳の中心からつながる枝。
///
/// 収差の大きい系では、入射瞳の端へ行くと絞りの上の点が行き過ぎて戻り（折り返し）、同じ絞りの点を通る光線がほかにもある。
/// 折り返しの近くではヤコビアンが小さく、ニュートン法の 1 歩が大きく飛んで、向こう側の光線に着くことがある。瞳の中心から
/// 目標を連続に動かして着く光線だけを、その瞳の点の光線とする
#[derive(Clone, Copy, Debug)]
pub(crate) struct Branch {
    /// 瞳の中心の光線の座標と、その絞りの点・∂q/∂v（行優先）。瞳の中心が解けていなければ NaN で、そこからの線分は見ない
    c: [f64; 2],
    qc: [f64; 2],
    jc: [f64; 4],
    /// この枝の行列式の符号（jc の行列式）
    det: f64,
    /// 差分の刻み
    h: f64,
}

impl Branch {
    /// 瞳の中心の光線の座標 c と差分の刻み h から
    pub(crate) fn new(q: impl Fn([f64; 2]) -> [f64; 2], c: [f64; 2], h: f64) -> Branch {
        let (qc, jc) = jac_at(q, c, h);
        let det = jc[0] * jc[3] - jc[1] * jc[2];
        Branch { c, qc, jc, det, h }
    }

    /// 瞳の中心の光線が解けないときの枝: 絞りの像の向き（行列式の符号）が、軸上の物点の瞳の中心の写像 axis と同じ光線を採る。
    /// 中心までの線分では確かめられない。flip は、光線の座標の向きが軸上と逆か（`StartGeom::mirrored`）
    pub(crate) fn upright(axis: impl Fn([f64; 2]) -> [f64; 2], h: f64, flip: bool) -> Branch {
        let b = Branch::new(axis, [0.0; 2], h);
        Branch {
            c: [f64::NAN; 2],
            det: if flip { -b.det } else { b.det },
            ..b
        }
    }

    /// 行列式が求まっているか。求まらない枝では、どの光線も見分けられない
    pub(crate) fn known(&self) -> bool {
        self.det != 0.0 && self.det.is_finite()
    }

    /// b と絞りの像の向きが同じか（どちらかの向きが求まらなければ、同じとみなす）
    pub(crate) fn same_side(&self, b: &Branch) -> bool {
        !(self.det * b.det < 0.0)
    }

    /// 中心 c の光線から、絞りの中心を通るこの枝の光線の座標まで [`Self::follow`] でたどる
    pub(crate) fn walk(&self, q: impl Fn([f64; 2]) -> [f64; 2], tol: f64) -> Option<[f64; 2]> {
        self.follow(q, self.c, [self.qc, [0.0; 2]], tol, 1.0 / 16.0, 1e-4)
    }

    /// 解けた光線 a がこの枝にあるか。折り返しを 1 回越えると像が裏返り、行列式の符号が変わる。2 回越えると元の符号に
    /// 戻るが、そこへ飛ぶ 1 歩では残差が縮まない。初めの点がこの枝にあると分かっていない光線（近軸の初期値）は、
    /// 初めから向こう側にいることもあるので、瞳の中心とつながることも確かめる。この枝の近くから始めた光線も、始めた点から
    /// 遠くへ動いたときは、途中で折り返しを飛び越していないかを見る
    pub(crate) fn holds(&self, q: impl Fn(&[[f64; 2]]) -> Vec<[f64; 2]>, a: &AimSol) -> bool {
        if !self.known() {
            return true;
        }
        let near = || {
            self.c[0].is_nan()
                || a.origin == Origin::Neighbor
                || a.origin == Origin::Near && self.still(a)
                || self.mild(a)
                || a.origin == Origin::Near && self.beside(&q, a.from, a.v)
                || self.joined(&q, a.v)
        };
        a.steady && !(a.det * self.det < 0.0) && near()
    }

    /// 光線 v の行列式が、瞳の中心の [`STEEP`] 倍以上か（全反射の縁のすぐ内側。そこへ向かって限りなく大きくなる。
    /// 折り返しの近くでは逆に 0 へ向かう）
    pub(crate) fn steep(&self, q: impl Fn(&[[f64; 2]]) -> Vec<[f64; 2]>, v: [f64; 2]) -> bool {
        let (_, j) = jac_at(|v| q(&[v])[0], v, self.h);
        (j[0] * j[3] - j[1] * j[2]) / self.det >= STEEP
    }

    /// 隣の解けた光線からたどって解けた光線 v（絞りの点 t）が、瞳の中心の光線と別の枝にないか。折り返しが島になっている
    /// 系では、隣から隣へ島の周りを回ると、行列式の符号を変えずに、同じ絞りの点を通る別の光線に着く。目標を t から絞りの
    /// 中心へまっすぐ戻し、瞳の中心の光線でない光線に着くか、折り返しに当たって途切れれば（[`Self::folds`]）別の枝。間に
    /// 光の届かない所があって途切れた光線と、瞳の中心が解けていない枝では確かめられないので、別の枝とはみなさない
    pub(crate) fn rooted(
        &self,
        q: impl Fn(&[[f64; 2]]) -> Vec<[f64; 2]>,
        v: [f64; 2],
        t: [f64; 2],
        tol: f64,
        dt_min: f64,
    ) -> bool {
        if self.c[0].is_nan() || !self.known() || self.joined(&q, v) {
            return true;
        }
        let q1 = |v: [f64; 2]| q(&[v])[0];
        let job = Follow {
            v0: v,
            t0: t,
            t1: self.qc,
        };
        match self.follow_many(
            |v: &[[f64; 2]; 1]| [q1(v[0])],
            &[job],
            tol,
            1.0 / 8.0,
            dt_min,
        )[0]
        {
            Ok(b) => {
                // 同じ光線なら、差は収束の幅の分だけ。別の光線なら瞳の大きさの桁で離れる
                let gap = |a: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
                gap(self.c) <= 1e-3 * gap(v)
            }
            Err(at) => !self.folds(q1, &job, at, tol, dt_min),
        }
    }

    /// 目標を動かしてたどった光線が途切れた所 at が、折り返しか。折り返しの手前では、行列式の 2 乗が目標までの距離に比例して
    /// 0 へ向かう。少し戻った点との比から 0 になる所を求め、たどれなかった刻みのすぐ先にあれば折り返し。光の届かない縁
    /// （面から外れる・全反射）では、行列式は 0 へ向かわない。全反射の縁から離れる向きにも行列式は急に下がるが、瞳の中心の
    /// 値より大きいので、それより小さいときだけ折り返しとみなす
    fn folds(
        &self,
        q: impl Fn([f64; 2]) -> [f64; 2],
        job: &Follow,
        at: Stuck,
        tol: f64,
        dt_min: f64,
    ) -> bool {
        let nw = Newton2 {
            tol,
            max_it: MAX_IT,
            diff: Diff::fwd(self.h),
            line: NEAR,
        };
        // 初めから 1 歩も進めなかった光線は、逆へ戻った点を解く
        let back = |dt: f64| -> Option<([f64; 2], f64)> {
            let tg = std::array::from_fn(|k| job.t0[k] - dt * (job.t1[k] - job.t0[k]));
            let s = nw.solve(&q, at.v, tg);
            (s.ok() && s.steady).then_some((s.v, -dt))
        };
        let Some((v, t)) = at
            .prev
            .or_else(|| (1..=4).find_map(|k| back(4.0 * dt_min / k as f64)))
        else {
            return false;
        };
        let det2 = |v: [f64; 2]| {
            let (_, j) = jac_at(&q, v, self.h);
            (j[0] * j[3] - j[1] * j[2]).powi(2)
        };
        let (a, b) = (det2(v), det2(at.v));
        b < a.min(self.det.powi(2)) && (at.t - t) * b / (a - b) <= FOLD_REACH * dt_min
    }

    /// 始めた点からの動きが、瞳の中心からの距離に対して [`MILD`] 以内か
    fn still(&self, a: &AimSol) -> bool {
        let gap = |p: [f64; 2]| (a.v[0] - p[0]).hypot(a.v[1] - p[1]);
        gap(a.from) <= MILD * gap(self.c)
    }

    /// 瞳の中心の 1 次の写像からのずれが小さい（位置で [`MILD`] 以内、行列式で 2 倍以内）か。途中で折り返した光線が、
    /// 位置も傾きも元に戻ることは、ふつうの収差の形では起きない（3 次と 5 次の収差で位置が戻る所では、傾きは 5 倍を超える）
    fn mild(&self, a: &AimSol) -> bool {
        let d = [a.v[0] - self.c[0], a.v[1] - self.c[1]];
        let lin = [
            self.jc[0] * d[0] + self.jc[1] * d[1],
            self.jc[2] * d[0] + self.jc[3] * d[1],
        ];
        let e = (a.q[0] - self.qc[0] - lin[0]).hypot(a.q[1] - self.qc[1] - lin[1]);
        let t = a.det / self.det;
        e <= MILD * lin[0].hypot(lin[1]) && (0.5..=2.0).contains(&t)
    }

    /// 瞳の中心から v までの線分の上で、行列式の符号が変わらないか（[`Self::path`]）
    fn joined(&self, q: &impl Fn(&[[f64; 2]]) -> Vec<[f64; 2]>, v: [f64; 2]) -> bool {
        self.path(q, self.c, Some(1.0), v)
    }

    /// 隣の解けた光線 a から解いた光線 v が、折り返しを飛び越していないか（a から v までの線分の上で [`Self::path`]）。
    /// 折り返しの向こう側へ飛ぶ 1 歩でも、残差が縮み、行列式の符号が同じことがある
    pub(crate) fn beside(
        &self,
        q: impl Fn(&[[f64; 2]]) -> Vec<[f64; 2]>,
        a: [f64; 2],
        v: [f64; 2],
    ) -> bool {
        !self.known() || self.path(&q, a, None, v)
    }

    /// a から v までの線分の上で、行列式の符号が変わらないか。d0 は a での行列式の比（分からなければ None）。隣り合う点で行列式の大きさが 2 倍を超えて違えば、
    /// 折り返し（行列式 0）が間にあるかもしれないので、間の点も見る（等間隔に見るだけでは、続けて 2 回折り返す細い帯を
    /// 飛び越す）。全反射の縁では行列式が限りなく大きくなるので、割りきっても大きくなる向きの違いは折り返しとみなさない
    /// （隣の光線からの線分だけ。瞳の中心からの長い線分では、割りきった幅も広い）。q は座標の並びの絞りの点を 1 度に
    fn path(
        &self,
        q: &impl Fn(&[[f64; 2]]) -> Vec<[f64; 2]>,
        a: [f64; 2],
        d0: Option<f64>,
        v: [f64; 2],
    ) -> bool {
        let at = |t: &[f64]| -> Vec<f64> {
            let p: Vec<[f64; 2]> = t
                .iter()
                .flat_map(|t| {
                    let p = [a[0] + t * (v[0] - a[0]), a[1] + t * (v[1] - a[1])];
                    jac_points(p, self.h)
                })
                .collect();
            q(&p)
                .as_chunks()
                .0
                .iter()
                .map(|&q| {
                    let j = jac_of(q, self.h);
                    (j[0] * j[3] - j[1] * j[2]) / self.det
                })
                .collect()
        };
        let near = d0.is_none();
        // これから見る点 (t, 行列式の比, 割った回数)。最後が次の点
        let t: [f64; PATH + 1] = std::array::from_fn(|k| (PATH - k) as f64 / PATH as f64);
        let t = &t[..if near { PATH + 1 } else { PATH }];
        let mut todo: Vec<(f64, f64, u32)> = t.iter().zip(at(t)).map(|(&t, d)| (t, d, 0)).collect();
        let (mut t0, mut d0) = match d0 {
            Some(d) => (0.0, d),
            None => todo.pop().map_or((0.0, f64::NAN), |x| (x.0, x.1)),
        };
        if !(d0 > 0.0) {
            return false;
        }
        while let Some(&(t, d, depth)) = todo.last() {
            if !(d > 0.0) {
                return false;
            }
            if d <= 2.0 * d0 && d0 <= 2.0 * d {
                (t0, d0) = (t, d);
                todo.pop();
            } else if depth == PATH_DEPTH {
                if !(near && d > d0) {
                    return false;
                }
                (t0, d0) = (t, d);
                todo.pop();
            } else {
                let m = 0.5 * (t0 + t);
                if let Some(x) = todo.last_mut() {
                    x.2 += 1;
                }
                todo.push((m, at(&[m])[0], depth + 1));
            }
        }
        true
    }

    /// 絞りの点 t0 を通るこの枝の光線 v0 から、目標を t1 まで少しずつ動かして（継続法、各点はニュートン法）t1 を通る光線の
    /// 座標を解く。tol は収束の幅、dt0 は初めの刻み（t0 から t1 までを 1 として。解けなければ半分にする）、dt_min は
    /// 刻みの下限（それより小さくなれば諦める）。解けなければ None
    pub(crate) fn follow(
        &self,
        q: impl Fn([f64; 2]) -> [f64; 2],
        v0: [f64; 2],
        [t0, t1]: [[f64; 2]; 2],
        tol: f64,
        dt0: f64,
        dt_min: f64,
    ) -> Option<[f64; 2]> {
        let job = Follow { v0, t0, t1 };
        let q1 = |v: &[[f64; 2]; 1]| [q(v[0])];
        self.follow_many(q1, &[job], tol, dt0, dt_min)[0].ok()
    }

    /// [`Self::follow`] を jobs の光線ごとに（q は N 本の絞りの点を 1 度に）。解けたか諦めた光線の所には次の光線を入れる。
    /// 光線ごとの手順・結果は N と jobs の並びによらず同じビット
    pub(crate) fn follow_many<const N: usize>(
        &self,
        mut q: impl FnMut(&[[f64; 2]; N]) -> [[f64; 2]; N],
        jobs: &[Follow],
        tol: f64,
        dt0: f64,
        dt_min: f64,
    ) -> Vec<Result<[f64; 2], Stuck>> {
        const MAX: usize = 60;
        let nw = Newton2 {
            tol,
            max_it: MAX,
            diff: Diff::fwd(self.h),
            line: NEAR,
        };
        /// たどっている光線: jobs の番号、今の座標、進んだ割合、刻み
        #[derive(Clone, Copy)]
        struct Lane {
            i: usize,
            v: [f64; 2],
            t: f64,
            dt: f64,
            prev: Option<([f64; 2], f64)>,
        }
        let stuck = |v, t, prev| Err(Stuck { v, t, prev });
        let mut out: Vec<_> = jobs.iter().map(|a| stuck(a.v0, 0.0, None)).collect();
        let mut rest = jobs.iter().enumerate().map(|(i, a)| Lane {
            i,
            v: a.v0,
            t: 0.0,
            dt: dt0,
            prev: None,
        });
        let mut lanes: [Option<Lane>; N] = std::array::from_fn(|_| rest.next());
        while let Some(any) = lanes.iter().flatten().next().copied() {
            // 空いた所は、ほかの光線の点で埋める（反復 0 回で止め、結果は使わない）
            let a = lanes.map(|x| x.unwrap_or(any));
            let tn = a.map(|a| (a.t + a.dt).min(1.0));
            let tg: [[f64; 2]; N] = std::array::from_fn(|l| {
                let (Follow { t0, t1, .. }, t) = (&jobs[a[l].i], tn[l]);
                [t0[0] + t * (t1[0] - t0[0]), t0[1] + t * (t1[1] - t0[1])]
            });
            let mx = lanes.map(|x| if x.is_some() { MAX } else { 0 });
            let s = nw.solve_lanes_from(&mut q, a.map(|a| a.v), None, tg, [tol; N], mx);
            for l in 0..N {
                let Some(x) = &mut lanes[l] else { continue };
                if s[l].ok() && s[l].steady && !(s[l].det * self.det < 0.0) {
                    x.prev = Some((x.v, x.t));
                    x.v = s[l].v;
                    x.t = tn[l];
                    x.dt = (x.dt * 1.5).min(0.25);
                    if x.t < 1.0 {
                        continue;
                    }
                    out[x.i] = Ok(x.v);
                } else {
                    x.dt *= 0.5;
                    if x.dt >= dt_min {
                        continue;
                    }
                    out[x.i] = stuck(x.v, x.t, x.prev);
                }
                lanes[l] = rest.next();
            }
        }
        out
    }
}

/// ∂q/∂v を刻み h の前進差分で求めるための 3 点（v、横、縦）
fn jac_points(v: [f64; 2], h: f64) -> [[f64; 2]; 3] {
    [v, [v[0] + h, v[1]], [v[0], v[1] + h]]
}

/// [`jac_points`] の 3 点の q から、∂q/∂v（行優先）
fn jac_of([a, x, y]: [[f64; 2]; 3], h: f64) -> [f64; 4] {
    [
        (x[0] - a[0]) / h,
        (y[0] - a[0]) / h,
        (x[1] - a[1]) / h,
        (y[1] - a[1]) / h,
    ]
}

/// 点 v での q と ∂q/∂v（行優先、刻み h の前進差分）
fn jac_at(q: impl Fn([f64; 2]) -> [f64; 2], v: [f64; 2], h: f64) -> ([f64; 2], [f64; 4]) {
    let p = jac_points(v, h).map(q);
    (p[0], jac_of(p, h))
}

/// 光線の途中の状態（固定の行列の反復の間）
#[derive(Clone, Copy)]
enum Phase {
    /// 固定の逆ヤコビアンの反復（it 回まで更新した）
    Fixed,
    /// ニュートン法へ（初めの点 v、その f の値 q（分からなければ None）、反復の残り）
    Newton([f64; 2], Option<[f64; 2]>, usize),
    Done,
}

/// N 本の光線を、入射瞳の座標 v から絞り面の局所座標 q = f(v) が目標になるように解く（f は N 本を 1 度に）。
/// 固定の逆ヤコビアンがある光線は、まずそれで v ← v − m (q − tgt) を繰り返す（1 回 1 本の追跡）。初めの点で
/// 届かなければ近軸の初期値 v0 から、縮みが半分に満たなければ前の点から、差分のヤコビアン（刻み h の前進差分）の
/// ニュートン法（[`Newton2`]）に切り替える。収束は max(|q − tgt|) ≤ lim、反復は 2 つを合わせて [`MAX_IT`] 回まで。
/// line はニュートン法の歩幅の決め方。
/// 光線ごとの手順・結果は N によらず同じビット
pub(crate) fn aim_lanes<const N: usize>(
    st: [AimStart; N],
    mut f: impl FnMut(&[[f64; 2]; N]) -> [[f64; 2]; N],
    lim: f64,
    h: f64,
    line: Line,
) -> [AimSol; N] {
    let mut v: [[f64; 2]; N] = st.map(|a| a.v);
    let mut q = f(&v);
    let mut ph: [Phase; N] = std::array::from_fn(|l| match st[l].m {
        Some(_) => Phase::Fixed,
        None => Phase::Newton(v[l], Some(q[l]), MAX_IT),
    });
    let (mut vp, mut qp) = (v, q);
    let mut nep = [f64::INFINITY; N];
    let mut it = [0usize; N];
    loop {
        for l in 0..N {
            let Phase::Fixed = ph[l] else { continue };
            if it[l] >= MAX_IT {
                ph[l] = Phase::Done;
                continue;
            }
            let e = [q[l][0] - st[l].tgt[0], q[l][1] - st[l].tgt[1]];
            let ne = e[0].abs().max(e[1].abs());
            if it[l] == 0 && !ne.is_finite() {
                // 当てはめの初期値で絞りまで届かない: 近軸の初期値からニュートン法で解き直す
                ph[l] = Phase::Newton(st[l].v0, None, MAX_IT - 1);
                continue;
            }
            if it[l] > 0 && !(ne <= 0.5 * nep[l]) {
                // 固定の行列での更新が半分以下に縮めなかった（外れた・NaN を含む）: 前の点からニュートン法へ
                ph[l] = Phase::Newton(vp[l], Some(qp[l]), MAX_IT - it[l]);
                continue;
            }
            if !(ne > lim) {
                ph[l] = Phase::Done;
                continue;
            }
            let m = st[l].m.expect("fixed phase has a matrix");
            let dv = [m[0] * e[0] + m[1] * e[1], m[2] * e[0] + m[3] * e[1]];
            nep[l] = ne;
            vp[l] = v[l];
            qp[l] = q[l];
            if dv[0].is_finite() && dv[1].is_finite() {
                v[l] = [v[l][0] - dv[0], v[l][1] - dv[1]];
            }
            it[l] += 1;
        }
        if !ph.iter().any(|p| matches!(p, Phase::Fixed)) {
            break;
        }
        let qn = f(&v);
        for l in 0..N {
            if let Phase::Fixed = ph[l] {
                q[l] = qn[l];
            }
        }
    }
    if !ph.iter().any(|p| matches!(p, Phase::Newton(..))) {
        return std::array::from_fn(|l| AimSol {
            v: v[l],
            q: q[l],
            r: [q[l][0] - st[l].tgt[0], q[l][1] - st[l].tgt[1]],
            det: fixed_det(&st[l]),
            steady: true,
            origin: st[l].origin,
            from: st[l].v,
        });
    }
    // ニュートン法の光線を解く（終わった光線は今の点のまま、反復 0 回で止める）
    let mut v1 = v;
    let mut known = true;
    let mut q1 = q;
    let mut mx = [0usize; N];
    for l in 0..N {
        if let Phase::Newton(a, b, k) = ph[l] {
            v1[l] = a;
            mx[l] = k;
            match b {
                Some(b) => q1[l] = b,
                None => known = false,
            }
        }
    }
    let q1 = if known {
        q1
    } else {
        let qn = f(&v1);
        std::array::from_fn(|l| match ph[l] {
            Phase::Newton(_, None, _) => qn[l],
            _ => q1[l],
        })
    };
    let nw = Newton2 {
        tol: lim,
        max_it: MAX_IT,
        diff: Diff::fwd(h),
        line,
    };
    let s = nw.solve_lanes_from(f, v1, Some(q1), st.map(|a| a.tgt), [lim; N], mx);
    std::array::from_fn(|l| AimSol {
        v: s[l].v,
        q: [s[l].r[0] + st[l].tgt[0], s[l].r[1] + st[l].tgt[1]],
        r: s[l].r,
        det: match ph[l] {
            Phase::Newton(..) => s[l].det,
            _ => fixed_det(&st[l]),
        },
        steady: s[l].steady,
        // 当てはめの初期値で届かず、近軸の初期値に戻った光線は分からない
        origin: match ph[l] {
            Phase::Newton(_, None, _) => Origin::Unknown,
            _ => st[l].origin,
        },
        from: st[l].v,
    })
}

/// 固定の逆ヤコビアンで解けた光線の ∂q/∂v の行列式の代わり（符号は逆行列の行列式と同じ）
fn fixed_det(a: &AimStart) -> f64 {
    a.m.map_or(f64::NAN, |m| m[0] * m[3] - m[1] * m[2])
}

/// 正規化した絞りの座標 (qx, qy) → 入射瞳の座標 v の多項式（チェビシェフ多項式の積、全次数 [`DEG`] 以下）
#[derive(Debug)]
pub(crate) struct AimFit {
    c: [f64; 2],
    hw: [f64; 2],
    /// 全次数
    deg: usize,
    /// 係数（項ごとに vx, vy）
    coef: Vec<[f64; 2]>,
}

const DEG: usize = 8;
/// 解けた格子の点が少ないときに下げる次数の下限
const DEG_MIN: usize = 3;
/// 当てはめに使う格子の一辺の点数
pub(crate) const GRID: usize = 16;
/// 当てはめを初期値に使う |q| の上限
const FIT_REACH: f64 = 1.05;

fn terms(deg: usize) -> impl Iterator<Item = (usize, usize)> {
    (0..=deg).flat_map(|d| (0..=d).map(move |a| (a, d - a)))
}

/// T_k(u) と T_k'(u)（k = 0..=DEG）
fn cheb(u: f64) -> ([f64; DEG + 1], [f64; DEG + 1]) {
    let mut t = [0.0; DEG + 1];
    let mut dt = [0.0; DEG + 1];
    // U_k（第 2 種）で T_k' = k U_{k-1}
    let mut uk = [0.0; DEG + 1];
    t[0] = 1.0;
    t[1] = u;
    uk[0] = 1.0;
    uk[1] = 2.0 * u;
    for k in 2..=DEG {
        t[k] = 2.0 * u * t[k - 1] - t[k - 2];
        uk[k] = 2.0 * u * uk[k - 1] - uk[k - 2];
    }
    for k in 1..=DEG {
        dt[k] = k as f64 * uk[k - 1];
    }
    (t, dt)
}

impl AimFit {
    /// 当てはめる範囲（絞りの円 |q| ≤ 1）の格子の点。範囲は束によらず同じ（束の光線の範囲に合わせると、瞳の一部だけの
    /// 束では格子の点が全部解けずに当てはめられず、同じ光線が束によって解けたり解けなかったりした）
    pub(crate) fn unit_grid() -> Vec<[f64; 2]> {
        // チェビシェフ点（端を含む）
        let node = |i: usize| -(std::f64::consts::PI * i as f64 / (GRID - 1) as f64).cos();
        (0..GRID)
            .flat_map(|j| (0..GRID).map(move |i| (i, j)))
            // 円の中だけ（角の点は絞り・面の外で解けず、反復の上限まで回っていた）
            .filter(|&(i, j)| node(i).hypot(node(j)) <= 1.0 + 1e-9)
            .map(|(i, j)| [node(i), node(j)])
            .collect()
    }

    /// 当てはめを初期値に使う範囲か（円の少し外までは多項式の外挿で足りる）
    pub(crate) fn covers(q: [f64; 2]) -> bool {
        q[0].hypot(q[1]) <= FIT_REACH
    }

    /// 格子の点 pts（正規化した q、[`Self::unit_grid`]）で解いた v（解けなかった点は None）から当てはめる
    pub(crate) fn new(pts: &[[f64; 2]], v: &[Option<[f64; 2]>]) -> Option<Self> {
        Self::fit([0.0; 2], [1.0; 2], pts, v)
    }

    fn fit(c: [f64; 2], hw: [f64; 2], pts: &[[f64; 2]], v: &[Option<[f64; 2]>]) -> Option<Self> {
        // 解けた点の行（項ごとの値）を列優先に並べ、最小二乗を QR で解く（正規方程式は条件数の 2 乗で効く）
        let ok: Vec<(&[f64; 2], [f64; 2])> = pts
            .iter()
            .zip(v)
            .filter_map(|(p, v)| {
                v.filter(|v| v[0].is_finite() && v[1].is_finite())
                    .map(|v| (p, v))
            })
            .collect();
        let m = ok.len();
        // 光が一部にしか届かず、解けた点が少ないときは、次数を下げる
        let deg = (DEG_MIN..=DEG).rev().find(|&d| m >= 2 * terms(d).count())?;
        let nt = terms(deg).count();
        let mut a = vec![0.0; m * nt];
        for (i, (p, _)) in ok.iter().enumerate() {
            let (tx, _) = cheb((p[0] - c[0]) / hw[0]);
            let (ty, _) = cheb((p[1] - c[1]) / hw[1]);
            for (k, (ia, ib)) in terms(deg).enumerate() {
                a[k * m + i] = tx[ia] * ty[ib];
            }
        }
        let qr = crate::linalg::Qr::from_cols(a, m);
        // チェビシェフ点の上の項は条件数が小さい。対角が潰れていれば（点が偏っている）当てはめない
        let rmax = qr.rdiag().iter().fold(0.0f64, |x, d| x.max(d.abs()));
        if !qr.rdiag().iter().all(|d| d.abs() > 1e-6 * rmax) {
            return None;
        }
        let bx: Vec<f64> = ok.iter().map(|(_, v)| v[0]).collect();
        let by: Vec<f64> = ok.iter().map(|(_, v)| v[1]).collect();
        let (cx, cy) = (qr.solve(&bx), qr.solve(&by));
        if !cx.iter().chain(&cy).all(|x| x.is_finite()) {
            return None;
        }
        let coef = cx.into_iter().zip(cy).map(|(x, y)| [x, y]).collect();
        Some(AimFit { c, hw, deg, coef })
    }

    /// 正規化した q での v と dv/dq（行優先、q は正規化した座標）
    pub(crate) fn eval(&self, q: [f64; 2]) -> ([f64; 2], [f64; 4]) {
        let u = [
            (q[0] - self.c[0]) / self.hw[0],
            (q[1] - self.c[1]) / self.hw[1],
        ];
        let (tx, dtx) = cheb(u[0]);
        let (ty, dty) = cheb(u[1]);
        let mut v = [0.0; 2];
        let mut d = [0.0; 4];
        for ((a, b), c) in terms(self.deg).zip(&self.coef) {
            let (f, fx, fy) = (tx[a] * ty[b], dtx[a] * ty[b], tx[a] * dty[b]);
            v[0] += c[0] * f;
            v[1] += c[1] * f;
            d[0] += c[0] * fx;
            d[1] += c[0] * fy;
            d[2] += c[1] * fx;
            d[3] += c[1] * fy;
        }
        let (sx, sy) = (1.0 / self.hw[0], 1.0 / self.hw[1]);
        (v, [d[0] * sx, d[1] * sy, d[2] * sx, d[3] * sy])
    }
}
