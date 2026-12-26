//! 非順次の追跡の光源: 系の視野ごとの瞳の格子（[`system_source`]）と、平行光の円板（[`disc_source`]、迷光の PST）

use super::*;

/// 無限遠物体の光線の始点（面 1 の頂点を通る、方向に垂直な面の上）を、面 1 より前へ下げる（面 1 の形が始点より
/// 前に出ていても当たるように）。面 1 までの間に機構部品の壁に当たる光線は、その壁の手前まで下げる（それより手前の物は、
/// 順次の追跡と同じく通らない）。有限物体の始点（物点）はそのまま
pub fn back_off(s: &System, spec: ObjSpec, p: V3, k: V3) -> V3 {
    if !matches!(spec, ObjSpec::Dir(_)) {
        return p;
    }
    let j1 = (1..s.surfaces.len())
        .find(|&j| !s.surfaces[j].ignore && !s.surfaces[j].is_coord_break())
        .unwrap_or(1);
    let semi = s.surfaces.get(j1).map_or(0.0, |d| d.semi);
    let k = normalize(k);
    let ax = lensbench_core::math::col(&s.object_frame().r, 2);
    let c = dot(k, ax).abs().max(0.1);
    let l = 2.0 * (semi + 1.0) / c;
    let l = l.max(wall_ahead(s, p, k).unwrap_or(0.0));
    [p[0] - k[0] * l, p[1] - k[1] * l, p[2] - k[2] * l]
}

/// 点 p を通る向き k の平行光が、無限遠から来て最初に機構部品の壁に当たる所の手前（p から光の来る向きへの距離）
fn wall_ahead(s: &System, p: V3, k: V3) -> Option<f64> {
    use lensbench_core::math::sub;
    let parts = &s.mechanics;
    let frames = lensbench_core::mech::frames(s, parts).ok()?;
    let lead = lensbench_core::mech::Lead::new(s, parts.iter().zip(&frames));
    let a = lead.start(p, k, p);
    let c = lensbench_core::mech::clip_point(&[(0, a), (1, p)], parts, &frames, &[])?;
    Some(dot(sub(p, c.point), k) + WALL_GAP)
}

/// 光源の始点と壁の間に空ける長さ [mm]
const WALL_GAP: f64 = 1e-3;

/// 光線ごとの瞳の重み（視野の番号と、正規化瞳の x・y の並びから。相対値）
pub type PupilWeights<'a> = dyn Fn(usize, &[f64], &[f64]) -> Vec<f64> + 'a;

/// 系 s の視野ごとに、瞳の格子（一辺 grid 本、円の中）の光線を光源にする。全パワー power [W] を、視野には光線の数に
/// 比例して、視野の中では瞳の重み weight に比例して分ける。重み 0 の光線は除く。
/// polarization が None なら偏光なし（1 本を直交する 2 本に）、あれば物体の座標系の (Ex, Ey)。エイミングで解けない
/// 光線は除く
pub fn system_source(
    s: &System,
    fields: &[usize],
    grid: usize,
    w: usize,
    power: f64,
    polarization: Option<[C64; 2]>,
    weight: &PupilWeights,
) -> Result<Vec<StartRay>> {
    if !(power.is_finite() && power > 0.0) {
        invalid!("nsc: source power {power} W (must be positive)");
    }
    if grid < 1 {
        invalid!("nsc: pupil grid {grid} (1 or more)");
    }
    let (px, py) = if grid == 1 {
        (vec![0.0], vec![0.0])
    } else {
        lensbench_core::opd::pupil_grid(grid)
    };
    // 始点・方向・パワーの重み（視野ごとに平均 1）
    let mut rays: Vec<(V3, V3, f64)> = Vec::new();
    for &f in fields {
        if f >= s.fields.len() {
            invalid!("no field {} (1 to {})", f + 1, s.fields.len());
        }
        let (hx, hy) = s.field_sel_norm(FieldSel::Index(f), w)?;
        let spec: ObjSpec = s.object_spec(hx, hy)?;
        let first = rays.len();
        for ((x, y), c) in px.iter().zip(&py).zip(weight(f, &px, &py)) {
            if let Some(v) = s.aim_pupil(spec, [*x, *y], w) {
                let (p, k) = s.pupil_ray(spec, v);
                rays.push((back_off(s, spec, p, k), k, c));
            }
        }
        let of_field = &mut rays[first..];
        if of_field.is_empty() {
            continue;
        }
        let sum: f64 = of_field.iter().map(|r| r.2).sum();
        if !(sum > 0.0 && sum.is_finite()) {
            invalid!("the source puts no power on the pupil rays");
        }
        let mean = of_field.len() as f64 / sum;
        for r in of_field {
            r.2 *= mean;
        }
    }
    if rays.is_empty() {
        invalid!("nsc: no source ray can be aimed");
    }
    let r = s.object_frame().r;
    let each = power / rays.len() as f64;
    Ok(rays
        .into_iter()
        .filter(|r| r.2 > 0.0)
        .flat_map(|(p, k, w)| match polarization {
            Some(j) => vec![StartRay::polarized(p, k, j, &r, each * w)],
            None => StartRay::unpolarized(p, k, &r, each * w).to_vec(),
        })
        .collect())
}

/// 平行光の光源（迷光の PST）: 方向 k（大域）に垂直で、点 c を通る直線を中心にした半径 radius の円板の上の格子
/// （一辺 grid 本、円の中）の光線。始点は場面 sc の全部の物より手前（c から −k の向きへ場面の大きさの分）。
/// 全パワー power [W] を光線に等しく分け、polarization が None なら偏光なし（1 本を直交する 2 本に）、あれば
/// 座標系 r の (Ex, Ey)
#[allow(clippy::too_many_arguments)]
pub fn disc_source(
    sc: &Scene,
    c: V3,
    k: V3,
    radius: f64,
    grid: usize,
    power: f64,
    polarization: Option<[C64; 2]>,
    r: &[[f64; 3]; 3],
) -> Result<Vec<StartRay>> {
    if !(power.is_finite() && power > 0.0) {
        invalid!("nsc: source power {power} W (must be positive)");
    }
    if !(radius.is_finite() && radius > 0.0) {
        invalid!("nsc: source radius {radius} mm (must be positive)");
    }
    if grid < 1 {
        invalid!("nsc: source grid {grid} (1 or more)");
    }
    let k = normalize(k);
    // 場面の大きさ: c から各面の原点までの距離＋面の大きさ
    let far = sc
        .faces
        .iter()
        .map(|f| {
            let d = norm(lensbench_core::math::sub(f.frame.o, c));
            d + f.shape.reach()
        })
        .fold(0.0, f64::max);
    let back = far + radius + 1.0;
    let (u, v) = basis(k);
    let mut pts = Vec::new();
    if grid == 1 {
        pts.push((0.0, 0.0));
    } else {
        let h = 2.0 / (grid - 1) as f64;
        for i in 0..grid {
            for j in 0..grid {
                let (x, y) = (-1.0 + i as f64 * h, -1.0 + j as f64 * h);
                if x * x + y * y <= 1.0 + 1e-12 {
                    pts.push((x * radius, y * radius));
                }
            }
        }
    }
    let each = power / pts.len() as f64;
    Ok(pts
        .into_iter()
        .flat_map(|(x, y)| {
            let p = [0, 1, 2].map(|i| c[i] + x * u[i] + y * v[i] - back * k[i]);
            match polarization {
                Some(j) => vec![StartRay::polarized(p, k, j, r, each)],
                None => StartRay::unpolarized(p, k, r, each).to_vec(),
            }
        })
        .collect())
}
