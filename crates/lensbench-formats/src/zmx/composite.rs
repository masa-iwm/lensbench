//! 次の面に矢高を足す面（OpticStudio の Composite、足す面）を、受ける面の面の誤差（[`FigureError`]）にする。
//!
//! 足す面は、並びの番号が OpticStudio と同じになるように、無視する面として残す（評価関数・公差・ピックアップの面の番号が
//! そのまま使える）。書き出しは、その無視する面を足す面に戻す（[`crate::zmx_write`]）。

use super::surfaces::Ctx;
use super::*;
use lensbench_core::configs::ConfigRow;
use lensbench_core::figure::{sum_of_terms, terms_of_polynomial, Data, ErrorGrid, FigureError};
use lensbench_core::freeform::ZernSag;
use lensbench_core::param::Param;
use lensbench_core::pickup::Pickup;
use std::sync::Arc;

/// 足す面 k を受ける面（足す面でない次の面）。無ければ None
pub(super) fn base_of(raw: &Raw, k: usize) -> Option<usize> {
    (k + 1..raw.surfs.len()).find(|&j| !raw.surfs[j].composite)
}

/// 足す面 d（面 k）の矢高。形の無い面なら何も無い
struct Sag {
    terms: Option<ZernSag>,
    grid: Option<ErrorGrid>,
}

fn sag_of(d: &Surface, k: usize) -> Result<Sag> {
    let no = |why: &str| -> Result<Sag> {
        notimpl!("surface {k}: the sag that this composite surface adds to the next surface can't be read ({why})")
    };
    if d.c != 0.0 {
        return no("it has a radius of curvature");
    }
    let own = |n: usize, z: &ZernSag| {
        // r のべきは、Zernike の項と同じ円の項にする
        let a = d.asph();
        if a.iter().all(|v| *v == 0.0) {
            return z.clone();
        }
        let p = |x: f64, y: f64| {
            let r2 = x * x + y * y;
            a.iter().rev().fold(0.0, |s, v| (s + v) * r2)
        };
        let b = terms_of_polynomial(p, 2 * n, [z.dx, z.dy], z.norm);
        sum_of_terms(&[z.clone(), b]).expect("two sets of terms")
    };
    let used = || {
        d.asph()
            .iter()
            .rposition(|v| *v != 0.0)
            .map_or(0, |i| i + 1)
    };
    let r = if d.semi > 0.0 { d.semi } else { 1.0 };
    let poly = |n: usize| {
        let shape = d.nominal();
        Ok(Sag {
            terms: Some(terms_of_polynomial(
                |x, y| shape.sag(x, y).0,
                n,
                [0.0; 2],
                r,
            )),
            grid: None,
        })
    };
    let empty = || ZernSag::new(false, r, Vec::new(), true);
    match d.typ() {
        SurfType::Standard => Ok(Sag {
            terms: None,
            grid: None,
        }),
        SurfType::ZernikeStd | SurfType::ZernikeFringe | SurfType::GridSag => {
            let z = d.zern().cloned();
            if !z.as_ref().is_none_or(|z| z.extrapolate) && used() > 0 {
                return no(
                    "it has both terms that stop at the normalization radius and powers of r",
                );
            }
            let grid = d.grid().map(|g| ErrorGrid {
                data: Arc::new(g.clone()),
                file: d.grid_file().to_string(),
            });
            let terms = own(used(), &z.unwrap_or_else(empty));
            Ok(Sag {
                // 項の円は、係数が全部 0 の構成でもほかの構成とそろえる
                terms: Some(terms).filter(|z| grid.is_none() || !z.coef.is_empty()),
                grid,
            })
        }
        SurfType::EvenAsph => poly(2 * used()),
        SurfType::TiltSurf => poly(1),
        SurfType::Irregular if d.asph()[2..4] == [0.0; 2] => poly(4),
        SurfType::Irregular => no("it is tilted"),
        SurfType::BiconicXy if d.x_section().is_none() => {
            let top = d.xy().and_then(|p| p.terms().map(|(i, j, _)| i + j).max());
            poly(top.unwrap_or(0) as usize)
        }
        t => no(&format!("surface type {t:?}")),
    }
}

