//! 同じ光束（同じ入射瞳・同じ絞りの半径）を、ほかの種類の開口の値で表す
use super::*;

/// 絞りの半径を合わせる反復の上限と、残りの許し（比）
const ITERS: usize = 30;
const TOL: f64 = 1e-10;

impl System {
    /// 種類 `to` の開口で、今と同じ光束になる値。絞りの径（[`ApertureKind::Float`]）なら絞りの半径 [mm]。その種類で表せない
    /// （無限遠の物体の NA、アフォーカルの F 値など）なら None
    pub fn aperture_in(&self, to: ApertureKind) -> Option<f64> {
        let ok = |v: f64| (v.is_finite() && v > 0.0).then_some(v);
        let radius = |s: &System| ok(s.stop_radius().0.abs());
        if to == self.aperture.0 && to != ApertureKind::Float {
            return ok(self.aperture.1);
        }
        let p = self.paraxial();
        let n0 = self.n(0)[self.primary];
        let slope = || p.u_obj.filter(|_| !self.infinite());
        let v = match to {
            ApertureKind::Epd => p.epd,
            ApertureKind::FNum => p.isfn,
            ApertureKind::Pwfn => p.wfno,
            ApertureKind::Na => n0 * slope()?.atan().sin(),
            ApertureKind::Cone => slope()?.atan().to_degrees(),
            ApertureKind::Float => return radius(self),
        };
        ok(v)?;
        // 実光線エイミングでは、入射瞳で書いた開口は実光線で絞りの半径を決めるので、近軸の値では絞りの径の系と少し違う
        if self.aperture.0 != ApertureKind::Float || self.aiming != Aiming::Real {
            return Some(v);
        }
        // 入射瞳の半径を k 倍にする値
        let scaled = |k: f64| match to {
            ApertureKind::Epd | ApertureKind::Float => v * k,
            ApertureKind::FNum | ApertureKind::Pwfn => v / k,
            ApertureKind::Na => n0 * (k * (v / n0).asin().tan()).atan().sin(),
            ApertureKind::Cone => (k * v.to_radians().tan()).atan().to_degrees(),
        };
        let want = radius(self)?;
        let mut k = 1.0;
        for _ in 0..ITERS {
            let mut t = self.clone();
            t.edit_raw(|p| {
                p.aperture = (to, scaled(k));
                Ok(())
            })
            .ok()?;
            let q = want / radius(&t)?;
            k *= q;
            if (q - 1.0).abs() < TOL {
                return ok(scaled(k));
            }
        }
        None
    }
}
