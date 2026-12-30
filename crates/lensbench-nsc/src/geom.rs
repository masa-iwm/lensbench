//! 場面の面と光線の交点・法線・境界の箱

use lensbench_core::math::{add, mtv, mv, V3};
use lensbench_core::surface::Aperture;
use lensbench_project::scene::{stack_rank, Face, Shape, Stack};

/// 自分の面に戻る交点として除く距離 [mm]（反射・屈折した直後の同じ面）
pub const SELF_EPS: f64 = 1e-7;
/// ほかの面の交点として数える最小の距離 [mm]。わずかに負: 今の点を通るほかの面（同じ所に置いた絞りと像面など）に
/// 当たるように
pub const MIN_T: f64 = -1e-9;

/// 交点: 距離・局所座標の点・局所の法線（+z 側・円柱は外向き、規格化済み）
#[derive(Debug, Clone, Copy)]
pub(super) struct LocalHit {
    pub t: f64,
    pub p: V3,
    pub n: V3,
}

/// 面の交点の求め方の追加の条件
#[derive(Debug, Clone, Copy)]
pub(super) enum Bound {
    /// 形の及ぶ半径まで（開口があれば開口の中だけ）
    Extent,
    /// 半径 r の円板の中（開口の外も含む。空気中の絞り: 開口の外を遮る有限の板）
    Disc { r: f64 },
    /// 局所の矩形 |x| ≤ hx、|y| ≤ hy（検出器）
    Rect { hx: f64, hy: f64 },
}

/// 面の交点の求め方（面ごとに 1 回決める。[`reach`]）
#[derive(Debug, Clone, Copy)]
pub(super) struct Reach {
    pub bound: Bound,
    /// 二次曲面だけでない面: 光線の上を手前から細かく見て交点を探すときの、局所の z の範囲
    scan: Option<Scan>,
}

/// 光線の上を細かく見る探し方（[`first_crossing`]）を使う範囲と場面
#[derive(Debug, Clone, Copy)]
struct Scan {
    z: [f64; 2],
    /// 基準の二次曲面からの、傾きのずれ・矢高のずれ [mm] の上限（二次曲面の式の 2 次の項・判別式と比べる大きさに直した値）
    slope: f64,
    height: f64,
}

impl Scan {
    /// 二次曲面との交点（2 次式の 2 次の係数 a、判別式 disc。根での式の傾きは √disc）が、ずれの分だけ動いても
    /// 交点の数と順が変わらないと言えない光線か。ずれが h なら根は h/√disc ほど動き、その間に傾きは a·h/√disc
    /// 変わるので、disc が a·h とずれの傾きの 2 乗より十分大きければ、ニュートン法は動いた先の交点に届く
    fn doubts(&self, a: f64, disc: f64) -> bool {
        // 判別式が NaN のときも
        disc.is_nan() || disc <= 4.0 * a.abs() * self.height + 4.0 * self.slope * self.slope
    }
}

/// 面の範囲の、軸からの最大の距離
fn radius(extent: f64, bound: Bound) -> f64 {
    match bound {
        Bound::Extent => extent,
        Bound::Disc { r } => r,
        Bound::Rect { hx, hy } => hx.hypot(hy),
    }
}

/// 面 f の交点の求め方を決める
pub(super) fn reach(f: &Face, bound: Bound) -> Reach {
    let scan = match &f.shape {
        Shape::Optical { surface, extent } => {
            let range = optical_range(surface, *extent, bound);
            (range.off > 0.0).then(|| {
                // 半径 r までの、二次曲面の式の z での微分の半分 √(1 − (1 + k) c² r²) の最大
                let r = radius(*extent, bound);
                let w = (1.0 - (1.0 + surface.k) * (surface.c * r).powi(2))
                    .max(1.0)
                    .sqrt();
                Scan {
                    z: range.z,
                    slope: w * range.off,
                    height: w * range.off * r,
                }
            })
        }
        _ => None,
    };
    Reach { bound, scan }
}

