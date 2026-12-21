//! 順次の面だけでは閉じない立体（プリズム）の本当の形: 面を切る条件と、順次の系に無い面（場面で使う）

use lensbench_core::math::{add, cross, dot, mv, normalize, scale, sub, M3, V3};

/// 立体の内側の条件（大域の座標）
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cut {
    /// n·p ≤ d の側
    Half { n: V3, d: f64 },
    /// 点 o を通る向き u（単位）の直線から r 以内
    Round { o: V3, u: V3, r: f64 },
}

impl Cut {
    /// 点 p（大域）が内側か（tol だけ外も内とみなす: 自分の面の上の点）
    pub fn keeps(&self, p: V3, tol: f64) -> bool {
        match *self {
            Cut::Half { n, d } => dot(n, p) <= d + tol,
            Cut::Round { o, u, r } => {
                let w = sub(p, o);
                let a = dot(w, u);
                let q = sub(w, [u[0] * a, u[1] * a, u[2] * a]);
                dot(q, q).sqrt() <= r + tol
            }
        }
    }

    /// 形の座標 (o, r)（p_大域 = o + r p）で書いた条件を大域へ
    pub fn placed(&self, o: V3, r: &M3) -> Cut {
        match *self {
            Cut::Half { n, d } => {
                let n = mv(r, n);
                Cut::Half {
                    n,
                    d: d + dot(n, o),
                }
            }
            Cut::Round { o: c, u, r: rr } => Cut::Round {
                o: add(o, mv(r, c)),
                u: mv(r, u),
                r: rr,
            },
        }
    }
}

/// 順次の系に無い、立体を閉じる面の形（面の局所座標）
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SideShape {
    /// z = 0 の平面の、原点から extent までの所（[`Outline::cuts`] で切る）
    Plane { extent: f64 },
    /// z 軸のまわりの半径 r の円柱の z0〜z1（[`Outline::cuts`] で切る）
    Cylinder { r: f64, z0: f64, z1: f64 },
}

/// 立体を閉じる面（大域の局所座標。平面の +z・円柱の外向きが立体の外）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Side {
    pub o: V3,
    pub r: M3,
    pub shape: SideShape,
}

/// 立体の本当の形（[`crate::SurfOrigin::outline`]）。同じ立体の面は同じものを指す
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outline {
    /// 立体の内側（面はこの中だけ。自分の面の条件は面の上で 0 なので、全部の面に同じ並びを使う）
    pub cuts: Vec<Cut>,
    /// 立体を閉じる、順次の系に無い面（中実だけ）
    pub sides: Vec<Side>,
    /// 立体の中のガラス（中空なら空）
    pub glass: String,
    /// 寸法の目安 [mm]（内側を見る余裕）
    pub size: f64,
}

impl Outline {
    /// 点 p（大域）が立体の内側（面の上を含む）か
    pub fn keeps(&self, p: V3) -> bool {
        let tol = 1e-9 * (1.0 + self.size);
        self.cuts.iter().all(|c| c.keeps(p, tol))
    }
}

/// 円柱の内側を近似する半空間の数（描く形だけ）
const ROUND_SIDES: usize = 48;

/// 条件を半空間 (n, d)（n·p ≤ d）の並びに（円柱は外接する正多角柱で近似する。描く形だけ）
fn halfspaces(cuts: &[Cut]) -> Vec<(V3, f64)> {
    let mut v = Vec::new();
    for c in cuts {
        match *c {
            Cut::Half { n, d } => {
                let l = dot(n, n).sqrt();
                v.push((scale(n, 1.0 / l), d / l));
            }
            Cut::Round { o, u, r } => {
                // u に直交する 2 本
                let a = if u[0].abs() < 0.9 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 1.0, 0.0]
                };
                let e1 = normalize(cross(u, a));
                let e2 = cross(u, e1);
                // 外接する多角形（辺の中点が円の上）: 頂点が円の外に出るので、辺の距離を r にする
                for k in 0..ROUND_SIDES {
                    let t = std::f64::consts::TAU * k as f64 / ROUND_SIDES as f64;
                    let n = add(scale(e1, t.cos()), scale(e2, t.sin()));
                    v.push((n, r + dot(n, o)));
                }
            }
        }
    }
    v
}

/// 平面（点 o、法線 n）の上の、半径 big の正方形を半空間 hs で切った多角形（tol だけ外も残す）
fn clip_plane(o: V3, n: V3, big: f64, hs: &[(V3, f64)], tol: f64) -> Vec<V3> {
    let a = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let e1 = normalize(cross(n, a));
    let e2 = cross(n, e1);
    let mut poly: Vec<V3> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .map(|&(x, y)| add(o, add(scale(e1, x * big), scale(e2, y * big))))
        .collect();
    for &(m, d) in hs {
        if poly.is_empty() {
            break;
        }
        let f = |p: V3| dot(m, p) - d - tol;
        let mut out = Vec::new();
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            let (fp, fq) = (f(p), f(q));
            if fp <= 0.0 {
                out.push(p);
            }
            if (fp < 0.0 && fq > 0.0) || (fp > 0.0 && fq < 0.0) {
                let t = fp / (fp - fq);
                out.push(add(p, scale(sub(q, p), t)));
            }
        }
        poly = out;
    }
    poly
}

/// 条件 cuts の凸な立体の頂点（円柱は多角柱で近似。寸法の目安 size の 4 倍の箱の中）
pub fn solid_vertices(cuts: &[Cut], size: f64) -> Vec<V3> {
    let hs = halfspaces(cuts);
    let tol = 1e-12 * (1.0 + size);
    let mut pts = Vec::new();
    for (i, &(n, d)) in hs.iter().enumerate() {
        let others: Vec<(V3, f64)> = hs
            .iter()
            .enumerate()
            .filter(|&(k, _)| k != i)
            .map(|(_, &h)| h)
            .collect();
        pts.extend(clip_plane(scale(n, d), n, 4.0 * size, &others, tol));
    }
    dedup(pts, size)
}

/// 近い点（寸法の 1e-7 以内）をまとめる
fn dedup(pts: Vec<V3>, size: f64) -> Vec<V3> {
    let eps = 1e-7 * (1.0 + size);
    let mut out: Vec<V3> = Vec::new();
    for p in pts {
        if !out.iter().any(|&q| {
            let d = sub(p, q);
            dot(d, d).sqrt() <= eps
        }) {
            out.push(p);
        }
    }
    out
}

/// 平面（点 o、法線 n）の上の、条件 cuts の内側の多角形（鏡の板の形）
pub fn plane_polygon(cuts: &[Cut], o: V3, n: V3, size: f64) -> Vec<V3> {
    let hs = halfspaces(cuts);
    dedup(
        clip_plane(o, n, 4.0 * size, &hs, 1e-12 * (1.0 + size)),
        size,
    )
}
