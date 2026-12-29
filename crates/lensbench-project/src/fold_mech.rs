//! 光軸を折る機構部品（[`crate::FoldSpec`]）を、保持する素子に入る光軸と出る光軸に沿わせて置く

use lensbench_core::math::{
    add, cross, dot, mm, mv, norm, scale, sub, transpose, xyz_angles, M3, V3,
};
use lensbench_core::mech::MechPart;
use lensbench_core::System;

/// 裏返して置く部品（`reversed`）の寸法。光軸を折る部品は、置くときに口を入れ替える（[`parts`]）のでそのまま
pub(crate) fn oriented(spec: crate::MechSpec, reversed: bool) -> crate::MechSpec {
    if reversed && !by_light(&spec) {
        spec.flipped()
    } else {
        spec
    }
}

/// 保持する素子に入る光・出る光の向きで置く部品（光軸を折る部品 [`crate::MechSpec::fold`] と、素子の表が外に出たマウント
/// [`crate::MechSpec::incidence`]）か
pub(crate) fn by_light(spec: &crate::MechSpec) -> bool {
    spec.fold.is_some() || spec.incidence.is_some()
}

/// 光軸を折る部品は前の部品につなげない（`after`）
pub(crate) fn no_after(spec: &crate::MechSpec, tag: &str) -> lensbench_core::Result<()> {
    if by_light(spec) {
        return Err(format!(
            "{tag}: a folding part is placed by seat on the held element (after can't be used)"
        )
        .into());
    }
    Ok(())
}

