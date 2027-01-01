//! ブロックの面の上書き・絞り・ソルブ・ピックアップ（[`FaceMods`]）を展開した系に当てる。
//! 面は [`SurfOrigin::mods`] でブロックに対応させる（id の無いブロックも）

use super::*;

/// 面の上書き・操作を持つブロック・群: 誤りの文で示す名前、上書き・操作、種類
pub(crate) type Site<'p> = (String, &'p FaceMods, SiteKind);

/// [`Site`] の種類
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SiteKind {
    /// 玉のブロック
    Lens,
    /// 取り込みのブロック（光束の `turn` では、中の面をまとめて 1 つの玉としてたどる）
    Import,
    /// 群（.zmx の取り込みの群も）と、ほかのブロック
    Other,
}

impl SiteKind {
    fn of(b: &Block) -> SiteKind {
        match b {
            Block::Lens { .. } => SiteKind::Lens,
            Block::Import { .. } => SiteKind::Import,
            _ => SiteKind::Other,
        }
    }
}

/// プロジェクトのブロック・群の面の上書き・操作（[`FaceMods`]、木の順。.zmx の取り込みの群も）と、誤りの文で
/// 示す名前（id。無ければ種類）
pub(crate) fn face_sites<'p>(blocks: &'p [Block], out: &mut Vec<Site<'p>>) {
    let name = |id: &str, kind: &str| {
        if id.is_empty() {
            format!("({kind})")
        } else {
            id.to_string()
        }
    };
    for b in blocks {
        if let Some(f) = b.faces().filter(|f| !f.is_empty()) {
            let kind = match b {
                Block::Lens { .. } => "lens",
                Block::Stop { .. } => "stop",
                Block::Mirror { .. } => "mirror",
                Block::Surfaces { .. } => "surfaces",
                Block::Import { .. } => "import",
                _ => "group",
            };
            out.push((name(block_id(b), kind), f, SiteKind::of(b)));
        }
        match b {
            Block::Group { blocks, .. } => face_sites(blocks, out),
            Block::Import { groups, .. } => {
                for g in groups.iter().filter(|g| !g.faces.is_empty()) {
                    out.push((name(&g.id, "group"), &g.faces, SiteKind::Other));
                }
            }
            Block::Splitter { spec, .. } => {
                for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    face_sites(l, out);
                }
            }
            _ => {}
        }
    }
}

/// ブロックの `surface_ops` のほかの面（ピックアップの `src`・ソルブの `other` など）はブロックの面
/// `{"block": id, "surface": i}` だけ（展開した系の面の番号・名前で指すのはシステムファイルと serve の操作だけ）
pub(crate) fn check_op_refs(blocks: &[Block]) -> Result<(), String> {
    let mut sites = Vec::new();
    face_sites(blocks, &mut sites);
    for (name, f, _) in sites {
        check_ops(&format!("block {name}"), &f.surface_ops)?;
    }
    Ok(())
}

/// 状態の `set` の `surface_ops` も、系の面の番号・名前で指していないか（基本のブロックと同じ決まり）
pub(crate) fn check_state_op_refs(states: &[crate::State]) -> Result<(), String> {
    for st in states {
        for (id, m) in &st.set {
            let Some(v) = m.get("surface_ops") else {
                continue;
            };
            let ops: Vec<SurfaceOp> = serde_json::from_value(v.clone())
                .map_err(|e| format!("state {} {id} surface_ops: {e}", st.name))?;
            check_ops(&format!("state {} block {id}", st.name), &ops)?;
        }
    }
    Ok(())
}

/// 面の操作の並び ops（where の）の参照が、ブロックの面で書かれているか
fn check_ops(at: &str, ops: &[SurfaceOp]) -> Result<(), String> {
    for (k, op) in ops.iter().enumerate() {
        let mut op = op.clone();
        // 当てる面（surface・dst）はこのブロックの面の番号
        *op.target_mut() = BlockRef::Block(crate::edit_spec::BlockFace {
            block: String::new(),
            surface: 0,
            coordbrk: false,
            back: false,
            pass: 0,
        });
        op.to_edit(|r| match r {
            BlockRef::Block(_) => Ok(Some(Ref::Index(0))),
            BlockRef::Sys(r) => {
                let r = match r {
                    Ref::Index(i) => i.to_string(),
                    Ref::Name(n) => format!("{n:?}"),
                };
                Err(format!(
                    "{at} surface_ops {}: {} names surface {r} of the expanded system; write a block surface {{\"block\": id, \"surface\": i}}",
                    k + 1,
                    op.name()
                ))
            }
        })?;
    }
    Ok(())
}

/// 面の上書き・操作を持つブロック・群に、[`face_sites`] の順の番号（1 始まり、[`FaceMods::site`]）を付けた写し。
/// 持つものが無ければ None
pub(crate) fn number_sites(p: &Project) -> Option<Project> {
    fn walk(blocks: &mut [Block], n: &mut usize) {
        for b in blocks {
            if let Some(f) = b.faces_mut().filter(|f| !f.is_empty()) {
                *n += 1;
                f.site = *n;
            }
            match b {
                Block::Group { blocks, .. } => walk(blocks, n),
                Block::Import { groups, .. } => {
                    for g in groups.iter_mut().filter(|g| !g.faces.is_empty()) {
                        *n += 1;
                        g.faces.site = *n;
                    }
                }
                Block::Splitter { spec, .. } => {
                    for l in [&mut spec.ports.b, &mut spec.ports.c, &mut spec.ports.d] {
                        walk(l, n);
                    }
                }
                _ => {}
            }
        }
    }
    let mut sites = Vec::new();
    face_sites(&p.blocks, &mut sites);
    if sites.is_empty() {
        return None;
    }
    let mut q = p.clone();
    let mut n = 0;
    walk(&mut q.blocks, &mut n);
    Some(q)
}

/// 範囲の面（座標ブレークを除く）
fn faces_in(s: &System, r: [usize; 2]) -> Vec<usize> {
    (r[0]..=r[1])
        .filter(|&j| !s.surfaces[j].is_coord_break())
        .collect()
}

/// ブロック・群を 1 回通る範囲の面
struct Pass {
    /// 復路か
    back: bool,
    /// ブロックの面の番号（座標ブレークを除いて 0 から）の順の、系の面。この回に通らない面は None
    faces: Vec<Option<usize>>,
}

