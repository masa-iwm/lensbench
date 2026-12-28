//! 面ごとの、光の進む向き（局所の z の向きなら +1、逆なら −1）
//!
//! 球面・二次曲面の 2 つの交点のどちらを採るか、近軸の追跡の曲率・厚さの符号、像面のずらしの向きは、どれもこの値で決まる。
//! 光はミラーで反転する。座標ブレーク・面の傾きは、局所の z が裏返るときに符号が替わる（ミラーの後を 180° 回して正の
//! 間隔で続ける書き方と、負の間隔でそのまま続ける書き方が、同じ結果になる）。
//!
//! 主光線の実際の向きでは決めない。90° 折り曲げの放物面ミラーのように、光線が空間の向きと逆に進み、頂点から遠い側の交点が
//! 正しい系がある。

use crate::form::Form;
use crate::math::*;
use crate::surface::{After, Surface};
use crate::system::{step_frame, System};

/// 面ごとの光の進む向き
#[derive(Debug, Clone, Default)]
pub(crate) struct LightWay {
    /// 面に向かう光（面の局所の z に対して）
    pub into: Vec<f64>,
    /// 面の後ろの光（面の厚さを測る向きの z に対して。面の後の傾きを含む）
    pub after: Vec<f64>,
}

/// 内積がこれより小さければ、間隔の符号によらず裏返しとみなす（180° から 8° まで。傾きの公差で少しずれても替わらない）
const TURNED: f64 = -0.99;
/// 後の間隔がどれも 0 で符号を見られないとき、裏返しとみなす内積（120°）
const TURNED_NO_GAP: f64 = -0.5;
/// 90° とみなす内積の丸め（裏返さない）
const SQUARE: f64 = -1e-9;

/// 直前まで dir の向きだった光を、z 軸が z の座標系で見た向き。axis は光軸の向き、gap は新しい座標系で光が最初に進む
/// 間隔（[`first_gap`]）。
///
/// 軸外しの放物面で光軸を 90° より大きく回して負の間隔で続ける書き方では、頂点で反射した光軸と z の向きが合っていても、
/// 光は z の逆へ進む。ほぼ 180° の食い違いでなければ、間隔の符号が光軸の向きと合うときだけ裏返す
fn seen(dir: f64, axis: V3, z: V3, gap: impl Fn() -> f64) -> f64 {
    let dot = dir * dot(axis, z);
    let turned = if dot >= SQUARE || dot.is_nan() {
        false
    } else if dot <= TURNED {
        true
    } else {
        match gap() {
            0.0 => dot < TURNED_NO_GAP,
            t => t * dir < 0.0,
        }
    };
    if turned {
        -dir
    } else {
        dir
    }
}

/// 光軸の向きを変えうる面（平らな鏡と空気の中の仮の面のほか）。その後の光軸は、頂点で反射した向きとは限らない
fn bends(d: &Surface) -> bool {
    d.c != 0.0 || d.form != Form::Standard || !(d.is_mirror() || d.mat.is_air())
}

/// 傾きが局所の z の向きを変えるか（ずらすだけ・z のまわりに回すだけなら変えない）
fn tips(d: &[f64; 5]) -> bool {
    d[2] != 0.0 || d[3] != 0.0
}

/// 面の後ろの座標の z の向きが、面の前の座標と（面の前の傾きの後の座標とも）違うことがあるか
fn turns(d: &Surface) -> bool {
    (d.is_coord_break() && tips(&d.cb()))
        || d.before.as_ref().is_some_and(|b| tips(&b.d))
        || matches!(&d.after, After::Tilt(a) if tips(&a.d))
}

/// 面 j の座標系で光が最初に進む、0 でない間隔（z の向きが次に変わるまでに無ければ 0）。間のミラーの後は符号を替え、
/// 面 j に向かう光（before。面 j がミラーなら替える）か、面 j の後ろの光の向きで見た値にする
fn first_gap(sf: &[Surface], j: usize, before: bool) -> f64 {
    if before && matches!(&sf[j].after, After::Tilt(a) if tips(&a.d)) {
        return 0.0;
    }
    let mut sign = 1.0;
    for (i, d) in sf.iter().enumerate().skip(j).filter(|(_, d)| !d.ignore) {
        if i > j && turns(d) {
            break;
        }
        if (i > j || before) && d.is_mirror() {
            sign = -sign;
        }
        if d.t != 0.0 {
            return sign * d.t;
        }
    }
    0.0
}

