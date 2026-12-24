//! 文書から読む差し替えのパネル・最適化の変数・ガラスの置き換えの読み口と、消した後の戻し方の数え方の答えが期待値
//! （[`crate::expect`]、前の読み方＝文書から作った組合せと同じだった答えから作った）と同じ: 例題の全部と合成の系
//! （状態・入れ子の群・BS の口の先の群）で、状態を足し、要素の置き方・群の移動・面の材料を状態に書いてから

use crate::combo_doc::ComboDoc;
use lensbench_docedit::doc::Doc;
use lensbench_gui_model::state_table::{Face, Item, McDoc, McEdit, McRead, Val};
use lensbench_project::Project;
use serde_json::Value;

/// 例題と合成の系の (名前, 開いた文書)
fn systems() -> Vec<(String, Project)> {
    let root = crate::expect::root();
    let mut out = Vec::new();
    for dir in [
        root.join("examples/projects"),
        root.join("crates/lensbench-docedit/tests/data/doc_edit"),
    ] {
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        names.sort();
        for p in names {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            if let Ok(d) = lensbench_docedit::doc_open::open(&v, &dir) {
                out.push((p.display().to_string(), d));
            }
        }
    }
    out
}

/// 表の編集 e を文書 p に当てる（当てられなければそのまま）
fn edit(p: &mut Project, e: McEdit) {
    let view = lensbench_gui_model::state_table::View::default();
    let gv = lensbench_docedit::gui_view::GuiView::default();
    let read = McDoc::of(p, None, &gv.sys_own);
    if let Some(Ok((ops, _))) = e.ops(p, &read, &gv, &view, &|_| None) {
        if let Ok(q) = lensbench_project::doc_ops::apply(p, &ops) {
            *p = q;
        }
    }
}

/// 文書 p に状態を足し（無ければ 2 つ）、最後の状態に 1 つ目の要素の偏心・最初の群の移動・基本の経路の要素の面 0 の
/// 材料を書く
fn with_state_values(mut p: Project) -> Project {
    if p.states.is_empty() {
        for (name, from) in [("Config 1", None), ("Config 2", Some("Config 1"))] {
            edit(
                &mut p,
                McEdit::AddState {
                    name: name.into(),
                    from: from.map(str::to_string),
                    after: from.map(str::to_string),
                },
            );
        }
    }
    let last = p.states.last().map(|s| s.name.clone());
    if let (Some(id), Some(n)) = (lensbench_docedit::beam_doc::elem_ids(&p).first(), &last) {
        let op = lensbench_project::doc_ops::DocOp::SetState {
            state: n.clone(),
            block: Some(id.clone()),
            fields: serde_json::json!({"decenter": [0.25, 0.0]})
                .as_object()
                .unwrap()
                .clone(),
        };
        p = lensbench_project::doc_ops::apply(&p, &[op]).unwrap();
    }
    if !group_ids(&p).is_empty() {
        edit(
            &mut p,
            McEdit::Set(Item::Shift(0), last.clone(), Val::Num(1.5)),
        );
    }
    let ids: Vec<String> = lensbench_project::rows::rows(&p)
        .into_iter()
        .map(|r| r.id)
        .collect();
    for id in ids {
        let face = Item::Face(Face {
            id,
            surf: 0,
            field: "material".into(),
            idx: None,
        });
        edit(
            &mut p,
            McEdit::Set(face, last.clone(), Val::Text("N-BK7".into())),
        );
    }
    p
}

/// 文書 d（基本と、状態を選んだもの）
fn docs() -> Vec<(String, ComboDoc)> {
    let mut out = Vec::new();
    for (name, p) in systems() {
        for (tag, p) in [("plain", p.clone()), ("valued", with_state_values(p))] {
            let states: Vec<Option<String>> = std::iter::once(None)
                .chain(p.states.iter().map(|s| Some(s.name.clone())))
                .collect();
            for st in states {
                let mut view = lensbench_docedit::gui_view::GuiView::default();
                view.state.clone_from(&st);
                let mut d = ComboDoc::default();
                if d.put_mark(Doc {
                    project: p.clone().into(),
                    view,
                })
                .is_ok()
                {
                    out.push((format!("{name} {tag} {st:?}"), d));
                }
            }
        }
    }
    assert!(out.len() > 50, "{}", out.len());
    out
}

