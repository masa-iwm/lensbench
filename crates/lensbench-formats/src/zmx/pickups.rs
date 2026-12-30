//! .zmx のピックアップ: 厚さ・パラメータ・面の後の傾き偏心・円錐係数の値を解き、つながりを系に残す

use super::surfaces::AfterPick;
use super::*;

/// 面ごとの厚さ（マルチコンフィグの THIC と厚さのピックアップを当てる）。ピックアップの元の面と、ソルブを置ける面かも確かめる
pub(super) fn thicknesses(raw: &Raw, ops: &Ops) -> Result<Vec<f64>> {
    let ns = raw.surfs.len();
    let mut th: Vec<f64> = raw.surfs.iter().map(|s| s.disz.unwrap_or(0.0)).collect();
    for (k, t) in th.iter_mut().enumerate() {
        if let Some(v) = ops.get(&("THIC".to_string(), k as i64)) {
            *t = fv(v)?;
        }
    }
    for (k, r) in raw.surfs.iter().enumerate() {
        for src in [
            r.pzup.map(|p| p.0),
            r.pkup.map(|p| p.0),
            r.curv_pickup.map(|p| p.0),
            r.diam_pickup.map(|p| p.0),
            r.mema_pickup.map(|p| p.0),
        ]
        .into_iter()
        .flatten()
        .chain(r.ppar.values().map(|p| p.0))
        {
            if src >= ns {
                invalid!("surface {k}: no pickup source surface {src}");
            }
        }
        if r.tsolve.is_some() || r.tmacro.is_some() {
            if k == 0 || k + 1 >= ns {
                notimpl!("surface {k}: thickness solve on the object or image surface");
            }
            if ops.contains_key(&("THIC".to_string(), k as i64)) {
                notimpl!("surface {k}: thickness solve and a multi-configuration THIC");
            }
            if r.pzup.is_some() {
                invalid!("surface {k}: both a solve and a pickup on the thickness");
            }
        }
        if r.csolve.is_some() || r.cmacro.is_some() {
            if k == 0 || k + 1 >= ns {
                notimpl!("surface {k}: curvature solve on the object or image surface");
            }
            if ops.contains_key(&("CRVT".to_string(), k as i64)) {
                notimpl!("surface {k}: curvature solve and a multi-configuration CRVT");
            }
        }
    }
    thickness_pickups(raw, &mut th)?;
    Ok(th)
}

/// 拡張データ（XDAT）の番号 1 に当たる、マルチコンフィグの PRAM のパラメータの番号の 1 つ前（OpticStudio のレンズデータの
/// 列は、PARM の 12 列の後に拡張データが続く）
pub(super) const XDAT_PARM: i64 = 12;

/// 構成 cfg のマルチコンフィグの PRAM が拡張データの値（Zernike・XY 多項式の係数など）を変えるとき、その値を入れた写し
pub(super) fn config_xdat(raw: &Raw, cfg: i64) -> Result<Option<Raw>> {
    let mut out: Option<Raw> = None;
    for (op, p1, c, v, rest) in &raw.mce {
        if op != "PRAM" || *c != cfg {
            continue;
        }
        let k = usize::try_from(*p1).ok();
        let k = k.filter(|&k| raw.surfs.get(k).is_some_and(|s| !s.xdat.is_empty()));
        let i = (rest.get(1).and_then(|x| x.parse::<i64>().ok())).filter(|&p| p > XDAT_PARM);
        if let (Some(k), Some(p)) = (k, i) {
            let r = out.get_or_insert_with(|| raw.clone());
            r.surfs[k].xdat.insert(p - XDAT_PARM, fv(v)?);
        }
    }
    Ok(out)
}

