//! `lensbench_combo::fig_edit` の試験: 図・キーの編集の操作が、組合せに当てて書き出した文書と同じになる（前の当て方、
//! 例題の全部）

use lensbench_combo::combo::{Combo, ElemKind, Pick};
use lensbench_combo::fig_edit::{drag_from, drag_from_doc, fig_on_combo, fig_ops, FigEdit};
use lensbench_combo::sys_parts::SysParts;
use lensbench_project::doc_ops::apply;

/// 例題と BS の照合の系の、経路の全部の要素・全部の状態で、図・キーの編集の操作が組合せに当てた文書と同じ
#[test]
fn fig_ops_match_the_combination() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<std::path::PathBuf> = ["examples/projects", "tests/splitter"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files.push(root.join("crates/lensbench-combo/tests/data/bs_in_group.json"));
    let (mut same, mut both_err, mut drags) = (0, 0, 0);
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
        // 行の並びは組合せの経路と同じ
        let rs: Vec<String> = lensbench_project::rows::rows(&p)
            .into_iter()
            .map(|r| r.id)
            .collect();
        let ids: Vec<String> = c
            .chain()
            .iter()
            .map(|s| c.get(&s.loc).unwrap().id().to_string())
            .collect();
        assert_eq!(rs, ids, "{f}");
        let states: Vec<Option<String>> = std::iter::once(None)
            .chain(c.state_list().into_iter().map(Some))
            .collect();
        for st in &states {
            let mut c = c.clone();
            c.state = st.clone();
            let st = st.as_deref();
            let mut edits = vec![FigEdit::Gap {
                k: None,
                t: c.stop_gap() + 0.75,
            }];
            for k in 0..ids.len() {
                let pk = c.el(k).unwrap();
                if let Some(v) = c.gap_after_val(k) {
                    edits.push(FigEdit::Gap {
                        k: Some(k),
                        t: v + 0.75,
                    });
                }
                edits.push(FigEdit::Shift { k, d: 0.4 });
                edits.push(FigEdit::Shift { k, d: -50.0 });
                for (vert, xz) in [(1, false), (0, true)] {
                    edits.push(FigEdit::Nudge {
                        k,
                        vert,
                        xz,
                        d: 0.1,
                        a: 0.0,
                    });
                    edits.push(FigEdit::Nudge {
                        k,
                        vert,
                        xz,
                        d: 0.0,
                        a: 0.5,
                    });
                }
                // ドラッグ: 始めの値から置き直す形が、前の当て方（始めの写しの shift・偏心に足す）と同じ
                let (from, _) = drag_from(&c, k, 1).unwrap();
                edits.push(FigEdit::Drag { k, from, d: 0.4 });
                edits.push(FigEdit::Drag { k, from, d: -50.0 });
                for vert in [0, 1] {
                    let (_, dec) = drag_from(&c, k, vert).unwrap();
                    // 窓が文書から読む始めの値は、組合せから読んだ値と同じ
                    assert_eq!(
                        drag_from_doc(&p, st, k, vert),
                        drag_from(&c, k, vert),
                        "{f} {st:?} drag_from {k} {vert}"
                    );
                    drags += 1;
                    edits.push(FigEdit::Decenter {
                        k,
                        vert,
                        from: dec,
                        d: 0.25,
                    });
                }
                if pk.can_reverse() {
                    edits.push(FigEdit::Reverse(k));
                }
                if pk.kind() == ElemKind::Splitter {
                    edits.push(FigEdit::Flip(k));
                }
                // 消す・入れ替えるのは remove_and_swap_ops_match_the_combination（組合せが id を付け直す違いを除いて比べる）
            }
            // 差し込む: 全部の位置（最後の後も）に、間を分ける・分けない
            for at in 0..=ids.len() {
                for (kind, split) in [(ElemKind::Lens, true), (ElemKind::Mirror, false)] {
                    edits.push(FigEdit::Insert {
                        at,
                        pick: Box::new(Pick::new(kind)),
                        air: 7.5,
                        split,
                    });
                }
            }
            edits.push(FigEdit::MakeStop);
            for e in &edits {
                // どの形も文書の操作にできる（組合せの写しの道は無い）
                let ops = fig_ops(&p, st, e).unwrap_or_else(|| panic!("{f} {st:?} {e:?}"));
                let mut a = c.clone();
                fig_on_combo(&mut a, e);
                // 前の当て方（ドラッグは始めの写しに shift、Shift＋ドラッグは偏心に足す）とも同じ
                match e {
                    FigEdit::Drag { k, d, .. } => {
                        let mut b = c.clone();
                        b.shift(*k, *d);
                        assert!(a == b, "{f} {st:?} {e:?}");
                    }
                    FigEdit::Decenter { k, vert, d, .. } => {
                        let mut b = c.clone();
                        fig_on_combo(
                            &mut b,
                            &FigEdit::Nudge {
                                k: *k,
                                vert: *vert,
                                xz: false,
                                d: *d,
                                a: 0.0,
                            },
                        );
                        let (x, y) = (a.to_project(), b.to_project());
                        assert!(x.as_ref().ok() == y.as_ref().ok(), "{f} {st:?} {e:?}");
                    }
                    _ => {}
                }
                let x = a.to_project().map(|q| serde_json::to_value(q).unwrap());
                let y = ops
                    .and_then(|ops| apply(&p, &ops))
                    .map(|q| serde_json::to_value(q).unwrap());
                match (x, y) {
                    (Ok(x), Ok(y)) => {
                        assert!(x == y, "{f} {st:?} {e:?}: {}", diff(&x, &y, String::new()));
                        same += 1;
                    }
                    (Err(_), Err(_)) => both_err += 1,
                    (x, y) => panic!("{f} {st:?} {e:?}: {:?} / {:?}", x.err(), y.err()),
                }
            }
        }
    }
    eprintln!("same {same} both refused {both_err} drags {drags}");
    assert!(same > 1000 && drags > 100, "{same} {drags}");
}