/// 大域の光線 (p, k) と面 f の最も近い交点（距離 > tmin）。立体の本当の形を持つ面（プリズム）は、その内側の交点だけ
pub(super) fn intersect(f: &Face, bound: Reach, p: V3, k: V3, tmin: f64) -> Option<LocalHit> {
    if f.outline.is_none() {
        return shape_hit(f, bound, p, k, tmin);
    }
    // 外れた交点の先を探す（平面は 1 つ、円柱は 2 つまで）
    let mut t0 = tmin;
    for _ in 0..3 {
        let h = shape_hit(f, bound, p, k, t0)?;
        if f.keeps(h.p) {
            return Some(h);
        }
        t0 = h.t + SELF_EPS;
    }
    None
}

/// 面の形だけの交点（[`intersect`]）
fn shape_hit(f: &Face, bound: Reach, p: V3, k: V3, tmin: f64) -> Option<LocalHit> {
    let pl = f.to_local(p);
    let kl = mtv(&f.frame.r, k);
    match &f.shape {
        Shape::Optical { surface, extent } => optical(surface, *extent, bound, pl, kl, tmin),
        Shape::Annulus { r0, r1, z } => {
            if kl[2] == 0.0 {
                return None;
            }
            let t = (z - pl[2]) / kl[2];
            if t.is_nan() || t <= tmin {
                return None;
            }
            let q = add(pl, [kl[0] * t, kl[1] * t, kl[2] * t]);
            let r = q[0].hypot(q[1]);
            (r >= *r0 && r <= *r1).then_some(LocalHit {
                t,
                p: [q[0], q[1], *z],
                n: [0.0, 0.0, 1.0],
            })
        }
        Shape::Plate { r0, half, z } => {
            if kl[2] == 0.0 {
                return None;
            }
            let t = (z - pl[2]) / kl[2];
            if t.is_nan() || t <= tmin {
                return None;
            }
            let q = add(pl, [kl[0] * t, kl[1] * t, kl[2] * t]);
            (q[0].hypot(q[1]) >= *r0 && q[0].abs().max(q[1].abs()) <= *half).then_some(LocalHit {
                t,
                p: [q[0], q[1], *z],
                n: [0.0, 0.0, 1.0],
            })
        }
        Shape::Sides { half, z0, z1 } => {
            let mut best: Option<LocalHit> = None;
            for (i, side) in [(0, -half), (0, *half), (1, -half), (1, *half)] {
                let t = (side - pl[i]) / kl[i];
                if !t.is_finite() || t <= tmin || best.is_some_and(|b| b.t <= t) {
                    continue;
                }
                let mut q = add(pl, [kl[0] * t, kl[1] * t, kl[2] * t]);
                q[i] = side;
                if q[1 - i].abs() <= *half && (*z0..=*z1).contains(&q[2]) {
                    let mut n = [0.0; 3];
                    n[i] = side.signum();
                    best = Some(LocalHit { t, p: q, n });
                }
            }
            best
        }
        Shape::Cylinder { r, z0, z1 } => {
            let a = kl[0] * kl[0] + kl[1] * kl[1];
            if a == 0.0 {
                return None;
            }
            let b = pl[0] * kl[0] + pl[1] * kl[1];
            let c = pl[0] * pl[0] + pl[1] * pl[1] - r * r;
            let disc = b * b - a * c;
            if disc < 0.0 {
                return None;
            }
            let sq = disc.sqrt();
            // 打ち消しを避ける根の式
            let q = -(b + sq.copysign(b));
            let mut ts = [q / a, if q != 0.0 { c / q } else { -b / a }];
            ts.sort_by(f64::total_cmp);
            ts.into_iter().filter(|&t| t > tmin).find_map(|t| {
                let q = add(pl, [kl[0] * t, kl[1] * t, kl[2] * t]);
                (q[2] >= *z0 && q[2] <= *z1).then(|| {
                    let rr = q[0].hypot(q[1]);
                    LocalHit {
                        t,
                        p: q,
                        n: [q[0] / rr, q[1] / rr, 0.0],
                    }
                })
            })
        }
    }
}

