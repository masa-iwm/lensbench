//! 途中の面での評価: 指した面を通った直後の光を、そこから離れた平らな像面で見る系の写し。
//!
//! 光は元の系と同じにする。後ろの面を消すと、焦点距離・像の位置から決めていた量（像側 F 値の開口、像高の視野、ソルブ）の意味が
//! 変わるので、どれも元の系で決まった値に固定してから消す。
//!
//! - 開口: 像側の F 値・作動 F 値は入射瞳径に直す
//! - 視野: 像で決めた視野は、同じ主光線の角度（有限の物体は物体高）に直す
//! - 絞りより前の面: 絞りも消えるので、元の近軸の入射瞳の位置に仮の絞りを置く。光線エイミングの系は、絞りまである系
//!   （[`System::aim_by`]）で光線を解く

use super::*;
use crate::solves::{Solve, SolveKind};

/// 途中の面での評価の設定
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageAt {
    /// Surface to evaluate at (number or name such as L1:1, or L1:1:back for the return pass). The light just after this surface is evaluated, without the surfaces behind it
    pub surface: SurfSel,
    /// Distance from the surface to the flat image plane in the direction the light travels [mm] (negative: before the surface, where the light is virtual), or "focus" for the paraxial focus
    #[serde(default)]
    pub offset: ImageOffset,
    /// Evaluate the light as collimated (angles, and the wavefront against a plane wave). If omitted, only when the surface is the image and the system is afocal
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub afocal: Option<bool>,
}

/// 指した面から像面まで
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImageOffset {
    /// 光の進む向きの距離 [mm]
    Mm(f64),
    /// 近軸の焦点
    Focus,
}

impl ImageAt {
    /// 短い字（`L1:1 +2.5 mm`・`L1:1 focus`）。focus・afocal はその言葉の訳
    pub fn text(&self, focus: &str, afocal: &str) -> String {
        let mut t = self.surface.to_string();
        match self.offset {
            ImageOffset::Focus => t = format!("{t} {focus}"),
            ImageOffset::Mm(0.0) => {}
            ImageOffset::Mm(v) => {
                let n = crate::text::fmt_sig(v.abs(), 6);
                t = format!("{t} {}{n} mm", if v < 0.0 { "−" } else { "+" });
            }
        }
        if self.afocal == Some(true) {
            t = format!("{t} {afocal}");
        }
        t
    }
}

impl Default for ImageOffset {
    fn default() -> Self {
        ImageOffset::Mm(0.0)
    }
}

impl std::str::FromStr for ImageOffset {
    type Err = Error;
    fn from_str(t: &str) -> Result<Self> {
        let t = t.trim();
        if t == "focus" {
            return Ok(ImageOffset::Focus);
        }
        match t.parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(ImageOffset::Mm(v)),
            _ => invalid!("image plane offset {t}: a distance in mm or focus"),
        }
    }
}

impl serde::Serialize for ImageOffset {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            ImageOffset::Mm(v) => s.serialize_f64(*v),
            ImageOffset::Focus => s.serialize_str("focus"),
        }
    }
}

impl<'de> serde::Deserialize<'de> for ImageOffset {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Num(f64),
            Text(String),
        }
        match Raw::deserialize(d)? {
            Raw::Num(v) => Ok(ImageOffset::Mm(v)),
            Raw::Text(t) => t.parse().map_err(serde::de::Error::custom),
        }
    }
}

impl schemars::JsonSchema for ImageOffset {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ImageOffset".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "anyOf": [{ "type": "number" }, { "const": "focus" }] })
    }
}

/// [`System::image_at`] の像面の、元の系の中での置き場所
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ImagePlane {
    /// 指した面の番号
    pub surface: usize,
    /// 像面までの厚さが始まる面（指した面か、そのすぐ後ろの座標ブレーク）
    pub base: usize,
    /// 像面の座標系（元の系の大域座標）
    pub frame: Frame,
    /// 像面に着く光束の半径 [mm]
    pub semi: f64,
}

