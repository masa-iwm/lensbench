//! 相対照度と実効 F ナンバー: 像点に届く光束の、像空間の向きの広がり（射影立体角）から求める
//!
//! 像点 x₀（視野のその波長の主光線が像面に当たる点）に届く光線の、像空間の向きの像面の接平面への成分 u = (L, M) の範囲の
//! 面積が射影立体角 Ωp で、像面の照度は物体の輝度が一様なら Ωp に比例する（輝度は光線に沿って保たれる）。けられ係数は
//! 使わない。
//!
//! 像点 x₀ に向き u で入る光線は 1 本に決まる（光線は逆にもたどれる）ので、u を先に決めて物体空間の光線を解き（[`Cone::solve`]）、
//! その光線の瞳の点 p(u) を見る。主光線の向き u₀ から放射状に外へ、瞳の縁 |p| = 1 か、光線が届かなくなる所か、面の開口で
//! けられる所までの長さを求めて、光束の縁とする。瞳の点を先に決めて像点に着く視野を解くと、収差の大きい系では解が何枚も
//! あって（1 つの瞳の点を通る別々の視野の光が同じ像点に着く）、縁の点ごとに別の解に落ち、面積が丸めで大きく変わった。
//!
//! - 数えるのは主光線の向きから瞳の縁を越えずにつながる光。縁の外でもう一度瞳を通る光は数えない（[`ExitCone::beyond`]）
//! - 開口が光束の縁の内側だけをさえぎる分（中心の遮蔽）は引かない
//!
//! 系に瞳のアポダイゼーションがあれば、面積の代わりに、瞳の点の光量の重み A²（振幅 A、[`ApodMap`]）を掛けた積分
//! ∫ A² dΩp を使う（像面の照度は届く光の量に比例する。スポットの重みと同じ）。OpticStudio の
//! Relative Illumination・RELI・EFNO は A⁴ に当たる値を出すが、合わせない。
//!
//! 1 つの物体点からの光束の向き（像点はばらつく）で測ると、照度は収差の分だけずれる（照合の系で 3e-3）。

use lensbench_core::error::Result;
use lensbench_core::invalid;
use lensbench_core::math::*;
use lensbench_core::pupil::ApodMap;
use lensbench_core::system::{FieldSel, System};
use lensbench_core::trace::RayOut;

/// 縁の点の数の既定（面積は周期関数の台形則なので、滑らかな縁では点の数とともに指数で収束する。縁に角や段がある所
/// （けられ・届かない光の境目）は台形則では 1/n² か 1/n の誤差が残るので、そこだけ点を足す。[`corner_excess`]）
pub const RIM_POINTS: usize = 128;

/// 縁の角の近くの 1 つの区間に許す誤差（面積に対する比）と、区間を半分にする回数の上限
const CORNER_TOL: f64 = 1e-5;
const CORNER_DEPTH: usize = 10;

/// 残差（像点のずれは [`Cone::sx`] の比、向きは [`Cone::t`] の単位、瞳は正規化瞳座標）がこれより小さければ解けた
const TOL: f64 = 1e-13;

/// 残差が縮まなくなっても、これより小さければ丸めの大きさで止まったものとして解けたことにする
const ACCEPT: f64 = 1e-9;

/// 差分の刻み（[`Cone::ray`] の座標）
const DIFF: f64 = 1e-6;
const DIFF_MIN: f64 = 1e-11;

/// 微分を割線で直す 1 歩の大きさの下限
const MIN_MOVE: f64 = 1e-11;

/// ニュートン法の回数の上限と、そのうち差分で微分を作り直す回数の上限。FAR は離れた光線から、NEAR は順にたどるとき
/// （解けなければ歩みを縮めるので、早くあきらめるほうが速く確か）
const FAR: (usize, usize) = (30, 8);
const NEAR: (usize, usize) = (8, 2);

/// 1 歩が届かない光線に入ったとき、歩幅を半分にして戻る下限
const MIN_STEP: f64 = 1.0 / 64.0;

/// けられ・届かなくなる境目を二分法で詰める幅（主光線から縁までの長さに対する比）
const EDGE_TOL: f64 = 1e-8;

/// 縁へ 1 度で解いた光線（[`Cone::rim`]）を信じる、線形の見積もりとの比の範囲。瞳の点の半径が向きの長さにほぼ比例して
/// いれば、途中で縁を越えて戻ることは無い。外れたら全部の向きを中心から順にたどる
const LINEAR: std::ops::RangeInclusive<f64> = 0.5..=2.0;

/// たどるときの 1 歩の、像空間の向き（方向余弦）での上限
const MARCH_U: f64 = 0.05;

/// たどるときの 1 歩の、光線の座標（[`Cone::ray`]）での上限
const MARCH_Q: f64 = 0.25;

/// たどる歩みのうち、上限に対してこれより小さい歩みと、その回数の上限（段をまたぐまで）。境目へ半分ずつ近づくなら 20 回ほどで
/// 詰まる。面をかすめる光線の近くでは、丸めの大きさの歩みだけが解けて、少しも進まないまま続くことがある
const TINY: f64 = 1e-4;
const TINY_STEPS: usize = 32;

/// 縁の外でもう一度瞳を通る光を探す範囲（正規化瞳の半径の 2 乗と、歩みの数）
const BEYOND_R2: f64 = 4.0;
const BEYOND_STEPS: usize = 64;

/// 縁へ 1 度で解けた視野で、縁の外を見る向きの数
const BEYOND_DIRS: usize = 8;

/// 面の形の段をまたぐときに試す、向き v の進み（小さい順）と、またぐ前後の光線の座標の差の上限、1 つの向きでまたぐ回数の上限
const HOP: [f64; 4] = [1e-4, 1e-3, 4e-3, 1.6e-2];
const HOP_Q: f64 = 0.1;
const HOPS: usize = 16;

/// 像点に届く光束（[`beam_cone`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExitCone {
    /// 射影立体角 × 像空間の屈折率の 2 乗（アポダイゼーションがあれば光量の重み付き）
    pub area: f64,
    /// 縁の外に、もう一度瞳を通って像点に届く光がある（area に数えていない）
    pub beyond: bool,
}

