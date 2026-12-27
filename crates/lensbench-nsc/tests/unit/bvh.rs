//! `lensbench_nsc::bvh` と `Tracer::nearest` の単体試験:
//! 1. 乱数場面・同じ重心・厚さ 0 の箱・方向成分 0（`-0.0` を含む）の光線・深さ `MAX_DEPTH` に届く木で BVH と全数走査を比べる
//! 2. 同じ物と別の物の面が 3 つ以上 `SELF_EPS` の中に重なるとき、訪問順の全順列で同じ面を選ぶ

use lensbench_core::coating::{Coatings, C64};
use lensbench_core::form::Form;
use lensbench_core::freeform::{GridCells, GridSag};
use lensbench_core::material::Material;
use lensbench_core::math::{normalize, V3};
use lensbench_core::rng::CounterRng;
use lensbench_core::surface::Surface;
use lensbench_core::system::Frame;
use lensbench_core::System;
use lensbench_formats::zmx::{load_with, LoadOptions};
use lensbench_nsc::bvh::{slab_t, Bvh, MAX_DEPTH};
use lensbench_nsc::geom::{face_hit_t, select_nearest_hits, MIN_T, SELF_EPS};
use lensbench_nsc::{DetectorSpec, NscOpts, StartRay, Tracer};
use lensbench_project::scene::{Face, Object, ObjectKind, Scene, Shape};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_sys(name: &str) -> System {
    let opt = LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    load_with(&root().join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap()
}

fn inv_dir(d: V3) -> V3 {
    [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]]
}

fn slab_interval(lo: V3, hi: V3, p: V3, inv: V3) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (0.0f64, f64::INFINITY);
    for a in 0..3 {
        let (mut ta, mut tb) = ((lo[a] - p[a]) * inv[a], (hi[a] - p[a]) * inv[a]);
        if ta.is_nan() || tb.is_nan() {
            if p[a] < lo[a] || p[a] > hi[a] {
                return None;
            }
            continue;
        }
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
        }
        t0 = t0.max(ta);
        t1 = t1.min(tb);
        if t0 > t1 {
            return None;
        }
    }
    if !t0.is_finite() {
        return None;
    }
    Some((t0, t1))
}

/// 箱ごとの真の交点距離（箱を貫く区間 [t0, t1] 内の点）と BVH の結果が一致するかを全数走査で確かめる
fn check_bvh_against_brute(
    boxes: &[(usize, [V3; 2])],
    fracs: &[f64],
    rays: &[(V3, V3)],
    tag: &str,
) {
    let bvh = Bvh::build(boxes);
    let mut box_by_id = vec![[[0.0; 3]; 2]; fracs.len()];
    for &(id, bx) in boxes {
        box_by_id[id] = bx;
    }
    let prim_hit = |id: usize, bx: [V3; 2], p: V3, inv: V3| -> Option<f64> {
        let (t0, t1) = slab_interval(bx[0], bx[1], p, inv)?;
        // slab_t との一致も同時に確かめる
        assert_eq!(slab_t(bx[0], bx[1], p, inv, f64::INFINITY), Some(t0));
        let span = if t1.is_finite() { t1 - t0 } else { 0.0 };
        Some(t0 + fracs[id] * span)
    };
    for (ri, &(p, d)) in rays.iter().enumerate() {
        let inv = inv_dir(d);
        let mut brute_t_min = f64::INFINITY;
        let mut brute_cands: Vec<(usize, f64)> = Vec::new();
        for &(id, bx) in boxes {
            if let Some(t) = prim_hit(id, bx, p, inv) {
                brute_t_min = brute_t_min.min(t);
                brute_cands.push((id, t));
            }
        }
        let brute_best = brute_cands
            .iter()
            .copied()
            .filter(|&(_, t)| t <= brute_t_min + SELF_EPS)
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));

        let mut bvh_t_min = f64::INFINITY;
        let mut bvh_cands: Vec<(usize, f64)> = Vec::new();
        bvh.visit(p, inv, f64::INFINITY, |id| {
            let bx = box_by_id[id];
            if let Some(t) = prim_hit(id, bx, p, inv) {
                bvh_t_min = bvh_t_min.min(t);
                bvh_cands.push((id, t));
            }
            bvh_t_min
        });
        assert_eq!(
            bvh_t_min, brute_t_min,
            "{tag} ray {ri}: t_min mismatch {bvh_t_min} vs {brute_t_min}"
        );
        // 全数走査で [t_min, t_min + SELF_EPS] に入る箱は BVH でも必ず訪問される
        for &(id, t) in &brute_cands {
            if t <= brute_t_min + SELF_EPS {
                assert!(
                    bvh_cands.iter().any(|&(bid, _)| bid == id),
                    "{tag} ray {ri}: missed box {id} at t={t} (t_min={brute_t_min})"
                );
            }
        }
        let bvh_best = bvh_cands
            .iter()
            .copied()
            .filter(|&(_, t)| t <= bvh_t_min + SELF_EPS)
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        assert_eq!(bvh_best, brute_best, "{tag} ray {ri}: best mismatch");
    }
}

fn tree_depth(bvh: &Bvh, id: usize) -> usize {
    let n = &bvh.nodes[id];
    if n.count > 0 {
        0
    } else {
        1 + tree_depth(bvh, id + 1).max(tree_depth(bvh, n.index as usize))
    }
}

