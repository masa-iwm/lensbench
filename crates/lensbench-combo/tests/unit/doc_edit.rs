//! `lensbench_combo::doc_edit` の試験: 群にする・解く操作が、組合せの群の操作と同じ文書になる

use lensbench_combo::combo::Combo;
use lensbench_combo::doc_edit::{group_ops, ungroup_ops};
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
