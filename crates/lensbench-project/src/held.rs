//! 機構部品が保持する素子の面（[`lensbench_core::mech::MechPart::holds`]）。光が同じ素子を 2 回以上通る系（鏡の `back` の
//! 復路、BS を 2 回通る経路）では、どの回の面も入れる（2 回目に当たるミラーの外の光も切るため）
use crate::expand::{block_runs, SurfOrigin};
use lensbench_core::System;

/// id のブロック・群の面（座標ブレークを除く、たどった順）。ブロックが系に無ければ None
pub(crate) fn block_faces(s: &System, map: &[SurfOrigin], id: &str) -> Option<Vec<usize>> {
    let runs = block_runs(map, id, None);
    (!runs.is_empty()).then(|| {
        runs.into_iter()
            .flat_map(|r| r[0]..=r[1])
            .filter(|&j| is_face(s, j))
            .collect()
    })
}

/// k 番目の枠付きの品の面（座標ブレークを除く、たどった順）。品の番号は枠を足した往路の面だけが持つので、ほかの回の面は
/// プロジェクトの木の同じブロックから引く
pub(crate) fn item_faces(s: &System, map: &[SurfOrigin], k: usize) -> Vec<usize> {
    let node = |j: usize| map[j].face.as_ref().map(|f| &f.node);
    let item = (0..map.len())
        .find(|&j| map[j].frame == Some(k))
        .and_then(node);
    (0..map.len())
        .filter(|&j| map[j].frame == Some(k) || (item.is_some() && node(j) == item))
        .filter(|&j| is_face(s, j))
        .collect()
}

fn is_face(s: &System, j: usize) -> bool {
    s.surfaces.get(j).is_some_and(|d| !d.is_coord_break())
}