/// 平行に近い光への注意に入る言葉（画面がアフォーカルを勧める印にする）
pub const NEARLY_COLLIMATED: &str = "is nearly collimated";

/// 平行光とみなす波面の曲がり [波]
const COLLIMATED: f64 = 0.25;

impl System {
    /// 指した面を通った直後の光を、at の像面で見る系の写しと注意。元の系は変えない
    pub fn image_at(&self, at: &ImageAt) -> Result<(System, Vec<String>)> {
        let img = self.image();
        let k = at.surface.index(self)?;
        if k == 0 {
            invalid!("surface {k} (1 to the image surface {img})");
        }
        if let ImageOffset::Mm(v) = at.offset {
            if !v.is_finite() {
                invalid!("image plane offset {v}");
            }
        }
        let mut notes = Vec::new();
        let afocal = at.afocal.unwrap_or(k == img && self.afocal);
        if afocal && at.offset == ImageOffset::Focus {
            invalid!("the image plane can't be at the focus and afocal at the same time");
        }
        if k == img && at.offset == ImageOffset::default() && afocal == self.afocal {
            return Ok((self.clone(), notes));
        }
        // 厚さを測る面: 指した面のすぐ後ろの座標ブレーク（要素の傾きを戻す・鏡で折った先へ向ける）まで進めて、
        // 次の間隔が始まる所の座標系で像面を置く。像面を指したときは、その手前の面の厚さを変える
        let base = if k == img { img - 1 } else { self.gap_start(k) };
        let mut t = self.clone();
        t.hold_light(&mut notes)?;
        let (mut base, mut last) = (base, img);
        let mut guide = None;
        if k < self.stop() {
            guide = t.stop_at_entrance_pupil(&mut notes)?;
            base += 1;
            last += 1;
        }
        if k != img {
            for j in (base + 1..last).rev() {
                crate::edit::drop_refs(&mut t, j);
                let rx = t.rx_mut();
                rx.surfaces.remove(j);
                rx.move_surface_numbers(|q| if q > j { q - 1 } else { q });
            }
            let im = base + 1;
            crate::edit::drop_refs(&mut t, im);
            let medium = t.surfaces[..=base]
                .iter()
                .rev()
                .find(|d| !d.ignore && !matches!(d.mat, Material::Mirror | Material::Inherit));
            let mat = medium.map_or(Material::Air, |d| d.mat.clone());
            let rx = t.rx_mut();
            rx.surfaces[im] = Surface {
                mat,
                semi_auto: true,
                ..Default::default()
            };
            rx.surfaces[base].t = 0.0;
        }
        let rx = t.rx_mut();
        rx.afocal = afocal;
        rx.glrs = rx.glrs.min(base);
        t.refresh()?;
        t.aim_by = guide;
        let waves = t.convergence(base);
        let dir = t.light_after(base);
        match at.offset {
            ImageOffset::Mm(v) => {
                if v != 0.0 {
                    t.edit_sys(|s| {
                        s.rx_mut().surfaces[base].t += dir * v;
                        Ok(())
                    })?;
                }
                if k != img {
                    if let Some((j, gap)) = self.next_surface(k) {
                        if v > gap + 1e-9 {
                            notes.push(format!(
                                "the image plane is beyond surface {j} ({gap} mm after surface {k}), which is left out"
                            ));
                        }
                    }
                }
            }
            ImageOffset::Focus => {
                if !(waves > 0.0) {
                    invalid!(
                        "surface {k}: the light after it is collimated and has no focus (give a distance, or evaluate it as afocal)"
                    );
                }
                t.add_solve(Solve {
                    surf: base,
                    kind: SolveKind::MarginalHeight { height: 0.0 },
                })?;
                // 解いた厚さだけを残す（後の編集で動かないように）
                t.rx_mut().solves.clear();
            }
        }
        if !afocal && waves < COLLIMATED {
            notes.push(format!(
                "the light after surface {k} is nearly collimated; evaluate it as afocal to get angles and the wavefront against a plane wave"
            ));
        }
        Ok((t, notes))
    }

