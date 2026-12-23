//! マルチコンフィグの表の編集を文書の操作で当てた文書を期待値（[`super::expect`]、前の当て方＝組合せに当てて書き出したのと
//! 同じだった結果から作った）と比べる

use lensbench_gui_model::state_table::*;
use lensbench_project::Project;
use serde_json::{json, Value};

/// 例題の名前（拡張子なし、名前の順）
fn example_names() -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(super::expect::root().join("examples/projects"))
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    names
}

/// 例題 f を開いた文書（開けなければ None）。states なら状態の無い文書に状態を 2 つ足す
fn opened(f: &str, states: bool) -> Option<Project> {
    let dir = super::expect::root().join("examples/projects");
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).ok()?).ok()?;
    let mut p = lensbench_docedit::doc_open::open(&v, &dir).ok()?;
    if states && p.states.is_empty() {
        use lensbench_project::doc_ops::{apply, DocOp};
        let add = |state: &str, from: Option<&str>| DocOp::AddState {
            state: state.into(),
            from: from.map(str::to_string),
            after: None,
        };
        p = apply(
            &p,
            &[add("Config 1", None), add("Config 2", Some("Config 1"))],
        )
        .ok()?;
    }
    Some(p)
}

/// 文書 p の見え方と表の読み口
fn read_of(p: &Project) -> (lensbench_docedit::gui_view::GuiView, McDoc) {
    let v = serde_json::to_value(p).unwrap();
    let gv = (v.pointer("/gui/view").and_then(Value::as_object))
        .map(lensbench_docedit::gui_view::GuiView::from_map)
        .unwrap_or_default();
    let d = McDoc::of(p, gv.state.as_deref(), &gv.sys_own);
    (gv, d)
}

/// 文書 p の要素 id のブロックが面を持つ
fn has_faces(p: &Project, id: &str) -> bool {
    lensbench_project::doc_ops::find_block(&p.blocks, id).is_some_and(|b| b.faces().is_some())
}

