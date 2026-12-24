//! 機構部品が保持する素子の面（[`lensbench_core::mech::MechPart::holds`]）。光が同じ素子を 2 回以上通る系（鏡の `back` の
//! 復路、BS を 2 回通る経路、プリズムの `pass`）では、どの回の面も入れる（2 回目に当たるミラーの外の光も切るため）
use crate::expand::SurfOrigin;
use lensbench_core::System;
use std::sync::Arc;

/// id のブロック・群 `ids` の面（座標ブレークを除く、id の順・たどった順）。同じ面は 1 度だけ。系に無い id は warn に書く
pub(crate) fn faces(
    s: &System,
    map: &[SurfOrigin],
    ids: &[String],
    tag: &str,
    warn: &mut Vec<String>,
) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for b in ids {
        let held = |o: &SurfOrigin| o.is_in(b) || o.joined.contains(b);
        if b.is_empty() || !map.iter().any(held) {
            warn.push(format!("{tag}: no block {b} for holds"));
            continue;
        }
        for j in element_faces(s, map, |j| held(&map[j])) {
            if !out.contains(&j) {
                out.push(j);
            }
        }
    }
    out
}

/// k 番目の枠付きの品の面（座標ブレークを除く、たどった順）。品の番号は枠を足した往路の面だけが持つので、ほかの回の面は
/// プロジェクトの木の同じブロックから引く
pub(crate) fn item_faces(s: &System, map: &[SurfOrigin], k: usize) -> Vec<usize> {
    let node = |j: usize| map[j].face.as_ref().map(|f| &f.node);
    let item = (0..map.len())
        .find(|&j| map[j].frame == Some(k))
        .and_then(node);
    element_faces(s, map, |j| {
        map[j].frame == Some(k) || (item.is_some() && node(j) == item)
    })
}

/// `own` の面と、その中のプリズムをもう 1 度通る面（`pass` のブロックは別の id なので、立体の形 [`SurfOrigin::outline`] が
/// 同じことで引く）
fn element_faces(s: &System, map: &[SurfOrigin], own: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut solids: Vec<&Arc<_>> = Vec::new();
    for o in (0..map.len()).filter(|&j| own(j)).map(|j| &map[j]) {
        if let Some(x) = &o.outline {
            if !solids.iter().any(|q| Arc::ptr_eq(q, x)) {
                solids.push(x);
            }
        }
    }
    let again = |j: usize| {
        let o = map[j].outline.as_ref();
        o.is_some_and(|x| solids.iter().any(|q| Arc::ptr_eq(q, x)))
    };
    (0..map.len())
        .filter(|&j| own(j) || again(j))
        .filter(|&j| is_face(s, j))
        .collect()
}

fn is_face(s: &System, j: usize) -> bool {
    s.surfaces.get(j).is_some_and(|d| !d.is_coord_break())
}
