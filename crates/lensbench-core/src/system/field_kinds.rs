//! 同じ視野（同じ主光線）を、ほかの種類の視野の値で表す
use super::*;
use crate::text::tidy;

/// 1 つの視野の、種類ごとの値 (x, y)。その種類で表せないときは None
#[derive(Debug, Default, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FieldValues {
    /// 角度 [°]。物体側テレセントリックには無い
    pub angle: Option<[f64; 2]>,
    /// 物体高 [mm]。無限遠の物体には無い
    pub object_height: Option<[f64; 2]>,
    /// 近軸像高 [mm]。射影方式（[`Prescription::projection`]）で表せない角度（f tan θ なら 90° 以上）には無い
    pub paraxial_image_height: Option<[f64; 2]>,
    /// 実像高 [mm]: 実光線の主光線の、像面での位置。像面まで届かなければ無い。その実像高が別の主光線に解けるとき（角度を増やすと
    /// 像高が下がる視野。同じ像高の主光線が 2 本ある）と、解けないときも無い
    pub real_image_height: Option<[f64; 2]>,
    /// 条件で定める視野の値（系の視野がその種類のときだけ）
    pub solve: Option<[f64; 2]>,
}

impl FieldValues {
    pub fn of(&self, k: FieldKind) -> Option<[f64; 2]> {
        match k {
            FieldKind::Angle => self.angle,
            FieldKind::ObjectHeight => self.object_height,
            FieldKind::ParaxialImageHeight => self.paraxial_image_height,
            FieldKind::RealImageHeight => self.real_image_height,
            FieldKind::Solve => self.solve,
        }
    }

    fn set(&mut self, k: FieldKind, v: [f64; 2]) {
        *match k {
            FieldKind::Angle => &mut self.angle,
            FieldKind::ObjectHeight => &mut self.object_height,
            FieldKind::ParaxialImageHeight => &mut self.paraxial_image_height,
            FieldKind::RealImageHeight => &mut self.real_image_height,
            FieldKind::Solve => &mut self.solve,
        } = Some(v);
    }
}

/// 換算した視野の値の並びを、欄に出す形に整える: 有効数字 6 桁（[`tidy`]）。最大の視野に比べて無いに等しい値（解いた値の
/// 桁落ち）は 0
pub fn tidy_fields(l: &mut [[f64; 2]]) {
    let none = 1e-8 * l.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
    for a in l.iter_mut().flatten() {
        *a = if a.abs() <= none { 0.0 } else { tidy(*a) };
    }
}

/// 光の向きの角度 [°]（[`angle_dir`] の逆。n < 0 なら、大きいほうの成分が 90° を超える）
pub fn dir_angles([l, m, n]: V3) -> [f64; 2] {
    // 90° では小さいほうの角度は向きに効かないので、解いた値の桁落ちは 0 とみなす
    let small = |a: f64| {
        if a.abs() <= 1e-9 * l.abs().max(m.abs()) {
            0.0
        } else {
            (a / n).atan()
        }
    };
    let [x, y] = if l.abs() > m.abs() {
        [l.atan2(n), small(m)]
    } else {
        [small(l), m.atan2(n)]
    };
    [x.to_degrees(), y.to_degrees()]
}

/// 解き直した視野 b が、元の視野 a と同じか。像高が角度でほとんど変わらない視野では解の誤差が大きくなるので、幅は広め
fn same(a: ObjSpec, b: ObjSpec) -> bool {
    let near = |a: &[f64], b: &[f64], w: f64| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= w);
    match (a, b) {
        (ObjSpec::Dir(a), ObjSpec::Dir(b)) => near(&a, &b, 1e-4),
        (ObjSpec::Point(a), ObjSpec::Point(b)) => near(&a, &b, 1e-4 * a[0].hypot(a[1]) + 1e-6),
        _ => false,
    }
}

impl System {
    /// 物体の指定 spec の主光線の角度 [°]（有限の物体では入射瞳の中心から見た角）
    pub(crate) fn spec_angles(&self, spec: ObjSpec) -> [f64; 2] {
        match spec {
            ObjSpec::Dir(d) => dir_angles(d),
            ObjSpec::Point(p) => {
                let l = -(self.surfaces[0].t + self.paraxial().enpp);
                p.map(|a| (a / l).atan().to_degrees())
            }
        }
    }

    /// 視野の値 (x, y)（この系の視野の種類）と同じ主光線の、種類ごとの値。その種類に変えた系でこの値を使うと、同じ視野になる
    pub fn field_in_kinds(&self, x: f64, y: f64) -> FieldValues {
        let mut v = FieldValues::default();
        if let Ok(spec) = self.object_spec_abs(x, y) {
            v.paraxial_image_height = self.projected_height(spec);
            v.angle = (!self.telecentric).then(|| self.spec_angles(spec));
            if let ObjSpec::Point(p) = spec {
                v.object_height = Some(p);
            }
            let wave = self.field_wave.unwrap_or(self.primary);
            let at = FieldCond::Position { surf: self.image() };
            let q = self.ray_quantity(spec, [0.0, 0.0], wave, at, false).1;
            let back = |q: [f64; 2]| self.cond_spec(at, q[0], q[1]).is_ok_and(|b| same(spec, b));
            v.real_image_height = (q[0].is_finite() && q[1].is_finite() && back(q)).then_some(q);
        }
        for a in [
            &mut v.angle,
            &mut v.object_height,
            &mut v.paraxial_image_height,
            &mut v.real_image_height,
        ] {
            *a = a.filter(|a| a[0].is_finite() && a[1].is_finite());
        }
        v.set(FieldKind::of(self.field_type).0, [x, y]);
        v
    }
}
