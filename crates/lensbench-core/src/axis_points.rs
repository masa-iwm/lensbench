//! 光軸の上の点: 焦点・主点・節点・瞳・近軸像・絞りの、大域座標での位置（レイアウトの図の印）
//!
//! 近軸の量は、物体空間の点を面 1 から、像空間の点を像面から、その空間の光軸に沿って測る（[`crate::report`]）。
//! 物体空間の軸は面 1 へ来る軸、像空間の軸は光を最後に曲げる面より後ろの軸のうち光が通るもの（[`image_axis`]）なので、
//! 折り返し・偏心のある系では、間の折れ方によらず、その空間の軸を延ばした線の上に置く。

use crate::math::*;
use crate::report;
use crate::shape::Shape;
use crate::system::{FieldSel, Frame, System, ENPP_MAX};

/// 点の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointKind {
    /// 焦点 F・F′
    Focal,
    /// 主点 H・H′
    Principal,
    /// 節点 N・N′
    Nodal,
    /// 瞳（物体側が入射瞳、像側が射出瞳）
    Pupil,
    /// 軸上の物点の近軸像
    ParaxialImage,
    /// 絞りの面
    Stop,
}

impl PointKind {
    pub fn name(self) -> &'static str {
        match self {
            PointKind::Focal => "focal",
            PointKind::Principal => "principal",
            PointKind::Nodal => "nodal",
            PointKind::Pupil => "pupil",
            PointKind::ParaxialImage => "paraxial_image",
            PointKind::Stop => "stop",
        }
    }
}

/// 光軸の上の点 1 つ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxisPoint {
    pub kind: PointKind,
    /// 像空間の点か（絞りは false）
    pub image_side: bool,
    /// 測った波長（0 始まり）
    pub wave: usize,
    /// 値を測る基準の面（物体空間は面 1、像空間は像面、絞りは絞りの面）
    pub from: usize,
    /// 基準の面から光軸に沿った位置 [mm]（面の間は厚さで数える。局所 z の向き）。無限遠なら無限大
    pub value: f64,
    /// 半径 [mm]（瞳と絞り。有限のときだけ）
    pub semi: Option<f64>,
    /// 大域座標の位置（無限遠なら None）
    pub at: Option<V3>,
    /// 光軸の向き（大域座標の、その空間の局所 z）
    pub axis: V3,
    /// 位置を決めた光軸の区間: 面の番号と、その面を出た後か（展開した図の写像を選ぶ）
    pub leg: (usize, bool),
}

/// 像空間の光軸: 位置を決めた面と、その面を出た後の座標系（動かす前の座標。`post` は面ごとの厚さの前の座標系）。
///
/// 光を最後に曲げる面から後ろにある面の座標系のうち、z 軸が軸上の視野の主光線にいちばん近いもの。座標ブレークは光を
/// 曲げないので、像面（検出器）だけを傾けた・ずらした系では、その座標ブレークの前の軸になる。最後の要素を傾けて戻す系と
/// 折り返しの鏡では、戻した（折った）後の軸になる。主光線が追えなければ最後の面を出た後の座標系
fn image_axis(s: &System, last: usize, post: &[Option<Frame>]) -> Option<(usize, Frame)> {
    let sf = &s.surfaces;
    let w = s.primary;
    let bends = |j: usize| {
        let d = &sf[j];
        !d.ignore
            && !d.is_coord_break()
            && (d.is_mirror()
                || !matches!(d.shape(), Shape::Conic { .. })
                || s.index_before(j, w) != s.index_before(j + 1, w))
    };
    let first = (1..=last).rev().find(|&j| bends(j)).unwrap_or(1);
    let axes = || (first..=last).filter_map(|j| Some((j, post[j]?)));
    // 主光線の最後の区間の 2 点（像面と、最後に曲がる面のあたり。動かす前の座標）
    let ray = || {
        let t = s
            .try_trace(
                FieldSel::Norm(0.0, 0.0),
                &[0.0],
                &[0.0],
                Some(w),
                None,
                false,
            )
            .ok()?;
        let fr = s.frames();
        let (f, x) = (fr.surf[s.image()]?, t.rays.first()?);
        let raw = |p: V3| mtv(&fr.obj.r, p);
        let p = raw(sub(add(f.o, mv(&f.r, x.xyz)), fr.obj.o));
        let u = raw(mv(&f.r, x.lmn));
        let len: f64 = (first..=last)
            .filter(|&j| !sf[j].ignore)
            .map(|j| sf[j].t)
            .sum();
        Some([p, sub(p, scale(u, len.abs().max(1.0)))])
    };
    let off = |f: &Frame, q: &[V3; 2]| -> f64 {
        let z = col(&f.r, 2);
        let d = |p: V3| norm(cross(sub(p, f.o), z));
        d(q[0]) + d(q[1])
    };
    let mut best: Option<(f64, usize, Frame)> = None;
    if let Some(q) = ray() {
        for (j, f) in axes() {
            let e = off(&f, &q);
            // 同じ軸なら前の面のもの（丸めの差で替えない）
            if e.is_finite() && best.as_ref().is_none_or(|b| e < b.0 - 1e-9 * (1.0 + b.0)) {
                best = Some((e, j, f));
            }
        }
    }
    best.map(|b| (b.1, b.2)).or_else(|| axes().next_back())
}

