//! 多重構成の表の編集を文書の操作で当てた文書と、前の当て方（組合せに当てて書き出す）との照合

use super::*;
use lensbench_combo::sys_parts::SysParts;

/// 表の編集（列の足す・写す・動かす・名前・消す、ON/OFF・後の空気・群の移動のセル）を文書の操作で当てた文書が、
/// 組合せに当てて書き出した文書と同じ（例題の全部、状態が無い例題は状態を 2 つ足して）
#[test]
fn table_edits_match_the_combination() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let none = |_: &Face| None;
    let view = View::default();
    let (mut same, mut skipped, mut faces) = (0, 0, 0);
    for f in names {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Ok(mut c) = Combo::from_project(&v, &dir) else {
            continue;
        };
        c.freeze_ids();
        if c.state_count() == 0 {
            c.add_state("Config 1", None);
            c.add_state("Config 2", Some("Config 1"));
        }
        let Ok(p) = c.to_project() else { continue };
        // 組合せは文書に出ない値（基本と同じ状態の BS の経路など）を持つので、文書から作り直して比べる
        let Ok(mut c) = Combo::from_project(&serde_json::to_value(&p).unwrap(), &dir) else {
            continue;
        };
        c.freeze_ids();
        let states = c.state_list();
        let (s0, s1) = (states[0].clone(), states[states.len() - 1].clone());
        let mut edits = vec![
            McEdit::AddState {
                name: "copy".into(),
                from: Some(s0.clone()),
                after: Some(s0.clone()),
            },
            McEdit::AddState {
                name: "fresh".into(),
                from: None,
                after: Some(s0.clone()),
            },
            McEdit::MoveState(s0.clone(), 1),
            McEdit::MoveState(s1.clone(), -1),
            McEdit::RemoveState(s1.clone()),
            McEdit::RenameState(s0.clone(), "renamed".into()),
        ];
        for (l, id) in c.ids_all() {
            let Some(pk) = c.get(&l) else { continue };
            for st in [None, Some(s0.clone()), Some(s1.clone())] {
                if pk.kind().has_on() {
                    let on = !c.on_in(&l, st.as_deref());
                    edits.push(McEdit::Set(Item::On(id.clone()), st.clone(), Val::Bool(on)));
                }
                edits.push(McEdit::Set(
                    Item::Air(id.clone()),
                    st.clone(),
                    Val::Num(6.25),
                ));
            }
            edits.push(McEdit::Clear(Item::On(id.clone()), s1.clone()));
            edits.push(McEdit::Clear(Item::Air(id.clone()), s1.clone()));
            // 面の値（基本の列は要素のブロック、状態の列は状態の面の上書きの並び）
            let face = |surf, field: &str, idx| {
                Item::Face(Face {
                    id: id.clone(),
                    surf,
                    field: field.into(),
                    idx,
                })
            };
            for st in [None, Some(s0.clone())] {
                edits.push(McEdit::Set(face(0, "r", None), st.clone(), Val::Num(123.0)));
                edits.push(McEdit::Set(face(1, "k", None), st.clone(), Val::Num(-0.5)));
                edits.push(McEdit::Set(face(0, "semi", None), st, Val::Num(4.5)));
            }
            edits.push(McEdit::Clear(face(0, "r", None), s1.clone()));
            // 状態の絞りを要素の面に移す
            if pk.out_block(&id).faces().is_some() {
                for i in [0, 1] {
                    let at = Val::Stop(Some((id.clone(), i)));
                    edits.push(McEdit::Set(Item::Stop, Some(s0.clone()), at));
                }
            }
        }
        // 状態の絞りを基本の絞りに戻す・やめる
        if let Some(b) = c
            .base_stop()
            .and_then(|(l, i)| Some((c.get(&l)?.id().to_string(), i)))
        {
            edits.push(McEdit::Set(
                Item::Stop,
                Some(s0.clone()),
                Val::Stop(Some(b)),
            ));
        }
        edits.push(McEdit::Clear(Item::Stop, s0.clone()));
        // 状態の列のほかの行（系の値・面の値・絞り・置き方・構成・経路）: 今の値を少し変える・やめる
        let cx = Cx {
            now: &none,
            cache: &view.base_cache,
        };
        for it in items(&c, true, &[]) {
            if matches!(
                it,
                Item::On(_) | Item::Air(_) | Item::Shift(_) | Item::Comment(_)
            ) {
                continue;
            }
            let bump = |v: Option<Val>| -> Option<Val> {
                Some(match v? {
                    Val::Num(x) => Val::Num(x + 0.5),
                    Val::Bool(b) => Val::Bool(!b),
                    Val::Int(k) => Val::Int(k + 1),
                    Val::Choice(i, ks) => Val::Choice((i + 1) % ks.len(), ks),
                    // BS の経路は透過と反射を入れ替える
                    Val::Text(t) if it == Item::Path => Val::Text(
                        t.chars()
                            .map(|c| if c == 'T' { 'R' } else { 'T' })
                            .collect(),
                    ),
                    Val::Text(t) => Val::Text(format!("{t}x")),
                    // 基本の絞りは先頭に自動で置く絞りと、要素の面の絞りを行き来する
                    Val::Stop(Some(_)) => Val::Stop(None),
                    _ => return None,
                })
            };
            // 基本の列も
            if let Some(v) = bump(it.get(&c, None, &cx)) {
                edits.push(McEdit::Set(it.clone(), None, v));
            }
            let Some(v) = bump(it.get(&c, Some(&s0), &cx)) else {
                continue;
            };
            edits.push(McEdit::Set(it.clone(), Some(s0.clone()), v));
            edits.push(McEdit::Clear(it, s1.clone()));
        }
        for g in 0..c.groups().len() {
            edits.push(McEdit::Set(Item::Shift(g), None, Val::Num(0.75)));
            edits.push(McEdit::Set(Item::Shift(g), Some(s0.clone()), Val::Num(1.5)));
            edits.push(McEdit::Clear(Item::Shift(g), s1.clone()));
        }
        // 基本の絞りを要素の面へ（自動で置く絞りからも）: 面を持つ要素ごとに最初の面
        for (l, id) in c.ids_all() {
            if c.get(&l)
                .is_some_and(|p| p.out_block(&id).faces().is_some())
            {
                edits.push(McEdit::Set(Item::Stop, None, Val::Stop(Some((id, 0)))));
            }
        }
        for e in edits {
            let gv = crate::gui_view::GuiView::of(&c);
            let Some(ops) = e.ops(&p, &c, &gv, &view, &none) else {
                skipped += 1;
                continue;
            };
            let mut old = c.clone();
            e.apply_combo(&mut old, &view, &none);
            let x = old.to_project().map(|q| serde_json::to_value(q).unwrap());
            let y = ops
                .and_then(|(ops, ..)| lensbench_project::doc_ops::apply(&p, &ops))
                .map(|q| serde_json::to_value(q).unwrap())
                .map(|mut y| {
                    // 基本の経路を変えても文書は状態の経路を残す（組合せは基本と同じになった状態の経路を書かない）
                    if matches!(e, McEdit::Set(Item::Path, None, _)) {
                        let base = y["path"].clone();
                        for s in y["states"].as_array_mut().into_iter().flatten() {
                            if let Some(m) = s.get_mut("system").and_then(Value::as_object_mut) {
                                m.retain(|k, v| k != "path" || *v != base);
                                if m.is_empty() {
                                    s.as_object_mut().unwrap().remove("system");
                                }
                            }
                        }
                    }
                    y
                });
            match (x, y) {
                // 先頭に自動で置く絞りの出し入れ: 組合せは覚えた前の絞りの間隔に戻し、文書は物体から最初の要素までの
                // 長さを変えない（絞りの後の空気と先頭の空気を入れ替える）。先頭の id の無い絞り・空気のほかは同じ
                (Ok(mut x), Ok(mut y))
                    if x != y && matches!(e, McEdit::Set(Item::Stop, None, _)) =>
                {
                    let head = |v: &mut Value| {
                        let bs = v["blocks"].as_array_mut().unwrap();
                        let n = bs
                            .iter()
                            .take_while(|b| {
                                (b["type"] == "stop" || b["type"] == "air") && b.get("id").is_none()
                            })
                            .count();
                        bs.drain(..n).collect::<Vec<_>>()
                    };
                    let (hx, hy) = (head(&mut x), head(&mut y));
                    assert_eq!(x, y, "{f} {e:?}");
                    // 自動の絞りにしたときは文書の先頭が絞り
                    if matches!(e, McEdit::Set(_, _, Val::Stop(None))) {
                        assert!(hx[0]["type"] == "stop" && hy[0]["type"] == "stop", "{f}");
                    }
                }
                (Ok(x), Ok(y)) => {
                    assert_eq!(x, y, "{f} {e:?}");
                    same += 1;
                    faces += usize::from(matches!(
                        e,
                        McEdit::Set(Item::Face(_), ..) | McEdit::Clear(Item::Face(_), _)
                    ));
                }
                (Err(_), Err(_)) => {}
                // 光束が当てる状態を消す・光束と同じ名前にするのは、組合せは通すが操作は断る
                (Ok(_), Err(e2)) if e2.contains("beam") => {}
                (x, y) => panic!("{f} {e:?}: {:?} / {:?}", x.err(), y.err()),
            }
        }
    }
    eprintln!("same {same} skipped {skipped} faces {faces}");
    assert!(same > 100, "{same} {skipped}");
}

