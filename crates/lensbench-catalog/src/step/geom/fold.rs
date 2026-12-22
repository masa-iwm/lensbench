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
/// （素子に当たる光の幅）。見つからなければ None。測った寸法と、折れる点・出る光軸の向き（STEP の座標。[`super::super::fold_shell_poses`]）
pub(crate) fn measure_fold(
    f: &StepFile,
    k: f64,
    round: fn(f64) -> f64,
    hold: f64,
) -> Res<Option<(Measure, V3, V3)>> {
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
        let mut best: Option<(f64, V3, V3, f64)> = None;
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
                    // 2 つの口が折れる点から素子の法線のどちら側にあるか
                    let ports = c1.3.iter().chain(c2.3).map(|p| dot(sub(*p, fp), n)).sum();
                    best = Some((off, fp, c1.1, ports));
                }
            }
        }
        if let Some((_, fp, a1, ports)) = best {
            if let Some(m) = exposed(&geos, k, round, e, (fp, a1), ports)? {
                return Ok(Some(m));
            }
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
            let Some(mut mi) = arms(
                &geos,
                &all,
                k,
                round,
                fp,
                re,
                d_in,
                d_out,
                round(2.0 * re * k),
                false,
            )?
            else {
                continue;
            };
            mi.note = format!(
                "measured as a part folding the optical axis by {} deg: the element bore {} mm is oblique, the entering and exiting axes meet on its axis at z {} mm",
                super::super::fmt(fold_angle(&mi)),
                super::super::fmt(round(2.0 * re * k)),
                super::super::fmt(mi.frame.as_ref().and_then(|f| f.fold.as_ref()).map_or(0.0, |f| f.z))
            );
            return Ok(Some((mi, fp, d_out)));
        }
    }
    measure_split(&geos, &all, &cyls, k, round, hold)
}

/// 折れる点が座より素子の側にこれより離れていれば、素子の表が外に出たマウントとする [mm]
const EXPOSED_MM: f64 = 0.5;

/// 素子の表が外に出て、本体と 2 本の腕の穴が素子の裏にあるマウントとして測る（[`lensbench_project::MechSpec::incidence`]）。
/// 素子の表で光が折れる部品なら折れる点は座の面（素子の穴の、腕の口の側の端）にあるが、この形では素子の厚さのぶん座の
/// 外にある（折れる点が座から外へ [`EXPOSED_MM`] より離れている）。そうでなければ None。`e` は素子の穴、`fp` は折れる点、`a1` は
/// 腕の軸、`ports` は口が法線のどちら側にあるか。部品の座標は、素子の穴の口の中心が原点、z が素子の法線の奥の向き、y が短い
/// 腕に沿って進む光の入射面の中の向き（取り付けに使う長い腕は、反射した光の反対側に来る。STEP の円柱の順に依らない）。
/// 穴は素子の穴だけ（奥の腕の穴は表で反射する光が通らないので `rear` に分ける、[`rear_bores`]）、外径は入射面に直交する幅
fn exposed(
    geos: &[Geo],
    k: f64,
    round: fn(f64) -> f64,
    e: &(V3, V3, f64, &[V3]),
    (fp, a1): (V3, V3),
    ports: f64,
) -> Res<Option<(Measure, V3, V3)>> {
    let (ce, n, re, pts) = (e.0, e.1, e.2, e.3);
    let z = if ports < 0.0 { scale(n, -1.0) } else { n };
    let at = |p: V3| dot(sub(p, fp), z);
    let (mouth, seat) = pts
        .iter()
        .map(|p| at(*p))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), t| {
            (a.min(t), b.max(t))
        });
    if !(mouth.is_finite() && seat * k > EXPOSED_MM) {
        return Ok(None);
    }
    // 本体: 素子の穴のある立体
    let body = geos
        .iter()
        .find(|g| g.cyls.iter().any(|c| c.r == re && c.pts.as_slice() == pts));
    let Some(body) = body else {
        return Ok(None);
    };
    let points = || {
        body.verts
            .iter()
            .chain(body.cyls.iter().flat_map(|c| &c.pts))
    };
    // 2 本の腕の、折れる点から本体の奥への向きと、その向きの本体の端までの長さ
    let legs = [a1, sub(a1, scale(z, 2.0 * dot(a1, z)))].map(|a| {
        let u = if dot(a, z) > 0.0 { a } else { scale(a, -1.0) };
        let end = points().map(|p| dot(sub(*p, fp), u)).fold(0.0, f64::max);
        (u, end)
    });
    // 光の進む先に短い腕を置く（長い腕は反射した光の反対側）。長さが同じなら向きの座標で決める
    let [(u1, l1), (u2, l2)] = legs;
    let first = if (l1 - l2).abs() > MEET_REL * re {
        l1 < l2
    } else {
        u1 > u2
    };
    let (d_in, d_rear) = if first { (u1, u2) } else { (u2, u1) };
    let cos = dot(d_in, z);
    let Some(y) = unit(sub(d_in, scale(z, cos))) else {
        return Ok(None);
    };
    let x = super::super::cross(y, z);
    let o = super::super::add(ce, scale(z, mouth - at(ce)));
    // 本体の、口より奥の広がりと幅
    let (mut far, mut half) = (0.0f64, 0.0f64);
    for p in points() {
        far = far.max(dot(sub(*p, o), z));
    }
    for (p, r) in body
        .verts
        .iter()
        .map(|p| (*p, 0.0))
        .chain(body.circles.iter().map(|c| {
            let s = dot(c.1, x);
            (c.0, c.2 * (1.0 - s * s).max(0.0).sqrt())
        }))
    {
        half = half.max(dot(sub(p, o), x).abs() + r);
    }
    let depth = round((seat - mouth) * k);
    let (length, diameter) = (round(far * k), round(2.0 * half * k));
    let hold = round(2.0 * re * k);
    let incidence = round(cos.clamp(-1.0, 1.0).acos().to_degrees());
    let frame = lensbench_project::MechSpec {
        bores: vec![lensbench_project::BoreSpec {
            z0: 0.0,
            z1: depth,
            diameter: hold,
        }],
        length,
        outer_diameter: diameter,
        holds: Some(lensbench_project::HoldSpec {
            diameter: hold,
            seat_z: depth,
            seat_back: true,
            max_diameter: 0.0,
        }),
        incidence: Some(incidence),
        rear: rear_bores(
            body,
            k,
            round,
            (o, x, y, z),
            fp,
            [d_in, d_rear],
            (seat - mouth) * k,
        ),
        ..Default::default()
    };
    let f = super::super::fmt;
    let m = Measure {
        thickness: length,
        diameter: diameter.into(),
        note: format!(
            "measured as a mount with the element's face exposed and the body behind it: the element bore {} mm is {} mm deep, for light incident at {} deg (reflected without entering the body)",
            f(hold),
            f(depth),
            f(incidence)
        ),
        frame: Some(frame),
        merged: false,
        mech: true,
        retaining_rings: Vec::new(),
        axes: Some((o, z, x, 0.0)),
    };
    let d_out = sub(d_in, scale(z, 2.0 * cos));
    Ok(Some((m, fp, d_out)))
}

