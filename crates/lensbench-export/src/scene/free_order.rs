//! 直交する平面鏡の組を通る光線を、光線ごとに本当に当たる順で描き直す

use lensbench_core::math::*;
use lensbench_core::System;

/// 直交する平面鏡の組（[`lensbench_core::Prescription::mirror_sets`]）を通る光線 i の点を、本当に当たる順で描き直す。
/// 順次の追跡は決まった順で面の延長の上を通る（出る光線は順によらない）。組の前の光の通る面の点（鏡が囲む領域の中）から、
/// 鏡が囲む凸な領域の中を、いちばん近い鏡の面に当てて反射させて進む。戻り: 面の番号ごとの描く点（組の鏡は描き直した
/// 点、組の前後の光の通る面の間の座標ブレークは None で描かない）。描き直せない光線（前後の点が無い・領域を外れる・
/// 出る光線が追跡と合わない）の組は入れない
pub fn free_points(
    s: &System,
    rec: &[lensbench_core::system::rays::RecSurf],
    i: usize,
) -> std::collections::HashMap<usize, Option<V3>> {
    let mut out = std::collections::HashMap::new();
    let at = |j: usize| {
        rec.iter()
            .find(|r| r.surf == j)
            .map(|r| r.p[i])
            .filter(|p| p.iter().all(|v| v.is_finite()))
    };
    let real = |j: usize| !s.surfaces[j].is_coord_break();
    let fr = &s.frames().surf;
    for set in &s.mirror_sets {
        let (Some(&j1), Some(&jk)) = (set.first(), set.last()) else {
            continue;
        };
        // 組の前と後の光の通る面と、組の最初・最後の鏡の点
        let Some(jp) = (0..j1).rev().find(|&j| real(j) && at(j).is_some()) else {
            continue;
        };
        let Some(jn) = (jk + 1..s.surfaces.len()).find(|&j| real(j)) else {
            continue;
        };
        let (Some(q0), Some(q1), Some(qk), Some(qn)) = (at(jp), at(j1), at(jk), at(jn)) else {
            continue;
        };
        // 鏡の面（点と外向きの法線。外は組の前の点の反対側）
        let Some(planes) = set
            .iter()
            .map(|&j| {
                let f = fr.get(j).copied().flatten()?;
                let n = col(&f.r, 2);
                let sign = if dot(n, sub(q0, f.o)) > 0.0 {
                    -1.0
                } else {
                    1.0
                };
                Some((f.o, scale(n, sign)))
            })
            .collect::<Option<Vec<(V3, V3)>>>()
        else {
            continue;
        };
        let size = norm(sub(q1, q0)) + norm(sub(qn, qk)) + norm(sub(qk, q1));
        let eps = 1e-9 * (1.0 + size);
        let (mut p, mut d) = (q0, normalize(sub(q1, q0)));
        // 領域へ入る所（入る向きの面の交点の最も遠い所）。そこから先で最初に出ようとする面に当てる
        let mut from = planes
            .iter()
            .filter(|(_, n)| dot(d, *n) < 0.0)
            .map(|(o, n)| dot(*n, sub(*o, p)) / dot(d, *n))
            .fold(0.0f64, f64::max);
        let mut last = None;
        let mut hits = Vec::new();
        for _ in 0..set.len() {
            let best = planes
                .iter()
                .enumerate()
                .filter(|&(k, (_, n))| Some(k) != last && dot(d, *n) > 0.0)
                .map(|(k, (o, n))| (k, dot(*n, sub(*o, p)) / dot(d, *n)))
                // 稜・頂点に当たる光線は、次の面にも同じ点で当たる（t = 0）
                .filter(|&(_, t)| t > from - eps)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((k, t)) = best else {
                break;
            };
            let n = planes[k].1;
            p = add(p, scale(d, t));
            d = sub(d, scale(n, 2.0 * dot(d, n)));
            from = 0.0;
            last = Some(k);
            hits.push(p);
        }
        // 出る光線が追跡の次の面の点を通る
        let w = sub(qn, p);
        if hits.len() != set.len()
            || norm(sub(w, scale(d, dot(w, d)))) > 1e-6 * (1.0 + size)
            || dot(w, d) < 0.0
        {
            continue;
        }
        for j in (jp + 1..jn).filter(|&j| !real(j)) {
            out.insert(j, None);
        }
        out.extend(set.iter().copied().zip(hits.into_iter().map(Some)));
    }
    out
}
