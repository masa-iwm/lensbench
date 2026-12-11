//! 順次の面だけでは閉じない立体（プリズム）の本当の形: 面を切る条件と、順次の系に無い面（場面で使う）

use lensbench_core::math::{add, dot, mv, sub, M3, V3};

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
    /// 立体の中の硝材（中空なら空）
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