#[test]
fn randomized_overlapping_degenerate_and_deep_bvh_match_bruteforce() {
    let rng = CounterRng::new(0x5eed_2341);
    let mut s = rng.stream(0, 0, 0);
    let mut next = || s.next_uniform();

    // 1. 乱数の箱の場面（大小の箱・重なる箱・平らな箱）× 250 本の乱数光線
    for scene_i in 0..4 {
        let n = 60 + scene_i * 25;
        let mut boxes = Vec::with_capacity(n);
        let mut fracs = Vec::with_capacity(n);
        for id in 0..n {
            let cx = (next() - 0.5) * 40.0;
            let cy = (next() - 0.5) * 40.0;
            let cz = (next() - 0.5) * 40.0;
            let hx = if id % 7 == 0 { 0.0 } else { next() * 6.0 };
            let hy = if id % 11 == 0 { 0.0 } else { next() * 6.0 };
            let hz = if id % 5 == 0 { 0.0 } else { next() * 6.0 };
            boxes.push((
                id,
                [[cx - hx, cy - hy, cz - hz], [cx + hx, cy + hy, cz + hz]],
            ));
            fracs.push(next());
        }
        let mut rays = Vec::with_capacity(250);
        for _ in 0..250 {
            let p = [
                (next() - 0.5) * 60.0,
                (next() - 0.5) * 60.0,
                (next() - 0.5) * 60.0,
            ];
            let d = normalize([next() - 0.5, next() - 0.5, next() - 0.5]);
            rays.push((p, d));
        }
        check_bvh_against_brute(&boxes, &fracs, &rays, &format!("random_{scene_i}"));
    }

    // 2. 重心がすべて [0, 0, 0] に重なる箱（SAH が分割できず中央値分割へ落ちる）
    let mut same_ctr = Vec::new();
    let mut same_fracs = Vec::new();
    for id in 0..64 {
        let rx = 0.5 + (id as f64) * 0.25;
        let ry = 0.5 + ((63 - id) as f64) * 0.25;
        let rz = 0.5 + ((id * 7 % 64) as f64) * 0.2;
        same_ctr.push((id, [[-rx, -ry, -rz], [rx, ry, rz]]));
        same_fracs.push(next());
    }
    let mut rays_ctr = Vec::new();
    for _ in 0..200 {
        let p = [
            (next() - 0.5) * 40.0,
            (next() - 0.5) * 40.0,
            (next() - 0.5) * 40.0,
        ];
        let d = normalize([next() - 0.5, next() - 0.5, next() - 0.5]);
        rays_ctr.push((p, d));
    }
    check_bvh_against_brute(&same_ctr, &same_fracs, &rays_ctr, "same_centroid");

    // 3. 厚さ 0 の面（XY・YZ・XZ 平面と線・点）＋ 方向成分 0（-0.0・角をかすめる・箱の中の始点）
    let flat_boxes = vec![
        (0, [[-2.0, -2.0, 5.0], [2.0, 2.0, 5.0]]),  // XY 平面 z=5
        (1, [[3.0, -2.0, 1.0], [3.0, 2.0, 6.0]]),   // YZ 平面 x=3
        (2, [[-1.0, 4.0, 2.0], [4.0, 4.0, 8.0]]),   // XZ 平面 y=4
        (3, [[1.0, 1.0, 3.0], [1.0, 1.0, 9.0]]),    // Z 軸に平行な線分
        (4, [[-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]]), // 原点を囲む箱
        (5, [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]),    // 原点の 1 点
    ];
    let flat_fracs = vec![0.0, 0.4, 0.8, 0.0, 0.5, 0.0];
    let axis_rays = vec![
        ([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 0.0], [-0.0, -0.0, 1.0]),
        ([0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, 0.0], [1.0, 0.0, -0.0]),
        ([3.0, 0.0, 0.0], [0.0, 0.0, 1.0]), // YZ 平面 x=3 の真上を Z 方向へ
        ([3.0, 2.0, 0.0], [0.0, 0.0, 1.0]), // 箱 1 の角をかすめる
        ([2.0, 2.0, 0.0], [0.0, 0.0, 1.0]), // 箱 0 の角をかすめる
        ([1.0, 1.0, 0.0], [-0.0, 0.0, 1.0]), // 線分 3 の真上
        ([10.0, 0.0, 0.0], [0.0, 0.0, 1.0]), // 平行に外れる
        ([10.0, 0.0, 0.0], [-0.0, -0.0, -1.0]), // 逆向き・負のゼロ
        ([0.2, -0.3, 0.4], [0.0, 0.0, 1.0]), // 箱 4 の中から
        ([0.0, 4.0, 0.0], [1.0, 0.0, 0.0]), // XZ 平面 y=4 の中を X 方向へ
    ];
    check_bvh_against_brute(&flat_boxes, &flat_fracs, &axis_rays, "flat_zero_dir");
    // 退化した方向 [0, 0, -0.0] で箱の外なら slab_t は None を返す（無限大を返さない）
    assert!(slab_t(
        [1.0, 1.0, 1.0],
        [2.0, 2.0, 2.0],
        [0.0, 0.0, 0.0],
        inv_dir([0.0, 0.0, -0.0]),
        f64::INFINITY
    )
    .is_none());

    // 4. MAX_DEPTH (60) に届く深い木（指数的に離れた 80 個の箱で SAH が毎回 1 つだけ切り離す）
    let mut deep_boxes = Vec::with_capacity(80);
    let mut deep_fracs = Vec::with_capacity(80);
    for k in 0..80 {
        let z = 16f64.powi(k as i32);
        deep_boxes.push((k, [[-10.0, -10.0, z], [10.0, 10.0, 1.5 * z]]));
        deep_fracs.push(0.25);
    }
    let deep_bvh = Bvh::build(&deep_boxes);
    assert_eq!(tree_depth(&deep_bvh, 0), MAX_DEPTH);
    assert!(deep_bvh.nodes.iter().any(|n| n.count > 2));
    let mut deep_rays = vec![
        ([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1e100], [0.0, 0.0, -1.0]),
        ([10.0, -10.0, 0.0], [-0.0, 0.0, 1.0]),
        ([11.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 5.0], normalize([1e-3, -1e-3, 1.0])),
    ];
    for _ in 0..40 {
        let p = [(next() - 0.5) * 24.0, (next() - 0.5) * 24.0, 0.0];
        let d = normalize([(next() - 0.5) * 0.1, (next() - 0.5) * 0.1, 1.0]);
        deep_rays.push((p, d));
    }
    check_bvh_against_brute(&deep_boxes, &deep_fracs, &deep_rays, "deep_max_depth");
    // 逆順に入れても同様に一致
    deep_boxes.reverse();
    check_bvh_against_brute(&deep_boxes, &deep_fracs, &deep_rays, "deep_reversed");
}

fn empty_face(object: usize, shape: Shape, z: f64) -> Face {
    Face {
        object,
        frame: Frame {
            o: [0.0, 0.0, z],
            r: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        },
        shape,
        minus: Material::Air,
        plus: Material::Air,
        n: [vec![1.0; 8], vec![1.0; 8]],
        coat: String::new(),
        stack: None,
        refs: Vec::new(),
        outline: None,
    }
}

