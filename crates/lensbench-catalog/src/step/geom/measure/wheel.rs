//! フィルタホイールの穴を、ハウジングの窓へ回して重ねる（[`super::measure`]）。
//!
//! ホイールとハウジングの組立の STEP は、ホイールをどの角度で描くかが決まっておらず、ホイールの穴がハウジングの
//! 窓（光の通る穴）の軸に来ていないことが多い（Thorlabs FW102C は 0.3°、FW2B は 7°ずれている）。その STEP を
//! そのまま測ると、窓の軸ではホイールの板が光軸をふさぎ、ホイールの穴の軸ではハウジングがふさぐ。
//! ここでは、回転の軸（最大の円の軸）のまわりに等間隔に並ぶ、保持径の手がかりに合う穴を 3 つ以上持つ立体を
//! ホイールとし、ほかの立体の、同じ半径にある平行な窓へ、いちばん近いホイールの穴を重ねるようにホイール（と、
//! ホイールの厚みと半径の内に収まる止め輪などの立体）を動かす。測るのは窓の軸で、穴の数は注記に書く
//! （穴の並び・どの穴を光軸に置くかは持たない）
use super::{hold_fits, measure_on, Ctx, HOLD_BELOW_MM, PARALLEL_COS, SAME_REL};
use crate::step::geom::{add, dot, fmt, scale, sub, unit, Geo, Measure, Res, Rigid, V3};

/// ホイールの穴の角の間隔がそろっているとみなす差 [度]
const EVEN_DEG: f64 = 0.5;
/// 窓をホイールの穴と同じ半径とみなす差 [mm]（FW2B は 0.16 mm 違う）
const SAME_RHO_MM: f64 = HOLD_BELOW_MM;
/// ホイールとみなす穴の数の下限
const MIN_HOLES: usize = 3;

/// 回転の軸のまわりの位置（軸からの距離・角 [ラジアン]）
#[derive(Debug, Clone, Copy)]
struct Polar {
    rho: f64,
    th: f64,
}

/// ホイールの穴を窓へ重ねた形
struct Turned {
    /// 動かした立体の並び（[`super::measure_on`] に渡す）と全体
    geos: Vec<Geo>,
    all: Geo,
    /// 立体ごとの動かした変換（[`Measure::moves`]）
    moves: Vec<Option<Rigid>>,
    /// 窓の軸の点と向き（回転の軸と同じ向き）
    c: V3,
    a: V3,
    /// ホイールの数と、1 つのホイールの穴の数
    wheels: usize,
    holes: usize,
    /// ホイールを回した角の絶対値の最大 [度]
    turn_deg: f64,
}

/// 立体 `g` の、回転の軸に平行で保持径 `h` に合う穴の位置（同じ軸は 1 つ）
fn holes_of(cx: &Ctx, g: &Geo, keep: &dyn Fn(f64) -> bool, e: (V3, V3)) -> Vec<Polar> {
    let mut out: Vec<Polar> = Vec::new();
    for c in g.cyls.iter().filter(|c| c.inward && keep(2.0 * c.r * cx.k)) {
        let Some(a) = unit(c.axis) else { continue };
        if dot(a, cx.axis).abs() <= PARALLEL_COS {
            continue;
        }
        let d = sub(c.c, cx.o);
        let (x, y) = (dot(d, e.0), dot(d, e.1));
        let p = Polar {
            rho: x.hypot(y),
            th: y.atan2(x),
        };
        // 回転の軸の上の穴（ハブ）は窓でもホイールの穴でもない
        if p.rho <= SAME_REL * cx.rmax {
            continue;
        }
        let same = |q: &Polar| {
            let (dx, dy) = (
                p.rho * p.th.cos() - q.rho * q.th.cos(),
                p.rho * p.th.sin() - q.rho * q.th.sin(),
            );
            dx.hypot(dy) <= SAME_REL * cx.rmax
        };
        if !out.iter().any(same) {
            out.push(p);
        }
    }
    out.sort_by(|p, q| p.th.total_cmp(&q.th));
    out
}

