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

/// 1 本の光線の解き始め: 目標 tgt、初期値 v、固定の逆ヤコビアン dv/dq m（行優先。None ならはじめからニュートン法）、
/// 当てはめの初期値で追跡できなかったときに戻る初期値 v0（近軸）
#[derive(Clone, Copy)]
pub(crate) struct AimStart {
    pub tgt: [f64; 2],
    pub v: [f64; 2],
    pub m: Option<[f64; 4]>,
    pub v0: [f64; 2],
    /// v が瞳の中心の枝（[`Branch`]）にあると分かっているか
    pub sure: bool,
}

impl AimStart {
    pub(crate) fn new(tgt: [f64; 2], v: [f64; 2], m: Option<[f64; 4]>, v0: [f64; 2]) -> Self {
        AimStart {
            tgt,
            v,
            m,
            v0,
            sure: false,
        }
    }
    /// 瞳の中心の枝にある、解けた隣の光線の座標 v から
    pub(crate) fn near(tgt: [f64; 2], v: [f64; 2]) -> Self {
        AimStart {
            sure: true,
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
    /// この枝にあると分かっている点から始めたか（[`AimStart::sure`]）
    pub sure: bool,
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
    /// 初めから向こう側にいることもあるので、瞳の中心とつながることも確かめる
    pub(crate) fn holds(&self, q: impl Fn([f64; 2]) -> [f64; 2], a: &AimSol) -> bool {
        if !self.known() {
            return true;
        }
        let near = || a.sure || self.c[0].is_nan() || self.mild(a) || self.joined(&q, a.v);
        a.steady && !(a.det * self.det < 0.0) && near()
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

    /// 瞳の中心から v までの線分の上で、行列式の符号が変わらないか。隣り合う点で行列式の大きさが 2 倍を超えて違えば、
    /// 折り返し（行列式 0）が間にあるかもしれないので、間の点も見る（等間隔に見るだけでは、続けて 2 回折り返す細い帯を
    /// 飛び越す）
    fn joined(&self, q: &impl Fn([f64; 2]) -> [f64; 2], v: [f64; 2]) -> bool {
        let at = |t: f64| {
            let p = [
                self.c[0] + t * (v[0] - self.c[0]),
                self.c[1] + t * (v[1] - self.c[1]),
            ];
            let (_, j) = jac_at(q, p, self.h);
            (j[0] * j[3] - j[1] * j[2]) / self.det
        };
        let (mut t0, mut d0) = (0.0, 1.0);
        // これから見る点 (t, 行列式の比, 割った回数)。最後が次の点
        let mut todo: Vec<(f64, f64, u32)> = (1..=PATH)
            .rev()
            .map(|k| k as f64 / PATH as f64)
            .map(|t| (t, at(t), 0))
            .collect();
        while let Some(&(t, d, depth)) = todo.last() {
            if !(d > 0.0) {
                return false;
            }
            if d <= 2.0 * d0 && d0 <= 2.0 * d {
                (t0, d0) = (t, d);
                todo.pop();
            } else if depth == PATH_DEPTH {
                return false;
            } else {
                let m = 0.5 * (t0 + t);
                if let Some(x) = todo.last_mut() {
                    x.2 += 1;
                }
                todo.push((m, at(m), depth + 1));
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
        let nw = Newton2 {
            tol,
            max_it: 60,
            diff: Diff::fwd(self.h),
            line: NEAR,
        };
        let mut v = v0;
        let mut t: f64 = 0.0;
        let mut dt: f64 = dt0;
        while t < 1.0 {
            let tn = (t + dt).min(1.0);
            let tg = [t0[0] + tn * (t1[0] - t0[0]), t0[1] + tn * (t1[1] - t0[1])];
            let s = nw.solve(&q, v, tg);
            if s.ok() && s.steady && !(s.det * self.det < 0.0) {
                v = s.v;
                t = tn;
                dt = (dt * 1.5).min(0.25);
            } else {
                dt *= 0.5;
                if dt < dt_min {
                    return None;
                }
            }
        }
        Some(v)
    }
}

/// 点 v での q と ∂q/∂v（行優先、刻み h の前進差分）
fn jac_at(q: impl Fn([f64; 2]) -> [f64; 2], v: [f64; 2], h: f64) -> ([f64; 2], [f64; 4]) {
    let (a, x, y) = (q(v), q([v[0] + h, v[1]]), q([v[0], v[1] + h]));
    let j = [
        (x[0] - a[0]) / h,
        (y[0] - a[0]) / h,
        (x[1] - a[1]) / h,
        (y[1] - a[1]) / h,
    ];
    (a, j)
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
            sure: st[l].sure,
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
        sure: st[l].sure && !matches!(ph[l], Phase::Newton(_, None, _)),
    })
}

/// 固定の逆ヤコビアンで解けた光線の ∂q/∂v の行列式の代わり（符号は逆行列の行列式と同じ）
fn fixed_det(a: &AimStart) -> f64 {
    a.m.map_or(f64::NAN, |m| m[0] * m[3] - m[1] * m[2])
}

/// 正規化した絞りの座標 (qx, qy) → 入射瞳の座標 v の多項式（チェビシェフ多項式の積、全次数 DEG 以下）
#[derive(Debug)]
pub(crate) struct AimFit {
    c: [f64; 2],
    hw: [f64; 2],
    /// 係数（項ごとに vx, vy）
    coef: Vec<[f64; 2]>,
}

const DEG: usize = 8;
/// 当てはめに使う格子の一辺の点数
pub(crate) const GRID: usize = 16;
/// 当てはめを初期値に使う |q| の上限
const FIT_REACH: f64 = 1.05;

fn terms() -> impl Iterator<Item = (usize, usize)> {
    (0..=DEG).flat_map(|d| (0..=d).map(move |a| (a, d - a)))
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
        let nt = terms().count();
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
        if m < 2 * nt {
            return None;
        }
        let mut a = vec![0.0; m * nt];
        for (i, (p, _)) in ok.iter().enumerate() {
            let (tx, _) = cheb((p[0] - c[0]) / hw[0]);
            let (ty, _) = cheb((p[1] - c[1]) / hw[1]);
            for (k, (ia, ib)) in terms().enumerate() {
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
        Some(AimFit { c, hw, coef })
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
        for ((a, b), c) in terms().zip(&self.coef) {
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