/// 順次の系の面の形との交点: 基準の二次曲面の 2 つの根と頂点の平面を初期値にニュートン法で詰め、面の上で
/// 範囲に入る最も近いもの。二次曲面から離れた面や、面をかすめる光線は、それより手前に交点が無いかを光線の上で探す
fn optical(
    d: &lensbench_core::surface::Surface,
    extent: f64,
    Reach { bound, scan }: Reach,
    pl: V3,
    kl: V3,
    tmin: f64,
) -> Option<LocalHit> {
    let sh = d.shape();
    let (c, k) = (d.c, d.k);
    let mut cand: [f64; 3] = [f64::NAN; 3];
    // 二次曲面の 2 次式の、2 次の係数と判別式（平面なら 0 と傾きの 2 乗）
    let (mut a2, mut disc) = (0.0, kl[2] * kl[2]);
    // 二次曲面 c (x² + y² + (1 + k) z²) − 2 z = 0
    if c != 0.0 {
        let e = 1.0 + k;
        let a = c * (kl[0] * kl[0] + kl[1] * kl[1] + e * kl[2] * kl[2]);
        let b = c * (pl[0] * kl[0] + pl[1] * kl[1] + e * pl[2] * kl[2]) - kl[2];
        let cc = c * (pl[0] * pl[0] + pl[1] * pl[1] + e * pl[2] * pl[2]) - 2.0 * pl[2];
        // a t² + 2 b t + cc = 0
        (a2, disc) = (a, b * b - a * cc);
        if a.abs() > 1e-300 {
            if disc >= 0.0 {
                let sq = disc.sqrt();
                let q = -(b + sq.copysign(b));
                cand[0] = q / a;
                cand[1] = if q != 0.0 { cc / q } else { -b / a };
            }
        } else if b != 0.0 {
            cand[0] = -cc / (2.0 * b);
        }
    }
    let conic = matches!(
        sh,
        lensbench_core::shape::Shape::Conic { .. } | lensbench_core::shape::Shape::Plane
    ) || (matches!(sh, lensbench_core::shape::Shape::EvenAsphere(_)) && !d.has_asph());
    // 曲率のある二次曲面だけの面は上の根がそのまま交点。頂点の平面は、形をニュートン法で詰める面の初期値と平面の交点
    let exact = conic && c != 0.0;
    if !exact && kl[2] != 0.0 {
        cand[2] = -pl[2] / kl[2];
    }
    // 面の上で、範囲に入る交点
    let hit = |t: f64| {
        let q = add(pl, [kl[0] * t, kl[1] * t, kl[2] * t]);
        let (z, zx, zy) = sh.sag(q[0], q[1]);
        let tol = 1e-9 * (1.0 + q[2].abs() + t.abs());
        if !(z.is_finite() && (z - q[2]).abs() <= tol) {
            return None;
        }
        let r = q[0].hypot(q[1]);
        let inside = match bound {
            Bound::Extent => {
                r <= extent * (1.0 + 1e-12) + 1e-12
                    && (matches!(d.ap, Aperture::None | Aperture::Floating { .. })
                        || !lensbench_core::trace::aperture_out(d.ap, q))
            }
            Bound::Disc { r: rd } => r <= rd * (1.0 + 1e-12) + 1e-12,
            // 縁ちょうど（半幅が像面の半直径＝いちばん外の光線の高さ）は丸めの分だけ広げて中に数える
            Bound::Rect { hx, hy } => {
                q[0].abs() <= hx * (1.0 + 1e-9) + 1e-12 && q[1].abs() <= hy * (1.0 + 1e-9) + 1e-12
            }
        };
        let nn = (zx * zx + zy * zy + 1.0).sqrt();
        inside.then_some(LocalHit {
            t,
            p: [q[0], q[1], z],
            n: [-zx / nn, -zy / nn, 1.0 / nn],
        })
    };
    let mut best: Option<LocalHit> = None;
    // 範囲の外や tmin の手前でも、面との交点が求まったか
    let mut solved = false;
    for &t0 in cand.iter().filter(|t| t.is_finite()) {
        let Some(t) = refine(&sh, pl, kl, t0, exact) else {
            continue;
        };
        solved = true;
        if t.is_nan() || t <= tmin || best.is_some_and(|b| b.t <= t) {
            continue;
        }
        best = hit(t).or(best);
    }
    let z = match scan {
        Some(s) if !solved || s.doubts(a2, disc) => s.z,
        _ => return best,
    };
    // 求まった交点のちょうど上では g の符号が丸めで決まるので、少し手前まで
    let end = best.map_or(f64::INFINITY, |b| b.t - 1e-9 * (1.0 + b.t.abs()));
    let g = |t: f64| {
        let q = add(pl, [kl[0] * t, kl[1] * t, kl[2] * t]);
        let (z, zx, zy) = sh.sag(q[0], q[1]);
        (q[2] - z, kl[2] - zx * kl[0] - zy * kl[1])
    };
    span(pl, kl, radius(extent, bound), z, [tmin, end])
        .and_then(|ab| first_crossing(g, ab, |t| hit(t).filter(|h| h.t > tmin)))
        .or(best)
}