/// here の面を足したブロック・群を通る回を、光の進む順に。面の番号は、往路なら通った順、復路なら逆の順（往路の最後の
/// 面が鏡なら、復路はその前の面から始まり、戻らずに残った面は None）。中の玉を光束の `turn` で折り返したとき（[`SurfOrigin::part`]）は、回が
/// ブロックの途中で始まる・終わるので、折り返した面から順に数える
fn passes(s: &System, map: &[SurfOrigin], here: impl Fn(&SurfOrigin) -> bool) -> Vec<Pass> {
    let turned = map.iter().any(|o| here(o) && o.part.is_some());
    let mut out: Vec<Pass> = Vec::new();
    // 前の回の範囲の終わりと、最後に通った面の番号。通った面の番号の最大 + 1
    let mut prev: Option<(usize, usize)> = None;
    let mut seen: usize = 0;
    for r in runs_where(map, here, None) {
        let back = map[r[0]].back;
        let own = faces_in(s, r);
        let mut faces = Vec::new();
        if turned {
            // 中で折り返した続き（範囲が隣り合う）はその面の隣から、外から入り直すなら端の面から
            let mut next = match prev {
                Some((end, i)) if end + 1 == r[0] && back => i.checked_sub(1),
                Some((end, i)) if end + 1 == r[0] => Some(i + 1),
                _ if back => seen.max(own.len()).checked_sub(1),
                _ => Some(0),
            };
            for j in own {
                let Some(i) = next else { break };
                if faces.len() <= i {
                    faces.resize(i + 1, None);
                }
                faces[i] = Some(j);
                seen = seen.max(i + 1);
                prev = Some((r[1], i));
                next = if back { i.checked_sub(1) } else { Some(i + 1) };
            }
        } else {
            // ブロックの中の鏡で戻る（往路の範囲に続く）なら、鏡の前の面から番号を下げる
            let skip = match (out.last(), prev) {
                (Some(p), Some((end, m))) if back && !p.back && end + 1 == r[0] => {
                    m.saturating_sub(own.len())
                }
                _ => 0,
            };
            prev = own.len().checked_sub(1).map(|i| (r[1], i));
            faces.extend(own.into_iter().map(Some));
            if back {
                faces.extend(std::iter::repeat_n(None, skip));
                faces.reverse();
            }
        }
        out.push(Pass { back, faces });
    }
    out
}

/// id のブロックの面 i を通る系の面（往路・復路のどの回も）。面 i を通らない回（折り返した先の面・往路の終わりの鏡の
/// 復路など）は飛ばす。面の番号の範囲は見ない
pub(crate) fn block_face_passes(
    s: &System,
    block: &str,
    i: usize,
    map: &[SurfOrigin],
) -> Vec<usize> {
    if block.is_empty() {
        return Vec::new();
    }
    let v = passes(s, map, |o| o.is_in(block));
    let at = |back: bool| {
        (v.iter().filter(move |p| p.back == back))
            .filter_map(move |p| p.faces.get(i).copied().flatten())
    };
    at(false).chain(at(true)).collect()
}

/// id のブロック・群の往路の面 i（座標ブレークを除いて数える）。ブロックが系に無ければ None
pub(crate) fn block_face(
    s: &System,
    block: &str,
    i: usize,
    map: &[SurfOrigin],
) -> lensbench_core::Result<Option<usize>> {
    let Some(x) = fwd_run(map, block) else {
        return Ok(None);
    };
    let faces = faces_in(s, x);
    faces
        .get(i)
        .copied()
        .map(Some)
        .ok_or(format!("block {block} surface {i} ({} surfaces)", faces.len()).into())
}

/// プロジェクトの中の面の指し方の、展開した系の面の番号（ブロックが系に無ければ None）
pub(crate) fn surf_at_index(
    s: &System,
    map: &[SurfOrigin],
    r: &SurfAt,
) -> lensbench_core::Result<Option<usize>> {
    match r {
        SurfAt::End(EndSurf::Object) => Ok(Some(0)),
        SurfAt::End(EndSurf::Image) => Ok(Some(s.image())),
        SurfAt::Block(f) => block_face_of(s, f, map),
    }
}

/// ブロックの面 f（座標ブレークを指すなら座標ブレークだけを数えた番号）の系の面。f.back なら復路、f.pass は同じ向きの
/// 何回目の範囲か。ブロックが系に無ければ None
pub(crate) fn block_face_of(
    s: &System,
    f: &crate::edit_ops::BlockFace,
    map: &[SurfOrigin],
) -> lensbench_core::Result<Option<usize>> {
    if !f.coordbrk && !f.back && f.pass == 0 {
        return block_face(s, &f.block, f.surface, map);
    }
    if f.coordbrk && f.back {
        return Err(format!(
            "block {}: a coordinate break of the return path can't be chosen",
            f.block
        )
        .into());
    }
    let runs = crate::block_runs(map, &f.block, Some(f.back));
    let Some(&x) = runs.get(f.pass) else {
        if runs.is_empty() {
            return Ok(None);
        }
        let (b, k, n) = (&f.block, f.pass, runs.len());
        return Err(if f.back {
            format!("block {b} pass {k} ({n} return passes)")
        } else {
            format!("block {b} pass {k} ({n} forward passes)")
        }
        .into());
    };
    if f.coordbrk {
        let cbs = cbs_in(s, map, x);
        return cbs.get(f.surface).copied().map(Some).ok_or(
            format!(
                "block {} coordinate break {} ({} coordinate breaks)",
                f.block,
                f.surface,
                cbs.len()
            )
            .into(),
        );
    }
    let faces = passes(s, map, |o| o.is_in(&f.block))
        .into_iter()
        .filter(|p| p.back == f.back)
        .nth(f.pass)
        .map_or_else(Vec::new, |p| p.faces);
    faces.get(f.surface).copied().flatten().map(Some).ok_or(
        format!(
            "block {} surface {} ({} surfaces in the pass)",
            f.block,
            f.surface,
            faces.len()
        )
        .into(),
    )
}

