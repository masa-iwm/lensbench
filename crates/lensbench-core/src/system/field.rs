//! 視野の正規化・ケラレ係数・物体の決め方・絞り半径

use super::*;
use crate::newton2::{Diff, Line, Newton2};
use crate::quantity::Angle;
use crate::solves::{Solve, SolveKind};
use crate::tol::{aim_scale, AIM_FAIL, AIM_LINE_MIN, AIM_STEP, AIM_TOL};

/// 角度の視野 (x, y) [°] の光の向き: tan の比 (tan x, tan y, 1) を cos x·cos y 倍してから規格化する（90° でも有限で、90° を
/// 超えると光は物体側の後ろから来る = 方向余弦 n < 0。OpticStudio と同じ）。x・y とも 90° のときだけ向きが決まらない
pub fn angle_dir(x: f64, y: f64) -> Result<V3> {
    let ((sx, cx), (sy, cy)) = (Angle::from_deg(x).sin_cos(), Angle::from_deg(y).sin_cos());
    let v = [sx * cy, sy * cx, cx * cy];
    if !(x.is_finite() && y.is_finite()) {
        invalid!("angle field ({x}°, {y}°): the angles are not finite");
    }
    if !(norm(v) > 1e-15) {
        notimpl!("angle field ({x}°, {y}°): both angles are 90°");
    }
    Ok(normalize(v))
}

impl System {
    pub fn field_norm_values(&self) -> (f64, f64) {
        let or1 = |v: f64| if v == 0.0 { 1.0 } else { v };
        match self.field_norm {
            FieldNorm::Rect => (
                or1(self.fields.iter().map(|f| f.x.abs()).fold(0.0, f64::max)),
                or1(self.fields.iter().map(|f| f.y.abs()).fold(0.0, f64::max)),
            ),
            FieldNorm::Radial => {
                let r = or1(self
                    .fields
                    .iter()
                    .map(|f| f.x.hypot(f.y))
                    .fold(0.0, f64::max));
                (r, r)
            }
        }
    }

    /// 視野 i の正規化視野
    /// 視野の指定の正規化座標。視野・波長の番号が範囲の外なら誤り（入力で落ちない）
    #[doc(hidden)]
    pub fn field_sel_norm(&self, field: FieldSel, w: usize) -> Result<(f64, f64)> {
        if w >= self.wavelengths.len() {
            let (wn, nw) = (w + 1, self.wavelengths.len());
            invalid!("wavelength number {wn} ({nw} in all)");
        }
        match field {
            FieldSel::Index(i) if i >= self.fields.len() => {
                invalid!("field number {} ({} in all)", i + 1, self.fields.len())
            }
            FieldSel::Index(i) => Ok(self.hxhy(i)),
            FieldSel::Norm(a, b) => Ok((a, b)),
        }
    }

    /// 視野 i の正規化座標（i は範囲の中。範囲の外は panic）
    pub fn hxhy(&self, i: usize) -> (f64, f64) {
        let (nx, ny) = self.field_norm_values();
        (self.fields[i].x / nx, self.fields[i].y / ny)
    }

