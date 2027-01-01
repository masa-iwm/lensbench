//! フットプリント（面の上で光束の通る範囲）と、けられずに通る光線の割合（Vignetting Plot）。
//!
//! 瞳の格子（`lensbench_core::opd::pupil_grid`）の光線を系のケラレ係数込みで追跡し、選んだ面の局所座標の交点を集める。
//! その面より前でけられた光線は面に届かないので点にしない（その面でけられる光線は点にし、外れたことは割合に出す）。

use lensbench_core::surface::{Aperture, SurfType};
use lensbench_core::system::{FieldSel, Launch, RecSel, Trace};
use lensbench_core::trace::RayStatus;
use lensbench_core::{invalid, Result, System};

/// 円を描く点の数
const CIRCLE: usize = 96;

/// 視野 field の瞳の点 (px, py) の光線を追跡する。vig なら系のケラレ係数を使い（OpticStudio と同じ）、でなければ瞳を縮めずに
/// 面の開口だけでけられる（物理の開口だけの割合）
fn trace(
    s: &System,
    field: FieldSel,
    w: usize,
    px: &[f64],
    py: &[f64],
    vig: bool,
    rec: RecSel<'_>,
) -> Result<Trace> {
    if vig {
        return s.try_trace(field, px, py, Some(w), None, rec);
    }
    s.check_traceable()?;
    let (hx, hy) = s.field_sel_norm(field, w)?;
    let l = Launch::Pupil {
        spec: s.object_spec(hx, hy)?,
        signed: false,
        px,
        py,
        vig: Some([0.0; 5]),
        hxy: Some((hx, hy)),
    };
    Ok(s.trace_launch(&l, w, None, rec))
}

/// 1 視野・1 波長のフットプリント
#[derive(Debug, Clone, PartialEq)]
pub struct Footprint {
    /// 面に届いた光線の交点 (x, y)（面の局所座標）
    pub points: Vec<[f64; 2]>,
    /// 瞳の縁（半径 1 の CIRCLE 点）の光線の交点。面より前でけられた光線は NaN
    pub edge: Vec<[f64; 2]>,
    /// 交点の x・y の最小・最大（届いた光線が無ければ NaN）
    pub x: [f64; 2],
    pub y: [f64; 2],
    /// 面の頂点からの交点の距離の最大
    pub max_radius: f64,
    /// 瞳の格子の光線の数
    pub rays: usize,
    /// 面に届いた光線の数（面より前でけられていない）
    pub reached: usize,
    /// その面でけられた光線の数
    pub clipped: usize,
    /// 像面までけられずに通った光線の数
    pub through: usize,
}