/// 面の絞り・ソルブ・ピックアップを当てる（[`FaceMods::surface_ops`]。sites は [`face_sites`] で、その添字が
/// [`SurfOrigin::mods`] の番号）。ブロックの `stop: i` は最初に絞りを置く操作にする。当てなかった操作の注意と、
/// `stop` で置いた絞りの数を返す
pub(crate) fn apply_surface_ops(
    s: &mut System,
    sites: &[Site],
    map: &[SurfOrigin],
    zpicks: &[crate::zmx_links::ZmxLinks],
) -> lensbench_core::Result<(Vec<crate::Note>, usize)> {
    let mut warn = Vec::new();
    let mut stopped = 0;
    // 外す操作の面に、外すソルブ・ピックアップがあるか（名前で書いた面・読めない量は当てて誤りにする）
    let has_target = |s: &System, e: &EditOp| match e {
        EditOp::RemoveSolve {
            surface: Ref::Index(j),
            what,
        } => {
            let c = *what == crate::edit_spec::SolveWhat::C;
            s.solves
                .iter()
                .any(|q| q.surf == *j && q.kind.is_curv() == c)
        }
        EditOp::RemovePickup {
            dst: Ref::Index(j),
            what,
        } => match lensbench_core::pickup::pick_kind_parse(what) {
            Ok(w) => s.pickups.iter().any(|p| p.dst == *j && p.what == w),
            Err(_) => true,
        },
        EditOp::RemoveMacroSolve {
            surface: Ref::Index(j),
            what,
        } => match lensbench_core::param::Kind::parse(what) {
            Ok(w) => s.macro_parms.iter().any(|q| q.surf == *j && q.what == w),
            Err(_) => true,
        },
        _ => true,
    };
    // 経路を通るブロックが状態の絞りを持てば、ほかのブロックの基本の絞りは使わない（BS のほかの腕の絞りは残る）
    let on_path =
        |site: usize| !runs_where(map, |o| o.mods.contains(&site), Some(false)).is_empty();
    let by_state = (sites.iter().enumerate())
        .any(|(k, (_, f, _))| f.state_stop && f.stop.is_some() && on_path(k));
    for (site, (label, f, _)) in sites.iter().enumerate() {
        let stop = f.stop.filter(|_| !by_state || f.state_stop);
        if f.surface_ops.is_empty() && stop.is_none() {
            continue;
        }
        // このブロックの往路の面（往路をたどらなければ当てない: 状態で外した・通らない経路など）
        let Some(own) = runs_where(map, |o| o.mods.contains(&site), Some(false))
            .first()
            .map(|&r| faces_in(s, r))
        else {
            continue;
        };
        let at = |k: usize, e: String| format!("block {} surface_ops {}: {e}", label, k);
        // ためた操作をまとめて当てる
        let flush = |s: &mut System,
                     out: &mut Vec<(usize, EditOp)>,
                     warn: &mut Vec<crate::Note>,
                     stopped: &mut usize|
         -> lensbench_core::Result<()> {
            if !out.is_empty() {
                *stopped += out
                    .iter()
                    .filter(|o| matches!(o.1, EditOp::SetStop(_)))
                    .count();
                let ops: Vec<(usize, &EditOp)> = out.iter().map(|(k, o)| (*k, o)).collect();
                warn.extend(crate::Note::all(
                    crate::NoteKind::SurfaceOp,
                    Some(label.clone()),
                    edit_ops::apply_labeled(s, &ops, Some(label))?,
                ));
                out.clear();
            }
            Ok(())
        };
        let mut out = Vec::new();
        if let Some(i) = stop {
            let n_err =
                |n: usize| format!("block {label} stop: surface {i} ({n} surfaces in the block)");
            // 取り込みは .zmx の面番号で引く（OFF の群で面が抜けても番号はずれない）。展開が中身の面に絞りを置いて
            // あり、ほかに絞りが無ければそのまま（中身のソルブは絞りを置いて解いてある）
            let zmx = own.first().and_then(|&j| map[j].zmx);
            let j = match zmx {
                Some((inst, _)) => {
                    let fs = &zpicks[inst].faces;
                    let o = *fs.get(i).ok_or_else(|| n_err(fs.len()))?;
                    map.iter()
                        .position(|m| m.zmx == Some((inst, o)) && !m.back)
                        .ok_or_else(|| {
                            format!("block {label} stop: surface {i} is not in the system")
                        })?
                }
                None => *own.get(i).ok_or_else(|| n_err(own.len()))?,
            };
            if zmx.is_some() && s.stop() == j && s.surfaces.iter().filter(|d| d.stop).count() == 1 {
                stopped += 1;
            } else {
                out.push((
                    0,
                    EditOp::SetStop(crate::edit_spec::StopOp {
                        surface: Ref::Index(j),
                    }),
                ));
            }
        }
        for (k, op) in f.surface_ops.iter().enumerate() {
            let k = k + 1;
            // 当てる面（surface・dst）の番号はこのブロックの面
            let mut op = op.clone();
            if let BlockRef::Sys(Ref::Index(i)) = *op.target_mut() {
                let j = *own.get(i).ok_or_else(|| {
                    at(
                        k,
                        format!("surface {} ({} surfaces in the block)", i, own.len()),
                    )
                })?;
                *op.target_mut() = BlockRef::Sys(Ref::Index(j));
            }
            let mut missing = None;
            let e = op.to_edit(|r| match r {
                BlockRef::Sys(r) => Ok::<_, String>(Some(r)),
                BlockRef::Block(f) => {
                    match block_face_of(s, &f, map).map_err(|x| at(k, x.to_string()))? {
                        Some(j) => Ok(Some(Ref::Index(j))),
                        None => {
                            missing = Some(f.block);
                            Ok(None)
                        }
                    }
                }
            })?;
            match e {
                // 外す操作: 前の操作を当ててから、外すものが無ければ当てずに注意（ブロックの元が変わったなど）
                Some(
                    e @ (EditOp::RemoveSolve { .. }
                    | EditOp::RemovePickup { .. }
                    | EditOp::RemoveMacroSolve { .. }),
                ) => {
                    flush(s, &mut out, &mut warn, &mut stopped)?;
                    if has_target(s, &e) {
                        flush(s, &mut vec![(k, e)], &mut warn, &mut stopped)?;
                    } else {
                        warn.push(crate::Note::new(
                            crate::NoteKind::SurfaceOp,
                            Some(label.clone()),
                            at(
                                k,
                                format!("nothing to remove, so {} is not applied", op.name()),
                            ),
                        ));
                    }
                }
                Some(e) => out.push((k, e)),
                None => warn.push(crate::Note::new(
                    crate::NoteKind::SurfaceOp,
                    Some(label.clone()),
                    at(
                        k,
                        format!(
                            "block {} not found, so {} is not applied",
                            missing.unwrap_or_default(),
                            op.name()
                        ),
                    ),
                )),
            }
        }
        flush(s, &mut out, &mut warn, &mut stopped)?;
    }
    Ok((warn, stopped))
}

/// 面の値の上書きを当てる（[`FaceMods::surface_edits`]。面はブロックの面のうち座標ブレークを除いた番号）。
/// 系に無い（状態で外した・通らない経路など）ブロックの上書きは当てない
pub(crate) fn apply_surface_edits(
    s: &mut System,
    sites: &[Site],
    map: &[SurfOrigin],
    blocks: &[Block],
    dirs: &[PathBuf],
) -> lensbench_core::Result<()> {
    for (site, (label, f, kind)) in sites.iter().enumerate() {
        if f.surface_edits.is_empty() {
            continue;
        }
        let here = |o: &SurfOrigin| o.mods.contains(&site);
        add_named_glasses(s, &f.surface_edits, dirs);
        apply_block_edits(
            s,
            map,
            blocks,
            label,
            &BlockKey::Site(site),
            *kind,
            here,
            &f.surface_edits,
        )?;
    }
    Ok(())
}