    /// at の像面が、この系のどこに立つか（レイアウトに描く）
    pub fn image_plane(&self, at: &ImageAt) -> Result<ImagePlane> {
        let (t, _) = self.image_at(at)?;
        let surface = at.surface.index(self)?;
        let base = if surface == self.image() {
            surface - 1
        } else {
            self.gap_start(surface)
        };
        let im = t.image();
        // 写しは大域の原点の面が違うことがあるので、間隔が始まる面から測って元の系へ移す
        let of = |s: &System, j: usize| {
            (s.frames().surf[j]).ok_or_else(|| {
                Error::Invalid(format!("surface {surface}: the surface has no position"))
            })
        };
        let (a, b, g) = (of(&t, im - 1)?, of(&t, im)?, of(self, base)?);
        let turn = mm(&g.r, &transpose(&a.r));
        let frame = Frame {
            o: add(g.o, mv(&turn, sub(b.o, a.o))),
            r: mm(&turn, &b.r),
        };
        Ok(ImagePlane {
            surface,
            base,
            frame,
            semi: t.surfaces[im].semi,
        })
    }

    /// 面 k の後の間隔が始まる面: 厚さ 0 で続く座標ブレーク（名前があれば同じブロックのもの）の最後
    fn gap_start(&self, k: usize) -> usize {
        let block = |j: usize| self.surface_name(j).and_then(|n| n.split(':').next());
        let mut p = k;
        while self.surfaces[p].t == 0.0
            && p + 1 < self.image()
            && self.surfaces[p + 1].is_coord_break()
            && !self.surfaces[p + 1].ignore
            && (block(k).is_none() || block(p + 1).is_none() || block(k) == block(p + 1))
        {
            p += 1;
        }
        p
    }

    /// 面 k の後ろの最初の面（像面・座標ブレークを除く）と、そこまでの光の進む向きの距離
    fn next_surface(&self, k: usize) -> Option<(usize, f64)> {
        let mut gap = self.surfaces[k].t * self.light_after(k);
        for j in k + 1..self.image() {
            let d = &self.surfaces[j];
            if !d.is_coord_break() && !d.ignore {
                return Some((j, gap));
            }
            gap += d.t * self.light_after(j);
        }
        None
    }

    /// 面 j の後の近軸の光の曲がり [波]（そこまでの光束のいちばん太い所の半径で測る波面の深さ）。平行なら 0
    fn convergence(&self, j: usize) -> f64 {
        let p = self.paraxial();
        let (y0, u0) = if self.infinite() {
            (p.epd / 2.0, 0.0)
        } else {
            let u = p.epd / 2.0 / (p.enpp + self.surfaces[0].t);
            (u * self.surfaces[0].t, u)
        };
        let (y, u) = self.ptrace(y0, u0, self.primary, None);
        let h = y[1..=j].iter().fold(0.0, |a: f64, b| a.max(b.abs()));
        let n = self.image_index(self.primary);
        n * h * u[j].abs() / 2.0 / (self.wavelengths[self.primary] * 1e-3)
    }

    /// 像の側から決まる量を、今の値に固定する（呼ぶ側が後始末をする）
    fn hold_light(&mut self, notes: &mut Vec<String>) -> Result<()> {
        let epd = self.paraxial().epd;
        let by_image = !matches!(self.field_type, FieldType::Angle | FieldType::ObjH);
        let fields = if by_image {
            let mut f = self.fields.clone();
            for q in &mut f {
                [q.x, q.y] = match self.object_spec_abs(q.x, q.y)? {
                    ObjSpec::Point(p) => p,
                    d => self.spec_angles(d),
                };
            }
            Some((f, self.infinite()))
        } else {
            None
        };
        let rx = self.rx_mut();
        if matches!(rx.aperture.0, ApertureKind::FNum | ApertureKind::Pwfn) {
            rx.aperture = (ApertureKind::Epd, epd);
        }
        if let Some((f, infinite)) = fields {
            rx.fields = f;
            rx.field_type = if infinite {
                notes.push("the fields set by the image are held at the same field angles".into());
                FieldType::Angle
            } else {
                notes
                    .push("the fields set by the image are held at the same object heights".into());
                FieldType::ObjH
            };
            rx.projection = crate::projection::Projection::Tan;
        }
        rx.configs = None;
        rx.solves.clear();
        rx.macro_parms.clear();
        rx.pickups.clear();
        for d in &mut rx.surfaces {
            d.semi_auto = false;
            d.coord_return = None;
        }
        self.refresh()
    }

