//! `lensbench_combo::doc_edit` の試験: 群にする・解く操作が、組合せの群の操作と同じ文書になる

use lensbench_combo::combo::Combo;
use lensbench_combo::doc_edit::{group_ops, ungroup_ops};
use lensbench_combo::sys_parts::SysParts;
use lensbench_project::doc_ops::apply;

fn open(name: &str) -> Combo {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let f = dir.join(format!("{name}.json"));
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    let mut c = Combo::from_project(&v, &dir).unwrap();
    c.freeze_ids();
    c
}

fn json(c: &Combo) -> serde_json::Value {
    serde_json::to_value(c.to_project().unwrap()).unwrap()
}

/// 経路に沿った要素の連続した範囲ごとに群にする操作が、組合せの群にする操作と同じ文書になる（断るときは両方）。
/// 群を解く操作も同じ
#[test]
fn group_ops_match_the_combination() {
    let mut same = 0;
    for f in [
        "P5_triplet_blocks",
        "P8_catalog_two",
        "P9_catalog_three",
        "P17_zoom_three_groups",
        "P3_fold",
        "P20_mach_zehnder",
    ] {
        let c = open(f);
        let p = c.to_project().unwrap();
        let chain = c.chain();
        let ids = c.span_ids();
        let n = chain.len().min(ids.len());
        for a in 0..n {
            for b in a..n.min(a + 3) {
                let locs: Vec<_> = (a..=b).map(|k| chain[k].loc.clone()).collect();
                let mut old = c.clone();
                let o = old.make_group(&locs, "GX").map(|()| json(&old));
                let new = group_ops(&p, &ids[a], &ids[b], "GX")
                    .and_then(|ops| apply(&p, &ops))
                    .map(|q| serde_json::to_value(q).unwrap());
                match (o, new) {
                    (Ok(x), Ok(y)) => {
                        assert_eq!(x, y, "{f} group {a}..={b}");
                        same += 1;
                    }
                    (Err(_), Err(_)) => {}
                    (x, y) => panic!("{f} group {a}..={b}: {:?} / {:?}", x.err(), y.err()),
                }
            }
        }
        for g in c.group_names() {
            let mut old = c.clone();
            let o = old.ungroup(&g).map(|()| json(&old));
            let Some(ops) = ungroup_ops(&p, &g) else {
                continue;
            };
            let new = apply(&p, &ops).map(|q| serde_json::to_value(q).unwrap());
            assert_eq!(o.ok(), new.ok(), "{f} ungroup {g}");
            same += 1;
        }
    }
    assert!(same > 20, "{same}");
}

/// 要素の面を足す・消す操作が、組合せで面を足す・消して番号を付け替えたのと同じ文書になる（断るときは両方）
#[test]
fn face_count_ops_match_the_combination() {
    use lensbench_combo::combo::ElemKind;
    use lensbench_combo::doc_edit::face_count_ops;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut same = 0;
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    for f in names {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Ok(mut c) = Combo::from_project(&v, &dir) else {
            continue;
        };
        c.freeze_ids();
        let Ok(p) = c.to_project() else { continue };
        let ids = c.span_ids();
        for (k, id) in ids.iter().enumerate() {
            let Some(e) = c.el(k) else { continue };
            // id の無い要素は文書の操作で指せない（GUI は前の当て方に回す）
            if id.is_empty() || !matches!(e.kind(), ElemKind::Lens | ElemKind::Surfaces) {
                continue;
            }
            let n = e.lens_rows().len().max(e.surf_rows().len());
            for remove in [false, true] {
                for pos in 0..n + usize::from(!remove) {
                    let mut old = c.clone();
                    let r = old.el_mut(k).unwrap().clone();
                    let mut el = r;
                    let o = if remove {
                        el.delete_face(pos)
                    } else {
                        el.insert_face(pos)
                    };
                    let o = o.map(|()| {
                        *old.el_mut(k).unwrap() = el;
                        if remove {
                            old.shift_block_refs(id, &|x| {
                                (x != pos).then(|| x - usize::from(x > pos))
                            });
                        } else {
                            old.shift_block_refs(id, &|x| Some(if x >= pos { x + 1 } else { x }));
                        }
                        json(&old)
                    });
                    let new = face_count_ops(&p, id, pos, remove)
                        .and_then(|ops| apply(&p, &ops))
                        .map(|q| serde_json::to_value(q).unwrap());
                    match (o, new) {
                        // 機構部品・視野・光束の折り返し・MC の並びの面の参照は、前の当て方では付け替えなかった
                        // （操作では付け替える。lensbench-project の試験で見る）
                        (Ok(_), Err(e)) if e.contains("is named by") => {}
                        (Ok(mut x), Ok(mut y)) => {
                            for v in [&mut x, &mut y] {
                                v.as_object_mut().unwrap().remove("mechanics");
                            }
                            if x != y {
                                panic!(
                                    "{f} {id} remove={remove} {pos}: {}",
                                    first_diff(&x, &y, String::new())
                                );
                            }
                            same += 1;
                        }
                        (Err(_), Err(_)) => {}
                        (x, y) => panic!(
                            "{f} {id} remove={remove} {pos}: {:?} / {:?}",
                            x.err(),
                            y.err()
                        ),
                    }
                }
            }
        }
    }
    assert!(same > 30, "{same}");
}