/// 素子の表が外に出たマウント `body` の、本体の裏の 2 本の腕の穴（[`lensbench_project::MechSpec::rear`]）。`frame` は部品の座標
/// （原点と x・y・z の軸）、`dirs` は光の進む先の腕ともう一方の腕の向き、`seat` は座の z [mm]。腕に平行な内壁の円柱のうち、
/// 腕の軸の交わる点 `fp` を通る腕の軸が中にある穴を、いちばん細い穴の軸で並べる。軸がずれた太い穴は、その軸を
/// 中心に入る円の径にする。どちらかの腕に穴が無ければ None
fn rear_bores(
    body: &Geo,
    k: f64,
    round: fn(f64) -> f64,
    (o, x, y, z): (V3, V3, V3, V3),
    fp: V3,
    dirs: [V3; 2],
    seat: f64,
) -> Option<lensbench_project::RearBores> {
    let leg = |u: V3| -> Option<lensbench_project::LegBores> {
        let cos = dot(u, z);
        // 軸の点から `p` への、軸に直交するずれ
        let off = |c: V3, p: V3| {
            let w = sub(p, c);
            let d = sub(w, scale(u, dot(w, u)));
            dot(d, d).sqrt()
        };
        let mut cyls: Vec<_> = body
            .cyls
            .iter()
            .filter(|c| c.inward && !c.spare)
            .filter(|c| unit(c.axis).is_some_and(|a| dot(a, u).abs() > PARALLEL_COS))
            // 腕の軸（折れる点を通る）が中にある穴（固定ねじなどの穴を除く）
            .filter(|c| off(c.c, fp) < c.r)
            .collect();
        cyls.sort_by(|a, b| a.r.total_cmp(&b.r));
        let axis = cyls.first()?.c;
        // 入射面の中にある軸だけを持てる
        if dot(sub(axis, o), x).abs() > MEET_REL * cyls[0].r {
            return None;
        }
        // 軸が本体の表の面（z 0）と交わる点
        let p0 = sub(axis, scale(u, dot(sub(axis, o), z) / cos));
        let tan = (1.0 - cos * cos).max(0.0).sqrt() / cos;
        let mut bores: Vec<lensbench_project::BoreSpec> = Vec::new();
        for c in &cyls {
            let r = (c.r - off(axis, c.c)) * k;
            let (a, b) = c
                .pts
                .iter()
                .map(|p| dot(sub(*p, p0), u) * k)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), t| {
                    (a.min(t), b.max(t))
                });
            // 座に斜めに切られる所は、穴が 1 周つながる所から（その手前だけの面は、素子の穴のまわりに残った切れ端）
            let full = seat / cos + r * tan;
            let z0 = round(a.max(full));
            let (z1, diameter) = (round(b), round(2.0 * r));
            if r <= 0.0 || z1 <= z0 {
                continue;
            }
            bores.push(lensbench_project::BoreSpec { z0, z1, diameter });
        }
        bores.sort_by(|a, b| a.z0.total_cmp(&b.z0));
        // 同じ穴の面が分かれているものは 1 つに、穴の間の空き（横の穴・組み合わせた部品の継ぎ目）は、太い方の穴を延ばしてつなぐ（穴の無い所は壁になる）
        let mut joined: Vec<lensbench_project::BoreSpec> = Vec::new();
        for mut b in bores {
            match joined.last_mut() {
                Some(a) if a.diameter == b.diameter => a.z1 = a.z1.max(b.z1),
                Some(a) => {
                    if a.z1 < b.z0 && a.diameter > b.diameter {
                        a.z1 = b.z0;
                    } else if a.z1 < b.z0 {
                        b.z0 = a.z1;
                    }
                    joined.push(b);
                }
                None => joined.push(b),
            }
        }
        let bores = joined;
        (!bores.is_empty()).then(|| lensbench_project::LegBores {
            y: round(dot(sub(p0, o), y) * k),
            bores,
        })
    };
    Some(lensbench_project::RearBores {
        forward: leg(dirs[0])?,
        back: leg(dirs[1])?,
    })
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