/// 光軸を折る部品 `spec`（[`crate::MechSpec::fold`]）を置いた、入る側と出る側の部品とその寸法（素子の表の前の縁
/// [`crate::FoldSpec::lip`] があれば、その部品も）。詳しい形の STEP `step` は
/// 入る側の部品が持つ（`step_flip` は裏返しでなく、ほかの口から入る置き方。lensbench-export の `detail::Fold`）。素子の表が
/// 外に出たマウント（[`crate::MechSpec::incidence`]）は本体の部品 1 つで、光が本体の側を通る光路では裏の脚の穴の部品が 2 つ付く。保持するブロックが系に無ければ注意を足して None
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
) -> lensbench_core::Result<Option<Vec<(MechPart, crate::MechSpec)>>> {
    // reversed は出る側の口から入る（光の向きの逆に使う）
    let swapped;
    let spec = if m.reversed {
        swapped = spec.fold_swapped();
        &swapped
    } else {
        spec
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
    let bs = split_of(blocks, b);
    // BS の分ける面（BS の座標の法線と、入る口の頂点からの軸上の長さ）
    let split = bs.map(|q| q.split_plane());
    // 保持する素子の面（当たりの確かめで、斜めの素子を壁と比べない）。置き方は最初のブロックの最初にたどった範囲 x だけで
    // 決める（後のブロックは、同じミラーに 2 回目に当たる面をブロックに分けて書いたものなど）
    let held = crate::held::faces(s, map, &m.holds, tag, warn);
    if let Some(want) = spec.incidence {
        let axes = light_axes(s, x).map_err(|e| format!("{tag}: {e}"))?;
        let ((o, r), diff) = place_behind(s, &axes, spec, want, bs, m.reversed, m.offset, m.tilt)
            .map_err(|e| format!("{tag}: {e}"))?;
        // 光が本体の側を通る光路（どの回でも）: 裏の脚の穴を、それぞれの軸に沿う部品にする
        let z = [r[0][2], r[1][2], r[2][2]];
        let runs = m
            .holds
            .iter()
            .flat_map(|b| crate::expand::block_runs(map, b, None));
        let behind = runs
            .filter_map(|x| light_axes(s, x).ok())
            .any(|(_, d_in, d_out)| dot(d_in, z) < 0.0 || dot(d_out, z) > 0.0);
        if behind && spec.rear.is_none() {
            warn.push(format!(
                "{tag}: light passes through the body of {name} behind {b}, but vignetting by its bores there is not checked"
            ));
        }
        if let Some(d) = diff {
            warn.push(format!(
                "{tag}: the light meets {b} at {d:.1} deg, but {name} holds it at {want} deg"
            ));
        }
        let first = axes.0[0];
        let (off, rot) = on_surface(s, first, o, &r);
        let mut a = spec.part(name, first, off, rot);
        a.holds = held.clone();
        a.step = step.to_string();
        let mut out = vec![(a, spec.clone())];
        let legs = if behind { spec.rear_legs() } else { Vec::new() };
        for (side, sign, y, leg) in legs {
            let (sin, cos) = want.to_radians().sin_cos();
            let (x, z) = ([1.0, 0.0, 0.0], [0.0, sign * sin, cos]);
            let o = add(o, mv(&r, [0.0, y, 0.0]));
            let (off, rot) = on_surface(s, first, o, &mm(&r, &cols(x, cross(z, x), z)));
            let mut b = leg.part(&format!("{name} rear {side}"), first, off, rot);
            b.holds = held.clone();
            b.fold_with = name.to_string();
            out.push((b, leg));
        }
        return Ok(Some(out));
    }
    let (Some(fold), Some(exit)) = (spec.fold.as_ref(), spec.fold_exit()) else {
        return Err(format!("{tag}: not a folding part").into());
    };
    let [main, ex, lip_at] = place(s, x, fold, split, m.reversed, m.offset, m.tilt)
        .map_err(|e| format!("{tag}: {e}"))?;
    if let Some(d) = main.3 {
        warn.push(format!(
            "{tag}: the optical axis folds by {d:.1} deg at {b}, but {name} folds by {} deg",
            fold.angle
        ));
    }
    let exit_name = format!("{name} exit");
    let mut a = spec.part(name, main.0, main.1, main.2);
    let mut e = exit.part(&exit_name, ex.0, ex.1, ex.2);
    a.holds = held.clone();
    e.holds = held;
    a.fold_with = exit_name;
    e.fold_with = name.to_string();
    a.step = step.to_string();
    a.step_flip = m.reversed;
    let mut out = vec![(a, spec.clone()), (e, exit)];
    if let Some(lip) = spec.fold_lip() {
        let mut p = lip.part(&format!("{name} lip"), lip_at.0, lip_at.1, lip_at.2);
        p.holds = out[0].0.holds.clone();
        p.fold_with = name.to_string();
        out.push((p, lip));
    }
    Ok(Some(out))
}

/// id のブロックが BS なら、その形。群・BS の枝の中も探す
fn split_of<'a>(blocks: &'a [crate::Block], id: &str) -> Option<&'a crate::splitter::SplitterSpec> {
    for b in blocks {
        if crate::model::block_id(b) == id {
            return match b {
                crate::Block::Splitter { spec, .. } => Some(spec),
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
/// 出る側の部品（z 0 が折れる点）と、素子の表の前の縁（z 0 が素子の表の縁、z は素子の法線の奥の向き）の置き方。部品は保持するブロックの最初の面の局所座標に置く。`offset`・`tilt` は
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
) -> lensbench_core::Result<[Placed; 3]> {
    let fr = s.frames();
    let (real, d_in, d_out) = light_axes(s, run)?;
    let (first, last) = (real[0], real[real.len() - 1]);
    let o = |j: usize| fr.surf[j].map(|f| f.o);
    let p_in = o(first).expect("filtered");
    let p_out = o(last).expect("filtered");
    // 光を分ける部品で光軸が素通りするとき: 出る側の筒は、保持する素子の斜めの面で入る光軸を反射した向き
    let straight = fold.through && passes(d_in, d_out);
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
    // 縁: 反射する光軸の角の二等分が素子の法線。凹面・凸面は、縁に当たる所の矢高だけずれる
    let z_lip = {
        let v = sub(d_in, d_out);
        if norm(v) < 1e-9 {
            d_in
        } else {
            unit(v)
        }
    };
    let rlip_g = mm(
        &rin_g,
        &mm(&transpose(&r_in), &cols(x, cross(z_lip, x), z_lip)),
    );
    let sag = rim(s, first, z_lip, false);
    let o_lip = add(f_g, mv(&rlip_g, [0.0, 0.0, sag]));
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
    let (off_lip, t_lip) = local(o_lip, rlip_g);
    Ok([
        (first, off_in, t_in, diff),
        (first, off_out, t_out, None),
        (first, off_lip, t_lip, None),
    ])
}

/// 面 `j` の縁（機械半径）に、平らな座が `z` の小さい側（`back` なら大きい側）から当たる所の、頂点から見た大域の
/// 向き `z` の高さ [mm]。縁の高さが無い面は 0
fn rim(s: &System, j: usize, z: V3, back: bool) -> f64 {
    let d = &s.surfaces[j];
    let edge = d.mech_semi.unwrap_or(d.semi);
    let q = s.frames().surf[j].expect("filtered");
    // 面の局所の z が `z` と逆なら、当たる側も逆
    let c = dot([q.r[0][2], q.r[1][2], q.r[2][2]], z);
    let h = crate::spacer::contact_sag(d, edge, back != (c < 0.0)) * c;
    if h.is_finite() {
        h
    } else {
        0.0
    }
}

/// 光軸が保持する素子を素通りするか（入る光軸と出る光軸が同じ向き）
fn passes(d_in: V3, d_out: V3) -> bool {
    dot(d_in, d_out).clamp(-1.0, 1.0).acos().to_degrees() < ANGLE_TOL
}

/// 面 `run`（保持するブロックの往路の面の範囲）の、座標のある面（座標ブレークを除く、1 つ以上）と、入る光軸・出る光軸の向き
fn light_axes(s: &System, run: [usize; 2]) -> lensbench_core::Result<(Vec<usize>, V3, V3)> {
    let fr = s.frames();
    let real: Vec<usize> = (run[0]..=run[1].min(s.surfaces.len().saturating_sub(1)))
        .filter(|&j| !s.surfaces[j].is_coord_break())
        .filter(|&j| fr.surf.get(j).copied().flatten().is_some())
        .collect();
    let (Some(&first), Some(&last)) = (real.first(), real.last()) else {
        return Err("the held element has no surface".into());
    };
    let o = |j: usize| fr.surf[j].map(|f| f.o);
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
    Ok((real, d_in, d_out))
}

/// 素子の表が外に出たマウント（[`crate::MechSpec::incidence`]、入射角 `want`）の、光軸（[`light_axes`]）から決めた
/// 部品の座標（大域座標の原点と、列が軸の回転行列）と、系の入射角が 0.5° より違えばその角 [deg]。部品の z は素子の法線の奥の向き、y は入射面の中で光の進む向き
/// （`reversed` なら逆。本体の 2 つの脚が入れ替わる）。素子の裏の縁を座（`holds.seat_z`）に当て、厚さの無い素子（面 1 つの
/// ミラー）は表の縁を本体の表の面（z 0）にそろえる。座が表の側（`holds.seat_back` でない）なら、素子の表の縁を座に当てる。`offset`・`tilt` は部品の座標
#[allow(clippy::too_many_arguments)]
fn place_behind(
    s: &System,
    (real, d_in, d_out): &(Vec<usize>, V3, V3),
    spec: &crate::MechSpec,
    want: f64,
    bs: Option<&crate::splitter::SplitterSpec>,
    reversed: bool,
    offset: [f64; 3],
    tilt: [f64; 3],
) -> lensbench_core::Result<((V3, M3), Option<f64>)> {
    let fr = s.frames();
    let (d_in, d_out) = (*d_in, *d_out);
    let first = real[0];
    let sf = fr.surf[first].expect("filtered");
    // 素子の法線: 反射する光軸の角の二等分、素通りの光路（光を分ける素子）は素子の斜めの面
    let n = if passes(d_in, d_out) {
        match (split_face(s, fr, real, d_in, 180.0 - 2.0 * want), bs) {
            (Ok((_, n)), _) => n,
            (Err(_), Some(q)) => mv(&sf.r, q.split_plane().0),
            (Err(e), None) => return Err(e),
        }
    } else {
        unit(sub(d_in, d_out))
    };
    let z = if dot(n, d_in) < 0.0 {
        scale(n, -1.0)
    } else {
        n
    };
    let angle = dot(z, d_in).clamp(-1.0, 1.0).acos().to_degrees();
    let lat = sub(d_in, scale(z, dot(d_in, z)));
    let y = if norm(lat) < 1e-9 {
        any_perp(z)
    } else {
        unit(lat)
    };
    let y = if reversed { scale(y, -1.0) } else { y };
    let r = cols(cross(y, z), y, z);
    // 面の縁の、頂点から見た部品の z
    let rim = |j: usize, back: bool| rim(s, j, z, back);
    // 素子の裏: 光路の面でいちばん奥の面。平板の BS は、表で反射して裏を通らない光路でも厚さが分かる
    let depth = |j: usize| dot(sub(fr.surf[j].expect("filtered").o, sf.o), z);
    let last = real
        .iter()
        .copied()
        .max_by(|a, b| depth(*a).total_cmp(&depth(*b)))
        .unwrap_or(first);
    let back = depth(last).max(bs.map_or(0.0, |q| q.thickness));
    // 素子の表の頂点の、部品での z
    let vertex = if let Some(h) = spec.holds.filter(|h| !h.seat_back) {
        // 表の縁を、前の縁の裏の面に当てる
        h.seat_z - rim(first, false)
    } else if back.abs() < 1e-9 {
        -rim(first, false)
    } else {
        spec.holds.map_or(0.0, |h| h.seat_z) - back - rim(last, true)
    };
    let o = add(sf.o, mv(&r, sub(offset, [0.0, 0.0, vertex])));
    let rg = mm(
        &r,
        &mm(
            &mm(
                &lensbench_core::math::rot(0, tilt[0]),
                &lensbench_core::math::rot(1, tilt[1]),
            ),
            &lensbench_core::math::rot(2, tilt[2]),
        ),
    );
    let diff = ((angle - want).abs() > ANGLE_TOL).then_some(angle);
    Ok(((o, rg), diff))
}

/// 大域座標の部品の座標（原点 `o`、列が軸の `r`）の、面 `j` の局所座標でのずれと傾き（[`MechPart::frame`] の逆）
fn on_surface(s: &System, j: usize, o: V3, r: &M3) -> (V3, V3) {
    let sf = s.frames().surf[j].expect("filtered");
    let ft = transpose(&sf.r);
    let t = xyz_angles(&mm(&ft, r)).map(|a| if a.abs() < 1e-12 { 0.0 } else { a });
    (mv(&ft, sub(o, sf.o)), t)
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