/// 続いた足す面（面の番号と面。無視する面も）の矢高の和
fn figure_of(adds: &[(usize, Surface)]) -> Result<Option<Data>> {
    // 面の前のチルト・ディセンタが効くのは、受ける面のすぐ前の足す面だけで、その面の矢高だけが動く（ほかの足す面のものは
    // OpticStudio が開くときに捨てる）。頂点のまわりの回転だけ読む
    let last = adds.len().saturating_sub(1);
    let turned = match adds.last() {
        Some((k, d)) => {
            let [dx, dy, tx, ty, tz] = d.before.map_or([0.0; 5], |b| b.d);
            if [dx, dy, tx, ty] != [0.0; 4] {
                notimpl!("surface {k}: a composite surface that is tilted or decentered (only the tilt about z is read)");
            }
            tz
        }
        None => 0.0,
    };
    // 誤差の回転はグリッドの分だけ（項は回した形にする）
    let angle = match adds.last() {
        Some((_, d)) if d.grid().is_some() => turned,
        _ => 0.0,
    };
    // 全部の足す面が無視されていれば、値を残して効かない誤差にする
    let off = adds.iter().all(|(_, d)| d.ignore);
    let mut inside = None;
    let mut terms = Vec::new();
    let mut grid: Option<(ErrorGrid, bool)> = None;
    let mut only = None; // 格子の足す面
    for (i, (k, d)) in adds.iter().enumerate() {
        let s = sag_of(d, *k)?;
        let two = |what: &str| -> Result<Option<Data>> {
            notimpl!("surface {k}: more than one composite surface with {what} on the same surface")
        };
        if let Some(mut z) = s.terms {
            if d.ignore && !off {
                z = z.clone().with_coef(vec![0.0; z.coef.len()]);
            }
            z.turn(if i == last { turned } else { 0.0 });
            if z.extrapolate {
                terms.push(z);
            } else if inside.replace(Arc::new(z)).is_some() {
                return two("Zernike terms that stop at the normalization radius");
            }
        }
        if let Some(g) = s.grid {
            only = Some(*k);
            if grid.replace((g, !d.ignore)).is_some() {
                return two("a grid");
            }
        }
    }
    // 誤差の回転は正規化半径で止まる項にも掛かるので、その分を戻しておく
    let inside = inside.map(|z: Arc<ZernSag>| {
        let mut z = ZernSag::clone(&z);
        z.turn(-angle);
        Arc::new(z)
    });
    // グリッドの足す面だけを無視しているときは、倍率を 0 にする（倍率は正規化半径で止まる項にも掛かる）
    let mut scale = 1.0;
    if let (false, Some((_, false)), Some(k)) = (off, &grid, only) {
        if inside
            .as_deref()
            .is_some_and(|z| z.coef.iter().any(|a| *a != 0.0))
        {
            notimpl!("surface {k}: a grid that is ignored while the Zernike terms of the same surface that stop at the normalization radius are not");
        }
        scale = 0.0;
    }
    // 打ち消し合った項に残る丸めの誤差は 0 にする
    let top = terms
        .iter()
        .flat_map(|z| &z.coef)
        .fold(0.0f64, |m, a| m.max(a.abs()));
    let clean = |z: ZernSag| {
        let small = |a: &f64| if a.abs() < 1e-13 * top { 0.0 } else { *a };
        let a = z.coef.iter().map(small).collect();
        z.with_coef(a)
    };
    let added = sum_of_terms(&terms).map(clean).map(Arc::new);
    if inside.is_none() && added.is_none() && grid.is_none() {
        return Ok(None);
    }
    Ok(Some(Data {
        zern: inside,
        grid: grid.map(|g| g.0),
        added,
        size: None,
        scale,
        angle,
        on: !off,
    }))
}

/// 受ける面 k に、前に続いた足す面 adds の矢高を面の誤差として入れる
pub(super) fn put(d: &mut Surface, k: usize, adds: &[(usize, Surface)]) -> Result<()> {
    let Some(e) = figure_of(adds)? else {
        return Ok(());
    };
    if !d.takes_figure_error() {
        notimpl!(
            "surface {k}: a composite surface adds its sag to this surface type ({:?})",
            d.typ()
        );
    }
    d.figure_error = Some(Arc::new(FigureError::new(e)?));
    Ok(())
}

/// 足す面の行（op・番号 1）で、受ける面の誤差に入れるか使わないものか。無視する面に残した列の行（ピックアップの元に
/// なる）は、ほかの面と同じ行にする
pub(super) fn is_row(raw: &Raw, op: &str, p1: i64) -> bool {
    !["THIC", "SDIA", "MCSD", "CONN"].contains(&op)
        && SURFACE_OPS.contains(&op)
        && usize::try_from(p1).is_ok_and(|k| raw.surfs.get(k).is_some_and(|s| s.composite))
}

