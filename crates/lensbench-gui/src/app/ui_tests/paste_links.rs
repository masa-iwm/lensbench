//! レンズデータの表の、ソルブ・ピックアップつきのコピーと貼り付け（実際のエンジンで）

use super::*;
use lens_data::{Act, Col, Paste};

fn open(f: &str) -> Harness<'static, App> {
    let r = root();
    let mut h = harness_quiet(Args {
        open: Some(r.join(f)),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    h
}

fn table(h: &Harness<'static, App>) -> String {
    let rows = &h.state().c.d.sys.ld_rows;
    let all: Vec<usize> = (0..rows.len()).collect();
    lens_data::copy_text(rows, &all, &Col::all(8), true).0
}

/// 表に貼る（頼んだ操作の数を返す）。誤りが出たら落とす
fn paste(h: &mut Harness<'static, App>, text: &str) -> usize {
    let acts = {
        let c = &mut h.state_mut().c;
        c.with_ld_ctx(|_, _, ctx| {
            let all: Vec<usize> = (0..ctx.rows.len()).collect();
            let cols = Col::all(8);
            let p = Paste {
                rows: ctx.rows,
                targets: &all,
                ranged: false,
                folded: &|_| false,
                cols: &cols,
                all_cols: &cols,
                ci: 0,
                ro: &|j, col| (ctx.read_only)(j, col),
                clip: None,
                derived: ctx.derived,
                bare: ctx.bare,
            };
            p.acts(text)
        })
    };
    let n = acts.len();
    let fails = h.state().c.fails;
    for a in acts {
        h.state_mut().c.on_ld(a);
    }
    settle(h);
    let s = h.state().test_state();
    assert_eq!(h.state().c.fails, fails, "{text}\n{s}");
    assert!(h.state().c.d.sys.paste.is_none());
    n
}

fn head(cols: &[Col]) -> String {
    let name = |c: &Col| trf("{} solve", &[&lens_data::col_name(*c)]);
    cols.iter().map(name).collect::<Vec<_>>().join("\t")
}

/// 面ごとの字の並びに（書いていない面は空。終わりの空の行も落ちないよう、どの行にも区切りを置く）
fn sheet(h: &Harness<'static, App>, cols: &[Col], cells: &[(usize, &str)]) -> String {
    let n = h.state().c.d.sys.ld_rows.len();
    let line = |j| cells.iter().find(|x| x.0 == j).map_or("", |x| x.1);
    let mut t = vec![head(cols)];
    t.extend((0..n).map(|j| format!("{}\t", line(j))));
    t.join("\n")
}

/// 写す → 外して値を書く → 元の表を貼ると、ソルブも値も戻る。貼り付けは元に戻す 1 段
#[test]
fn solves_come_back_from_the_copied_table() {
    let _g = serial();
    let mut h = open("tests/refs/A0/system.zmx");
    let first = table(&h);
    assert!(first.contains("\tmarginal_height 0"), "{first}");
    assert_eq!(paste(&mut h, &first), 0);
    let t7 = h.state().c.d.sys.ld_rows[7].t;
    let depth = h.state().c.combo_depth();
    // 面 7 の厚みのソルブを外して 12 に
    let n = h.state().c.d.sys.ld_rows.len();
    let thick = lens_data::col_name(Col::T);
    let solve = head(&[Col::T]);
    let lines: Vec<String> = (0..n)
        .map(|j| match j {
            7 => "12\t".to_string(),
            j => Col::T.edit_text(&h.state().c.d.sys.ld_rows[j]) + "\t",
        })
        .collect();
    let off = format!("{thick}\t{solve}\n{}", lines.join("\n"));
    assert_eq!(paste(&mut h, &off), 1);
    let row = |h: &Harness<'static, App>| h.state().c.d.sys.ld_rows[7].clone();
    assert!((row(&h).t - 12.0).abs() < 1e-9, "{}", row(&h).t);
    assert!(row(&h).links.is_empty());
    assert_eq!(h.state().c.combo_depth(), depth + 1, "one undo step");
    h.state_mut().c.undo(true, 1);
    settle(&mut h);
    assert_eq!(table(&h), first);
    h.state_mut().c.undo(false, 1);
    settle(&mut h);
    assert!((row(&h).t - 12.0).abs() < 1e-9 && row(&h).links.is_empty());
    assert_eq!(paste(&mut h, &first), 1);
    assert!((row(&h).t - t7).abs() < 1e-9, "{} {t7}", row(&h).t);
    assert_eq!(table(&h), first);
}

/// どの列のピックアップも（曲率半径・厚み・材料・コーティング・半径・機械半径・コーニック・パラメータ）置けて、
/// 写した表で外す・戻すができる
#[test]
fn every_column_takes_a_pickup() {
    let _g = serial();
    let mut h = open("examples/projects/P5_triplet_blocks.json");
    // パラメータの列のある面に
    let js: Vec<usize> = {
        let rows = &h.state().c.d.sys.ld_rows;
        (1..rows.len() - 1)
            .filter(|&j| !rows[j].stop && !rows[j].material.is_empty())
            .collect()
    };
    let (src, dst) = (js[0], js[2]);
    let types: Vec<Act> = [src, dst]
        .iter()
        .map(|&j| Act::Edit {
            j,
            col: Col::Type,
            value: json!("EVENASPH"),
        })
        .collect();
    h.state_mut().c.on_ld(Act::Batch(types));
    settle(&mut h);
    let bare = table(&h);
    let cols = [
        Col::R,
        Col::T,
        Col::Material,
        Col::Coating,
        Col::Semi,
        Col::Mech,
        Col::Conic,
        Col::Par(2),
    ];
    for col in cols {
        let t = sheet(&h, &[col, Col::Chip], &[(dst, &format!("pickup {src}"))]);
        // 2 列目は無い名前の列（見出しと見分けるのに要る名前は 2 つ）なので、値の列に替える
        let t = t.replacen(
            &head(&[col, Col::Chip]),
            &format!("{}\t{}", head(&[col]), lens_data::col_name(Col::Comment)),
            1,
        );
        assert_eq!(paste(&mut h, &t), 1, "{col:?}");
        let r = &h.state().c.d.sys.ld_rows[dst];
        let want = format!("pickup {src}");
        assert!(
            r.links.iter().any(|x| x.1 == want),
            "{col:?}: {:?}",
            r.links
        );
    }
    let full = table(&h);
    assert_eq!(h.state().c.d.sys.ld_rows[dst].links.len(), cols.len());
    assert_eq!(paste(&mut h, &full), 0);
    // ソルブの列を空にして貼ると全部外れ、値は元に戻る。もう一度貼ると全部付く
    let names: Vec<Vec<String>> =
        lensbench_gui_base::table_io::read(&full, lensbench_gui_base::table_io::Sep::Tab);
    let first = names[0].len() - cols.len();
    let plain = lensbench_gui_base::table_io::read(&bare, lensbench_gui_base::table_io::Sep::Tab);
    let cleared: Vec<Vec<String>> = names
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let mut l = l.clone();
            if i > 0 {
                l[..first].clone_from_slice(&plain[i][..first]);
                l[first..].iter_mut().for_each(|x| x.clear());
            }
            l
        })
        .collect();
    let cleared =
        lensbench_gui_base::table_io::write(&cleared, lensbench_gui_base::table_io::Sep::Tab);
    paste(&mut h, &cleared);
    assert_eq!(table(&h), bare);
    paste(&mut h, &full);
    assert_eq!(table(&h), full);
}