/// 光線が半径 r の円柱と局所の z の範囲の中にいる距離の区間（lim の中。無ければ None）
fn span(pl: V3, kl: V3, r: f64, z: [f64; 2], lim: [f64; 2]) -> Option<[f64; 2]> {
    let [mut a, mut b] = lim;
    let r = r * (1.0 + 1e-9) + 1e-9;
    let kk = kl[0] * kl[0] + kl[1] * kl[1];
    let pk = pl[0] * kl[0] + pl[1] * kl[1];
    let pp = pl[0] * pl[0] + pl[1] * pl[1] - r * r;
    if kk > 0.0 {
        let sq = (pk * pk - kk * pp).sqrt();
        a = a.max((-pk - sq) / kk);
        b = b.min((-pk + sq) / kk);
        if sq.is_nan() {
            return None;
        }
    } else if pp > 0.0 {
        return None;
    }
    if kl[2] != 0.0 {
        let (t0, t1) = ((z[0] - pl[2]) / kl[2], (z[1] - pl[2]) / kl[2]);
        a = a.max(t0.min(t1));
        b = b.min(t0.max(t1));
    } else if !(z[0]..=z[1]).contains(&pl[2]) {
        return None;
    }
    (a < b && a.is_finite() && b.is_finite()).then_some([a, b])
}

/// [`first_crossing`] で区間を分ける数
const SCAN_STEPS: usize = 32;

/// 区間 [a, b] を手前から見て、g = (値, 微分) の符号が変わる所のうち、take が受け取る最初のもの。値の無い所（面の定義域の
/// 外）は飛ばし、刻みの間で 2 回交わる所は極値を見て分ける
/// （1 つの刻みの中に極値が 2 つ以上あると、手前の交点を外すことがある）
fn first_crossing<T>(
    g: impl Fn(f64) -> (f64, f64),
    [a, b]: [f64; 2],
    take: impl Fn(f64) -> Option<T>,
) -> Option<T> {
    let at = |i: usize| {
        let t = a + (b - a) * i as f64 / SCAN_STEPS as f64;
        (t, g(t))
    };
    // 値のある側 x から無い側 y へ詰めた、値のある最後の点
    let edge = |mut x: (f64, (f64, f64)), mut y: f64| {
        for _ in 0..50 {
            let t = 0.5 * (x.0 + y);
            let v = g(t);
            if v.0.is_finite() {
                x = (t, v);
            } else {
                y = t;
            }
        }
        x
    };
    let mut p = at(0);
    for i in 1..=SCAN_STEPS {
        let next = at(i);
        let (x, y) = match (p.1 .0.is_finite(), next.1 .0.is_finite()) {
            (true, true) => (p, next),
            (true, false) => (p, edge(p, next.0)),
            (false, true) => (edge(next, p.0), next),
            (false, false) => {
                p = next;
                continue;
            }
        };
        p = next;
        let mid = dip(&g, x, y);
        for (x, y) in [(Some(x), mid), (mid.or(Some(x)), Some(y))] {
            let (Some(x), Some(y)) = (x, y) else {
                continue;
            };
            if (x.1 .0 > 0.0) != (y.1 .0 > 0.0) {
                if let Some(h) = take(root(&g, x, y.0)) {
                    return Some(h);
                }
            }
        }
    }
    None
}

/// 同じ符号の両端 x・y の間で g が 0 を越えて戻る所があれば、その越えた点（微分の符号の変わる所を二分で詰める）
fn dip(
    g: &impl Fn(f64) -> (f64, f64),
    x: (f64, (f64, f64)),
    y: (f64, (f64, f64)),
) -> Option<(f64, (f64, f64))> {
    let s = if x.1 .0 > 0.0 { 1.0 } else { -1.0 };
    // 両端が 0 から離れていく向きなら、間に極値が無いとみなす
    if s * y.1 .0 <= 0.0 || s * x.1 .1 >= 0.0 || s * y.1 .1 <= 0.0 {
        return None;
    }
    let (mut a, mut b) = (x.0, y.0);
    for _ in 0..40 {
        let t = 0.5 * (a + b);
        let v = g(t);
        if s * v.0 < 0.0 {
            return Some((t, v));
        }
        if s * v.1 < 0.0 {
            a = t;
        } else {
            b = t;
        }
    }
    None
}