fn first_diff(a: &serde_json::Value, b: &serde_json::Value, at: String) -> String {
    use serde_json::Value as V;
    match (a, b) {
        (V::Object(x), V::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) if p == q => {}
                    (Some(p), Some(q)) => return first_diff(p, q, format!("{at}.{k}")),
                    (p, q) => return format!("{at}.{k}: {p:?} / {q:?}"),
                }
            }
            String::new()
        }
        (V::Array(x), V::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                if p != q {
                    return first_diff(p, q, format!("{at}[{i}]"));
                }
            }
            String::new()
        }
        _ => format!("{at}: {a} / {b}"),
    }
}

/// 要素の前に平面 1 枚の面の並びを置く操作が、組合せの insert_plane と同じ文書になる
#[test]
fn plane_ops_match_the_combination() {
    use lensbench_combo::doc_edit::plane_ops;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let mut same = 0;
    for f in names {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Ok(mut c) = Combo::from_project(&v, &dir) else {
            continue;
        };
        c.freeze_ids();
        let Ok(p) = c.to_project() else { continue };
        for (k, id) in c.span_ids().iter().enumerate() {
            if id.is_empty() {
                continue;
            }
            let mut old = c.clone();
            old.insert_plane(k);
            old.freeze_ids();
            let (ops, _) = plane_ops(&p, id).unwrap_or_else(|| panic!("{f} {id}"));
            let new = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
            let x = json(&old);
            if x != new {
                panic!("{f} before {id}: {}", first_diff(&x, &new, String::new()));
            }
            same += 1;
        }
    }
    assert!(same > 30, "{same}");
}