/// 木の中の id のブロック（.zmx の取り込みの群は除く）
fn find_block<'p>(blocks: &'p [Block], id: &str) -> Option<&'p Block> {
    blocks.iter().find_map(|b| {
        if !id.is_empty() && block_id(b) == id {
            return Some(b);
        }
        (crate::model::kids(b).into_iter()).find_map(|k| find_block(k, id))
    })
}

/// id の群が BS を持つか（群の面の番号は、BS を通る経路で変わる）
pub(crate) fn branched(blocks: &[Block], id: &str) -> bool {
    fn any(b: &Block) -> bool {
        matches!(b, Block::Splitter { .. }) || crate::model::kids(b).into_iter().flatten().any(any)
    }
    find_block(blocks, id).is_some_and(|b| matches!(b, Block::Group { .. }) && any(b))
}

/// ブロックの道 id（`T/L2`）が、ファイルの取り込み T の中を指すか
fn inside_file(blocks: &[Block], id: &str) -> bool {
    let Some((head, _)) = id.split_once('/') else {
        return false;
    };
    matches!(
        find_block(blocks, head),
        Some(Block::Import {
            source: ImportSource::File(_),
            ..
        })
    )
}

/// 面の上書きの媒質に書いた `名前@カタログ` のガラスを、そのカタログから引いて系に足す（ブロックの面の媒質と同じ）。
/// 引けない名前は足さない（当てるときに誤りになる）
fn add_named_glasses(s: &mut System, edits: &[SurfaceEdit], dirs: &[PathBuf]) {
    let named: Vec<&str> = (edits.iter())
        .filter_map(|e| e.set.get("medium")?.as_str())
        .filter(|m| m.contains('@') && !s.glasses.contains_key(*m))
        .collect();
    if named.is_empty() {
        return;
    }
    // 名前だけで引ける同じカタログのガラスはそれを使う
    let mut t: HashMap<String, Glass> = (named.iter())
        .filter_map(|n| s.glasses.get_key_value(glass::base_name(n)))
        .map(|(k, g)| (k.clone(), g.clone()))
        .collect();
    glass::resolve_qualified(&mut t, named, dirs);
    t.retain(|k, _| k.contains('@'));
    s.add_glasses(t);
}

/// 状態のピックアップ・動きで求めた面の値を、同じ値を書いた面の上書きと同じ決まりで当てる（書いた順に）
pub(crate) fn apply_picked_faces(
    s: &mut System,
    picked: &[crate::state_picks::PickedFace],
    map: &[SurfOrigin],
    blocks: &[Block],
    dirs: &[PathBuf],
) -> lensbench_core::Result<()> {
    for p in picked {
        apply_picked_face(s, p, map, blocks, dirs)
            .map_err(|e| e.map_message(|e| format!("{}: {e}", p.by)))?;
    }
    Ok(())
}

/// [`apply_picked_faces`] の 1 つ
fn apply_picked_face(
    s: &mut System,
    p: &crate::state_picks::PickedFace,
    map: &[SurfOrigin],
    blocks: &[Block],
    dirs: &[PathBuf],
) -> lensbench_core::Result<()> {
    let id = p.to.block.as_str();
    let here = |o: &SurfOrigin| o.is_in(id);
    if fwd_run(map, id).is_none() {
        return Err(format!("no block {id} in the system").into());
    }
    // 取り込んだプロジェクトの中のブロック `T/L2` は、中の展開が当てた（[`Ctx::picked_inside`]）
    if inside_file(blocks, id) {
        return Ok(());
    }
    // カタログの品の中のファイルの取り込みの中（`T/L`、T は品の中）は、中の展開へ渡す道が無い。展開した面へ当てると、傾けた
    // 置き方の戻りが合わない
    if (id.split_once('/')).is_some_and(|(head, _)| find_block(blocks, head).is_none()) {
        return Err(format!(
            "block {id} is in a file imported by a catalog item, so a pickup can't change it"
        )
        .into());
    }
    // BS は面の上書きを持たない。通るたびに面の並び（入る口・出る口）と後ろの間隔・媒質が違い、番号では面が決まらない
    let block = find_block(blocks, id);
    if block.is_some_and(|b| matches!(b, Block::Splitter { .. })) {
        return Err(format!(
            "surface values of the beam splitter {id} can't be changed by a pickup (pick up its own values such as size or glass)"
        )
        .into());
    }
    let j = block_face_passes(s, id, p.to.surface, map).first().copied();
    let e = p.edit(s, j)?;
    add_named_glasses(s, std::slice::from_ref(&e), dirs);
    let kind = block.map_or(SiteKind::Other, SiteKind::of);
    apply_block_edits(
        s,
        map,
        blocks,
        id,
        &BlockKey::Id(id.to_string()),
        kind,
        here,
        &[e],
    )
}

/// 面の種類（`shape`）と Zernike の項（`zernike`）を分けて書いた同じ面の上書きを、後の方の 1 つにまとめる（別々に当てると、
/// 途中の面が、項か正規化半径の無い Zernike の面になる）。同じ項目は後の値
fn joined_zernike(edits: &[SurfaceEdit]) -> std::borrow::Cow<'_, [SurfaceEdit]> {
    let mut at = std::collections::BTreeMap::<usize, usize>::new();
    let face = |e: &&SurfaceEdit| !e.coordbrk;
    for e in edits.iter().filter(face) {
        if e.set.contains_key("zernike") {
            at.insert(e.surface, 0);
        }
    }
    if at.is_empty() {
        return edits.into();
    }
    const KEYS: [&str; 2] = ["shape", "zernike"];
    let mut out = edits.to_vec();
    for i in 0..out.len() {
        let e = &out[i];
        let has = KEYS.iter().any(|k| e.set.contains_key(*k));
        let Some(last) = at.get_mut(&e.surface).filter(|_| !e.coordbrk && has) else {
            continue;
        };
        let from = std::mem::replace(last, i);
        if from == i || out[from].surface != out[i].surface || out[from].coordbrk {
            continue;
        }
        for k in KEYS {
            let Some(old) = out[from].set.remove(k) else {
                continue;
            };
            let new = out[i].set.entry(k).or_insert_with(|| old.clone());
            if k == "zernike" {
                crate::surface_edit::fill_parts(k, new, &old);
            }
        }
    }
    out.retain(|e| !e.set.is_empty());
    out.into()
}

