//! 往復する系（鏡の `back`・光束の `turn`）で同じ面を 2 回以上たどるとき、2 回目からの面を最初にたどった面へ
//! ピックアップでつなぐ。展開した系の面のパラメータ（曲率・厚さ・屈折率のずれ・面の前の偏心など）を変えても、
//! 物理的に 1 つの面は 1 つの値のまま（最適化・公差・勾配で往路と復路が別の面にならない）

use super::*;
use crate::splitter::BsFace;
use lensbench_core::biconic::MAX_TERMS;
use lensbench_core::freeform::ZernSag;
use lensbench_core::param::Kind;
use lensbench_core::pickup::Pickup;
use std::collections::BTreeSet;

/// 面の形・置き方の量（同じ面の別のたどりでも同じ値。座標は鏡で裏返らないので符号も同じ）
fn shape_kinds(a: &Surface, b: &Surface) -> Vec<Kind> {
    let mut v = vec![Kind::Curv, Kind::Conic];
    v.extend(
        (0..=u8::MAX)
            .filter(|&i| a.parm(i).is_some() && b.parm(i).is_some())
            // x の断面を別に持たないバイコーニックは、x が y に従う（つなぐと断面が分かれる）
            .filter(|_| a.typ() != SurfType::BiconicXy || a.x_section().is_some())
            .map(Kind::Parm),
    );
    // Zernike の項の係数・XY 多項式の項（PARM でなく項の並びに持つので別に）。まだ無い項も変数にできるので、置ける数の全部を結ぶ
    if let (Some(za), Some(zb)) = (a.zern(), b.zern()) {
        let n = ZernSag::max_terms(za.fringe && zb.fringe);
        v.extend((1..=n as u16).map(Kind::Zern));
    }
    if a.xy().is_some() && b.xy().is_some() {
        v.extend((0..MAX_TERMS as u8).map(Kind::Xy));
    }
    if a.bin1().is_some() && b.bin1().is_some() {
        v.extend((0..MAX_TERMS as u8).map(Kind::Phase));
    }
    // 面の誤差（持っていない値は、値が無いので結ばない）
    if a.figure_error.is_some() && b.figure_error.is_some() {
        v.extend([Kind::ErrSize, Kind::ErrScale, Kind::ErrAngle]);
        let terms = |d: &Surface| Some(d.figure_error.as_ref()?.added()?.fringe);
        if let (Some(fa), Some(fb)) = (terms(a), terms(b)) {
            v.extend((1..=ZernSag::max_terms(fa && fb) as u16).map(Kind::ErrTerm));
        }
    }
    if !a.is_coord_break() && !b.is_coord_break() {
        v.extend((0..5).map(Kind::Before));
    }
    v
}

/// 面 j の、ブロックの中の面の番号（座標ブレークは数えない）。光束の `turn` で玉の中をたどった面は覚えた番号、
/// ほかは往路で何番目か（復路は逆順なので、往路の面の数 nf から引く）
fn local(o: &SurfOrigin, nf: Option<usize>) -> Option<usize> {
    let f = o.face.as_ref()?;
    if f.cb {
        return None;
    }
    if let Some((k, _)) = o.part {
        return Some(k);
    }
    if !f.back {
        return Some(f.index);
    }
    nf?.checked_sub(f.index + 1)
}

/// ブロックごとの往路（1 回目）の面の数
fn forward_faces(map: &[SurfOrigin]) -> HashMap<&NodePath, usize> {
    let mut nf = HashMap::new();
    for f in map.iter().filter(|o| o.part.is_none()) {
        if let Some(f) = f.face.as_ref().filter(|f| !f.cb && !f.back && f.pass == 0) {
            *nf.entry(&f.node).or_insert(0) += 1;
        }
    }
    nf
}