/// 符号の違う両端 x・b の間の g の根（区間から出る刻みは二分にするニュートン法）
fn root(g: &impl Fn(f64) -> (f64, f64), x: (f64, (f64, f64)), mut b: f64) -> f64 {
    let (mut a, up) = (x.0, x.1 .0 > 0.0);
    let mut t = 0.5 * (a + b);
    for _ in 0..100 {
        let (v, dv) = g(t);
        if v == 0.0 {
            break;
        }
        if (v > 0.0) == up {
            a = t;
        } else {
            b = t;
        }
        let newton = t - v / dv;
        let next = if newton >= a && newton <= b {
            newton
        } else {
            0.5 * (a + b)
        };
        let step = (next - t).abs();
        t = next;
        if step <= 1e-13 * (1.0 + t.abs()) {
            break;
        }
    }
    t
}

/// 初期値 t0 から z(t) = sag(x(t), y(t)) をニュートン法で解く（二次曲面だけの面は根がそのまま交点）
fn refine(
    sh: &lensbench_core::shape::Shape<'_>,
    pl: V3,
    kl: V3,
    t0: f64,
    exact: bool,
) -> Option<f64> {
    if exact {
        return Some(t0);
    }
    let mut t = t0;
    for _ in 0..50 {
        let q = add(pl, [kl[0] * t, kl[1] * t, kl[2] * t]);
        let (z, zx, zy) = sh.sag(q[0], q[1]);
        if !z.is_finite() {
            return None;
        }
        let g = q[2] - z;
        let dg = kl[2] - zx * kl[0] - zy * kl[1];
        if dg == 0.0 || !dg.is_finite() {
            return None;
        }
        let dt = g / dg;
        t -= dt;
        if dt.abs() <= 1e-13 * (1.0 + t.abs()) {
            return Some(t);
        }
    }
    None
}

/// 順次の系の面の形の、範囲の中の広がり
struct OpticalRange {
    /// 半幅
    x: f64,
    y: f64,
    /// 矢高の範囲
    z: [f64; 2],
    /// 基準の二次曲面からの傾きのずれの最大（二次曲面が無い所があれば無限大）
    off: f64,
}

/// 面 surface の範囲 bound の中を標本で見た広がり（標本の間の分だけ広げてある）
fn optical_range(
    surface: &lensbench_core::surface::Surface,
    extent: f64,
    bound: Bound,
) -> OpticalRange {
    let (hx, hy, round) = match bound {
        Bound::Rect { hx, hy } => (hx, hy, None),
        Bound::Disc { r } => (r, r, Some(r)),
        Bound::Extent => (extent, extent, Some(extent)),
    };
    // 格子の矢高は標本の間に細かい山があっても外さないように、升目ごとの範囲を別に足す
    use lensbench_core::shape::Shape as S;
    let (sh, grid) = match surface.shape() {
        S::GridSag { base, terms, grid } => {
            let r = grid.map_or([0.0; 2], |g| g.range(hx, hy));
            let grid = None;
            (S::GridSag { base, terms, grid }, r)
        }
        // 面の誤差の格子も（元の形が Grid Sag なら両方）
        S::Figured(f) => {
            let e = f.e.grid_range(hx.hypot(hy));
            let g = match f.nominal() {
                S::GridSag { grid: Some(g), .. } => g.range(hx, hy),
                _ => [0.0; 2],
            };
            (surface.shape(), [e[0] + g[0], e[1] + g[1]])
        }
        sh => (sh, [0.0; 2]),
    };
    let base = S::Conic {
        c: surface.c,
        k: surface.k,
    };
    let (mut z0, mut z1) = (0.0f64, 0.0f64);
    let mut off = 0.0f64;
    // 高い次数の項を持てる形は細かく
    let n = match sh {
        S::GridSag { .. }
        | S::Zernike { .. }
        | S::User { .. }
        | S::BiconicXy(_)
        | S::Figured(_) => 96,
        _ => 24,
    };
    let mut take = |x: f64, y: f64| {
        let (z, zx, zy) = sh.sag(x, y);
        if z.is_finite() {
            z0 = z0.min(z);
            z1 = z1.max(z);
            let (_, bx, by) = base.sag(x, y);
            let slope = (zx - bx).hypot(zy - by);
            off = off.max(if slope.is_nan() { f64::INFINITY } else { slope });
        }
    };
    for i in 0..=n {
        for j in 0..=n {
            let x = hx * (2.0 * i as f64 / n as f64 - 1.0);
            let y = hy * (2.0 * j as f64 / n as f64 - 1.0);
            if round.is_none_or(|r| x.hypot(y) <= r) {
                take(x, y);
            }
        }
    }
    // 丸い縁の上（格子の点は縁に載らないので、45° の非点収差のような形は縁の山を外す）
    if let Some(r) = round {
        for i in 0..2 * n {
            let (s, c) = (std::f64::consts::PI * i as f64 / n as f64).sin_cos();
            take(r * c, r * s);
        }
    }
    z0 += grid[0];
    z1 += grid[1];
    // 標本の間の膨らみと丸めの分を広げる
    let pad = 0.05 * (z1 - z0) + 1e-6 * (1.0 + hx.max(hy));
    OpticalRange {
        x: hx + pad,
        y: hy + pad,
        z: [z0 - pad, z1 + pad],
        off,
    }
}

