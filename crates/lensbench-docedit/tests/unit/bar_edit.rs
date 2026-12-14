//! `lensbench_docedit::bar_edit` の試験: 組合せの窓の上の並び（状態・群・経路）の編集の操作の結果の文書が期待値
//! （`tests/data/expect/bar_ops.txt`。組合せに当てた前の当て方と同じだったもの）と同じ（例題の全部）

use super::expect::{docs, group_names, outcome, Expect};
use lensbench_docedit::bar_edit::{bar_ops, BarEdit};
use lensbench_project::doc_ops::apply;

/// 例題と BS の照合の系の全部の状態・群で、状態を足す・消す、経路、群の役割・移動の操作の結果が期待値と同じ
#[test]
fn bar_ops_give_the_expected_documents() {
    let mut ex = Expect::new("bar_ops");
    for (f, p) in docs(
        &["examples/projects", "tests/splitter"],
        &["crates/lensbench-docedit/tests/data/bs_in_group.json"],
    ) {
        let states: Vec<String> = p.state_names().into_iter().map(str::to_string).collect();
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
        for s in &p.states {
            let n = &s.name;
            edits.push(BarEdit::RemoveState(n.clone()));
            // 基本を状態の経路と同じに、状態の経路を基本と同じに
            if let Some(sp) = s.system.get("path") {
                edits.push(BarEdit::Path {
                    state: None,
                    path: Some(sp.as_str().unwrap_or_default().to_string()),
                });
            }
            for path in [Some("R".to_string()), Some(base.clone()), None] {
                edits.push(BarEdit::Path {
                    state: Some(n.clone()),
                    path,
                });
            }
        }
        for g in group_names(&p) {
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
            ex.line(format!("{f} {e:?}"), outcome(&apply(&p, &bar_ops(&p, e))));
        }
    }
    assert!(ex.len() > 150, "{}", ex.len());
    ex.check();
}
