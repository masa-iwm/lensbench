//! 光軸から少しずれた穴を光軸と同じ軸の穴に読む（[`Ctx::slack`]）
use super::{hold_fits, Ctx, Measure, PARALLEL_COS};
use crate::step::geom::{dot, unit, CylFace};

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
            spare: false,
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
}