/// 表の編集（列の足す・写す・動かす・名前・消す、ON/OFF・後の空気・群の移動のセル）を文書の操作で当てた文書が
/// 期待値と同じ（例題の全部、状態が無い例題は状態を 2 つ足して）
#[test]
fn table_edits_match_the_expected_documents() {
    let none = |_: &Face| None;
    let view = View::default();
    let (mut same, mut skipped, mut faces) = (0, 0, 0);
    let mut ex = super::expect::Expect::new("table_edits");
    for f in example_names() {
        let Some(p) = opened(&f, true) else { continue };
        let (gv, c) = read_of(&p);
        ex.line(format_args!("{f} doc"), super::expect::digest(&p));
        let states = c.states();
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
        for el in c.elems() {
            let id = el.id;
            for st in [None, Some(s0.clone()), Some(s1.clone())] {
                if el.on {
                    let on = !c.on(&id, st.as_deref()).unwrap_or(true);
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
            if has_faces(&p, &id) {
                for i in [0, 1] {
                    let at = Val::Stop(Some((id.clone(), i)));
                    edits.push(McEdit::Set(Item::Stop, Some(s0.clone()), at));
                }
            }
        }
        // 状態の絞りを基本の絞りに戻す・やめる
        if let Some(b) = c.stop(None) {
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
        for el in c.elems() {
            if has_faces(&p, &el.id) {
                edits.push(McEdit::Set(Item::Stop, None, Val::Stop(Some((el.id, 0)))));
            }
        }
        for e in edits {
            let Some(ops) = e.ops(&p, &c, &gv, &view, &none) else {
                ex.line(format_args!("{f} {e:?}"), "skipped");
                skipped += 1;
                continue;
            };
            let y = ops
                .and_then(|(ops, ..)| lensbench_project::doc_ops::apply(&p, &ops))
                .map(|q| serde_json::to_value(q).unwrap());
            ex.line(format_args!("{f} {e:?}"), super::expect::outcome(&y));
            if y.is_ok() {
                same += 1;
                faces += usize::from(matches!(
                    e,
                    McEdit::Set(Item::Face(_), ..) | McEdit::Clear(Item::Face(_), _)
                ));
            }
        }
    }
    eprintln!("same {same} skipped {skipped} faces {faces}");
    assert!(same > 100, "{same} {skipped}");
    ex.check();
}

/// 並びの値（非球面係数）の番号ごとの面のセル: 状態の列で番号 1・2 を変え、1 つずつやめると、ほかの番号が残る間は
/// 状態の並びを残し、全部やめると基本の値に戻る。どの段も文書が期待値と同じ
#[test]
fn asphere_index_cells_match_the_expected_documents() {
    let mut p = opened("P6_states_focus_group", false).unwrap();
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
    let mut ex = super::expect::Expect::new("asphere_cells");
    ex.line("doc", super::expect::digest(&p));
    let edits = [
        McEdit::Set(face(1), Some(n.clone()), Val::Num(1e-5)),
        McEdit::Set(face(2), Some(n.clone()), Val::Num(-2e-7)),
        McEdit::Clear(face(1), n.clone()),
        McEdit::Clear(face(2), n.clone()),
    ];
    for (k, e) in edits.iter().enumerate() {
        let (gv, c) = read_of(&p);
        let Some(Ok((ops, ..))) = e.ops(&p, &c, &gv, &view, &now) else {
            panic!("no ops {e:?}");
        };
        let q = lensbench_project::doc_ops::apply(&p, &ops).unwrap();
        ex.line(format_args!("{e:?}"), super::expect::digest(&q));
        let own = q.states.iter().find(|s| s.name == n).unwrap().set.get("L1");
        let list = own.and_then(|m| m.get("surface_edits"));
        // 番号 1 をやめた後も番号 2 が残り、全部やめると状態の並びは無い
        assert_eq!(list.is_some(), k < 3, "{e:?} {list:?}");
        p = q;
    }
    ex.check();
}

/// 例題を [`PICK_SHARDS`] に分けた 1 つずつ（1 本にまとめると Windows の公開 CI で 40 秒近くかかった）
#[test]
fn pick_and_row_edits_match_the_expected_values_0() {
    pick_and_row_edits(0);
}

#[test]
fn pick_and_row_edits_match_the_expected_values_1() {
    pick_and_row_edits(1);
}

#[test]
fn pick_and_row_edits_match_the_expected_values_2() {
    pick_and_row_edits(2);
}

#[test]
fn pick_and_row_edits_match_the_expected_values_3() {
    pick_and_row_edits(3);
}

/// [`pick_and_row_edits`] で例題を分ける数（名前の順に k 番目を k % PICK_SHARDS の組に）
const PICK_SHARDS: usize = 4;

/// ピックアップを置く・やめる・行を足す・消すを文書の操作で当てた文書が、表の上で期待値と同じ（どの行もどの状態の
/// 値も、状態のピックアップも。期待値は前の当て方＝組合せに当てて書き出した文書と表の上で同じだった結果から作った。
/// 組合せはピックアップの値を状態の値に書いて持つが、文書は状態を当てるときに当てるので、書いた値は比べない）
/// 例題の組 shard の分だけ（期待値は `pick_and_row_edits_{shard}`）
fn pick_and_row_edits(shard: usize) {
    let none = |_: &Face| None;
    let view = View::default();
    let cx = Cx {
        now: &none,
        cache: &view.base_cache,
    };
    let (mut direct, mut other) = (0, 0);
    let mut ex = super::expect::Expect::new(
        [
            "pick_and_row_edits_0",
            "pick_and_row_edits_1",
            "pick_and_row_edits_2",
            "pick_and_row_edits_3",
        ][shard],
    );
    let names = example_names();
    for f in names.iter().skip(shard).step_by(PICK_SHARDS) {
        let f = f.as_str();
        let Some(plain_doc) = opened(f, false) else {
            continue;
        };
        let plain = plain_doc.states.is_empty();
        let Some(p0) = opened(f, true) else { continue };
        let (_, c) = read_of(&p0);
        ex.line(format_args!("{f} doc"), super::expect::digest(&p0));
        let states = c.states();
        let (s0, s1) = (states[0].clone(), states[states.len() - 1].clone());
        let mut rows: Vec<Item> = items(&c, true, &[])
            .into_iter()
            .filter(|it| picks::pickable(&c, it) && !matches!(it, Item::Comment(_)))
            .collect();
        for el in c.elems() {
            if has_faces(&p0, &el.id) {
                rows.push(Item::Face(Face {
                    id: el.id,
                    surf: 0,
                    field: "r".into(),
                    idx: None,
                }));
            }
        }
        let pick = |it: &Item, from: &str, k, o| {
            McEdit::Pick(it.clone(), s1.clone(), Some((picks::Src::conf(from), k, o)))
        };
        let mut seqs: Vec<(String, Vec<McEdit>)> = Vec::new();
        for it in &rows {
            let key = format!("{f} {it:?}");
            let at = seqs.len();
            seqs.push((String::new(), vec![pick(it, &s0, 2.0, 0.25)]));
            seqs.push((
                String::new(),
                vec![
                    pick(it, "", 1.0, 0.5),
                    McEdit::Pick(it.clone(), s1.clone(), None),
                ],
            ));
            seqs.push((
                String::new(),
                vec![
                    pick(it, &s0, 1.0, 0.0),
                    McEdit::RemoveRows(vec![it.clone()]),
                ],
            ));
            seqs.push((String::new(), vec![McEdit::RemoveRows(vec![it.clone()])]));
            // 別の行を元にする（同じ要素の行か系の値の行。空気の行は元の空気にも id を付ける）
            for r in rows.iter().filter(|r| *r != it) {
                if let Some(row) = picks::row_key(&c, it, r).filter(|k| !k.is_empty()) {
                    let src = picks::Src {
                        from: s0.clone(),
                        row,
                    };
                    seqs.push((
                        String::new(),
                        vec![McEdit::Pick(
                            it.clone(),
                            s1.clone(),
                            Some((src, 1.5, 0.125)),
                        )],
                    ));
                }
            }
            seqs.push((String::new(), vec![McEdit::AddRow(it.clone())]));
            for s in &mut seqs[at..] {
                s.0.clone_from(&key);
            }
        }
        // 状態の無い系に行を足すと構成を 2 つ足す
        if plain {
            let q = plain_doc;
            let it = rows.iter().find(|it| matches!(it, Item::Face(_)));
            if let Some(it) = it {
                let e = McEdit::AddRow(it.clone());
                let (gv, d) = read_of(&q);
                let (ops, nv) = e.ops(&q, &d, &gv, &view, &none).unwrap().unwrap();
                let y = lensbench_project::doc_ops::apply(&q, &ops).unwrap();
                ex.line(
                    format_args!("{f} plain {e:?}"),
                    format_args!("{} {:?}", y.states.len(), nv.unwrap().state),
                );
            }
        }
        for (key, seq) in seqs {
            let mut p = p0.clone();
            let mut ok = true;
            for e in &seq {
                let (gv, cd) = read_of(&p);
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
            }
            if !ok {
                ex.part(&key, format_args!("{seq:?}"), "skipped");
                continue;
            }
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
            let none_set = Default::default();
            let dy = McDoc::of(&p, None, &none_set);
            let mut got = format!("{:?}", picks_of(&p));
            for it in items(&dy, true, &[]).iter().chain(&rows) {
                for st in std::iter::once(None).chain(states.iter().map(|n| Some(n.as_str()))) {
                    got.push_str(&format!(" {it:?} {st:?} {:?}", it.shown(&dy, st, &cx)));
                }
            }
            ex.part(&key, format_args!("{seq:?}"), super::expect::digest(&got));
        }
    }
    eprintln!("direct {direct} other {other}");
    assert!(direct > 20, "{direct} {other}");
    ex.check();
}

/// ピックアップつきで構成を足す（WithPicks）は、空気を置けない空気の行（往路を戻る鏡・口の先に要素を持つ BS）を
/// 飛ばして、ほかの行をピックアップにする（前は編集の全体を断っていた。二重通過と BS の例題、文書だけで）
#[test]
fn with_picks_skips_air_rows_that_cannot_be_written() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let none = |_: &Face| None;
    let view = View::default();
    let gv = lensbench_docedit::gui_view::GuiView::default();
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
                Item::Air(id) => lensbench_docedit::doc_edit::name_air_ops(&p, id).is_none(),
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
