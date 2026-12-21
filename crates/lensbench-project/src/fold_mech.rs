//! 光軸を折る機構部品（[`crate::FoldSpec`]）を、保持する素子に入る光軸と出る光軸に沿わせて置く

use lensbench_core::math::{
    add, cross, dot, mm, mv, norm, scale, sub, transpose, xyz_angles, M3, V3,
};
use lensbench_core::mech::MechPart;
use lensbench_core::System;

/// 裏返して置く部品（`reversed`）の寸法。光軸を折る部品は、置くときに口を入れ替える（[`parts`]）のでそのまま
pub(crate) fn oriented(spec: crate::MechSpec, reversed: bool) -> crate::MechSpec {
    if reversed && spec.fold.is_none() {
        spec.flipped()
    } else {
        spec
    }
}

/// 光軸を折る部品は前の部品につなげない（`after`）
pub(crate) fn no_after(spec: &crate::MechSpec, tag: &str) -> lensbench_core::Result<()> {
    if spec.fold.is_some() {
        return Err(format!(
            "{tag}: a folding part is placed by seat on the held element (after can't be used)"
        )
        .into());
    }
    Ok(())
}

/// 光軸を折る部品 `spec`（[`crate::MechSpec::fold`]）を置いた、入る側と出る側の部品とその寸法。保持するブロックが系に無ければ
/// 注意を足して None
pub(crate) fn parts(
    s: &System,
    m: &crate::MechPlacement,
    spec: &crate::MechSpec,
    name: &str,
    tag: &str,
    map: &[crate::expand::SurfOrigin],
    warn: &mut Vec<String>,
) -> lensbench_core::Result<Option<[(MechPart, crate::MechSpec); 2]>> {
    // reversed は出る側の口から入る（光の向きの逆に使う）
    let swapped;
    let spec = if m.reversed {
        swapped = spec.fold_swapped();
        &swapped
    } else {
        spec
    };
    let (Some(fold), Some(exit)) = (spec.fold.as_ref(), spec.fold_exit()) else {
        return Err(format!("{tag}: not a folding part").into());
    };
    if !m.seat || m.gap.is_some() || m.at.is_some() || m.on.is_some() {
        return Err(format!(
            "{tag}: a folding part is placed by seat on the held element (on, at and gap can't be used)"
        )
        .into());
    }
    let Some(b) = m.holds.first() else {
        return Err(format!("{tag}: seat needs holds (the held element)").into());
    };
    let Some(x) = crate::expand::fwd_run(map, b) else {
        warn.push(format!("{tag}: no block {b}, not placed"));
        return Ok(None);
    };
    let [main, ex] = place(s, x, fold, m.offset, m.tilt).map_err(|e| format!("{tag}: {e}"))?;
    if let Some(d) = main.3 {
        warn.push(format!(
            "{tag}: the optical axis folds by {d:.1} deg at {b}, but {name} folds by {} deg",
            fold.angle
        ));
    }
    let exit_name = format!("{name} exit");
    // 保持する素子の面（当たりの確かめで、斜めの素子を壁と比べない）
    let held: Vec<usize> = (x[0]..=x[1])
        .filter(|&j| j < s.surfaces.len() && !s.surfaces[j].is_coord_break())
        .collect();
    let mut a = spec.part(name, main.0, main.1, main.2);
    let mut e = exit.part(&exit_name, ex.0, ex.1, ex.2);
    a.holds = held.clone();
    e.holds = held;
    a.fold_with = exit_name;
    e.fold_with = name.to_string();
    Ok(Some([(a, spec.clone()), (e, exit)]))
}

/// 置いた部品の (面, ずれ, 傾き, 系の折る角が品と違えばその角 [deg])
pub(crate) type Placed = (usize, [f64; 3], [f64; 3], Option<f64>);

/// 品と系の折る角の差の許容 [deg]
const ANGLE_TOL: f64 = 0.5;