/// 1 つでも当てられなければ（無いマクロ）、ほかのソルブも値も変えない
#[test]
fn a_paste_with_a_bad_solve_changes_nothing() {
    let _g = serial();
    let mut h = open("tests/refs/A0/system.zmx");
    let before = h.state_mut().c.d.doc.truth();
    let first = table(&h);
    let ops = vec![
        json!({"op": "remove_solve", "surface": 7, "what": "t"}),
        json!({"op": "add_solve", "surface": 2, "kind": "macro_curv", "macro": "NONE"}),
    ];
    let then = vec![Act::Edit {
        j: 1,
        col: Col::Conic,
        value: json!(-0.5),
    }];
    let fails = h.state().c.fails;
    h.state_mut().c.on_ld(Act::Paste { ops, then });
    settle(&mut h);
    assert!(h.state().c.fails > fails);
    assert!(h.state_mut().c.d.doc.truth() == before);
    assert_eq!(table(&h), first);
    // 値が当てられないときも、先に当てたソルブごと戻す
    let ops = vec![json!({"op": "remove_solve", "surface": 7, "what": "t"})];
    let then = vec![Act::Edit {
        j: 1,
        col: Col::T,
        value: json!("x"),
    }];
    let fails = h.state().c.fails;
    h.state_mut().c.on_ld(Act::Paste { ops, then });
    settle(&mut h);
    assert!(h.state().c.fails > fails);
    assert!(h.state_mut().c.d.doc.truth() == before);
}