fn diff(a: &serde_json::Value, b: &serde_json::Value, at: String) -> String {
    use serde_json::Value as V;
    match (a, b) {
        (V::Object(x), V::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) if p == q => {}
                    (Some(p), Some(q)) => return diff(p, q, format!("{at}.{k}")),
                    (p, q) => return format!("{at}.{k}: {p:?} / {q:?}"),
                }
            }
            String::new()
        }
        (V::Array(x), V::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                if p != q {
                    return diff(p, q, format!("{at}[{i}]"));
                }
            }
            String::new()
        }
        _ => format!("{at}: {a} / {b}"),
    }
}

/// 要素の無い系（検出器だけ）に足すと、検出器の前に入る（組合せと同じ）
#[test]
fn insert_into_an_empty_system_goes_before_the_detector() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let file = root.join("examples/projects/P27_power_budget.json");
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let mut c = Combo::from_project(&v, file.parent().unwrap()).unwrap();
    while !c.chain().is_empty() {
        c.remove_chain(0);
    }
    c.freeze_ids();
    let p = c.to_project().unwrap();
    assert!(matches!(
        p.blocks.last(),
        Some(lensbench_project::Block::Detector(_))
    ));
    let e = FigEdit::Insert {
        at: 0,
        pick: Box::new(Pick::new(ElemKind::Lens)),
        air: 7.5,
        split: true,
    };
    let ops = fig_ops(&p, None, &e).unwrap().unwrap();
    let y = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
    let mut a = c.clone();
    fig_on_combo(&mut a, &e);
    let x = serde_json::to_value(a.to_project().unwrap()).unwrap();
    assert!(x == y, "{}", diff(&x, &y, String::new()));
}

/// 空の系の「+ Add a surface」（平面 1 枚の面の並びを後の空気 0 で差し込む）が、組合せの `insert_plane(0)` と同じ
#[test]
fn adding_a_plane_to_an_empty_system_matches_the_combination() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let file = root.join("examples/projects/P27_power_budget.json");
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let mut c = Combo::from_project(&v, file.parent().unwrap()).unwrap();
    while !c.chain().is_empty() {
        c.remove_chain(0);
    }
    c.freeze_ids();
    let p = c.to_project().unwrap();
    let e = FigEdit::Insert {
        at: 0,
        pick: Box::new(Pick::new(ElemKind::Surfaces)),
        air: 0.0,
        split: false,
    };
    let ops = fig_ops(&p, None, &e).unwrap().unwrap();
    let y = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
    let mut a = c.clone();
    a.insert_plane(0);
    let x = serde_json::to_value(a.to_project().unwrap()).unwrap();
    assert!(x == y, "{}", diff(&x, &y, String::new()));
}