fn plane_shape(extent: f64) -> Shape {
    Shape::Optical {
        surface: Box::new(Surface {
            semi: extent,
            ..Default::default()
        }),
        extent,
    }
}

fn for_each_perm<T: Clone>(items: &mut [T], k: usize, f: &mut impl FnMut(&[T])) {
    if k == items.len() {
        f(items);
        return;
    }
    for i in k..items.len() {
        items.swap(k, i);
        for_each_perm(items, k + 1, f);
        items.swap(k, i);
    }
}

/// 選択規則 `select_nearest_hits` が、3 つ以上の面が `SELF_EPS` の中に重なるときも全順列で同じ 1 面を返す
#[test]
fn selection_is_invariant_across_all_permutations_within_self_eps() {
    let e = SELF_EPS;

    // 1. 同じ物 3 面: 縁 (10.0), 縁 (10.0 + 0.6e), 光学面 (10.0 + 0.8e) -> 光学面 (2) が勝つ
    let faces1 = vec![
        empty_face(
            0,
            Shape::Annulus {
                r0: 4.0,
                r1: 6.0,
                z: 0.0,
            },
            0.0,
        ),
        empty_face(
            0,
            Shape::Cylinder {
                r: 6.0,
                z0: 0.0,
                z1: 2.0,
            },
            0.0,
        ),
        empty_face(0, plane_shape(5.0), 0.0),
    ];
    let mut cands1 = vec![(0, 10.0), (1, 10.0 + 0.6 * e), (2, 10.0 + 0.8 * e)];
    for_each_perm(&mut cands1, 0, &mut |p| {
        assert_eq!(select_nearest_hits(&faces1, p), Some(2), "{p:?}");
    });

    // 2. 同じ物 3 面: 縁 (10.0), 光学面 (10.0 + 0.4e), 光学面 (10.0 + 0.8e) -> 近い方の光学面 (1) が勝つ
    let faces2 = vec![
        empty_face(
            0,
            Shape::Annulus {
                r0: 4.0,
                r1: 6.0,
                z: 0.0,
            },
            0.0,
        ),
        empty_face(0, plane_shape(5.0), 0.0),
        empty_face(0, plane_shape(5.0), 0.0),
    ];
    let mut cands2 = vec![(0, 10.0), (1, 10.0 + 0.4 * e), (2, 10.0 + 0.8 * e)];
    for_each_perm(&mut cands2, 0, &mut |p| {
        assert_eq!(select_nearest_hits(&faces2, p), Some(1), "{p:?}");
    });

    // 3. 同じ物で幅が 1.2 * SELF_EPS をまたぐ 3 面: 縁 (10.0), 縁 (10.0 + 0.6e), 光学面 (10.0 + 1.2e) ->
    //    t_min = 10.0 なので 10.0 + 1.2e は窓の外になり、0 が勝つ
    let mut cands3 = vec![(0, 10.0), (1, 10.0 + 0.6 * e), (2, 10.0 + 1.2 * e)];
    for_each_perm(&mut cands3, 0, &mut |p| {
        assert_eq!(select_nearest_hits(&faces1, p), Some(0), "{p:?}");
    });

    // 4. 別の物とまたぐ非推移の組:
    //    物 0 縁 (10.0), 物 0 光学面 (10.0 + 0.8e), 物 1 光学面 (10.0 + 0.4e) ->
    //    物 0 の代表は 10.0 + 0.8e、物 1 の代表は 10.0 + 0.4e なので全 6 順列で面 2 が勝つ
    let faces4 = vec![
        empty_face(
            0,
            Shape::Annulus {
                r0: 4.0,
                r1: 6.0,
                z: 0.0,
            },
            0.0,
        ),
        empty_face(0, plane_shape(5.0), 0.0),
        empty_face(1, plane_shape(5.0), 0.0),
    ];
    let mut cands4 = vec![(0, 10.0), (1, 10.0 + 0.8 * e), (2, 10.0 + 0.4 * e)];
    for_each_perm(&mut cands4, 0, &mut |p| {
        assert_eq!(select_nearest_hits(&faces4, p), Some(2), "{p:?}");
    });

    // 5. 5 面（2 つの物 × 縁と光学面、全 120 順列）:
    //    物 0: 縁(10.0), 縁(10.0 + 0.2e), 光学面(10.0 + 0.8e) -> 代表 (2, 10.0 + 0.8e)
    //    物 1: 縁(10.0 + 0.3e), 光学面(10.0 + 0.5e) -> 代表 (4, 10.0 + 0.5e) -> 面 4 が勝つ
    let faces5 = vec![
        empty_face(
            0,
            Shape::Annulus {
                r0: 4.0,
                r1: 6.0,
                z: 0.0,
            },
            0.0,
        ),
        empty_face(
            0,
            Shape::Cylinder {
                r: 6.0,
                z0: 0.0,
                z1: 2.0,
            },
            0.0,
        ),
        empty_face(0, plane_shape(5.0), 0.0),
        empty_face(
            1,
            Shape::Annulus {
                r0: 4.0,
                r1: 6.0,
                z: 0.0,
            },
            0.0,
        ),
        empty_face(1, plane_shape(5.0), 0.0),
    ];
    let mut cands5 = vec![
        (0, 10.0),
        (1, 10.0 + 0.2 * e),
        (2, 10.0 + 0.8 * e),
        (3, 10.0 + 0.3 * e),
        (4, 10.0 + 0.5 * e),
    ];
    for_each_perm(&mut cands5, 0, &mut |p| {
        assert_eq!(select_nearest_hits(&faces5, p), Some(4), "{p:?}");
    });

    // 6. 8 個を超える同時ヒット（overflow 経路）と -0.0 / +0.0 / MIN_T の一致
    let faces12: Vec<Face> = (0..12)
        .map(|k| {
            empty_face(
                k / 3,
                if k % 3 == 2 {
                    plane_shape(5.0)
                } else {
                    Shape::Annulus {
                        r0: 1.0,
                        r1: 5.0,
                        z: 0.0,
                    }
                },
                0.0,
            )
        })
        .collect();
    let base12: Vec<(usize, f64)> = vec![
        (0, 0.0),
        (1, 0.2 * e),
        (2, 0.7 * e), // 物 0 代表: 0.7e
        (3, -0.0),
        (4, 0.1 * e),
        (5, 0.3 * e), // 物 1 代表: 0.3e（最小の有効距離）
        (6, 0.4 * e),
        (7, 0.5 * e),
        (8, 0.6 * e),
        (9, 0.8 * e),
        (10, 0.9 * e),
        (11, 0.45 * e),
    ];
    let want = select_nearest_hits(&faces12, &base12);
    assert_eq!(want, Some(5));
    let mut rev12 = base12.clone();
    rev12.reverse();
    assert_eq!(select_nearest_hits(&faces12, &rev12), want);
    for rot in 0..12 {
        let mut rotated = base12.clone();
        rotated.rotate_left(rot);
        assert_eq!(select_nearest_hits(&faces12, &rotated), want);
    }
    // 負の距離（MIN_T の範囲）でも同じ順で動く（物 0 の光学面が -0.0 なら物 1 の 0.3e より近い）
    let mut neg_perm = vec![(0, MIN_T * 0.5), (1, -0.0), (2, 0.3 * e)];
    for_each_perm(&mut neg_perm, 0, &mut |p| {
        assert_eq!(select_nearest_hits(&faces4, p), Some(1), "{p:?}");
    });
    let mut neg_perm2 = vec![(0, MIN_T * 0.5), (1, 0.5 * e), (2, 0.3 * e)];
    for_each_perm(&mut neg_perm2, 0, &mut |p| {
        assert_eq!(select_nearest_hits(&faces4, p), Some(2), "{p:?}");
    });

    // 7. 遠い窓（t ≈ 10.0）で 9 個以上入れて overflow へ溢れた後、SELF_EPS を超えて近い候補（t ≈ 5.0）が
    //    来て overflow が空になるとき、inline に残っていた古い候補が再び混ざらない
    let rim = || Shape::Annulus {
        r0: 1.0,
        r1: 5.0,
        z: 0.0,
    };
    let faces_over = vec![
        empty_face(0, plane_shape(5.0), 0.0), // 0: 物 0 光学面（遠い窓の inline に置く）
        empty_face(0, rim(), 0.0),            // 1: 物 0 縁（t = 5.0 で勝つべき面）
        empty_face(1, plane_shape(5.0), 0.0), // 2: 物 1 光学面（5.0 + 0.4e）
        empty_face(2, rim(), 0.0),
        empty_face(2, rim(), 0.0),
        empty_face(2, rim(), 0.0),
        empty_face(3, rim(), 0.0),
        empty_face(3, rim(), 0.0),
        empty_face(3, rim(), 0.0),
        empty_face(4, rim(), 0.0),
        empty_face(4, rim(), 0.0),
    ];
    let rng = CounterRng::new(0x5EED_9001);
    let mut stream = rng.stream(0, 0, 0);

    // (a) 遠い 9 面（物 0 光学面を 10.0 + 0.5e に含む）の後、10 個目に物 0 の縁 (1, 5.0) が来る
    let mut seq_a = vec![
        (0, 10.0 + 0.5 * e),
        (2, 10.0 + 0.1 * e),
        (3, 10.0),
        (4, 10.0 + 0.2 * e),
        (5, 10.0 + 0.3 * e),
        (6, 10.0 + 0.4 * e),
        (7, 10.0 + 0.6 * e),
        (8, 10.0 + 0.7 * e),
        (9, 10.0 + 0.8 * e),
        (1, 5.0),
    ];
    assert_eq!(
        select_nearest_hits(&faces_over, &seq_a),
        Some(1),
        "a direct"
    );
    for rot in 0..seq_a.len() {
        let mut r = seq_a.clone();
        r.rotate_left(rot);
        assert_eq!(select_nearest_hits(&faces_over, &r), Some(1), "a rot {rot}");
    }
    seq_a.reverse();
    assert_eq!(select_nearest_hits(&faces_over, &seq_a), Some(1), "a rev");
    for trial in 0..32 {
        let mut shuf = seq_a.clone();
        for i in (1..shuf.len()).rev() {
            let j = (stream.next_uniform() * (i + 1) as f64) as usize;
            shuf.swap(i, j.min(i));
        }
        assert_eq!(
            select_nearest_hits(&faces_over, &shuf),
            Some(1),
            "a shuffle {trial}: {shuf:?}"
        );
    }

    // (b) 遠い 9 面（物 0 光学面を 10.0 に含む）の後、物 0 縁 (1, 5.0) と物 1 光学面 (2, 5.0 + 0.4e) が来る。
    //     物 0 の代表が古い 10.0 ではなく 5.0 に保たれるため、物 0 (1, 5.0) が物 1 (2, 5.0 + 0.4e) に勝つ
    let far9 = [
        (0, 10.0),
        (3, 10.0 + 0.1 * e),
        (4, 10.0 + 0.2 * e),
        (5, 10.0 + 0.3 * e),
        (6, 10.0 + 0.4 * e),
        (7, 10.0 + 0.5 * e),
        (8, 10.0 + 0.6 * e),
        (9, 10.0 + 0.7 * e),
        (10, 10.0 + 0.9 * e),
    ];
    for tail in [
        [(1, 5.0), (2, 5.0 + 0.4 * e)],
        [(2, 5.0 + 0.4 * e), (1, 5.0)],
    ] {
        let mut seq_b = far9.to_vec();
        seq_b.extend_from_slice(&tail);
        assert_eq!(
            select_nearest_hits(&faces_over, &seq_b),
            Some(1),
            "b direct"
        );
        for rot in 0..seq_b.len() {
            let mut r = seq_b.clone();
            r.rotate_left(rot);
            assert_eq!(select_nearest_hits(&faces_over, &r), Some(1), "b rot {rot}");
        }
        let mut rev = seq_b.clone();
        rev.reverse();
        assert_eq!(select_nearest_hits(&faces_over, &rev), Some(1), "b rev");
        for trial in 0..32 {
            let mut shuf = seq_b.clone();
            for i in (1..shuf.len()).rev() {
                let j = (stream.next_uniform() * (i + 1) as f64) as usize;
                shuf.swap(i, j.min(i));
            }
            assert_eq!(
                select_nearest_hits(&faces_over, &shuf),
                Some(1),
                "b shuffle {trial}: {shuf:?}"
            );
        }
    }
}