/// ブロック・群 key（here の面）の面の上書き edits を当てる。label は誤りの文で示す名前
#[allow(clippy::too_many_arguments)]
fn apply_block_edits(
    s: &mut System,
    map: &[SurfOrigin],
    blocks: &[Block],
    label: &str,
    key: &BlockKey,
    kind: SiteKind,
    here: impl Fn(&SurfOrigin) -> bool + Copy,
    edits: &[SurfaceEdit],
) -> lensbench_core::Result<()> {
    // 往路（と、同じ向きに通るほかの範囲）・復路
    let (back, fwd): (Vec<Pass>, Vec<Pass>) =
        passes(s, map, here).into_iter().partition(|p| p.back);
    let back: Vec<_> = back.into_iter().map(|p| p.faces).collect();
    let mut fwd: Vec<_> = fwd.into_iter().map(|p| p.faces).collect();
    // 光束の turn で折り返しながらたどった玉（[`SurfOrigin::part`]）
    let turned = map.iter().any(|o| here(o) && o.part.is_some());
    let cbs: Vec<Vec<usize>> = runs_where(map, here, Some(false))
        .into_iter()
        .map(|r| cbs_in(s, map, r))
        .collect();
    let has_back = !runs_where(map, here, Some(true)).is_empty();
    let mut n = fwd.first().map_or(0, Vec::len);
    // 折り返した先の面は系に無い。番号の範囲は、玉・取り込みなら全部の面、群なら通った所までしか分からない
    let whole = (map.iter().filter(|o| kind != SiteKind::Other && here(o)))
        .find_map(|o| o.part.map(|p| p.1));
    if turned {
        n = whole.unwrap_or_else(|| fwd.iter().map(Vec::len).max().unwrap_or(0));
        fwd.iter_mut().for_each(|v| v.resize(n, None));
    }
    let edits = joined_zernike(edits);
    for e in edits.iter() {
        // 玉の最後の面の後の厚さは使わない（中身の最後の面の t と同じ。後の間隔は後の空気のブロック）
        if kind == SiteKind::Lens && n > 0 && e.surface + 1 == n && e.set.contains_key("t") {
            return Err(format!(
                "surface_edits: block {label} surface {}: the thickness after the last surface of a lens isn't used (change the air block after it)",
                e.surface
            )
            .into());
        }
        if e.coordbrk {
            apply_cb_edit(s, label, e, &cbs, has_back)?;
        } else if turned && whole.is_none() && e.surface >= n {
            // 折り返した先の、この光束が届かない面
            continue;
        } else if n > 0 {
            let bare = crate::surface_edit::lacks_norm(&edits, e.surface);
            apply_surface_edit(s, map, blocks, label, key, e, n, &fwd, &back, turned, bare)?;
        }
    }
    Ok(())
}

/// 範囲 r の、ブロックの面の座標ブレーク（置き方の入口・戻りの座標ブレークは除く）
fn cbs_in(s: &System, map: &[SurfOrigin], r: [usize; 2]) -> Vec<usize> {
    (r[0]..=r[1])
        .filter(|&j| s.surfaces[j].is_coord_break() && !map.get(j).is_some_and(|o| o.placed))
        .collect()
}

/// 座標ブレークの面の値の上書き 1 つ（cbs は往路の範囲ごとの座標ブレークの面）
fn apply_cb_edit(
    s: &mut System,
    label: &str,
    e: &SurfaceEdit,
    cbs: &[Vec<usize>],
    has_back: bool,
) -> lensbench_core::Result<()> {
    let err = |why: lensbench_core::Error| {
        why.map_message(|why| {
            format!(
                "surface_edits: block {} coordinate break {}: {why}",
                label, e.surface
            )
        })
    };
    if has_back {
        return Err(err(
            "a coordinate break of a round-trip block can't be changed".into(),
        ));
    }
    let n = cbs.first().map_or(0, Vec::len);
    if e.surface >= n {
        return Err(format!(
            "surface_edits: block {} coordinate break {} ({n} coordinate breaks)",
            label, e.surface
        )
        .into());
    }
    for v in cbs {
        let j = *v.get(e.surface).ok_or_else(|| {
            err(
                "the ranges in the same direction have different numbers of coordinate breaks"
                    .into(),
            )
        })?;
        let (named, data) = edit_fields(s, e, j).map_err(err)?;
        let f = edit_ops::surf_fields(&Value::Object(named))
            .map_err(|x| format!("surface_edits: {x}"))?;
        if !f.is_empty() {
            s.set_surface_fields(j, &f).map_err(err)?;
        }
        if !data.is_empty() {
            edit_ops::set_surface_data(s, j, &data).map_err(err)?;
        }
    }
    Ok(())
}

/// 面に当てる値（系の面の値の名前と値、面のデータの項目）
type EditValues = (
    Vec<(String, lensbench_core::edit::SurfValue)>,
    Map<String, Value>,
);

/// 面の上書き e を系の面 j に当てる値に: 系の面の値の名前（SURF_FIELDS）と、それ以外の面のデータの項目
/// （set_surface_data）。値はブロックを光が進む向きの符号なので、j の前の鏡の数で曲率・厚さの符号を直す
fn edit_fields(
    s: &System,
    e: &SurfaceEdit,
    j: usize,
) -> lensbench_core::Result<(Map<String, Value>, Map<String, Value>)> {
    let signs = crate::surface_edit::signs_at(s, j);
    let mut all = crate::surface_edit::set_to_fields(&e.set, e.coordbrk, signs)?;
    let ap = all.remove("aperture");
    // 面の誤差は書いた項目だけなので、今の誤差に当てる
    if let Some(e) = all.get_mut("figure_error") {
        *e = crate::surface_edit::figure_data(s.surfaces[j].figure_error.as_deref(), e)?;
    }
    // 標準面に非球面の係数を書くと偶数次非球面（面の書き方と同じ）
    let asph = all
        .get("asph")
        .and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(|x| x.as_f64() != Some(0.0)));
    // paraxial の焦点距離・jones の行列・回折の値はその種類の面に（種類が違えば種類も変える）
    use lensbench_core::surface::SurfType as T;
    let typ = s.surfaces[j].typ();
    // shape で標準面にして係数も書くのは、係数が 0 でも偶数次非球面
    let listed = (all.get("asph").and_then(Value::as_array)).is_some_and(|a| !a.is_empty());
    if listed && all.get("type").is_some_and(|t| t == "STANDARD") {
        all.insert("type".into(), "EVENASPH".into());
    }
    let phase = (all.keys())
        .find_map(|k| crate::surface_edit::phase_type(k))
        .filter(|t| *t != lensbench_core::edit::surf_type_name(typ));
    let implied = if phase.is_some() {
        phase
    } else if asph && typ == T::Standard {
        Some("EVENASPH")
    } else if all.contains_key("focal") && typ != T::Paraxial {
        Some("PARAXIAL")
    } else if all.contains_key("jones") && typ != T::Jones {
        Some("JONESMAT")
    } else {
        None
    };
    if let Some(t) = implied {
        all.entry("type").or_insert_with(|| Value::from(t));
    }
    let (named, mut data): (Map<String, Value>, Map<String, Value>) = all
        .into_iter()
        .partition(|(k, _)| lensbench_core::edit::SURF_FIELDS.contains(&k.as_str()));
    // 開口はプロジェクトの面の `aperture` と同じ形（面のデータの `ap` にする）
    if let Some(a) = ap {
        let a: Option<crate::SurfAperture> =
            serde_json::from_value(a).map_err(|x| format!("aperture: {x}"))?;
        // 浮動開口の半径の省略は面の半直径（一緒に書いた値、無ければ今の値）
        let semi = (named.get("semi").and_then(Value::as_f64)).unwrap_or(s.surfaces[j].semi);
        let ap =
            serde_json::to_value(crate::surf_ap(a, semi)).map_err(|x| format!("aperture: {x}"))?;
        data.insert("ap".into(), ap);
    }
    Ok((named, data))
}