/// 穴の並びがホイール（同じ半径に等間隔の `MIN_HOLES` 個以上）なら、その半径
fn wheel_rho(cx: &Ctx, hs: &[Polar]) -> Option<f64> {
    let n = hs.len();
    if n < MIN_HOLES {
        return None;
    }
    let rho = hs.iter().map(|p| p.rho).sum::<f64>() / n as f64;
    if hs.iter().any(|p| (p.rho - rho).abs() * cx.k > SAME_RHO_MM) {
        return None;
    }
    let step = std::f64::consts::TAU / n as f64;
    let even = (0..n).all(|i| {
        let next = if i + 1 < n {
            hs[i + 1].th
        } else {
            hs[0].th + std::f64::consts::TAU
        };
        ((next - hs[i].th) - step).abs().to_degrees() <= EVEN_DEG
    });
    even.then_some(rho)
}

/// -π〜π に寄せた角
fn wrap(x: f64) -> f64 {
    let t = std::f64::consts::TAU;
    let y = (x + std::f64::consts::PI).rem_euclid(t) - std::f64::consts::PI;
    if y <= -std::f64::consts::PI {
        y + t
    } else {
        y
    }
}

/// 回転の軸（点 `o`・向き `a`）のまわりに `th` 回してから `shift` だけ動かす剛体の変換
fn turn(o: V3, a: V3, th: f64, shift: V3) -> Rigid {
    // Rodrigues の式: R = cos θ I + sin θ [a]× + (1 − cos θ) a aᵀ
    let (s, c) = th.sin_cos();
    let ax = [[0.0, -a[2], a[1]], [a[2], 0.0, -a[0]], [-a[1], a[0], 0.0]];
    let mut r = [[0.0; 3]; 3];
    for (i, row) in r.iter_mut().enumerate() {
        for (j, x) in row.iter_mut().enumerate() {
            let id = if i == j { 1.0 } else { 0.0 };
            *x = c * id + s * ax[i][j] + (1.0 - c) * a[i] * a[j];
        }
    }
    let m = Rigid { r, t: [0.0; 3] };
    Rigid {
        r,
        t: add(sub(o, m.rot(o)), shift),
    }
}

/// 立体の頂点の回転の軸に沿った範囲と、軸からの距離の最大
fn extent(cx: &Ctx, g: &Geo) -> Option<([f64; 2], f64)> {
    if g.verts.is_empty() {
        return None;
    }
    let mut z = [f64::INFINITY, f64::NEG_INFINITY];
    let mut r: f64 = 0.0;
    for p in &g.verts {
        let q = cx.z_of(*p);
        z = [z[0].min(q), z[1].max(q)];
        r = r.max(cx.rho(*p));
    }
    Some((z, r))
}