/// 測った部品の折る角 [deg]
fn fold_angle(m: &Measure) -> f64 {
    m.frame
        .as_ref()
        .and_then(|f| f.fold.as_ref())
        .map_or(0.0, |f| f.angle)
}

/// 折れる点 `fp` から入る光軸 `d_in`・出る光軸 `d_out` の 2 本の腕でそれぞれ枠を測り、光軸を折る部品の寸法にする。
/// 入る側の穴は折れる点の手前で（`through` なら素通りの口まで全部）、出る側の穴は折れる点の先で、それぞれ穴の半径の分を
/// 空ける（素子に当たる光の幅）。`hold` は保持する素子の径 [mm]。測れなければ None
#[allow(clippy::too_many_arguments)]
fn arms(
    geos: &[Geo],
    all: &Geo,
    k: f64,
    round: fn(f64) -> f64,
    fp: V3,
    rmax: f64,
    d_in: V3,
    d_out: V3,
    hold: f64,
    through: bool,
) -> Res<Option<Measure>> {
    let arm = |axis: V3| -> Res<Option<(Measure, f64)>> {
        let cx = Ctx {
            o: fp,
            axis,
            rmax,
            k,
            round,
            eps: 1e-6 * rmax,
            hold: None,
            inner_fit: false,
            slack: false,
        };
        let m = measure_on(&cx, geos, all)?;
        let Some((o, a, _, z0)) = m.axes else {
            return Ok(None);
        };
        if !m.mech || m.frame.is_none() {
            return Ok(None);
        }
        Ok(Some((m, round((dot(sub(fp, o), a) - z0) * k))))
    };
    let (Some((mut mi, zi)), Some((mo, zo))) = (arm(d_in)?, arm(d_out)?) else {
        return Ok(None);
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
    // 素通りの口: 折れる点の手前と先の穴（素子のまわりの光の幅は空ける）
    let bores = if through {
        let mut v = clip(&fi.bores, true, zi);
        v.extend(fi.bores.iter().filter_map(|b| {
            let z0 = b.z0.max(zi + b.diameter / 2.0);
            (b.z1 > z0).then_some(lensbench_project::BoreSpec {
                z0: round(z0),
                z1: b.z1,
                diameter: b.diameter,
            })
        }));
        v
    } else {
        clip(&fi.bores, true, zi)
    };
    let exit = clip(&fo.bores, false, zo);
    if bores.is_empty() || exit.is_empty() || (through && !bores.iter().any(|b| b.z0 > zi)) {
        return Ok(None);
    }
    let angle = round(dot(d_in, d_out).clamp(-1.0, 1.0).acos().to_degrees());
    let frame = lensbench_project::MechSpec {
        bores,
        holds: Some(lensbench_project::HoldSpec {
            diameter: hold,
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
            through,
        }),
        front_thread: fi.front_thread.clone(),
        back_thread: if through {
            fi.back_thread.clone()
        } else {
            None
        },
        ..fi
    };
    mi.frame = Some(frame);
    Ok(Some(mi))
}

/// 光を分ける部品（ダイクロイック・ビームスプリッタのキューブ）として測る（[`measure_fold`] で斜めの素子の穴が無いとき）。
/// 内壁の円柱の 2 本の軸が直交して 1 点（折れる点）で交わり、2 本の軸に 45° の平面の面（素子の面）が折れる点を通り、
/// 一方の軸（素通りの軸）は折れる点の両側に口を持つ形を探す。光は素子の面の外向きの法線の側の口から素通りの軸に沿って
/// 入り、その面で反射した向きの口から出る（その向きに口が無ければ素通りの軸の向こうの口から入る）。口の径は `hold` の
/// 半分以上。見つからなければ None
fn measure_split(
    geos: &[Geo],
    all: &Geo,
    cyls: &[(V3, V3, f64, &[V3])],
    k: f64,
    round: fn(f64) -> f64,
    hold: f64,
) -> Res<Option<(Measure, V3, V3)>> {
    let ports: Vec<&(V3, V3, f64, &[V3])> = cyls
        .iter()
        .filter(|c| 2.0 * c.2 * k >= 0.5 * hold)
        .collect();
    let planes: Vec<(V3, V3)> = geos.iter().flat_map(|g| g.planes.iter().copied()).collect();
    let line = |p: V3, c: V3, a: V3| {
        let d = sub(p, c);
        let t = dot(d, a);
        (dot(d, d) - t * t).max(0.0).sqrt()
    };
    // 折れる点の側 s（±1）の、軸 a に沿う口があるか
    let side = |fp: V3, a: V3, sgn: f64, r: f64| {
        ports.iter().any(|c| {
            dot(c.1, a).abs() > PARALLEL_COS
                && line(c.0, fp, a) < MEET_REL * r
                && c.3.iter().any(|p| sgn * dot(sub(*p, fp), a) > c.2)
        })
    };
    let mut best: Option<(f64, V3, V3, V3, V3, f64)> = None;
    for (i, c1) in ports.iter().enumerate() {
        for c2 in &ports[i + 1..] {
            if dot(c1.1, c2.1).abs() > 0.05 {
                continue;
            }
            let Some(fp) = meet(c1.0, c1.1, c2.0, c2.1) else {
                continue;
            };
            let r = c1.2.min(c2.2);
            if line(fp, c1.0, c1.1) > MEET_REL * r || line(fp, c2.0, c2.1) > MEET_REL * r {
                continue;
            }
            // 素子の面: 2 本の軸に 45° で、折れる点に最も近い平面（口の半径の半分より近い）
            let Some((dist, n)) = planes
                .iter()
                .filter(|(_, n)| {
                    let (a, b) = (dot(*n, c1.1).abs(), dot(*n, c2.1).abs());
                    (a - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.01
                        && (b - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.01
                })
                .map(|(p, n)| (dot(sub(fp, *p), *n).abs(), *n))
                .filter(|(d, _)| *d < 0.5 * r)
                .min_by(|a, b| a.0.total_cmp(&b.0))
            else {
                continue;
            };
            if best.is_some_and(|b| b.0 <= dist + MEET_REL * r) {
                continue;
            }
            // 素通りの軸と入る向き: 素子の面の外向きの側から入り、反射した向きに口のある組
            for (a, b) in [(c1.1, c2.1), (c2.1, c1.1)] {
                if !(side(fp, a, 1.0, r) && side(fp, a, -1.0, r)) {
                    continue;
                }
                let u = if dot(a, n) > 0.0 { a } else { scale(a, -1.0) };
                let found = [scale(u, -1.0), u].into_iter().find_map(|d_in| {
                    let d_out = sub(d_in, scale(n, 2.0 * dot(d_in, n)));
                    let sgn = if dot(d_out, b) > 0.0 { 1.0 } else { -1.0 };
                    side(fp, b, sgn, r).then_some((d_in, d_out))
                });
                if let Some((d_in, d_out)) = found {
                    best = Some((dist, fp, d_in, d_out, n, c1.2.max(c2.2)));
                    break;
                }
            }
        }
    }
    let Some((_, fp, d_in, d_out, _, rmax)) = best else {
        return Ok(None);
    };
    let Some(mut m) = arms(
        geos,
        all,
        k,
        round,
        fp,
        rmax.max(hold / (2.0 * k)),
        d_in,
        d_out,
        round(hold),
        true,
    )?
    else {
        return Ok(None);
    };
    m.note = format!(
        "measured as a part splitting the light (a cube): the element face is at 45 deg to the through axis and the side port at z {} mm, light passes straight or folds by {} deg",
        super::super::fmt(m.frame.as_ref().and_then(|f| f.fold.as_ref()).map_or(0.0, |f| f.z)),
        super::super::fmt(fold_angle(&m))
    );
    Ok(Some((m, fp, d_out)))
}
