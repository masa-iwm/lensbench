//! 場面の面（[`Face`]）: 回転対称な面と、トロイダル面・自由曲面・軸外の切り出しの形

use lensbench_core::freeform;
use lensbench_core::math::*;
use lensbench_core::shape::Shape;
use lensbench_core::surface::Surface;
use lensbench_core::system::Frame;
use lensbench_core::trace::{sag, sag_toroidal};

use super::circle_extent;

/// 縁を 256 点で見るときの、点の間のいちばん遠い所までの余裕（長さの割合）
const EDGE_SPARE: f64 = 1e-3;

/// 描く範囲の形（中心は [`Face::off`]）
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Outline {
    /// 半径 [`Face::semi`] の円
    #[default]
    Circle,
    /// 楕円（局所の x・y の半軸）
    Ellipse([f64; 2]),
    /// 長方形（局所の x・y の半幅）
    Rect([f64; 2]),
}

impl Outline {
    /// 中心から縁のいちばん遠い点までの距離（円は渡した半径）
    fn reach(&self, circle: f64) -> f64 {
        match self {
            Outline::Circle => circle,
            Outline::Ellipse([a, b]) => a.max(*b),
            Outline::Rect([a, b]) => a.hypot(*b),
        }
    }

    /// 局所の x・y の半幅（円は None）
    pub fn half(&self) -> Option<[f64; 2]> {
        match *self {
            Outline::Circle => None,
            Outline::Ellipse(h) | Outline::Rect(h) => Some(h),
        }
    }

    /// 半幅だけを替えた同じ種類の形（円は円のまま）
    pub(super) fn with(&self, h: [f64; 2]) -> Outline {
        match self {
            Outline::Circle => Outline::Circle,
            Outline::Ellipse(_) => Outline::Ellipse(h),
            Outline::Rect(_) => Outline::Rect(h),
        }
    }

    fn scaled(&self, k: f64) -> Outline {
        self.half().map_or(*self, |h| self.with(h.map(|v| v * k)))
    }

    /// 縁を d だけ外へ広げた形（円はそのまま）
    pub(super) fn widened(&self, d: f64) -> Outline {
        self.half().map_or(*self, |h| self.with(h.map(|v| v + d)))
    }
}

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
    /// 描く範囲の形。円でなければ semi は中心から縁のいちばん遠い点までで、[`Face::point`]・[`Face::normal`] の
    /// (x, y) は、半径 semi の円の中の点をこの形に写す（円の網・断面・輪郭がそのまま楕円・長方形のものになる）
    pub outline: Outline,
    /// 面番号
    pub surf: usize,
}

