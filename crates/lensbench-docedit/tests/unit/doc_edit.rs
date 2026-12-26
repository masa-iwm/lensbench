//! `lensbench_docedit::doc_edit` の試験: 群にする・解く、面を足す・消す、平面を置く・外す、絞りの面、要素を外す・
//! 入れ替える操作の結果の文書が期待値（`tests/data/expect/`。組合せに当てた前の当て方と同じだったもの）と同じ

use super::expect::{chain, docs, group_names, outcome, with_synthetic as synthetic, Expect};
use lensbench_docedit::doc_edit::{group_ops, ungroup_ops};
use lensbench_docedit::elem::prelude::*;
use lensbench_project::doc_ops::apply;

fn applied(
    p: &lensbench_project::Project,
    ops: Option<Vec<lensbench_project::doc_ops::DocOp>>,
) -> String {
    match ops {
        None => "none".into(),
        Some(ops) => outcome(&apply(p, &ops)),
    }
}

/// 断ることのある操作 ops を当てた結果
fn tried(
    p: &lensbench_project::Project,
    ops: Option<Result<Vec<lensbench_project::doc_ops::DocOp>, String>>,
) -> String {
    match ops {
        Some(Err(_)) => "refused".into(),
        ops => applied(p, ops.and_then(Result::ok)),
    }
}

/// 経路に沿った要素の連続した範囲（3 つまで）を群にする・群を解く操作の結果が期待値と同じ
#[test]
fn group_ops_give_the_expected_documents() {
    let mut ex = Expect::new("group_ops");
    for (f, p) in docs(&["examples/projects"], &[]) {
        if ![
            "P5_triplet_blocks",
            "P8_catalog_two",
            "P9_catalog_three",
            "P17_zoom_three_groups",
            "P3_fold",
            "P20_mach_zehnder",
        ]
        .contains(&f.as_str())
        {
            continue;
        }
        let ids: Vec<String> = chain(&p).into_iter().map(|(id, _)| id).collect();
        let n = ids.len();
        for a in 0..n {
            for b in a..n.min(a + 3) {
                let r = group_ops(&p, &ids[a], &ids[b], "GX").and_then(|ops| apply(&p, &ops));
                ex.line(format!("{f} group {a}..={b}"), outcome(&r));
            }
        }
        for g in group_names(&p) {
            ex.line(format!("{f} ungroup {g}"), applied(&p, ungroup_ops(&p, &g)));
        }
    }
    assert!(ex.len() > 40, "{}", ex.len());
    ex.check();
}

/// 要素（玉・面の並び）の面を足す・消す操作の結果が期待値と同じ
#[test]
fn face_count_ops_give_the_expected_documents() {
    use lensbench_docedit::doc_edit::face_count_ops;
    use lensbench_docedit::elem::ElemKind;
    let mut ex = Expect::new("face_count_ops");
    for (f, p) in docs(&["examples/projects"], &[]) {
        for (id, e) in chain(&p) {
            if id.is_empty() || !matches!(e.kind(), ElemKind::Lens | ElemKind::Surfaces) {
                continue;
            }
            let n = e.lens_rows().len().max(e.surf_rows().len());
            for remove in [false, true] {
                for pos in 0..n + usize::from(!remove) {
                    let r =
                        face_count_ops(&p, None, &id, pos, remove).and_then(|ops| apply(&p, &ops));
                    ex.line(format!("{f} {id} remove={remove} {pos}"), outcome(&r));
                }
            }
        }
    }
    assert!(ex.len() > 30, "{}", ex.len());
    ex.check();
}

/// 要素の前・像面の前に平面 1 枚の面の並びを置く操作の結果が期待値と同じ
#[test]
fn plane_ops_give_the_expected_documents() {
    use lensbench_docedit::doc_edit::{plane_end_ops, plane_ops};
    let mut ex = Expect::new("plane_ops");
    for (f, p) in docs(&["examples/projects"], &[]) {
        let ids: Vec<String> = chain(&p).into_iter().map(|(id, _)| id).collect();
        for id in ids.iter().filter(|id| !id.is_empty()) {
            let (ops, s) = plane_ops(&p, id).unwrap_or_else(|| panic!("{f} {id}"));
            ex.line(format!("{f} before {id} ({s})"), outcome(&apply(&p, &ops)));
        }
        if !ids.is_empty() {
            let (ops, s) = plane_end_ops(&p).unwrap_or_else(|| panic!("{f} end"));
            ex.line(format!("{f} at the end ({s})"), outcome(&apply(&p, &ops)));
        }
    }
    assert!(ex.len() > 30, "{}", ex.len());
    ex.check();
}

