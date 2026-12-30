//! 光軸を折る機構部品（45° のミラーマウント）を STEP から測る（[`measure_fold`]）。素子の穴の軸が斜めで、その軸に対して
//! 鏡映の関係にある 2 本の穴の軸（入る側と出る側）が素子の穴の軸の上で交わる形を探し、2 本の軸でそれぞれ枠を測る

use super::super::load;
use super::super::{dot, scale, sub, unit, Geo, Measure, Res, Step, V3};
use super::{hold_fits, measure_on, Ctx, PARALLEL_COS};
use lensbench_step::StepFile;

/// 腕の軸が素子の穴の軸と交わるとみなす距離（素子の穴の半径に対する比）
const MEET_REL: f64 = 1e-3;

/// 光の口とみなす穴の径の下限（素子の径に対する比）。調整ねじ・取り付けねじの細い穴は、軸が素子の中で交わっていても口でない
const PORT_MIN_REL: f64 = 0.3;

/// 素子の穴が無い部品（光を分けるキューブ・直角プリズムの保持）の、光の口とみなす穴の径の下限（素子の径に対する比）。
/// 45° のマウントの脚の穴（[`PORT_MIN_REL`]）と違い、口は素子の径くらいある
const CUBE_PORT_MIN_REL: f64 = 0.6;

/// 平行な素子の穴の軸が口の軸からこれより近ければ、口の奥の素子の穴とみなす（口の半径に対する比）
const POCKET_REL: f64 = 0.1;

/// キューブの口の軸が光軸から傾いているとみなす範囲の、傾きの大きい側（約 8°。小さい側は [`PARALLEL_COS`] の約 2.6°）。
/// 蛍光フィルタのキューブの蛍光側の口は 3° 傾いている
const TILT_COS: f64 = 0.99;

/// 縁の軸と素子の法線（折れる点を通る）のずれの上限（素子の穴の半径に対する比）
const LIP_OFF_REL: f64 = 0.05;

/// 縁の裏の面と素子の穴の口の間の上限（素子の穴の半径に対する比。面取りの分）
const LIP_GAP_REL: f64 = 0.02;