/// 1 面の面の並びを外す操作が、組合せの remove_plane と同じ文書になる（断るときは両方）。例題の要素の前ごとに
/// 後の空気 1.5 の平面を置いてから、その平面と例題にある 1 面の並びを外す
#[test]
fn remove_plane_ops_match_the_combination() {
    use lensbench_combo::combo::{ElemKind, Pick};
    use lensbench_combo::doc_edit::remove_plane_ops;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let (mut same, mut refused, mut skipped) = (0, 0, 0);
    for f in names {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Ok(mut c0) = Combo::from_project(&v, &dir) else {
            continue;
        };
        c0.freeze_ids();
        for at in 0..=c0.span_ids().len() {
            let mut c = c0.clone();
            c.insert_chain_with(at, Pick::new(ElemKind::Surfaces), 1.5, false);
            c.freeze_ids();
            let Ok(p) = c.to_project() else { continue };
            for (k, id) in c.span_ids().iter().enumerate() {
                let one = c
                    .el(k)
                    .is_some_and(|e| e.kind() == ElemKind::Surfaces && e.surf_count() == 1);
                if id.is_empty() || !one {
                    continue;
                }
                let mut old = c.clone();
                let o = old.remove_plane(k).map(|()| json(&old));
                let Some(new) = remove_plane_ops(&p, id) else {
                    skipped += 1;
                    continue;
                };
                let new = new
                    .and_then(|ops| apply(&p, &ops))
                    .map(|q| serde_json::to_value(q).unwrap());
                match (o, new) {
                    (Ok(x), Ok(y)) => {
                        if x != y {
                            panic!(
                                "{f} at {at} remove {id}: {}",
                                first_diff(&x, &y, String::new())
                            );
                        }
                        same += 1;
                    }
                    (Err(_), Err(_)) => refused += 1,
                    (x, y) => panic!("{f} at {at} remove {id}: {:?} / {:?}", x.err(), y.err()),
                }
            }
        }
    }
    assert!(same > 30, "{same} {refused} {skipped}");
    // 断る形: 固定した要素、状態で外す要素、ほかの面の操作が指す要素
    let c = open("P5_triplet_blocks");
    let p = c.to_project().unwrap();
    let first = c.span_ids().into_iter().find(|id| !id.is_empty()).unwrap();
    let (ops, s) = lensbench_combo::doc_edit::plane_ops(&p, &first).unwrap();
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

/// 絞りを要素の面にする・やめる操作が、組合せの set_stop_face と同じ文書になる。前の絞りが出入りする形は
/// `set_lead` で、先頭の空気（前の絞りの後の空気）の厚さを保つ（組合せの set_stop_face は覚えた値・既定の値で置く
/// ので、先頭のほかが同じことを見る）
#[test]
fn stop_ops_match_the_combination() {
    use lensbench_combo::doc_edit::stop_ops;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let (mut same, mut skipped, mut leads) = (0, 0, 0);
    for f in names {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Ok(mut c) = Combo::from_project(&v, &dir) else {
            continue;
        };
        c.freeze_ids();
        let Ok(p) = c.to_project() else { continue };
        let chain = c.chain();
        let mut cases: Vec<Option<(usize, usize)>> = vec![None];
        for (k, id) in c.span_ids().iter().enumerate() {
            let Some(e) = c.el(k) else { continue };
            if id.is_empty() || e.is_stop() {
                continue;
            }
            let n = e.lens_rows().len().max(e.surf_rows().len());
            cases.extend((0..n).map(|i| Some((k, i))));
        }
        let ids = c.span_ids();
        for case in cases {
            let mut old = c.clone();
            old.set_stop_face(case.map(|(k, i)| (chain[k].loc.clone(), i)));
            let Some(ops) = stop_ops(&p, case.map(|(k, i)| (ids[k].as_str(), i))) else {
                skipped += 1;
                continue;
            };
            let mut x = json(&old);
            let mut y = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
            if old.lead_stop() != c.lead_stop() {
                // 先頭（前の絞りと後の空気、または先頭の空気）を外して比べ、先頭の空気の厚さは前と同じ
                let head = |v: &mut serde_json::Value| -> f64 {
                    let b = v["blocks"].as_array_mut().unwrap();
                    let bare = |x: &serde_json::Value| x["id"].as_str().unwrap_or("").is_empty();
                    let n = match b.first() {
                        Some(x) if x["type"] == "stop" && bare(x) => 2,
                        Some(x) if x["type"] == "air" && bare(x) => 1,
                        _ => 0,
                    };
                    let t = b[..n]
                        .last()
                        .map_or(0.0, |a| a["t"].as_f64().unwrap_or(0.0));
                    b.drain(..n);
                    t
                };
                let t0 = head(&mut serde_json::to_value(&p).unwrap());
                head(&mut x);
                assert_eq!(head(&mut y), t0, "{f} {case:?}");
                assert_eq!(
                    old.lead_stop(),
                    lensbench_project::rows::lead_stop(&apply(&p, &ops).unwrap()),
                    "{f} {case:?}"
                );
                leads += 1;
            }
            if x != y {
                panic!("{f} {case:?}: {}", first_diff(&x, &y, String::new()));
            }
            same += 1;
        }
    }
    // 全部が操作になる（前の絞りが出入りする形は 17 通り）
    assert!(
        same >= 50 && leads >= 17 && skipped == 0,
        "{same} {leads} {skipped}"
    );
}

/// 要素を外す・前後と入れ替える操作が、組合せの remove_chain・swap_chain と同じ文書になる
#[test]
fn remove_and_swap_ops_match_the_combination() {
    use lensbench_combo::doc_edit::{remove_elem_ops, swap_ops};
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let (mut same, mut skipped) = (0, 0);
    for f in names {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Ok(mut c) = Combo::from_project(&v, &dir) else {
            continue;
        };
        c.freeze_ids();
        let Ok(p) = c.to_project() else { continue };
        for (k, id) in c.span_ids().iter().enumerate() {
            if id.is_empty() {
                continue;
            }
            let mut cases: Vec<(i32, Option<Vec<lensbench_project::doc_ops::DocOp>>)> =
                vec![(0, remove_elem_ops(&p, id))];
            for d in [-1, 1] {
                if c.can_swap(k, d) {
                    cases.push((d, swap_ops(&p, id, d)));
                }
            }
            for (d, ops) in cases {
                let mut old = c.clone();
                if d == 0 {
                    old.remove_chain(k);
                } else {
                    old.swap_chain(k, d);
                }
                let Some(ops) = ops else {
                    skipped += 1;
                    continue;
                };
                // 絞りを全部持つ要素（腕ごとに絞りを置いた BS）を外すと、組合せは前に自動の絞りを置くが、文書には
                // 絞りが無くなる（系として組めない）。比べない
                if d == 0 && old.lead_stop() && !c.lead_stop() {
                    skipped += 1;
                    continue;
                }
                // 組合せはカタログの品の id を型番から付け直す（同じ型番が 1 つになると `#2` が外れる）が、
                // 操作は id を変えない（ほかから指す id が切れない）。比べるときは `#n` を外す
                fn bare(v: &mut serde_json::Value) {
                    match v {
                        serde_json::Value::String(s) => {
                            if let Some((a, b)) = s.rsplit_once('#') {
                                if b.chars().all(|c| c.is_ascii_digit()) {
                                    *s = a.to_string();
                                }
                            }
                        }
                        serde_json::Value::Array(a) => a.iter_mut().for_each(bare),
                        serde_json::Value::Object(o) => o.values_mut().for_each(bare),
                        _ => {}
                    }
                }
                // 外した要素を指す機構部品の on・holds は、組合せは残す（切れた参照）が操作は消す。比べから外す
                let norm = |q: lensbench_project::Project| {
                    let mut v = serde_json::to_value(q).unwrap();
                    bare(&mut v);
                    if d == 0 {
                        v.as_object_mut().unwrap().remove("mechanics");
                    }
                    v
                };
                let y = apply(&p, &ops).map(norm);
                let x = old.to_project().map(norm);
                match (x, y) {
                    (Ok(x), Ok(y)) => {
                        if x != y {
                            panic!("{f} {id} {d}: {}", first_diff(&x, &y, String::new()));
                        }
                        same += 1;
                    }
                    (Err(_), Err(_)) => {}
                    // 往路を戻る鏡を BS の腕の最後から動かす入れ替えは、組合せは並べてしまうが文書として読めない。
                    // 操作は断る
                    (Ok(_), Err(e)) if e.contains("must be the last block") => {}
                    // 合流・視野の条件が指すブロックを外すのも、組合せは切れた参照のまま並べるが操作は断る
                    (Ok(_), Err(e)) if d == 0 && e.contains("reference") => {}
                    (x, y) => panic!("{f} {id} {d}: {:?} / {:?}", x.err(), y.err()),
                }
            }
        }
    }
    eprintln!("same {same} skipped {skipped}");
    assert!(same > 50, "{same} {skipped}");
}

/// 系の設定の窓の編集（基本の系の値・状態の系の値・ガラスカタログ・膜の実測表・状態だけの値を使う印）の操作が、組合せに当てて
/// 書き出した文書と同じ（例題の全部）。操作にできない形は数える
#[test]
fn system_ops_match_the_combination() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let (mut same, mut skipped) = (0, 0);
    for f in names {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Ok(mut c) = Combo::from_project(&v, &dir) else {
            continue;
        };
        c.freeze_ids();
        let Ok(p) = c.to_project() else { continue };
        let st = c.state_list().first().cloned();
        type Edit = (&'static str, Box<dyn Fn(&mut Combo)>);
        let mut edits: Vec<Edit> = vec![
            (
                "object distance",
                Box::new(|c: &mut Combo| {
                    let mut s = c.snap();
                    s.object_distance = Some(s.object_distance.unwrap_or(1e4) * 0.5);
                    c.set_base_snap(&s);
                }),
            ),
            (
                "aperture",
                Box::new(|c: &mut Combo| {
                    let mut s = c.snap();
                    s.aperture.value *= 1.1;
                    c.set_base_snap(&s);
                }),
            ),
            (
                "wavelength",
                Box::new(|c: &mut Combo| {
                    let mut s = c.snap();
                    s.waves[0].um += 0.01;
                    c.set_base_snap(&s);
                }),
            ),
            (
                "catalogs",
                Box::new(|c: &mut Combo| c.sys.glass_catalogs.push("OHARA".into())),
            ),
            (
                "coating tables",
                Box::new(|c: &mut Combo| c.sys.coating_tables.push("/coat/meas.lbct".into())),
            ),
        ];
        if let Some(n) = st {
            let m = n.clone();
            edits.push((
                "state object distance",
                Box::new(move |c: &mut Combo| {
                    let mut s = c.state_snap(&m).unwrap_or_else(|| c.snap());
                    s.object_distance = Some(321.0);
                    c.set_state_snap(&m, &s);
                }),
            ));
            edits.push((
                "state off",
                Box::new(move |c: &mut Combo| c.set_state_has_sys(&n, false)),
            ));
        }
        for (what, e) in edits {
            let mut a = c.clone();
            e(&mut a);
            let Some(ops) = c.system_ops(&a) else {
                skipped += 1;
                continue;
            };
            let x = a.to_project().map(|q| serde_json::to_value(q).unwrap());
            let y = apply(&p, &ops).map(|q| serde_json::to_value(q).unwrap());
            match (x, y) {
                (Ok(x), Ok(y)) => {
                    assert_eq!(x, y, "{f} {what}");
                    same += 1;
                }
                (Err(_), Err(_)) => {}
                (x, y) => panic!("{f} {what}: {:?} / {:?}", x.err(), y.err()),
            }
        }
    }
    eprintln!("same {same} skipped {skipped}");
    assert!(same > 80, "{same} {skipped}");
}

/// 要素の設定の窓の編集（偏心・傾き・ON/OFF・OFF のとき空気で残す・前に絞り・後の空気、機構部品・BS の経路）を組合せの写しに当てた差の
/// 操作（`local_ops`）が、組合せに当てて書き出した文書と同じ（例題の全部の id のある要素）
#[test]
fn local_ops_match_the_combination() {
    use lensbench_combo::combo::Pick;
    // 例題と、分岐した BS の照合の系
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<std::path::PathBuf> = ["examples/projects", "tests/splitter"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let (mut same, mut skipped) = (0, 0);
    type Edit = (&'static str, fn(&mut Pick));
    let edits: [Edit; 6] = [
        ("decenter", |p| p.set_decenter([0.3, -0.1])),
        ("tilt", |p| p.set_tilt([1.0, 0.0, 0.5])),
        ("off", |p| p.set_on(!p.on())),
        ("off air", |p| p.set_off_air(!p.off_air())),
        ("stop front", |p| p.set_stop_front(!p.stop_front())),
        ("reverse", |p| p.set_reversed(!p.reversed())),
    ];
    for file in files {
        let f = file.file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(v) =
            serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&file).unwrap())
        else {
            continue;
        };
        let Ok(mut c) = Combo::from_project(&v, file.parent().unwrap()) else {
            continue;
        };
        c.freeze_ids();
        let Ok(p) = c.to_project() else { continue };
        // 機構部品を外す・BS の経路を変える（系の値に入る）
        let mut sys_edits: Vec<Combo> = Vec::new();
        if !c.sys.mechanics.is_empty() {
            let mut a = c.clone();
            a.sys.mechanics.pop();
            sys_edits.push(a);
        }
        if c.all()
            .iter()
            .any(|l| c.get(l).is_some_and(|x| x.is_branched()))
        {
            let mut a = c.clone();
            a.set_path(if c.path().is_empty() { "R" } else { "" });
            sys_edits.push(a);
        }
        // 群の移動・役割・偏心（名前のある群は操作に）
        for k in 0..c.groups().len() {
            for e in 0..3 {
                let mut a = c.clone();
                let g = a.group_at_mut(k).unwrap();
                match e {
                    0 => g.shift += 0.5,
                    1 => {
                        g.role = if g.role == "zoom" {
                            "focus".into()
                        } else {
                            "zoom".into()
                        }
                    }
                    _ => g.place.decenter = [0.1, 0.2],
                }
                match c.local_ops(&p, &a) {
                    Some(ops) => {
                        let x = serde_json::to_value(a.to_project().unwrap()).unwrap();
                        let y = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
                        assert_eq!(x, y, "{f} group {k} {e}");
                        same += 1;
                    }
                    // 群は必ず id を持つので、操作にできる
                    None => panic!("{f} group {k} {e}"),
                }
            }
        }
        for a in sys_edits {
            let ops = c.local_ops(&p, &a).expect("system values");
            let x = a.to_project().map(|q| serde_json::to_value(q).unwrap());
            let y = apply(&p, &ops).map(|q| serde_json::to_value(q).unwrap());
            match (x, y) {
                (Ok(x), Ok(y)) => {
                    assert_eq!(x, y, "{f} system");
                    same += 1;
                }
                (Err(_), Err(_)) => {}
                (x, y) => panic!("{f} system: {:?} / {:?}", x.err(), y.err()),
            }
        }
        for l in c.all() {
            if c.get(&l).is_none_or(|x| x.id().is_empty()) {
                continue;
            }
            for (what, e) in &edits {
                let mut a = c.clone();
                e(a.get_mut(&l).unwrap());
                if a == c {
                    continue;
                }
                let Some(ops) = c.local_ops(&p, &a) else {
                    skipped += 1;
                    continue;
                };
                let x = a.to_project().map(|q| serde_json::to_value(q).unwrap());
                let y = apply(&p, &ops).map(|q| serde_json::to_value(q).unwrap());
                match (x, y) {
                    (Ok(x), Ok(y)) => {
                        assert_eq!(x, y, "{f} {l:?} {what}");
                        same += 1;
                    }
                    (Err(_), Err(_)) => {}
                    (x, y) => panic!("{f} {l:?} {what}: {:?} / {:?}", x.err(), y.err()),
                }
            }
            // 後の空気
            let mut a = c.clone();
            if let Some(mut t) = a.air_at_mut(&l, None) {
                *t += 1.25;
            }
            if let Some(ops) = c.local_ops(&p, &a) {
                let x = serde_json::to_value(a.to_project().unwrap()).unwrap();
                let y = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
                assert_eq!(x, y, "{f} {l:?} air");
                same += 1;
            } else {
                skipped += 1;
            }
        }
    }
    eprintln!("same {same} skipped {skipped}");
    assert!(same > 100, "{same} {skipped}");
}
