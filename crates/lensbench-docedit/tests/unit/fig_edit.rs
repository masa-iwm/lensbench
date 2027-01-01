//! `lensbench_docedit::fig_edit` の試験: 図・キーの編集の操作の結果の文書が期待値（`tests/data/expect/fig_ops.txt`。
//! 組合せに当てた前の当て方と同じだったもの）と同じ（例題と BS の照合の系の全部）

use super::expect::{chain, docs, outcome, pick, Expect};
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::{Block, ElemKind};
use lensbench_docedit::fig_edit::{drag_from_doc, fig_ops, fig_ops_of, FigEdit};
use lensbench_project::doc_ops::apply;
use lensbench_project::turn_edits::Coefs;
use lensbench_project::Project;

/// 例題と BS の照合の系の、経路の全部の要素・全部の状態で、図・キーの編集の操作の結果が期待値と同じ
#[test]
fn fig_ops_give_the_expected_documents() {
    let mut ex = Expect::new("fig_ops");
    let mut drags = 0;
    for (f, p) in docs(
        &["examples/projects", "tests/splitter"],
        &["crates/lensbench-docedit/tests/data/bs_in_group.json"],
    ) {
        let states: Vec<Option<String>> = std::iter::once(None)
            .chain(p.state_names().into_iter().map(|n| Some(n.to_string())))
            .collect();
        for st in &states {
            let st = st.as_deref();
            // 行の番号は状態を当てない文書の行（fig_ops・drag_from_doc が読む番号）
            let rows = lensbench_project::rows::rows(&p);
            let lead_t = match (lensbench_project::rows::lead_stop(&p), p.blocks.get(1)) {
                (true, Some(lensbench_project::Block::Air { t, .. })) => *t,
                _ => 0.0,
            };
            let mut edits = vec![FigEdit::Gap {
                k: None,
                t: lead_t + 0.75,
            }];
            for (k, r) in rows.iter().enumerate() {
                let pk = pick(&r.block);
                // 後の間隔は fig_ops が当てる所の今の値（後ろに空気のブロックが無い要素も）
                if let Some(v) = drag_from_doc(&p, st, k, 1).unwrap().0 .1 {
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
                // ドラッグは押したときの値（窓が文書から読む値）から置き直す
                let (from, _) = drag_from_doc(&p, st, k, 1).unwrap();
                edits.push(FigEdit::Drag { k, from, d: 0.4 });
                edits.push(FigEdit::Drag { k, from, d: -50.0 });
                for vert in [0, 1] {
                    let (_, dec) = drag_from_doc(&p, st, k, vert).unwrap();
                    drags += 1;
                    edits.push(FigEdit::Decenter {
                        k,
                        vert,
                        from: dec,
                        d: 0.25,
                    });
                }
                if pk.can_reverse() {
                    edits.push(FigEdit::Reverse {
                        k,
                        // 中身をファイルから読む玉の面の数（画面は見ている系から渡す）
                        faces: Some(vec![(Coefs::Power, Vec::new()); 2]),
                    });
                }
                if pk.kind() == ElemKind::Splitter {
                    edits.push(FigEdit::Flip(k));
                }
            }
            // 差し込む: 全部の位置（最後の後も）に、間を分ける・分けない
            for at in 0..=rows.len() {
                for (kind, split) in [(ElemKind::Lens, true), (ElemKind::Mirror, false)] {
                    edits.push(FigEdit::Insert {
                        at,
                        pick: Box::new(Block::new(kind)),
                        air: 7.5,
                        split,
                        lock: false,
                    });
                }
            }
            edits.push(FigEdit::MakeStop);
            for (i, e) in edits.iter().enumerate() {
                // どの形も文書の操作にできる
                let ops = fig_ops(&p, st, e).unwrap_or_else(|| panic!("{f} {st:?} {e:?}"));
                let r = ops.and_then(|ops| apply(&p, &ops));
                ex.line(format!("{f} {st:?} {i}"), outcome(&r));
            }
        }
    }
    assert!(ex.len() > 1000 && drags > 100, "{} {drags}", ex.len());
    ex.check();
}

/// 検出器だけの系（P27 の要素を全部外したもの）
fn detector_only() -> Project {
    let (_, mut p) = docs(&["examples/projects"], &[])
        .into_iter()
        .find(|(f, _)| f == "P27_power_budget")
        .unwrap();
    while let Some((id, _)) = chain(&p).into_iter().next() {
        let ops = lensbench_docedit::doc_edit::remove_elem_ops(&p, &id)
            .unwrap()
            .unwrap();
        p = apply(&p, &ops).unwrap();
    }
    p
}

/// 要素の無い系（検出器だけ）に足すと、検出器の前に入る。空の系の「+ Add a surface」（平面 1 枚の面の並びを後の
/// 空気 0 で差し込む）も。結果は期待値と同じ
#[test]
fn insert_into_an_empty_system_goes_before_the_detector() {
    let p = detector_only();
    assert!(matches!(
        p.blocks.last(),
        Some(lensbench_project::Block::Detector(_))
    ));
    let mut ex = Expect::new("fig_ops_empty");
    ex.line("empty", super::expect::digest(&p));
    for (kind, air, split) in [
        (ElemKind::Lens, 7.5, true),
        (ElemKind::Surfaces, 0.0, false),
    ] {
        let insert = |at| FigEdit::Insert {
            at,
            pick: Box::new(Block::new(kind)),
            air,
            split,
            lock: false,
        };
        let q = apply(&p, &fig_ops(&p, None, &insert(0)).unwrap().unwrap()).unwrap();
        assert!(matches!(
            q.blocks.last(),
            Some(lensbench_project::Block::Detector(_))
        ));
        ex.line(format!("{kind:?}"), outcome(&Ok(q)));
        // カタログのカメラを先に置いた文書のように、検出器に id が無くても、要素の後ろへ足しても同じ
        let mut p = p.clone();
        p.blocks.last_mut().unwrap().id_mut().clear();
        for at in [0, 1] {
            p = apply(&p, &fig_ops(&p, None, &insert(at)).unwrap().unwrap()).unwrap();
            assert!(matches!(
                p.blocks.last(),
                Some(lensbench_project::Block::Detector(d)) if d.id.is_empty()
            ));
        }
        let same = |b: &&Block| b.kind() == kind;
        assert_eq!(p.blocks.iter().filter(same).count(), 2, "{:?}", p.blocks);
    }
    ex.check();
}

/// 絞りを足すと、前からの絞り（前の絞り・面の絞り・絞りの要素）は外れて 1 つになり、半径は前の絞りのまま。足した絞りを
/// 外すと前の絞りに戻る
#[test]
fn an_added_stop_takes_the_place_of_the_old_one() {
    let put = |p: &Project, kind, at| {
        let e = FigEdit::Insert {
            at,
            pick: Box::new(Block::new(kind)),
            air: 2.0,
            split: true,
            lock: false,
        };
        apply(p, &fig_ops(p, None, &e).unwrap().unwrap()).unwrap()
    };
    let stops = |p: &Project| -> Vec<(String, f64)> {
        let of = |b: &Block| match b {
            Block::Stop { id, semi, .. } => Some((id.clone(), *semi)),
            _ => None,
        };
        p.blocks.iter().filter_map(of).collect()
    };
    let mut p = lensbench_docedit::doc_open::empty();
    if let Some(Block::Stop { semi, .. }) = p.blocks.first_mut() {
        *semi = 4.0;
    }
    let p = put(&p, ElemKind::Aperture, 0);
    for at in [0, 1] {
        let q = put(&p, ElemKind::Stop, at);
        assert_eq!(stops(&q), [("STO1".to_string(), 4.0)], "{at}");
        let kinds: Vec<_> = chain(&q).iter().map(|(_, b)| b.kind()).collect();
        assert_eq!(kinds[at], ElemKind::Stop);
        // 絞りの要素のある並びへもう 1 つ足すと、そこへ移る
        let r = put(&q, ElemKind::Stop, 1 - at);
        assert_eq!(stops(&r).len(), 1, "{:?}", r.blocks);
        // 消すと前の絞りに戻る
        let ops = lensbench_docedit::doc_edit::remove_elem_ops(&q, "STO1");
        let r = apply(&q, &ops.unwrap().unwrap()).unwrap();
        assert_eq!(stops(&r), [(String::new(), 2.5)]);
    }
    // 面の絞り
    let q = put(&p, ElemKind::Lens, 1);
    let id = chain(&q)[1].0.clone();
    let ops = lensbench_docedit::doc_edit::stop_ops(&q, Some((&id, 0))).unwrap();
    let q = put(&apply(&q, &ops).unwrap(), ElemKind::Stop, 2);
    assert_eq!(stops(&q).len(), 1);
    let on = |b: &Block| b.faces().is_some_and(|f| f.stop.is_some());
    assert!(!q.blocks.iter().any(on), "{:?}", q.blocks);
}

/// 絞りを p の要素 at の前に足した文書（view は見ている状態か光束）。足せない所は理由
fn with_stop(p: &Project, view: Option<&str>, at: usize) -> Result<Project, String> {
    let (state, beam) = match view {
        Some(n) if p.beam(n).is_some() => (p.beam(n).unwrap().state.as_deref(), view),
        n => (n, None),
    };
    let e = FigEdit::Insert {
        at,
        pick: Box::new(Block::new(ElemKind::Stop)),
        air: 2.0,
        split: true,
        lock: false,
    };
    let on = lensbench_docedit::beam_doc::on_path(p, state, beam);
    apply(p, &fig_ops_of(p, &on, state, &e).unwrap()?)
}

/// 文書を見る所（基本・状態・光束）
fn views(p: &Project) -> Vec<Option<&str>> {
    let names = p.states.iter().map(|s| s.name.as_str());
    let beams = p.beams.iter().map(|b| b.name.as_str());
    let named = names.chain(beams).map(Some);
    std::iter::once(None).chain(named).collect()
}

/// 見本と BS の照合の系の全部の位置に、全部の状態・光束を見ながら絞りを足しても、足す前に組めた光路は、どれも絞り 1 個の
/// ままか、足す前に断る（直す前は、見ていない光路の絞りが 0 個か 2 個になった）
#[test]
fn an_added_stop_keeps_one_stop_on_every_light_path() {
    let root = super::expect::root();
    let glass = [root.join("tests/glass")];
    let env = lensbench_project::Env::in_dir(&root.join("examples/projects"), &glass, None);
    // 名前のある光路（基本・状態・光束）と、とれる経路の全部のうち、絞りの数の誤りがあるもの
    let bad = |p: &Project| -> Vec<String> {
        let mut out = Vec::new();
        let mut see = |name: String, q: &Project| {
            let e = lensbench_project::expand(q, &env, &Default::default()).err();
            if e.is_some_and(|e| e.to_string().contains("stops (exactly")) {
                out.push(name);
            }
        };
        for v in views(p) {
            match v {
                Some(n) => see(n.to_string(), &p.with_state(n).unwrap()),
                None => see("base".into(), p),
            }
        }
        for path in lensbench_project::rows::light_paths(p) {
            let mut q = p.clone();
            q.path = Some(path.clone());
            see(path, &q);
        }
        out
    };
    let (mut put, mut refused, mut loose) = (0, 0, Vec::new());
    for (f, p) in docs(
        &["examples/projects", "tests/splitter"],
        &["crates/lensbench-docedit/tests/data/bs_in_group.json"],
    ) {
        let was = bad(&p);
        for v in views(&p) {
            let (st, bm) = match v {
                Some(n) if p.beam(n).is_some() => (None, v),
                n => (n, None),
            };
            let on = lensbench_docedit::beam_doc::on_path(&p, st, bm).into_owned();
            for at in 0..=lensbench_project::rows::rows(&on).len() {
                match with_stop(&p, v, at) {
                    Err(e) => {
                        assert!(e.contains("without a stop"), "{f} {v:?} {at}: {e}");
                        refused += 1;
                    }
                    Ok(q) => {
                        put += 1;
                        let new: Vec<_> =
                            (bad(&q).into_iter()).filter(|x| !was.contains(x)).collect();
                        if !new.is_empty() {
                            loose.push(format!("{f} {v:?} {at}: {new:?}"));
                        }
                    }
                }
            }
        }
    }
    assert!(put > 100 && refused > 20, "{put} {refused}");
    // 合流の BS の後に足すと、光束の腕は 2 本とも足した絞りを通る。文書のどの光路でもなく、何も置いていない口へ抜ける経路
    // （TR・RT）は数えない
    let after = |f: &str, at: usize| {
        [None, Some("arm T")].map(|v| format!("{f} {v:?} {at}: {:?}", ["TR", "RT"]))
    };
    let unused = [
        after("P20_mach_zehnder", 3),
        after("P21_dispersion_balance", 4),
    ]
    .concat();
    assert_eq!(loose, unused);
}

/// 腕ごとに絞りのある干渉計（P26）では、片方の腕に足すとその腕の絞りだけが、共通部に足すと両方の腕の絞りが入れ替わる。
/// 絞りが共通部にある干渉計（P16・P20・P21）の片方の腕には、もう片方の腕の名前を出して断り、共通部には足せる
#[test]
fn a_stop_in_one_arm_leaves_the_other_arm_alone() {
    let of = |f: &str| {
        let (_, p) = (docs(&["examples/projects"], &[]).into_iter())
            .find(|(n, _)| n.starts_with(f))
            .unwrap();
        p
    };
    let stops = |p: &Project| -> Vec<String> {
        let ids = |v: Option<&str>| {
            let q = v.map_or_else(|| p.clone(), |n| p.with_state(n).unwrap());
            let rows = lensbench_project::rows::light_rows(&q);
            let stop = |r: &&lensbench_project::rows::Row| matches!(r.block, Block::Stop { .. });
            let ids: Vec<String> = rows.iter().filter(stop).map(|r| r.id.clone()).collect();
            ids.join(",")
        };
        views(p).into_iter().map(ids).collect()
    };
    let p = of("P26");
    let (test, reference) = (Some("test arm"), Some("reference arm"));
    assert_eq!(stops(&p), ["STOP_TEST", "STOP_TEST", "STOP_REF"]);
    let q = with_stop(&p, test, 2).unwrap();
    assert_eq!(stops(&q), ["STO1", "STO1", "STOP_REF"]);
    let q = with_stop(&p, reference, 2).unwrap();
    assert_eq!(stops(&q), ["STOP_TEST", "STOP_TEST", "STO1"]);
    for v in [None, test, reference] {
        let q = with_stop(&p, v, 0).unwrap();
        assert_eq!(stops(&q), ["STO1"; 3], "{v:?}");
    }
    for (f, a, b) in [
        ("P16", "test arm", "reference arm"),
        ("P20", "arm T", "arm R"),
        ("P21", "arm T", "arm R"),
    ] {
        let p = of(f);
        for (v, other) in [(a, b), (b, a)] {
            let e = with_stop(&p, Some(v), 1).unwrap_err();
            // 基本の経路は 1 本目の腕
            let name = if other == a { "Base" } else { other };
            assert!(
                e.contains(&format!("light path {name} without")),
                "{f}: {e}"
            );
            let q = with_stop(&p, Some(v), 0).unwrap();
            assert_eq!(stops(&q), vec!["STO1"; views(&p).len()], "{f} {v}");
        }
        // 経路に書いていない腕も、要素があれば数える
        let mut p = p;
        p.states.clear();
        p.beams.clear();
        let e = with_stop(&p, None, 1).unwrap_err();
        assert!(e.contains("without a stop"), "{f}: {e}");
    }
}

/// カタログの品の id は型番から付け、id に使えない `/`・`:` は `-` に、前後の空白は外す（足した文書が読める）
#[test]
fn catalog_ids_avoid_bad_characters() {
    let p = lensbench_docedit::doc_open::empty();
    let id = |part: &str| lensbench_docedit::fig_edit::new_id(&p, &Block::new_catalog("V", part));
    assert_eq!(id("AC254-050-A"), "AC254-050-A");
    assert_eq!(id(" LA1/2:B "), "LA1-2-B");
    // 数字だけの型番は面の番号と紛れてレンズ・群の名前にできない
    assert_eq!(id("32917"), "P32917");
    assert_eq!(id("  "), ElemKind::Catalog.prefix().to_string() + "1");
}

/// 見本の全部の要素を複製しても、系を作れない設定（絞りが 2 つなど）は増えない。絞りだけの要素は複製しない
#[test]
fn duplicates_do_not_add_settings_problems() {
    use lensbench_docedit::doc_view::DocView;
    use lensbench_docedit::fig_edit::duplicate_edits;
    use lensbench_docedit::sys_doc::SysDoc;
    use lensbench_docedit::sys_parts::SysParts as _;
    let problems = |p: &Project| SysDoc::new(p, None, &Default::default()).settings_problems();
    let root = super::expect::root();
    let glass = [root.join("tests/glass")];
    let env = lensbench_project::Env::in_dir(&root.join("examples/projects"), &glass, None);
    let (mut copied, mut stops, mut expanded) = (0, 0, 0);
    for (f, p) in docs(&["examples/projects"], &[]) {
        let v = DocView::build(&p, None, &Default::default());
        for (k, r) in v.rows.iter().enumerate() {
            let Some((edits, _)) = duplicate_edits(&p, &v, k) else {
                continue;
            };
            assert_ne!(pick(&r.block).kind(), ElemKind::Stop, "{f}: {}", r.id);
            stops += usize::from(pick(&r.block).is_stop());
            let mut q = p.clone();
            for e in &edits {
                q = apply(&q, &fig_ops(&q, None, e).unwrap().unwrap()).unwrap();
            }
            assert_eq!(problems(&q), problems(&p), "{f}: {}", r.id);
            // 展開しても、絞りが 2 つ・id が重なる、の誤りにならない（カタログの品は引かないので展開できない）
            let e = lensbench_project::expand(&q, &env, &Default::default()).err();
            let e = e.map(|e| e.to_string()).unwrap_or_default();
            assert!(
                !e.contains("stops") && !e.contains("twice"),
                "{f}: {}: {e}",
                r.id
            );
            expanded += usize::from(e.is_empty());
            copied += 1;
        }
    }
    assert!(
        copied > 40 && stops >= 3 && expanded >= 20,
        "{copied} {stops} {expanded}"
    );
}

/// 有限の物体までの寸法は、書く先が物体距離（先頭の空気はそのまま）。状態が自分の系の値を持つか使うと選んでいればその状態へ、
/// 無ければ基本へ。無限遠の物体では何もしない
#[test]
fn the_object_dimension_writes_the_object_distance() {
    use lensbench_docedit::doc_view::DocView;
    use lensbench_docedit::gui_view::GuiView;
    use lensbench_docedit::selection::{FRONT_GAP, OBJECT_GAP};
    let v = serde_json::json!({
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 5.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0]]}, "object_distance": 95.0,
        "blocks": [{"type": "air", "t": 5.0}, {"type": "stop", "id": "S", "semi": 2.0}, {"type": "air", "t": 9.0}],
        "states": [{"name": "near", "system": {"object_distance": 20.0}}, {"name": "same"}],
    });
    let p = lensbench_docedit::doc_open::open(&v, "/".as_ref()).unwrap();
    // 基本・near・same の物体距離
    let to = |state: Option<&str>, own: bool, t: f64| {
        let mut view = GuiView {
            state: state.map(str::to_string),
            ..GuiView::default()
        };
        if own {
            view.sys_own.extend(state.map(str::to_string));
        }
        let ops = fig_ops(
            &p,
            state,
            &FigEdit::gap(&view, &DocView::build(&p, state, &view), OBJECT_GAP, t),
        );
        let q = apply(&p, &ops.unwrap().unwrap()).unwrap();
        assert_eq!(q.blocks.len(), p.blocks.len());
        let of = |n: &str| q.with_state(n).unwrap().object_distance.unwrap();
        [q.object_distance.unwrap(), of("near"), of("same")]
    };
    assert_eq!(to(None, false, 45.0), [40.0, 20.0, 40.0]);
    assert_eq!(to(Some("near"), false, 45.0), [95.0, 40.0, 95.0]);
    assert_eq!(to(Some("same"), false, 45.0), [40.0, 20.0, 40.0]);
    assert_eq!(to(Some("same"), true, 45.0), [95.0, 20.0, 40.0]);
    // 虚物体
    assert_eq!(to(None, false, -45.0), [-50.0, 20.0, -50.0]);

    let mut far = p.clone();
    far.object_distance = None;
    let rows = DocView::build(&far, None, &GuiView::default());
    let e = FigEdit::gap(&GuiView::default(), &rows, OBJECT_GAP, 45.0);
    assert!(fig_ops(&far, None, &e).is_none());
    assert_eq!(
        FigEdit::gap(&GuiView::default(), &rows, FRONT_GAP, 1.0),
        FigEdit::Span {
            k: None,
            t: 1.0,
            inside: 0.0
        }
    );
}

