//! 状態の表の読み口（[`McDoc`]）の試験

use lensbench_docedit::block_read::BlockRead;
use lensbench_docedit::gui_view::GuiView;
use lensbench_gui_model::state_table::*;
use lensbench_project::{Block, Project};
use serde_json::{json, Value};
use std::collections::HashMap;

/// 並び bs（群・BS の口の先も）で要素 id のすぐ後が空気のブロック（群の最後の要素は群の後）
fn air_follows(bs: &[Block], id: &str) -> bool {
    fn walk(bs: &[Block], id: &str, after: Option<&Block>) -> Option<bool> {
        for (i, b) in bs.iter().enumerate() {
            let next = bs.get(i + 1).or(after.filter(|_| i + 1 == bs.len()));
            if b.id() == id {
                return Some(matches!(next, Some(Block::Air { .. })));
            }
            let found = match b {
                Block::Group { blocks, .. } => walk(blocks, id, next),
                Block::Splitter { spec, .. } => [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                    .into_iter()
                    .find_map(|l| walk(l, id, None)),
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }
    walk(bs, id, None).unwrap_or(false)
}

/// 表の読み口の答えが期待値（[`super::expect`]、前の読み方＝組合せと同じだった答えから作った）と同じ: 例題の
/// 全部（状態が無い例題は 2 つ足す）で、最後の状態の要素の値（ON/OFF・後の空気・構成・偏心と傾き・取り込みの群の
/// 移動）・面の値・絞り・ピックアップを表の編集で書き、ロックを見え方に置いてから、基本と各状態の全部の要素の値を読む
#[test]
fn table_reads_match_the_document() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &none,
        cache: &cache,
    };
    let (mut files, mut vals, mut faces, mut stops, mut rows, mut lists, mut picks) =
        (0, 0, 0, 0, 0, 0, 0);
    let mut ex = super::expect::Expect::new("table_reads");
    for f in names {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Ok(mut p) = lensbench_docedit::doc_open::open(&v, &dir) else {
            continue;
        };
        let added = p.states.is_empty();
        if added {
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
            .unwrap();
        }
        let mut gv = GuiView::default();
        // 表の編集を文書の操作で当てる（当てられなければそのまま）
        let edit = |p: &mut Project, gv: &mut GuiView, e: McEdit| {
            let d = McDoc::of(p, gv.state.as_deref(), &gv.sys_own);
            let view = lensbench_gui_model::state_table::View::default();
            if let Some(Ok((ops, v))) = e.ops(p, &d, gv, &view, &none) {
                if let Ok(q) = lensbench_project::doc_ops::apply(p, &ops) {
                    *p = q;
                    if let Some(v) = v {
                        *gv = v;
                    }
                }
            }
        };
        let states: Vec<String> = p.states.iter().map(|s| s.name.clone()).collect();
        let last = states.last().cloned();
        // 空気のブロックが無い要素（往路を戻る鏡など）と分岐のある BS の後の空気は書かない
        let no_air = |p: &Project, _: &McDoc, id: &str| {
            !air_follows(&p.blocks, id)
                || matches!(
                    lensbench_project::doc_ops::find_block(&p.blocks, id),
                    Some(Block::Splitter { spec, .. }) if !spec.ports.is_empty()
                )
        };
        let d0 = McDoc::of(&p, None, &gv.sys_own);
        for it in items(&d0, true, &[]) {
            let v = match &it {
                Item::On(_) => Val::Bool(false),
                Item::Air(id) if no_air(&p, &d0, id) => continue,
                Item::Air(_) => Val::Num(6.25),
                Item::Config(_) => Val::Int(2),
                Item::Place(_, k) => Val::Num(0.1 * (*k + 1) as f64),
                Item::ZShift(_, _) => Val::Num(0.3),
                Item::Shift(_) => Val::Num(0.3),
                Item::Sys(SysQ::ObjDist) => Val::Num(777.0),
                _ => continue,
            };
            edit(&mut p, &mut gv, McEdit::Set(it, last.clone(), v));
        }
        // 面の値: 面の並びを持つ最初の要素の面 0 の曲率半径
        let face = d0.elems().into_iter().map(|e| e.id).find(|id| {
            lensbench_project::doc_ops::find_block(&p.blocks, id)
                .is_some_and(|b| b.elem_kind() == lensbench_docedit::elem::ElemKind::Lens)
        });
        if let Some(id) = &face {
            let it = Item::Face(Face {
                id: id.clone(),
                surf: 0,
                field: "r".into(),
                idx: None,
            });
            edit(
                &mut p,
                &mut gv,
                McEdit::Set(it, last.clone(), Val::Num(55.0)),
            );
            // 絞りもその要素の面 1 に
            let stop = Val::Stop(Some((id.clone(), 1)));
            edit(&mut p, &mut gv, McEdit::Set(Item::Stop, last.clone(), stop));
        }
        // ピックアップ（行が出る）: 系の値と、空気のある最後の要素の後の空気
        let d1 = McDoc::of(&p, None, &gv.sys_own);
        let picked: Vec<Item> = std::iter::once(Item::Sys(SysQ::Wave(0)))
            .chain(
                d1.elems()
                    .into_iter()
                    .rev()
                    .find(|e| !no_air(&p, &d1, &e.id))
                    .map(|e| Item::Air(e.id)),
            )
            .collect();
        if let Some(n) = &last {
            // 表の行の順に（整数の欄＝主の波長も整数のまま写る）
            let src = picks::Src::conf("");
            let mut all: Vec<(Item, f64)> = picked.iter().map(|it| (it.clone(), 0.5)).collect();
            all.insert(1, (Item::Sys(SysQ::Primary), 0.0));
            for (it, o) in all {
                let e = McEdit::Pick(it, n.clone(), Some((src.clone(), 1.0, o)));
                edit(&mut p, &mut gv, e);
                picks += 1;
            }
        }
        // 見え方: 足した状態は最後の状態を今の状態に。ロックは最初の要素の中身と位置、2 つ目の要素の中身だけ
        if added {
            gv.state.clone_from(&last);
        }
        for (k, e) in d1.elems().into_iter().take(2).enumerate() {
            gv.set_lock(&e.id, true, k == 0);
        }
        let d = McDoc::of(&p, gv.state.as_deref(), &gv.sys_own).with_view(&gv);
        ex.line(
            format_args!("{f} doc"),
            format_args!(
                "{} {}",
                super::expect::digest_sorted(&p),
                super::expect::digest(&gv)
            ),
        );
        let mut got = format!("{:?}", d.elems());
        let sts: Vec<Option<&str>> = std::iter::once(None)
            .chain(states.iter().map(|s| Some(s.as_str())))
            .collect();
        for e in d.elems() {
            let id = e.id;
            for st in &sts {
                got.push_str(&format!(
                    "|{id} {st:?} {:?} {:?} {} {} {:?} {:?} {:?} {:?}",
                    d.on(&id, *st),
                    d.air(&id, *st),
                    d.locked(&id),
                    d.fixed(&id),
                    d.air_id(&id),
                    d.config(&id, *st),
                    (0..5).map(|k| d.place(&id, *st, k)).collect::<Vec<_>>(),
                    (0..4).map(|g| d.zshift(&id, g, *st)).collect::<Vec<_>>(),
                ));
                vals += 1;
            }
        }
        for st in &sts {
            stops += d.stop(*st).is_some() as usize;
            got.push_str(&format!(
                "|{st:?} {:?} {:?} {:?} {:?} {:?}",
                d.sys_at(*st),
                d.stop(*st),
                d.path_at(*st),
                st.map(|n| d.has_more(n)),
                d.groups()
                    .iter()
                    .map(|g| d.group_shift(g, *st))
                    .collect::<Vec<_>>(),
            ));
        }
        // 表の行の並び（状態が変えた行だけと全部）
        for all in [false, true] {
            let rows = items(&d, all, &[]);
            got.push_str(&format!("|{all} {rows:?}"));
            assert!(picked.iter().all(|it| rows.contains(it)), "picked {f}");
            lists += 1;
        }
        // 表の行の値・名前・状態が変えているか（表が読む口）
        for it in items(&d, true, &[]) {
            got.push_str(&format!(
                "|{it:?} {:?} {} {:?}",
                it.label(&d),
                it.locked(&d),
                it.range_key(&d)
            ));
            for st in &sts {
                got.push_str(&format!(" {:?}", it.get(&d, *st, &cx)));
            }
            for n in &states {
                got.push_str(&format!(" {}", d.own(&it, n)));
                rows += 1;
            }
        }
        for it in items(&d, true, &[]) {
            if let Item::Face(fc) = &it {
                for n in &states {
                    let x = d.face(&fc.id, n, fc.surf, &fc.field);
                    got.push_str(&format!(" {x:?}"));
                    faces += x.is_some() as usize;
                }
            }
        }
        ex.line(format_args!("{f} reads"), super::expect::digest(&got));
        files += 1;
    }
    ex.check();
    assert!(
        files >= 25
            && vals >= 230
            && faces >= 5
            && stops >= 20
            && rows >= 1000
            && lists >= 50
            && picks >= 45,
        "{files} {vals} {faces} {stops} {rows} {lists} {picks}"
    );
}

/// 要素の後ろに空気を 2 つ並べた所は、2 つ目も間隔環の置き先に出る（要素の後の空気の口は最初の空気だけを読む）
#[test]
fn second_air_after_an_element_takes_a_spacer() {
    let v = serde_json::json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 10},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "stop", "semi": 5},
            {"type": "air", "t": 2},
            {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7"}, {"radius": -50}]}},
            {"type": "air", "id": "a1", "t": 2},
            {"type": "air", "id": "a2", "t": 3},
            {"type": "lens", "id": "L2", "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7"}, {"radius": -50}]}},
            {"type": "air", "t": 40}
        ]
    });
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass");
    let p = lensbench_docedit::doc_open::open(&v, &dir).unwrap();
    let md = McDoc::of(&p, None, &Default::default());
    assert_eq!(md.spacer_airs(), ["a1", "a2"]);
    assert!(!md.air_ids().iter().any(|a| a == "a2"));
}