/// 系の面 j に値 f を当てる。種類だけを替えると `asph` の並びは読み方を替えて残るので、鏡の後で符号の変わる項の違いを直し、
/// 直した `asph` を f に足す（復路の同じ面にも当てる）
fn set_fields(
    s: &mut System,
    j: usize,
    f: &mut Vec<(String, lensbench_core::edit::SurfValue)>,
) -> lensbench_core::Result<()> {
    let was = crate::surface_edit::signs_at(s, j);
    s.set_surface_fields(j, f)?;
    let now = crate::surface_edit::signs_at(s, j);
    if now.coefs == was.coefs || was.c > 0.0 || f.iter().any(|(k, _)| k == "asph") {
        return Ok(());
    }
    let old = s.surfaces[j].asph();
    let mut a = old.to_vec();
    was.coefs.asph_signed(&mut a, was.c);
    now.coefs.asph_signed(&mut a, now.c);
    if a != old {
        let v = ("asph".to_string(), lensbench_core::edit::SurfValue::Nums(a));
        s.set_surface_fields(j, std::slice::from_ref(&v))?;
        f.push(v);
    }
    Ok(())
}

/// 系の面 a（往路）・b がブロックの木の同じ面か
fn same_face(map: &[SurfOrigin], a: usize, b: usize) -> bool {
    let (x, y) = match (&map[a].face, &map[b].face) {
        (Some(x), Some(y)) => (x, y),
        (x, y) => return x.is_none() && y.is_none(),
    };
    if x.node != y.node || x.cb || y.cb {
        return false;
    }
    if !y.back {
        return x.index == y.index;
    }
    // 復路は逆の順にたどる（往路の面の数から引く）
    let n = (map.iter().filter_map(|o| o.face.as_ref()))
        .filter(|f| f.node == x.node && !f.cb && !f.back && f.pass == 0)
        .count();
    x.index + y.index + 1 == n
}

/// 系の面 j が、光束がもう一度通る BS（か、中に BS・戻る鏡のある品）の面なら、上書きを断る理由
fn passed_again(map: &[SurfOrigin], blocks: &[Block], j: usize) -> Option<&'static str> {
    let x = map[j].face.as_ref()?;
    let again = (map.iter().filter_map(|o| o.face.as_ref()))
        .any(|f| f.node == x.node && (f.back, f.pass) != (x.back, x.pass));
    let block = crate::writeback::node(blocks, &x.node).filter(|_| again)?;
    if matches!(block, Block::Splitter { .. }) {
        return Some("the beam passes the beam splitter more than once, through different surfaces (change the beam splitter itself)");
    }
    map[j].edit.turns.then_some(
        "the beam passes this catalog item more than once, and it has a beam splitter or a mirror that goes back inside (change the item itself)",
    )
}

/// 系の面 j（往路）が、そこから来た道を戻る鏡か（置き方の戻りの座標ブレークの次から復路）
fn turns_back(s: &System, map: &[SurfOrigin], j: usize) -> bool {
    s.surfaces[j].is_mirror()
        && (j + 1..map.len())
            .find(|&k| map[k].back || !s.surfaces[k].is_coord_break())
            .is_some_and(|k| map[k].back)
}

/// 復路で系の面 j（ブロックの面 i）へ入る前の間隔、つまり往路の面 i の後の間隔の厚さを持つ系の面。面 j のブロックの
/// 置き方の入口の座標ブレークの手前（置き方の外）
fn back_gap(s: &System, map: &[SurfOrigin], j: usize) -> Option<usize> {
    let mut k = j.checked_sub(1)?;
    while s.surfaces[k].is_coord_break() && map[k].back && map[k].placed && map[k].ret.is_none() {
        k = k.checked_sub(1)?;
    }
    Some(k)
}

/// 面から次の面までの間隔のうち、面の厚さのほかにある分
#[derive(Default)]
struct GapRest {
    /// 置き方の戻りの座標ブレークと、その厚さに入っている戻りの分（残りは後ろの空気）
    rets: Vec<(usize, f64)>,
    /// ブロックの最後の面の厚さに入っている、ブロックの後ろの空気
    after: f64,
    /// 次に置いた群の頭の空気の和（入口の座標ブレークの厚さ。置いた群と一緒に傾くので、そのまま残す）
    lead: f64,
}

impl GapRest {
    /// ブロック key の往路の範囲 v の i 番目の面 j から、範囲の次の面まで。最後の面ならブロックの終わりまで（後ろの空気は
    /// ブロックの外）
    fn new(
        s: &System,
        map: &[SurfOrigin],
        v: &[Option<usize>],
        i: usize,
        j: usize,
        key: &BlockKey,
    ) -> GapRest {
        let Some(next) = v.get(i + 1).copied().flatten() else {
            return GapRest::to_end(s, map, j, key).unwrap_or_default();
        };
        let enters = crate::replace_ret::entrances(map);
        let ret = |k: usize| {
            let r = map[k].ret.as_ref().filter(|r| r.tail.is_some())?;
            Some((k, r.t2))
        };
        GapRest {
            after: 0.0,
            rets: (j + 1..next).filter_map(ret).collect(),
            lead: (j + 1..next)
                .filter(|k| enters.contains(k))
                .map(|k| s.surfaces[k].t)
                .sum(),
        }
    }

