//! 未知数 2 つ・残差 2 つのニュートン法（光線の狙い・視野の条件・実光線の解き）。
//!
//! ヤコビアンは残差の差分（前進か中心）で、刻みは決まった値か未知数の大きさに比べた値。残差が有限でなくなった・
//! ヤコビアンが解けない・歩幅を縮めても進めないときは止め、その理由を返す。N 本の光線を同じ手順でまとめて解ける
//! （残差の関数は N 本を 1 度に求める。光線ごとの手順・結果は 1 本ずつと同じビット）。

use crate::math::solve2;

/// 差分の刻み
#[derive(Debug, Clone, Copy)]
#[doc(hidden)]
pub struct Diff {
    /// 刻み（rel なら max(|v₀|, |v₁|, 1) 倍）
    pub h: f64,
    pub rel: bool,
    /// 中心差分（でなければ前進差分）
    pub central: bool,
}

impl Diff {
    #[doc(hidden)]
    pub const fn fwd(h: f64) -> Diff {
        Diff {
            h,
            rel: false,
            central: false,
        }
    }
}

/// 歩幅の縮め方
#[derive(Debug, Clone, Copy, PartialEq)]
#[doc(hidden)]
pub enum Line {
    /// 縮めない
    Full,
    /// 残差が有限になるまで半分に（min より小さくなったら止める）
    Finite { min: f64 },
    /// 残差が減るまで半分に（min より小さくなったら、有限ならその点を採って止める）
    Decrease { min: f64 },
    /// 残差が有限になるまで半分に（min より小さくなったら止める）。有限になっても、残差が十分に縮まない 1 歩
    /// （[`Sol::steady`]）が出たら止める（初めの点の近くの解だけが要るとき。解の無い目標に長くかけない）
    Steady { min: f64 },
}

/// 解き方
#[derive(Debug, Clone, Copy)]
#[doc(hidden)]
pub struct Newton2 {
    /// 収束: max(|r₀|, |r₁|) <= tol（光線ごとに [`Newton2::solve_lanes`] の tol で変えられる）
    pub tol: f64,
    pub max_it: usize,
    pub diff: Diff,
    pub line: Line,
}

/// 止まった理由
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[doc(hidden)]
pub enum End {
    Converged,
    /// 反復の上限まで回った
    MaxIter,
    /// 残差が有限でない（光線が届かない）
    NotFinite,
    /// ヤコビアンが解けない
    Singular,
    /// 歩幅を縮めても進めない
    Stalled,
}

/// 解（v は最後の点、r はその残差、it は反復の回数、det は最後に求めたヤコビアンの行列式
/// （1 度も求めなければ NaN）、steady は、どの 1 歩も残差を十分に縮め（歩幅を縮めない 1 歩で半分以下。
/// 1 次の関数なら、歩幅 t で 1 − t 倍になるので、1 − t/2 倍以下を求める。[`STEADY_FLOOR`]）、行列式の符号も変わらなかったか。
/// そうでない解は、初めの点の近くの解でなく、折り返しを越えた遠くの解かもしれない
#[derive(Debug, Clone, Copy)]
#[doc(hidden)]
pub struct Sol {
    pub v: [f64; 2],
    pub r: [f64; 2],
    pub it: usize,
    pub end: End,
    pub det: f64,
    pub steady: bool,
}

/// 残差が収束の幅のこの倍以下になったら、縮み方を見ない（丸めで縮まなくなる）
const STEADY_FLOOR: f64 = 1e3;

impl Sol {
    #[doc(hidden)]
    pub fn ok(&self) -> bool {
        self.end == End::Converged
    }
    /// 残差の大きさ（有限でなければ無限大）
    pub(crate) fn err(&self) -> f64 {
        let e = self.r[0].abs().max(self.r[1].abs());
        if e.is_finite() {
            e
        } else {
            f64::INFINITY
        }
    }
}

#[inline]
fn norm(r: [f64; 2]) -> f64 {
    r[0].abs().max(r[1].abs())
}

#[inline]
fn finite(r: [f64; 2]) -> bool {
    r[0].is_finite() && r[1].is_finite()
}

impl Newton2 {
    /// 1 本を解く: f(v) = tgt（残差は f(v) − tgt、ヤコビアンは f の差分）
    #[doc(hidden)]
    pub fn solve(
        &self,
        mut f: impl FnMut([f64; 2]) -> [f64; 2],
        v0: [f64; 2],
        tgt: [f64; 2],
    ) -> Sol {
        let [s] = self.solve_lanes(|v: &[[f64; 2]; 1]| [f(v[0])], [v0], [tgt], [self.tol]);
        s
    }

    /// N 本を同じ手順でまとめて解く（f は N 本の値を 1 度に求める。止まった光線の値も渡すが、結果は使わない）。
    /// tgt・tol は光線ごとの目標と収束の幅
    #[doc(hidden)]
    pub fn solve_lanes<const N: usize>(
        &self,
        f: impl FnMut(&[[f64; 2]; N]) -> [[f64; 2]; N],
        v0: [[f64; 2]; N],
        tgt: [[f64; 2]; N],
        tol: [f64; N],
    ) -> [Sol; N] {
        self.solve_lanes_from(f, v0, None, tgt, tol, [self.max_it; N])
    }