/// 状態の面の上書きの並びは基本の並びから始まるので、基本と同じ値（ここでは半径の上書きと一緒に写った基本の
/// 有効半径）は状態が変えた値でなく、表の行に出ない（前は出ていた）
#[test]
fn state_faces_equal_to_the_base_are_not_rows() {
    let p: Project = serde_json::from_value(serde_json::json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 10},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7"}, {"radius": -50}]},
             "surface_edits": [{"surface": 0, "set": {"semi": 5.2}}]},
            {"type": "air", "t": 40}
        ],
        "states": [
            {"name": "A"},
            {"name": "B", "set": {"L1": {"surface_edits": [
                {"surface": 0, "set": {"semi": 5.2}},
                {"surface": 0, "set": {"radius": 60}}
            ]}}}
        ]
    }))
    .unwrap();
    let md = McDoc::of(&p, None, &Default::default());
    assert_eq!(md.surf_edits("L1"), [(0, "r".to_string(), json!(60.0))]);
    let faces: Vec<String> = face_items(&md, "L1").into_iter().map(|f| f.field).collect();
    assert_eq!(faces, ["r"]);
}

/// 要素の後の空気（空気のブロックが後に無い要素・群の最後の要素は群の後の空気も。往路を戻る鏡・つなぎは除く）の
/// 表の編集が文書の操作で当たる: 例題の全部の要素で、基本と最後の状態の値を変えると、文書の読み口がその値を読み、状態が当たる
#[test]
fn air_edits_go_through_document_ops() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let view = View::default();
    let none = |_: &Face| None;
    let (mut n, mut bare) = (0, 0);
    for f in names {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Ok(mut t) = lensbench_docedit::doc_open::open(&v, &dir) else {
            continue;
        };
        if t.states.is_empty() {
            let op = lensbench_project::doc_ops::DocOp::AddState {
                state: "Config 1".into(),
                from: None,
                after: None,
            };
            t = lensbench_project::doc_ops::apply(&t, &[op]).unwrap();
        }
        let st = t.states.last().unwrap().name.clone();
        let gv = lensbench_docedit::gui_view::GuiView::default();
        let c = McDoc::of(&t, None, &gv.sys_own);
        for el in c.elems() {
            let id = el.id;
            // 往路を戻る鏡・口へのつなぎ・分岐した BS の後には空気を置けない
            let b = lensbench_project::doc_ops::find_block(&t.blocks, &id).unwrap();
            let skip = match b {
                Block::Mirror { back, .. } => *back,
                Block::Join { .. } => true,
                Block::Splitter { spec, .. } => !spec.ports.is_empty(),
                _ => false,
            };
            if skip {
                continue;
            }
            for (s, x) in [(None, 3.5), (Some(st.clone()), 6.25)] {
                let e = McEdit::Set(Item::Air(id.clone()), s.clone(), Val::Num(x));
                let at = format!("{f} {id} {s:?}");
                let Some(Ok((ops, ..))) = e.ops(&t, &c, &gv, &view, &none) else {
                    panic!("no ops {at}");
                };
                let q = lensbench_project::doc_ops::apply(&t, &ops).unwrap();
                q.with_state(&st).unwrap_or_else(|e| panic!("{at}: {e:?}"));
                let d = McDoc::of(&q, None, &gv.sys_own);
                assert_eq!(d.air(&id, s.as_deref()), Some(x), "{at}");
                n += 1;
                bare += !air_follows(&t.blocks, &id) as usize;
            }
        }
    }
    assert!(n >= 100 && bare >= 2, "{n} {bare}");
}