    /// 視野 (hx, hy) のケラレ係数 [VDX, VDY, VCX, VCY, VAN]（視野の補間込み）。
    ///
    /// 既定（[`VigInterp::Continuous`]）は段差のない補間。[`VigInterp::OpticStudio`] なら OpticStudio 2026 R1.01 と
    /// 同じ規則（25 系 5010 点を ZOS-API で測って 2e-13 で一致）:
    /// - 視野の物理座標 (X, Y) = 正規化視野 × 正規化の値（Radial は最大の半径、Rectangular は x・y それぞれの最大。
    ///   最大が 0 の向きは 0）
    /// - 全視野が x = 0 で y の符号がそろい、X² + Y² ≤ max|y|² なら、視野を |y| の順に並べ、r² = X² + Y² の区分線形で
    ///   補間する（r ではなく r²。最も内側の視野より内は、その視野の値）
    /// - それ以外（x ≠ 0 の視野がある、y の符号が混ざる、外側の点）は補間せず、物理座標の L1 距離
    ///   |X − x_i| + |Y − y_i| が最小の視野の値（同じ距離なら番号の小さい視野）
    pub fn vig_factors(&self, hx: f64, hy: f64) -> Result<[f64; 5]> {
        let vals = |f: &Field| [f.vdx, f.vdy, f.vcx, f.vcy, f.van];
        let (fx, fy) = self.field_norm_values();
        for f in &self.fields {
            if (f.x / fx - hx).abs() < 1e-12 && (f.y / fy - hy).abs() < 1e-12 {
                return Ok(vals(f));
            }
        }
        if self
            .fields
            .iter()
            .all(|f| vals(f).iter().all(|&v| v == 0.0))
        {
            return Ok([0.0; 5]);
        }
        if !(hx.is_finite() && hy.is_finite()) {
            invalid!("vignetting factors of field ({hx}, {hy})");
        }
        // 物理座標（正規化の値の 0 は割り算のための 1 にせず 0 のまま）
        let max_x = self.fields.iter().map(|f| f.x.abs()).fold(0.0, f64::max);
        let max_y = self.fields.iter().map(|f| f.y.abs()).fold(0.0, f64::max);
        let (sx, sy) = match self.field_norm {
            FieldNorm::Rect => (max_x, max_y),
            FieldNorm::Radial => {
                let r = self
                    .fields
                    .iter()
                    .map(|f| f.x.hypot(f.y))
                    .fold(0.0, f64::max);
                (r, r)
            }
        };
        let (x, y) = (hx * sx, hy * sy);
        let r2 = x * x + y * y;
        let y_only = self.fields.iter().all(|f| f.x == 0.0)
            && (self.fields.iter().all(|f| f.y >= 0.0) || self.fields.iter().all(|f| f.y <= 0.0));
        let cont = self.vig_interp == VigInterp::Continuous;
        if y_only && (cont || r2 <= max_y * max_y) {
            let mut ord: Vec<&Field> = self.fields.iter().collect();
            ord.sort_by(|a, b| a.y.abs().total_cmp(&b.y.abs()));
            let first = ord[0];
            if r2 <= first.y * first.y {
                return Ok(vals(first));
            }
            for w in ord.windows(2) {
                let (a, b) = (w[0], w[1]);
                let (a2, b2) = (a.y * a.y, b.y * b.y);
                if r2 <= b2 && b2 > a2 {
                    let t = (r2 - a2) / (b2 - a2);
                    let (va, vb) = (vals(a), vals(b));
                    return Ok(std::array::from_fn(|k| va[k] + (vb[k] - va[k]) * t));
                }
            }
            return Ok(vals(ord[ord.len() - 1]));
        }
        if cont {
            let pts: Vec<[f64; 2]> = self.fields.iter().map(|f| [f.x, f.y]).collect();
            let w = interp_weights(&pts, [x, y]);
            let mut out = [0.0; 5];
            for (i, wi) in w {
                let v = vals(&self.fields[i]);
                for k in 0..5 {
                    out[k] += wi * v[k];
                }
            }
            return Ok(out);
        }
        let mut best = (f64::INFINITY, 0usize);
        for (i, f) in self.fields.iter().enumerate() {
            let d = (x - f.x).abs() + (y - f.y).abs();
            if d < best.0 {
                best = (d, i);
            }
        }
        Ok(vals(&self.fields[best.1]))
    }

    /// 物体の指定（無限遠: 方向、有限: 物体面の点）
    pub fn object_spec(&self, hx: f64, hy: f64) -> Result<ObjSpec> {
        // 視野がすべて 0（軸上だけ）の系では、正規化視野は軸上のまま（OpticStudio 2026 R1 と同じ。正規化の値の
        // 1 は割り算のためだけ）
        let (nx, ny) = if self.on_axis_only() {
            (0.0, 0.0)
        } else {
            self.field_norm_values()
        };
        self.object_spec_abs(hx * nx, hy * ny)
    }

    /// 視野がすべて 0（軸上の 1 点だけ）
    pub(super) fn on_axis_only(&self) -> bool {
        self.fields.iter().all(|f| f.x == 0.0 && f.y == 0.0)
    }

    /// 角度 deg [°] の視野へ近軸主光線（無限遠の物体は物体空間の傾き 1、有限の物体は物体の高さ 1）を合わせる倍率。
    /// 有限の物体では入射瞳の中心へ向かう傾き tan の主光線の物体の高さ −(t₀ + 入射瞳の位置) tan（[`Self::object_spec_abs`] と同じ）
    pub fn angle_chief_scale(&self, deg: f64) -> f64 {
        let t = Angle::from_deg(deg).tan();
        if self.infinite() {
            t
        } else {
            -(self.surfaces[0].t + self.paraxial().enpp) * t
        }
    }