/// 面の境界の箱（大域、[min, max]）
pub(super) fn bbox(f: &Face, bound: Bound) -> Option<[V3; 2]> {
    let local: [V3; 2] = match (&f.shape, bound) {
        (Shape::Optical { surface, extent }, b) => {
            let OpticalRange { x, y, z, .. } = optical_range(surface, *extent, b);
            [[-x, -y, z[0]], [x, y, z[1]]]
        }
        (Shape::Annulus { r1, z, .. }, _) => {
            let pad = 1e-6 * (1.0 + r1);
            [
                [-r1 - pad, -r1 - pad, z - pad],
                [r1 + pad, r1 + pad, z + pad],
            ]
        }
        (Shape::Cylinder { r, z0, z1 }, _) => {
            let pad = 1e-6 * (1.0 + r);
            [[-r - pad, -r - pad, z0 - pad], [r + pad, r + pad, z1 + pad]]
        }
        (Shape::Plate { half, z, .. }, _) => {
            let (h, pad) = (half, 1e-6 * (1.0 + half));
            [[-h - pad, -h - pad, z - pad], [h + pad, h + pad, z + pad]]
        }
        (Shape::Sides { half, z0, z1 }, _) => {
            let (h, pad) = (half, 1e-6 * (1.0 + half));
            [[-h - pad, -h - pad, z0 - pad], [h + pad, h + pad, z1 + pad]]
        }
    };
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for c in 0..8 {
        let q = [
            local[c & 1][0],
            local[(c >> 1) & 1][1],
            local[(c >> 2) & 1][2],
        ];
        let g = add(f.frame.o, mv(&f.frame.r, q));
        for a in 0..3 {
            lo[a] = lo[a].min(g[a]);
            hi[a] = hi[a].max(g[a]);
        }
    }
    Some([lo, hi])
}

/// 局所の法線を大域へ
pub(super) fn normal_global(f: &Face, n: V3) -> V3 {
    mv(&f.frame.r, n)
}

/// 大域の点 p から方向 k に距離 t 進んだ点
pub(super) fn along(p: V3, k: V3, t: f64) -> V3 {
    add(p, [k[0] * t, k[1] * t, k[2] * t])
}

const NEAR_INLINE: usize = 8;
const ZERO_HIT: (usize, LocalHit) = (
    0,
    LocalHit {
        t: 0.0,
        p: [0.0; 3],
        n: [0.0; 3],
    },
);

/// `t_min + SELF_EPS` の範囲にある候補を集める（通常は 1〜2 個でヒープを使わない）
pub(super) struct NearHits {
    pub t_min: f64,
    inline: [(usize, LocalHit); NEAR_INLINE],
    len: usize,
    overflow: Vec<(usize, LocalHit)>,
}

impl NearHits {
    pub(super) fn new() -> Self {
        Self {
            t_min: f64::INFINITY,
            inline: [ZERO_HIT; NEAR_INLINE],
            len: 0,
            overflow: Vec::new(),
        }
    }

