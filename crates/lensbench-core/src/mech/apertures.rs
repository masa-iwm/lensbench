//! 機構部品の穴と壁を、.zmx に書く開口のダミー面にする（[`as_apertures`]）

use super::*;

/// 前の面と次の面が共軸につながる隙間。軸に沿った距離は `o` から測る
struct Gap {
    /// 前の面
    from: usize,
    /// 前の面の頂点（無限遠の物体では、最初の面の頂点）
    o: V3,
    /// 局所の x・y・z 軸
    ax: [V3; 3],
    /// 隙間の距離の範囲 [小さい方, 大きい方]
    range: [f64; 2],
    /// 次の面までの距離
    end: f64,
    /// 光の進む向き（+1 か −1、厚さ 0 は 0）
    dir: f64,
    /// 次の面
    next: usize,
}

impl Gap {
    fn new(from: usize, o: V3, ax: [V3; 3], t: f64, next: usize) -> Gap {
        Gap {
            from,
            o,
            ax,
            range: [t.min(0.0), t.max(0.0)],
            end: t,
            dir: if t == 0.0 { 0.0 } else { t.signum() },
            next,
        }
    }

    /// 手前に限りの無い、物体から面 `next` までの隙間（無限遠の物体、面 `next` の先の点へ集まる光）
    fn lead(o: V3, ax: [V3; 3], end: f64, next: usize) -> Gap {
        Gap {
            from: 0,
            o,
            ax,
            range: [f64::NEG_INFINITY, end],
            end,
            dir: 1.0,
            next,
        }
    }
}

/// 穴の端の面を置く所（[`as_apertures`]）
struct EndPlane {
    /// 前の面（この面の後ろの隙間に置く）
    gap: usize,
    /// 前の面の頂点から軸に沿った距離（前の面の厚さと同じ向き）
    d: f64,
    radius: f64,
    /// 前の面の局所座標での偏心
    dx: f64,
    dy: f64,
    label: String,
    /// 閉じた壁（円板の遮蔽。半径 `radius` の内側を切る）
    disc: bool,
}

/// 穴の端の平面が面の頂点の上にあって前後 2 つの隙間 a・b に入るとき、どちらに置くかを決める。lensbench の判定
/// （[`segment_clipped`]）で頂点の平面を横切るのは、穴の向きに依らず、穴の縁での面の矢高が光の進む向き
/// （前の隙間の厚さの向き）に出ていれば面の前の線分、逆なら後ろの線分なので、前の隙間の終わりか後ろの隙間の
/// 始まりの一方を返す（平らな面は後ろの隙間の始まり）。縁の矢高の向きがそろわない面と鏡は決めない（None）。
/// .zmx の面は設計の形で書くので、面の誤差は入れない
fn on_vertex(s: &System, gaps: &[Gap], a: EndPlane, b: EndPlane) -> Option<EndPlane> {
    let d = &s.surfaces[b.gap];
    let ga = gaps.iter().find(|g| g.from == a.gap)?;
    let axk = gaps.iter().find(|g| g.from == b.gap)?.ax[2];
    if d.is_mirror() || ga.dir == 0.0 {
        return None;
    }
    // 面の局所の z を光の進む向き（前の隙間の軸 × 厚さの符号）に直す
    let k = dot(axk, ga.ax[2]) * ga.dir;
    let tol = 1e-12 * (1.0 + b.radius);
    let h: Vec<f64> = (0..16)
        .map(|i| {
            let th = i as f64 * std::f64::consts::TAU / 16.0;
            let (x, y) = (b.dx + b.radius * th.cos(), b.dy + b.radius * th.sin());
            d.nominal().sag(x, y).0 * k
        })
        .collect();
    if h.iter().any(|v| !v.is_finite()) {
        None
    } else if h.iter().all(|&v| v <= tol) {
        Some(b)
    } else if h.iter().all(|&v| v >= -tol) {
        Some(a)
    } else {
        None
    }
}