/// 素子の表が外に出たマウントの、素子の裏の脚の穴の径の上限（素子の穴の径に対する比）。脚の穴は素子を受ける縁の内側に
/// あるので素子より細く（45° の投影で約 0.7）、反射した光を通す口は素子の径くらいある
const PORT_REL: f64 = 0.85;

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
    let st = Step::new(f, true);
    let (geos, all) = load(&st)?;
    let cyls: Vec<(V3, V3, f64, &[V3])> = geos
        .iter()
        .flat_map(|g: &Geo| g.cyls.iter())
        .filter(|c| c.inward)
        .filter_map(|c| Some((c.c, unit(c.axis)?, c.r, c.pts.as_slice())))
        .collect();
    // 全部の立体の面をまとめた形（素子のセルと本体が別の立体のマウントの、本体）
    let whole = Geo {
        cyls: geos.iter().flat_map(|g| g.cyls.iter().cloned()).collect(),
        ..all.clone()
    };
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
        // （折れる点）が素子の穴の中にあるもの。素子の穴の軸に最も近い組（同じなら太い穴の組。光の口は、素子の裏の調整ねじを
        // 回す工具の穴より太い。それも同じなら円柱の順）
        let mut best: Option<(f64, f64, V3, V3, f64)> = None;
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
                let r = c1.2.min(c2.2);
                if r < PORT_MIN_REL * re {
                    continue;
                }
                let better = |b: (f64, f64, V3, V3, f64)| {
                    off < b.0 - MEET_REL * re
                        || off < b.0 + MEET_REL * re && r > b.1 * (1.0 + MEET_REL)
                };
                if off < re && best.is_none_or(better) {
                    // 2 つの口が折れる点から素子の法線のどちら側にあるか
                    let ports = c1.3.iter().chain(c2.3).map(|p| dot(sub(*p, fp), n)).sum();
                    best = Some((off, r, fp, c1.1, ports));
                }
            }
        }
        if let Some((_, r, fp, a1, ports)) = best {
            // 本体: 素子の穴のある立体
            let body = geos
                .iter()
                .find(|g| g.cyls.iter().any(|c| c.r == re && c.pts.as_slice() == pts));
            let back = if ports < 0.0 { -1.0 } else { 1.0 };
            let seat = pts
                .iter()
                .map(|p| back * dot(sub(*p, fp), n))
                .fold(f64::NEG_INFINITY, f64::max);
            let out = body
                .filter(|_| seat * k > EXPOSED_MM)
                .and_then(|g| exposed((g, &whole), k, round, e, (fp, a1), ports));
            if let Some(m) = out {
                if r > PORT_REL * re {
                    // 穴が口の側にあり、口が素子より広い: 素子を外から差し込む窓で、素子の座ではない（軸外放物面・楕円の素子の
                    // マウント）。素子の穴の無い部品として、口と 45° の面から測る
                    continue;
                }
                return Ok(Some(m));
            }
            let c1 = (fp, a1);
            // 素子の表: 素子の穴の面の点が多く無い側（素子は折れる点の奥にある）
            let t: f64 = pts.iter().map(|p| dot(sub(*p, fp), n)).sum::<f64>();
            let nf = if t > 0.0 { scale(n, -1.0) } else { n };
            // 入る光は d_in の向きに進んで折れる点に来る: 入る口は折れる点から −d_in の側で、素子の表の側
            let lip = lip(&geos, k, round, (fp, scale(nf, -1.0), re), c1.1);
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
                (fp, d_in),
                (fp, d_out),
                round(2.0 * re * k),
                false,
                false,
            )?
            else {
                continue;
            };
            if let Some(f) = mi.frame.as_mut().and_then(|f| f.fold.as_mut()) {
                f.lip = lip;
            }
            mi.note = format!(
                "measured as a part folding the optical axis by {} deg: the element bore {} mm is oblique, the entering and exiting axes meet on its axis at z {} mm",
                super::super::fmt(fold_angle(&mi)),
                super::super::fmt(round(2.0 * re * k)),
                super::super::fmt(mi.frame.as_ref().and_then(|f| f.fold.as_ref()).map_or(0.0, |f| f.z))
            );
            return Ok(Some((mi, fp, d_out)));
        }
    }
    if let Some(m) = exposed_ellipse(&geos, &whole, k, round, hold) {
        return Ok(Some(m));
    }
    if let Some(m) = measure_split(&geos, &all, &cyls, k, round, hold)? {
        return Ok(Some(m));
    }
    Ok(exposed_solid(&geos, &whole, k, round, hold))
}

/// 楕円の素子を、斜めに切った筒の端で受けるマウント（表が外に出た形、[`exposed`]）として測る。素子の穴は脚の軸に平行な
/// 円柱（`hold` に合う。斜めの面で切れて楕円になる）で、同じ立体にそれと直交する細い脚の穴があり、2 本の軸に 45° の外の面
/// （口）と、その奥の平行な面（座）を持つ
fn exposed_ellipse(
    geos: &[Geo],
    all: &Geo,
    k: f64,
    round: fn(f64) -> f64,
    hold: f64,
) -> Option<(Measure, V3, V3)> {
    for g in geos {
        let bores = || g.cyls.iter().filter(|c| c.inward);
        for c in bores().filter(|c| hold_fits(2.0 * c.r * k, hold)) {
            let a = unit(c.axis)?;
            for b in bores().filter(|b| (PORT_MIN_REL * c.r..PORT_REL * c.r).contains(&b.r)) {
                let u = unit(b.axis)?;
                if dot(a, u).abs() > 0.05 {
                    continue;
                }
                let Some(fp) = meet(c.c, a, b.c, u) else {
                    continue;
                };
                let w = sub(fp, c.c);
                let off = sub(w, scale(a, dot(w, a)));
                if dot(off, off).sqrt() > MEET_REL * c.r {
                    continue;
                }
                // 外の面の向き: 2 本の脚の間の 4 つの斜めの向きのうち、細い脚の穴が裏にあるもの
                for (sa, su) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                    let nf = unit(super::super::add(scale(a, sa), scale(u, su)))?;
                    let at = |p: V3| dot(sub(p, fp), nf);
                    if b.pts.iter().any(|p| at(*p) > 0.0) {
                        continue;
                    }
                    let faces = |g: &Geo| {
                        g.planes
                            .iter()
                            .filter(|(_, n)| dot(*n, nf) > PARALLEL_COS)
                            .map(|(p, _)| at(*p))
                            .collect::<Vec<_>>()
                    };
                    let mouth = faces(g).into_iter().fold(f64::NEG_INFINITY, f64::max);
                    let seat = geos
                        .iter()
                        .flat_map(faces)
                        .filter(|t| (mouth - t) * k > EXPOSED_MM)
                        .fold(f64::NEG_INFINITY, f64::max);
                    // 素子の穴は外の面で切れている（口の側に終わりのある穴は、光の口）
                    let open = c
                        .pts
                        .iter()
                        .any(|p| (at(*p) - mouth).abs() < MEET_REL * c.r);
                    if !(open && mouth > 0.0 && seat.is_finite() && mouth - seat < c.r) {
                        continue;
                    }
                    // 素子の穴の軸が外の面と交わる点が、楕円の口の中心
                    let o = super::super::add(fp, scale(a, mouth / dot(a, nf)));
                    let pts = [o, sub(o, scale(nf, mouth - seat))];
                    let e = (o, nf, c.r, pts.as_slice());
                    if let Some(m) = exposed((g, all), k, round, &e, (fp, a), -1.0) {
                        return Some(m);
                    }
                }
            }
        }
    }
    None
}