/// 実際の Scene + Tracer で 3+ 面が `SELF_EPS` に重なる幾何（面順を全順列に入れ替え）と実光学系（A0・F0・Z1）を
/// `nearest_bvh` と `nearest_brute` で突き合わせる
#[test]
fn tracer_nearest_matches_bruteforce_on_seams_and_reference_systems() {
    let base_sys = load_sys("A0");
    let coat = Coatings::default();
    let opts = NscOpts {
        detector: DetectorSpec {
            half: Some([100.0, 100.0]),
            pixels: [4, 4],
            ..Default::default()
        },
        ..Default::default()
    };

    // 1a. 同じ物 3 面（Cylinder・Annulus・Optical）すべてが SELF_EPS 内に重なるとき、全 6 順列で Optical が勝つ
    let e = SELF_EPS;
    let k_tilt = normalize([-0.05, 0.0, 1.0]);
    let p_tilt = [5.0 - k_tilt[0] / k_tilt[2] * (10.0 + 0.1 * e), 0.0, 0.0];
    let same_specs = [
        (
            Shape::Cylinder {
                r: 5.0,
                z0: 0.0,
                z1: 2.0,
            },
            10.0,
        ),
        (
            Shape::Annulus {
                r0: 4.0,
                r1: 5.0,
                z: 0.0,
            },
            10.0 + 0.3 * e,
        ),
        (plane_shape(5.0), 10.0 + 0.7 * e),
    ];
    let mut order3 = [0usize, 1, 2];
    for_each_perm(&mut order3, 0, &mut |perm| {
        let mut sc = Scene::new();
        sc.systems.push("system".into());
        sc.objects = vec![Object {
            name: "L".into(),
            kind: ObjectKind::Lens,
            faces: Vec::new(),
            closed: true,
        }];
        for (new_idx, &orig) in perm.iter().enumerate() {
            let (ref sh, z) = same_specs[orig];
            sc.faces.push(empty_face(0, sh.clone(), z));
            sc.objects[0].faces.push(new_idx);
        }
        // (p_tilt, k_tilt) が 3 面すべてに SELF_EPS の幅の中で当たることを 1 面ずつ確かめる
        let ts: Vec<f64> = sc
            .faces
            .iter()
            .map(|f| face_hit_t(f, p_tilt, k_tilt).expect("p_tilt misses face"))
            .collect();
        let (tmin, tmax) = ts
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &t| {
                (lo.min(t), hi.max(t))
            });
        assert!(tmax - tmin <= e, "1a hits outside SELF_EPS: {ts:?}");
        let tr = Tracer::new(&sc, &[&base_sys], &coat, &opts).unwrap();
        let want_opt = perm.iter().position(|&x| x == 2).unwrap();
        for &(p, k) in &[([4.9, 0.0, 0.0], [0.0, 0.0, 1.0]), (p_tilt, k_tilt)] {
            let b = tr.nearest_bvh(p, k, &[]);
            let r = tr.nearest_brute(p, k, &[]);
            assert_eq!(b, r, "same-obj perm {perm:?} ray {p:?}");
            assert_eq!(
                b.map(|x| x.0),
                Some(want_opt),
                "same-obj perm {perm:?} ray {p:?}"
            );
        }
    });

    // 1b. 同じ物（縁 2 つ + 光学面 1 つ）と別の物（光学面 1 つ）がすべて SELF_EPS 内に重なる場面（全 24 順列）
    let specs = [
        (
            0usize,
            ObjectKind::Lens,
            Shape::Cylinder {
                r: 5.0,
                z0: 0.0,
                z1: 2.0,
            },
            10.0,
        ),
        (
            0usize,
            ObjectKind::Lens,
            Shape::Annulus {
                r0: 4.0,
                r1: 5.0,
                z: 0.0,
            },
            10.0 + 0.2 * e,
        ),
        (0usize, ObjectKind::Lens, plane_shape(5.0), 10.0 + 0.8 * e),
        (1usize, ObjectKind::Plane, plane_shape(6.0), 10.0 + 0.4 * e),
    ];
    let mut order = [0usize, 1, 2, 3];
    for_each_perm(&mut order, 0, &mut |perm| {
        let mut sc = Scene::new();
        sc.systems.push("system".into());
        sc.objects = vec![
            Object {
                name: "L".into(),
                kind: ObjectKind::Lens,
                faces: Vec::new(),
                closed: true,
            },
            Object {
                name: "P".into(),
                kind: ObjectKind::Plane,
                faces: Vec::new(),
                closed: true,
            },
        ];
        for (new_idx, &orig) in perm.iter().enumerate() {
            let (obj, _, ref sh, z) = specs[orig];
            let mut f = empty_face(obj, sh.clone(), z);
            if matches!(sh, Shape::Optical { .. }) && obj == 1 {
                f.coat = "I.5".into();
            }
            sc.faces.push(f);
            sc.objects[obj].faces.push(new_idx);
        }
        // (p_tilt, k_tilt) が 4 面すべてに SELF_EPS の幅の中で当たることを 1 面ずつ確かめる
        let ts: Vec<f64> = sc
            .faces
            .iter()
            .map(|f| face_hit_t(f, p_tilt, k_tilt).expect("p_tilt misses face"))
            .collect();
        let (tmin, tmax) = ts
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &t| {
                (lo.min(t), hi.max(t))
            });
        assert!(tmax - tmin <= e, "1b hits outside SELF_EPS: {ts:?}");
        let tr = Tracer::new(&sc, &[&base_sys], &coat, &opts).unwrap();
        // 物 1 の光学面（orig == 3）がすべての順列で選ばれる
        let want_face = perm.iter().position(|&x| x == 3).unwrap();
        for &(p, k) in &[
            ([4.95, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, 4.95, 0.0], [-0.0, 0.0, 1.0]),
            (p_tilt, k_tilt),
        ] {
            let b = tr.nearest_bvh(p, k, &[]);
            let r = tr.nearest_brute(p, k, &[]);
            assert_eq!(b, r, "perm {perm:?} ray {p:?}");
            assert_eq!(b.map(|x| x.0), Some(want_face), "perm {perm:?} ray {p:?}");
        }
    });

    // 1c. 面の番号を固定し、Bvh::build へ渡す箱の並びだけ全 24 順列に入れ替えても、同じ面が選ばれる
    let fixed_faces = vec![
        empty_face(
            0,
            Shape::Annulus {
                r0: 4.0,
                r1: 5.0,
                z: 0.0,
            },
            10.0,
        ),
        empty_face(
            0,
            Shape::Cylinder {
                r: 5.0,
                z0: 0.0,
                z1: 2.0,
            },
            10.0 + 0.2 * e,
        ),
        empty_face(0, plane_shape(5.0), 10.0 + 0.8 * e),
        empty_face(1, plane_shape(6.0), 10.0 + 0.4 * e),
    ];
    let hit_ts = [10.0, 10.0 + 0.2 * e, 10.0 + 0.8 * e, 10.0 + 0.4 * e];
    let mut fixed_boxes: Vec<(usize, [V3; 2])> = vec![
        (0, [[-5.0, -5.0, 10.0 - 1e-6], [5.0, 5.0, 10.0 + 1e-6]]),
        (1, [[-5.0, -5.0, 10.0 - 1e-6], [5.0, 5.0, 12.0 + 1e-6]]),
        (2, [[-5.0, -5.0, 10.0 - 1e-6], [5.0, 5.0, 10.0 + 1e-6]]),
        (3, [[-6.0, -6.0, 10.0 - 1e-6], [6.0, 6.0, 10.0 + 1e-6]]),
    ];
    for_each_perm(&mut fixed_boxes, 0, &mut |bxs| {
        let bvh = Bvh::build(bxs);
        let p = [4.95, 0.0, 0.0];
        let inv = inv_dir([0.0, 0.0, 1.0]);
        let mut t_min = f64::INFINITY;
        let mut cands = Vec::new();
        bvh.visit(p, inv, f64::INFINITY, |id| {
            let t = hit_ts[id];
            t_min = t_min.min(t);
            cands.push((id, t));
            t_min
        });
        assert_eq!(select_nearest_hits(&fixed_faces, &cands), Some(3));
    });

    // 2. 乱数で作った 3D 場面（曲面の玉と縁・傾いた鏡・機構部品の壁・検出器）× 乱数光線で全数走査と照合
    let rng = CounterRng::new(0x9876_5432);
    let mut stream = rng.stream(1, 0, 0);
    let mut next = || stream.next_uniform();
    let mut rsc = Scene::new();
    rsc.systems.push("system".into());
    for oi in 0..16 {
        let cx = (next() - 0.5) * 30.0;
        let cy = (next() - 0.5) * 30.0;
        let cz = next() * 60.0;
        let kind = match oi % 4 {
            0 => ObjectKind::Lens,
            1 => ObjectKind::Mirror,
            2 => ObjectKind::Mech,
            _ => ObjectKind::Stop,
        };
        let obj = rsc.objects.len();
        rsc.objects.push(Object {
            name: format!("O{oi}"),
            kind,
            faces: Vec::new(),
            closed: true,
        });
        let a = next() * 0.6 - 0.3;
        let (sa, ca) = a.sin_cos();
        let rot = [[ca, 0.0, sa], [0.0, 1.0, 0.0], [-sa, 0.0, ca]];
        let mut push_f = |sh: Shape, dz: f64, coat_s: &str| {
            let idx = rsc.faces.len();
            rsc.faces.push(Face {
                object: obj,
                frame: Frame {
                    o: [
                        cx + rot[0][2] * dz,
                        cy + rot[1][2] * dz,
                        cz + rot[2][2] * dz,
                    ],
                    r: rot,
                },
                shape: sh,
                minus: Material::Air,
                plus: Material::Air,
                n: [vec![1.0; 8], vec![1.0; 8]],
                coat: coat_s.into(),
                stack: None,
                refs: Vec::new(),
                outline: None,
            });
            rsc.objects[obj].faces.push(idx);
        };
        match kind {
            ObjectKind::Lens => {
                let semi = 4.0 + next() * 4.0;
                let curv = (next() - 0.5) * 0.04;
                push_f(
                    Shape::Optical {
                        surface: Box::new(Surface {
                            c: curv,
                            semi,
                            ..Default::default()
                        }),
                        extent: semi,
                    },
                    0.0,
                    "I.5",
                );
                push_f(
                    Shape::Annulus {
                        r0: semi,
                        r1: semi + 1.5,
                        z: 0.0,
                    },
                    0.0,
                    "",
                );
                push_f(
                    Shape::Cylinder {
                        r: semi + 1.5,
                        z0: 0.0,
                        z1: 3.0,
                    },
                    0.0,
                    "",
                );
            }
            ObjectKind::Mirror => {
                let semi = 5.0 + next() * 3.0;
                push_f(plane_shape(semi), 0.0, "");
            }
            ObjectKind::Mech => {
                push_f(
                    Shape::Cylinder {
                        r: 8.0,
                        z0: -2.0,
                        z1: 2.0,
                    },
                    0.0,
                    "",
                );
                push_f(
                    Shape::Annulus {
                        r0: 6.0,
                        r1: 8.0,
                        z: -2.0,
                    },
                    0.0,
                    "",
                );
            }
            ObjectKind::Stop => {
                push_f(plane_shape(3.0), 0.0, "");
            }
            _ => unreachable!(),
        }
    }
    let rtr = Tracer::new(&rsc, &[&base_sys], &coat, &opts).unwrap();
    for i in 0..300 {
        let p = [
            (next() - 0.5) * 40.0,
            (next() - 0.5) * 40.0,
            -15.0 + next() * 90.0,
        ];
        let k = match i % 20 {
            0 => [0.0, 0.0, 1.0],
            1 => [-0.0, 0.0, -1.0],
            2 => [0.0, 1.0, -0.0],
            3 => [1.0, -0.0, 0.0],
            _ => normalize([next() - 0.5, next() - 0.5, next() - 0.5]),
        };
        let skip = if i % 4 == 0 {
            vec![i % rsc.faces.len()]
        } else {
            vec![]
        };
        assert_eq!(
            rtr.nearest_bvh(p, k, &skip),
            rtr.nearest_brute(p, k, &skip),
            "random 3d scene ray {i}"
        );
    }

    // 3. 実システム（A0・F0・Z1）と立体プリズム（中空・中実のコーナーキューブ）で多様な光線を全数走査と比較
    let env = lensbench_project::Env {
        step_files: None,
        base: root().join("tests/refs"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let prism_cases: Vec<(String, Scene, System, Coatings)> = [
        ("hollow_cc", r#"{"wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4}, "fields": {"type": "angle", "points": [[0, 0]]}, "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "t": 15}, {"type": "prism", "kind": "corner_cube", "size": 12}, {"type": "air", "t": 10}]}"#),
        ("solid_cc", r#"{"wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4}, "fields": {"type": "angle", "points": [[0, 0]]}, "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "t": 15}, {"type": "prism", "kind": "corner_cube", "size": 12, "glass": "N-BK7"}, {"type": "air", "t": 10}]}"#),
    ]
    .into_iter()
    .map(|(lab, txt)| {
        let pr = lensbench_project::Project::from_json(txt).unwrap();
        let sc = Scene::from_project(&pr, &env).unwrap();
        let xs = lensbench_project::scene::expansions(&pr, &env).unwrap();
        let s = xs[0].1.system.clone();
        let c = Coatings::for_system(&s).unwrap();
        (lab.into(), sc, s, c)
    })
    .collect();

    let mut sys_cases: Vec<(String, Scene, System, Coatings)> = ["A0", "F0", "Z1"]
        .into_iter()
        .map(|name| {
            let s = load_sys(name);
            let mut sc = Scene::new();
            sc.add_system("system", &s, None).unwrap();
            sc.finish().unwrap();
            let c = Coatings::for_system(&s).unwrap();
            (name.into(), sc, s, c)
        })
        .collect();
    sys_cases.extend(prism_cases);

    for (name, sc, s, c) in &sys_cases {
        let tr = Tracer::new(sc, &[s], c, &opts).unwrap();
        let nf = sc.faces.len();
        let mut rays: Vec<(V3, V3, Vec<usize>)> = vec![
            ([0.0, 0.0, -10.0], [0.0, 0.0, 1.0], vec![]),
            ([0.0, 0.0, 200.0], [-0.0, 0.0, -1.0], vec![]),
            ([0.0, 0.0, 5.0], [0.0, 1.0, -0.0], vec![]),
            ([0.0, 0.0, 5.0], [1.0, -0.0, 0.0], vec![]),
        ];
        for i in 0..200 {
            let p = [
                (next() - 0.5) * 40.0,
                (next() - 0.5) * 40.0,
                -10.0 + next() * 140.0,
            ];
            let k = normalize([next() - 0.5, next() - 0.5, next() - 0.5]);
            let skip = if i % 5 == 0 && nf > 0 {
                vec![i % nf]
            } else {
                vec![]
            };
            rays.push((p, k, skip));
        }
        for (ri, (p, k, skip)) in rays.iter().enumerate() {
            let b = tr.nearest_bvh(*p, *k, skip);
            let r = tr.nearest_brute(*p, *k, skip);
            assert_eq!(b, r, "{name} ray {ri}: p={p:?} k={k:?} skip={skip:?}");
        }
    }
}

/// 頂点のすぐ近くを通る光線は、球面の頂点の平面でなく球面の交点に当たる（平面の交点は許容差の内だが、交点ではない）
#[test]
fn sphere_hits_near_the_vertex_are_on_the_sphere() {
    let c = 0.2;
    let f = empty_face(
        0,
        Shape::Optical {
            surface: Box::new(Surface {
                c,
                semi: 2.0,
                ..Default::default()
            }),
            extent: 2.0,
        },
        100.0,
    );
    for y in [0.0f64, 1e-4, 3e-4, 8e-4, 0.1] {
        for (z, kz) in [(0.0, 1.0), (200.0, -1.0)] {
            let t = face_hit_t(&f, [0.0, y, z], [0.0, 0.0, kz]).unwrap();
            let sag = c * y * y / (1.0 + (1.0 - c * c * y * y).sqrt());
            assert!((t - (100.0 + kz * sag)).abs() < 1e-12, "{y} {kz} {t}");
        }
    }
}

/// 係数の効きが強い非球面でも、手前の交点に当たる（回帰。前は基準の二次曲面の交点からの反復だけで探し、面を素通りするか、
/// 奥の交点に当たった）。答えは、光線の上を細かく見て求める
#[test]
fn strong_aspheres_are_hit_at_the_first_crossing() {
    // 曲率・円錐・r⁴〜r⁸・面の半径。weak からは二次曲面に近く、かすめる光線だけを細かく見る面
    for (name, c, k, a, r1) in [
        ("one", 0.43, 0.0, [-0.062, -0.001, -0.0012], 2.1),
        ("two", 0.64, -1.0, [-0.145, -0.0036, 0.0021], 2.0),
        ("three", 0.7, -1.0, [-0.105, -0.026, 0.002], 2.0),
        ("rim", 0.3, 0.0, [-0.002, 0.0, 0.0], 3.0),
        ("flat base", 0.0, 0.0, [0.03, -0.004, 0.0], 2.5),
        ("weak", 0.1, -0.5, [2.4e-5, 0.0, 0.0], 10.0),
        ("mild", 0.05, -0.5, [1e-5, 1e-7, 0.0], 10.0),
        ("flatter rim", 0.4, -0.5, [-1e-3, 0.0, 0.0], 2.0),
        ("nearly flat", 0.05, 0.0, [-2e-3, 6e-4, 0.0], 2.0),
    ] {
        let f = empty_face(
            0,
            Shape::Optical {
                surface: Box::new(Surface {
                    c,
                    k,
                    semi: r1,
                    form: Form::EvenAsph {
                        asph: [0.0, a[0], a[1], a[2], 0.0, 0.0, 0.0, 0.0].into(),
                    },
                    ..Default::default()
                }),
                extent: r1,
            },
            0.0,
        );
        let sag = |r2: f64| {
            let base = c * r2 / (1.0 + (1.0 - (1.0 + k) * c * c * r2).sqrt());
            base + r2 * r2 * (a[0] + r2 * (a[1] + r2 * a[2]))
        };
        let rng = CounterRng::new(3416);
        let mut n = 0;
        let mut u = || {
            n += 1;
            rng.uniform(n, 0, 0)
        };
        let (mut missed, mut beyond, mut wrong) = (0, 0, 0);
        for _ in 0..20_000 {
            // 面の上の点を両側から狙う。4 割は、面の縁を通ってからもう一度当たることの多い 60〜88° の斜めから
            let (r, t) = (r1 * u().sqrt(), std::f64::consts::TAU * u());
            let deg = if u() < 0.4 {
                60.0 + 28.0 * u()
            } else {
                70.0 * u()
            };
            let (th, ph) = (deg.to_radians(), std::f64::consts::TAU * u());
            let side = if u() < 0.5 { -1.0 } else { 1.0 };
            let k = [th.sin() * ph.cos(), th.sin() * ph.sin(), side * th.cos()];
            let q = [r * t.cos(), r * t.sin(), sag(r * r)];
            let len = 5.0 * r1;
            let p: V3 = std::array::from_fn(|i| q[i] - len * k[i]);
            let g = |t: f64| {
                let q: V3 = std::array::from_fn(|i| p[i] + t * k[i]);
                let r2 = q[0] * q[0] + q[1] * q[1];
                (r2 <= r1 * r1).then(|| q[2] - sag(r2))
            };
            let step = 3.0 * r1 / 4000.0;
            let mut last: Option<f64> = None;
            let first = (0..=4000).find_map(|i| {
                let t = 2.0 * r1 + step * i as f64;
                let v = g(t);
                let crossed = matches!((last, v), (Some(a), Some(b)) if a * b <= 0.0);
                last = v;
                crossed.then_some(t)
            });
            match (face_hit_t(&f, p, k), first) {
                (None, _) => missed += 1,
                (Some(t), Some(first)) if t > first + 1e-9 => beyond += 1,
                (Some(t), _) if g(t).is_some_and(|v| v.abs() > 1e-9) => wrong += 1,
                _ => {}
            }
        }
        assert_eq!((missed, beyond, wrong), (0, 0, 0), "{name}");
    }
}

/// ちょうど x の向きの光線が面に垂直に当たっても、電場が定まる（s の向きを決められずに NaN にならない）
#[test]
fn normal_incidence_along_x_has_a_finite_field() {
    let s = load_sys("A0");
    let coat = Coatings::for_system(&s).unwrap();
    let opts = NscOpts::default();
    // x の向き・z の向きを向いた、空気からガラスへの平面 1 枚
    let run = |r: [V3; 3], k: V3| {
        let mut sc = Scene::new();
        sc.systems.push("system".into());
        sc.objects = vec![Object {
            name: "P".into(),
            kind: ObjectKind::Lens,
            faces: vec![0],
            closed: true,
        }];
        let mut f = empty_face(0, plane_shape(5.0), 0.0);
        f.frame.r = r;
        f.plus = Material::Glass("N-SK16".into());
        f.n[1] = vec![1.62; 8];
        sc.faces.push(f);
        let tr = Tracer::new(&sc, &[&s], &coat, &opts).unwrap();
        let start = StartRay {
            p: k.map(|v| -10.0 * v),
            k,
            e: [0.0, 1.0, 0.0].map(|v| C64::new(v, 0.0)),
        };
        let mut out = Vec::new();
        tr.trace(&start, 0, true, &mut out);
        let mut p: Vec<f64> = out.iter().map(|b| b.power).collect();
        p.sort_by(f64::total_cmp);
        p
    };
    let z = run(
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        [0.0, 0.0, 1.0],
    );
    let x = run(
        [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]],
        [1.0, 0.0, 0.0],
    );
    assert_eq!(z.len(), 2);
    assert!(z[0] > 0.01 && (z[0] + z[1] - 1.0).abs() < 1e-14, "{z:?}");
    assert_eq!(x.len(), 2);
    for (a, b) in x.iter().zip(&z) {
        assert!((a - b).abs() < 1e-15, "{x:?} {z:?}");
    }
}

/// 格子の矢高の面: 平面の上の、箱を求める標本の間に収まる細い山も、木で探して外さない（斜めの光線）
#[test]
fn a_narrow_bump_of_a_grid_surface_is_not_missed_by_the_tree() {
    let s = load_sys("A0");
    let coat = Coatings::for_system(&s).unwrap();
    // 半幅 15 mm・間隔 0.1 mm の格子。山は面の縁の近くの (11.9, 0.5) のまわり 0.4 mm
    let n = 301;
    let mut g = GridSag {
        nx: n,
        ny: n,
        dx: 0.1,
        dy: 0.1,
        xdec: 0.0,
        ydec: 0.0,
        z: vec![[0.0; 4]; n * n],
        nodata: vec![false; n * n],
        linear: false,
        cells: GridCells::default(),
    };
    let hill = |d: f64| {
        (0.5 * std::f64::consts::PI * (d / 0.4).clamp(-1.0, 1.0))
            .cos()
            .powi(2)
    };
    for j in 0..n {
        for i in 0..n {
            let (x, y) = (0.1 * i as f64 - 15.0, 0.1 * j as f64 - 15.0);
            g.z[j * n + i][0] = 0.1 * hill(x - 11.9) * hill(y - 0.5);
        }
    }
    g.fill_derivs();
    for linear in [false, true] {
        g.linear = linear;
        g.cells = GridCells::default();
        let r = g.range(12.0, 12.0);
        assert!(r[0] <= 0.0 && (0.099..0.12).contains(&r[1]), "{r:?}");
        let mut sc = Scene::new();
        sc.systems.push("system".into());
        sc.objects = vec![Object {
            name: "P".into(),
            kind: ObjectKind::Mirror,
            faces: vec![0],
            closed: true,
        }];
        let surface = Surface {
            mat: Material::Mirror,
            semi: 12.0,
            form: Form::GridSag {
                grid: Some(std::sync::Arc::new(g.clone())),
                asph: Default::default(),
                zern: None,
                grid_file: String::new(),
            },
            ..Default::default()
        };
        let shape = Shape::Optical {
            surface: Box::new(surface),
            extent: 12.0,
        };
        sc.faces.push(empty_face(0, shape, 0.0));
        let tr = Tracer::new(&sc, &[&s], &coat, &NscOpts::default()).unwrap();
        // 山に当たり、頂点の平面とは面の半径の外で交わる斜めの光線
        let mut hit = 0;
        for z in [0.32, 0.34, 0.36] {
            let (p, k) = ([11.7 - 5.0, 0.5, z + 5.0], normalize([1.0, 0.0, -1.0]));
            let brute = tr.nearest_brute(p, k, &[]);
            assert_eq!(tr.nearest_bvh(p, k, &[]), brute, "linear {linear} z {z}");
            hit += usize::from(brute.is_some());
        }
        assert_eq!(hit, 3, "linear {linear}: rays that hit the bump");
    }
}