/// 穴の端の平面が入る隙間 `hits`（光の通る順）のうち、面を置く所と、置く所を決められなかった端が鏡の頂点の上か・
/// ほかの面の頂点の上か。同じ隙間の並びを 2 回以上通る系（往復）では、どの回にも置く。続いた隙間の境の頂点の上なら、
/// どちらか 1 つに置く（[`on_vertex`]）
fn places(s: &System, gaps: &[Gap], hits: Vec<EndPlane>) -> (Vec<EndPlane>, [bool; 2]) {
    let gap = |e: &EndPlane| gaps.iter().find(|g| g.from == e.gap).expect("gap of a hit");
    let mut runs: Vec<Vec<EndPlane>> = Vec::new();
    for e in hits {
        let joined = runs.last().and_then(|r| r.last()).is_some_and(|p| {
            let g = gap(p);
            g.next == e.gap && (p.d - g.end).abs() <= 1e-9 && e.d.abs() <= 1e-9
        });
        match runs.last_mut() {
            Some(r) if joined => r.push(e),
            _ => runs.push(vec![e]),
        }
    }
    let mut out = Vec::new();
    let mut undecided = [false; 2];
    for mut r in runs {
        let mirror = r.iter().skip(1).any(|e| s.surfaces[e.gap].is_mirror());
        let at = match (r.pop(), r.pop()) {
            (Some(a), None) => Some(a),
            (Some(b), Some(a)) if r.is_empty() => on_vertex(s, gaps, a, b),
            _ => None,
        };
        match at {
            Some(e) => out.push(e),
            None => undecided[usize::from(!mirror)] = true,
        }
    }
    (out, undecided)
}

/// 面 j（物体面 0 も）の後ろの隙間の媒質を持つ面（鏡・座標ブレークは前の媒質のまま）
fn medium(s: &System, j: usize) -> Option<&crate::surface::Surface> {
    (0..=j)
        .rev()
        .map(|k| &s.surfaces[k])
        .find(|d| !d.is_mirror() && !d.is_coord_break())
}

/// 部品で切る系 `s` と、穴と壁を開口の面にした系 `out`（[`as_apertures`]）で、切れるかどうかが違う光線の数と追った数
/// （全視野・主波長、瞳の格子）。壁を斜めに横切る光・穴の中に面がある玉など、端の開口では表せない所があると違う。
/// 追えない系は None
pub fn cut_differences(s: &System, out: &System) -> Option<(usize, usize)> {
    // 細い棒や縁のわずかなケラレも拾えるだけ細かく取る（書き出しのときに 1 度だけ追う）
    let (px, py) = crate::opd::pupil_grid(101);
    let cut = |s: &System, f: usize| -> Option<Vec<bool>> {
        let t = s
            .try_trace(FieldSel::Index(f), &px, &py, None, None, false)
            .ok()?;
        let dead = |r: &crate::trace::RayOut| r.vig != 0 || r.status.surf().is_some();
        Some(t.rays.iter().map(dead).collect())
    };
    let mut n = 0;
    for f in 0..s.fields.len() {
        let (a, b) = (cut(s, f)?, cut(out, f)?);
        n += a.iter().zip(&b).filter(|(x, y)| x != y).count();
    }
    Some((n, px.len() * s.fields.len()))
}