/// 並びの値（非球面係数）の番号ごとの面のセル: 状態の列で番号 1・2 を変え、1 つずつやめると、ほかの番号が残る間は
/// 状態の並びを残し、全部やめると基本の値に戻る。どの段も文書の操作が組合せに当てて書き出した文書と同じ
#[test]
fn asphere_index_cells_match_the_combination() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let v: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("P6_states_focus_group.json")).unwrap(),
    )
    .unwrap();
    let mut c = Combo::from_project(&v, &dir).unwrap();
    c.freeze_ids();
    let mut p = c.to_project().unwrap();
    let view = View::default();
    // 今の系の基本の非球面係数（3 つとも 0）
    let now = |f: &Face| (f.field == "asph").then(|| json!([0.0, 0.0, 0.0]));
    let face = |idx| {
        Item::Face(Face {
            id: "L1".into(),
            surf: 0,
            field: "asph".into(),
            idx: Some(idx),
        })
    };
    let n = "near".to_string();
    let edits = [
        McEdit::Set(face(1), Some(n.clone()), Val::Num(1e-5)),
        McEdit::Set(face(2), Some(n.clone()), Val::Num(-2e-7)),
        McEdit::Clear(face(1), n.clone()),
        McEdit::Clear(face(2), n.clone()),
    ];
    for (k, e) in edits.iter().enumerate() {
        let c = Combo::from_project(&serde_json::to_value(&p).unwrap(), &dir).unwrap();
        let gv = crate::gui_view::GuiView::of(&c);
        let Some(Ok((ops, ..))) = e.ops(&p, &c, &gv, &view, &now) else {
            panic!("no ops {e:?}");
        };
        let mut old = c.clone();
        e.apply_combo(&mut old, &view, &now);
        let q = lensbench_project::doc_ops::apply(&p, &ops).unwrap();
        let x = serde_json::to_value(old.to_project().unwrap()).unwrap();
        assert_eq!(x, serde_json::to_value(&q).unwrap(), "{e:?}");
        let own = q.states.iter().find(|s| s.name == n).unwrap().set.get("L1");
        let list = own.and_then(|m| m.get("surface_edits"));
        // 番号 1 をやめた後も番号 2 が残り、全部やめると状態の並びは無い
        assert_eq!(list.is_some(), k < 3, "{e:?} {list:?}");
        p = q;
    }
}

