//! 非順次の経路を順次の系へ戻す: 経路の表の出来事の列が、場面の系（光束・BS の経路）・ゴーストの展開・足した光束の
//! 系の順次の経路と同じかを確かめる（干渉・MTF などへ回すため）

use lensbench_core::{Result, System};
use lensbench_project::raypath::{EventKind, RayPath};
use lensbench_project::scene::{ObjectKind, Scene};

/// 出来事の列が同じか（全反射は反射と同じ、[`EventKind::folded`]）
pub fn same_events(a: &[(usize, EventKind)], b: &[(usize, EventKind)]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.0 == y.0 && x.1.folded() == y.1.folded())
}

/// 非順次で出来事にならない面（絞り、ガラスの中の働きの無い面）か
fn silent(sc: &Scene, f: usize) -> bool {
    let face = &sc.faces[f];
    let kind = sc.objects[face.object].kind;
    kind == ObjectKind::Stop
        || (kind == ObjectKind::Lens
            && face.minus.label() == face.plus.label()
            && face.coat.is_empty())
}

/// 順次の経路 path を、面の対応 to_face（系の面 → 場面の面）で場面の面の出来事の列に（非順次で出来事にならない面と
/// 場面に無い面は除く）
pub fn scene_events(
    sc: &Scene,
    path: &RayPath,
    to_face: impl Fn(usize) -> Option<usize>,
) -> Vec<(usize, EventKind)> {
    path.0
        .iter()
        .filter_map(|e| {
            let f = to_face(e.surf)?;
            (!silent(sc, f)).then_some((f, e.kind))
        })
        .collect()
}

/// 場面の系 k（[`Scene::systems`] の番号、順次の系 s）の主の経路が events と同じか
pub fn is_system_path(
    sc: &Scene,
    k: usize,
    s: &System,
    events: &[(usize, EventKind)],
) -> Result<bool> {
    let p = RayPath::sequential(s, None)?;
    Ok(same_events(
        &scene_events(sc, &p, |j| sc.face_of(k, j)),
        events,
    ))
}

/// 場面の系 k の面 a・b（b < a）で反射するゴーストのうち、events と同じ経路の (a, b)。events の反射の面（どれも系 k
/// の面）に当たる系の面（鏡を除く）の組から探す。鏡で折り返す系（往復）は 1 つの面が往きと戻りの 2 つの系の面になり、主の経路の
/// 鏡の反射も出来事に入るので、反射の数は 2 より多くなる
pub fn ghost_of(
    sc: &Scene,
    k: usize,
    s: &System,
    events: &[(usize, EventKind)],
) -> Result<Option<(usize, usize)>> {
    let mut cand: Vec<usize> = Vec::new();
    for e in events.iter().filter(|e| e.1.reflects()) {
        let refs: Vec<usize> = sc.faces[e.0]
            .refs
            .iter()
            .filter(|r| r.system == k)
            .map(|r| r.surf)
            .collect();
        if refs.is_empty() {
            return Ok(None);
        }
        // 鏡の反射は系の主の経路のもの（鏡はゴーストの反射の面にならない）
        cand.extend(refs.into_iter().filter(|&j| !s.surfaces[j].is_mirror()));
    }
    cand.sort_unstable();
    cand.dedup();
    for (i, &a) in cand.iter().enumerate() {
        for &b in &cand[..i] {
            let Ok(p) = RayPath::ghost(s, None, a, b) else {
                continue;
            };
            if same_events(&scene_events(sc, &p, |j| sc.face_of(k, j)), events) {
                return Ok(Some((a, b)));
            }
        }
    }
    Ok(None)
}

/// 場面の面 f の、玉の面の書き方（光束の `turn` の JSON）: 場面の系ごとの面の書き方 keys（[`Scene::systems`] の順、
/// 系の面ごと）から
pub fn face_key(
    sc: &Scene,
    keys: &[Vec<Option<serde_json::Value>>],
    f: usize,
) -> Option<serde_json::Value> {
    sc.faces[f]
        .refs
        .iter()
        .find_map(|r| keys.get(r.system)?.get(r.surf)?.clone())
}

/// 場面に無い順次の系 s（足した光束の系など）の主の経路が events と同じか。系の面は同じ所（頂点と軸の向き）の場面の
/// 面に対応させる。像面の検出はどの検出器でもよい
pub fn is_placed_path(sc: &Scene, s: &System, events: &[(usize, EventKind)]) -> Result<bool> {
    let p = RayPath::sequential(s, None)?;
    let img = s.image();
    let fr = s.frames();
    let mut got = Vec::new();
    for e in &p.0 {
        if e.surf == img {
            continue;
        }
        let Some(f) = fr
            .surf
            .get(e.surf)
            .copied()
            .flatten()
            .and_then(|q| face_at(sc, &q))
        else {
            continue;
        };
        if !silent(sc, f) {
            got.push((f, e.kind));
        }
    }
    let Some((_, last)) = events.last() else {
        return Ok(false);
    };
    Ok(*last == EventKind::Detect && same_events(&got, &events[..events.len() - 1]))
}

/// 順次の系の面の座標 f と同じ所の場面の面（頂点が 1e-7 mm、軸が向きを問わず 1e-9 で合うもの）
fn face_at(sc: &Scene, f: &lensbench_core::system::Frame) -> Option<usize> {
    let ax = [f.r[0][2], f.r[1][2], f.r[2][2]];
    sc.faces.iter().position(|g| {
        let d = (0..3)
            .map(|i| (g.frame.o[i] - f.o[i]).abs())
            .fold(0.0, f64::max);
        let a = g.axis();
        let dot = a[0] * ax[0] + a[1] * ax[1] + a[2] * ax[2];
        d < 1e-7 && dot.abs() > 1.0 - 1e-9 && !g.refs.is_empty()
    })
}