/// ホイールの穴を窓へ重ねる。ホイール・窓が無ければ None
fn turn_wheels(cx: &Ctx, geos: &[Geo], h: f64) -> Option<Turned> {
    let (e1, e2) = cx.plane_axes();
    let fits = |d: f64| hold_fits(d, h);
    // ホイール: 立体の番号・穴・半径
    let wheels: Vec<(usize, Vec<Polar>, f64)> = geos
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            let hs = holes_of(cx, g, &fits, (e1, e2));
            wheel_rho(cx, &hs).map(|r| (i, hs, r))
        })
        .collect();
    if wheels.is_empty() {
        return None;
    }
    // ホイールの厚みと半径の内に収まる立体（穴の止め輪・ハブ）はホイールと動く
    let ext: Vec<Option<([f64; 2], f64)>> = geos.iter().map(|g| extent(cx, g)).collect();
    let tol = cx.eps.max(SAME_REL * cx.rmax);
    let rider_of = |j: usize| {
        let (z, r) = ext[j]?;
        wheels.iter().position(|(i, _, _)| {
            ext[*i]
                .is_some_and(|(wz, wr)| z[0] >= wz[0] - tol && z[1] <= wz[1] + tol && r <= wr + tol)
        })
    };
    let is_wheel = |j: usize| wheels.iter().any(|(i, _, _)| *i == j);
    // 窓: ホイールでも、ホイールと動く立体でもない立体の、ホイールの穴と同じ半径の平行な穴（素子より細くない）
    let wide = |d: f64| d >= h - HOLD_BELOW_MM;
    let mut best: Option<(f64, Polar)> = None;
    for (j, g) in geos.iter().enumerate() {
        if is_wheel(j) || rider_of(j).is_some() {
            continue;
        }
        for w in holes_of(cx, g, &wide, (e1, e2)) {
            for (_, hs, rho) in &wheels {
                if (w.rho - rho).abs() * cx.k > SAME_RHO_MM {
                    continue;
                }
                let d = hs
                    .iter()
                    .map(|p| wrap(w.th - p.th).abs())
                    .fold(f64::INFINITY, f64::min);
                // いちばん近い穴の窓。同じなら角の小さい方（立体の順によらない）
                let better = best.is_none_or(|(d0, w0)| {
                    d < d0 - 1e-9 || ((d - d0).abs() <= 1e-9 && w.th < w0.th)
                });
                if better {
                    best = Some((d, w));
                }
            }
        }
    }
    let (_, w) = best?;
    let u = add(scale(e1, w.th.cos()), scale(e2, w.th.sin()));
    // 窓と同じ半径のホイールを、いちばん近い穴が窓に重なるように回し、半径の差だけ動かす
    let mut moves: Vec<Option<Rigid>> = vec![None; geos.len()];
    let mut turn_deg: f64 = 0.0;
    let mut holes = 0;
    let mut n = 0;
    for (k, (i, hs, rho)) in wheels.iter().enumerate() {
        if (w.rho - rho).abs() * cx.k > SAME_RHO_MM {
            continue;
        }
        let p = hs
            .iter()
            .min_by(|p, q| wrap(w.th - p.th).abs().total_cmp(&wrap(w.th - q.th).abs()))?;
        let th = wrap(w.th - p.th);
        turn_deg = turn_deg.max(th.to_degrees().abs());
        holes = holes.max(hs.len());
        n += 1;
        let m = turn(cx.o, cx.axis, th, scale(u, w.rho - rho));
        moves[*i] = Some(m);
        for (j, mv) in moves.iter_mut().enumerate() {
            if !is_wheel(j) && rider_of(j) == Some(k) {
                *mv = Some(m);
            }
        }
    }
    let geos: Vec<Geo> = geos
        .iter()
        .zip(&moves)
        .map(|(g, m)| m.as_ref().map_or_else(|| g.clone(), |m| g.moved(m)))
        .collect();
    let mut all = Geo::default();
    for x in &geos {
        all.circles.extend(x.circles.iter().copied());
        all.arcs.extend(x.arcs.iter().copied());
        all.verts.extend(x.verts.iter().copied());
    }
    let c = add(cx.o, scale(u, w.rho));
    Some(Turned {
        geos,
        all,
        moves,
        c,
        a: cx.axis,
        wheels: n,
        holes,
        turn_deg,
    })
}

