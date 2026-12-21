//! 光軸を折る機構部品（45° のミラーマウント）を STEP から測る（[`measure_fold`]）。素子の穴の軸が斜めで、その軸に対して
//! 鏡映の関係にある 2 本の穴の軸（入る側と出る側）が素子の穴の軸の上で交わる形を探し、2 本の軸でそれぞれ枠を測る

use super::super::load;
use super::super::{dot, scale, sub, unit, Geo, Measure, Res, Step, V3};
use super::{hold_fits, measure_on, Ctx, PARALLEL_COS};
use lensbench_step::StepFile;

/// 腕の軸が素子の穴の軸と交わるとみなす距離（素子の穴の半径に対する比）
const MEET_REL: f64 = 1e-3;

/// 光軸を折る機構部品として測る。`hold` は保持する素子の径 [mm]（素子の穴を探す手がかり）。素子の穴（内壁の円柱で
/// `hold` に合う）の軸 n に斜めの内壁の円柱の軸 d1 と、d1 を n に直交する面で写した軸 d2 が、素子の穴の軸の上の 1 点
/// （折れる点）で交われば、素子の表（素子の穴が奥へ続かない側）から d1 の向きに入って d2 の向きに出る部品として、
/// それぞれの軸で枠を測る。入る側の穴は折れる点の手前で、出る側の穴は折れる点の先で、それぞれ穴の半径の分を空ける
/// （素子に当たる光の幅）。見つからなければ None
pub(crate) fn measure_fold(
    f: &StepFile,
    k: f64,
    round: fn(f64) -> f64,
    hold: f64,
) -> Res<Option<Measure>> {
    let st = Step::new(f);
    let (geos, all) = load(&st);
    let cyls: Vec<(V3, V3, f64, &[V3])> = geos
        .iter()
        .flat_map(|g: &Geo| g.cyls.iter())
        .filter(|c| c.inward && !c.spare)
        .filter_map(|c| Some((c.c, unit(c.axis)?, c.r, c.pts.as_slice())))
        .collect();
    // 素子の穴（素子径に近い順、同じなら座標の順）
    let mut elems: Vec<&(V3, V3, f64, &[V3])> = cyls
        .iter()
        .filter(|c| hold_fits(2.0 * c.2 * k, hold))
        .collect();
    elems.sort_by(|a, b| {
        (2.0 * a.2 * k - hold)
            .abs()
            .total_cmp(&(2.0 * b.2 * k - hold).abs())
            .then(a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
    });
    let par = |a: V3, b: V3| dot(a, b).abs() > PARALLEL_COS;
    // 点 p から直線 (c, a) への最も近い点
    let foot = |p: V3, c: V3, a: V3| super::super::add(c, scale(a, dot(sub(p, c), a)));
    let dist = |p: V3, q: V3| {
        let d = sub(p, q);
        dot(d, d).sqrt()
    };
    for e in elems {
        let (ce, n, re, pts) = (e.0, e.1, e.2, e.3);
        // 斜めの腕の候補: 内壁の円柱の軸 c1 と、それを素子の穴の軸に直交する面で写した向きの円柱の軸 c2 が交わり、交わる点
        // （折れる点）が素子の穴の中にあるもの。素子の穴の軸に最も近い組（同じなら円柱の順）
        let mut best: Option<(f64, V3, V3)> = None;
        for c1 in &cyls {
            let cos = dot(c1.1, n);
            if cos.abs() < 0.05 || cos.abs() > 0.95 {
                continue;
            }
            let Some(d2) = unit(sub(c1.1, scale(n, 2.0 * cos))) else {
                continue;
            };
            for c2 in cyls.iter().filter(|c| par(c.1, d2)) {
                let Some(fp) = meet(c1.0, c1.1, c2.0, c2.1) else {
                    continue;
                };
                if dist(foot(fp, c1.0, c1.1), fp) > MEET_REL * re {
                    continue;
                }
                let off = dist(foot(fp, ce, n), fp);
                if off < re && best.is_none_or(|b| off < b.0 - MEET_REL * re) {
                    best = Some((off, fp, c1.1));
                }
            }
        }
        if let Some((_, fp, a1)) = best {
            let c1 = (fp, a1);
            // 素子の表: 素子の穴の面の点が多く無い側（素子は折れる点の奥にある）
            let t: f64 = pts.iter().map(|p| dot(sub(*p, fp), n)).sum::<f64>();
            let nf = if t > 0.0 { scale(n, -1.0) } else { n };
            // 入る光は d_in の向きに進んで折れる点に来る: 入る口は折れる点から −d_in の側で、素子の表の側
            let u1 = if dot(c1.1, nf) > 0.0 {
                c1.1
            } else {
                scale(c1.1, -1.0)
            };
            let d_in = scale(u1, -1.0);
            let d_out = sub(d_in, scale(n, 2.0 * dot(d_in, n)));
            let arm = |axis: V3| -> Res<Option<(Measure, f64)>> {
                let cx = Ctx {
                    o: fp,
                    axis,
                    rmax: re,
                    k,
                    round,
                    eps: 1e-6 * re,
                    hold: None,
                    inner_fit: false,
                };
                let m = measure_on(&cx, &geos, &all)?;
                let Some((o, a, _, z0)) = m.axes else {
                    return Ok(None);
                };
                if !m.mech || m.frame.is_none() {
                    return Ok(None);
                }
                Ok(Some((m, round((dot(sub(fp, o), a) - z0) * k))))
            };
            let (Some((mut mi, zi)), Some((mo, zo))) = (arm(d_in)?, arm(d_out)?) else {
                continue;
            };
            let fi = mi.frame.take().expect("checked");
            let fo = mo.frame.expect("checked");
            let clip = |bores: &[lensbench_project::BoreSpec], before: bool, at: f64| {
                bores
                    .iter()
                    .filter_map(|b| {
                        let r = b.diameter / 2.0;
                        let (z0, z1) = if before {
                            (b.z0, b.z1.min(at - r))
                        } else {
                            ((b.z0 - at).max(r), b.z1 - at)
                        };
                        (z1 > z0).then_some(lensbench_project::BoreSpec {
                            z0: round(z0),
                            z1: round(z1),
                            diameter: b.diameter,
                        })
                    })
                    .collect::<Vec<_>>()
            };
            let bores = clip(&fi.bores, true, zi);
            let exit = clip(&fo.bores, false, zo);
            if bores.is_empty() || exit.is_empty() {
                continue;
            }
            let angle = round(dot(d_in, d_out).clamp(-1.0, 1.0).acos().to_degrees());
            let frame = lensbench_project::MechSpec {
                bores,
                holds: Some(lensbench_project::HoldSpec {
                    diameter: round(2.0 * re * k),
                    seat_z: 0.0,
                    seat_back: false,
                    max_diameter: 0.0,
                }),
                fold: Some(lensbench_project::FoldSpec {
                    z: zi,
                    angle,
                    exit: lensbench_project::FoldExit {
                        bores: exit,
                        length: round((fo.length - zo).max(0.0)),
                        outer_diameter: fo.outer_diameter,
                    },
                }),
                front_thread: fi.front_thread.clone(),
                back_thread: None,
                ..fi
            };
            let note = format!(
                "measured as a part folding the optical axis by {} deg: the element bore {} mm is oblique, the entering and exiting axes meet on its axis at z {} mm",
                super::super::fmt(angle),
                super::super::fmt(round(2.0 * re * k)),
                super::super::fmt(zi)
            );
            mi.frame = Some(frame);
            mi.note = note;
            return Ok(Some(mi));
        }
    }
    Ok(None)
}

/// 直線 (c1, a1) と (c2, a2) の最も近い 2 点の中点（平行なら None）
fn meet(c1: V3, a1: V3, c2: V3, a2: V3) -> Option<V3> {
    let c = dot(a1, a2);
    let den = 1.0 - c * c;
    if den < 1e-9 {
        return None;
    }
    let w = sub(c1, c2);
    let (d, e) = (dot(a1, w), dot(a2, w));
    let t1 = (c * e - d) / den;
    let t2 = (e - c * d) / den;
    let p1 = super::super::add(c1, scale(a1, t1));
    let p2 = super::super::add(c2, scale(a2, t2));
    Some(scale(super::super::add(p1, p2), 0.5))
}