    /// 視野の値 (x, y)（視野の種類の単位、正規化しない）の物体の指定
    pub(crate) fn object_spec_abs(&self, x: f64, y: f64) -> Result<ObjSpec> {
        let par = self.paraxial();
        let (tx, ty) = match self.field_type {
            FieldType::RealH => {
                return self.cond_spec(FieldCond::Position { surf: self.image() }, x, y)
            }
            FieldType::Solve(c) => return self.cond_spec(c, x, y),
            FieldType::Angle => (Angle::from_deg(x).tan(), Angle::from_deg(y).tan()),
            FieldType::ParH if !self.projection.is_tan() => return self.projected_spec(x, y),
            FieldType::ParH => {
                let h1 = par.chief_parimage_per_unit;
                if self.infinite() {
                    (x / h1, y / h1)
                } else {
                    return Ok(ObjSpec::Point([x / h1, y / h1]));
                }
            }
            FieldType::ObjH => return Ok(ObjSpec::Point([x, y])),
        };
        if self.infinite() {
            if self.field_type == FieldType::Angle {
                return Ok(ObjSpec::Dir(angle_dir(x, y)?));
            }
            return Ok(ObjSpec::Dir(normalize([tx, ty, 1.0])));
        }
        let l = self.surfaces[0].t + par.enpp;
        Ok(ObjSpec::Point([-l * tx, -l * ty]))
    }

    /// 物体空間の傾き（tan）1 の近軸主光線の近軸像高 [mm]（射影方式の f。符号は近軸主光線の倍率のまま）
    pub fn image_height_per_slope(&self) -> f64 {
        let par = self.paraxial();
        if self.infinite() {
            par.chief_parimage_per_unit
        } else {
            -(self.surfaces[0].t + par.enpp) * par.chief_parimage_per_unit
        }
    }

    /// 近軸像高 h [mm]（半径、0 以上）の画角 [rad]
    pub fn projected_angle(&self, h: f64) -> Result<f64> {
        let (p, f) = (&self.projection, self.image_height_per_slope().abs());
        if !f.is_finite() || f == 0.0 {
            invalid!(
                "paraxial image height with projection {}: the system has no finite focal length",
                p.formula()
            );
        }
        match (p.angle(h / f), p.max_ratio()) {
            (Some(t), _) => Ok(t),
            (None, Some(m)) => invalid!(
                "paraxial image height {h} mm: projection {} reaches at most {} mm",
                p.formula(),
                crate::text::fmt_sig(m * f, 6)
            ),
            (None, None) => invalid!("paraxial image height {h} mm must be finite"),
        }
    }

    /// 近軸主光線（無限遠の物体は物体空間の傾き 1、有限の物体は物体の高さ 1）を、近軸像高 h [mm]（0 以上）の視野へ合わせる倍率。
    /// [`Self::angle_chief_scale`] の、像高の視野の分
    pub fn height_chief_scale(&self, h: f64) -> Result<f64> {
        if self.projection.is_tan() {
            return Ok(h / self.paraxial().chief_parimage_per_unit);
        }
        match self.projected_spec(0.0, h)? {
            ObjSpec::Point(p) => Ok(p[1]),
            ObjSpec::Dir(d) if d[2] > 1e-15 => Ok(d[1] / d[2]),
            ObjSpec::Dir(_) => invalid!(
                "the paraxial chief ray of image height {h} mm needs a field angle below 90 degrees"
            ),
        }
    }

    /// 近軸像高 (x, y) [mm] の物体の指定（射影方式で。高さは半径で画角に直し、方位は (x, y) の向き）
    fn projected_spec(&self, x: f64, y: f64) -> Result<ObjSpec> {
        let h = x.hypot(y);
        let th = self.projected_angle(h)?;
        // f が負なら像は反対側
        let s = self.image_height_per_slope().signum();
        let (ux, uy) = if h > 0.0 {
            (s * x / h, s * y / h)
        } else {
            (0.0, 0.0)
        };
        if self.infinite() {
            let (sn, cs) = th.sin_cos();
            return Ok(ObjSpec::Dir([sn * ux, sn * uy, cs]));
        }
        if th >= std::f64::consts::FRAC_PI_2 {
            invalid!(
                "paraxial image height {h} mm: the field angle ({}°) must be below 90° with an object at a finite distance",
                crate::text::fmt_sig(th.to_degrees(), 6)
            );
        }
        let r = -(self.surfaces[0].t + self.paraxial().enpp) * th.tan();
        Ok(ObjSpec::Point([r * ux, r * uy]))
    }

