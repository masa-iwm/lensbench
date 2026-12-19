//! 鏡のブロック（[`Block::Mirror`]）の面と、軸外の鏡（`off_axis`、軸外放物面鏡など）の展開: 親の面へ偏心して入れ、
//! 切り出しの中心で反射した主光線へ光軸を向ける

use super::*;
use crate::blocks::{cb, Ctx};

/// カタログの鏡のブロックの `off_axis` は品の値と同じでなければならない（軸外放物面鏡の品を軸上に置くと形が違うまま
/// 通ってしまうので、暗に品から取らず、ブロックに書かせて照らし合わせる）
pub(crate) fn same_off_axis(part: [f64; 2], block: [f64; 2]) -> lensbench_core::Result<()> {
    if part == block {
        return Ok(());
    }
    Err(format!(
        "the off_axis of a catalog mirror must be its part's ([{}, {}] mm)",
        part[0], part[1]
    )
    .into())
}

impl Ctx<'_, '_> {
    /// 軸外の鏡（[`Block::Mirror`] の `off_axis`）を足す。m は親の面（光の進む向きで書いたもの）。ブロックの位置は切り出しの
    /// 中心（入る光軸が鏡に当たる点）: 親の頂点へ偏心して矢高の分だけ戻り、鏡の厚さで切り出しの中心へ進み、切り出しの中心へ
    /// 偏心して、そこで反射した主光線へ傾ける。置き方のずれは切り出しの中心のまわり（前後に座標ブレークを足す）
    pub(crate) fn off_axis_mirror(
        &mut self,
        mut m: Surface,
        [x0, y0]: [f64; 2],
        fold_or_back: bool,
        place: &Place,
    ) -> lensbench_core::Result<()> {
        if fold_or_back {
            return Err("an off-axis mirror can't have fold or back".into());
        }
        if m.before.is_some() || m.after != After::None {
            return Err("an off-axis mirror can't have before or after on its surface".into());
        }
        if self.parity < 0.0 {
            self.flip(&mut m);
        }
        if !(x0.is_finite() && y0.is_finite()) {
            return Err("off_axis of a mirror must be finite".into());
        }
        // 切り出しの中心の矢高と法線（今の座標の z の向きで）
        let (zs, zx, zy) = lensbench_core::freeform::sag_xy(&m, x0, y0);
        if !(zs.is_finite() && zx.is_finite() && zy.is_finite()) {
            return Err("the center of an off-axis mirror is outside its parent surface".into());
        }
        // 開口: 切り出し（中心 off_axis、半径 semi）。書いた開口は切り出しの中心から
        let semi = m.semi;
        m.ap = match m.ap {
            Aperture::None | Aperture::Floating { .. } if m.semi_auto => Aperture::None,
            Aperture::None | Aperture::Floating { .. } => Aperture::Circular {
                min: 0.0,
                max: semi,
                dx: x0,
                dy: y0,
                hdx: 0.0,
                hdy: 0.0,
            },
            ap => shift_aperture(ap, x0, y0),
        };
        if !m.semi_auto {
            m.semi = x0.hypot(y0) + semi;
        }
        // 反射した主光線の向き r と、鏡の後の z 軸 e（鏡の後は光が z の向き parity に進む）
        let p0 = self.parity;
        let g = 1.0 / (zx * zx + zy * zy + 1.0).sqrt();
        let n = [-zx * g, -zy * g, g];
        // d = (0, 0, p0)、r = d − 2 (d·n) n
        let r = [
            -2.0 * p0 * n[2] * n[0],
            -2.0 * p0 * n[2] * n[1],
            p0 - 2.0 * p0 * n[2] * n[2],
        ];
        let e = r.map(|v| -p0 * v);
        // 順序 0 の座標ブレークの z 軸は Rx(tx)·Ry(ty)·ẑ = (sin ty, −sin tx·cos ty, cos tx·cos ty)
        let ty = e[0].clamp(-1.0, 1.0).asin().to_degrees();
        let tx = (-e[1]).atan2(e[2]).to_degrees();
        let moved = place.moved();
        let ([dx, dy], [ax, ay, az]) = (place.decenter, place.tilt);
        // ブロックの位置は切り出しの中心（主光線が鏡に当たる点）。置き方のずれはそこで傾け、（傾けた座標で）親の頂点へ
        // 偏心して矢高の分だけ戻る
        if moved {
            self.put(cb([dx, dy, ax, ay, az], 0, 0.0));
            self.mark_placed();
        }
        self.put(cb([-x0, -y0, 0.0, 0.0, 0.0], 0, -zs));
        m.t = zs;
        self.put(m);
        self.parity = -p0;
        if moved {
            self.put(cb([x0, y0, 0.0, 0.0, 0.0], 0, 0.0));
            self.put(cb([-dx, -dy, -ax, -ay, -az], 1, 0.0));
            self.mark_placed();
            self.put(cb([0.0, 0.0, tx, ty, 0.0], 0, 0.0));
        } else {
            self.put(cb([x0, y0, tx, ty, 0.0], 0, 0.0));
        }
        Ok(())
    }
}

/// 開口を (dx, dy) だけ偏心する（軸外の鏡の、切り出しの中心から書いた開口を親の面の座標へ）
fn shift_aperture(ap: Aperture, x: f64, y: f64) -> Aperture {
    match ap {
        Aperture::Circular {
            min,
            max,
            dx,
            dy,
            hdx,
            hdy,
        } => Aperture::Circular {
            min,
            max,
            dx: dx + x,
            dy: dy + y,
            hdx,
            hdy,
        },
        Aperture::Rect { hx, hy, dx, dy } => Aperture::Rect {
            hx,
            hy,
            dx: dx + x,
            dy: dy + y,
        },
        Aperture::Ellipse { hx, hy, dx, dy } => Aperture::Ellipse {
            hx,
            hy,
            dx: dx + x,
            dy: dy + y,
        },
        Aperture::Obsc { min, max, dx, dy } => Aperture::Obsc {
            min,
            max,
            dx: dx + x,
            dy: dy + y,
        },
        Aperture::Spider {
            width,
            arms,
            dx,
            dy,
        } => Aperture::Spider {
            width,
            arms,
            dx: dx + x,
            dy: dy + y,
        },
        a @ (Aperture::None | Aperture::Floating { .. }) => a,
    }
}

/// 鏡のブロックの面（[`Block::Mirror`] の surface）を系の面に。働きを書かなければ反射。厚さ・媒質・絞りは書けない
pub(crate) fn mirror_spec_surface(r: &SurfSpec) -> lensbench_core::Result<Surface> {
    if r.stop || r.object || r.image || r.t != 0.0 || r.medium.is_some() {
        return Err("the surface of a mirror can't have stop, object, image, t or medium".into());
    }
    let mut r = r.clone();
    if r.action.is_none() {
        r.action = Some(crate::surface::SurfAction::Reflect);
    }
    let m = crate::sysfile_v2::read::surface(r.to_row()?)?;
    if !m.is_mirror() || m.reflect.is_some() {
        return Err("the surface of a mirror needs a reflecting action".into());
    }
    if m.typ() == SurfType::CoordBrk {
        return Err(
            "the surface of a mirror can't be a coordinate break (use fold or tilt of the block)"
                .into(),
        );
    }
    Ok(m)
}
