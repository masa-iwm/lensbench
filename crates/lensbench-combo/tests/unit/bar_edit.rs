//! `lensbench_combo::bar_edit` の試験: 組合せの窓の上の並び（状態・群・経路）の編集の操作が、組合せに当てて書き出した
//! 文書と同じになる（前の当て方、例題の全部）

use lensbench_combo::bar_edit::{bar_on_combo, bar_ops, BarEdit};
use lensbench_combo::combo::Combo;
use lensbench_combo::sys_parts::SysParts;
use lensbench_project::doc_ops::apply;

/// 例題と BS の照合の系の全部の状態・群で、状態を足す・消す、経路、群の役割・移動の操作が組合せに当てた文書と同じ
#[test]
fn bar_ops_match_the_combination() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<std::path::PathBuf> = ["examples/projects", "tests/splitter"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files.push(root.join("crates/lensbench-combo/tests/data/bs_in_group.json"));
    let (mut same, mut both_err) = (0, 0);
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
        // 組合せは状態の経路を基本と同じでも覚えていて、書き出しでは落とす（文書に出ない値）。書き出した文書から作り
        // 直して、文書と同じ値から始める
        let mut c = Combo::from_project(&serde_json::to_value(&p).unwrap(), file.parent().unwrap())
            .unwrap();
        c.freeze_ids();
        assert_eq!(c.to_project().unwrap(), p, "{f}");
        let states = c.state_list();
        let mut edits = vec![
            BarEdit::AddState("New".into()),
            BarEdit::Path {
                state: None,
                path: Some("TR".into()),
            },
            BarEdit::Path {
                state: None,
                path: Some(String::new()),
            },
        ];
        let base = p.path.clone().unwrap_or_default();
        for n in &states {
            edits.push(BarEdit::RemoveState(n.clone()));
            // 基本を状態の経路と同じに、状態の経路を基本と同じに
            if let Some(sp) = c.state_path(n) {
                edits.push(BarEdit::Path {
                    state: None,
                    path: Some(sp),
                });
            }
            for path in [Some("R".to_string()), Some(base.clone()), None] {
                edits.push(BarEdit::Path {
                    state: Some(n.clone()),
                    path,
                });
            }
        }
        for g in c.group_names() {
            for role in ["zoom", "fixed", ""] {
                edits.push(BarEdit::GroupRole {
                    group: g.clone(),
                    role: role.into(),
                });
            }
            for st in std::iter::once(None).chain(states.iter().cloned().map(Some)) {
                edits.push(BarEdit::GroupShift {
                    group: g.clone(),
                    state: st,
                    x: 1.5,
                });
            }
        }
        for e in &edits {
            let mut a = c.clone();
            bar_on_combo(&mut a, e);
            let x = a
                .to_project()
                .and_then(|q| apply(&q, &[]))
                .map(|q| serde_json::to_value(q).unwrap());
            let y = apply(&p, &bar_ops(&p, e)).map(|q| serde_json::to_value(q).unwrap());
            match (x, y) {
                (Ok(x), Ok(y)) => {
                    assert!(x == y, "{f} {e:?}: {}", diff(&x, &y, String::new()));
                    same += 1;
                }
                (Err(_), Err(_)) => both_err += 1,
                (x, y) => panic!("{f} {e:?}: {:?} / {:?}", x.err(), y.err()),
            }
        }
    }
    eprintln!("same {same} both refused {both_err}");
    assert!(same > 150, "{same}");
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