/// 図の寸法は面の間の長さなので、群の移動の分は残して空気を変える（状態の移動でも）。空気が負になる長さは理由を出して断る
#[test]
fn a_dimension_next_to_a_shifted_group_moves_the_air() {
    use lensbench_docedit::doc_view::DocView;
    use lensbench_docedit::gui_view::GuiView;
    use lensbench_docedit::selection::FRONT_GAP;
    let lens = |id: &str| {
        serde_json::json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 50.0, "t": 4.0, "medium": "N-BK7"}, {"radius": -50.0}]}})
    };
    let air = |t: f64| serde_json::json!({"type": "air", "t": t});
    let open = |head: Vec<serde_json::Value>, inner: Vec<serde_json::Value>| {
        let group = serde_json::json!({"type": "group", "id": "G", "shift": 2.0, "blocks": inner});
        let mut blocks = vec![serde_json::json!({"type": "stop", "semi": 2.0})];
        blocks.extend(head);
        blocks.extend([group, air(9.0), lens("L2"), air(30.0)]);
        let v = serde_json::json!({
            "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4.0},
            "fields": {"type": "angle", "points": [[0.0, 0.0]]}, "blocks": blocks,
            "states": [{"name": "far", "set": {"G": {"shift": 5.0}}}],
        });
        lensbench_docedit::doc_open::open(&v, "/".as_ref()).unwrap()
    };
    let view = |st: Option<&str>| GuiView {
        state: st.map(str::to_string),
        ..GuiView::default()
    };
    let gaps = |p: &Project, st: Option<&str>| {
        let dv = DocView::build(p, st, &view(st));
        [FRONT_GAP, 0, 1].map(|g| dv.gap(g).unwrap())
    };
    let set = |p: &Project, st: Option<&str>, g: usize, t: f64| {
        let ops = fig_ops(
            p,
            st,
            &FigEdit::gap(&view(st), &DocView::build(p, st, &view(st)), g, t),
        )
        .unwrap()?;
        apply(p, &ops)
    };
    let p = open(vec![air(6.0)], vec![lens("L1")]);
    assert_eq!(gaps(&p, None), [8.0, 7.0, 30.0]);
    assert_eq!(gaps(&p, Some("far")), [11.0, 4.0, 30.0]);
    let q = set(&p, None, FRONT_GAP, 10.0).unwrap();
    assert_eq!(gaps(&q, None), [10.0, 7.0, 30.0]);
    let q = set(&p, None, 0, 1.0).unwrap();
    assert_eq!(gaps(&q, None), [8.0, 1.0, 30.0]);
    // 状態の寸法はその状態の空気へ
    let q = set(&p, Some("far"), 0, 6.5).unwrap();
    assert_eq!(gaps(&q, Some("far")), [11.0, 6.5, 30.0]);
    assert_eq!(gaps(&q, None), [8.0, 7.0, 30.0]);
    // 群の移動（2 mm）より短い寸法は、空気が負になる
    let q = set(&p, None, FRONT_GAP, 1.0).unwrap();
    assert_eq!(gaps(&q, None), [1.0, 7.0, 30.0]);
    // 絞りの後に空気が無い群・群の中に頭の空気がある群
    for inner in [vec![lens("L1")], vec![air(1.0), lens("L1")]] {
        let p = open(Vec::new(), inner);
        let q = set(&p, None, FRONT_GAP, 9.0).unwrap();
        assert_eq!(gaps(&q, None), [9.0, 7.0, 30.0]);
    }
}