/// 物体空間の 1 本の光線と、その行き先
#[derive(Clone, Copy)]
struct Pt {
    /// 光線の座標（[`Cone::ray`]）
    q: [f64; 4],
    /// [像点の x・y のずれ（[`Cone::sx`] の比）, 向き v の 2 成分（[`Cone::t`]）, 正規化瞳座標の 2 成分]
    f: [f64; 6],
    /// 面の開口でけられた
    vig: bool,
    /// f の q での微分（差分で作り、進むごとに割線で直す）
    j: [[f64; 4]; 6],
}

impl Pt {
    fn radius2(&self) -> f64 {
        self.f[4] * self.f[4] + self.f[5] * self.f[5]
    }
    fn len(&self) -> f64 {
        self.f[2].hypot(self.f[3])
    }

    /// e の側へ向きを広げるときの、光線の座標の動く方向（単位ベクトル）と、向きの長さに対する速さ
    fn tangent(&self, e: [f64; 2]) -> Option<([f64; 4], f64)> {
        let g = solve4(Goal::Dir(e).rows(self), [0.0, 0.0, e[0], e[1]])?;
        let n = g.iter().map(|v| v * v).sum::<f64>().sqrt();
        (n > 0.0 && n.is_finite()).then(|| (g.map(|v| v / n), n))
    }
}

/// 像点に着く光線のうち、どれを解くか
#[derive(Clone, Copy)]
enum Goal {
    /// 向き v の光線
    Dir([f64; 2]),
    /// 主光線から単位ベクトル e の側の向きの、瞳の縁を通る光線
    Rim([f64; 2]),
    /// e の側の向きの光線のうち、光線の座標が from から単位ベクトル dir の向きに step だけ進んだもの
    Along {
        e: [f64; 2],
        from: [f64; 4],
        dir: [f64; 4],
        step: f64,
    },
}

impl Goal {
    fn residual(&self, q: &[f64; 4], f: &[f64; 6]) -> [f64; 4] {
        match self {
            Goal::Dir(v) => [f[0], f[1], f[2] - v[0], f[3] - v[1]],
            Goal::Rim(e) => [
                f[0],
                f[1],
                e[0] * f[3] - e[1] * f[2],
                0.5 * (f[4] * f[4] + f[5] * f[5] - 1.0),
            ],
            Goal::Along { e, from, dir, step } => [
                f[0],
                f[1],
                e[0] * f[3] - e[1] * f[2],
                (0..4).map(|i| dir[i] * (q[i] - from[i])).sum::<f64>() - step,
            ],
        }
    }
    fn rows(&self, pt: &Pt) -> [[f64; 4]; 4] {
        let j = &pt.j;
        match self {
            Goal::Dir(_) => [j[0], j[1], j[2], j[3]],
            Goal::Rim(e) => [
                j[0],
                j[1],
                std::array::from_fn(|c| e[0] * j[3][c] - e[1] * j[2][c]),
                std::array::from_fn(|c| pt.f[4] * j[4][c] + pt.f[5] * j[5][c]),
            ],
            Goal::Along { e, dir, .. } => [
                j[0],
                j[1],
                std::array::from_fn(|c| e[0] * j[3][c] - e[1] * j[2][c]),
                *dir,
            ],
        }
    }
}