fn circle(r: f64, cx: f64, cy: f64) -> Vec<[f64; 2]> {
    (0..=CIRCLE)
        .map(|k| {
            let a = 2.0 * std::f64::consts::PI * k as f64 / CIRCLE as f64;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

/// 面 j の開口が縁の外の光線を切るか。遮蔽とスパイダーは外側を切らず、固定したクリア半径は、切らない設定の系
/// （`floating_clip` が切）では切らない
pub fn has_rim(s: &System, j: usize) -> bool {
    match s.surfaces[j].ap {
        Aperture::None | Aperture::Obsc { .. } | Aperture::Spider { .. } => false,
        Aperture::Floating { .. } => s.floating_clip,
        _ => true,
    }
}

/// 面 j の、決めてある半直径。書いていない面（0）と、光線から求めた自動の半直径は None（光束の大きさそのもので、面の縁では
/// ないため）。自動でも、光線をける浮動開口の半径と、系の開口を決める絞り（Float By Stop Size）の半径は縁として返す
pub fn set_semi(s: &System, j: usize) -> Option<f64> {
    let d = &s.surfaces[j];
    let sizes_beam = s.aperture.0 == lensbench_core::system::ApertureKind::Float && j == s.stop();
    let edge =
        !d.semi_auto || sizes_beam || has_rim(s, j) && matches!(d.ap, Aperture::Floating { .. });
    Some(d.semi.abs()).filter(|r| edge && *r > 0.0 && r.is_finite())
}

/// 面 j の開口の輪郭（面の局所座標の閉じた折れ線の並び）。開口の無い面は決めてある半直径（[`set_semi`]）の円、それも
/// 無ければ空。reach は光束の最大の半径（半直径の無い面でスパイダーの腕を描く長さ）
pub fn aperture_outline(s: &System, j: usize, reach: f64) -> Vec<Vec<[f64; 2]>> {
    let f = &s.surfaces[j];
    let semi = set_semi(s, j);
    let clear = || -> Vec<Vec<[f64; 2]>> { semi.iter().map(|r| circle(*r, 0.0, 0.0)).collect() };
    match f.ap {
        Aperture::None | Aperture::Floating { .. } => clear(),
        Aperture::Circular {
            min,
            max,
            dx,
            dy,
            hdx,
            hdy,
        } => {
            let mut v = vec![circle(max, dx, dy)];
            if min > 0.0 {
                v.push(circle(min, dx + hdx, dy + hdy));
            }
            v
        }
        Aperture::Rect { hx, hy, dx, dy } => vec![vec![
            [dx - hx, dy - hy],
            [dx + hx, dy - hy],
            [dx + hx, dy + hy],
            [dx - hx, dy + hy],
            [dx - hx, dy - hy],
        ]],
        Aperture::Ellipse { hx, hy, dx, dy } => vec![(0..=CIRCLE)
            .map(|k| {
                let a = 2.0 * std::f64::consts::PI * k as f64 / CIRCLE as f64;
                [dx + hx * a.cos(), dy + hy * a.sin()]
            })
            .collect()],
        Aperture::Obsc { min, max, dx, dy } => {
            let mut v = clear();
            v.push(circle(max, dx, dy));
            if min > 0.0 {
                v.push(circle(min, dx, dy));
            }
            v
        }
        Aperture::Spider {
            width,
            arms,
            dx,
            dy,
        } => {
            let mut v = clear();
            let size = semi.unwrap_or(if reach > 0.0 { reach } else { 1.0 });
            let len = size + dx.hypot(dy);
            for k in 0..arms.max(1) {
                let a = 2.0 * std::f64::consts::PI * k as f64 / arms.max(1) as f64;
                let (c, sn) = (a.cos(), a.sin());
                let (ox, oy) = (-sn * width / 2.0, c * width / 2.0);
                v.push(vec![
                    [dx + ox, dy + oy],
                    [dx + ox + len * c, dy + oy + len * sn],
                ]);
                v.push(vec![
                    [dx - ox, dy - oy],
                    [dx - ox + len * c, dy - oy + len * sn],
                ]);
            }
            v
        }
    }
}

/// 視野 field・波長 w の、面 j のフットプリント。瞳の格子は n×n（単位円の内）。vig は系のケラレ係数を使うか
pub fn footprint(
    s: &System,
    field: FieldSel,
    w: usize,
    j: usize,
    n: usize,
    vig: bool,
) -> Result<Footprint> {
    if j == 0 || j > s.image() {
        invalid!("surface {j} (1 to {})", s.image());
    }
    if s.surfaces[j].ignore {
        invalid!("surface {j} is ignored");
    }
    let (px, py) = lensbench_core::opd::pupil_grid(n.max(2));
    let surfs = [j];
    let t = trace(s, field, w, &px, &py, vig, RecSel::Surfs(&surfs))?;
    let Some(rec) = t.rec_at(j) else {
        invalid!("surface {j} has no ray record");
    };
    let mut fp = Footprint {
        points: Vec::new(),
        edge: Vec::new(),
        x: [f64::INFINITY, f64::NEG_INFINITY],
        y: [f64::INFINITY, f64::NEG_INFINITY],
        max_radius: f64::NAN,
        rays: px.len(),
        reached: 0,
        clipped: 0,
        through: 0,
    };
    let reaches = |i: usize| {
        let r = &t.rays[i];
        let stopped_before = r.status.surf().is_some_and(|k| k < j);
        let vig_before = r.vig != 0 && (r.vig as usize) < j;
        !stopped_before && !vig_before
    };
    let mut rmax: f64 = f64::NAN;
    for i in 0..px.len() {
        if t.ok(i) {
            fp.through += 1;
        }
        if !reaches(i) {
            continue;
        }
        if t.rays[i].vig as usize == j {
            fp.clipped += 1;
        }
        let p = rec.xyz[i];
        if !(p[0].is_finite() && p[1].is_finite()) {
            continue;
        }
        fp.reached += 1;
        fp.points.push([p[0], p[1]]);
        fp.x = [fp.x[0].min(p[0]), fp.x[1].max(p[0])];
        fp.y = [fp.y[0].min(p[1]), fp.y[1].max(p[1])];
        let r = p[0].hypot(p[1]);
        rmax = if rmax.is_nan() { r } else { rmax.max(r) };
    }
    fp.max_radius = rmax;
    if fp.reached == 0 {
        fp.x = [f64::NAN; 2];
        fp.y = [f64::NAN; 2];
    }
    // 瞳の縁
    let (ex, ey): (Vec<f64>, Vec<f64>) = (0..CIRCLE)
        .map(|k| {
            let a = 2.0 * std::f64::consts::PI * k as f64 / CIRCLE as f64;
            (a.cos(), a.sin())
        })
        .unzip();
    let te = trace(s, field, w, &ex, &ey, vig, RecSel::Surfs(&surfs))?;
    if let Some(re) = te.rec_at(j) {
        for i in 0..ex.len() {
            let r = &te.rays[i];
            let before =
                r.status.surf().is_some_and(|k| k < j) || (r.vig != 0 && (r.vig as usize) < j);
            let p = re.xyz[i];
            fp.edge.push(if before || !p[0].is_finite() {
                [f64::NAN; 2]
            } else {
                [p[0], p[1]]
            });
        }
    }
    Ok(fp)
}

/// けられずに像面まで通る光線の割合（瞳の格子 n×n。OpticStudio の Vignetting Plot の fraction of unvignetted rays）。
/// vig なら系のケラレ係数で縮めた瞳の光線の割合、でなければ面の開口だけでけられる割合
pub fn unvignetted(s: &System, field: FieldSel, w: usize, n: usize, vig: bool) -> Result<f64> {
    let (px, py) = lensbench_core::opd::pupil_grid(n.max(2));
    let t = trace(s, field, w, &px, &py, vig, RecSel::Off)?;
    let ok = (0..px.len()).filter(|&i| t.ok(i)).count();
    Ok(ok as f64 / px.len() as f64)
}

/// [`overfill_note`] の瞳の格子（n×n）
const OVERFILL_GRID: usize = 15;
/// 注意を出す、届かない光線の割合。穴のある鏡の中心遮蔽（面積で 1 割前後）はふつう超えない
const OVERFILL_SHARE: f64 = 0.2;

/// 光束が玉や鏡より太く、光線の多く（[`OVERFILL_SHARE`] より多く）が像面へ届かないときの注意（英語）。軸に一番近い視野の
/// 主波長で見る。わざと切る所（空気の中の絞り・開口・遮蔽）で止まる光線は
/// 数えない（玉や鏡の面が絞りなら、その縁で止まる分も数える）。一番多く止める面で、多くが全反射か伝わらない回折の次数で
/// 止まるなら、面の大きさでなくその理由を言う。追跡できない系は None（解析そのものが誤りを出す）
pub fn overfill_note(s: &System) -> Option<String> {
    let far = |i: &usize| s.fields[*i].x.hypot(s.fields[*i].y);
    let f = (0..s.fields.len()).min_by(|a, b| far(a).total_cmp(&far(b)))?;
    let (px, py) = lensbench_core::opd::pupil_grid(OVERFILL_GRID);
    let t = trace(s, f.into(), s.primary, &px, &py, true, RecSel::Off).ok()?;
    let edge = lensbench_core::surface::medium_edges(&s.surfaces);
    let part = |k: usize| {
        let d = &s.surfaces[k];
        edge[k] || d.is_mirror() || d.typ() == SurfType::Paraxial
    };
    // 面ごとの止まる光線の数: 縁の外（面に当たらないものも）・全反射・伝わらない次数
    let mut lost = vec![[0usize; 3]; s.surfaces.len()];
    for r in &t.rays {
        match r.status {
            RayStatus::Ok if r.vig > 0 && part(r.vig) => lost[r.vig][0] += 1,
            // 先に開口でけられた光線は、その開口で数える
            RayStatus::Missed { surf }
            | RayStatus::Tir { surf }
            | RayStatus::Evanescent { surf } => {
                let (k, why) = match r.status {
                    _ if r.vig > 0 => (r.vig, 0),
                    RayStatus::Tir { .. } => (surf, 1),
                    RayStatus::Evanescent { .. } => (surf, 2),
                    _ => (surf, 0),
                };
                if r.vig == 0 || part(k) {
                    lost[k][why] += 1;
                }
            }
            _ => {}
        }
    }
    let share = lost.iter().flatten().sum::<usize>() as f64 / px.len() as f64;
    if share <= OVERFILL_SHARE {
        return None;
    }
    let k =
        (0..lost.len()).max_by_key(|&k| (lost[k].iter().sum::<usize>(), std::cmp::Reverse(k)))?;
    let (pct, f) = (format!("{:.0}", share * 100.0), f + 1);
    let [edge, tir, order] = lost[k];
    if order > edge.max(tir) {
        return Some(format!(
            "{pct} % of the rays of field {f} at the primary wavelength don't get through the lenses and mirrors; surface {k} stops the most, because its diffraction order does not propagate at this wavelength and angle (evanescent)"
        ));
    }
    if tir > edge {
        return Some(format!(
            "{pct} % of the rays of field {f} at the primary wavelength don't get through the lenses and mirrors; surface {k} stops the most, by total internal reflection"
        ));
    }
    let d = &s.surfaces[k];
    let size = match d.ap {
        Aperture::Circular { max, .. } => max,
        Aperture::Floating { semi } => semi,
        _ => d.semi,
    } * 2.0;
    let epd = s.paraxial().epd;
    Some(format!(
        "{pct} % of the rays of field {f} at the primary wavelength don't get through the lenses and mirrors; surface {k} (diameter {size:.4} mm) stops the most, and the entrance pupil diameter is {epd:.4} mm"
    ))
}

/// 注意を出す、クリア半径を超えた割合。丸めた半径や、縁で少しはみ出す収差では出さない
const SPILL_OVER: f64 = 0.01;

/// ミラーの、数で固定したクリア半径の外で反射する光線があるときの注意（英語、ミラーごとに 1 つ）。前後の媒質が同じミラーの
/// クリア半径は光線を切らない（開口を付けたときだけ切る）ので、縁の外の光もスポット・MTF・波面に入る。主波長の、像面まで
/// 届く光線で見て、いちばん外へ出る視野を言う。反射面を切らないプリズム（[`lensbench_core::Prescription::mirror_sets`]）は、
/// クリア半径と開口の欄が無いので、大きさと `clip` を言う。クリア半径で切らない設定（`floating_clip` が切）の系と、追跡できない視野は見ない
pub fn spill_notes(s: &System) -> Vec<String> {
    let mirrors: Vec<usize> = (1..s.image())
        .filter(|&k| {
            let d = &s.surfaces[k];
            let bare = matches!(d.ap, Aperture::None);
            d.is_mirror() && !d.ignore && bare && !d.semi_auto && d.semi > 0.0
        })
        .collect();
    if mirrors.is_empty() || !s.floating_clip {
        return Vec::new();
    }
    let (px, py) = lensbench_core::opd::pupil_grid(OVERFILL_GRID);
    // ミラーごとの、いちばん外の光線の半径と、その視野・はみ出す光線の数・届く光線の数
    let mut worst = vec![(0.0f64, 0usize, 0usize, 0usize); mirrors.len()];
    for f in 0..s.fields.len() {
        let rec = RecSel::Surfs(&mirrors);
        let Ok(t) = trace(s, f.into(), s.primary, &px, &py, true, rec) else {
            continue;
        };
        let through: Vec<usize> = (0..px.len()).filter(|&i| t.ok(i)).collect();
        for rs in &t.rec {
            let Some(m) = mirrors.iter().position(|&k| k == rs.surf) else {
                continue;
            };
            let semi = s.surfaces[rs.surf].semi;
            let r = |i: &usize| {
                let p = rs.entry(*i).xyz;
                p[0].hypot(p[1])
            };
            let far = through.iter().map(r).fold(0.0, f64::max);
            if far > worst[m].0 {
                let out = through.iter().filter(|i| r(i) > semi).count();
                worst[m] = (far, f, out, through.len());
            }
        }
    }
    (mirrors.iter().zip(worst))
        .filter(|(&k, w)| w.0 > s.surfaces[k].semi * (1.0 + SPILL_OVER))
        .map(|(&k, (far, f, out, all))| {
            let pct = format!("{:.0}", (out as f64 / all as f64 * 100.0).max(1.0));
            let semi = s.surfaces[k].semi;
            if s.mirror_sets.iter().flatten().any(|&j| j == k) {
                return format!(
                    "{pct} % of the rays of field {f} at the primary wavelength reflect outside the prism face at surface {k} (out to {far:.4} mm from its vertex; the face reaches {semi:.4} mm) and still count in the results; the reflecting faces of a prism don't stop light unless clip is on, so make the prism larger, or turn clip on if its edges should stop light",
                    f = f + 1,
                );
            }
            format!(
                "{pct} % of the rays of field {f} at the primary wavelength reflect outside the clear radius {semi:.4} mm of mirror surface {k} (out to {far:.4} mm) and still count in the results; a mirror's clear radius doesn't stop light, so give the mirror a larger radius, or an aperture if its edge should stop light",
                f = f + 1,
            )
        })
        .collect()
}