impl Face {
    pub(super) fn from_surface(d: &Surface, frame: Frame, semi: f64, surf: usize) -> Face {
        // 図面・形状の書き出しは設計の形で（面の誤差は図では見えない大きさ）
        let sh = d.nominal();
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
        // 半球を超える面は、サグが決まる半径までにする（x の向きの断面があればそれも）
        let x = d.x_section().map(|x| (x.c, x.k));
        for (c, k) in x.into_iter().chain([(d.c, d.k)]) {
            if curved && c != 0.0 && 1.0 + k > 0.0 {
                let rmax = 1.0 / (c.abs() * (1.0 + k).sqrt());
                semi = semi.min(rmax * (1.0 - 1e-9));
            }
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
            free: free.then(|| {
                let mut d = d.clone();
                d.figure_error = None;
                Box::new(d)
            }),
            semi,
            off: [0.0; 2],
            outline: Outline::Circle,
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
            outline: Outline::Circle,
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

    /// 描く範囲を、局所の off を中心にした楕円・長方形にする（楕円・矩形の開口。円は半径 semi の [`Self::cut_at`]）
    pub(super) fn cut_to(mut self, off: [f64; 2], outline: Outline, semi: f64) -> Face {
        if outline == Outline::Circle {
            return self.cut_at(off, semi);
        }
        self.off = off;
        self.outline = outline;
        self.semi = outline.reach(semi);
        // サグの決まらない所へ出る開口は、全部の点でサグが決まる大きさまで縮める
        let k = if self.toroidal && self.free.is_none() {
            self.toroid_fit()
        } else {
            self.conic_fit()
        };
        if k < 1.0 {
            self.outline = outline.scaled(k);
            self.semi *= k;
        }
        self
    }

    /// 切り出す前の面（親の頂点を中心にした円）
    pub(super) fn whole(mut self) -> Face {
        self.off = [0.0; 2];
        self.outline = Outline::Circle;
        self
    }

    /// 開口の形に切り出した面か
    pub(super) fn is_cut(&self) -> bool {
        self.off != [0.0; 2] || self.outline != Outline::Circle
    }

    /// 描く範囲の広さ（局所の x・y の平面で、π を除いた値）
    pub(super) fn area(&self) -> f64 {
        match self.outline {
            Outline::Circle => self.semi * self.semi,
            Outline::Ellipse([a, b]) => a * b,
            Outline::Rect([a, b]) => 4.0 / std::f64::consts::PI * a * b,
        }
    }

    /// 場面の点 p が、描く範囲の中にあるか（軸に沿って見て）
    pub(super) fn covers(&self, p: V3) -> bool {
        let q = mtv(&self.frame.r, sub(p, self.frame.o));
        self.spans(q[0] - self.off[0], q[1] - self.off[1])
    }

    /// 描く範囲の縁の点（中心から）。長方形の角（45° + k·90°）を含む
    fn edge(&self) -> impl Iterator<Item = [f64; 2]> + '_ {
        (0..256).map(|a| {
            let t = std::f64::consts::TAU * a as f64 / 256.0;
            self.within(self.semi * t.cos(), self.semi * t.sin())
        })
    }

    /// 円錐の面（基準の面が円錐の自由曲面も）で、描く範囲の全部が |r| < 1 / (|c|·√(1 + k)) に入る倍率（0〜1）
    fn conic_fit(&self) -> f64 {
        if self.c == 0.0 || 1.0 + self.k <= 0.0 {
            return 1.0;
        }
        // 楕円は [`Self::edge`] の点の間にいちばん遠い所があるので、その分の余裕を取る（長方形は角が点にある）
        let spare = match self.outline {
            Outline::Ellipse(_) => EDGE_SPARE,
            _ => 1e-9,
        };
        let rmax = (1.0 - spare) / (self.c.abs() * (1.0 + self.k).sqrt());
        let [ox, oy] = self.off;
        let cc = ox * ox + oy * oy - rmax * rmax;
        if cc >= 0.0 {
            return 0.0;
        }
        // |off + k·(x, y)| = rmax になる k
        let reach = |[x, y]: [f64; 2]| {
            let (aa, bb) = (x * x + y * y, ox * x + oy * y);
            if aa > 0.0 {
                ((bb * bb - aa * cc).sqrt() - bb) / aa
            } else {
                1.0
            }
        };
        self.edge().map(reach).fold(1.0, f64::min).max(0.0)
    }

    /// トロイダル面で、描く範囲の全部でサグが決まる倍率（0〜1）。x の限界は y のサグで変わる（|x| < |1/cx − z(y)|）ので、
    /// 範囲の中の点のサグを実際に求めて、二分法で決める
    fn toroid_fit(&self) -> f64 {
        const RINGS: usize = 16;
        let edge: Vec<[f64; 2]> = self.edge().collect();
        let fits = |k: f64| {
            (0..=RINGS).rev().all(|i| {
                let q = k * (1.0 + EDGE_SPARE) * i as f64 / RINGS as f64;
                edge.iter().all(|&[x, y]| {
                    let (x, y) = (q * x + self.off[0], q * y + self.off[1]);
                    let v = sag_toroidal(self.c, self.k, &self.asph, self.cx, x, y);
                    v.0.is_finite() && v.1.is_finite() && v.2.is_finite()
                })
            })
        };
        if fits(1.0) {
            return 1.0;
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..30 {
            let k = 0.5 * (lo + hi);
            if fits(k) {
                lo = k;
            } else {
                hi = k;
            }
        }
        lo
    }

    /// 軸のまわりに回転対称に描けない面（トロイダル面・自由曲面・軸外の切り出し・円でない範囲）
    pub fn asymmetric(&self) -> bool {
        self.toroidal || self.off != [0.0; 2] || self.outline != Outline::Circle
    }

    /// 半径 semi の円の中の点 (x, y) を、描く範囲の形の中の点（中心からの局所の x・y）に写す。円なら同じ点。
    /// 縁の点は縁へ、周の角度 45° + k·90° の点は長方形の角へ移る
    fn within(&self, x: f64, y: f64) -> [f64; 2] {
        let far = x.abs().max(y.abs());
        if self.semi <= 0.0 || far == 0.0 {
            return [x, y];
        }
        match self.outline {
            Outline::Circle => [x, y],
            Outline::Ellipse([a, b]) => [x * a / self.semi, y * b / self.semi],
            Outline::Rect([a, b]) => {
                let k = x.hypot(y) / far / self.semi;
                [x * k * a, y * k * b]
            }
        }
    }

    /// 縁の周の角度 t（[`Self::within`] の円の角度）での外向きの向き（局所の x・y、単位ベクトル）
    pub(crate) fn outward(&self, t: f64) -> [f64; 2] {
        let (c, s) = (t.cos(), t.sin());
        match self.outline {
            Outline::Circle => [c, s],
            Outline::Ellipse([a, b]) => {
                let (x, y) = (c * b, s * a);
                let l = x.hypot(y);
                if l > 0.0 {
                    [x / l, y / l]
                } else {
                    [c, s]
                }
            }
            Outline::Rect(_) if c.abs() >= s.abs() => [c.signum(), 0.0],
            Outline::Rect(_) => [0.0, s.signum()],
        }
    }

    /// 親の頂点が、描く範囲の中にあるか
    fn holds_vertex(&self) -> bool {
        self.spans(-self.off[0], -self.off[1])
    }

    /// 中心から (x, y) の所が、描く範囲の中にあるか
    fn spans(&self, x: f64, y: f64) -> bool {
        match self.outline {
            Outline::Circle => x.hypot(y) <= self.semi,
            Outline::Ellipse([a, b]) => (x / a).hypot(y / b) <= 1.0,
            Outline::Rect([a, b]) => x.abs() <= a && y.abs() <= b,
        }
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
        if self.holds_vertex() {
            put(self.point_z(-self.off[0], -self.off[1]));
        }
        for a in 0..NA {
            let t = std::f64::consts::TAU * a as f64 / NA as f64;
            let [x, y] = self.within(self.semi * t.cos(), self.semi * t.sin());
            put(self.point_z(x, y));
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

    /// 半径 semi の円の中の (x, y)（描く範囲の中心から。円でない範囲は [`Self::outline`] の形に写す）の点の大域座標（semi の
    /// 外は平ら）
    pub fn point(&self, x: f64, y: f64) -> V3 {
        let [x, y] = self.within(x, y);
        self.at(x, y)
    }

    /// 描く範囲の中心から局所の (x, y) だけ離れた点の大域座標（[`Self::point`] と違い、範囲の形に写さない）
    pub(crate) fn at(&self, x: f64, y: f64) -> V3 {
        let z = self.point_z(x, y);
        self.to_global([x + self.off[0], y + self.off[1], z])
    }

    /// 局所の (x, y)（描く円の中心から）での単位法線（大域、局所の +z 側を向く）
    pub fn normal(&self, x: f64, y: f64) -> V3 {
        let r = x.hypot(y);
        let n = if self.asymmetric() && r < self.semi {
            let [x, y] = self.within(x, y);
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

    /// 平面か（非球面・自由曲面・トロイダル面でない、曲率 0 の面）
    pub fn is_flat(&self) -> bool {
        self.c == 0.0 && !self.toroidal && self.asph.iter().all(|&a| a == 0.0)
    }

    /// 頂点を中心に描く球面（または平面）か: 円錐係数・非球面係数がない
    pub fn is_spherical(&self) -> bool {
        !self.asymmetric() && self.k == 0.0 && self.asph.iter().all(|&a| a == 0.0)
    }
}