    /// 候補 `(i, h)` を足し、いままでの真の最小距離 `t_min` を返す（BVH の枝刈り上限は `t_min + SELF_EPS`）
    pub(super) fn push(&mut self, i: usize, h: LocalHit) -> f64 {
        if !h.t.is_finite() {
            return self.t_min;
        }
        if h.t <= self.t_min + SELF_EPS {
            if h.t < self.t_min {
                self.t_min = h.t;
                let cut = self.t_min + SELF_EPS;
                if self.overflow.is_empty() {
                    let mut w = 0;
                    for r in 0..self.len {
                        if self.inline[r].1.t <= cut {
                            self.inline[w] = self.inline[r];
                            w += 1;
                        }
                    }
                    self.len = w;
                } else {
                    self.overflow.retain(|x| x.1.t <= cut);
                }
            }
            if self.overflow.is_empty() {
                if self.len < NEAR_INLINE {
                    self.inline[self.len] = (i, h);
                    self.len += 1;
                } else {
                    self.overflow.extend_from_slice(&self.inline);
                    self.len = 0;
                    self.overflow.push((i, h));
                }
            } else {
                self.overflow.push((i, h));
            }
        }
        debug_assert!(self.overflow.is_empty() || self.len == 0);
        self.t_min
    }

    pub(super) fn as_mut_slice(&mut self) -> &mut [(usize, LocalHit)] {
        if self.overflow.is_empty() {
            &mut self.inline[..self.len]
        } else {
            &mut self.overflow
        }
    }
}

#[inline]
fn t_key(t: f64) -> f64 {
    if t == 0.0 {
        0.0
    } else {
        t
    }
}

/// `t_min + SELF_EPS` の範囲にある候補から、訪問順によらず同じ 1 面を選ぶ。
/// 同じ物の中では `(縁の面か, 距離, 面の番号)` が最小の 1 つを代表にし、物どうしでは `(代表の距離, 面の番号)` が最小を選ぶ。
/// 選んだ面が同じ所に重なった面の組（[`Face::stack`]）にあれば、候補のうち光の向き k で組の最も手前の面にする（距離の差は
/// 丸めだけで、通る順を表さない）
pub(super) fn pick_nearest(
    faces: &[Face],
    k: V3,
    hits: &mut [(usize, LocalHit)],
) -> Option<(usize, LocalHit)> {
    let best = pick_one(faces, hits)?;
    let Some(st) = faces[best.0].stack else {
        return Some(best);
    };
    hits.iter()
        .filter_map(|h| {
            let s = faces[h.0].stack.filter(|s| s.first == st.first)?;
            Some((stack_rank(faces, s, k), *h))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, h)| h)
}

fn pick_one(faces: &[Face], hits: &mut [(usize, LocalHit)]) -> Option<(usize, LocalHit)> {
    match hits.len() {
        0 => None,
        1 => Some(hits[0]),
        2 => {
            let (i0, h0) = hits[0];
            let (i1, h1) = hits[1];
            let (t0, t1) = (t_key(h0.t), t_key(h1.t));
            let first = if faces[i0].object == faces[i1].object {
                let r0 = !matches!(faces[i0].shape, Shape::Optical { .. });
                let r1 = !matches!(faces[i1].shape, Shape::Optical { .. });
                (r0, t0, i0) < (r1, t1, i1)
            } else {
                (t0, i0) < (t1, i1)
            };
            Some(if first { hits[0] } else { hits[1] })
        }
        _ => {
            let rim = |f: usize| !matches!(faces[f].shape, Shape::Optical { .. });
            hits.sort_unstable_by(|(ia, ha), (ib, hb)| {
                faces[*ia]
                    .object
                    .cmp(&faces[*ib].object)
                    .then_with(|| rim(*ia).cmp(&rim(*ib)))
                    .then_with(|| t_key(ha.t).total_cmp(&t_key(hb.t)))
                    .then_with(|| ia.cmp(ib))
            });
            let mut best: Option<(usize, LocalHit)> = None;
            let mut prev_obj: Option<usize> = None;
            for &(i, h) in hits.iter() {
                let obj = faces[i].object;
                if prev_obj == Some(obj) {
                    continue;
                }
                prev_obj = Some(obj);
                let better = best.is_none_or(|(bi, b)| {
                    let (ti, tb) = (t_key(h.t), t_key(b.t));
                    ti < tb || (ti == tb && i < bi)
                });
                if better {
                    best = Some((i, h));
                }
            }
            best
        }
    }
}