/// 値の段で断られたら、フォーカスが移っても元に戻す段は増えず、戻した系を組んだ後も理由が見える
#[test]
fn a_refused_paste_leaves_no_step_and_says_why() {
    let _g = serial();
    let mut h = open("tests/refs/A0/system.zmx");
    let before = h.state_mut().c.d.doc.truth();
    let depth = h.state().c.combo_depth();
    let first = table(&h);
    // 絞りの面にガラスを入れると要素が分かれるので、ほかの値と一緒には当てられない
    let ops = vec![
        json!({"op": "add_pickup", "dst": 5, "src": 1, "what": "c", "scale": 1.0, "offset": 0.0}),
    ];
    let fields = json!({"material": "F2", "t": 1.2});
    let then = vec![Act::Fields {
        j: 5,
        fields: fields.as_object().unwrap().clone(),
    }];
    h.state_mut().c.on_ld(Act::Paste { ops, then });
    for i in 0..12 {
        h.step();
        let id = egui::Id::unique(("moved focus", i));
        h.ctx.memory_mut(|m| m.request_focus(id));
    }
    settle(&mut h);
    let s = h.state().test_state();
    assert_eq!(s["status_error"], true, "{s}");
    assert!(
        h.state().c.d.status.text.contains("must be made alone"),
        "{s}"
    );
    assert!(h.state_mut().c.d.doc.truth() == before);
    assert_eq!(h.state().c.combo_depth(), depth);
    assert_eq!(table(&h), first);
}

/// 表 base に、col のソルブの列が無ければ空で足す
fn with_link_column(base: &str, col: Col) -> String {
    use lensbench_gui_base::table_io::{read, write, Sep};
    let mut t = read(base, Sep::Tab);
    let name = head(&[col]);
    if t[0].contains(&name) {
        return base.into();
    }
    let w = t[0].len();
    for (i, l) in t.iter_mut().enumerate() {
        l.resize(w, String::new());
        l.push(if i == 0 { name.clone() } else { String::new() });
    }
    write(&t, Sep::Tab)
}

/// 平面に置いたピックアップを、写しておいた表（値もソルブの字も空）で外すと、平面に戻る
#[test]
fn a_plane_comes_back_when_its_pickup_is_cleared() {
    let _g = serial();
    let mut h = open("examples/projects/P19_tube_cage.json");
    let base = table(&h);
    assert!(h.state().c.d.sys.ld_rows[1].r.is_infinite());
    let op =
        json!({"op": "add_pickup", "dst": 1, "src": 3, "what": "c", "scale": -1.0, "offset": 0.0});
    h.state_mut().c.on_ld(Act::Ops(vec![op]));
    settle(&mut h);
    let row = &h.state().c.d.sys.ld_rows[1];
    assert!(row.r.is_finite() && !row.links.is_empty(), "{row:?}");
    assert_eq!(paste(&mut h, &with_link_column(&base, Col::R)), 1);
    assert_eq!(table(&h), base);
}

/// 往復の系: 往路の行に置いたソルブ・ピックアップを、写しておいた表で外せて、また付けられる（復路の行・座標ブレークの
/// 行に作られるピックアップは貼らない）。復路の行に自分で置いたものは外せる
#[test]
fn the_return_pass_follows_the_pasted_forward_rows() {
    let _g = serial();
    let solve = |j: usize| json!({"op": "add_solve", "surface": j, "kind": "marginal_height", "value": 0.0, "param": 0.0});
    let pick = |what: &str, dst: usize, src: usize, scale: f64| json!({"op": "add_pickup", "dst": dst, "src": src, "what": what, "scale": scale, "offset": 0.0});
    for (f, col, op) in [
        ("P12_tilted_flat_double_pass", Col::T, solve(3)),
        ("P14_tilted_spherical_double_pass", Col::T, solve(2)),
        ("P11_flat_double_pass", Col::T, solve(3)),
        ("P11_flat_double_pass", Col::R, pick("c", 1, 3, -1.0)),
        ("P11_flat_double_pass", Col::Semi, pick("semi", 7, 1, 1.0)),
    ] {
        let mut h = open(&format!("examples/projects/{f}.json"));
        let base = table(&h);
        h.state_mut().c.on_ld(Act::Ops(vec![op.clone()]));
        settle(&mut h);
        let full = table(&h);
        assert_ne!(full, base, "{f} {op}: nothing was put");
        assert_eq!(paste(&mut h, &with_link_column(&base, col)), 1, "{f} {op}");
        assert_eq!(table(&h), base, "{f} {op}");
        assert_eq!(paste(&mut h, &full), 1, "{f} {op}");
        assert_eq!(table(&h), full, "{f} {op}");
    }
}