    /// ブロック key の最後の面 j から、ブロックの終わりまで
    fn to_end(s: &System, map: &[SurfOrigin], j: usize, key: &BlockKey) -> Option<GapRest> {
        let inside = |o: &SurfOrigin| match key {
            BlockKey::Id(id) => o.is_in(id),
            BlockKey::Site(k) => o.mods.contains(k),
        };
        let air =
            |k: usize| crate::surface_edit::signs_at(s, k).t * map[k].edit.after(|x| x == key);
        let first = map.get(j).filter(|o| !o.back)?;
        let run = (j + 1..map.len())
            .take_while(|&k| inside(&map[k]) && map[k].back == first.back)
            .take_while(|&k| s.surfaces[k].is_coord_break());
        // 戻りの後ろのうちブロックの中の空気だけを除く（無ければ触らない）
        let rets = run.filter_map(|k| {
            let r = map[k].ret.as_ref().filter(|r| r.tail.is_some())?;
            let (t, keep) = (s.surfaces[k].t, r.t2 + air(k));
            ((t - keep).abs() > 1e-12 * (1.0 + t.abs())).then_some((k, keep))
        });
        Some(GapRest {
            after: air(j),
            rets: rets.collect(),
            lead: 0.0,
        })
    }

    /// 間隔のうち、面の厚さのほかの分
    fn sum(&self, s: &System) -> f64 {
        let behind = self.rets.iter().map(|&(k, t2)| s.surfaces[k].t - t2);
        behind.sum::<f64>() + self.lead - self.after
    }
}

/// 面の値の上書き 1 つ（n はブロックの面の数、bare はこの面の上書きに Binary 1 の項があって正規化半径が無いか）
#[allow(clippy::too_many_arguments)]
fn apply_surface_edit(
    s: &mut System,
    map: &[SurfOrigin],
    blocks: &[Block],
    label: &str,
    key: &BlockKey,
    e: &SurfaceEdit,
    n: usize,
    fwd: &[Vec<Option<usize>>],
    back: &[Vec<Option<usize>>],
    turned: bool,
    bare: bool,
) -> lensbench_core::Result<()> {
    let err = |why: lensbench_core::Error| {
        why.map_message(|why| {
            format!(
                "surface_edits: block {} surface {}: {why}",
                label, e.surface
            )
        })
    };
    {
        let i = e.surface;
        if i >= n {
            return Err(format!(
                "surface_edits: block {} surface {} ({n} surfaces)",
                label, e.surface
            )
            .into());
        }
        // 折り返した面の厚さ・媒質は往路の面とは別の面（鏡の後ろの厚さ・反射の向こう側の媒質）に入るので、
        // 光束の turn で折り返す玉の厚さ・材料は変えない（形・膜などは通った面に当てる）
        let gap_keys = ["t", "medium", "dn", "disp", "nd", "vd", "dpgf"];
        if turned && (e.set.keys().any(|k| gap_keys.contains(&k.as_str()))) {
            return Err(err(
                "the thickness and material of a lens turned in by a beam turn can't be changed (change the lens itself)".into(),
            ));
        }
        // 往路の最初に通る系の面と、その上書きの前の厚さ
        let Some(j0) = fwd.iter().find_map(|v| v.get(i).copied().flatten()) else {
            return Ok(());
        };
        let mut t0 = s.surfaces[j0].t;
        if let Some(v) = fwd.iter().find(|v| v.get(i) == Some(&Some(j0))) {
            t0 += GapRest::new(s, map, v, i, j0, key).sum(s);
        }
        // 正規化半径を省くと項の大きさが決まらない（面の行に書くときと同じく誤り）
        let binary1 = e.set.get("action").and_then(|a| a.get("binary1"));
        if bare && binary1.is_some() && s.surfaces[j0].bin1().is_none() {
            return Err(err("binary1: write phase.norm with phase.terms".into()));
        }
        if !turned
            && turns_back(s, map, j0)
            && (e.set.keys().any(|k| gap_keys.contains(&k.as_str())))
        {
            return Err(err(
                "change the thickness and material next to a mirror that goes back in the block in front of the mirror"
                    .into(),
            ));
        }
        // BS は通るたびに出入りの口が違い、番号の同じ面が同じ面とは限らない（後ろの間隔・媒質も違う）
        if let Some(why) = passed_again(map, blocks, j0) {
            return Err(err(why.into()));
        }
        if let Some(why) = e.set.keys().find_map(|k| map[j0].edit.refused(k)) {
            return Err(err(why.into()));
        }
        // 復路の範囲ごとの同じ面。番号は経路で変わる（群の中の鏡で戻るなど）ので、木の同じ面を探す
        let ret: Vec<Option<usize>> = (back.iter())
            .map(|v| {
                if turned {
                    return v.get(i).copied().flatten();
                }
                (v.iter().flatten().copied()).find(|&j| same_face(map, j0, j))
            })
            .collect();
        // 復路に当てる値（往路の最初の面の符号）
        let mut first: Option<EditValues> = None;
        for v in fwd {
            let j = match v.get(i) {
                Some(Some(j)) => *j,
                // 光束の turn で折り返した玉の、この範囲で通らない面
                Some(None) => continue,
                None => {
                    return Err(err(
                        "the ranges in the same direction have different numbers of surfaces"
                            .into(),
                    ))
                }
            };
            // 往路を戻る鏡の後に続く玉など、同じ番号でも違う面
            if !turned && !same_face(map, j0, j) {
                return Err(err(
                    "the ranges in the same direction pass different surfaces".into(),
                ));
            }
            let (named, data) = edit_fields(s, e, j).map_err(err)?;
            let mut f = edit_ops::surf_fields(&Value::Object(named))
                .map_err(|x| format!("surface_edits: {x}"))?;
            if !f.is_empty() {
                // 反射する面に媒質を入れると屈折の面になり、後ろの面が反射した向きのまま残る
                let mirror = s.surfaces[j].is_mirror();
                // 厚さはブロックの次の面までの間隔の全部（最後の面ならブロックの終わりまで）。傾けた範囲の後ろの空気は戻りの
                // 座標ブレークにあるので除き、次の傾けた群の頭の空気は面の厚さから引き、ブロックの後ろの空気は足す。面の値を
                // 書くとソルブを解くので、書く前に直す
                let mut own = f.clone();
                let t = own.iter_mut().find(|(k, _)| k == "t").map(|x| &mut x.1);
                if let Some(lensbench_core::edit::SurfValue::Num(t)) = t {
                    let rest = GapRest::new(s, map, v, i, j, key);
                    *t += rest.after - rest.lead;
                    if !rest.rets.is_empty() {
                        s.edit_raw(|rx| {
                            rest.rets.iter().for_each(|&(k, t2)| rx.surfaces[k].t = t2);
                            Ok(())
                        })?;
                    }
                }
                set_fields(s, j, &mut own).map_err(err)?;
                // 種類の替えで直した係数は、復路の同じ面にも当てる
                if !f.iter().any(|(k, _)| k == "asph") {
                    f.extend(own.into_iter().filter(|(k, _)| k == "asph"));
                }
                if mirror && !s.surfaces[j].is_mirror() {
                    return Err(err(
                        "the medium of a mirror can't be changed (change the block instead)".into(),
                    ));
                }
            }
            if !data.is_empty() {
                edit_ops::set_surface_data(s, j, &data).map_err(err)?;
            }
            first.get_or_insert((f, data));
        }
        let Some((f, data)) = first else {
            return Ok(());
        };
        let has_data = !data.is_empty();
        if has_data && !back.is_empty() {
            if ["t", "mat", "dn", "disp"]
                .iter()
                .any(|k| data.get(*k).is_some())
            {
                return Err(err(
                    "change the thickness and material of a round-trip block with the names t and material".into(),
                ));
            }
            // 復路では面の前後が入れ替わり向きも逆になるので、前後の傾き偏心はそのまま当てられない
            if ["before", "after"].iter().any(|k| data.get(*k).is_some()) {
                return Err(err(
                    "tilts and decenters before or after surfaces of a round-trip block can't be changed (use the block decenter and tilt)"
                        .into(),
                ));
            }
            for &j in ret.iter().flatten() {
                edit_ops::set_surface_data(s, j, &data).map_err(err)?;
            }
        }
        // 復路は逆の順にたどる: 面の値（曲率・コーニック・半径など）は同じ面に同じ値、面の後の媒質の値（材料）は 1 つ前に
        // 通る面に、厚さは同じ間隔の面に（符号が逆）。往路の最後の面の後はブロックの外（後の空気）なので、往復する
        // ブロックでは変えない
        let (face, gap): (Vec<_>, Vec<_>) = f.into_iter().partition(|(k, _)| {
            !matches!(
                k.as_str(),
                "t" | "material" | "dn" | "disp" | "nd" | "vd" | "dpgf"
            )
        });
        if !gap.is_empty() && !back.is_empty() && i + 1 == n {
            return Err(err(
                "change the thickness and material of the last surface of a round-trip block in the air block after it"
                    .into(),
            ));
        }
        let (thick, medium): (Vec<_>, Vec<_>) = gap.into_iter().partition(|(k, _)| k == "t");
        for &j in ret.iter().flatten() {
            if !face.is_empty() {
                s.set_surface_fields(j, &face).map_err(err)?;
            }
            // 面の間の座標ブレークは媒質を持たない。鏡で戻るなら、往路の媒質が鏡の後もそのまま続く
            let prev = (0..j)
                .rev()
                .find(|&k| !s.surfaces[k].is_coord_break())
                .filter(|&k| !s.surfaces[k].is_mirror());
            if let (false, Some(k)) = (medium.is_empty(), prev) {
                s.set_surface_fields(k, &medium).map_err(err)?;
            }
            if let (Some((key, lensbench_core::edit::SurfValue::Num(t))), Some(k)) =
                (thick.first(), back_gap(s, map, j))
            {
                // 傾けた置き方の戻りの分が入った厚さは、往路と同じだけ変える
                let was = s.surfaces[k].t;
                let same = !t0.is_finite() || (was + t0).abs() <= 1e-12 * (1.0 + t0.abs());
                let t = if same { -t } else { was - (t - t0) };
                let v = lensbench_core::edit::SurfValue::Num(t);
                s.set_surface_fields(k, &[(key.clone(), v)]).map_err(err)?;
            }
        }
    }
    Ok(())
}

