//! 平面の点・向きと矩形（図の画素の座標、下が正）。丸め方は egui の `Pos2`・`Vec2`・`Rect` と同じにしてある
//! （当て板で写したとき、形がビットまで同じになるように）

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// 点と向きの両方に使う 2 つ組
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

/// `V2 { x, y }` の短い書き方
pub const fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}

impl V2 {
    pub const ZERO: V2 = v2(0.0, 0.0);
    pub const X: V2 = v2(1.0, 0.0);
    pub const Y: V2 = v2(0.0, 1.0);

    pub const fn splat(v: f32) -> V2 {
        v2(v, v)
    }

    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    pub fn length_sq(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    /// 長さ 1 に（長さ 0 ならそのまま）
    pub fn normalized(self) -> V2 {
        let len = self.length();
        if len <= 0.0 {
            self
        } else {
            self / len
        }
    }

    pub fn dot(self, o: V2) -> f32 {
        self.x * o.x + self.y * o.y
    }

    /// 軸 axis（0 = x、ほかは y）の成分
    pub fn at(self, axis: usize) -> f32 {
        if axis == 0 {
            self.x
        } else {
            self.y
        }
    }

    /// 軸 axis の成分を v にしたもの
    pub fn with(self, axis: usize, v: f32) -> V2 {
        if axis == 0 {
            v2(v, self.y)
        } else {
            v2(self.x, v)
        }
    }
}

impl From<[f32; 2]> for V2 {
    fn from(p: [f32; 2]) -> V2 {
        v2(p[0], p[1])
    }
}

impl From<V2> for [f32; 2] {
    fn from(p: V2) -> [f32; 2] {
        [p.x, p.y]
    }
}

impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        v2(self.x + o.x, self.y + o.y)
    }
}

impl AddAssign for V2 {
    fn add_assign(&mut self, o: V2) {
        *self = *self + o;
    }
}

impl Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        v2(self.x - o.x, self.y - o.y)
    }
}

impl SubAssign for V2 {
    fn sub_assign(&mut self, o: V2) {
        *self = *self - o;
    }
}

impl Mul<f32> for V2 {
    type Output = V2;
    fn mul(self, f: f32) -> V2 {
        v2(self.x * f, self.y * f)
    }
}

impl Div<f32> for V2 {
    type Output = V2;
    fn div(self, f: f32) -> V2 {
        v2(self.x / f, self.y / f)
    }
}

impl Neg for V2 {
    type Output = V2;
    fn neg(self) -> V2 {
        v2(-self.x, -self.y)
    }
}

/// 軸に沿った矩形（min が左上）
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect2 {
    pub min: V2,
    pub max: V2,
}

impl Rect2 {
    pub const fn from_min_max(min: V2, max: V2) -> Rect2 {
        Rect2 { min, max }
    }

    pub fn from_min_size(min: V2, size: V2) -> Rect2 {
        Rect2::from_min_max(min, min + size)
    }

    pub fn from_center_size(c: V2, size: V2) -> Rect2 {
        Rect2::from_min_max(c - size * 0.5, c + size * 0.5)
    }

    pub fn from_two_pos(a: V2, b: V2) -> Rect2 {
        Rect2::from_min_max(
            v2(a.x.min(b.x), a.y.min(b.y)),
            v2(a.x.max(b.x), a.y.max(b.y)),
        )
    }

    pub fn size(&self) -> V2 {
        self.max - self.min
    }

    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    pub fn center(&self) -> V2 {
        v2(
            (self.min.x + self.max.x) / 2.0,
            (self.min.y + self.max.y) / 2.0,
        )
    }

    pub fn left(&self) -> f32 {
        self.min.x
    }
    pub fn right(&self) -> f32 {
        self.max.x
    }
    pub fn top(&self) -> f32 {
        self.min.y
    }
    pub fn bottom(&self) -> f32 {
        self.max.y
    }

    pub fn expand(self, r: f32) -> Rect2 {
        Rect2::from_min_max(self.min - V2::splat(r), self.max + V2::splat(r))
    }

    pub fn shrink(self, r: f32) -> Rect2 {
        self.shrink2(V2::splat(r))
    }

    pub fn shrink2(self, r: V2) -> Rect2 {
        Rect2::from_min_max(self.min + r, self.max - r)
    }

    pub fn translate(self, d: V2) -> Rect2 {
        Rect2::from_min_size(self.min + d, self.size())
    }

    pub fn intersects(self, o: Rect2) -> bool {
        self.min.x <= o.max.x
            && o.min.x <= self.max.x
            && self.min.y <= o.max.y
            && o.min.y <= self.max.y
    }

    /// 重なる所（重ならなければ幅か高さが負）
    pub fn intersect(self, o: Rect2) -> Rect2 {
        Rect2::from_min_max(
            v2(self.min.x.max(o.min.x), self.min.y.max(o.min.y)),
            v2(self.max.x.min(o.max.x), self.max.y.min(o.max.y)),
        )
    }

    /// 幅も高さも正
    pub fn is_positive(&self) -> bool {
        self.min.x < self.max.x && self.min.y < self.max.y
    }

    pub fn contains(&self, p: V2) -> bool {
        self.min.x <= p.x && p.x <= self.max.x && self.min.y <= p.y && p.y <= self.max.y
    }

    /// 軸 axis（0 = 横、1 = 縦）の範囲
    pub fn range(&self, axis: usize) -> [f32; 2] {
        [self.min.at(axis), self.max.at(axis)]
    }
}

/// 字・形を点に合わせる向き（横・縦それぞれ、点が始まり・真ん中・終わりのどこに来るか）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Min,
    Center,
    Max,
}

/// 大きさ size のものを、[`Align`] の横・縦の合わせ方で点 pos に置いた矩形
pub fn anchor(align: [Align; 2], pos: V2, size: V2) -> Rect2 {
    let at = |a: Align, p: f32, s: f32| match a {
        Align::Min => p,
        Align::Center => p - 0.5 * s,
        Align::Max => p - s,
    };
    Rect2::from_min_size(
        v2(at(align[0], pos.x, size.x), at(align[1], pos.y, size.y)),
        size,
    )
}

/// 点の [最小, 最大]（点が無ければ [∞, -∞]）
pub fn bounds<'a>(pts: impl IntoIterator<Item = &'a [f64; 2]>) -> [[f64; 2]; 2] {
    let empty = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    pts.into_iter().fold(empty, |a, &p| join(a, [p, p]))
}

/// 2 つの範囲を合わせた範囲（[`bounds`] の答え。空の範囲は効かない）
pub fn join([la, ha]: [[f64; 2]; 2], [lb, hb]: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    [
        [la[0].min(lb[0]), la[1].min(lb[1])],
        [ha[0].max(hb[0]), ha[1].max(hb[1])],
    ]
}