/// 1 つの面と光線の交点距離を求める（単体試験用）
pub fn face_hit_t(f: &Face, p: V3, k: V3) -> Option<f64> {
    intersect(f, reach(f, Bound::Extent), p, k, MIN_T).map(|h| h.t)
}

/// 候補 `(面の番号, 交点距離)` の列から選択規則だけを検証する（光は +z へ。単体試験用）
pub fn select_nearest_hits(faces: &[Face], cands: &[(usize, f64)]) -> Option<usize> {
    let mut hits = NearHits::new();
    for &(i, t) in cands {
        hits.push(
            i,
            LocalHit {
                t,
                p: [0.0; 3],
                n: [0.0, 0.0, 1.0],
            },
        );
    }
    pick_nearest(faces, [0.0, 0.0, 1.0], hits.as_mut_slice()).map(|(i, _)| i)
}

/// 今の点の面の物（ふつうは 1〜2 個）を引いて、`tmin` を決める補助
struct SkipObjs<'a> {
    faces: &'a [Face],
    skip: &'a [usize],
    at: [usize; 4],
    few: bool,
    /// 光の向き
    k: V3,
    /// 今の点で最後に当たった面が重なった面の組にあれば、その順
    stack: Option<Stack>,
}

impl<'a> SkipObjs<'a> {
    fn new(faces: &'a [Face], skip: &'a [usize], k: V3) -> Self {
        let mut at = [usize::MAX; 4];
        let few = skip.len() <= at.len();
        if few {
            for (a, &j) in at.iter_mut().zip(skip) {
                *a = faces[j].object;
            }
        }
        Self {
            faces,
            skip,
            at,
            few,
            k,
            stack: skip.last().and_then(|&j| faces[j].stack),
        }
    }

    #[inline]
    fn tmin(&self, i: usize) -> f64 {
        // 同じ所に重なった面どうしは、光の向きで先にある面だけが残っている（反射して戻る光は、通った面にもう一度当たる）
        if let Some(a) = self.stack {
            if let Some(b) = self.faces[i].stack.filter(|b| b.first == a.first) {
                let ahead = stack_rank(self.faces, b, self.k) > stack_rank(self.faces, a, self.k);
                return if ahead { MIN_T } else { SELF_EPS };
            }
        }
        let o = self.faces[i].object;
        let here = if self.few {
            self.at[..self.skip.len()].contains(&o)
        } else {
            self.skip.iter().any(|&j| self.faces[j].object == o)
        };
        if here {
            SELF_EPS
        } else {
            MIN_T
        }
    }
}

/// 最も近い交点（BVH 経由）
pub(super) fn nearest_bvh(
    faces: &[Face],
    bound: impl Fn(usize) -> Reach,
    loose: &[usize],
    bvh: &crate::bvh::Bvh,
    p: V3,
    k: V3,
    skip: &[usize],
) -> Option<(usize, LocalHit)> {
    let mut hits = NearHits::new();
    let sk = SkipObjs::new(faces, skip, k);
    let mut test = |i: usize| -> f64 {
        if let Some(h) = intersect(&faces[i], bound(i), p, k, sk.tmin(i)) {
            hits.push(i, h)
        } else {
            hits.t_min
        }
    };
    let mut tmax = f64::INFINITY;
    for &i in loose {
        tmax = test(i);
    }
    let inv = k.map(|x| 1.0 / x);
    bvh.visit(p, inv, tmax, &mut test);
    pick_nearest(faces, k, hits.as_mut_slice())
}

/// 最も近い交点（全面の線形走査、単体試験用）
pub(super) fn nearest_brute(
    faces: &[Face],
    bound: impl Fn(usize) -> Reach,
    p: V3,
    k: V3,
    skip: &[usize],
) -> Option<(usize, LocalHit)> {
    let mut hits = NearHits::new();
    let sk = SkipObjs::new(faces, skip, k);
    for i in 0..faces.len() {
        if let Some(h) = intersect(&faces[i], bound(i), p, k, sk.tmin(i)) {
            hits.push(i, h);
        }
    }
    pick_nearest(faces, k, hits.as_mut_slice())
}