/// 連立一次方程式 a x = b（部分ピボットの消去）。特異なら None
fn solve4(mut a: [[f64; 4]; 4], mut b: [f64; 4]) -> Option<[f64; 4]> {
    for c in 0..4 {
        let p = (c..4).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..4 {
            let m = a[r][c] / a[c][c];
            for k in c..4 {
                a[r][k] -= m * a[c][k];
            }
            b[r] -= m * b[c];
        }
    }
    let mut x = [0.0; 4];
    for c in (0..4).rev() {
        let s: f64 = (c + 1..4).map(|k| a[c][k] * x[k]).sum();
        x[c] = (b[c] - s) / a[c][c];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

fn max_abs(e: &[f64; 4]) -> f64 {
    e.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// 像点 x₀ に届く光線を、像空間の向きから解く道具
struct Cone<'a> {
    trace: &'a (dyn Fn(V3, V3) -> RayOut + Sync),
    pupil: &'a (dyn Fn(V3, V3) -> Option<[f64; 2]> + Sync),
    /// 像点と、そこからのずれの単位 [mm]
    x0: [f64; 2],
    sx: f64,
    /// 像面の x₀ での接平面の正規直交基底と、主光線の向きの成分
    e: [V3; 2],
    u0: [f64; 2],
    /// 向きの成分 u = u₀ + t v（t は行優先の 2×2）と、その逆行列。瞳の縁がおよそ |v| = 1 の円になるように選ぶ
    t: [f64; 4],
    ti: [f64; 4],
    /// 主光線の方向と、それに垂直な 2 軸、光線の位置を測る中心（主光線の上の、面 1 の頂点に近い点）、位置の座標の単位
    k0: V3,
    b: [V3; 2],
    o: V3,
    l: f64,
    /// 光線の始まり: 有限物体は物体面（原点と法線）の上、無限遠は面 1 の変換の前の原点に最も近い点
    plane: Option<(V3, V3)>,
    o1: V3,
}

impl Cone<'_> {
    /// 座標 q の物体空間の光線（始まりの点と方向、大域）: 方向は主光線の方向のまわりの平射投影 (q₂, q₃)、位置は中心を
    /// 通り光線に垂直な面の上の (q₀, q₁)・l。物体の点や視野の値を通さないので、広い視野・遠い物体でも刻みの大きさが
    /// 変わらない
    fn ray(&self, q: &[f64; 4]) -> (V3, V3) {
        let (c, d) = (0.5 * q[2], 0.5 * q[3]);
        let r2 = c * c + d * d;
        let side = add(scale(self.b[0], 2.0 * c), scale(self.b[1], 2.0 * d));
        let k = scale(add(scale(self.k0, 1.0 - r2), side), 1.0 / (1.0 + r2));
        // 主光線の方向を k へ移す最小の回転で、2 軸を移す
        let m = add(self.k0, k);
        let g = 1.0 / (1.0 + dot(self.k0, k));
        let axis = |b: V3| sub(b, scale(m, g * dot(k, b)));
        let at = add(
            self.o,
            add(
                scale(axis(self.b[0]), q[0] * self.l),
                scale(axis(self.b[1]), q[1] * self.l),
            ),
        );
        let s = match self.plane {
            Some((o, n)) => dot(n, sub(o, at)) / dot(n, k),
            None => dot(sub(self.o1, at), k),
        };
        (add(at, scale(k, s)), k)
    }

    /// 光線 q の行き先。像面か絞りまで届かなければ None
    fn eval(&self, q: &[f64; 4]) -> Option<([f64; 6], bool)> {
        let (p, k) = self.ray(q);
        let r = (self.trace)(p, k);
        if r.status.surf().is_some() || !r.xyz[0].is_finite() {
            return None;
        }
        let a = (self.pupil)(p, k)?;
        let u = [0, 1].map(|i| dot(r.lmn, self.e[i]) - self.u0[i]);
        let f = [
            (r.xyz[0] - self.x0[0]) / self.sx,
            (r.xyz[1] - self.x0[1]) / self.sx,
            self.ti[0] * u[0] + self.ti[1] * u[1],
            self.ti[2] * u[0] + self.ti[3] * u[1],
            a[0],
            a[1],
        ];
        f.iter().all(|v| v.is_finite()).then_some((f, r.vig != 0))
    }

    /// 中心差分の微分。両側の傾きが合わない・届かないときは刻みを縮める: 全反射・面から外れる境目では行き先が
    /// 平方根のように変わり、境目までの距離より大きい刻みでは傾きを誤る
    fn diff(&self, q: &[f64; 4], f: &[f64; 6]) -> Option<[[f64; 4]; 6]> {
        let mut j = [[0.0; 4]; 6];
        for c in 0..4 {
            let mut h = DIFF;
            let (a, b) = loop {
                let at = |d: f64| {
                    let mut a = *q;
                    a[c] += d;
                    self.eval(&a).map(|g| g.0)
                };
                let last = h <= DIFF_MIN;
                match (at(h), at(-h)) {
                    (Some(a), Some(b)) => {
                        let most = |g: &dyn Fn(usize) -> f64| {
                            (0..4).fold(0.0f64, |m, r| m.max(g(r).abs()))
                        };
                        let bent =
                            most(&|r| a[r] - 2.0 * f[r] + b[r]) > 0.1 * most(&|r| a[r] - b[r]);
                        if last || !bent {
                            break (a, b);
                        }
                    }
                    (Some(a), None) if last => {
                        break (a, std::array::from_fn(|r| 2.0 * f[r] - a[r]))
                    }
                    (None, Some(b)) if last => {
                        break (std::array::from_fn(|r| 2.0 * f[r] - b[r]), b)
                    }
                    (None, None) if last => return None,
                    _ => (),
                }
                h *= 0.03;
            };
            for r in 0..6 {
                j[r][c] = (a[r] - b[r]) / (2.0 * h);
            }
        }
        Some(j)
    }

    /// 主光線のまわりの、瞳の大きさの刻みで取った中心差分の微分（縁までの見通しに使う）。面の頂点がとがっている系
    /// （奇数次の項・アキシコン）では、細かい差分は頂点の尖りだけを見て向きを誤る
    fn coarse(&self, q: &[f64; 4]) -> Option<[[f64; 4]; 6]> {
        let mut j = [[0.0; 4]; 6];
        for c in 0..4 {
            let mut h = if c < 2 { 0.5 } else { 1e-2 };
            let (a, b) = loop {
                let at = |s: f64| {
                    let mut a = *q;
                    a[c] += s * h;
                    self.eval(&a).map(|g| g.0)
                };
                if let (Some(a), Some(b)) = (at(1.0), at(-1.0)) {
                    break (a, b);
                }
                h *= 0.25;
                if h < DIFF {
                    return None;
                }
            };
            for r in 0..6 {
                j[r][c] = (a[r] - b[r]) / (2.0 * h);
            }
        }
        Some(j)
    }

    /// from から始めて goal の光線を解く。1 歩ごとに微分を割線で直し（ブロイデン法、1 歩 1 本）、残差が半分に縮まなければ
    /// 差分で作り直す
    fn solve(&self, from: &Pt, goal: Goal, (max_it, max_diff): (usize, usize)) -> Option<Pt> {
        let mut at = *from;
        let mut e = goal.residual(&at.q, &at.f);
        let mut fresh = false;
        let mut rebuilt = 0;
        for _ in 0..max_it {
            let n = max_abs(&e);
            if n < TOL {
                return Some(at);
            }
            let step = solve4(goal.rows(&at), e.map(|v| -v));
            let mut next = None;
            if let Some(dq) = step {
                let mut s = 1.0;
                while s >= MIN_STEP {
                    let q = std::array::from_fn(|i| at.q[i] + s * dq[i]);
                    if let Some((f, vig)) = self.eval(&q) {
                        let en = goal.residual(&q, &f);
                        // 作り直した微分でも縮まなければ、縮むまで戻る
                        if !fresh || max_abs(&en) < n || n <= ACCEPT {
                            next = Some((q, f, vig, en));
                            break;
                        }
                    }
                    s *= 0.5;
                }
            }
            let mut good = false;
            if let Some((q, f, vig, en)) = next {
                let nn = max_abs(&en);
                if !(nn <= 0.5 * n) && nn.min(n) <= ACCEPT {
                    return Some(if nn < n { Pt { q, f, vig, ..at } } else { at });
                }
                good = nn <= 0.5 * n;
                if nn < n {
                    let d: [f64; 4] = std::array::from_fn(|i| q[i] - at.q[i]);
                    let d2: f64 = d.iter().map(|v| v * v).sum();
                    // 丸めの大きさの 1 歩では傾きが分からない
                    let rows = if d2 > MIN_MOVE * MIN_MOVE { 0..6 } else { 0..0 };
                    for r in rows {
                        let jd: f64 = (0..4).map(|c| at.j[r][c] * d[c]).sum();
                        let w = (f[r] - at.f[r] - jd) / d2;
                        for c in 0..4 {
                            at.j[r][c] += w * d[c];
                        }
                    }
                    (at.q, at.f, at.vig, e) = (q, f, vig, en);
                }
            }
            if good {
                fresh = false;
            } else if (fresh && next.is_none()) || rebuilt == max_diff {
                return None;
            } else {
                at.j = self.diff(&at.q, &at.f)?;
                fresh = true;
                rebuilt += 1;
            }
        }
        None
    }

    fn at(&self, from: &Pt, e: [f64; 2], t: f64, limit: (usize, usize)) -> Option<Pt> {
        self.solve(from, Goal::Dir([e[0] * t, e[1] * t]), limit)
    }

    /// 主光線 c から e の側の縁の光線を 1 度で解く。向きと瞳の点の関係が線形に近いときだけ（[`LINEAR`]）
    fn rim(&self, c: &Pt, e: [f64; 2]) -> Option<Pt> {
        let q = solve4(Goal::Dir(e).rows(c), [0.0, 0.0, e[0], e[1]])?;
        let (f, vig) = self.eval(&q)?;
        let r = self.solve(&Pt { q, f, vig, j: c.j }, Goal::Rim(e), FAR)?;
        let t = r.f[2] * e[0] + r.f[3] * e[1];
        // 縁での瞳の半径の、向きの長さでの微分（比例なら 1/t）
        let d = solve4(Goal::Dir(e).rows(&r), [0.0, 0.0, e[0], e[1]])?;
        let dp = [4, 5].map(|i| (0..4).map(|c| r.j[i][c] * d[c]).sum::<f64>());
        let slope = r.f[4] * dp[0] + r.f[5] * dp[1];
        (LINEAR.contains(&t) && LINEAR.contains(&(slope * t))).then_some(r)
    }

    /// ok が真の lo と偽の hi の間の境目を二分法で詰め、真の側の端を返す
    fn bisect(&self, mut lo: Pt, mut hi: Pt, e: [f64; 2], ok: impl Fn(&Pt) -> bool) -> Pt {
        let (mut a, mut b) = (lo.len(), hi.len());
        let tol = EDGE_TOL * b;
        while b - a > tol {
            let m = 0.5 * (a + b);
            let Some(p) = [&lo, &hi].into_iter().find_map(|p| self.at(p, e, m, FAR)) else {
                break;
            };
            if ok(&p) {
                (lo, a) = (p, m);
            } else {
                (hi, b) = (p, m);
            }
        }
        lo
    }

    /// 内側から順の光線 pts の、けられない一番外の光線（最後の光線がけられていなければそれ。内側だけのけられは数えない）
    fn unclipped(&self, pts: &[Pt], e: [f64; 2]) -> Pt {
        let k = pts.iter().rposition(|p| !p.vig).unwrap_or(0);
        if k + 1 >= pts.len() {
            return pts[k];
        }
        self.bisect(pts[k], pts[k + 1], e, |p| !p.vig)
    }

    /// 光線 at のすぐ先（向き v で [`HOP`] だけ外）の、近くの光線。面の形に段があると（Zernike の面の正規化半径の外で項が
    /// 切れるなど）、光線の座標をどれだけ小さく動かしても行き先が跳ぶが、像点に入る向きから見れば光線は続いている。
    /// 向きの隙間か光線の跳びが大きいものは、別の道を通る光なので採らない
    fn hop(&self, at: &Pt, e: [f64; 2], dir: [f64; 4], end: f64) -> Option<Pt> {
        let t = at.len();
        HOP.iter().filter(|&&d| t + d < end).find_map(|&d| {
            [1e-6, 1e-3, 1e-2, 3e-2].iter().find_map(|&h| {
                let q = std::array::from_fn(|i| at.q[i] + h * dir[i]);
                let (f, vig) = self.eval(&q)?;
                let j = self.diff(&q, &f)?;
                let p = self.at(&Pt { q, f, vig, j }, e, t + d, FAR)?;
                let j = self.diff(&p.q, &p.f)?;
                let far = (0..4).map(|i| (p.q[i] - at.q[i]).powi(2)).sum::<f64>();
                (far < HOP_Q * HOP_Q).then_some(Pt { j, ..p })
            })
        })
    }

    /// 縁まで 1 度で解けた向きの、光束の縁
    fn edge(&self, c: &Pt, rim: Pt, e: [f64; 2]) -> Option<Pt> {
        if !rim.vig {
            return Some(rim);
        }
        const N: usize = 8;
        let (t, mut pts) = (rim.len(), vec![rim]);
        for i in (1..N).rev() {
            let p = self.at(pts.last()?, e, t * i as f64 / N as f64, FAR)?;
            pts.push(p);
            if !p.vig {
                break;
            }
        }
        if pts.last()?.vig {
            pts.push(*c);
        }
        pts.reverse();
        Some(self.unclipped(&pts, e))
    }

    /// at から e の側へ順にたどる歩み
    fn path(&self, at: Pt, e: [f64; 2]) -> Path {
        let d = [
            self.t[0] * e[0] + self.t[1] * e[1],
            self.t[2] * e[0] + self.t[3] * e[1],
        ];
        let du = d[0].hypot(d[1]);
        // 像面に沿う向き（|u| = 1）まで
        let (b, a) = (self.u0[0] * d[0] + self.u0[1] * d[1], du * du);
        let g = 1.0 - self.u0[0].powi(2) - self.u0[1].powi(2);
        let end = ((b * b + a * g).sqrt() - b) / a;
        Path::new(at, (MARCH_U / du).min(0.125), end)
    }

    /// 光線 at（瞳の縁か、その外）から e の側へさらに外の、瞳から大きく外れるまでの間に、もう一度瞳を通る光があるか
    fn returns(&self, mut path: Path, e: [f64; 2]) -> bool {
        for _ in 0..BEYOND_STEPS {
            let Some(s) = path.next(self, e) else {
                return false;
            };
            path.past = Some(s);
            let r2 = s.at.radius2();
            if r2 < 1.0 && !s.at.vig {
                return true;
            }
            if r2 > BEYOND_R2 {
                return false;
            }
        }
        false
    }

    /// 主光線 c から e の側へ順にたどった光線（最後が光束の縁）と、縁の外でもう一度瞳を通る光があるか（look のとき）
    fn march(&self, c: &Pt, e: [f64; 2], look: bool) -> (Vec<Pt>, bool) {
        let mut path = self.path(*c, e);
        while let Some(s) = path.next(self, e) {
            if s.at.radius2() <= 1.0 {
                path.pts.push(s);
                continue;
            }
            let last = path.pts[path.pts.len() - 1];
            let (a, b) = (last.at.len(), s.at.len());
            let rim = self.solve(&s.at, Goal::Rim(e), NEAR).filter(|r| {
                let v = r.f[2] * e[0] + r.f[3] * e[1];
                v >= a && v <= b
            });
            let rim = rim.unwrap_or_else(|| last.until(self, e, |p| p.radius2() <= 1.0));
            path.pts.push(Step::stop(rim));
            path.past = Some(s);
            break;
        }
        let mut pts = std::mem::take(&mut path.pts);
        let beyond =
            look && path.past.is_some_and(|s| s.at.radius2() <= BEYOND_R2) && self.returns(path, e);
        // けられない一番外の光線（最後の光線がけられていなければそれ。内側だけのけられは数えない）
        let k = pts.iter().rposition(|s| !s.at.vig).unwrap_or(0);
        if k + 1 < pts.len() {
            let edge = pts[k].until(self, e, |p| !p.vig);
            pts.truncate(k + 1);
            pts.push(Step::stop(edge));
        }
        (pts.into_iter().map(|s| s.at).collect(), beyond)
    }

    /// 縁までの光線 pts（内側から順、最後が縁）の、向きの長さの比 ts（昇順、0 から 1）の点の瞳座標。面の形の段のすぐ近く
    /// などで解けない点は両隣の間を直線でつなぐ。1/4 を超える点が解けなければ誤り
    fn inside(&self, pts: &[Pt], e: [f64; 2], ts: &[f64]) -> Result<Vec<[f64; 2]>> {
        let rim = &pts[pts.len() - 1];
        let len = rim.len();
        let at = |p: &Pt| [p.f[4], p.f[5]];
        let mut known = vec![(0.0, at(&pts[0]))];
        let mut last = pts[0];
        for &t in ts {
            let k = pts.partition_point(|p| p.len() < t * len).max(1);
            let near = &pts[k - 1];
            let near = if near.len() > last.len() { near } else { &last };
            let hit = [near, &pts[k], &pts[0], rim]
                .into_iter()
                .find_map(|p| self.at(p, e, t * len, FAR));
            if let Some(p) = hit {
                known.push((t, at(&p)));
                last = p;
            }
        }
        let missing = ts.len() + 1 - known.len();
        if 4 * missing > ts.len() {
            invalid!(
                "{missing} of {} rays inside the beam can't be solved to reach the image point, so the illumination can't be weighted by the apodization",
                ts.len()
            );
        }
        known.push((1.0, at(rim)));
        Ok(ts
            .iter()
            .map(|&t| {
                let i = known.partition_point(|k| k.0 < t);
                let ((a, p), (b, q)) = (known[i - 1], known[i]);
                let g = (t - a) / (b - a);
                [0, 1].map(|x| p[x] + g * (q[x] - p[x]))
            })
            .collect())
    }
}

/// たどった光線と、そこから次の光線への進み方（光線の座標の単位ベクトルと長さ）
#[derive(Clone, Copy)]
struct Step {
    at: Pt,
    dir: [f64; 4],
    len: f64,
}

impl Step {
    fn stop(at: Pt) -> Step {
        Step {
            at,
            dir: [0.0; 4],
            len: 0.0,
        }
    }

    fn go(&self, cone: &Cone, start: &Pt, e: [f64; 2], step: f64) -> Option<Pt> {
        let (from, dir) = (self.at.q, self.dir);
        cone.solve(start, Goal::Along { e, from, dir, step }, NEAR)
    }

    /// 次の光線までの間で、ok が真から偽に変わる境目の光線（真の側）
    fn until(&self, cone: &Cone, e: [f64; 2], ok: impl Fn(&Pt) -> bool) -> Pt {
        let (mut lo, mut a, mut b) = (self.at, 0.0, self.len);
        while b - a > EDGE_TOL * self.len {
            let m = 0.5 * (a + b);
            match self.go(cone, &lo, e, m).filter(&ok) {
                Some(p) => (lo, a) = (p, m),
                None => b = m,
            }
        }
        lo
    }
}

/// 1 つの向きを、主光線から外へ順にたどる歩み。歩みは向きの長さ t でなく光線の座標の道のりで測る: 面をかすめる光線の
/// 近くでは、向きがほとんど変わらないまま光線が大きく動き、t で刻むと解けない
struct Path {
    pts: Vec<Step>,
    /// 縁を越えた後の最後の光線
    past: Option<Step>,
    /// 次の歩みの長さ（0 は始めたばかり）
    len: f64,
    max: f64,
    end: f64,
    /// 面の形の段をまたいだ回数と、その後の小さい歩みの数
    hops: usize,
    tiny: usize,
}

impl Path {
    fn new(c: Pt, max: f64, end: f64) -> Path {
        Path {
            pts: vec![Step::stop(c)],
            past: None,
            len: 0.0,
            max,
            end,
            hops: 0,
            tiny: 0,
        }
    }

    /// 次の光線。解けなければ歩みを縮める。縮めきるか、向きがそれ以上外へ出なくなったら、面の形の段をまたいでみて
    /// （[`Cone::hop`]）、それでも無ければ、そこから先は光線が届かない（None）
    fn next(&mut self, cone: &Cone, e: [f64; 2]) -> Option<Step> {
        let last = match &mut self.past {
            Some(s) => s,
            None => self.pts.last_mut()?,
        };
        let at = last.at;
        let t = at.len();
        let (dir, speed) = at.tangent(e)?;
        if t < self.end && self.tiny < TINY_STEPS {
            last.dir = dir;
            let most = (self.max.min(self.end - t) * speed).min(MARCH_Q);
            let mut len = if self.len > 0.0 {
                self.len.min(most)
            } else {
                most
            };
            while len > EDGE_TOL * most {
                last.len = len;
                if let Some(p) = last.go(cone, &at, e, len) {
                    // 割線で直してきた微分は接線には粗いので取り直す。向きの一番外を過ぎると、向きを広げる方向が
                    // 逆になる。そこまでを細かく探す
                    let j = cone.diff(&p.q, &p.f).unwrap_or(p.j);
                    let p = Pt { j, ..p };
                    let ahead =
                        |(d, _): ([f64; 4], f64)| (0..4).map(|i| d[i] * dir[i]).sum::<f64>() > 0.0;
                    if p.f[2] * e[0] + p.f[3] * e[1] > t && p.tangent(e).is_some_and(ahead) {
                        self.len = 1.5 * len;
                        self.tiny += usize::from(len < TINY * most);
                        return Some(Step::stop(p));
                    }
                }
                len *= 0.5;
            }
        }
        if self.hops == HOPS {
            return None;
        }
        let p = cone.hop(&at, e, dir, self.end)?;
        self.hops += 1;
        self.tiny = 0;
        self.len = 0.0;
        *last = Step::stop(at);
        Some(Step::stop(p))
    }
}

/// アポダイゼーションの光量の重み A² を動径 [0, 1] で積分する求積（ガウス・ルジャンドル）の点と重み。点の数は、光線を
/// 追わずに瞳の面積の積分 ∫ A² t dt が足りる数を選ぶ
fn radial_nodes(ap: &ApodMap) -> (Vec<f64>, Vec<f64>) {
    const MAX: usize = 64;
    let nodes = |n: usize| -> (Vec<f64>, Vec<f64>) {
        let (x, w) = lensbench_core::opd::gauss_legendre(n);
        (
            x.iter().map(|x| 0.5 * (x + 1.0)).collect(),
            w.iter().map(|w| 0.5 * w).collect(),
        )
    };
    let probe = |n: usize| -> Vec<f64> {
        let (t, w) = nodes(n);
        (0..8)
            .map(|k| {
                let (sn, c) = (k as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
                t.iter()
                    .zip(&w)
                    .map(|(&t, &w)| w * t * ap.amp(t * c, t * sn).powi(2))
                    .sum()
            })
            .collect()
    };
    let full = probe(MAX);
    let n = [8, 12, 16, 24, 32, 48]
        .into_iter()
        .find(|&n| {
            probe(n)
                .iter()
                .zip(&full)
                .all(|(a, b)| (a - b).abs() <= 1e-8 * b)
        })
        .unwrap_or(MAX);
    nodes(n)
}

/// 向きの成分の座標 u = u₀ + t v の t。瞳の点の向きでの微分 ∂p/∂u の逆行列（瞳の縁が |v| = 1 の近くになる）。瞳の点が
/// 向きでほとんど動かないか、動き方が 1 方向に偏る系（像面が瞳の近くにあるなど）では、向きの丸い範囲（大きさは 1 まで）
fn scaling(c: &Pt) -> [f64; 4] {
    let rows = Goal::Dir([0.0; 2]).rows(c);
    let col = |v: [f64; 2]| -> Option<[f64; 2]> {
        let q = solve4(rows, [0.0, 0.0, v[0], v[1]])?;
        Some([4, 5].map(|i| (0..4).map(|k| c.j[i][k] * q[k]).sum()))
    };
    let (Some(a), Some(b)) = (col([1.0, 0.0]), col([0.0, 1.0])) else {
        return [1.0, 0.0, 0.0, 1.0];
    };
    let det = a[0] * b[1] - a[1] * b[0];
    let sum = a[0] * a[0] + a[1] * a[1] + b[0] * b[0] + b[1] * b[1];
    // 特異値 s1 ≥ s2
    let s1 = (0.5 * (sum + (sum * sum - 4.0 * det * det).max(0.0).sqrt())).sqrt();
    let s2 = det.abs() / s1;
    if s2 > 0.05 * s1 && s2 > 1.0 {
        [b[1] / det, -b[0] / det, -a[1] / det, a[0] / det]
    } else {
        let r = if s1 > 1.0 { 1.0 / s1 } else { 1.0 };
        [r, 0.0, 0.0, r]
    }
}

/// 一周の等間隔の値 v（間隔 1）の和（台形則）に足す、角や段の近くの補正。台形則は、両隣を合わせた 4 点の 3 次式を区間ごとに
/// 積分した和に等しいので、3 次式で表せない区間だけを、間の値 f（引数は 0 から v.len() まで）を足した積分に替える。
/// 滑らかなら 0。v の点に掛からない細い欠けは見つけられない
fn corner_excess(v: &[f64], f: impl Fn(f64) -> Result<f64> + Sync) -> Result<f64> {
    // 足した点の値が求まらなければ（中断は除く）None。そこは分けるのをやめ、それまでの値を使う
    let f = |x: f64| match f(x) {
        Ok(v) => Ok(Some(v)),
        Err(_) => lensbench_core::par::check_cancel().map(|()| None),
    };
    let n = v.len();
    let at = |k: usize, d: usize| v[(k + d) % n];
    let tol = CORNER_TOL * v.iter().sum::<f64>();
    // 点 k のまわりの 4 階の差分（n ≥ 8）
    let bend: Vec<f64> = (0..n)
        .map(|k| {
            let k = k + n;
            (at(k, 2) + at(k - 2, 0) - 4.0 * (at(k, 1) + at(k - 1, 0)) + 6.0 * at(k, 0)).abs()
        })
        .collect();
    // 角のある区間の誤差は、4 階の差分の 1/10 ほどまで
    let rough: Vec<usize> = (0..n)
        .filter(|&k| 0.1 * bend[k].max(bend[(k + 1) % n]) > tol)
        .collect();
    let parts = lensbench_core::par::try_map(&rough, |&k| -> Result<f64> {
        let cubic = (13.0 * (at(k, 0) + at(k, 1)) - at(k + n - 1, 0) - at(k, 2)) / 24.0;
        let (a, b) = (k as f64, k as f64 + 1.0);
        let Some(m) = f(a + 0.5)? else {
            return Ok(0.0);
        };
        Ok(halve(&f, [a, b], [at(k, 0), m, at(k, 1)], tol, CORNER_DEPTH)? - cubic)
    })?;
    Ok(parts.iter().sum())
}

/// 区間 [a, b] の f の積分。v は a・中点・b の値。半分ずつのシンプソン則の和が全体の値と tol の中で合うか、f の値が
/// 求まらない（None）点に当たるまで分ける
fn halve(
    f: &impl Fn(f64) -> Result<Option<f64>>,
    [a, b]: [f64; 2],
    v: [f64; 3],
    tol: f64,
    depth: usize,
) -> Result<f64> {
    let m = 0.5 * (a + b);
    let simpson = |v: [f64; 3], w: f64| w / 6.0 * (v[0] + 4.0 * v[1] + v[2]);
    let (Some(p), Some(q)) = (f(0.5 * (a + m))?, f(0.5 * (m + b))?) else {
        return Ok(simpson(v, b - a));
    };
    let (l, r) = ([v[0], p, v[1]], [v[1], q, v[2]]);
    let half = simpson(l, m - a) + simpson(r, b - m);
    if depth == 0 || (half - simpson(v, b - a)).abs() <= tol {
        return Ok(half);
    }
    Ok(halve(f, [a, m], l, tol, depth - 1)? + halve(f, [m, b], r, tol, depth - 1)?)
}

/// 視野 field の波長 w の主光線が像面に当たる点に届く光束。n は縁の点の数（8 以上）
pub fn beam_cone(s: &System, field: FieldSel, w: usize, n: usize) -> Result<ExitCone> {
    cone_of(s, field, w, n, true)
}

/// look: 縁の外の光を見るか（見なければ [`ExitCone::beyond`] は偽）
fn cone_of(s: &System, field: FieldSel, w: usize, n: usize, look: bool) -> Result<ExitCone> {
    if s.afocal {
        invalid!("the illumination of an afocal image space is not supported");
    }
    if n < 8 || !n.is_multiple_of(2) {
        invalid!("the number of rim points must be even and 8 or more ({n})");
    }
    if w >= s.wavelengths.len() {
        invalid!("wavelength {w} (of {})", s.wavelengths.len());
    }
    let h0 = s.field_sel_norm(field, w)?;
    let spec = s.object_spec(h0.0, h0.1)?;
    let trace = s.ray_tracer(w);
    let pupil = s.pupil_coords(w);
    let chief = s.aim_pupil(spec, [0.0, 0.0], w).and_then(|v| {
        let (p, k) = s.pupil_ray(spec, v);
        let r = trace(p, k);
        (r.status.surf().is_none() && r.vig == 0 && r.xyz[0].is_finite()).then_some((p, k, r))
    });
    let Some((p0, k0, r0)) = chief else {
        // 止まったのか、開口でけられただけか
        let t = s.try_trace(field, &[0.0], &[0.0], Some(w), None, false)?;
        return Err(lensbench_core::Error::Invalid(
            s.advise_aiming("the chief ray doesn't reach the image", !t.traced(0)),
        )
        .with_code(lensbench_core::error::code::PUPIL_VIGNETTED));
    };
    let k0 = normalize(k0);
    let x0 = [r0.xyz[0], r0.xyz[1]];
    // 像面の x₀ での接平面の正規直交基底 e1（x 寄り）・e2
    let img = &s.surfaces[s.image()];
    let (_, zx, zy) = lensbench_core::freeform::sag_xy(img, x0[0], x0[1]);
    let (zx, zy) = if zx.is_finite() && zy.is_finite() {
        (zx, zy)
    } else {
        (0.0, 0.0)
    };
    let nrm = normalize([-zx, -zy, 1.0]);
    let e1 = normalize(sub([1.0, 0.0, 0.0], scale(nrm, nrm[0])));
    let e2 = cross(nrm, e1);
    let fr = s.frames();
    // 主光線に垂直な 2 軸
    let i = (0..3)
        .min_by(|&i, &j| k0[i].abs().total_cmp(&k0[j].abs()))
        .expect("3 成分");
    let mut b1 = [0.0; 3];
    b1[i] = 1.0;
    let b1 = normalize(sub(b1, scale(k0, k0[i])));
    let mut cone = Cone {
        trace: &trace,
        pupil: &pupil,
        x0,
        sx: 1.0,
        e: [e1, e2],
        u0: [dot(r0.lmn, e1), dot(r0.lmn, e2)],
        t: [1.0, 0.0, 0.0, 1.0],
        ti: [1.0, 0.0, 0.0, 1.0],
        k0,
        b: [b1, cross(k0, b1)],
        o: add(p0, scale(k0, dot(sub(fr.obj.o, p0), k0))),
        l: (0.5 * s.paraxial().epd.abs()).clamp(1e-3, 1e3),
        plane: match spec {
            lensbench_core::system::ObjSpec::Dir(_) => None,
            lensbench_core::system::ObjSpec::Point(_) => {
                let f = s.object_frame();
                Some((f.o, col(&f.r, 2)))
            }
        },
        o1: fr.obj.o,
    };
    let q = [0.0; 4];
    let start = |cone: &Cone| -> Option<Pt> {
        let (f, vig) = cone.eval(&q)?;
        let j = cone.coarse(&q)?;
        Some(Pt { q, f, vig, j })
    };
    let lost = || {
        lensbench_core::Error::Invalid(
            "the rays next to the chief ray don't reach the image".into(),
        )
    };
    let c = start(&cone).ok_or_else(lost)?;
    let t = scaling(&c);
    let det = t[0] * t[3] - t[1] * t[2];
    cone.t = t;
    cone.ti = [t[3] / det, -t[1] / det, -t[2] / det, t[0] / det];
    let c = start(&cone).ok_or_else(lost)?;
    // 像点のずれを、同じだけ光線を動かしたときの向きの変化にそろえる（そろえないと、像点のずれが少し増えるだけの
    // 1 歩を縮まなかったと見て刻み続け、縁の手前で止まる）
    let size = |r: [usize; 2]| {
        r.iter()
            .flat_map(|&r| c.j[r])
            .fold(0.0f64, |m, v| m.max(v.abs()))
    };
    let ratio = size([0, 1]) / size([2, 3]);
    if ratio.is_finite() && ratio > 0.0 {
        cone.sx = ratio;
    }
    let c = start(&cone).ok_or_else(lost)?;
    // 向きごとに独立に解く（並列、結果はスレッド数によらない）
    let dirs: Vec<[f64; 2]> = (0..n)
        .map(|k| {
            let (s, c) = (2.0 * std::f64::consts::PI * k as f64 / n as f64).sin_cos();
            [c, s]
        })
        .collect();
    let direct = lensbench_core::par::try_map(&dirs, |&e| -> Result<Option<Pt>> {
        lensbench_core::par::check_cancel()?;
        Ok(cone.rim(&c, e).and_then(|r| cone.edge(&c, r, e)))
    })?;
    let mut beyond = false;
    // 向きごとの光線（主光線から順、最後が縁）
    let edge = |r: &[Pt]| r[r.len() - 1];
    let c0 = c;
    // 順にたどるときの向きは、主光線での細かい微分から始める
    let sharp = std::sync::OnceLock::new();
    let follow = |e: [f64; 2], look: bool| -> (Vec<Pt>, bool) {
        let sharp = sharp.get_or_init(|| Pt {
            j: cone.diff(&c0.q, &c0.f).unwrap_or(c0.j),
            ..c0
        });
        let m = cone.march(sharp, e, look);
        // 頂点がとがった面では細かい微分の向きへ進めないので、瞳の大きさの微分から
        let stuck = edge(&m.0).len() == 0.0;
        if stuck {
            cone.march(&c0, e, look)
        } else {
            m
        }
    };
    let straight = direct.iter().all(|r| r.is_some());
    let rims: Vec<Vec<Pt>> = if straight {
        if look {
            let some: Vec<[f64; 2]> = dirs.iter().step_by(n / BEYOND_DIRS).copied().collect();
            beyond = lensbench_core::par::try_map(&some, |&e| -> Result<bool> {
                lensbench_core::par::check_cancel()?;
                let rim = cone.rim(&c, e).and_then(|r| {
                    let j = cone.diff(&r.q, &r.f)?;
                    Some(Pt { j, ..r })
                });
                Ok(rim.is_some_and(|r| cone.returns(cone.path(r, e), e)))
            })?
            .contains(&true);
        }
        direct.into_iter().flatten().map(|r| vec![c, r]).collect()
    } else {
        let m = lensbench_core::par::try_map(&dirs, |&e| -> Result<(Vec<Pt>, bool)> {
            lensbench_core::par::check_cancel()?;
            Ok(follow(e, look))
        })?;
        beyond = m.iter().any(|r| r.1);
        m.into_iter().map(|r| r.0).collect()
    };
    // 向き ψ ごとの ½ |v|²（アポダイゼーションがあれば ∫ A² r dr）を ψ で積分する
    let apod = ApodMap::new(s, field)?;
    let nodes = (!apod.is_uniform()).then(|| radial_nodes(&apod));
    let sector = |r: &[Pt], e: [f64; 2]| -> Result<f64> {
        let Some((ts, ws)) = &nodes else {
            return Ok(0.5 * edge(r).len().powi(2));
        };
        let p = cone.inside(r, e, ts)?;
        let a: f64 = (0..ts.len())
            .map(|i| ws[i] * ts[i] * apod.amp(p[i][0], p[i][1]).powi(2))
            .sum();
        Ok(a * edge(r).len().powi(2))
    };
    let k: Vec<usize> = (0..n).collect();
    let v = lensbench_core::par::try_map(&k, |&k| -> Result<f64> {
        lensbench_core::par::check_cancel()?;
        sector(&rims[k], dirs[k])
    })?;
    let h = 2.0 * std::f64::consts::PI / n as f64;
    let excess = corner_excess(&v, |x| {
        lensbench_core::par::check_cancel()?;
        let (s, c) = (h * x).sin_cos();
        let e = [c, s];
        let direct = straight.then(|| cone.rim(&c0, e).and_then(|r| cone.edge(&c0, r, e)));
        match direct.flatten() {
            Some(r) => sector(&[c0, r], e),
            None => sector(&follow(e, false).0, e),
        }
    })?;
    let sum = v.iter().sum::<f64>() + excess;
    let ni = s.image_index(w);
    let area = sum * h * det.abs() * ni * ni;
    // 主光線のすぐそばから外へ進めなければ、面積は 0 になる
    if !(area > 0.0 && area.is_finite()) {
        return Err(lost());
    }
    Ok(ExitCone { area, beyond })
}

/// [`beam_cone`] の射影立体角（光学的な方向余弦 n′L・n′M の面積）
pub fn exit_cone(s: &System, field: FieldSel, w: usize, n: usize) -> Result<f64> {
    Ok(cone_of(s, field, w, n, false)?.area)
}

/// 相対照度: 視野 field の像点の照度の、軸上の視野 (0, 0) の像点に対する比（物体の輝度が一様、けられ係数なし）
pub fn relative_illumination(s: &System, field: FieldSel, w: usize, n: usize) -> Result<f64> {
    let a0 = exit_cone(s, FieldSel::Norm(0.0, 0.0), w, n)?;
    let a = exit_cone(s, field, w, n)?;
    Ok(a / a0)
}

/// 実効 F ナンバー 1 / (2 NA)（NA = √(Ωp n′² / π)、[`exit_cone`]）
pub fn effective_fno(s: &System, field: FieldSel, w: usize, n: usize) -> Result<f64> {
    let a = exit_cone(s, field, w, n)?;
    Ok(1.0 / (2.0 * (a / std::f64::consts::PI).sqrt()))
}

/// ケラレ係数を面の開口に置き換えた系（OpticStudio の Relative Illumination・Vignetting Plot の既定 Remove Vignetting Factors、
/// 道具 Replace Vignetting With Apertures と同じ）: ケラレ係数を使った今の半直径（自動の値も）を全部の面で先に読んで固定にし、
/// 前後で媒質が変わる面（[`lensbench_core::surface::medium_edges`]）で開口の無い面に、その半直径の浮動開口を付けてから、
/// 全部の視野のケラレ係数を 0 にする（係数の無い系はそのまま）。OpticStudio 2026 R1.01 の A6 で、既定の RI・Vignetting Plot と差 0。
/// 1 面ずつ固定にすると、前の面の開口で後ろの面の自動の値が縮むので合わない
pub fn replace_vignetting(s: &System) -> Result<System> {
    use lensbench_core::surface::{Aperture, SurfType};
    // ケラレ係数の無い系はそのまま（演算子 RELI と同じ値。自動の半直径を固定すると縁の光線がわずかにけられる）
    let no_vig = s
        .fields
        .iter()
        .all(|f| f.vdx == 0.0 && f.vdy == 0.0 && f.vcx == 0.0 && f.vcy == 0.0 && f.van == 0.0);
    if no_vig {
        return Ok(s.clone());
    }
    let semi: Vec<f64> = s.surfaces.iter().map(|d| d.semi).collect();
    let edge = lensbench_core::surface::medium_edges(&s.surfaces);
    // 絞りの大きさで決める系（Float By Stop Size）の絞りの半直径は瞳そのもの
    let float_stop =
        (s.aperture.0 == lensbench_core::system::ApertureKind::Float).then(|| s.stop());
    let mut t = s.clone();
    t.edit_raw(|rx| {
        let n = rx.surfaces.len();
        for (k, d) in rx.surfaces.iter_mut().enumerate() {
            d.semi = semi[k];
            d.semi_auto = false;
            let inner = k > 0 && k + 1 < n;
            let cb = d.typ() == SurfType::CoordBrk;
            // 半直径を書いていない面（0）には付けない（プロジェクトの展開の浮動開口と同じ）
            let has = semi[k] > 0.0;
            if inner && has && edge[k] && !cb && Some(k) != float_stop && d.ap == Aperture::None {
                d.ap = Aperture::Floating { semi: semi[k] };
            }
        }
        for f in rx.fields.iter_mut() {
            (f.vdx, f.vdy, f.vcx, f.vcy, f.van) = (0.0, 0.0, 0.0, 0.0, 0.0);
        }
        rx.floating_clip = true;
        Ok(())
    })?;
    Ok(t)
}