/// 足す面の値がコンフィグで変わるとき、受ける面の面の誤差の行
pub(super) fn rows(cx: &Ctx, raw: &Raw, n: usize) -> Result<Vec<ConfigRow>> {
    if !raw.mce.iter().any(|(op, p1, ..)| is_row(raw, op, *p1)) {
        return Ok(Vec::new());
    }
    // 構成ごとの、受ける面と誤差
    let mut all: Vec<Vec<(usize, Option<Data>)>> = Vec::new();
    for c in 1..=n as i64 {
        let own = pickups::config_xdat(raw, c)?;
        let raw = own.as_ref().unwrap_or(raw);
        let ops = values::config_ops(raw, c)?;
        let parm = pickups::parms(raw, c)?;
        let cx = Ctx {
            raw,
            ops: &ops,
            parm: &parm,
            ..*cx
        };
        let mut v = Vec::new();
        for (k, adds) in cx.composites()? {
            v.push((k, figure_of(&adds)?));
        }
        all.push(v);
    }
    let mut out = Vec::new();
    let row = |k: usize, kind: Kind, values: Vec<f64>| ConfigRow {
        param: Param::new(k, kind),
        values,
        names: Vec::new(),
        picks: Vec::new(),
    };
    for i in 0..all[0].len() {
        let k = all[0][i].0;
        let e: Vec<&Data> = all.iter().filter_map(|v| v[i].1.as_ref()).collect();
        if e.is_empty() {
            continue;
        }
        let frame = |d: &Data| (d.added.as_ref()).map(|z| (z.fringe, z.norm, z.dx, z.dy));
        if e.len() != n || e.iter().any(|d| frame(d) != frame(e[0])) {
            invalid!("the shape of the composite surfaces on surface {k}");
        }
        if e.iter()
            .any(|d| d.zern != e[0].zern || d.grid != e[0].grid || d.angle != e[0].angle)
        {
            invalid!("the terms inside the normalization radius or the grid of the composite surfaces on surface {k}");
        }
        let coef = |d: &Data, j: usize| {
            (d.added.as_ref()).map_or(0.0, |z| z.coef.get(j).copied().unwrap_or(0.0))
        };
        let all = e.iter().filter_map(|d| d.added.as_ref());
        let top = (all.flat_map(|z| &z.coef)).fold(0.0f64, |m, a| m.max(a.abs()));
        let nt = e
            .iter()
            .filter_map(|d| d.added.as_ref())
            .map(|z| z.coef.len());
        for j in 0..nt.max().unwrap_or(0) {
            let v: Vec<f64> = e.iter().map(|d| coef(d, j)).collect();
            // 読むときの計算の丸めの違いは、変わる値としない
            if v.iter().any(|x| (*x - v[0]).abs() > 1e-13 * top) {
                out.push(row(k, Kind::ErrTerm(j as u16 + 1), v));
            }
        }
        if e.iter().any(|d| d.scale != e[0].scale) {
            let v = e.iter().map(|d| d.scale).collect();
            out.push(row(k, Kind::ErrScale, v));
        }
        if e.iter().any(|d| d.on != e[0].on) {
            let v = e.iter().map(|d| f64::from(u8::from(d.on))).collect();
            out.push(row(k, Kind::ErrOn, v));
        }
    }
    Ok(out)
}

/// 足す面のパラメータ（PARM）を元にするピックアップは、残した無視する面にその値が無いので、読んだ値だけにする。
/// 外したものの注意を返す
pub(super) fn drop_picks(raw: &Raw, picks: &mut Vec<Pickup>) -> Vec<String> {
    let lost = |src: usize, kind: Option<Kind>| {
        matches!(kind, Some(Kind::Parm(_))) && raw.surfs.get(src).is_some_and(|s| s.composite)
    };
    picks.retain(|p| !lost(p.src, Some(p.from.unwrap_or(p.what))));
    let mut out = Vec::new();
    for (k, r) in raw.surfs.iter().enumerate().filter(|(_, r)| !r.composite) {
        let own = |p: i64| u8::try_from(p).ok().map(Kind::Parm);
        let parms = r.ppar.iter().map(|(&p, q)| (q.0, q.3.or(own(p))));
        let rest = [
            r.pzup.map(|q| (q.0, q.3)),
            r.pkup.map(|q| (q.0, q.3)),
            r.curv_pickup.map(|q| (q.0, q.2)),
            r.diam_pickup.map(|q| (q.0, q.2)),
        ];
        for (src, _) in parms
            .chain(rest.into_iter().flatten())
            .filter(|q| lost(q.0, q.1))
        {
            out.push(format!(
                "surface {k}: the pickup from a parameter of composite surface {src} was read as its value"
            ));
        }
    }
    out
}

/// 足す面の近軸の曲率が 0 でない面の注意。OpticStudio は近軸の量に入れ、面の誤差は入れない
pub(super) fn notes(cx: &Ctx) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for (k, adds) in cx.composites()? {
        let c: Vec<[f64; 2]> = (adds.iter().filter(|(_, d)| !d.ignore))
            .map(|(_, d)| [d.nominal().paraxial_curv_x(), d.nominal().paraxial_curv()])
            .collect();
        let sum = |i: usize| c.iter().map(|c| c[i]).sum::<f64>().abs();
        let top = c.iter().flatten().fold(0.0f64, |m, v| m.max(v.abs()));
        if sum(0).max(sum(1)) > 1e-9 * top {
            out.push(format!(
                "surface {k}: the sag added by composite surfaces was read as a figure error, which the paraxial quantities (focal length, pupils, solves) leave out (OpticStudio adds its defocus term to them)"
            ));
        }
    }
    Ok(out)
}