/// 返事を待つ間にほかのセルを変えると貼り付けはやめて、組み直した後もその理由が見える
#[test]
fn an_edit_during_a_paste_stops_it_and_says_why() {
    let _g = serial();
    let mut h = open("tests/refs/A0/system.zmx");
    let ops = vec![json!({"op": "remove_solve", "surface": 7, "what": "t"})];
    let edit = |j, col, value| Act::Edit { j, col, value };
    let then = vec![edit(7, Col::T, json!(12.0))];
    h.state_mut().c.on_ld(Act::Paste { ops, then });
    h.state_mut().c.on_ld(edit(1, Col::Conic, json!(-0.5)));
    settle(&mut h);
    let s = h.state().test_state();
    assert_eq!(s["status_error"], true, "{s}");
    let rows = &h.state().c.d.sys.ld_rows;
    assert!((rows[1].k + 0.5).abs() < 1e-12);
    assert!(!rows[7].links.is_empty(), "{s}");
}

/// ソルブの書き戻しがロックした要素にも及ぶなら、断って何も変えない（ロックしていない要素だけを変えることもしない）
#[test]
fn a_write_back_that_reaches_a_locked_element_changes_nothing() {
    let _g = serial();
    let mut h = open("examples/projects/P6_states_focus_group.json");
    let faces = json!({ "surface_edits": [{ "surface": 0, "set": { "semi": 3.0 } }] });
    let back =
        json!({ "blocks": [{ "id": "L1", "faces": faces }, { "id": "L3", "faces": faces }] });
    let c = &mut h.state_mut().c;
    let was = c.d.doc.truth_ref().clone();
    let mut v = c.d.doc.gui_view().clone();
    v.locked = vec!["L3".into()];
    c.apply_doc_view(&[], v).unwrap();
    let locked = c.d.doc.truth_ref().clone();
    assert!(c.take_write_back(&back).is_err());
    assert!(*c.d.doc.truth_ref() == locked);
    // ロックを外せば両方変わる
    let mut v = c.d.doc.gui_view().clone();
    v.locked.clear();
    c.apply_doc_view(&[], v).unwrap();
    assert!(c.take_write_back(&back).unwrap());
    assert!(*c.d.doc.truth_ref() != was);
}

/// 中身をロックしたレンズの後ろの間隔には、ソルブを付けられ、外せる。中身の曲率のピックアップは断る
#[test]
fn the_gap_behind_a_locked_lens_takes_a_solve() {
    let _g = serial();
    for (file, id) in [
        ("examples/projects/P6_states_focus_group.json", "L3"),
        ("examples/projects/P8_catalog_two.json", "ACH-45"),
    ] {
        let mut h = open(file);
        let c = &mut h.state_mut().c;
        let mut v = c.d.doc.gui_view().clone();
        v.locked = vec![id.into()];
        c.apply_doc_view(&[], v).unwrap();
        settle(&mut h);
        let j = h.state().c.d.sys.ld_rows.len() - 2;
        let start = h.state().c.d.doc.truth_ref().clone();
        let mut run = |op: Value| {
            let c = &mut h.state_mut().c;
            c.row_edit(|c| c.do_ld(Act::Ops(vec![op])));
            settle(&mut h);
            let s = h.state().test_state();
            let links = !h.state().c.d.sys.ld_rows[j].links.is_empty();
            (s, links, h.state().c.d.doc.truth_ref().clone())
        };
        let (s, links, _) =
            run(json!({"op": "add_solve", "surface": j, "kind": "marginal_height"}));
        assert!(s["status_error"] != true && links, "{file}: {s}");
        let (s, links, off) = run(json!({"op": "remove_solve", "surface": j, "what": "t"}));
        assert!(s["status_error"] != true && !links, "{file}: {s}");
        assert!(off == start, "{file}");
        let (s, _, doc) = run(json!({"op": "add_pickup", "dst": j, "src": j - 1, "what": "c"}));
        assert_eq!(s["status_error"], true, "{file}: {s}");
        assert!(doc == start, "{file}");
    }
}
