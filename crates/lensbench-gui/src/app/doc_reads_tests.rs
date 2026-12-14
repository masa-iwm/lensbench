//! 文書から読む差し替えのパネル・最適化の変数・ガラスの置き換えの読み口と、消した後の戻し方の数え方が、前の読み方（文書から作った組合せ）と
//! 同じ答え: 例題の全部と合成の系（状態・入れ子の群・BS の口の先の群）で、状態を足し、要素の置き方・群の移動・
//! 面の材料を状態に書いてから比べる

use crate::combo::Combo;
use crate::combo_doc::ComboDoc;
use crate::state_table::McRead;
use lensbench_combo::sys_parts::SysParts;
use serde_json::Value;

/// 例題と合成の系の (名前, JSON, 相対パスの元)
fn systems() -> Vec<(String, Value, std::path::PathBuf)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut out = Vec::new();
    for dir in [
        root.join("examples/projects"),
        root.join("crates/lensbench-combo/tests/data/doc_edit"),
    ] {
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        names.sort();
        for p in names {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            out.push((p.display().to_string(), v, dir.clone()));
        }
    }
    out
}

/// 組合せ c に状態を足し（無ければ 2 つ）、最後の状態に 1 つ目の要素の偏心・最初の群の移動・各要素の面 0 の材料を書く
fn with_state_values(mut c: Combo) -> Combo {
    c.freeze_ids();
    if c.state_count() == 0 {
        c.add_state("Config 1", None);
        c.add_state("Config 2", Some("Config 1"));
    }
    let last = c.state_list().last().cloned().unwrap();
    if let Some((_, id)) = c.ids_all().first().cloned() {
        c.set_state_item(&last, &id, "decenter", Some(serde_json::json!([0.25, 0.0])));
    }
    if !c.groups().is_empty() {
        c.set_group_state_shift(0, &last, Some(1.5));
    }
    for s in c.chain() {
        c.set_state_edit(&s.loc, &last, 0, "material", Value::from("N-BK7"));
    }
    c
}

/// 文書 d と、その組合せ（試験だけが持つ、文書から作ったもの）
fn docs() -> Vec<(String, ComboDoc)> {
    let mut out = Vec::new();
    for (name, v, dir) in systems() {
        let Ok(c) = Combo::from_project(&v, &dir) else {
            continue;
        };
        for c in [c.clone(), with_state_values(c)] {
            let states: Vec<Option<String>> = std::iter::once(None)
                .chain(c.state_list().into_iter().map(Some))
                .collect();
            for st in states {
                let mut c = c.clone();
                c.state = st.clone();
                let d = ComboDoc::new(c);
                if d.truth_ref().is_some() {
                    out.push((format!("{name} {st:?}"), d));
                }
            }
        }
    }
    assert!(out.len() > 50, "{}", out.len());
    out
}

#[test]
fn swap_project_matches_the_combination() {
    for (name, d) in docs() {
        let (p0, c0) = crate::swap_panel::combo_project(d.combo());
        let (p1, c1) = crate::swap_panel::doc_project(d.truth_ref().unwrap());
        assert_eq!(p0, p1, "{name}");
        assert_eq!(c0.blocks, c1.blocks, "{name}");
        assert_eq!(c0.gaps, c1.gaps, "{name}");
        assert_eq!(c0.base, c1.base, "{name}");
        assert_eq!(c1.states, d.combo().state_list(), "{name}");
    }
}

#[test]
fn variable_names_match_the_combination() {
    let (mut airs, mut moves) = (0, 0);
    for (name, d) in docs() {
        let c = d.combo();
        let t = d.truth_ref().unwrap();
        let view = d.view();
        // 経路の要素の後の空気の名前
        let names = c.air_names();
        let before: Vec<Option<String>> = c.chain().iter().map(|s| names.name(&s.loc, 0)).collect();
        assert_eq!(super::var_sys::air_names(t, &view.rows), before, "{name}");
        airs += before.len();
        // 動かせる要素と群（名前を全部 units に）
        let mut units: Vec<String> = c.ids_all().into_iter().map(|x| x.1).collect();
        units.extend(c.groups().iter().map(|g| g.name.clone()));
        // 文書のほかのブロック（検出器・空気）の id も入れる: 要素でないものは候補に出ない
        let v = serde_json::to_value(t).unwrap();
        units.extend(lensbench_project::refs::ids(&v));
        let ids: Vec<(crate::combo_tree::Loc, String)> = c.ids_all();
        let mut want: Vec<(String, bool, bool)> = ids
            .iter()
            .filter(|(l, id)| units.contains(id) && !c.has_state_place_values(l))
            .map(|(_, id)| (id.clone(), true, false))
            .collect();
        want.sort();
        want.extend(
            c.groups()
                .into_iter()
                .enumerate()
                .map(|(i, g)| {
                    let place = c.state_item_count(&g.name, "decenter")
                        + c.state_item_count(&g.name, "tilt")
                        == 0;
                    (g.name.clone(), place, !c.group_has_state_shift(i))
                })
                .filter(|(_, place, shift)| *place || *shift),
        );
        assert_eq!(
            super::var_sys::doc_moves(t, view.groups(), &units),
            want,
            "{name}"
        );
        moves += want.len();
    }
    assert!(airs > 300 && moves > 300, "{airs} {moves}");
}

#[test]
fn glass_reads_match_the_combination() {
    let (mut faces, mut configs) = (0, 0);
    for (name, d) in docs() {
        let c = d.combo();
        let mc = d.mc_doc().unwrap();
        assert_eq!(mc.states(), c.state_list(), "{name}");
        let view = d.view();
        for (s, r) in c.chain().iter().zip(&view.rows) {
            let p = c.get(&s.loc).unwrap();
            let zmx = mc
                .config(&r.id, None)
                .unwrap_or_else(|| super::tool_ui::zmx_lens_config(&r.block));
            assert_eq!(zmx, p.zmx_config(), "{name} {}", r.id);
            for n in c.state_names() {
                assert_eq!(
                    mc.config(&r.id, Some(n)).unwrap_or(zmx),
                    c.config_in(&s.loc, Some(n)),
                    "{name} {} {n}",
                    r.id
                );
                configs += 1;
                for f in 0..3 {
                    assert_eq!(
                        mc.face(&r.id, n, f, "material"),
                        c.state_edit(&s.loc, n, f, "material"),
                        "{name} {} {n} {f}",
                        r.id
                    );
                    faces += 1;
                }
            }
        }
    }
    assert!(faces > 1000 && configs > 300, "{faces} {configs}");
}

/// 消す操作の後の戻し方の知らせが数える要素・状態・面の上書きの数は、組合せの数え方と同じ（検出器は要素に数えない）
#[test]
fn census_matches_the_combination() {
    let mut detectors = 0;
    for (name, d) in docs() {
        assert_eq!(d.census(), d.combo().census(), "{name}");
        let v = serde_json::to_value(d.truth_ref().unwrap()).unwrap();
        detectors += usize::from(v.to_string().contains("\"camera\""));
    }
    assert!(detectors > 0);
}
