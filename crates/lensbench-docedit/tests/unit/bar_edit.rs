//! `lensbench_docedit::bar_edit` の試験: 群と経路の編集の操作の結果の文書が期待値
//! （`tests/data/expect/bar_ops.txt`。組合せに当てた前の当て方と同じだったもの）と同じ（例題の全部）

use super::expect::{docs, group_names, outcome, Expect};
use lensbench_docedit::bar_edit::{bar_ops, BarEdit};
use lensbench_project::doc_ops::apply;
use lensbench_project::Project;
use serde_json::{json, Value};

/// 状態・光束の名前と、実際の経路
fn paths(p: &Project) -> Vec<(String, String)> {
    let names = (p.states.iter().map(|s| &s.name)).chain(p.beams.iter().map(|b| &b.name));
    names
        .map(|n| {
            let path = p.with_state(n).unwrap().path.unwrap_or_default();
            (n.clone(), path)
        })
        .collect()
}

fn base_to(p: &Project, path: &str) -> Project {
    let e = BarEdit::Path {
        state: None,
        path: Some(path.into()),
    };
    apply(p, &bar_ops(p, &e)).unwrap()
}

fn arms(states: Value, beams: Value) -> Project {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/projects");
    let text = std::fs::read_to_string(format!("{root}/P16_twyman_green.json")).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["states"] = states;
    v["beams"] = beams;
    Project::from_json(&v.to_string()).unwrap()
}

/// 自分の経路を持つ状態・光束のある文書では、基本の経路をどう変えても、状態・光束の実際の経路は変わらない
#[test]
fn the_base_path_leaves_the_arms_alone() {
    let own = |n: &str, path: &str| json!({ "name": n, "system": { "path": path } });
    let follows = |n: &str| json!({ "name": n });
    for (states, beams) in [
        // 開いた後の P16（試しの腕は基本に従う）
        (json!([follows("test"), own("ref", "RT")]), json!([])),
        (
            json!([]),
            json!([{"name": "b1"}, {"name": "b2", "path": "RT"}]),
        ),
        (
            json!([follows("test"), own("ref", "RT")]),
            json!([{"name": "b1"}, {"name": "b2", "state": "test"}, {"name": "b3", "state": "ref"}]),
        ),
        (
            json!([follows("test")]),
            json!([{"name": "b", "path": "RT"}]),
        ),
    ] {
        let p = arms(states, beams);
        let was = paths(&p);
        let mut q = p.clone();
        for to in ["RT", "", "RR", "TR", "RT"] {
            q = base_to(&q, to);
            assert_eq!(q.path.as_deref().unwrap_or_default(), to);
            assert_eq!(paths(&q), was, "{to}");
        }
        assert_eq!(paths(&base_to(&q, "TR")), was);
    }
}

/// どれも自分の経路を持たないか、持つのが迷光だけなら、状態・光束は基本の経路に従う
#[test]
fn states_without_an_arm_follow_the_base_path() {
    let stray = json!({"name": "ghost", "path": "TT", "role": "stray"});
    let p = arms(json!([{"name": "hot"}]), json!([{"name": "b"}, stray]));
    let q = base_to(&p, "RT");
    let want = [("hot", "RT"), ("b", "RT"), ("ghost", "TT")];
    assert_eq!(paths(&q), want.map(|(n, x)| (n.into(), x.into())));
}

/// 光束の経路は、その光束だけを変える（空は、従う経路があっても各 BS の既定。None は基本に従う）
#[test]
fn a_beam_path_changes_that_beam_only() {
    let p = arms(json!([]), json!([{"name": "b1"}, {"name": "b2"}]));
    let to = |p: &Project, path: Option<&str>| {
        let e = BarEdit::BeamPath {
            beam: "b1".into(),
            path: path.map(str::to_string),
        };
        apply(p, &bar_ops(p, &e)).unwrap()
    };
    let q = to(&p, Some("RT"));
    assert_eq!(q.path.as_deref(), Some("TR"));
    let want = [("b1", "RT"), ("b2", "TR")];
    assert_eq!(paths(&q), want.map(|(n, x)| (n.into(), x.into())));
    assert_eq!(paths(&to(&q, Some("")))[0].1, "");
    assert_eq!(to(&q, None), p);
}

/// 例題と BS の照合の系の全部の状態・群で、経路、群の役割・移動の操作の結果が期待値と同じ
#[test]
fn bar_ops_give_the_expected_documents() {
    let mut ex = Expect::new("bar_ops");
    for (f, p) in docs(
        &["examples/projects", "tests/splitter"],
        &["crates/lensbench-docedit/tests/data/bs_in_group.json"],
    ) {
        let states: Vec<String> = p.state_names().into_iter().map(str::to_string).collect();
        let mut edits = vec![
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
    assert!(ex.len() > 140, "{}", ex.len());
    ex.check();
}