/// 展開中に覚えた木のブロックのアドレス（[`SurfOrigin::leaf`]）を、面の名前 [`FaceId`] にする
pub(crate) fn name_faces(
    map: &mut [crate::SurfOrigin],
    sf: &[Surface],
    nodes: &std::collections::HashMap<usize, crate::NodePath>,
) {
    // (ブロック, 向き) ごとのたどった範囲の数。BS の腕などを写してたどったブロックは、アドレスが違っても木の位置で数える
    let mut passes: std::collections::HashMap<(crate::NodePath, bool), usize> =
        std::collections::HashMap::new();
    let mut prev: Option<(crate::NodePath, bool)> = None;
    let enters = crate::replace_ret::entrances(map);
    // 範囲の中の面・座標ブレークの数
    let mut k = [0usize; 2];
    for (j, o) in map.iter_mut().enumerate() {
        let leaf = std::mem::take(&mut o.leaf);
        let Some(node) = nodes.get(&leaf) else {
            prev = None;
            continue;
        };
        let key = (node.clone(), o.back);
        let n = passes.entry(key.clone()).or_insert(0);
        if prev.as_ref() != Some(&key) {
            *n += 1;
            k = [0, 0];
        }
        let cb = sf[j].is_coord_break();
        o.face = Some(crate::FaceId {
            node: node.clone(),
            back: o.back,
            pass: *n - 1,
            cb,
            ret: o.ret.is_some(),
            enter: enters.contains(&j),
            index: k[cb as usize],
        });
        k[cb as usize] += 1;
        prev = Some(key);
    }
}

/// 展開した系の面の名前（[`lensbench_core::Prescription::surface_names`]）: id のあるブロック・群・取り込みの中のブロック
/// （道 `T/L2`）の面を、プロジェクトの中の面の指し方（[`crate::SurfAt::text`]）と同じ文字 `id:i`・`id:cbi`・`id:i:back`・
/// `id:i:pN` で。番号の付け方は [`block_face_of`] と同じ（往路の 1 回目は [`block_face`]、ほかは通った範囲ごと）
pub(crate) fn surface_names(s: &System, map: &[SurfOrigin]) -> Vec<lensbench_core::SurfName> {
    let mut ids: Vec<&str> = Vec::new();
    for o in map {
        for b in &o.blocks {
            if !ids.contains(&b.as_str()) {
                ids.push(b);
            }
        }
    }
    let mut out = Vec::new();
    let mut put = |name: String, j: usize| out.push(lensbench_core::SurfName { name, surface: j });
    for id in ids {
        let all = passes(s, map, |o| o.is_in(id));
        for back in [false, true] {
            let runs = crate::block_runs(map, id, Some(back));
            for (k, (&x, p)) in runs
                .iter()
                .zip(all.iter().filter(|p| p.back == back))
                .enumerate()
            {
                let tail = match (back, k) {
                    (false, 0) => String::new(),
                    (false, k) => format!(":p{k}"),
                    (true, 0) => ":back".to_string(),
                    (true, k) => format!(":back:p{k}"),
                };
                for (i, j) in p.faces.iter().enumerate() {
                    if let Some(j) = *j {
                        put(format!("{id}:{i}{tail}"), j);
                    }
                }
                if !back {
                    for (i, j) in cbs_in(s, map, x).into_iter().enumerate() {
                        put(format!("{id}:cb{i}{tail}"), j);
                    }
                }
            }
        }
    }
    out
}