/// 例題と合成の系の要素の前ごとに後の空気 1.5 の平面を置いてから、その平面と系にある 1 面の並びを外す操作の結果が
/// 期待値と同じ。断る形（固定した要素、状態で外す要素、ほかの面の操作が指す要素）は理由
#[test]
fn remove_plane_ops_give_the_expected_documents() {
    use lensbench_docedit::doc_edit::remove_plane_ops;
    use lensbench_docedit::elem::{Block, ElemKind};
    use lensbench_docedit::fig_edit::{fig_ops, FigEdit};
    let mut ex = Expect::new("remove_plane_ops");
    for (f, p0) in synthetic() {
        for at in 0..=chain(&p0).len() {
            let e = FigEdit::Insert {
                at,
                pick: Box::new(Block::new(ElemKind::Surfaces)),
                air: 1.5,
                split: false,
                lock: false,
            };
            let Some(Ok(ops)) = fig_ops(&p0, None, &e) else {
                ex.line(format!("{f} at {at}"), "no insert");
                continue;
            };
            let Ok(p) = apply(&p0, &ops) else {
                ex.line(format!("{f} at {at}"), "no insert");
                continue;
            };
            for (id, e) in chain(&p) {
                if id.is_empty() || e.kind() != ElemKind::Surfaces || e.surf_count() != 1 {
                    continue;
                }
                let r = remove_plane_ops(&p, &id)
                    .unwrap_or_else(|| panic!("{f} at {at} {id}"))
                    .and_then(|ops| apply(&p, &ops));
                ex.line(format!("{f} at {at} remove {id}"), outcome(&r));
            }
        }
    }
    assert!(ex.len() >= 169, "{}", ex.len());
    ex.check();
    let p = docs(&["examples/projects"], &[])
        .into_iter()
        .find(|(f, _)| f == "P5_triplet_blocks")
        .unwrap()
        .1;
    let first = chain(&p)
        .into_iter()
        .find(|(id, _)| !id.is_empty())
        .unwrap()
        .0;
    let (ops, s) = lensbench_docedit::doc_edit::plane_ops(&p, &first).unwrap();
    let q = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
    let refuse = |w: serde_json::Value, want: &str| {
        let p = lensbench_project::Project::from_json(&w.to_string()).unwrap();
        let e = remove_plane_ops(&p, &s).unwrap().unwrap_err();
        assert!(e.contains(want), "{e}");
    };
    let mut w = q.clone();
    w["gui"] = serde_json::json!({"view": {"locked": [s.clone()]}});
    refuse(w, "locked");
    let mut w = q.clone();
    w["states"] = serde_json::json!([{"name": "a", "set": {s.clone(): {"on": false}}}]);
    refuse(w, "turned off");
    let mut w = q.clone();
    w["glrs"] = serde_json::json!({"block": s.clone(), "surface": 0});
    refuse(w, "stop, solve or pickup");
}

/// 絞りを要素の面にする・やめる操作の結果が期待値と同じ。前の絞りが出入りする形は、先頭の空気（前の絞りの後の
/// 空気）の厚さを保つ
#[test]
fn stop_ops_give_the_expected_documents() {
    use lensbench_docedit::doc_edit::stop_ops;
    let mut ex = Expect::new("stop_ops");
    let mut leads = 0;
    for (f, p) in docs(&["examples/projects"], &[]) {
        let mut cases: Vec<Option<(String, usize)>> = vec![None];
        for (id, e) in chain(&p) {
            if id.is_empty() || e.is_stop() {
                continue;
            }
            let n = e.lens_rows().len().max(e.surf_rows().len());
            cases.extend((0..n).map(|i| Some((id.clone(), i))));
        }
        let head_t = |q: &lensbench_project::Project| {
            let n = usize::from(lensbench_project::rows::lead_stop(q));
            match q.blocks.get(n) {
                Some(lensbench_project::Block::Air { id, t, .. }) if id.is_empty() => *t,
                _ => 0.0,
            }
        };
        for case in cases {
            let ops = stop_ops(&p, case.as_ref().map(|(id, i)| (id.as_str(), *i)))
                .unwrap_or_else(|| panic!("{f} {case:?}"));
            let q = apply(&p, &ops).unwrap();
            if lensbench_project::rows::lead_stop(&q) != lensbench_project::rows::lead_stop(&p) {
                assert_eq!(head_t(&q), head_t(&p), "{f} {case:?}");
                leads += 1;
            }
            ex.line(format!("{f} {case:?}"), outcome(&Ok(q)));
        }
    }
    assert!(ex.len() >= 50 && leads >= 17, "{} {leads}", ex.len());
    ex.check();
}