/// 斜めに切った丸棒の面に素子の座ぐりがあるマウント（脚の穴が無い）を、表が外に出た形（[`exposed`]）として測る。脚の軸は
/// 本体のいちばん太い外径の円柱の軸で、光は座ぐりの口の中心で折れるとみなす
fn exposed_solid(
    geos: &[Geo],
    all: &Geo,
    k: f64,
    round: fn(f64) -> f64,
    hold: f64,
) -> Option<(Measure, V3, V3)> {
    for g in geos {
        let rod = g
            .cyls
            .iter()
            .filter(|c| !c.inward)
            .max_by(|a, b| a.r.total_cmp(&b.r));
        let Some(a) = rod.and_then(|c| unit(c.axis)) else {
            continue;
        };
        for c in g.cyls.iter().filter(|c| c.inward) {
            let n = unit(c.axis)?;
            if !hold_fits(2.0 * c.r * k, hold) || !(0.05..0.95).contains(&dot(a, n).abs()) {
                continue;
            }
            for nf in [n, scale(n, -1.0)] {
                let at = |p: V3| dot(sub(p, c.c), nf);
                let mouth = c
                    .pts
                    .iter()
                    .map(|p| at(*p))
                    .fold(f64::NEG_INFINITY, f64::max);
                // 座ぐりの口は、本体の外の面の上にある
                let open = g.planes.iter().any(|(p, n)| {
                    dot(*n, nf) > PARALLEL_COS && (at(*p) - mouth).abs() < MEET_REL * c.r
                });
                if !open {
                    continue;
                }
                let o = super::super::add(c.c, scale(nf, mouth));
                let e = (o, nf, c.r, c.pts.as_slice());
                if let Some(m) = exposed((g, all), k, round, &e, (o, a), -1.0) {
                    return Some(m);
                }
            }
        }
    }
    None
}

/// 折れる点のまわりの空きで切った残りの穴が、これより短ければ書かない [mm]
const SHORT_MM: f64 = 1e-3;

/// 折れる点が座より素子の側にこれより離れていれば、素子の表が外に出たマウントとする [mm]
const EXPOSED_MM: f64 = 0.5;