/// 名前（リポジトリの根から）
fn short(name: &str) -> String {
    let i = name
        .rfind("examples")
        .or_else(|| name.rfind("crates"))
        .unwrap_or(0);
    name[i..].replace('\\', "/")
}

/// 文書の指紋（試験の系の作り方が前と同じ）
#[test]
fn test_documents_match_the_expected_documents() {
    let mut ex = crate::expect::Expect::new("doc_reads_docs");
    for (name, d) in docs() {
        ex.line(
            short(&name),
            format_args!(
                "{} {}",
                crate::expect::digest(d.truth_ref()),
                crate::expect::digest(d.gui_view())
            ),
        );
    }
    ex.check();
}

#[test]
fn swap_project_matches_the_expected_values() {
    let mut ex = crate::expect::Expect::new("doc_reads_swap");
    for (name, d) in docs() {
        let (p1, c1) = lensbench_gui_model::run_set::swap::doc::doc_project(d.truth_ref());
        let got = format!(
            "{p1:?} {:?} {:?} {:?} {:?}",
            c1.blocks, c1.gaps, c1.base, c1.states
        );
        ex.line(short(&name), crate::expect::digest(&got));
    }
    ex.check();
}

#[test]
fn variable_names_match_the_expected_values() {
    let mut ex = crate::expect::Expect::new("doc_reads_variables");
    for (name, d) in docs() {
        let t = d.truth_ref();
        let view = d.view();
        // 経路の要素の後の空気の名前
        let airs = lensbench_gui_model::run_set::doc_vars::air_names(t, &view.rows);
        ex.line(
            format_args!("{} airs", short(&name)),
            crate::expect::digest(&format!("{airs:?}")),
        );
        // 動かせる要素と群（文書のブロックの id を全部 units に。要素でないものは候補に出ない）
        let v = serde_json::to_value(t).unwrap();
        let units: Vec<String> = lensbench_project::refs::ids(&v).into_iter().collect();
        let moves = lensbench_gui_model::run_set::doc_vars::doc_moves(t, view.groups(), &units);
        ex.line(
            format_args!("{} moves", short(&name)),
            crate::expect::digest(&format!("{moves:?}")),
        );
    }
    ex.check();
}

#[test]
fn glass_reads_match_the_expected_values() {
    let mut ex = crate::expect::Expect::new("doc_reads_glass");
    for (name, d) in docs() {
        let mc = d.mc_doc();
        let mut got = format!("{:?}", mc.states());
        let view = d.view();
        for r in &view.rows {
            let zmx = mc
                .config(&r.id, None)
                .unwrap_or_else(|| lensbench_gui_model::run_apply::opt::zmx_lens_config(&r.block));
            got.push_str(&format!(" {} {zmx}", r.id));
            for n in mc.states() {
                got.push_str(&format!(
                    " {n}:{}",
                    mc.config(&r.id, Some(&n)).unwrap_or(zmx)
                ));
                for f in 0..3 {
                    got.push_str(&format!(" {:?}", mc.face(&r.id, &n, f, "material")));
                }
            }
        }
        ex.line(short(&name), crate::expect::digest(&got));
    }
    ex.check();
}

/// 消す操作の後の戻し方の知らせが数える要素・状態・面の上書きの数（検出器は要素に数えない）
#[test]
fn census_matches_the_expected_values() {
    let mut detectors = 0;
    let mut ex = crate::expect::Expect::new("doc_reads_census");
    for (name, d) in docs() {
        ex.line(short(&name), format_args!("{:?}", d.census()));
        let v = serde_json::to_value(d.truth_ref()).unwrap();
        detectors += usize::from(v.to_string().contains("\"camera\""));
    }
    assert!(detectors > 0);
    ex.check();
}

/// 群の id（入れ子・BS の口の先も、文書の並びの順）
pub(crate) fn group_ids(p: &lensbench_project::Project) -> Vec<String> {
    fn walk(bs: &[lensbench_project::Block], out: &mut Vec<String>) {
        for b in bs {
            match b {
                lensbench_project::Block::Group { id, blocks, .. } => {
                    out.push(id.clone());
                    walk(blocks, out);
                }
                lensbench_project::Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.blocks, &mut out);
    out
}