/// ホイールの穴を窓へ重ねて（[`turn_wheels`]）窓の軸で測った値。保持径の手がかり `h` に合う穴が無ければ None
pub(super) fn measure_turned(
    cx: &Ctx,
    geos: &[Geo],
    h: f64,
    fits: &dyn Fn(&Measure) -> bool,
) -> Res<Option<Measure>> {
    let Some(t) = turn_wheels(cx, geos, h) else {
        return Ok(None);
    };
    let mut m = measure_on(
        &Ctx {
            o: t.c,
            axis: t.a,
            ..*cx
        },
        &t.geos,
        &t.all,
    )?;
    if !fits(&m) {
        return Ok(None);
    }
    // 座が読めなかったときだけ（`measure_on` の注記で見分ける。座の値の 0 では、読んだ座と区別しない）
    const MOUNT_END: &str = "the seat is the mount end (not known from the STEP)";
    if m.note.contains(MOUNT_END) && m.frame.as_mut().is_some_and(lip_seat) {
        m.note = m
            .note
            .replace(MOUNT_END, "the seat is the lip of the wheel hole");
    }
    let say = format!(
        "the optical axis is the bore of the housing, with {} wheel(s) of {} holes fitting the element turned by up to {}° about the axis of the largest circle so that a hole lies on it",
        t.wheels,
        t.holes,
        fmt((t.turn_deg * 100.0).round() / 100.0)
    );
    m.note = if m.note.is_empty() {
        say
    } else {
        format!("{}. {say}", m.note)
    };
    m.moves = t.moves;
    Ok(Some(m))
}