/// 素子の表が外に出て、本体と 2 本の腕の穴が素子の裏にあるマウントとして測る（[`lensbench_project::MechSpec::incidence`]）。
/// 素子の表で光が折れる部品なら折れる点は座の面（素子の穴の、腕の口の側の端）にあるが、この形では素子の厚さのぶん座の
/// 外にある（折れる点が座から外へ [`EXPOSED_MM`] より離れている）。そうでなければ None。`e` は素子の穴、`fp` は折れる点、`a1` は
/// 腕の軸、`ports` は口が法線のどちら側にあるか。部品の座標は、素子の穴の口の中心が原点、z が素子の法線の奥の向き、y が短い
/// 腕に沿って進む光の入射面の中の向き（取り付けに使う長い腕は、反射した光の反対側に来る。STEP の円柱の順に依らない）。
/// 穴は素子の穴だけ（奥の腕の穴は表で反射する光が通らないので `rear` に分ける、[`rear_bores`]）、外径は入射面に直交する幅
fn exposed(
    (body, all): (&Geo, &Geo),
    k: f64,
    round: fn(f64) -> f64,
    e: &(V3, V3, f64, &[V3]),
    fold: (V3, V3),
    ports: f64,
) -> Option<(Measure, V3, V3)> {
    let (n, pts) = (e.1, e.3);
    let z = if ports < 0.0 { scale(n, -1.0) } else { n };
    let (mouth, seat) = pts
        .iter()
        .map(|p| dot(sub(*p, fold.0), z))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), t| {
            (a.min(t), b.max(t))
        });
    if !mouth.is_finite() {
        return None;
    }
    let of = |body: &Geo| exposed_body(body, k, round, (e.0, z, e.2), fold, (mouth, seat));
    let m = of(body)?;
    let rear = |m: &(Measure, V3, V3)| m.0.frame.as_ref().is_some_and(|f| f.rear.is_some());
    if rear(&m) {
        return Some(m);
    }
    // 素子の穴のある立体に脚の穴が無い: 素子のセルが本体に入れ子の品は、全部の立体を本体にする
    of(all).filter(rear).or(Some(m))
}

/// [`exposed`] の、本体を `body` とした測り。`e` は素子の穴の軸の上の点・奥の向き・半径、`(mouth, seat)` は折れる点から
/// 素子の穴の口と底まで（奥の向きが正）
fn exposed_body(
    body: &Geo,
    k: f64,
    round: fn(f64) -> f64,
    (ce, z, re): (V3, V3, f64),
    (fp, a1): (V3, V3),
    (mouth, seat): (f64, f64),
) -> Option<(Measure, V3, V3)> {
    let at = |p: V3| dot(sub(p, fp), z);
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
    let y = unit(sub(d_in, scale(z, cos)))?;
    let x = super::super::cross(y, z);
    let o = super::super::add(ce, scale(z, mouth - at(ce)));
    // 本体の、口より奥の広がりと幅
    let (mut far, mut half) = (0.0f64, 0.0f64);
    for p in points() {
        far = far.max(dot(sub(*p, o), z));
    }
    // 丸い底は、いちばん奥の点が頂点に出ない
    for (c, a, r) in &body.arcs {
        let s = dot(*a, z);
        far = far.max(dot(sub(*c, o), z) + r * (1.0 - s * s).max(0.0).sqrt());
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
            seat_kind: Default::default(),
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
        moves: Vec::new(),
    };
    let d_out = sub(d_in, scale(z, 2.0 * cos));
    Some((m, fp, d_out))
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
            .filter(|c| c.inward)
            .filter(|c| unit(c.axis).is_some_and(|a| dot(a, u).abs() > PARALLEL_COS))
            // 腕の軸（折れる点を通る）が中にある穴（固定ねじなどの穴を除く）
            .filter(|c| off(c.c, fp) < c.r)
            .collect();
        // 同じ軸の穴の途中を広げるだけの切り欠き（軸がずれ、範囲が同じ軸の 1 つの穴の中に入る）は、光の通る所を狭めない
        let span = |c: &super::super::CylFace| {
            c.pts
                .iter()
                .map(|p| dot(sub(*p, fp), u))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), t| {
                    (a.min(t), b.max(t))
                })
        };
        let coax: Vec<_> = cyls
            .iter()
            .filter(|c| off(c.c, fp) < MEET_REL * c.r)
            .map(|c| span(c))
            .collect();
        cyls.retain(|c| {
            let (a, b) = span(c);
            let eps = MEET_REL * c.r;
            off(c.c, fp) < eps || !coax.iter().any(|(p, q)| *p < a + eps && b < *q + eps)
        });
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