/// 面 `run`（保持するブロックの往路の面の範囲）に入る光軸と出る光軸から、入る側の部品（z = `fold.z` が折れる点）と
/// 出る側の部品（z 0 が折れる点）の置き方。2 つの部品は保持するブロックの最初の面の局所座標に置く。`offset`・`tilt` は
/// 入る側の部品の座標でのずれ・傾きで、出る側も同じだけ動かす
pub(crate) fn place(
    s: &System,
    run: [usize; 2],
    fold: &crate::FoldSpec,
    offset: [f64; 3],
    tilt: [f64; 3],
) -> lensbench_core::Result<[Placed; 2]> {
    let fr = s.frames();
    let real: Vec<usize> = (run[0]..=run[1].min(s.surfaces.len().saturating_sub(1)))
        .filter(|&j| !s.surfaces[j].is_coord_break())
        .filter(|&j| fr.surf.get(j).copied().flatten().is_some())
        .collect();
    let (Some(&first), Some(&last)) = (real.first(), real.last()) else {
        return Err("the held element has no surface".into());
    };
    let o = |j: usize| fr.surf[j].map(|f| f.o);
    let p_in = o(first).expect("filtered");
    let p_out = o(last).expect("filtered");
    // 面 k の後ろの光軸の向き: 厚さの符号 × 面の局所の z（横の偏心の座標ブレークに依らない）。厚さ 0・座標の無い面は None。
    // 後ろにチルトを持つ面（`after`）は、局所の z が後ろの座標系と違うので次の面の頂点への向き
    let dir_after = |k: usize| -> Option<V3> {
        let d = &s.surfaces[k];
        let f = fr.surf.get(k).copied().flatten()?;
        if d.t == 0.0 || !d.t.is_finite() {
            return None;
        }
        if !d.is_coord_break() && !matches!(d.after, lensbench_core::surface::After::None) {
            let q = (k + 1..s.surfaces.len()).find_map(o)?;
            let v = sub(q, f.o);
            return (norm(v) > 1e-9).then(|| unit(v));
        }
        let z = [f.r[0][2], f.r[1][2], f.r[2][2]];
        Some(scale(z, d.t.signum()))
    };
    // 入る光軸: 前の面の後ろの向き。無ければ物体空間の軸
    let d_in = (0..first).rev().find_map(dir_after).unwrap_or([
        fr.obj.r[0][2],
        fr.obj.r[1][2],
        fr.obj.r[2][2],
    ]);
    // 出る光軸: 保持するブロックの最後の面から後ろの向き
    let d_out = (last..s.surfaces.len())
        .find_map(dir_after)
        .ok_or("no surface after the held element (the exit axis is not known)")?;
    let c = dot(d_in, d_out).clamp(-1.0, 1.0);
    let angle = c.acos().to_degrees();
    // 折れる点: 2 本の軸の最も近い点の中点（ミラーは頂点、直角プリズムは斜面の中心）
    let w = sub(p_in, p_out);
    let den = 1.0 - c * c;
    let f = if den < 1e-12 {
        p_in
    } else {
        let (d, e) = (dot(d_in, w), dot(d_out, w));
        let t_in = (c * e - d) / den;
        let t_out = (e - c * d) / den;
        scale(
            add(
                add(p_in, scale(d_in, t_in)),
                add(p_out, scale(d_out, t_out)),
            ),
            0.5,
        )
    };
    // 軸: 入る側の y は出る光軸の向き（入る光軸に直交する成分）、x は両方に共通（折る面の法線）
    let y_in = {
        let v = sub(d_out, scale(d_in, c));
        if norm(v) < 1e-9 {
            any_perp(d_in)
        } else {
            unit(v)
        }
    };
    let x = cross(y_in, d_in);
    let r_in = cols(x, y_in, d_in);
    let r_out = cols(x, cross(d_out, x), d_out);
    // 入る側の部品の座標でのずれ・傾き（入る側の部品の座標のまま、出る側も同じに動かす）
    let r_m = mm(
        &mm(
            &lensbench_core::math::rot(0, tilt[0]),
            &lensbench_core::math::rot(1, tilt[1]),
        ),
        &lensbench_core::math::rot(2, tilt[2]),
    );
    let o_in = add(f, mv(&r_in, sub(offset, [0.0, 0.0, fold.z])));
    let rin_g = mm(&r_in, &r_m);
    // 出る側: 入る側の部品の座標での折れる点まわりに同じ傾きで回す
    let f_g = add(o_in, mv(&rin_g, [0.0, 0.0, fold.z]));
    let rout_g = mm(&rin_g, &mm(&transpose(&r_in), &r_out));
    let local = |og: V3, rg: M3| -> ([f64; 3], [f64; 3]) {
        let sf = fr.surf[first].expect("filtered");
        let ft = transpose(&sf.r);
        let off = mv(&ft, sub(og, sf.o));
        let t = xyz_angles(&mm(&ft, &rg)).map(|a| if a.abs() < 1e-12 { 0.0 } else { a });
        (off, t)
    };
    let (off_in, t_in) = local(o_in, rin_g);
    let (off_out, t_out) = local(f_g, rout_g);
    let diff = ((angle - fold.angle).abs() > ANGLE_TOL).then_some(angle);
    Ok([(first, off_in, t_in, diff), (first, off_out, t_out, None)])
}

fn unit(v: V3) -> V3 {
    scale(v, 1.0 / norm(v))
}

fn any_perp(z: V3) -> V3 {
    let a = if z[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let x = unit(cross(a, z));
    cross(z, x)
}

/// 列が x・y・z の回転行列
fn cols(x: V3, y: V3, z: V3) -> M3 {
    [[x[0], y[0], z[0]], [x[1], y[1], z[1]], [x[2], y[2], z[2]]]
}
