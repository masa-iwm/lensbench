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

/// 光軸を折る部品 `spec`（[`crate::MechSpec::fold`]）を置いた、入る側と出る側の部品とその寸法。詳しい形の STEP `step` は
/// 入る側の部品が持つ（`step_flip` は裏返しでなく出る口から入る置き方。lensbench-export の `detail::Fold`）。保持するブロックが
/// 系に無ければ注意を足して None
#[allow(clippy::too_many_arguments)]
pub(crate) fn parts(
    s: &System,
    blocks: &[crate::Block],
    m: &crate::MechPlacement,
    spec: &crate::MechSpec,
    name: &str,
    step: &str,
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
    let split = split_of(blocks, b);
    let [main, ex] = place(s, x, fold, split, m.reversed, m.offset, m.tilt)
        .map_err(|e| format!("{tag}: {e}"))?;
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
    a.step = step.to_string();
    a.step_flip = m.reversed;
    Ok(Some([(a, spec.clone()), (e, exit)]))
}

/// id のブロックが BS なら、分ける面（[`crate::splitter::SplitterSpec::split_plane`]: BS の座標の法線と、入る口の頂点から
/// の軸上の長さ）。群・BS の枝の中も探す
fn split_of(blocks: &[crate::Block], id: &str) -> Option<(V3, f64)> {
    for b in blocks {
        if crate::model::block_id(b) == id {
            return match b {
                crate::Block::Splitter { spec, .. } => Some(spec.split_plane()),
                _ => None,
            };
        }
        if let Some(x) = crate::model::kids(b)
            .into_iter()
            .find_map(|k| split_of(k, id))
        {
            return Some(x);
        }
    }
    None
}

/// 置いた部品の (面, ずれ, 傾き, 系の折る角が品と違えばその角 [deg])
pub(crate) type Placed = (usize, [f64; 3], [f64; 3], Option<f64>);

/// 品と系の折る角の差の許容 [deg]
const ANGLE_TOL: f64 = 0.5;

/// 面 `run`（保持するブロックの往路の面の範囲）に入る光軸と出る光軸から、入る側の部品（z = `fold.z` が折れる点）と
/// 出る側の部品（z 0 が折れる点）の置き方。2 つの部品は保持するブロックの最初の面の局所座標に置く。`offset`・`tilt` は
/// 入る側の部品の座標でのずれ・傾きで、出る側も同じだけ動かす。光を分ける部品（[`crate::FoldSpec::through`]）を
/// 素通りの光路に置くとき、横の口の向きは保持する素子の斜めの面で決め、斜めの面が無ければ `split`（保持するブロックが
/// BS のときの分ける面: 最初の面の局所座標の法線と、最初の面の頂点からの軸上の長さ）で決める
pub(crate) fn place(
    s: &System,
    run: [usize; 2],
    fold: &crate::FoldSpec,
    split: Option<(V3, f64)>,
    reversed: bool,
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
    // 出る光軸: 保持するブロックの終わり（後ろの座標ブレークを含む）から後ろの向き。傾けた平板の裏面の厚さは後ろの
    // 座標ブレークまでの長さで、光軸の向きでない
    let d_out = (run[1].min(s.surfaces.len().saturating_sub(1)).max(last)..s.surfaces.len())
        .find_map(dir_after)
        .ok_or("no surface after the held element (the exit axis is not known)")?;
    // 光を分ける部品で光軸が素通りするとき: 出る側の筒は、保持する素子の斜めの面で入る光軸を反射した向き
    let straight =
        fold.through && dot(d_in, d_out).clamp(-1.0, 1.0).acos().to_degrees() < ANGLE_TOL;
    let (d_out, split) = if straight {
        // 斜めの面（平板・理想の面の BS、手で傾けた面）が無ければ BS の分ける面（キューブの素通りは入る面が BS の座標）
        let (o_s, n) = match (split_face(s, fr, &real, d_in, fold.angle), split) {
            (Ok(x), _) => x,
            (Err(_), Some((n, depth))) => {
                let sf = fr.surf[first].expect("filtered");
                (add(p_in, scale(d_in, depth)), mv(&sf.r, n))
            }
            (Err(e), None) => return Err(e),
        };
        let t = dot(sub(o_s, p_in), n) / dot(d_in, n);
        (
            sub(d_in, scale(n, 2.0 * dot(d_in, n))),
            Some(add(p_in, scale(d_in, t))),
        )
    } else {
        (d_out, None)
    };
    // 光を分ける部品の reversed（素通りの軸の向こうの口から入る）: 素子の面を変えずに口を入れ替えると横の口は反射の向きの
    // 反対の側に来る（入る光軸のまわりに 180°）。系の光軸が折れていれば、反射した光は口の無い壁へ向かう
    let d_out = if fold.through && reversed {
        if !straight {
            return Err("a splitting part placed reversed has its side port opposite to the reflected light (the reflected path hits its wall); place it without reversed".into());
        }
        sub(scale(d_in, 2.0 * dot(d_in, d_out)), d_out)
    } else {
        d_out
    };
    let c = dot(d_in, d_out).clamp(-1.0, 1.0);
    let angle = c.acos().to_degrees();
    // 折れる点: 2 本の軸の最も近い点の中点（ミラーは頂点、直角プリズムは斜面の中心）。素通りは斜めの面と入る光軸の交わる点
    let w = sub(p_in, p_out);
    let den = 1.0 - c * c;
    let f = if let Some(p) = split {
        p
    } else if den < 1e-12 {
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

/// 光を分ける素子の斜めの面（[`place`] の素通り）: 面 `real` のうち、法線と入る光軸 `d_in` の間の角が品の折る角 `angle` の
/// 半分の余角に最も近い面の (頂点, 法線)。同じ傾きの面が並べば最初の面（平板の BS は裏で分けても、反射の光路の光軸は
/// 表の頂点で折れるのと同じ）。どの面もその角から 2° より離れていれば誤り
fn split_face(
    s: &System,
    fr: &lensbench_core::system::Frames,
    real: &[usize],
    d_in: V3,
    angle: f64,
) -> lensbench_core::Result<(V3, V3)> {
    let want = (90.0 - angle / 2.0).to_radians().cos();
    let best = real
        .iter()
        .filter_map(|&j| fr.surf.get(j).copied().flatten().map(|f| (j, f)))
        .filter(|(j, _)| !s.surfaces[*j].is_coord_break())
        .map(|(_, f)| {
            let n = [f.r[0][2], f.r[1][2], f.r[2][2]];
            ((dot(n, d_in).abs() - want).abs(), f.o, n)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    match best {
        Some((e, o, n)) if e < (2.0f64).to_radians().sin() => Ok((o, n)),
        _ => Err(format!(
            "the optical axis passes the held element straight, but no surface of it is tilted by {} deg (the side port's direction is not known)",
            angle / 2.0
        )
        .into()),
    }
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
