//! 波面（RMS 波面）の項の値と解析的な微分、参照球への光路長の微分

use super::*;

/// 像面が平面（波面の解析的な微分の前提）
pub(super) fn flat_image(s: &System) -> bool {
    let d = &s.surfaces[s.image()];
    matches!(d.typ(), SurfType::Standard | SurfType::EvenAsph)
        && d.c == 0.0
        && d.asph().iter().all(|&a| a == 0.0)
        && d.figure().is_none()
}

/// to_ref（[`lensbench_analysis::analysis`]）の値の微分。ni は像空間の屈折率（波長 w の [`System::image_index`]）、d は (dpc, dkc, dq, dk, dopl, dni, dexpp)
#[allow(clippy::too_many_arguments)]
pub(super) fn to_ref_d(
    s: &System,
    ni: f64,
    pc: V3,
    kc: V3,
    q: V3,
    k: V3,
    d: (V3, V3, V3, V3, f64, f64, f64),
) -> f64 {
    let (dpc, dkc, dq, dk, dopl, dni, dexpp) = d;
    let expp = s.exit_pupil();
    let dd = sub(q, pc);
    let ddd = sub(dq, dpc);
    if s.afocal && s.ropd == 3 {
        return dopl;
    }
    if s.afocal {
        // opl + ni a / b、a = (pe − q)·kc、pe = 射出瞳の位置で主光線の上の点（無限遠・ROPD 0 なら pc）
        let (pe, dpe) = if exit_pupil_near(expp) && s.ropd != 0 {
            let u = (expp - pc[2]) / kc[2];
            let du = (dexpp - dpc[2]) / kc[2] - u * dkc[2] / kc[2];
            (
                add(pc, scale(kc, u)),
                add(add(dpc, scale(dkc, u)), scale(kc, du)),
            )
        } else {
            (pc, dpc)
        };
        let a = dot(sub(pe, q), kc);
        let da = dot(sub(dpe, dq), kc) + dot(sub(pe, q), dkc);
        let b = dot(k, kc);
        let db = dot(dk, kc) + dot(k, dkc);
        return dopl + dni * a / b + ni * (da / b - a * db / (b * b));
    }
    if RefSurface::far_for(s) {
        // opl − ni (q − pc)·k
        let b = dot(dd, k);
        // 射出瞳が基準なら、参照球の曲率 1/半径 は 0 でも変数で変わる（球の sag = h²/2 · 1/半径 の微分。dexpp は 1/expp の微分）
        let bend = if s.ropd == 1 {
            0.0
        } else {
            0.5 * kc[2] * (dot(dd, dd) - b * b) * dexpp
        };
        return dopl - dni * b - ni * (dot(ddd, k) + dot(dd, dk) + bend);
    }
    let sc = (expp - pc[2]) / kc[2];
    let dsc = (dexpp - dpc[2]) / kc[2] - sc * dkc[2] / kc[2];
    let (rr, sign) = (sc.abs(), if sc < 0.0 { 1.0 } else { -1.0 });
    let drr = -sign * dsc;
    // 値（RefSurface::opl）と同じく、中心から球までの分 ∓ni·半径 を除いた光路長 opl + ni (±sag − b)、sag = R − √(R² − h²)
    // を微分する（どの光線にも同じ分なので差には残らず、含めると半径が大きいときに差の桁が落ちる）
    let b = dot(dd, k);
    let db = dot(ddd, k) + dot(dd, dk);
    let h2 = dot(dd, dd) - b * b;
    let dh2 = 2.0 * (dot(dd, ddd) - b * db);
    let root = (rr * rr - h2).sqrt();
    if !(root > 0.0) {
        // 球に届かない光線（値は NaN で、使われない）
        return dopl;
    }
    let sag = h2 / (rr + root);
    let dsag = 0.5 * dh2 / root - drr * sag / root;
    dopl + dni * (sign * sag - b) + ni * (sign * dsag - db)
}

