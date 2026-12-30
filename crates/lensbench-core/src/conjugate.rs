//! 物体の距離だけを変えた系: ピント（レンズと像面）はそのままに、手前や奥にある点の像を見る（ボケの図）。
//!
//! - レンズの半直径・ソルブで決まった値・絞りの大きさは、元の系で決まった値のまま残す（距離に合わせて作り直さない）
//! - 物体の点は、元の視野の主波長の主光線の上に置く。だから主光線は元と同じ光線で、像面の同じ所に来る
//! - ケラレ係数は元の視野の値のまま（開口を実際に置いた系なら、縁でけられる光は距離どおりに変わる）

use crate::math::{mtv, sub};
use crate::system::{Aiming, ApertureKind, Field, FieldNorm, FieldType};
use crate::{invalid, notimpl, Result, System};

impl System {
    /// 視野 field（0 始まり）だけを残し、面 1 から distance（面 0 の厚さと同じ測り方、無限大でもよい）の平面に
    /// 物体を移した系。視野の番号は 0 になる
    pub fn with_object_at(&self, field: usize, distance: f64) -> Result<System> {
        if !(distance > 0.0) {
            invalid!("object distance {distance}: must be positive");
        }
        let Some(f) = self.fields.get(field) else {
            invalid!(
                "field {}: there are {} fields",
                field + 1,
                self.fields.len()
            );
        };
        if self.telecentric {
            notimpl!("moving the object of an object-space telecentric system");
        }
        let (hx, hy) = self.hxhy(field);
        let spec = self.object_spec(hx, hy)?;
        let Some(v) = self.aim_pupil(spec, [0.0; 2], self.primary) else {
            invalid!(
                "field {}: the chief ray can't be aimed at the stop",
                field + 1
            );
        };
        // 主光線を、面 1 を原点にした物体の座標系で
        let (p, k) = self.pupil_ray(spec, v);
        let fr = self.frames().obj;
        let (q, d) = (mtv(&fr.r, sub(p, fr.o)), mtv(&fr.r, k));
        if !(d[2] > 0.0) {
            invalid!(
                "field {}: the chief ray doesn't go toward the lens",
                field + 1
            );
        }
        let slope = [d[0] / d[2], d[1] / d[2]];
        let (kind, x, y) = if distance.is_finite() {
            let t = -distance - q[2];
            (FieldType::ObjH, q[0] + t * slope[0], q[1] + t * slope[1])
        } else {
            let deg = |t: f64| t.atan().to_degrees();
            (FieldType::Angle, deg(slope[0]), deg(slope[1]))
        };
        let one = Field { x, y, ..*f };
        let stop = self.stop();
        let (rx, ry) = self.stop_radius();
        let epd = self.paraxial().epd;
        let mut out = self.clone();
        out.edit_raw(|p| {
            let o = &mut p.surfaces[0];
            o.t = distance;
            if o.c != 0.0 || o.shape().is_freeform() || o.figure().is_some() {
                notimpl!("moving an object surface that isn't a plane");
            }
            p.solves.clear();
            p.macro_parms.clear();
            for s in &mut p.surfaces {
                s.semi_auto = false;
            }
            p.fields = vec![one];
            p.field_type = kind;
            p.field_norm = FieldNorm::Radial;
            // 絞りの大きさを保つ。実光線で狙う系は実際の絞りの半径、近軸の瞳を使う系は入射瞳径（距離によらない）
            if p.aperture.0 != ApertureKind::Float {
                p.aperture = if self.aiming == Aiming::Real && rx == ry {
                    p.surfaces[stop].semi = rx.abs();
                    (ApertureKind::Float, 0.0)
                } else {
                    (ApertureKind::Epd, epd)
                };
            }
            Ok(())
        })?;
        Ok(out)
    }
}