/// 面に着いた光（面の前の座標で見る）
#[derive(Debug, Clone, Copy)]
struct Light {
    /// 局所の z に対する向き
    now: f64,
    /// 光軸の向き（頂点に当たる光を平らな面として反射させた向き）
    axis: V3,
    /// 光軸が確かな所の後に、光軸を曲げうる面があったか
    bent: bool,
}

impl Light {
    const START: Light = Light {
        now: 1.0,
        axis: [0.0, 0.0, 1.0],
        bent: false,
    };

    /// 面 j を通す。戻り値は (面に向かう光の向き, 面の後ろの光の向き)
    fn step(&mut self, sf: &[Surface], j: usize) -> (f64, f64) {
        let d = &sf[j];
        if d.ignore {
            return (self.now, self.now);
        }
        let ((_, own), (_, next)) = step_frame([0.0; 3], I3, d);
        let (z, zn) = (col(&own, 2), col(&next, 2));
        let into;
        if d.is_coord_break() {
            self.now = seen(self.now, self.axis, z, || first_gap(sf, j, false));
            into = self.now;
        } else {
            // 面の前の傾きが無ければ、直前の間隔を進んだ向きのまま
            if d.before.is_some() {
                self.now = seen(self.now, self.axis, z, || first_gap(sf, j, true));
            }
            into = self.now;
            if d.is_mirror() {
                self.now = -self.now;
                self.axis = sub(self.axis, scale(z, 2.0 * dot(self.axis, z)));
            }
            self.bent |= bends(d);
            if turns(d) {
                self.now = seen(self.now, self.axis, zn, || first_gap(sf, j, false));
            }
        }
        // 光が間隔を進んだ座標では、z が光軸。面の後の間隔は、傾いた鏡から次の面へ座標を移すだけのことがあるので、
        // 光軸の向きと食い違うときだけ
        let off = self.now * dot(self.axis, zn) < 0.0;
        if d.t * self.now > 0.0 && (off || (d.is_coord_break() && self.bent)) {
            self.axis = scale(zn, self.now);
            self.bent = false;
        }
        self.axis = mtv(&next, self.axis);
        (into, self.now)
    }
}

/// z の向きを変える面が無いか（光の向きはミラーの数だけで決まる）
fn straight(sf: &[Surface]) -> bool {
    !sf.iter().any(|d| !d.ignore && turns(d))
}

/// 系の面ごとの光の進む向き（無視する面は直前の値を写す）
pub(crate) fn light_way(s: &System) -> LightWay {
    let sf = &s.surfaces;
    if straight(sf) {
        let mut now = 1.0;
        let step = |d: &Surface| {
            let into = now;
            if !d.ignore && d.is_mirror() && !d.is_coord_break() {
                now = -now;
            }
            (into, now)
        };
        let (into, after) = sf.iter().map(step).unzip();
        return LightWay { into, after };
    }
    let mut light = Light::START;
    let (into, after) = (0..sf.len()).map(|j| light.step(sf, j)).unzip();
    LightWay { into, after }
}

impl System {
    /// 面 j に向かう光の進む向き（面の局所の z の向きなら 1、逆なら −1）
    pub fn light_into(&self, j: usize) -> f64 {
        self.light_way().into[j]
    }

    /// 面 j の後ろの光の進む向き（面の厚さを測る z の向きなら 1、逆なら −1）。光の進む向きの長さに掛けると厚さになる
    pub fn light_after(&self, j: usize) -> f64 {
        self.light_way().after[j]
    }

    /// この系の面 k に着いた光が、別の系 tail の面 at 以降へ続くとき、光の向きが tail だけで決めたもの
    /// （[`System::light_into`]・[`System::light_after`]）と同じか。面 k と at は同じ所にある面（ゴーストの一覧が、
    /// 展開した系を 2 つの系に区切って追えるかを見る）
    pub fn light_goes_on(&self, k: usize, tail: &System, at: usize) -> bool {
        let (sf, st) = (&self.surfaces, &tail.surfaces);
        let way = tail.light_way();
        if straight(st) {
            return self.light_into(k) == way.into[at];
        }
        let mut light = Light::START;
        for j in 0..k {
            light.step(sf, j);
        }
        (at..st.len()).all(|j| light.step(st, j) == (way.into[j], way.after[j]))
    }
}
