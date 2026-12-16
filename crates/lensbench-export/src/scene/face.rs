//! 場面の面（[`Face`]）: 回転対称な面と、トロイダル面・自由曲面・軸外の切り出しの形

use lensbench_core::freeform;
use lensbench_core::math::*;
use lensbench_core::shape::Shape;
use lensbench_core::surface::Surface;
use lensbench_core::system::Frame;
use lensbench_core::trace::{sag, sag_toroidal};

use super::circle_extent;

/// 回転対称な面（局所座標で z = sag(r)、半径 semi まで。その外は外径 rim まで平ら）
#[derive(Debug, Clone)]
pub struct Face {
    pub frame: Frame,
    pub c: f64,
    pub k: f64,
    pub asph: Vec<f64>,
    /// x・y に依る面（トロイダル面: c・k・asph は y の曲線、cx は x の回転の曲率。
    /// Zernike・Grid Sag の面: `free` に面のデータ）
    pub toroidal: bool,
    /// Zernike・Grid Sag の面（形は [`lensbench_core::freeform::sag_xy`]）
    pub free: Option<Box<Surface>>,
    pub cx: f64,
    pub semi: f64,
    /// 描く円の中心（局所の x・y）。軸外の切り出し（偏心した円の開口、軸外放物面鏡など）は親の面の頂点から
    /// ずれた所の半径 semi の円だけを描く。[`Face::point`]・[`Face::normal`] の (x, y) はこの中心からの位置
    pub off: [f64; 2],
    /// 面番号
    pub surf: usize,
}

impl Face {
    pub(super) fn from_surface(d: &Surface, frame: Frame, semi: f64, surf: usize) -> Face {
        let sh = d.shape();
        let free = sh.is_freeform();
        // Cylinder Fresnel の基板は y だけの関数（回転半径が無限のトロイダル面と同じ形）。
        // Fresnel は平面に描く（屈折の傾きだけを持つ）
        let toroidal = matches!(sh, Shape::Toroid { .. } | Shape::Cylinder(_)) || free;
        let curved = free
            || matches!(
                sh,
                Shape::Conic { .. }
                    | Shape::EvenAsphere(_)
                    | Shape::Toroid { .. }
                    | Shape::Cylinder(_)
                    | Shape::ConicTilted { .. }
            );
        let mut semi = semi;
        // 半球を超える面は、サグが決まる半径までにする
        if curved && d.c != 0.0 && 1.0 + d.k > 0.0 {
            let rmax = 1.0 / (d.c.abs() * (1.0 + d.k).sqrt());
            semi = semi.min(rmax * (1.0 - 1e-9));
        }
        Face {
            frame,
            c: if curved { d.c } else { 0.0 },
            k: if curved { d.k } else { 0.0 },
            asph: if free
                || matches!(
                    sh,
                    Shape::EvenAsphere(_) | Shape::Toroid { .. } | Shape::Cylinder(_)
                ) {
                d.asph().to_vec()
            } else {
                Vec::new()
            },
            toroidal,
            cx: match sh {
                Shape::Toroid { cx, .. } => cx,
                _ => 0.0,
            },
            free: free.then(|| Box::new(d.clone())),
            semi,
            off: [0.0; 2],
            surf,
        }
    }

    /// 頂点が frame の原点の、半径 semi の平面
    pub(super) fn flat(frame: Frame, semi: f64, surf: usize) -> Face {
        Face {
            frame,
            c: 0.0,
            k: 0.0,
            asph: Vec::new(),
            toroidal: false,
            free: None,
            cx: 0.0,
            semi,
            off: [0.0; 2],
            surf,
        }
    }

    /// 描く円を、局所の off を中心にした半径 semi の円にする（軸外の切り出し）
    pub(super) fn cut_at(mut self, off: [f64; 2], semi: f64) -> Face {
        let mut semi = semi;
        // 半球を超える面は、サグが決まる半径までにする
        if self.c != 0.0 && 1.0 + self.k > 0.0 {
            let rmax = 1.0 / (self.c.abs() * (1.0 + self.k).sqrt());
            semi = semi.min((rmax * (1.0 - 1e-9) - off[0].hypot(off[1])).max(0.0));
        }
        self.off = off;
        self.semi = semi;
        self
    }

    /// 軸のまわりに回転対称に描けない面（トロイダル面・自由曲面・軸外の切り出し）
    pub fn asymmetric(&self) -> bool {
        self.toroidal || self.off != [0.0; 2]
    }

