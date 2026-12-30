//! 公差のずれを系に与える: 公差ごとのパラメータ・ガラスのずれと、それを当てた系

use super::*;

/// パラメータのずれ（パラメータ, ずれ）
pub(super) type ParamChange = (Param, f64);

/// ガラスの nd・vd のずれ（面, nd, vd）
pub(super) type GlassChange = (usize, f64, f64);

/// 構成 c にずれ deltas を与えるときの、パラメータのずれ（公差の順。同じパラメータが何度も出ることがある）と、
/// ガラスの nd・vd のずれ（面, nd, vd）
pub(super) fn changes(
    spec: &McSpec,
    c: usize,
    deltas: &[f64],
) -> Result<(Vec<ParamChange>, Vec<GlassChange>)> {
    let mut ch: Vec<ParamChange> = Vec::new();
    let mut gl: Vec<GlassChange> = Vec::new();
    for i in (0..spec.tols.len()).filter(|&i| spec.tols[i].acts(c)) {
        let (p, g) = tol_changes(spec, i, &spec.problem.configs[c], deltas)?;
        ch.extend(p);
        if let Some((j, a, b)) = g {
            match gl.iter_mut().find(|x| x.0 == j) {
                Some(x) => (x.1, x.2) = (x.1 + a, x.2 + b),
                None => gl.push((j, a, b)),
            }
        }
    }
    Ok((ch, gl))
}

/// 公差 i の、系 s でのパラメータのずれとガラスのずれ
pub(super) fn tol_changes(
    spec: &McSpec,
    i: usize,
    s: &System,
    deltas: &[f64],
) -> Result<(Vec<ParamChange>, Option<GlassChange>)> {
    let (t, d) = (&spec.tols[i], deltas[i]);
    if d == 0.0 || (t.is_aux() && t.params.is_empty()) {
        return Ok((Vec::new(), None));
    }
    if let Some(g) = &t.glass {
        let (a, b) = if g.abbe { (0.0, d) } else { (d, 0.0) };
        return Ok((Vec::new(), Some((g.surf, a, b))));
    }
    let dir = direction(spec, i, deltas);
    let ch = (t.params.iter().enumerate())
        .map(|(k, &p)| {
            let dv = match &dir {
                Some(u) => u[k],
                None => t.scale_of(k) * if t.relative { s.get_param(p)? * d } else { d },
            };
            Ok((p, dv))
        })
        .collect::<Result<_>>()?;
    Ok((ch, None))
}

/// 系 s にパラメータのずれ ch とガラスのずれ gl を与えた系
pub(super) fn apply_changes(
    s: &System,
    ch: &[(Param, f64)],
    gl: &[(usize, f64, f64)],
) -> Result<System> {
    let mut s = s.clone();
    if !gl.is_empty() {
        s.edit(|rx| {
            for &(j, a, b) in gl {
                let d = &mut rx.surfaces[j];
                d.dnd += a;
                d.dvd += b;
            }
            Ok(())
        })?;
    }
    if ch.is_empty() {
        return Ok(s);
    }
    // 同じパラメータの公差は今の値に順に足す
    let mut abs: Vec<(Param, f64)> = Vec::new();
    for &(p, dv) in ch {
        match abs.iter_mut().find(|x| x.0 == p) {
            Some(x) => x.1 += dv,
            None => abs.push((p, s.get_param(p)? + dv)),
        }
    }
    // 群の移動は前後の間隔の厚さを今の値から動かすので、厚さを当てた後に別に当てる（一緒だと、間隔のずれか移動の
    // どちらかが消える）
    let (moves, rest): (Vec<_>, Vec<_>) =
        (abs.into_iter()).partition(|x| x.0.kind == Kind::Unit(UnitKind::Shift));
    if !rest.is_empty() {
        s = s.with_params_fast(&rest)?;
    }
    match moves.is_empty() {
        true => Ok(s),
        false => s.with_params_fast(&moves),
    }
}

/// ずれ deltas を与えた構成
pub fn perturbed(spec: &McSpec, deltas: &[f64]) -> Result<Vec<System>> {
    if deltas.len() != spec.tols.len() {
        invalid!(
            "{} offsets (the tolerances are {})",
            deltas.len(),
            spec.tols.len()
        );
    }
    spec.problem
        .configs
        .iter()
        .enumerate()
        .map(|(c, s)| {
            let (ch, gl) = changes(spec, c, deltas)?;
            apply_changes(s, &ch, &gl)
        })
        .collect()
}

/// 公差 i の向きの補助（[`Dist::DirAngle`]・[`Dist::DirComp`]）が引かれていれば（試行）、パラメータごとのずれ。
/// 感度（補助のずれが 0）なら None で、ずれは `scale` で与える
fn direction(spec: &McSpec, i: usize, deltas: &[f64]) -> Option<Vec<f64>> {
    let t = &spec.tols[i];
    if t.is_aux() {
        return None;
    }
    let (angle, n) = aux_after(&spec.tols, i);
    let a = &deltas[i + 1..i + 1 + n];
    if n == 0 || a.iter().all(|&x| x == 0.0) {
        return None;
    }
    let d = deltas[i];
    if angle {
        if t.irregular {
            let shape = crate::irregularity::turned(t, a[0]);
            return Some(shape.into_iter().map(|x| x * d).collect());
        }
        let th = a[0].to_radians();
        return Some(vec![d * th.cos(), d * th.sin()]);
    }
    let norm = a.iter().map(|x| x * x).sum::<f64>().sqrt();
    // 大きさは各パラメータが範囲の端 max(|lo|, |hi|) のときの √Σ²（TEZI の RMS の上限）
    let size = (0..n).map(|k| t.scale_of(k).powi(2)).sum::<f64>().sqrt();
    let m = t.lo.abs().max(t.hi.abs()) * size;
    Some(a.iter().map(|x| m * x / norm).collect())
}