/// 範囲が何の玉か（[`join_lenses`] で同じ玉を探す鍵）
#[derive(PartialEq, Eq, Hash)]
enum Lens<'a> {
    /// ブロックの面の並び（逆順にたどっても同じ）
    Faces(Vec<(&'a NodePath, usize)>),
    /// BS（たどる道ごとに違う面を通るので、面によらない）
    Splitter(&'a str),
}

/// 読込で作る玉（lens1 …）のうち、同じ玉の 2 回目からの範囲を、最初の範囲の玉にまとめる（1 つの玉が通る範囲を全部持つ。
/// 偏心・傾きが往きと戻りの両方を動かす）。残す玉の名前は変えない。同じ玉: 面の並びが、同じブロックの同じ面の順か、その逆。
/// BS は剛体なので、通る面が違っても同じ BS なら 1 つの玉で、ガラスを通らずに分ける面で反射しただけの回も範囲に入れる
pub(crate) fn join_lenses(units: &mut Vec<lensbench_core::units::Unit>, map: &[SurfOrigin]) {
    let nf = forward_faces(map);
    let lens = |[a, b]: [usize; 2]| -> Option<Lens> {
        let v = map.get(a..=b)?;
        let faces = || v.iter().filter(|o| !o.face.as_ref().is_some_and(|f| f.cb));
        if let Some(bs) = faces().next()?.bs.as_ref() {
            let same = |o: &SurfOrigin| o.bs.as_ref().is_some_and(|x| x.key == bs.key);
            return faces().all(same).then_some(Lens::Splitter(&bs.key));
        }
        let mut v = Vec::new();
        for o in faces() {
            let f = o.face.as_ref()?;
            if o.bs.is_some() {
                return None;
            }
            v.push((&f.node, local(o, nf.get(&f.node).copied())?));
        }
        let r: Vec<_> = v.iter().rev().copied().collect();
        Some(Lens::Faces(if r < v { r } else { v }))
    };
    let mut first: HashMap<Lens, usize> = HashMap::new();
    let mut k = 0;
    while k < units.len() {
        let key = Some(&units[k])
            .filter(|u| u.auto)
            .and_then(|u| lens(u.spans[0]));
        match key.map(|x| *first.entry(x).or_insert(k)) {
            Some(j) if j != k => {
                let u = units.remove(k);
                units[j].spans.extend(u.spans);
                units[j].spans.sort();
            }
            _ => k += 1,
        }
    }
    let passes = splitter_passes(map);
    for (x, u) in first {
        let Lens::Splitter(key) = x else { continue };
        let u = &mut units[u];
        u.splitter = true;
        for p in passes.iter().filter(|p| p.0 == key) {
            let [a, b] = [p.1[0], p.1[p.1.len() - 1]];
            if !u.spans.iter().any(|s| s[0] <= a && b <= s[1]) {
                u.spans.push([a, b]);
            }
        }
        u.spans.sort();
    }
}

/// BS を通った回ごとの、BS と通った面（系の面の番号、通る順。座標ブレークは入れない）
fn splitter_passes(map: &[SurfOrigin]) -> Vec<(&str, Vec<usize>)> {
    let mut out: Vec<(&str, usize, Vec<usize>)> = Vec::new();
    for (j, o) in map.iter().enumerate() {
        let Some(b) = &o.bs else { continue };
        match out.last_mut() {
            Some((k, p, v)) if *k == &*b.key && *p == b.pass => v.push(j),
            _ => out.push((&b.key, b.pass, vec![j])),
        }
    }
    out.into_iter().map(|(k, _, v)| (k, v)).collect()
}

/// つなぐ候補（後の面, 元の面, 量, 倍率）
type Cand = (usize, usize, Kind, f64);

/// BS を 2 回以上通るときの、同じ面・同じ間隔・同じガラスをつなぐ候補。面は面の名前、間隔は両端の面、ガラスは
/// どちらのプリズムかで対応させる（たどる道で、通る面・順・面の数が違う）
fn splitter_links(sf: &[Surface], map: &[SurfOrigin]) -> Vec<Cand> {
    // 最初に通った所（BS ごと）
    let mut face: HashMap<(&str, Option<BsFace>), usize> = HashMap::new();
    let mut gap: HashMap<(&str, [Option<BsFace>; 2]), usize> = HashMap::new();
    let mut glass: HashMap<(&str, u8), usize> = HashMap::new();
    let mut out: Vec<Cand> = Vec::new();
    let at = |j: usize| map[j].bs.as_ref().and_then(|b| b.face);
    for (key, v) in splitter_passes(map) {
        for &j in &v {
            let src = *face.entry((key, at(j))).or_insert(j);
            if src != j {
                let kinds = shape_kinds(&sf[src], &sf[j]);
                out.extend(kinds.into_iter().map(|k| (j, src, k, 1.0)));
            }
        }
        for w in v.windows(2) {
            // 間隔は、面の厚さか、向きを変える座標ブレークの厚さで進む
            if let Some(g) = (w[0]..w[1]).find(|&g| sf[g].t != 0.0) {
                let mut ends = [at(w[0]), at(w[1])];
                ends.sort();
                let src = *gap.entry((key, ends)).or_insert(g);
                if src != g {
                    let k = sf[g].t.signum() * sf[src].t.signum();
                    out.push((g, src, Kind::Thick, k));
                }
            }
            // 面の後のガラス。分ける面の後は、次の面が付くプリズム。鏡の面は前のガラスを引き継ぐ
            let Some(f) = at(w[0]).or(at(w[1])) else {
                continue;
            };
            if !sf[w[0]].is_mirror() {
                let src = *glass.entry((key, f.glass())).or_insert(w[0]);
                if src != w[0] {
                    out.push((w[0], src, Kind::Dn, 1.0));
                    out.push((w[0], src, Kind::Disp, 1.0));
                }
            }
        }
    }
    out
}

/// 展開した系 s（出どころ map、ブロックの木 blocks）の、同じ面の 2 回目からのたどりを最初のたどりへつなぐ。足したピックアップを返す
pub(crate) fn link(
    s: &mut System,
    map: &[SurfOrigin],
    blocks: &[Block],
) -> lensbench_core::Result<Vec<Pickup>> {
    let sf = &s.prescription().surfaces;
    if map.len() != sf.len() || !map.iter().any(|o| o.back || o.bs.is_some()) {
        return Ok(Vec::new());
    }
    let nf = forward_faces(map);
    // (ブロック, 面の番号) ごとの、たどった系の面
    let mut at: HashMap<(&NodePath, usize), Vec<usize>> = HashMap::new();
    for (j, o) in map.iter().enumerate() {
        let Some(f) = &o.face else { continue };
        // BS の面は、たどる道ごとに番号が違うので別に（[`splitter_links`]）
        if o.bs.is_some() || crate::writeback::node(blocks, &f.node).is_none() {
            continue;
        }
        if let Some(k) = local(o, nf.get(&f.node).copied()) {
            at.entry((&f.node, k)).or_default().push(j);
        }
    }
    // 面 j の後の厚さの符号（それまでの反射の数の偶奇）
    let mut sign = Vec::with_capacity(sf.len());
    let mut p = 1.0;
    for d in sf {
        if d.is_mirror() {
            p = -p;
        }
        sign.push(p);
    }
    let taken =
        |q: &[Pickup], dst: usize, what: Kind| q.iter().any(|x| x.dst == dst && x.what == what);
    let mut cands = splitter_links(sf, map);
    let mut groups: Vec<&Vec<usize>> = at.values().filter(|v| v.len() > 1).collect();
    groups.sort();
    // 面 j のたどりで通る、面の後（ブロックの面の順で次の面まで）の間隔の面（その面の厚さ・媒質の欄）。順に通れば
    // 面 j の後、逆に通れば前の面の後。反射なら来た側へ戻るので、順に来たときは通らず、逆に来たときは前後の両方
    let gaps = |j: usize| -> Vec<usize> {
        let back = map[j].back;
        let mut g = Vec::new();
        if back {
            g.extend(j.checked_sub(1));
        }
        if back == sf[j].is_mirror() {
            g.push(j);
        }
        g
    };
    for v in groups {
        let src = v[0];
        // 間隔の元: 最初に通る間隔の面
        let gs = v.iter().flat_map(|&j| gaps(j)).next();
        for &dst in &v[1..] {
            cands.extend(
                shape_kinds(&sf[src], &sf[dst])
                    .into_iter()
                    .map(|k| (dst, src, k, 1.0)),
            );
        }
        if let Some(gs) = gs {
            let mut seen = vec![gs];
            for gd in v.iter().flat_map(|&j| gaps(j)) {
                if seen.contains(&gd) {
                    continue;
                }
                seen.push(gd);
                cands.push((gd, gs, Kind::Thick, sign[gd] * sign[gs]));
                let media = |d: &Surface| !matches!(d.mat, Material::Inherit) && !d.is_mirror();
                if media(&sf[gs]) && media(&sf[gd]) && sf[gs].mat == sf[gd].mat {
                    cands.push((gd, gs, Kind::Dn, 1.0));
                    cands.push((gd, gs, Kind::Disp, 1.0));
                }
            }
        }
    }
    let mut add = Vec::new();
    for (d, sr, what, scale) in cands {
        if taken(&s.pickups, d, what)
            || taken(&add, d, what)
            || s.solves.iter().any(|x| x.surf == d)
        {
            continue;
        }
        let (Some(x), Some(y)) = (s.pick_value(sr, what), s.pick_value(d, what)) else {
            continue;
        };
        // 展開で決まった符号の向きで値が合うもの（値が 0 なら決めた向き）
        let close = |u: f64, w: f64| (u - w).abs() <= 1e-12 * (1.0 + u.abs().max(w.abs()));
        let k = [scale, -scale].into_iter().find(|k| close(k * x, y));
        if let Some(k) = k {
            add.push(Pickup::new(d, sr, what, k, 0.0));
        }
    }
    if !add.is_empty() {
        s.edit_raw(|rx| {
            rx.pickups.extend(add.iter().copied());
            Ok(())
        })?;
        // 値もピックアップの値そのものにする（丸めの差を残すと、保存して読み直した系の値と変わる）
        s.resolve_links()?;
    }
    Ok(add)
}

/// 空気・絞りのブロックの id で引くパラメータ（[`lensbench_core::param::ParamName`]）: 空気 `id.t` は空気が入る最初の面の
/// 厚さ（鏡・BS の反射の後は系の厚さの符号で負）、絞り `id.semi` は絞りの面の半直径。同じ空気をまた通る面（往復・BS の
/// 道）は最初の面の厚さのピックアップ（ずれが同じだけ入るよう倍率は向きの符号、差はオフセット）にする。面の名前（[`crate::faces::surface_names`]）も
/// 付ける。auto は id の無い空気の名前（[`crate::auto_air`]）で、id のある空気と同じにつなぐ。kept は、外して空気で残したブロックの中の厚さが入った面。足したピックアップを返す
pub(crate) fn name_blocks(
    s: &mut System,
    map: &[SurfOrigin],
    blocks: &[Block],
    (gaps, kept): (&[Gap], &[Gap]),
    auto: &BTreeSet<&str>,
) -> lensbench_core::Result<Vec<Pickup>> {
    use lensbench_core::param::{Param, ParamName};
    let mut stops = Vec::new();
    stop_ids(blocks, &mut stops);
    // 絞りのブロックを 2 回以上通る系では、下で絞りの面の半直径を比べる
    let first = |o: &SurfOrigin, id: &String| o.blocks.first().is_some_and(|b| b == id);
    if (stops.iter()).any(|id| map.iter().filter(|o| first(o, id)).count() > 1) {
        s.settle_semi();
    }
    let mut names: Vec<ParamName> = Vec::new();
    let mut add = Vec::new();
    let sf = &s.prescription().surfaces;
    let dst_of =
        |q: &[Pickup], j: usize, what: Kind| q.iter().any(|x| x.dst == j && x.what == what);
    let mut ids: Vec<(&str, bool)> = Vec::new();
    for (list, off) in [(gaps, false), (kept, true)] {
        for (id, ..) in list {
            if !ids.contains(&(id.as_str(), off)) {
                ids.push((id, off));
            }
        }
    }
    for (id, off) in ids {
        let at: Vec<(usize, f64, f64)> = if off { kept } else { gaps }
            .iter()
            .filter(|g| g.0 == id && g.1 < sf.len())
            .map(|g| (g.1, g.2, g.3))
            .collect();
        let Some(&(j0, p0, own)) = at.first() else {
            continue;
        };
        let unnamed = auto.contains(id);
        let moved = dst_of(&s.pickups, j0, Kind::Thick) || s.solves.iter().any(|x| x.surf == j0);
        if moved && off {
            continue;
        }
        // 同じ面の厚さに入っている、この空気以外の分
        let rest = p0 * s.gap_thickness(j0) - own;
        let shared = off
            || rest.abs() > 1e-12 * (1.0 + sf[j0].t.abs())
            || (gaps.iter()).any(|g| g.1 == j0 && g.0 != id && !auto.contains(g.0.as_str()));
        if !id.starts_with(crate::auto_air::NAMELESS) {
            names.push(ParamName {
                name: id.to_string(),
                param: Param::new(j0, Kind::Thick),
                rest: (shared && rest.is_finite()).then_some(rest),
                kept: off,
                auto: unnamed || moved,
            });
        }
        // 別のピックアップ・ソルブで決まる空気は、値を読めるだけ
        if moved {
            continue;
        }
        for &(j, p, _) in &at[1..] {
            if j == j0
                || dst_of(&s.pickups, j, Kind::Thick)
                || dst_of(&add, j, Kind::Thick)
                || s.solves.iter().any(|x| x.surf == j)
            {
                continue;
            }
            let k = p * p0;
            let (t0, t) = (s.gap_thickness(j0), s.gap_thickness(j));
            let mut q = Pickup::new(j, j0, Kind::Thick, k, t - k * t0);
            if q.offset.abs() < 1e-12 * (1.0 + t.abs()) {
                q.offset = 0.0;
            }
            add.push(q);
        }
    }
    // 絞りのブロックの最初の面
    for id in stops {
        let at: Vec<usize> = (0..map.len()).filter(|&j| first(&map[j], &id)).collect();
        let Some(&j) = at.first() else { continue };
        // 戻りの同じ絞りの面の半直径も
        for &k in &at[1..] {
            if sf[k].semi == sf[j].semi
                && !dst_of(&s.pickups, k, Kind::Semi)
                && !dst_of(&add, k, Kind::Semi)
            {
                add.push(Pickup::new(k, j, Kind::Semi, 1.0, 0.0));
            }
        }
        if !names.iter().any(|n| n.name == id) && !dst_of(&s.pickups, j, Kind::Semi) {
            names.push(ParamName {
                name: id,
                param: Param::new(j, Kind::Semi),
                rest: None,
                kept: false,
                auto: false,
            });
        }
    }
    // 鏡のブロックの鏡の面の形（曲率・半径・円錐係数、Zernike の面なら項の係数 z1 …。動きの dx dy tx ty は玉・群のパラメータ）
    let mut mirrors = Vec::new();
    mirror_ids(blocks, &mut mirrors);
    for id in mirrors {
        let Some(j) = (0..map.len())
            .find(|&j| sf[j].is_mirror() && map[j].blocks.first().is_some_and(|b| *b == id))
        else {
            continue;
        };
        let nz = sf[j]
            .zern()
            .map_or(0, |z| z.coef.len().min(u16::MAX as usize));
        let nph = sf[j].bin1().map_or(0, |b| b.poly.coef().len()) as u8;
        let nxy = sf[j].xy().map_or(0, |p| p.coef().len()) as u8;
        let nadd = (sf[j].figure_error.as_ref())
            .and_then(|e| e.added())
            .map_or(0, |z| z.coef.len());
        let kinds = [Kind::Curv, Kind::Radius, Kind::Conic]
            .into_iter()
            .chain((1..=nz as u16).map(Kind::Zern))
            .chain([Kind::CurvX, Kind::RadiusX, Kind::ConicX])
            .chain((0..nxy).map(Kind::Xy))
            .chain([Kind::Lines, Kind::Order])
            .chain((0..nph).map(Kind::Phase))
            .chain([Kind::ErrSize, Kind::ErrScale, Kind::ErrAngle])
            .chain((1..=nadd as u16).map(Kind::ErrTerm));
        for k in kinds {
            let p = Param::new(j, k);
            if !names.iter().any(|n| n.name == id && n.param.kind == k)
                && !dst_of(&s.pickups, j, k)
                && s.check_param(p).is_ok()
            {
                names.push(ParamName {
                    name: id.clone(),
                    param: p,
                    rest: None,
                    kept: false,
                    auto: false,
                });
            }
        }
    }
    let surface_names = crate::faces::surface_names(s, map);
    // 取り込んだファイルの中の厚さは、.zmx のダミー面の負の間隔もあるので入れない（GUI で開いた .zmx も 1 つの取り込み）
    let end = map.len().saturating_sub(1);
    let inside = |j: usize| j > 0 && sf[j].typ() != SurfType::CoordBrk && map[j].zmx.is_none();
    let block_gaps = (0..end)
        .filter(|&j| inside(j) || gaps.iter().any(|g| g.1 == j))
        .collect();
    s.edit_raw(|rx| {
        rx.pickups.extend(add.iter().copied());
        rx.names = names;
        rx.surface_names = surface_names;
        rx.block_gaps = block_gaps;
        Ok(())
    })?;
    if !add.is_empty() {
        s.resolve_links()?;
    }
    Ok(add)
}

/// 木の中の id のある鏡のブロック
fn mirror_ids(v: &[Block], out: &mut Vec<String>) {
    for b in v {
        match b {
            Block::Mirror { id, .. } if !id.is_empty() => out.push(id.clone()),
            Block::Group { blocks, .. } => mirror_ids(blocks, out),
            Block::Splitter { spec, .. } => {
                for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    mirror_ids(l, out);
                }
            }
            _ => {}
        }
    }
}

/// 木の中の id のある絞りのブロック
fn stop_ids(v: &[Block], out: &mut Vec<String>) {
    for b in v {
        match b {
            Block::Stop { id, .. } if !id.is_empty() => out.push(id.clone()),
            Block::Group { blocks, .. } => stop_ids(blocks, out),
            Block::Splitter { spec, .. } => {
                for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    stop_ids(l, out);
                }
            }
            _ => {}
        }
    }
}