    /// 物体の指定 spec の、射影方式での近軸像高 (x, y) [mm]。その方式で表せない画角は None
    pub fn projected_height(&self, spec: ObjSpec) -> Option<[f64; 2]> {
        let h1 = self.paraxial().chief_parimage_per_unit;
        if self.projection.is_tan() {
            return match spec {
                ObjSpec::Dir(d) => (d[2] > 1e-15).then(|| [d[0] / d[2] * h1, d[1] / d[2] * h1]),
                ObjSpec::Point(p) => Some(p.map(|a| a * h1)),
            };
        }
        let f = self.image_height_per_slope();
        // 画角と、光の向きの (x, y)
        let (th, q) = match spec {
            ObjSpec::Dir([l, m, n]) => (l.hypot(m).atan2(n), [l, m]),
            ObjSpec::Point(p) => {
                let l = -(self.surfaces[0].t + self.paraxial().enpp);
                let q = p.map(|a| a / l);
                (q[0].hypot(q[1]).atan(), q)
            }
        };
        let r = q[0].hypot(q[1]);
        if r == 0.0 {
            return Some([0.0, 0.0]);
        }
        let h = f * self.projection.ratio(th)?;
        Some(q.map(|a| h * a / r))
    }

    /// 近軸像高の視野を、同じ主光線の角度の視野に直した系（射影方式は f tan θ に戻す）。f tan θ のとき・近軸像高の視野で
    /// ないときは None。マルチコンフィグの表は、視野の値が構成ごとに変わるので外す。
    ///
    /// 正規化視野 1 の画角が変わる（斜めの視野では x・y の角度の半径が元の画角と違う）と、近軸主光線の高さ・傾きのソルブは別の
    /// 主光線で解くことになるので外し、解いた値で固定する。マクロのソルブ・パラメータも、マクロが視野の値を読めるので外す。
    /// 外した面の番号も返す
    pub fn projected_fields_as_angles(&self) -> Result<Option<(System, Vec<usize>)>> {
        if self.projection.is_tan() || self.field_type != FieldType::ParH {
            return Ok(None);
        }
        let mut fields = self.fields.clone();
        for f in &mut fields {
            let spec = self.projected_spec(f.x, f.y)?;
            [f.x, f.y] = self.spec_angles(spec);
        }
        let mut p = self.clone().into_prescription();
        p.fields = fields;
        p.field_type = FieldType::Angle;
        p.projection = Projection::Tan;
        p.configs = None;
        // 条件の値が 0 の高さ・傾きは、主光線の倍率によらない
        let chief = |q: &Solve| {
            q.kind.value() != 0.0
                && matches!(
                    q.kind,
                    SolveKind::ChiefHeight { .. } | SolveKind::ChiefAngle { .. }
                )
        };
        let by_macro = |q: &Solve| {
            matches!(
                q.kind,
                SolveKind::MacroCurv { .. } | SolveKind::MacroThick { .. }
            )
        };
        let mut off: Vec<usize> = p.macro_parms.iter().map(|m| m.surf).collect();
        p.macro_parms.clear();
        off.extend(p.solves.iter().filter(|q| by_macro(q)).map(|q| q.surf));
        p.solves.retain(|q| !by_macro(q));
        if p.solves.iter().any(chief) {
            let kept = p.solves.clone();
            p.solves.retain(|q| !chief(q));
            let s = p.build_raw()?;
            let (a, b) = (self.chief_scale()?, s.chief_scale()?);
            if (a - b).abs() > 1e-9 * a.abs() {
                off.extend(kept.iter().filter(|q| chief(q)).map(|q| q.surf));
                off.sort_unstable();
                off.dedup();
                return Ok(Some((s, off)));
            }
            p = s.into_prescription();
            p.solves = kept;
        }
        off.sort_unstable();
        off.dedup();
        Ok(Some((p.build_raw()?, off)))
    }

    // ---------------------------------------------------------------------------------- 光線
    /// 入射瞳面の点 (ex, ey) [mm] を通る光線の開始位置・方向（大域）
    pub fn start_ray(&self, spec: ObjSpec, ex: f64, ey: f64) -> (V3, V3) {
        StartGeom::new(self, spec).ray(ex, ey)
    }