    /// [`Newton2::solve_lanes`] で、初めの点の f の値 q0 が分かっていれば渡し（f を呼び直さない）、反復の上限
    /// max_it を光線ごとに変える（self.max_it は使わない）
    #[doc(hidden)]
    pub fn solve_lanes_from<const N: usize>(
        &self,
        mut f: impl FnMut(&[[f64; 2]; N]) -> [[f64; 2]; N],
        v0: [[f64; 2]; N],
        q0: Option<[[f64; 2]; N]>,
        tgt: [[f64; 2]; N],
        tol: [f64; N],
        max_it: [usize; N],
    ) -> [Sol; N] {
        let res = |q: [[f64; 2]; N]| -> [[f64; 2]; N] {
            std::array::from_fn(|l| [q[l][0] - tgt[l][0], q[l][1] - tgt[l][1]])
        };
        let mut v = v0;
        // q は f の値、r は残差
        let mut q = q0.unwrap_or_else(|| f(&v));
        let mut r = res(q);
        let mut it = [0usize; N];
        let mut det = [f64::NAN; N];
        let mut steady = [true; N];
        let mut end: [Option<End>; N] = [None; N];
        loop {
            for l in 0..N {
                if end[l].is_some() {
                    continue;
                }
                if !finite(r[l]) {
                    end[l] = Some(End::NotFinite);
                } else if norm(r[l]) <= tol[l] {
                    end[l] = Some(End::Converged);
                } else if it[l] >= max_it[l] {
                    end[l] = Some(End::MaxIter);
                }
            }
            if end.iter().all(|e| e.is_some()) {
                break;
            }
            // ヤコビアン（行優先 [∂r₀/∂v₀ ∂r₀/∂v₁; ∂r₁/∂v₀ ∂r₁/∂v₁]）
            let h: [f64; N] = std::array::from_fn(|l| {
                if self.diff.rel {
                    self.diff.h * v[l][0].abs().max(v[l][1].abs()).max(1.0)
                } else {
                    self.diff.h
                }
            });
            let shifted = |c: usize, s: f64| -> [[f64; 2]; N] {
                std::array::from_fn(|l| {
                    let mut a = v[l];
                    if s > 0.0 {
                        a[c] += h[l];
                    } else {
                        a[c] -= h[l];
                    }
                    a
                })
            };
            let jac: [[f64; 4]; N] = if self.diff.central {
                let (xa, xb) = (f(&shifted(0, 1.0)), f(&shifted(0, -1.0)));
                let (ya, yb) = (f(&shifted(1, 1.0)), f(&shifted(1, -1.0)));
                std::array::from_fn(|l| {
                    let d = 2.0 * h[l];
                    [
                        (xa[l][0] - xb[l][0]) / d,
                        (ya[l][0] - yb[l][0]) / d,
                        (xa[l][1] - xb[l][1]) / d,
                        (ya[l][1] - yb[l][1]) / d,
                    ]
                })
            } else {
                let (qx, qy) = (f(&shifted(0, 1.0)), f(&shifted(1, 1.0)));
                std::array::from_fn(|l| {
                    let q = q[l];
                    [
                        (qx[l][0] - q[0]) / h[l],
                        (qy[l][0] - q[0]) / h[l],
                        (qx[l][1] - q[1]) / h[l],
                        (qy[l][1] - q[1]) / h[l],
                    ]
                })
            };
            let mut dv = [[0.0; 2]; N];
            for l in 0..N {
                if end[l].is_some() {
                    continue;
                }
                it[l] += 1;
                let d = jac[l][0] * jac[l][3] - jac[l][1] * jac[l][2];
                steady[l] &= !(d * det[l] < 0.0);
                det[l] = d;
                dv[l] = solve2(jac[l], r[l]);
                if !finite(dv[l]) {
                    end[l] = Some(End::Singular);
                }
            }
            // 歩幅 t を光線ごとに縮めながら次の点を探す（決まった光線は done）
            let mut t = [1.0f64; N];
            let mut done: [bool; N] = std::array::from_fn(|l| end[l].is_some());
            while !done.iter().all(|&d| d) {
                let vn: [[f64; 2]; N] =
                    std::array::from_fn(|l| [v[l][0] - t[l] * dv[l][0], v[l][1] - t[l] * dv[l][1]]);
                let qn = f(&vn);
                let rn = res(qn);
                for l in 0..N {
                    if done[l] {
                        continue;
                    }
                    let accept = match self.line {
                        Line::Full => true,
                        Line::Finite { .. } | Line::Steady { .. } => finite(rn[l]),
                        Line::Decrease { min } => norm(rn[l]) < norm(r[l]) || t[l] < min,
                    };
                    if accept {
                        done[l] = true;
                        let ne = norm(rn[l]);
                        if !(ne <= (1.0 - 0.5 * t[l]) * norm(r[l]) || ne <= STEADY_FLOOR * tol[l]) {
                            steady[l] = false;
                            if matches!(self.line, Line::Steady { .. }) {
                                end[l] = Some(End::Stalled);
                            }
                        }
                        match self.line {
                            Line::Decrease { min } => {
                                if finite(rn[l]) {
                                    v[l] = vn[l];
                                    q[l] = qn[l];
                                    r[l] = rn[l];
                                }
                                if t[l] < min {
                                    end[l] = Some(End::Stalled);
                                }
                            }
                            _ => {
                                v[l] = vn[l];
                                q[l] = qn[l];
                                r[l] = rn[l];
                            }
                        }
                        continue;
                    }
                    t[l] *= 0.5;
                    if let Line::Finite { min } | Line::Steady { min } = self.line {
                        if t[l] < min {
                            done[l] = true;
                            end[l] = Some(End::Stalled);
                        }
                    }
                }
            }
        }
        std::array::from_fn(|l| {
            let e = end[l].unwrap_or_else(|| {
                if !finite(r[l]) {
                    End::NotFinite
                } else if norm(r[l]) <= tol[l] {
                    End::Converged
                } else {
                    End::MaxIter
                }
            });
            Sol {
                v: v[l],
                r: r[l],
                it: it[l],
                end: e,
                det: det[l],
                steady: steady[l],
            }
        })
    }
}