/// 座の読めなかった（枠の端の）窓の軸の枠で、座をホイールの穴の縁にする。縁は、枠の端でない、保持する素子より細い
/// 最初の穴で、その奥の穴に素子が入れば素子の前面をその縁の奥の面に（ホイールだけの STEP と同じ向き）、手前の穴に
/// 入れば素子の後ろの面を縁の手前の面に当てる。縁にした（座を変えた）ら true
fn lip_seat(f: &mut lensbench_project::MechSpec) -> bool {
    let Some(h) = f.holds.as_mut() else {
        return false;
    };
    let b = &f.bores;
    let Some(i) = (1..b.len()).find(|&i| b[i].diameter < h.diameter - 1e-6) else {
        return false;
    };
    let fits = |j: usize| b.get(j).is_some_and(|x| hold_fits(x.diameter, h.diameter));
    if fits(i + 1) {
        h.seat_z = b[i].z1;
    } else if fits(i - 1) {
        (h.seat_z, h.seat_back) = (b[i].z0, true);
    } else {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_rotates_about_the_axis() {
        let o = [1.0, 2.0, 0.0];
        let m = turn(o, [0.0, 0.0, 1.0], std::f64::consts::FRAC_PI_2, [0.0; 3]);
        let p = m.apply([2.0, 2.0, 5.0]);
        assert!(
            (p[0] - 1.0).abs() < 1e-12 && (p[1] - 3.0).abs() < 1e-12 && (p[2] - 5.0).abs() < 1e-12,
            "{p:?}"
        );
        let m = turn(
            [0.0; 3],
            [1.0, 0.0, 0.0],
            std::f64::consts::FRAC_PI_2,
            [0.0; 3],
        );
        let p = m.apply([0.0, 1.0, 0.0]);
        assert!(
            p[0].abs() < 1e-12 && p[1].abs() < 1e-12 && (p[2] - 1.0).abs() < 1e-12,
            "{p:?}"
        );
    }

    /// 穴の内壁の円柱（中心 (x, y)・半径 r・z の範囲、向きは z）
    fn bore(x: f64, y: f64, r: f64, z: [f64; 2]) -> crate::step::geom::CylFace {
        crate::step::geom::CylFace {
            c: [x, y, z[0]],
            axis: [0.0, 0.0, 1.0],
            r,
            inward: true,
            pts: vec![[x + r, y, z[0]], [x + r, y, z[1]]],
            whole: false,
            turns: Vec::new(),
            spline: false,
        }
    }

    /// z の範囲 `z`・半径 `r` の立体の頂点（軸のまわりの 4 点を両端に）
    fn box_verts(r: f64, z: [f64; 2]) -> Vec<V3> {
        z.iter()
            .flat_map(|&z| [[r, 0.0, z], [-r, 0.0, z], [0.0, r, z], [0.0, -r, z]])
            .collect()
    }

    fn cx() -> Ctx {
        Ctx {
            o: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            rmax: 50.0,
            k: 1.0,
            round: |x| x,
            eps: 5e-5,
            hold: Some(25.4),
            inner_fit: false,
            slack: false,
        }
    }

    /// 6 つの穴のホイールを 7° 回して描いた STEP: ハウジングの窓（-90°）に、いちばん近い穴（-97°）が重なるように回す。
    /// 窓と同じ半径でないホイール・回転の軸のハブの穴は使わない
    #[test]
    fn the_nearest_hole_is_turned_onto_the_window() {
        let (rho, r) = (30.0, 13.0);
        let at = |deg: f64| {
            let t = deg.to_radians();
            (rho * t.cos(), rho * t.sin())
        };
        let mut wheel = Geo {
            verts: box_verts(45.0, [-5.0, 5.0]),
            ..Geo::default()
        };
        for i in 0..6 {
            let (x, y) = at(-97.0 + 60.0 * f64::from(i));
            wheel.cyls.push(bore(x, y, r, [-5.0, 5.0]));
        }
        wheel.cyls.push(bore(0.0, 0.0, 3.0, [-5.0, 5.0]));
        let (wx, wy) = at(-90.0);
        let housing = Geo {
            verts: box_verts(60.0, [-10.0, 10.0]),
            cyls: vec![
                bore(wx, wy, 13.1, [-10.0, -6.0]),
                bore(wx, wy, 13.1, [6.0, 10.0]),
            ],
            ..Geo::default()
        };
        // ホイールの穴の止め輪（ホイールと動く）
        let (rx, ry) = at(-97.0);
        let ring = Geo {
            verts: vec![[rx + 12.0, ry, -5.0], [rx - 12.0, ry, -4.0]],
            cyls: vec![bore(rx, ry, 11.0, [-5.0, -4.0])],
            ..Geo::default()
        };
        let t = turn_wheels(&cx(), &[housing, wheel, ring], 25.4).expect("wheel");
        assert_eq!((t.wheels, t.holes), (1, 6));
        assert!((t.turn_deg - 7.0).abs() < 1e-9, "{}", t.turn_deg);
        assert!(
            (t.c[0] - wx).abs() < 1e-9 && (t.c[1] - wy).abs() < 1e-9,
            "{:?}",
            t.c
        );
        // 回したホイールと止め輪の穴が窓の軸に来る
        for g in &t.geos[1..] {
            let c = g.cyls[0].c;
            assert!(
                (c[0] - wx).abs() < 1e-9 && (c[1] - wy).abs() < 1e-9,
                "{c:?}"
            );
        }
        // ハウジングは動かない
        assert!((t.geos[0].cyls[0].c[1] - wy).abs() < 1e-12);
    }

    /// 窓の無い（ホイールだけの）STEP と、穴の間隔がそろわない穴の並びはホイールにしない
    #[test]
    fn no_window_or_uneven_holes_is_not_a_wheel() {
        let holes = |degs: &[f64]| Geo {
            verts: box_verts(45.0, [-5.0, 5.0]),
            cyls: degs
                .iter()
                .map(|d| {
                    let t = d.to_radians();
                    bore(30.0 * t.cos(), 30.0 * t.sin(), 13.0, [-5.0, 5.0])
                })
                .collect(),
            ..Geo::default()
        };
        assert!(turn_wheels(&cx(), &[holes(&[0.0, 120.0, 240.0])], 25.4).is_none());
        let window = Geo {
            verts: box_verts(60.0, [-10.0, 10.0]),
            cyls: vec![bore(30.0, 0.0, 13.0, [6.0, 10.0])],
            ..Geo::default()
        };
        assert!(turn_wheels(&cx(), &[window, holes(&[0.0, 90.0, 240.0])], 25.4).is_none());
    }

    #[test]
    fn wrap_is_within_pi() {
        assert!(
            (wrap(3.0 * std::f64::consts::PI / 2.0) + std::f64::consts::FRAC_PI_2).abs() < 1e-12
        );
        assert!((wrap(-0.1) + 0.1).abs() < 1e-12);
    }
}