/// 光軸の上の点を並べる。基点・近軸像は波長 w（0 始まり）、瞳は主波長（瞳は主波長で決まる）。
/// 求まらない値（NaN）の点は除く
pub fn axis_points(s: &System, w: usize) -> Vec<AxisPoint> {
    let img = s.image();
    // 像面の手前の、無視しない最後の面
    let Some(last) = (1..img).rev().find(|&j| !s.surfaces[j].ignore) else {
        return Vec::new();
    };
    let fr = s.frames();
    let raw = crate::units::raw_frames(s);
    let Some((leg, post)) = image_axis(s, last, &raw.post) else {
        return Vec::new();
    };
    // 軸を決めた面から像面の頂点まで（間の厚さの和）
    let to_image: f64 = (leg..=last)
        .filter(|&j| !s.surfaces[j].ignore)
        .map(|j| s.surfaces[j].t)
        .sum();
    // 面 1 へ来る軸は、大域へ移す前の座標の原点と z 軸
    let object = (fr.obj.o, col(&fr.obj.r, 2));
    let image = (
        add(fr.obj.o, mv(&fr.obj.r, post.o)),
        mv(&fr.obj.r, col(&post.r, 2)),
    );
    let c = report::cardinal(s, w);
    let d = report::system_data(s);
    let semi = |dia: f64| (dia.is_finite()).then_some(dia.abs() / 2.0);
    use PointKind::*;
    let list = [
        (Focal, false, c.focal_object, None),
        (Focal, true, c.focal_image, None),
        (Principal, false, c.principal_object, None),
        (Principal, true, c.principal_image, None),
        (Nodal, false, c.nodal_object, None),
        (Nodal, true, c.nodal_image, None),
        (Pupil, false, d.enpp, semi(d.epdi)),
        (Pupil, true, d.expp, semi(d.expd)),
        (
            ParaxialImage,
            true,
            report::image_of_object(s, w, img),
            None,
        ),
    ];
    let mut out: Vec<AxisPoint> = list
        .into_iter()
        .filter(|x| !x.2.is_nan())
        .map(|(kind, image_side, v, semi)| {
            let far = v.abs() >= ENPP_MAX;
            // 像空間は像面から測るので、軸を決めた面からは像面までの厚さを足す
            let ((o, axis), z, leg) = if image_side {
                (image, to_image + v, (leg, true))
            } else {
                (object, v, (1, false))
            };
            AxisPoint {
                kind,
                image_side,
                wave: if kind == Pupil { s.primary } else { w },
                from: if image_side { img } else { 1 },
                value: if far { f64::INFINITY.copysign(v) } else { v },
                semi: semi.filter(|_| !far),
                at: (!far).then(|| add(o, scale(axis, z))),
                axis,
                leg,
            }
        })
        .collect();
    let stop = s.stop();
    if let Some(f) = fr.surf.get(stop).copied().flatten() {
        let r = s.surfaces[stop].semi;
        out.push(AxisPoint {
            kind: Stop,
            image_side: false,
            wave: s.primary,
            from: stop,
            value: 0.0,
            semi: (r.is_finite() && r > 0.0).then_some(r),
            at: Some(f.o),
            axis: col(&f.r, 2),
            leg: (stop, false),
        });
    }
    out
}