/// 縁とみなす穴の径の下限（素子の穴の径に対する比）。これより細い同軸の穴は、素子の裏のねじの穴など
const LIP_MIN_REL: f64 = 0.85;

/// 素子の表を受ける縁（[`lensbench_project::FoldSpec::lip`]）: 素子の穴と同じ軸で、素子の穴の口の側の端に続く、半周以上の細い内壁。
/// 縁の裏の面（素子の表が当たる）を z 0 にする（STEP の調整機構の位置で、折れる点と縁が少しずれる品がある）。`(fp, z, re)` は
/// 折れる点・素子の法線の奥の向き・素子の穴の半径、`light` は光軸の向き。縁が無ければ空。
///
/// 斜めに当たる光は入射面の向きに伸びるので、縁が光を切るのは入射面の向きの両端だけ。そこが切り欠きの縁（残りが半周より広くても）は
/// 全周の穴に書くと切りすぎるので、読まない
fn lip(
    geos: &[Geo],
    k: f64,
    round: fn(f64) -> f64,
    (fp, z, re): (V3, V3, f64),
    light: V3,
) -> Vec<lensbench_project::BoreSpec> {
    // 入射面の中の、素子の面に沿う向き
    let v = sub(light, scale(z, dot(light, z)));
    // 軸が素子の法線（折れる点を通る）にそろう内壁の、z の範囲
    let on_axis = |c: &super::super::CylFace| -> Option<(f64, f64)> {
        let a = unit(c.axis)?;
        let w = sub(fp, c.c);
        let off = sub(w, scale(a, dot(w, a)));
        let same = c.inward && dot(a, z).abs() > PARALLEL_COS;
        (same && dot(off, off).sqrt() < LIP_OFF_REL * re).then(|| {
            c.pts
                .iter()
                .map(|p| dot(sub(*p, fp), z))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| {
                    (lo.min(t), hi.max(t))
                })
        })
    };
    for g in geos {
        // 素子の穴の口
        let mouth = g
            .cyls
            .iter()
            .filter(|c| (c.r - re).abs() < MEET_REL * re)
            .filter_map(on_axis)
            .map(|s| s.0)
            .fold(f64::INFINITY, f64::min);
        let ring = g.cyls.iter().find_map(|c| {
            let (lo, hi) = on_axis(c)?;
            let fits = c.whole && (LIP_MIN_REL * re..re * (1.0 - MEET_REL)).contains(&c.r);
            let joined = (hi - mouth).abs() < LIP_GAP_REL * re && (hi - lo) * k > SHORT_MM;
            // 同じ縁の面（分けて描いた面）の弧が、入射面の向きの両端を通るか
            let ends = || {
                let ring = g.cyls.iter().filter(|q| (q.r - c.r).abs() < 1e-3 * re);
                let turns: Vec<_> = (ring.filter(|q| on_axis(q).is_some()))
                    .flat_map(|q| &q.turns)
                    .collect();
                [1.0, -1.0]
                    .iter()
                    .all(|s| turns.iter().any(|t| t.covers(scale(v, *s))))
            };
            (fits && joined && ends()).then_some((c.r, hi - lo))
        });
        if let Some((r, t)) = ring {
            return vec![lensbench_project::BoreSpec {
                z0: round(-t * k),
                z1: 0.0,
                diameter: round(2.0 * r * k),
            }];
        }
    }
    Vec::new()
}

/// 測った部品の折る角 [deg]
fn fold_angle(m: &Measure) -> f64 {
    m.frame
        .as_ref()
        .and_then(|f| f.fold.as_ref())
        .map_or(0.0, |f| f.angle)
}