/// 面ごとの PARM の値（構成 cfg のマルチコンフィグの PRAM と、同じ列からのパラメータのピックアップを当てる）
pub(super) fn parms(raw: &Raw, cfg: i64) -> Result<Vec<BTreeMap<i64, f64>>> {
    let ns = raw.surfs.len();
    let mut parm: Vec<BTreeMap<i64, f64>> = raw.surfs.iter().map(|s| s.parm.clone()).collect();
    // 拡張の非球面は PARM を使わない（番号を係数に当てない）
    let extended = |k: usize| {
        let t = raw.surfs[k].typ.as_deref().unwrap_or_default();
        super::surfaces::is_extended(t)
    };
    for (k, r) in raw.surfs.iter().enumerate() {
        if r.ppar.values().any(|p| extended(k) || extended(p.0)) {
            notimpl!("surface {k}: parameter pickup on an extended asphere");
        }
    }
    // マルチコンフィグの PRAM（面の PARM の値）: `PRAM 面 構成 値 0 PARM の番号 …`
    for (op, p1, c, v, rest) in &raw.mce {
        if op == "PRAM" && *c == cfg {
            let (Some(k), Some(p)) = (
                usize::try_from(*p1).ok().filter(|&k| k < ns),
                rest.get(1).and_then(|x| x.parse::<i64>().ok()),
            ) else {
                invalid!("multi-configuration PRAM {p1}: bad surface or PARM number");
            };
            // 拡張データの値は [`config_xdat`] が入れる
            if p > XDAT_PARM && !raw.surfs[k].xdat.is_empty() {
                continue;
            }
            if extended(k) {
                notimpl!("surface {k}: multi-configuration PRAM on an extended asphere");
            }
            parm[k].insert(p, fv(v)?);
        }
    }
    for _ in 0..=ns {
        let mut changed = false;
        for k in 0..ns {
            for (&p, &(src, sc, off, from)) in &raw.surfs[k].ppar {
                // 別の列からのものは系を作ってから解決する（[`System::resolve_pickups`]）
                if from.is_some() {
                    continue;
                }
                let v = sc * parm[src].get(&p).copied().unwrap_or(0.0) + off;
                if parm[k].get(&p) != Some(&v) {
                    parm[k].insert(p, v);
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(parm);
        }
    }
    invalid!("parameter pickups don't converge (a loop?)")
}

/// 面の後の傾き偏心のピックアップ（after[k] = (元の面, 反転)）: 元の面の前の値と順序（反転は符号と順序が逆）。
/// ファイルの SCBD 2 の値は使わない
pub(super) fn after_tilts(sf: &mut [Surface], after: &[AfterPick]) {
    for k in 0..sf.len() {
        if let Some((src, rev)) = after[k] {
            sf[k].after = match sf[src].before {
                Some(b) if rev => After::Tilt(Tilt {
                    d: b.d.map(|v| -v),
                    order: 1 - b.order.min(1),
                }),
                Some(b) => After::Tilt(b),
                None => After::None,
            };
        }
    }
}

/// 円錐係数のピックアップ（元の面は後ろにあってもよい）
pub(super) fn conics(raw: &Raw, sf: &mut [Surface]) -> Result<()> {
    let ns = sf.len();
    for _ in 0..=ns {
        let mut changed = false;
        for k in 0..ns {
            if let Some((src, sc, off, None)) = raw.surfs[k].pkup {
                if src >= ns {
                    invalid!("surface {k}: no conic pickup source surface {src}");
                }
                let v = sc * sf[src].k + off;
                if v != sf[k].k {
                    sf[k].k = v;
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(());
        }
    }
    invalid!("conic pickups don't converge (a loop?)")
}

/// ピックアップのつながり（系に残し、パラメータを変えたときに解決し直す）。
/// 元か先の面タイプにそのパラメータがなければ、読込の値だけにする
pub(super) fn links(raw: &Raw, sf: &[Surface], after: &[AfterPick]) -> Vec<Pickup> {
    let ns = sf.len();
    let mut pickups: Vec<Pickup> = Vec::new();
    for (k, r) in raw.surfs.iter().enumerate() {
        let mut add = |src: usize, what: Kind, scale: f64, offset: f64, from: Option<Kind>| {
            pickups.push(Pickup {
                from,
                ..Pickup::new(k, src, what, scale, offset)
            })
        };
        if let Some((src, sc, off, from)) = r.pzup {
            add(src, Kind::Thick, sc, off, from);
        }
        if let Some((src, sc, off, from)) = r.pkup {
            add(src, Kind::Conic, sc, off, from);
        }
        if let Some((src, sc, from)) = r.curv_pickup {
            add(src, Kind::Curv, sc, 0.0, from);
        }
        if let Some((src, sc, from)) = r.diam_pickup {
            add(src, Kind::Semi, sc, 0.0, from);
        }
        if let Some((src, sc)) = r.mema_pickup {
            add(src, Kind::MechSemi, sc, 0.0, None);
        }
        if let Some(src) = r.glas_pickup {
            // 材料は読込で元の面のものにした。屈折率のずれ（dn・disp）も元の面に追従させる
            add(src, Kind::Dn, 1.0, 0.0, None);
            add(src, Kind::Disp, 1.0, 0.0, None);
        }
        for (&p, &(src, sc, off, from)) in &r.ppar {
            let Ok(i) = u8::try_from(p) else { continue };
            let has = |j: usize, w: Kind| match w {
                // Extended Polynomial の PARM 1・2 は形に効かない（x の断面があるのは Biconic だけ）
                Kind::Parm(_) if sf[j].typ() == SurfType::BiconicXy => sf[j].x_section().is_some(),
                Kind::Parm(i) => surf_parm(&sf[j], i).is_some(),
                _ => true,
            };
            if src < ns && has(k, Kind::Parm(i)) && has(src, from.unwrap_or(Kind::Parm(i))) {
                add(src, Kind::Parm(i), sc, off, from);
            }
        }
        if let Some((src, rev)) = after[k] {
            // 面の後の傾き偏心 = 元の面の前の傾き偏心（反転は値の符号と順序が逆）
            for i in 0..5u8 {
                pickups.push(Pickup {
                    from: Some(Kind::Before(i)),
                    ..Pickup::new(k, src, Kind::After(i), if rev { -1.0 } else { 1.0 }, 0.0)
                });
            }
        }
    }
    pickups
}

/// 厚さのピックアップ（PZUP）を値にする
fn thickness_pickups(raw: &Raw, th: &mut [f64]) -> Result<()> {
    for _ in 0..=th.len() {
        let mut changed = false;
        for (k, r) in raw.surfs.iter().enumerate() {
            if let Some((src, sc, off, None)) = r.pzup {
                // 無限大の厚さは 1e10 として掛ける（OpticStudio が書く値と同じ）
                let t = th.get(src).copied().unwrap_or(0.0);
                let v =
                    sc * if t.is_infinite() {
                        1e10f64.copysign(t)
                    } else {
                        t
                    } + off;
                if v != th[k] {
                    th[k] = v;
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(());
        }
    }
    invalid!("thickness pickups don't converge (a loop?)")
}