/// ピックアップを置く・やめる・行を足す・消すを文書の操作で当てた文書が、組合せに当てて書き出した文書と表の上で
/// 同じ（どの行もどの状態も同じ値に読め、状態のピックアップが同じ。組合せはピックアップの値を状態の値に書いて
/// 持つが、文書は状態を当てるときに当てるので、書いた値は比べない）
#[test]
fn pick_and_row_edits_match_the_combination() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let none = |_: &Face| None;
    let view = View::default();
    let cx = Cx {
        now: &none,
        cache: &view.base_cache,
    };
    let (mut direct, mut other) = (0, 0);
    for f in names {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Ok(mut c) = Combo::from_project(&v, &dir) else {
            continue;
        };
        c.freeze_ids();
        let plain = c.state_count() == 0;
        if plain {
            c.add_state("Config 1", None);
            c.add_state("Config 2", Some("Config 1"));
        }
        let Ok(p0) = c.to_project() else { continue };
        let rebuild = |p: &lensbench_project::Project| {
            let mut c = Combo::from_project(&serde_json::to_value(p).unwrap(), &dir).ok()?;
            c.freeze_ids();
            Some(c)
        };
        let Some(c) = rebuild(&p0) else { continue };
        let states = c.state_list();
        let (s0, s1) = (states[0].clone(), states[states.len() - 1].clone());
        let mut rows: Vec<Item> = items(&c, true, &[])
            .into_iter()
            .filter(|it| picks::pickable(&c, it) && !matches!(it, Item::Comment(_)))
            .collect();
        for (l, id) in c.ids_all() {
            if c.get(&l)
                .is_some_and(|pk| pk.out_block(&id).faces().is_some())
            {
                rows.push(Item::Face(Face {
                    id,
                    surf: 0,
                    field: "r".into(),
                    idx: None,
                }));
            }
        }
        let pick = |it: &Item, from: &str, k, o| {
            McEdit::Pick(it.clone(), s1.clone(), Some((picks::Src::conf(from), k, o)))
        };
        let mut seqs = Vec::new();
        for it in &rows {
            seqs.push(vec![pick(it, &s0, 2.0, 0.25)]);
            seqs.push(vec![
                pick(it, "", 1.0, 0.5),
                McEdit::Pick(it.clone(), s1.clone(), None),
            ]);
            seqs.push(vec![
                pick(it, &s0, 1.0, 0.0),
                McEdit::RemoveRows(vec![it.clone()]),
            ]);
            seqs.push(vec![McEdit::RemoveRows(vec![it.clone()])]);
            // 別の行を元にする（同じ要素の行か系の値の行。空気の行は元の空気にも id を付ける）
            for r in rows.iter().filter(|r| *r != it) {
                if let Some(row) = picks::row_key(&c, it, r).filter(|k| !k.is_empty()) {
                    let src = picks::Src {
                        from: s0.clone(),
                        row,
                    };
                    seqs.push(vec![McEdit::Pick(
                        it.clone(),
                        s1.clone(),
                        Some((src, 1.5, 0.125)),
                    )]);
                }
            }
            seqs.push(vec![McEdit::AddRow(it.clone())]);
        }
        // 状態の無い系に行を足すと構成を 2 つ足す
        if plain {
            if let Ok(mut p) = Combo::from_project(&v, &dir) {
                p.freeze_ids();
                let it = rows.iter().find(|it| matches!(it, Item::Face(_)));
                if let (Some(it), Ok(q)) = (it, p.to_project()) {
                    let e = McEdit::AddRow(it.clone());
                    let gv = crate::gui_view::GuiView::of(&p);
                    let (ops, nv) = e.ops(&q, &p, &gv, &view, &none).unwrap().unwrap();
                    let mut old = p.clone();
                    e.apply_combo(&mut old, &view, &none);
                    let x = old.to_project().unwrap();
                    let y = lensbench_project::doc_ops::apply(&q, &ops).unwrap();
                    assert_eq!(x.states.len(), y.states.len(), "{f}");
                    assert_eq!(nv.unwrap().state, old.state, "{f}");
                }
            }
        }
        for seq in seqs {
            let (mut old, mut p) = (c.clone(), p0.clone());
            let mut ok = true;
            for e in &seq {
                let Some(cd) = rebuild(&p) else {
                    ok = false;
                    break;
                };
                let gv = crate::gui_view::GuiView::of(&cd);
                match e.ops(&p, &cd, &gv, &view, &none) {
                    Some(Ok((ops, _))) => {
                        direct += 1;
                        p = lensbench_project::doc_ops::apply(&p, &ops)
                            .unwrap_or_else(|x| panic!("{f} {e:?}: {x}"));
                    }
                    None => {
                        other += 1;
                        ok = false;
                        break;
                    }
                    Some(Err(x)) => panic!("{f} {e:?}: {x}"),
                }
                e.apply_combo(&mut old, &view, &none);
            }
            if !ok {
                continue;
            }
            // 組合せの行のピックアップは書き出しに足す（保存と同じ）
            let mut xv = old.project();
            picks::to_states(&old, &mut xv);
            let x: lensbench_project::Project = serde_json::from_value(xv).unwrap();
            let picks_of = |q: &lensbench_project::Project| -> Vec<(String, Vec<String>)> {
                q.states
                    .iter()
                    .map(|s| {
                        let mut v: Vec<String> = s
                            .picks
                            .iter()
                            .map(|p| serde_json::to_string(p).unwrap())
                            .collect();
                        v.sort();
                        (s.name.clone(), v)
                    })
                    .collect()
            };
            assert_eq!(picks_of(&x), picks_of(&p), "{f} {seq:?}");
            let none_set = Default::default();
            let (dx, dy) = (
                McDoc::of(&x, None, &none_set),
                McDoc::of(&p, None, &none_set),
            );
            for it in items(&old, true, &[]).iter().chain(&rows) {
                for st in std::iter::once(None).chain(states.iter().map(|n| Some(n.as_str()))) {
                    assert_eq!(
                        it.shown(&dx, st, &cx),
                        it.shown(&dy, st, &cx),
                        "{f} {seq:?} {it:?} {st:?}"
                    );
                }
            }
        }
    }
    eprintln!("direct {direct} other {other}");
    assert!(direct > 100, "{direct} {other}");
}

