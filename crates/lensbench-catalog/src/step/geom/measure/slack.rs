//! 光軸から少しずれた穴を光軸と同じ軸の穴に読む（[`Ctx::slack`]）
use super::{hold_fits, Ctx, Measure, COAX_REL, PARALLEL_COS, SAME_REL};
use crate::step::geom::{cross, dot, perp, sub, unit, CylFace, Geo, V3};

/// 保持径の手がかりに合う穴が光軸から少しずれているとき、同じ軸の穴に読むずれの上限 [mm]（薄いミラーマウントの座ぐりは
/// 止めねじの側へ 0.4 mm ずれている。素子は光軸に置く。キューブの台とインサートの口は 0.13 mm ずれている）
pub(super) const SLACK_MM: f64 = 0.5;

/// 2 つの測りの枠の外径が同じか（丸めの差は同じとみる。どちらも枠が無ければ同じ）
pub(super) fn same_outer(a: &Measure, b: &Measure) -> bool {
    let outer = |m: &Measure| m.frame.as_ref().map(|f| f.outer_diameter);
    match (outer(a), outer(b)) {
        (Some(x), Some(y)) => (x - y).abs() <= super::SAME_REL * x.abs().max(y.abs()),
        (x, y) => x.is_none() && y.is_none(),
    }
}

impl Ctx {
    /// 光軸と同じ軸でない、[`Ctx::loose`] の穴があるか（無ければ [`Ctx::slack`] で測っても同じ）
    pub(super) fn any_shifted(&self, geos: &[super::Geo]) -> bool {
        geos.iter()
            .flat_map(|g| g.cyls.iter())
            .any(|f| self.loose(f) && !self.coax(f.c, f.axis))
    }

    /// 穴の内壁 `f` が、手がかりに合い、光軸からのずれが [`SLACK_MM`] 以下の平行な穴か（[`Ctx::slack`]）。手がかりの無い測り
    /// （キューブの腕）では、太さによらず読む
    pub(super) fn loose(&self, f: &CylFace) -> bool {
        let d = 2.0 * f.r * self.k;
        self.slack
            && f.inward
            && self.hold.is_none_or(|h| hold_fits(d, h) && d > h)
            && unit(f.axis).is_some_and(|a| dot(a, self.axis).abs() > PARALLEL_COS)
            && self.rho(f.c) * self.k <= SLACK_MM
    }
}

/// 軸 `c`・`a`、半径 `r` の内壁が、合わせて 1/4 周（[`NOTCH`]）に満たない丸い切り欠きか。面ごとの回る角は頂点の角から読む
/// （頂点が 1 か所だけか、縁に半周以上の弧の円があれば全周。割りの入った穴は、頂点が割りの両側にだけある）
pub(super) fn notch(geos: &[Geo], c: V3, a: V3, r: f64) -> bool {
    let (x, tol) = (perp(a), COAX_REL * r + 1e-9);
    let y = cross(a, x);
    let off = |p: V3| {
        let d = sub(p, c);
        (dot(d, x), dot(d, y))
    };
    let turn: f64 = geos
        .iter()
        .flat_map(|g| g.cyls.iter())
        .filter(|f| f.inward && (f.r - r).abs() <= SAME_REL * r)
        .filter(|f| unit(f.axis).is_some_and(|b| dot(a, b).abs() > PARALLEL_COS))
        .filter(|f| off(f.c).0.hypot(off(f.c).1) <= tol)
        .map(|f| {
            if f.whole {
                return std::f64::consts::TAU;
            }
            arc(f
                .pts
                .iter()
                .map(|p| off(*p))
                .filter(|q| q.0.hypot(q.1) > 0.5 * r))
        })
        .sum();
    turn < NOTCH
}

/// これより回る角の小さい内壁は穴でなく切り欠き [rad]
const NOTCH: f64 = std::f64::consts::FRAC_PI_2;

/// 点の角を全部含む最小の弧の角 [rad]。点が 1 か所だけなら全周
fn arc(pts: impl Iterator<Item = (f64, f64)>) -> f64 {
    const TAU: f64 = std::f64::consts::TAU;
    let mut t: Vec<f64> = pts.map(|(x, y)| y.atan2(x)).collect();
    t.sort_by(f64::total_cmp);
    let (Some(first), Some(last)) = (t.first(), t.last()) else {
        return TAU;
    };
    let gap = t
        .windows(2)
        .map(|w| w[1] - w[0])
        .fold(first + TAU - last, f64::max);
    if TAU - gap < 1e-6 {
        TAU
    } else {
        TAU - gap
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx(slack: bool) -> Ctx {
        Ctx {
            o: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            rmax: 28.0,
            k: 1.0,
            round: |x| x,
            eps: 3e-5,
            hold: Some(50.8),
            inner_fit: false,
            slack,
        }
    }

    fn bore(x: f64, r: f64) -> CylFace {
        CylFace {
            c: [x, 0.0, 0.0],
            axis: [0.0, 0.0, -1.0],
            r,
            inward: true,
            pts: vec![[x + r, 0.0, 0.0], [x + r, 0.0, 9.0]],
            whole: false,
            turns: Vec::new(),
            spline: false,
        }
    }

    /// 薄いミラーマウントの座ぐり（Ø51.2、軸から 0.4 mm）は同じ軸に読む。0.5 mm より離れた穴、手がかりに合わない穴、
    /// 素子より細い穴、slack でない測りでは読まない
    #[test]
    fn a_pocket_slightly_off_the_axis_is_on_the_axis() {
        assert!(cx(true).loose(&bore(0.4, 25.6)));
        assert!(!cx(true).loose(&bore(0.6, 25.6)));
        assert!(!cx(true).loose(&bore(0.4, 28.0)));
        assert!(!cx(true).loose(&bore(0.4, 25.2)));
        assert!(!cx(false).loose(&bore(0.4, 25.6)));
        let arm = Ctx {
            hold: None,
            ..cx(true)
        };
        assert!(arm.loose(&bore(0.4, 14.0)) && !arm.loose(&bore(0.6, 14.0)));
    }

    /// 調整ねじのよけの丸い切り欠き（30° の弧）は穴でない。縁の凸部で 3 つに切れた座ぐり（弧の和 200°）と、頂点が
    /// 1 か所だけの全周の面は穴
    #[test]
    fn a_short_arc_is_a_notch() {
        let wall = |deg: &[f64]| CylFace {
            pts: deg
                .iter()
                .map(|d| d.to_radians())
                .map(|t| [6.0 * t.cos(), 6.0 * t.sin(), 1.0])
                .collect(),
            ..bore(0.0, 6.0)
        };
        let at = |cyls: Vec<CylFace>| {
            let g = Geo {
                cyls,
                ..Geo::default()
            };
            notch(&[g], [0.0; 3], [0.0, 0.0, 1.0], 6.0)
        };
        assert!(at(vec![wall(&[170.0, 200.0])]));
        assert!(!at(vec![
            wall(&[0.0, 60.0]),
            wall(&[120.0, 190.0]),
            wall(&[250.0, 320.0])
        ]));
        assert!(!at(vec![wall(&[45.0])]));
        // 10° の割りの入った穴
        let mut slit = wall(&[0.0, 10.0]);
        assert!(at(vec![slit.clone()]));
        slit.whole = true;
        assert!(!at(vec![slit]));
    }
}