/// 要素を外す・前後と入れ替える操作の結果が期待値と同じ（群の端の要素も）
#[test]
fn remove_and_swap_ops_give_the_expected_documents() {
    use lensbench_docedit::doc_edit::{remove_elem_ops, swap_ops};
    let mut ex = Expect::new("remove_and_swap_ops");
    for (f, p) in synthetic() {
        for (id, _) in chain(&p) {
            if id.is_empty() {
                continue;
            }
            ex.line(
                format!("{f} {id} remove"),
                tried(&p, remove_elem_ops(&p, &id)),
            );
            for d in [-1, 1] {
                ex.line(
                    format!("{f} {id} swap {d}"),
                    tried(&p, swap_ops(&p, &id, d)),
                );
            }
        }
    }
    assert!(ex.len() >= 121, "{}", ex.len());
    ex.check();
}

/// 面の上書きで厚さを持つ平面（並びの最後の面の `t` は中身に書けず `surface_edits` に残る）を外しても、展開した系の
/// 長さは変わらない（前は中身の `t` だけを前の空気に足し、上書きの厚さを落としていた）
#[test]
fn remove_plane_keeps_the_edited_thickness() {
    use lensbench_docedit::doc_edit::{plane_ops, remove_plane_ops};
    let p = docs(&["examples/projects"], &[])
        .into_iter()
        .find(|(f, _)| f == "P5_triplet_blocks")
        .unwrap()
        .1;
    // 2 つ目の要素の前（物体が無限遠なので、最初の要素の前の長さは系に出ない）
    let second = chain(&p)
        .into_iter()
        .filter(|(id, _)| !id.is_empty())
        .nth(1)
        .unwrap()
        .0;
    let (ops, s) = plane_ops(&p, &second).unwrap();
    let mut q = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
    let b = q["blocks"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|b| b["id"] == s.as_str())
        .unwrap();
    b["surface_edits"] = serde_json::json!([{"surface": 0, "set": {"t": 7.0}}]);
    let q = lensbench_project::Project::from_json(&q.to_string()).unwrap();
    let env = lensbench_project::Env::default();
    let len = |p: &lensbench_project::Project| -> f64 {
        let s = lensbench_project::expand(p, &env, &Default::default())
            .unwrap()
            .system;
        s.surfaces
            .iter()
            .map(|f| f.t)
            .filter(|t| t.is_finite())
            .sum()
    };
    let r = apply(&q, &remove_plane_ops(&q, &s).unwrap().unwrap()).unwrap();
    assert!((len(&q) - len(&r)).abs() < 1e-9, "{} {}", len(&q), len(&r));
}

/// 入れ子の群の最後の往路を戻る鏡の後の空気は、外側の群の後の空気: 状態を選んでも選ばなくても、その空気の厚さを
/// 変える操作になる（群が 1 段のときと同じ）
#[test]
fn air_after_the_last_mirror_of_nested_groups() {
    use lensbench_docedit::doc_edit::air_ops;
    use lensbench_project::doc_ops::DocOp;
    let mirror =
        serde_json::json!({ "type": "mirror", "id": "M", "back": true, "surface": { "semi": 10 } });
    let lens = serde_json::json!({ "type": "lens", "id": "L", "source": { "surfaces": [
        { "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }, { "radius": -60, "semi": 8 }] } });
    let doc = |inner: serde_json::Value| {
        let v = serde_json::json!({
            "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 4},
            "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
                { "type": "group", "id": "G1", "blocks": [lens.clone(), { "type": "air", "t": 20 }, inner] },
                { "type": "air", "id": "A", "t": 5 }],
            "states": [{ "name": "S", "set": {} }]
        });
        lensbench_project::Project::from_json(&v.to_string()).unwrap()
    };
    let flat = doc(mirror.clone());
    let nested = doc(serde_json::json!({ "type": "group", "id": "G2", "blocks": [mirror] }));
    for p in [&flat, &nested] {
        let ops = air_ops(p, "M", None, Some(7.0)).expect("no state");
        assert!(
            matches!(&ops[..], [DocOp::SetBlock { block, .. }] if block == "A"),
            "{ops:?}"
        );
        let ops = air_ops(p, "M", Some("S"), Some(7.0)).expect("state S");
        assert!(
            matches!(&ops[..], [DocOp::SetState { block: Some(b), .. }] if b == "A"),
            "{ops:?}"
        );
    }
}