/// 機構部品の穴を、穴の両端（z0・z1）の平面に置いた円形開口（半径 = 穴の半径）のダミー面にした系と注意
/// （OpticStudio には機構部品が無いので、.zmx に書くときに使う）。面は端の平面が通る隙間（前の面の軸に沿う隙間で、
/// 部品の軸が隙間の軸と平行なもの）に入れて隙間の厚さを分ける。偏心は開口の偏心にする。返す系に機構部品は無い。
///
/// 面と面の間の直線の上の x² + y² の最大は z の範囲の端なので、穴の中に光学面が無い隙間では端の 2 面の判定は
/// [`segment_clipped`] と同じ。穴の中に光学面があると（玉を保持する部品）、その面の交点での判定は落ちる。
/// 閉じた壁（[`MechPart::closed`]）は、隙間と重なる範囲の真ん中の平面に外形の半径の円板の遮蔽を置く（角の部品の四隅は切らない）。
/// 部品の外形の外を通る光線も開口の面では切れる。隙間の軸が外形の外を通る隙間（折った光路のほかの腕）には置かない。
/// 端が面の頂点の上にあれば前後の隙間の一方に置く（`on_vertex`）。往復などで同じ所を 2 回以上通る系では、どの回の隙間にも
/// 置く。分けた隙間の厚さを決める・元にするピックアップとソルブは値にして注意を返す（分けた前の長さだけを写さないように）。
/// 置けない端（部品が隙間の軸に対して傾いている・どの隙間にも無い・頂点の上で面の矢高の向きがそろわない・鏡の頂点の上・
/// 屈折率分布の媒質の中・マルチコンフィグの系）は書かずに注意を返す
pub fn as_apertures(s: &System) -> Result<(System, Vec<String>)> {
    let mut notes = Vec::new();
    if s.mechanics.is_empty() {
        return Ok((s.clone(), notes));
    }
    // 間隔を面で区切るので、戻りの関係は値にしてから
    let s = &s.without_place_returns()?;
    let mut out = s.clone();
    if s.configs.is_some() {
        notes.push(format!(
            "{} mechanical parts were not written (a multi-configuration system)",
            s.mechanics.len()
        ));
    } else {
        let fr = s.frames();
        let mut gaps: Vec<Gap> = Vec::new();
        let idx: Vec<usize> = (1..=s.image())
            .filter(|&j| !s.surfaces[j].ignore && fr.surf[j].is_some())
            .collect();
        for w in idx.windows(2) {
            let (j, k) = (w[0], w[1]);
            let (fj, fk) = (fr.surf[j].expect("frame"), fr.surf[k].expect("frame"));
            let ax = [col(&fj.r, 0), col(&fj.r, 1), col(&fj.r, 2)];
            let t = s.surfaces[j].t;
            let end = add(fj.o, crate::math::scale(ax[2], t));
            if t.is_finite() && norm(sub(end, fk.o)) < 1e-9 * (1.0 + t.abs()) {
                gaps.push(Gap::new(j, fj.o, ax, t, k));
            }
        }
        // 物体から最初の面まで。隙間の並びは光の通る順なので先頭に入れる
        if let Some(&k) = idx.first() {
            let axes = |f: &crate::system::Frame| [0, 1, 2].map(|i| col(&f.r, i));
            let t = s.surfaces[0].t;
            let gap = match (&fr.surf[0], &fr.surf[k]) {
                _ if s.infinite() => Some(Gap::lead(fr.obj.o, axes(&fr.obj), 0.0, k)),
                (Some(f0), Some(fk)) => {
                    let ax = axes(f0);
                    let end = add(f0.o, crate::math::scale(ax[2], t));
                    (norm(sub(end, fk.o)) < 1e-9 * (1.0 + t.abs())).then(|| {
                        if t < 0.0 {
                            Gap::lead(f0.o, ax, t, k)
                        } else {
                            Gap::new(0, f0.o, ax, t, k)
                        }
                    })
                }
                _ => None,
            };
            if let Some(g) = gap {
                gaps.insert(0, g);
            }
        }
        // 屈折率分布は面が持つので、媒質の途中に面を足せない
        let graded = |j: usize| medium(s, j).is_some_and(|d| d.grin().is_some());
        let mut planes: Vec<EndPlane> = Vec::new();
        for p in &s.mechanics {
            let frame = p.frame(s)?;
            let (o, m) = frame;
            let n = col(&m, 2);
            let outline = p.outline();
            let along = |ax: &[V3; 3]| dot(n, ax[2]).abs() > 1.0 - 1e-9;
            for b in &p.bores {
                for (z, end) in [(b.z0, "z0"), (b.z1, "z1")] {
                    let q = add(o, crate::math::scale(n, z));
                    let label = format!("MECH {} {end}", p.name);
                    // 部品の軸と平行で、平面が隙間の中にある隙間
                    let hits: Vec<EndPlane> = gaps
                        .iter()
                        .filter(|g| along(&g.ax))
                        .filter_map(|g| {
                            let ax = &g.ax;
                            let v = sub(q, g.o);
                            let d = dot(v, ax[2]);
                            // 隙間の軸が部品の外形の外を通る（折った光路のほかの腕）
                            let c = sub(crate::math::scale(ax[2], d), v);
                            if !outline.contains(dot(c, col(&m, 0)), dot(c, col(&m, 1))) {
                                return None;
                            }
                            let [lo, hi] = g.range;
                            (lo - 1e-9..=hi + 1e-9).contains(&d).then(|| EndPlane {
                                gap: g.from,
                                d: d.clamp(lo, hi),
                                radius: b.radius,
                                dx: dot(v, ax[0]),
                                dy: dot(v, ax[1]),
                                label: label.clone(),
                                disc: false,
                            })
                        })
                        .collect();
                    if hits.is_empty() {
                        notes.push(format!(
                            "the bore end {} of mechanical part {} was not written (no surface gap along the part axis holds it)",
                            z, p.name
                        ));
                    }
                    let (at, [mirror, vertex]) = places(s, &gaps, hits);
                    if at.iter().any(|e| graded(e.gap)) {
                        notes.push(format!(
                            "the bore end {} of mechanical part {} was not written (it lies in a gradient-index medium)",
                            z, p.name
                        ));
                    }
                    planes.extend(at.into_iter().filter(|e| !graded(e.gap)));
                    if mirror {
                        notes.push(format!(
                            "the bore end {} of mechanical part {} was not written (it lies on the vertex of a mirror)",
                            z, p.name
                        ));
                    }
                    if vertex {
                        notes.push(format!(
                            "the bore end {} of mechanical part {} was not written (it lies on the vertex of a surface that crosses its plane)",
                            z, p.name
                        ));
                    }
                }
            }
            // 閉じた壁: 隙間と重なる範囲の真ん中の平面に、外形の大きさの円板の遮蔽を置く（往復で壁の中を 2 回以上横切る系は、
            // どの回にも）。部品の軸と平行な隙間が無ければ書けない
            for [z0, z1] in p.closed() {
                let tilted = !gaps.iter().any(|g| along(&g.ax));
                let mut dark = false;
                for g in &gaps {
                    let (j, ax, [g0, g1]) = (g.from, &g.ax, g.range);
                    let v = sub(o, g.o);
                    if !along(ax) {
                        continue;
                    }
                    let at = |z: f64| dot(add(v, crate::math::scale(n, z)), ax[2]);
                    let lo = at(z0).min(at(z1)).max(g0);
                    let hi = at(z0).max(at(z1)).min(g1);
                    if hi - lo > 2.0 * CLOSED_TOL && graded(j) {
                        dark = true;
                    } else if hi - lo > 2.0 * CLOSED_TOL {
                        planes.push(EndPlane {
                            gap: j,
                            d: 0.5 * (lo + hi),
                            radius: p.outer(),
                            dx: dot(v, ax[0]),
                            dy: dot(v, ax[1]),
                            label: format!("MECH {} closed", p.name),
                            disc: true,
                        });
                    }
                }
                if dark {
                    notes.push(format!(
                        "the closed section of mechanical part {} was not written (it lies in a gradient-index medium)",
                        p.name
                    ));
                }
                if tilted {
                    notes.push(format!(
                        "the closed section of mechanical part {} was not written (a surface gap crosses it at an angle to the part axis)",
                        p.name
                    ));
                }
            }
        }
        // 面を置く隙間は 2 つ以上に分かれるので、その厚さを決める・元にするピックアップとソルブは値にする
        let split = |j: usize| planes.iter().any(|e| e.gap == j);
        let thick = crate::param::Kind::Thick;
        let mut fixed: Vec<usize> = Vec::new();
        out.edit(|r| {
            r.pickups.retain(|q| {
                let keep = !(q.what == thick && split(q.dst)
                    || q.from.unwrap_or(q.what) == thick && split(q.src));
                if !keep {
                    fixed.push(q.dst);
                }
                keep
            });
            r.solves.retain(|q| {
                let keep = !(q.kind.param_kind() == thick
                    && (split(q.surf) || q.kind.other_surface().is_some_and(split)));
                if !keep {
                    fixed.push(q.surf);
                }
                keep
            });
            Ok(())
        })?;
        if !fixed.is_empty() {
            fixed.sort_unstable();
            fixed.dedup();
            let v: Vec<String> = fixed.iter().map(|j| j.to_string()).collect();
            notes.push(format!(
                "pickups and solves of surfaces {} were written as values (they depend on surface gaps split by the apertures of mechanical parts)",
                v.join(", ")
            ));
        }
        // 後ろの隙間から入れる（前の面の番号が変わらない）。隙間の中は前の面から近い順
        let dir = |j: usize| gaps.iter().find(|g| g.from == j).map_or(1.0, |g| g.dir);
        planes.sort_by(|a, b| {
            let along = |e: &EndPlane| e.d * dir(e.gap);
            b.gap.cmp(&a.gap).then(along(a).total_cmp(&along(b)))
        });
        let mut i = 0;
        while i < planes.len() {
            let j = planes[i].gap;
            let group: Vec<&EndPlane> = planes[i..].iter().take_while(|e| e.gap == j).collect();
            i += group.len();
            let end = gaps.iter().find(|g| g.from == j).map_or(0.0, |g| g.end);
            let mat = medium(s, j).map_or(crate::surface::Material::Air, |d| d.mat.clone());
            for (k, e) in group.iter().enumerate() {
                let next = group.get(k + 1).map_or(end, |x| x.d);
                let d = crate::surface::Surface {
                    t: next - e.d,
                    comment: e.label.clone(),
                    mat: mat.clone(),
                    semi: e.radius,
                    ap: if e.disc {
                        crate::surface::Aperture::Obsc {
                            min: 0.0,
                            max: e.radius,
                            dx: e.dx,
                            dy: e.dy,
                        }
                    } else {
                        crate::surface::Aperture::Circular {
                            min: 0.0,
                            max: e.radius,
                            dx: e.dx,
                            dy: e.dy,
                            hdx: 0.0,
                            hdy: 0.0,
                        }
                    },
                    ..Default::default()
                };
                out.insert_surface(j + 1 + k, d)?;
            }
            let first = group[0].d;
            // 無限遠の物体は無限遠のまま
            if s.surfaces[j].t.is_finite() {
                out.edit(|r| {
                    r.surfaces[j].t = first;
                    Ok(())
                })?;
            }
        }
    }
    out.edit(|r| {
        r.mechanics.clear();
        Ok(())
    })?;
    Ok((out, notes))
}
