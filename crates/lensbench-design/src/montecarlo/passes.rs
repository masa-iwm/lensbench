//! 何度も通る部品（往復するレンズ・BS）の置き場所が、公差で通る回ごとにずれるか

use super::*;
use lensbench_core::math::{add, col, mtv, norm, scale, sub, V3};

/// 注意に名前を並べる公差の数
const SHOWN: usize = 8;

/// 通る回の間で同じ所にある面とみなす頂点の離れ [mm]
const SAME: f64 = 1e-3;

/// 公差で変わったとみなす、同じ面の頂点の離れの変化 [mm]・向きの変化 [rad]
const APART: f64 = 1e-7;

/// 部品 u の、違う回に通る同じ面の組（公称の系で頂点と法線が重なる）
fn same_faces(s: &System, u: usize) -> Vec<(usize, usize)> {
    let spans = &s.units[u].spans;
    let f = &s.frames().surf;
    let faces = |k: usize| {
        let [a, b] = spans[k];
        (a..=b).filter(|&j| !s.surfaces[j].is_coord_break() && f[j].is_some())
    };
    let mut out = Vec::new();
    for k in 1..spans.len() {
        for j in faces(k) {
            let hit = (0..k)
                .flat_map(faces)
                .find(|&i| gap(s, i, j).is_some_and(|(o, z)| norm(o) < SAME && norm(z) < SAME));
            out.extend(hit.map(|i| (i, j)));
        }
    }
    out
}

/// 面 i から見た面 j の頂点の離れと、法線の向きの違い（裏表は問わない）。面 i の座標で
fn gap(s: &System, i: usize, j: usize) -> Option<(V3, V3)> {
    let f = &s.frames().surf;
    let (a, b) = (f[i]?, f[j]?);
    let z = mtv(&a.r, col(&b.r, 2));
    let side = if z[2] < 0.0 { -1.0 } else { 1.0 };
    Some((
        mtv(&a.r, sub(b.o, a.o)),
        add(scale(z, side), [0.0, 0.0, -1.0]),
    ))
}

/// 実物では 1 つの部品なのに、通る回ごとに違う所へ動く公差の注意（輪になる光路の中の間隔など。間隔の誤差が後ろの面を
/// 全部動かすので、輪を回って戻った 2 回目の部品も動く）
pub fn pass_notes(spec: &McSpec) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut tols: Vec<usize> = Vec::new();
    for (c, s) in spec.problem.configs.iter().enumerate() {
        let faces: Vec<(usize, Vec<(usize, usize)>)> = (0..s.units.len())
            .filter(|&u| s.units[u].spans.len() > 1)
            .map(|u| (u, same_faces(s, u)))
            .filter(|x| !x.1.is_empty())
            .collect();
        if faces.is_empty() {
            continue;
        }
        for (i, t) in spec.tols.iter().enumerate() {
            // 動かす量が形・材料だけの公差も、ソルブで間隔が動くことがあるので飛ばさない
            if t.is_aux() || !t.acts(c) {
                continue;
            }
            let mut d = vec![0.0; spec.tols.len()];
            d[i] = if t.hi != 0.0 { t.hi } else { t.lo };
            // 当てられない公差は試行の誤りとして出る
            let Ok((ch, gl)) = tol_changes(spec, i, s, &d) else {
                continue;
            };
            let Ok(q) = apply_changes(s, &ch, &gl.into_iter().collect::<Vec<_>>()) else {
                continue;
            };
            for (u, pairs) in &faces {
                let apart = pairs.iter().any(|&(a, b)| {
                    let (Some(x), Some(y)) = (gap(s, a, b), gap(&q, a, b)) else {
                        return false;
                    };
                    norm(sub(x.0, y.0)) > APART || norm(sub(x.1, y.1)) > APART
                });
                if apart {
                    if !tols.contains(&i) {
                        tols.push(i);
                    }
                    let name = &s.units[*u].name;
                    if !parts.contains(name) {
                        parts.push(name.clone());
                    }
                }
            }
        }
    }
    if tols.is_empty() {
        return Vec::new();
    }
    tols.sort_unstable();
    let mut names: Vec<&str> = (tols.iter().take(SHOWN))
        .map(|&i| spec.tols[i].label.as_str())
        .collect();
    if tols.len() > SHOWN {
        names.push("…");
    }
    let (n, names, parts) = (tols.len(), names.join(", "), parts.join(", "));
    vec![format!(
        "{n} tolerances move the later pass of {parts} away from the first pass, although it is one part ({names}): the light comes back to it around a ring, and an error of a gap in the ring moves everything after it, so their effect differs from the real system"
    )]
}