/// ピックアップつきで構成を足す（WithPicks）は、空気を置けない空気の行（往路を戻る鏡・口の先に要素を持つ BS）を
/// 飛ばして、ほかの行をピックアップにする（前は編集の全体を断っていた。二重通過と BS の例題、文書だけで）
#[test]
fn with_picks_skips_air_rows_that_cannot_be_written() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let none = |_: &Face| None;
    let view = View::default();
    let gv = crate::gui_view::GuiView::default();
    let mut skipped = 0;
    // (例題, BS の例題か)
    for (f, bs) in [
        ("P4_double_pass", false),
        ("P11_flat_double_pass", false),
        ("P12_tilted_flat_double_pass", false),
        ("P14_tilted_spherical_double_pass", false),
        ("P16_twyman_green", true),
        ("P20_mach_zehnder", true),
        ("P21_dispersion_balance", true),
        ("P26_arm_stops", true),
    ] {
        let text = std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap();
        let mut p: lensbench_project::Project = serde_json::from_str(&text).unwrap();
        if p.states.is_empty() {
            let op = lensbench_project::doc_ops::DocOp::AddState {
                state: "A".into(),
                from: None,
                after: None,
            };
            p = lensbench_project::doc_ops::apply(&p, &[op]).unwrap();
        }
        let n = p.states[0].name.clone();
        let d = McDoc::of(&p, None, &gv.sys_own);
        let rows: Vec<Item> = items(&d, true, &[])
            .into_iter()
            .filter(|it| picks::pickable(&d, it) && !matches!(it, Item::Comment(_)))
            .collect();
        let airs = rows
            .iter()
            .filter(|it| match it {
                Item::Air(id) => lensbench_combo::doc_edit::name_air_ops(&p, id).is_none(),
                _ => false,
            })
            .count();
        // BS の例題は分岐した BS・口の先の最後の鏡の空気の行が書けない
        assert!(!bs || airs > 0, "{f}");
        skipped += airs;
        let e = McEdit::WithPicks(n.clone(), rows.clone());
        let Some(Ok((ops, _))) = e.ops(&p, &d, &gv, &view, &none) else {
            panic!("{f}: the edit was refused");
        };
        let q = lensbench_project::doc_ops::apply(&p, &ops).unwrap_or_else(|x| panic!("{f}: {x}"));
        let added = q
            .states
            .iter()
            .find(|s| s.name == format!("{n} 2"))
            .unwrap();
        assert!(
            added.picks.len() + airs >= rows.len() && !added.picks.is_empty(),
            "{f}: {} picks for {} rows",
            added.picks.len(),
            rows.len()
        );
        assert!(added.picks.iter().all(|pk| pk.from == n), "{f}");
    }
    assert!(skipped >= 8, "{skipped}");
}