    /// 描く円の中で、局所 z の最小と最大（円の縁と中心と、親の頂点が円の中にあれば頂点）
    pub fn z_range(&self) -> (f64, f64) {
        const NA: usize = 64;
        let mut lo = self.point_z(0.0, 0.0);
        let mut hi = lo;
        let mut put = |z: f64| {
            lo = lo.min(z);
            hi = hi.max(z);
        };
        if self.off[0].hypot(self.off[1]) <= self.semi {
            put(self.point_z(-self.off[0], -self.off[1]));
        }
        for a in 0..NA {
            let t = std::f64::consts::TAU * a as f64 / NA as f64;
            put(self.point_z(self.semi * t.cos(), self.semi * t.sin()));
        }
        (lo, hi)
    }

    fn point_z(&self, x: f64, y: f64) -> f64 {
        if self.asymmetric() {
            self.sag_tor(x, y).0
        } else {
            self.sag(x.hypot(y))
        }
    }

    /// 局所の半径 r でのサグ（semi の外は semi でのサグ）。軸外の切り出しの面では親の頂点からの半径で、semi で止めない
    pub fn sag(&self, r: f64) -> f64 {
        if self.off != [0.0; 2] {
            return sag(self.c, self.k, &self.asph, r * r).0;
        }
        let r = r.abs().min(self.semi);
        sag(self.c, self.k, &self.asph, r * r).0
    }

    /// 回転対称でない面（[`Self::asymmetric`]）のサグと傾き。(x, y) は描く円の中心から（semi の外は semi の円の上の値）
    fn sag_tor(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let r = x.hypot(y);
        let (x, y) = if r > self.semi {
            (x * self.semi / r, y * self.semi / r)
        } else {
            (x, y)
        };
        let (x, y) = (x + self.off[0], y + self.off[1]);
        if !self.toroidal {
            let (z, dz) = sag(self.c, self.k, &self.asph, x * x + y * y);
            return (z, 2.0 * dz * x, 2.0 * dz * y);
        }
        if let Some(d) = &self.free {
            let v = freeform::sag_xy(d, x, y);
            if v.0.is_finite() && v.1.is_finite() && v.2.is_finite() {
                return v;
            }
            // Grid Sag の格子の外は基準の面で描く
            let (z, dz) = sag(self.c, self.k, &self.asph, x * x + y * y);
            return (z, 2.0 * dz * x, 2.0 * dz * y);
        }
        sag_toroidal(self.c, self.k, &self.asph, self.cx, x, y)
    }

    /// 局所の (x, y)（描く円の中心から）の点の大域座標（semi の外は平ら）
    pub fn point(&self, x: f64, y: f64) -> V3 {
        let z = self.point_z(x, y);
        self.to_global([x + self.off[0], y + self.off[1], z])
    }

    /// 局所の (x, y)（描く円の中心から）での単位法線（大域、局所の +z 側を向く）
    pub fn normal(&self, x: f64, y: f64) -> V3 {
        let r = x.hypot(y);
        let n = if self.asymmetric() && r < self.semi {
            let (_, zx, zy) = self.sag_tor(x, y);
            normalize([-zx, -zy, 1.0])
        } else if r >= self.semi || r == 0.0 {
            [0.0, 0.0, 1.0]
        } else {
            let (_, dz) = sag(self.c, self.k, &self.asph, r * r);
            normalize([-2.0 * dz * x, -2.0 * dz * y, 1.0])
        };
        mv(&self.frame.r, n)
    }

    pub fn to_global(&self, l: V3) -> V3 {
        add(self.frame.o, mv(&self.frame.r, l))
    }

    pub fn axis(&self) -> V3 {
        col(&self.frame.r, 2)
    }

    /// 半径 rim までの面の箱を put に渡す。回転対称の面は局所 z が一定の円の重なりなので、半径ごとの円の
    /// 箱を式で（中心 ± 半径 × 軸に直交する成分）出す。半径は網（[`crate::mesh`] の既定 16 輪）を含む
    /// 32 輪と rim。トロイダル・自由曲面は周を細かく取った点で見る
    pub fn extent(&self, rim: f64, put: &mut impl FnMut(V3)) {
        const NR: usize = 32;
        const NA: usize = 256;
        put(self.point(0.0, 0.0));
        if rim <= 0.0 {
            return;
        }
        let top = if self.semi > 0.0 { self.semi } else { rim };
        let mut radii: Vec<f64> = (1..=NR).map(|i| top * i as f64 / NR as f64).collect();
        if rim > top {
            radii.push(rim);
        }
        for r in radii {
            if self.asymmetric() {
                for a in 0..NA {
                    let t = 2.0 * std::f64::consts::PI * a as f64 / NA as f64;
                    put(self.point(r * t.cos(), r * t.sin()));
                }
            } else {
                circle_extent(&self.frame, self.sag(r), r, put);
            }
        }
    }

    /// 頂点を中心に描く球面（または平面）か: 円錐係数・非球面係数がない
    pub fn is_spherical(&self) -> bool {
        !self.asymmetric() && self.k == 0.0 && self.asph.iter().all(|&a| a == 0.0)
    }
}