    /// 瞳座標 1 が狙う絞りの半径 (rx, ry)。符号つき: 入射瞳の上端を通る近軸光線が絞りで負の側に来る系
    /// （入射瞳が物体より前の有限物体系など）では負（OpticStudio と同じく、px = 1 の光線が絞りの −x 側を通る）。
    /// 実光線エイミングでは、物体の中心から出る光束の半幅（[`Self::real_stop_radius`]）
    pub fn stop_radius(&self) -> (f64, f64) {
        if let Some(g) = &self.aim_by {
            return g.stop_radius();
        }
        *self.cache.rs.get_or_init(|| {
            let par = self.paraxial();
            let st = self.stop();
            // 入射瞳の +x の点を通る近軸光線（有限物体は物点から、入射瞳が物体より前なら遠ざかる向き）の絞りでの高さの符号
            let h = if self.infinite() {
                self.ptrace(1.0, 0.0, self.primary, Some(st)).0[st]
            } else {
                let u = 1.0 / (par.enpp.min(ENPP_MAX) + self.surfaces[0].t);
                self.ptrace(u * self.surfaces[0].t, u, self.primary, Some(st))
                    .0[st]
            };
            let sgn = if h < 0.0 { -1.0 } else { 1.0 };
            if self.aperture.0 == ApertureKind::Float {
                let s = sgn * self.surfaces[self.stop()].semi;
                (s, s)
            } else if self.aiming == Aiming::Real {
                self.real_stop_radius(sgn)
            } else {
                let r = sgn * par.stop_radius;
                (r, r)
            }
        })
    }

    /// 実光線の絞りの半径: 物体の中心から絞りの中心を通る光線を解き、そのまわりに入射瞳の半径だけ両側へずらした光線の、
    /// 絞りの上の半幅。絞りより前の偏心・物体面のずれで光束が絞りの中心から外れても、そのずれを半径に入れない
    /// （片側だけで測ると、偏心のコマが 1 次で入る）。絞りの座標系が光束のまわりに回っていても、幅は回す前と同じ。
    ///
    /// 絞りの中心を通る光線が解けなければ近軸の入射瞳の中心のまわりで測る。入射瞳のどちらかの軸で縁の光線が両側とも届かなければ、
    /// x・y とも近軸の半径にする。sgn は近軸の半径の符号
    fn real_stop_radius(&self, sgn: f64) -> (f64, f64) {
        let par = self.paraxial();
        let spec = if self.infinite() {
            ObjSpec::Dir([0.0, 0.0, 1.0])
        } else {
            ObjSpec::Point([0.0, 0.0])
        };
        let e = par.epd / 2.0;
        let plan = batch::Plan::new(self, self.frames(), self.primary, self.stop(), false);
        let geom = StartGeom::new(self, spec);
        let at = |v: [f64; 2]| -> [f64; 2] {
            let (p, k) = geom.ray(v[0], v[1]);
            let r = batch::trace_one_plain(&plan, p, k);
            if r.status.surf().is_some() {
                return [f64::NAN; 2];
            }
            [r.xyz[0], r.xyz[1]]
        };
        let r0 = sgn * par.stop_radius;
        let scale = aim_scale([0.0; 2], (r0, r0), self.aim_len());
        let c = Newton2 {
            tol: AIM_TOL * scale,
            max_it: 40,
            diff: Diff::fwd(AIM_STEP * e.abs().max(1.0)),
            line: Line::Decrease { min: AIM_LINE_MIN },
        }
        .solve(at, [0.0; 2], [0.0; 2]);
        let c = if c.err() <= AIM_FAIL * scale {
            c.v
        } else {
            [0.0; 2]
        };
        let mid = at(c);
        // 入射瞳の軸 a の向きの光束の半幅（絞りの上のベクトル）。片側しか届かなければ、届く側だけで測る
        let half = |a: usize| -> [f64; 2] {
            let side = |s: f64| {
                let mut v = c;
                v[a] += s * e;
                at(v)
            };
            let (p, m) = (side(1.0), side(-1.0));
            let pick = |i: usize| match (p[i].is_finite(), m[i].is_finite()) {
                (true, true) => (p[i] - m[i]) / 2.0,
                (true, false) => p[i] - mid[i],
                _ => mid[i] - m[i],
            };
            [pick(0), pick(1)]
        };
        let (hx, hy) = (half(0), half(1));
        // 入射瞳の軸が、絞りの同じ番号の軸に近いか。x・y まとめて決める（別々に決めると、絞りを 135° 回した系で片方の符号だけが
        // 変わり、瞳が鏡映になる）
        let along = hx[0].abs() + hy[1].abs() >= hx[1].abs() + hy[0].abs();
        // 絞りの軸の向きの広がり。d は同じ番号の入射瞳の軸、o はもう一方の軸の分
        let size = |d: f64, o: f64| {
            let r = d.hypot(o);
            if !(r > 0.0 && r.is_finite()) {
                r0
            } else if along {
                r.copysign(d)
            } else {
                r * sgn
            }
        };
        (size(hx[0], hy[0]), size(hy[1], hx[1]))
    }
}