/// 着地点の微分 g（[x, y, l, m]）と光路長の微分 go から、平面の像面での (dq, dk, dopl)。
/// 光路長は開始を固定した微分: 端点を固定した微分 + n (l dx + m dy)
pub(super) fn ray_d(ni: f64, lmn: V3, g: &[f64], go: f64) -> (V3, V3, f64) {
    let dq = [g[0], g[1], 0.0];
    let dn = -(lmn[0] * g[2] + lmn[1] * g[3]) / lmn[2];
    let dk = [g[2], g[3], dn];
    (dq, dk, go + ni * (lmn[0] * g[0] + lmn[1] * g[1]))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn wfe_term(
    s: &System,
    field: FieldSel,
    wave: Option<usize>,
    (rings, quad): (usize, Quad),
    reference: RmsRef,
    dp: Option<&Dp>,
    pc: Option<&PupilCache>,
    keep: bool,
) -> Result<TermOut> {
    let ps = dp.map(|d| d.ps);
    let (pg, wts) = apodized_gauss(s, field, rings, quad, true)?;
    let (px, py, wts) = (&pg.0, &pg.1, &wts);
    let n = px.len();
    let ws = waves(s, wave);
    let rec = ps.is_some();
    let np = ps.map_or(0, |p| p.len());
    // 波長の重み（rms() と同じ: 単色は 1、多色は波長の重みで平均）
    let kw: Vec<f64> = ws
        .iter()
        .map(|&w| if ws.len() == 1 { 1.0 } else { s.weights[w] })
        .collect();
    let ksum: f64 = kw.iter().sum();
    // 近軸の量の微分（射出瞳の位置・像空間の屈折率）
    let par_d: Vec<(f64, Vec<f64>)> = match ps {
        Some(ps) => ps
            .iter()
            .map(|&p| {
                let pd = pupil_d(s, p, pc)?;
                Ok((pd.de, ws.iter().map(|&w| pd.dn(w)).collect()))
            })
            .collect::<Result<_>>()?,
        None => Vec::new(),
    };
    let m = ws.len() * n;
    let mut r = vec![0.0; m];
    let mut jac = ps.map(|_| vec![0.0; m * np]);
    // sweep::rms と同じ定義（OpticStudio の RMS 波面）: 単色は自波長の主光線、多色は主波長の主光線を参照球の中心に。
    // chief は波長ごとのピストンを、centroid はそれに加えて方向余弦の差 (L − Lc, M − Mc) の係数（多色は全波長で共通、
    // Lc は参照の主光線）を、波長の重みも入れた重み付き最小二乗で除く
    let poly = wave.is_none();
    let nw = ws.len();
    let nt = if reference == RmsRef::Centroid { 2 } else { 0 };
    let nu = nw + nt;
    // 有効な光線ごと: (波長 k, 光線 i, OPD, L − Lc, M − Mc, 波長の中の重み q)
    let mut rows: Vec<(usize, usize, f64, f64, f64, f64)> = Vec::with_capacity(m);
    // 微分（rows と同じ順、行ごとに np 個を 1 本の配列に）: dOPD・d(L − Lc)・d(M − Mc)。光線ごとに Vec を作らない
    // （確保が多いと、wasm のスレッドでは確保の鍵の取り合いで並列が効かない）
    let (mut d0, mut d1, mut d2): (Vec<f64>, Vec<f64>, Vec<f64>) =
        (Vec::new(), Vec::new(), Vec::new());
    // 波長ごとに並列（結果は波長の順に並べる）
    let kws: Vec<(usize, usize)> = ws.iter().copied().enumerate().collect();
    type Row = (usize, usize, f64, f64, f64, f64);
    type DRows = (Vec<f64>, Vec<f64>, Vec<f64>);
    let per: Vec<(Vec<Row>, DRows)> = par::try_map(&kws, |&(k, w)| -> Result<_> {
        let mut rows: Vec<Row> = Vec::with_capacity(n);
        let mut drows: DRows = (Vec::new(), Vec::new(), Vec::new());
        // 値は列（位置・方向・光路長・理想レンズの位相）で読む。微分が要るときだけ記録つきの Trace も持つ
        let wr = if poly { s.primary } else { w };
        let (b, bc, bp, tr) = if rec {
            let (t, b) = trace_pupil_rec(s, field, px, py, w, keep, Cols::WAVE)?;
            let (tc, bc) = trace_pupil_rec(s, field, &[0.0], &[0.0], w, false, Cols::WAVE)?;
            let (tp, bp) = if wr == w {
                (tc.clone(), bc.clone())
            } else {
                trace_pupil_rec(s, field, &[0.0], &[0.0], wr, false, Cols::WAVE)?
            };
            (b, bc, bp, Some((t, tc, tp)))
        } else {
            let b = trace_pupil_cols(s, field, px, py, w, keep, Cols::WAVE)?;
            let bc = trace_pupil_cols(s, field, &[0.0], &[0.0], w, false, Cols::WAVE)?;
            let bp = if wr == w {
                bc.clone()
            } else {
                trace_pupil_cols(s, field, &[0.0], &[0.0], wr, false, Cols::WAVE)?
            };
            (b, bc, bp, None)
        };
        let (cxyz, clmn) = (bc.xyz[0], bc.lmn[0]);
        let (pc, kc) = (bp.xyz[0], bp.lmn[0]);
        let to = ref_opl(s, w, pc, kc);
        let lc = to(cxyz, clmn, bc.opl[0]) + bc.lens_opd[0];
        let wl = s.wave(w).mm();
        let opd: Vec<f64> = (0..b.len())
            .map(|i| (lc - (to(b.xyz[i], b.lmn[i], b.opl[i]) + b.lens_opd[i])) / wl)
            .collect();
        lensbench_core::opd::check_reference(s, (pc, kc), &opd, |i| b.ok(i))?;
        let idx: Vec<usize> = (0..n).filter(|&i| b.ok(i) && opd[i].is_finite()).collect();
        let sw: f64 = idx.iter().map(|&i| wts[i]).sum();
        if idx.is_empty() || !(sw > 0.0) {
            invalid!("no valid rays (all vignetted)");
        }
        for &i in &idx {
            // アフォーカルの傾きの基底は瞳座標（sweep::rms と同じ）
            let (bl, bm) = if s.afocal {
                (px[i], py[i])
            } else {
                (b.lmn[i][0] - kc[0], b.lmn[i][1] - kc[1])
            };
            rows.push((k, i, opd[i], bl, bm, wts[i] / sw));
        }
        if let (Some(dp), Some((t, tc, tp))) = (dp, tr.as_ref()) {
            let c = &tc.rays[0];
            if t.rays
                .iter()
                .chain(&tc.rays)
                .chain(&tp.rays)
                .any(|x| x.lens_opd != 0.0)
            {
                invalid!("a system with an ideal lens");
            }
            let ni = s.image_index(w);
            let z: (&[f64], &[f64]) = (&[0.0], &[0.0]);
            let (gl, go) = dp.land_opl(s, t, field, (px, py), w, true, Sel::All)?;
            let (glc, goc) = dp.land_opl(s, tc, field, z, w, true, Sel::All)?;
            let (glp, gop) = if wr == w {
                (glc.clone(), goc.clone())
            } else {
                dp.land_opl(s, tp, field, z, wr, true, Sel::All)?
            };
            let nr = s.image_index(wr);
            let nd = idx.len() * np;
            let mut d: DRows = (vec![0.0; nd], vec![0.0; nd], vec![0.0; nd]);
            // 光線ごとの to_ref_d は微分について線形: 光線の (dx, dy, dl, dm, dOPL) の係数 5 個と、変数ごとの量
            // (dpc 3, dkc 3, dni, dexpp) の係数 8 個を先に求め、変数ごとには内積だけ
            let lin = |x: &lensbench_core::trace::RayOut| -> [f64; 13] {
                let mut cf = [0.0; 13];
                for (u, c) in cf.iter_mut().enumerate() {
                    let (mut dpc, mut dkc, mut dq, mut dk, mut dop, mut dni, mut dex) =
                        ([0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], 0.0, 0.0, 0.0);
                    if u < 5 {
                        let mut g = [0.0; 4];
                        let mut go = 0.0;
                        if u < 4 {
                            g[u] = 1.0;
                        } else {
                            go = 1.0;
                        }
                        (dq, dk, dop) = ray_d(ni, x.lmn, &g, go);
                    } else if u < 8 {
                        dpc[u - 5] = 1.0;
                    } else if u < 11 {
                        dkc[u - 8] = 1.0;
                    } else if u == 11 {
                        dni = 1.0;
                    } else {
                        dex = 1.0;
                    }
                    *c = to_ref_d(
                        s,
                        ni,
                        pc,
                        kc,
                        x.xyz,
                        x.lmn,
                        (dpc, dkc, dq, dk, dop, dni, dex),
                    );
                }
                cf
            };
            let cfs: Vec<[f64; 13]> = if np >= 13 {
                idx.iter().map(|&i| lin(&t.rays[i])).collect()
            } else {
                Vec::new()
            };
            for q in 0..np {
                let (de, ref dn) = par_d[q];
                // 参照の主光線（参照球の中心）と、この波長の主光線
                let (dpc, dkc, _) = ray_d(nr, kc, &glp[q * 4..q * 4 + 4], gop[q]);
                let (dqc, dkc_w, doc) = ray_d(ni, c.lmn, &glc[q * 4..q * 4 + 4], goc[q]);
                let dlc = to_ref_d(
                    s,
                    ni,
                    pc,
                    kc,
                    c.xyz,
                    c.lmn,
                    (dpc, dkc, dqc, dkc_w, doc, dn[k], de),
                );
                let pq = [dpc[0], dpc[1], dpc[2], dkc[0], dkc[1], dkc[2], dn[k], de];
                for (j, &i) in idx.iter().enumerate() {
                    let x = &t.rays[i];
                    let gi = &gl[(i * np + q) * 4..(i * np + q) * 4 + 4];
                    let dl = if np >= 13 {
                        let cf = &cfs[j];
                        let mut v = 0.0;
                        for u in 0..4 {
                            v += cf[u] * gi[u];
                        }
                        v += cf[4] * go[i * np + q];
                        for u in 0..8 {
                            v += cf[5 + u] * pq[u];
                        }
                        v
                    } else {
                        let (dq, dk, dop) = ray_d(ni, x.lmn, gi, go[i * np + q]);
                        to_ref_d(
                            s,
                            ni,
                            pc,
                            kc,
                            x.xyz,
                            x.lmn,
                            (dpc, dkc, dq, dk, dop, dn[k], de),
                        )
                    };
                    d.0[j * np + q] = (dlc - dl) / wl;
                    if !s.afocal {
                        d.1[j * np + q] = gi[2] - dkc[0];
                        d.2[j * np + q] = gi[3] - dkc[1];
                    }
                }
            }
            drows = d;
        }
        Ok((rows, drows))
    })?;
    for (r, d) in per {
        rows.extend(r);
        d0.extend(d.0);
        d1.extend(d.1);
        d2.extend(d.2);
    }
    // 当てはめの基底（未知数: 波長ごとのピストン nw 個 + 傾き nt 個）。光線ごとの nu 個を 1 本の配列に並べる
    // 区切りの長さ（未知数がない = 波長が 0 個のときは光線もなく、配列は空。長さ 0 では区切れないので 1 に）
    let nc = nu.max(1);
    let mut bs = vec![0.0; rows.len() * nu];
    for (row, b) in rows.iter().zip(bs.chunks_exact_mut(nc)) {
        b[row.0] = 1.0;
        if nt == 2 {
            b[nw] = row.3;
            b[nw + 1] = row.4;
        }
    }
    let basis = |j: usize| -> &[f64] { &bs[j * nu..(j + 1) * nu] };
    // 正規方程式（g は nu × nu を行ごとに並べる。足す順・積の順は光線ごと・a ごと・c ごとのまま）
    let top = kw.iter().copied().fold(0.0, f64::max);
    // 当てはめの重み（波長の重み × 波長の中の重み）
    let fw: Vec<f64> = rows.iter().map(|row| kw[row.0] / top * row.5).collect();
    let mut gf = vec![0.0; nu * nu];
    let mut v = vec![0.0; nu];
    for ((row, &w), b) in rows.iter().zip(&fw).zip(bs.chunks_exact(nc)) {
        for ((va, ga), &ba) in v.iter_mut().zip(gf.chunks_exact_mut(nc)).zip(b) {
            let qa = w * ba;
            *va += qa * row.2;
            for (gc, &bc) in ga.iter_mut().zip(b) {
                *gc += qa * bc;
            }
        }
    }
    let g: Vec<Vec<f64>> = gf.chunks_exact(nc).map(<[f64]>::to_vec).collect();
    let cf = lensbench_core::linalg::solve_or_zero(g.clone(), v);
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let e: Vec<f64> = rows
        .iter()
        .zip(bs.chunks_exact(nc))
        .map(|(row, b)| row.2 - dot(b, &cf))
        .collect();
    let amp: Vec<f64> = rows
        .iter()
        .map(|row| (kw[row.0] / ksum * row.5).sqrt())
        .collect();
    for (j, row) in rows.iter().enumerate() {
        r[row.0 * n + row.1] = amp[j] * e[j];
    }
    if let Some(jm) = jac.as_mut() {
        // e = y − B c、c = G⁻¹ Bᵀ Q y の微分:
        // de = (dy − dB c) − B dc、dc = G⁻¹ (dBᵀ Q e + Bᵀ Q (dy − dB c))
        for q in 0..np {
            let dbc = |j: usize| -> f64 {
                if nt == 2 {
                    d1[j * np + q] * cf[nw] + d2[j * np + q] * cf[nw + 1]
                } else {
                    0.0
                }
            };
            let u: Vec<f64> = (0..rows.len()).map(|j| d0[j * np + q] - dbc(j)).collect();
            let mut rhs = vec![0.0; nu];
            for (j, &w) in fw.iter().enumerate() {
                for a in 0..nu {
                    rhs[a] += w * basis(j)[a] * u[j];
                }
                if nt == 2 {
                    rhs[nw] += w * d1[j * np + q] * e[j];
                    rhs[nw + 1] += w * d2[j * np + q] * e[j];
                }
            }
            let dc = lensbench_core::linalg::solve_or_zero(g.clone(), rhs);
            for (j, row) in rows.iter().enumerate() {
                jm[(row.0 * n + row.1) * np + q] = amp[j] * (u[j] - dot(basis(j), &dc));
            }
        }
    }
    Ok((r, jac))
}