    /// 絞りを、面 1 の前に足した入射瞳の位置の仮の面へ移す。光線エイミングの系なら、光線を解く系（絞りは元のまま）を返す
    fn stop_at_entrance_pupil(&mut self, notes: &mut Vec<String>) -> Result<Option<Arc<System>>> {
        let (enpp, epd, t0) = (
            self.paraxial().enpp,
            self.paraxial().epd,
            self.surfaces[0].t,
        );
        let far = self.telecentric || enpp >= ENPP_MAX;
        if far && self.infinite() {
            notimpl!("evaluating before the stop when the entrance pupil and the object are both at infinity");
        }
        if far && !self.telecentric {
            if self.aiming != Aiming::Off {
                notes.push("the entrance pupil is at infinity, so the paraxial one is used instead of ray aiming".into());
            }
            // 入射瞳が無限遠: 物体側テレセントリックとして、縁の光線の傾きを NA で
            let n0 = self.n(0)[self.primary];
            let na = n0 * (epd / 2.0 / (enpp + t0)).atan().sin();
            let mut fields = self.fields.clone();
            for q in &mut fields {
                if let ObjSpec::Point(p) = self.object_spec_abs(q.x, q.y)? {
                    [q.x, q.y] = p;
                }
            }
            let rx = self.rx_mut();
            (rx.fields, rx.field_type) = (fields, FieldType::ObjH);
            (rx.aiming, rx.telecentric) = (Aiming::Off, true);
            rx.aperture = (ApertureKind::Na, na);
        }
        let z = if far { 0.0 } else { enpp };
        let object = &self.surfaces[0];
        let pupil = Surface {
            t: -z,
            mat: object.mat.clone(),
            dn: object.dn,
            disp: object.disp,
            ..Default::default()
        };
        self.insert_surface(1, pupil)?;
        // 光線エイミングは、仮の絞りの面を大域の原点にした、絞りまである系で解く（写しと座標系・入射瞳の面が同じ）
        let guide = if self.aiming == Aiming::Off {
            None
        } else {
            self.edit_sys(|s| {
                let rx = s.rx_mut();
                rx.glrs = 1;
                if t0.is_finite() {
                    rx.surfaces[0].t = t0 + z;
                }
                Ok(())
            })?;
            Some(Arc::new(self.clone()))
        };
        let keep = matches!(self.aperture.0, ApertureKind::Na | ApertureKind::Cone);
        self.edit_sys(|s| {
            let rx = s.rx_mut();
            if t0.is_finite() {
                rx.surfaces[0].t = t0 + z;
            }
            for (j, d) in rx.surfaces.iter_mut().enumerate() {
                d.stop = j == 1;
            }
            if !keep {
                rx.aperture = (ApertureKind::Epd, epd);
            }
            Ok(())
        })?;
        Ok(guide)
    }

    /// 光線エイミングを g（[`System::aim_by`]）に任せてよいか: 物体から最後の面まで（像面までの厚さは除く）と、波長・開口が同じ
    pub(super) fn aims_like(&self, g: &System) -> bool {
        let last = self.image() - 1;
        let same = |j: usize| {
            let (a, b) = (&self.surfaces[j], &g.surfaces[j]);
            a.form == b.form
                && (a.t == b.t || j == last)
                && (a.c, a.k, a.ignore) == (b.c, b.k, b.ignore)
                && (&a.mat, &a.before, &a.after) == (&b.mat, &b.before, &b.after)
                && self.n(j) == g.n(j)
        };
        last < g.image()
            && self.surfaces[1].stop
            && self.wavelengths == g.wavelengths
            && self.primary == g.primary
            && self.paraxial().epd == g.paraxial().epd
            && (0..=last).all(same)
    }
}