/// 折れる点 `fp` で折れる入る光軸 `d_in`・出る光軸 `d_out`（それぞれ軸の上の点と向き）の 2 本の腕でそれぞれ枠を測り、光軸を折る部品の寸法にする。
/// 入る側の穴は折れる点の手前で（`through` なら素通りの口まで全部）、出る側の穴は折れる点の先で、それぞれ穴の半径の分を
/// 空ける（素子に当たる光の幅）。`hold` は保持する素子の径 [mm]。`slack` なら、腕の軸から少しずれた平行な穴も腕の穴に読む
/// （[`Ctx::slack`]）。測れなければ None
#[allow(clippy::too_many_arguments)]
fn arms(
    geos: &[Geo],
    all: &Geo,
    k: f64,
    round: fn(f64) -> f64,
    fp: V3,
    rmax: f64,
    d_in: (V3, V3),
    d_out: (V3, V3),
    hold: f64,
    through: bool,
    slack: bool,
) -> Res<Option<Measure>> {
    let arm = |(o, axis): (V3, V3)| -> Res<Option<(Measure, f64)>> {
        let cx = Ctx {
            o,
            axis,
            rmax,
            k,
            round,
            eps: 1e-6 * rmax,
            hold: None,
            inner_fit: false,
            slack,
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
                (z1 - z0 > SHORT_MM).then_some(lensbench_project::BoreSpec {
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
            (b.z1 - z0 > SHORT_MM).then_some(lensbench_project::BoreSpec {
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
    let angle = round(dot(d_in.1, d_out.1).clamp(-1.0, 1.0).acos().to_degrees());
    let frame = lensbench_project::MechSpec {
        bores,
        holds: Some(lensbench_project::HoldSpec {
            diameter: hold,
            seat_z: 0.0,
            seat_back: false,
            max_diameter: 0.0,
            seat_kind: Default::default(),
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
            lip: Vec::new(),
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

/// 斜めの素子の穴が無い部品の形
#[derive(Clone, Copy)]
enum Cube {
    /// 素通りの口と横の口があり、素子の面がある
    Split,
    /// 口が 2 つだけの、直角プリズム・ミラーの保持
    Turn,
    /// 4 つの口があり、STEP に素子の面が無い
    Bare,
}

/// 光を分ける部品（ダイクロイック・ビームスプリッタのキューブ）として測る（[`measure_fold`] で斜めの素子の穴が無いとき）。
/// 内壁の円柱の 2 本の軸が直交して 1 点（折れる点）で交わり、2 本の軸に 45° の平面の面（素子の面）が折れる点を通り、
/// 一方の軸（素通りの軸）は折れる点の両側に口を持つ形を探す。光は素子の面の外向きの法線の側の口から素通りの軸に沿って
/// 入り、その面で反射した向きの口から出る（その向きに口が無ければ素通りの軸の向こうの口から入る）。蛍光フィルタのキューブは
/// 蛍光を取り出す口が光軸から数度傾いているので、入る口と横の口は傾いていない口から選ぶ。素通りの口が無く、
/// 素子の面の同じ側に口が 1 つずつあれば、光軸を折るだけの部品として測る。素子の面が STEP に無くても、4 つの口がそろって
/// いれば光を分ける部品として測る。口の径は `hold` の [`CUBE_PORT_MIN_REL`] 倍以上。見つからなければ None
fn measure_split(
    geos: &[Geo],
    all: &Geo,
    cyls: &[(V3, V3, f64, &[V3])],
    k: f64,
    round: fn(f64) -> f64,
    hold: f64,
) -> Res<Option<(Measure, V3, V3)>> {
    let line = |p: V3, c: V3, a: V3| {
        let d = sub(p, c);
        let t = dot(d, a);
        (dot(d, d) - t * t).max(0.0).sqrt()
    };
    // 口の軸 p に沿う、穴 c の範囲
    let span = |c: &(V3, V3, f64, &[V3]), p: &(V3, V3, f64, &[V3])| {
        c.3.iter()
            .map(|q| dot(sub(*q, p.0), p.1))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| {
                (lo.min(t), hi.max(t))
            })
    };
    // 口の軸から少しずれた平行な素子の穴で、口の無い側へ口の半径より長く続くもの（楕円の素子を入れる動く板の穴）は、
    // 口でない。口と読むと、折れる点がずれの分だけ動く
    let pocket = |c: &(V3, V3, f64, &[V3])| {
        hold_fits(2.0 * c.2 * k, hold)
            && cyls.iter().any(|p| {
                let off = line(c.0, p.0, p.1);
                if 2.0 * p.2 * k < CUBE_PORT_MIN_REL * hold
                    || p.2 >= c.2
                    || dot(c.1, p.1).abs() <= PARALLEL_COS
                    || off <= MEET_REL * p.2
                    || off >= POCKET_REL * p.2
                {
                    return false;
                }
                let (lo, hi) = cyls
                    .iter()
                    .filter(|q| {
                        2.0 * q.2 * k >= CUBE_PORT_MIN_REL * hold
                            && dot(q.1, p.1).abs() > PARALLEL_COS
                            && line(q.0, p.0, p.1) <= MEET_REL * p.2
                    })
                    .map(|q| span(q, p))
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |a, b| {
                        (a.0.min(b.0), a.1.max(b.1))
                    });
                let (a, b) = span(c, p);
                lo - a > p.2 || b - hi > p.2
            })
    };
    let ports: Vec<&(V3, V3, f64, &[V3])> = cyls
        .iter()
        .filter(|c| 2.0 * c.2 * k >= CUBE_PORT_MIN_REL * hold && !pocket(c))
        .collect();
    let planes: Vec<(V3, V3)> = geos.iter().flat_map(|g| g.planes.iter().copied()).collect();
    // 折れる点の側 s（±1）の、軸 a に沿う口があるか
    let side = |fp: V3, a: V3, sgn: f64, r: f64| {
        ports.iter().any(|c| {
            dot(c.1, a).abs() > PARALLEL_COS
                && line(c.0, fp, a) < MEET_REL * r
                && c.3.iter().any(|p| sgn * dot(sub(*p, fp), a) > c.2)
        })
    };
    // 折れる点の側 s（±1）の口が、軸 a から傾いているか（傾いた太い穴がある）
    let tilted = |fp: V3, a: V3, sgn: f64, r: f64| {
        ports.iter().any(|c| {
            let cos = dot(c.1, a).abs();
            // 穴の軸の上の、穴の長さの真ん中
            let (lo, hi) =
                c.3.iter()
                    .map(|p| dot(sub(*p, c.0), c.1))
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| {
                        (lo.min(t), hi.max(t))
                    });
            let mid = super::super::add(c.0, scale(c.1, (lo + hi) / 2.0));
            (TILT_COS..=PARALLEL_COS).contains(&cos)
                && line(mid, fp, a) < 0.5 * r
                && sgn * dot(sub(mid, fp), a) > 0.0
        })
    };
    // 素通りの口のあるキューブ、2 つの口だけの折る部品、素子の面の無い 4 つの口のキューブの順に探す
    let found = [Cube::Split, Cube::Turn, Cube::Bare]
        .into_iter()
        .find_map(|kind| {
            let mut best: Option<(f64, V3, V3, V3, f64)> = None;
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
                    let plane = planes
                        .iter()
                        .filter(|(_, n)| {
                            let (a, b) = (dot(*n, c1.1).abs(), dot(*n, c2.1).abs());
                            (a - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.01
                                && (b - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.01
                        })
                        .map(|(p, n)| (dot(sub(fp, *p), *n).abs(), *n))
                        .filter(|(d, _)| *d < 0.5 * r)
                        .min_by(|a, b| a.0.total_cmp(&b.0));
                    let at = |a: V3, sgn: f64| side(fp, a, sgn, r);
                    let (dist, n) = match (kind, plane) {
                        (Cube::Split | Cube::Turn, Some(p)) => p,
                        // 素子の面の向きは下で口から決める
                        (Cube::Bare, None)
                            if [c1.1, c2.1].iter().all(|a| at(*a, 1.0) && at(*a, -1.0)) =>
                        {
                            (0.0, unit(super::super::add(c1.1, c2.1)).unwrap_or(c1.1))
                        }
                        _ => continue,
                    };
                    if best.is_some_and(|b| b.0 <= dist + MEET_REL * r) {
                        continue;
                    }
                    let away = |a: V3, n: V3| if dot(a, n) > 0.0 { a } else { scale(a, -1.0) };
                    let rmax = c1.2.max(c2.2);
                    if let Cube::Turn = kind {
                        // 素子の面の同じ側に口が 1 つずつ（面の向きは立体のどちらの面を拾ったかで変わるので、両方見る）
                        if let Some((u1, u2)) = [n, scale(n, -1.0)]
                            .into_iter()
                            .map(|n| (away(c1.1, n), away(c2.1, n)))
                            .find(|(u1, u2)| at(*u1, 1.0) && at(*u2, 1.0))
                        {
                            best = Some((dist, fp, scale(u1, -1.0), u2, rmax));
                        }
                        continue;
                    }
                    // 素通りの軸と入る向き: 素子の面の外向きの側から入り、反射した向きに口のある組。傾いた口が入る口・横の口に
                    // 少ない組、同じなら素通りの向こうの口も傾いていない組を先に採る。素子の面が STEP に無ければ、2 通りの向きを見る
                    let mut ns = vec![n];
                    if let Cube::Bare = kind {
                        ns.extend(unit(sub(c1.1, c2.1)));
                    }
                    let mut found: Option<((usize, bool), V3, V3)> = None;
                    for n in ns {
                        for (a, b) in [(c1.1, c2.1), (c2.1, c1.1)] {
                            if !(at(a, 1.0) && at(a, -1.0)) {
                                continue;
                            }
                            let u = away(a, n);
                            for d_in in [scale(u, -1.0), u] {
                                let d_out = sub(d_in, scale(n, 2.0 * dot(d_in, n)));
                                let sgn = if dot(d_out, b) > 0.0 { 1.0 } else { -1.0 };
                                if !at(b, sgn) {
                                    continue;
                                }
                                let tilt = |d: V3, sgn: f64| tilted(fp, d, sgn, r);
                                let rank = (
                                    usize::from(tilt(d_in, -1.0)) + usize::from(tilt(d_out, 1.0)),
                                    tilt(d_in, 1.0),
                                );
                                if found.is_none_or(|f| rank < f.0) {
                                    found = Some((rank, d_in, d_out));
                                }
                            }
                        }
                    }
                    if let Some((_, d_in, d_out)) = found {
                        best = Some((dist, fp, d_in, d_out, rmax));
                    }
                }
            }
            best.map(|b| (kind, b))
        });
    let Some((kind, (_, fp, d_in, d_out, rmax))) = found else {
        return Ok(None);
    };
    let through = !matches!(kind, Cube::Turn);
    // 口の穴の軸の上の、折れる点に最も近い点（別の立体の口どうしは軸が数 µm ずれ、折れる点を通る軸では穴が同軸にならない）
    let on_port = |a: V3| {
        ports
            .iter()
            .filter(|c| dot(c.1, a).abs() > PARALLEL_COS)
            .map(|c| super::super::add(c.0, scale(c.1, dot(sub(fp, c.0), c.1))))
            .map(|p| (dot(sub(p, fp), sub(p, fp)), p))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(fp, |b| b.1)
    };
    let Some(mut m) = arms(
        geos,
        all,
        k,
        round,
        fp,
        rmax.max(hold / (2.0 * k)),
        (on_port(d_in), d_in),
        (on_port(d_out), d_out),
        round(hold),
        through,
        // 口のそろった別の立体（台とインサート）の軸は少しずれている。折るだけの部品でずれている穴は素子の穴
        through,
    )?
    else {
        return Ok(None);
    };
    let z = super::super::fmt(
        m.frame
            .as_ref()
            .and_then(|f| f.fold.as_ref())
            .map_or(0.0, |f| f.z),
    );
    let angle = super::super::fmt(fold_angle(&m));
    m.note = match kind {
        Cube::Split => format!(
            "measured as a part splitting the light (a cube): the element face is at 45 deg to the through axis and the side port at z {z} mm, light passes straight or folds by {angle} deg"
        ),
        Cube::Turn => format!(
            "measured as a part folding the optical axis by {angle} deg: the element face is at 45 deg to the axes of the two ports, which meet at z {z} mm"
        ),
        Cube::Bare => format!(
            "measured as a part splitting the light (a cube): four ports meet at z {z} mm and the STEP has no element face, light passes straight or folds by {angle} deg"
        ),
    };
    Ok(Some((m, fp, d_out)))
}
