//! 文書の行（版が進むまで作り直さない覚え）の試験

use lensbench_docedit::doc_view::DocView;
use lensbench_gui_model::combo_doc::ComboDoc;

/// 文書 d の見え方を f で変える
fn view(d: &mut ComboDoc, f: impl FnOnce(&mut lensbench_docedit::gui_view::GuiView)) {
    let mut v = d.gui_view().clone();
    f(&mut v);
    d.apply_ops(&[], Some(&v)).unwrap();
}

/// 画面の行は、開いた後と変えた後に文書の正と見え方から作る（今の状態・ロックも）。同じ版のうちは置いた行のまま
#[test]
fn rows_come_from_the_document() {
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let dir = root.join("examples/projects");
    let mut n = 0;
    for f in ["P3_fold", "P8_catalog_two", "P17_zoom_three_groups"] {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let mut doc = ComboDoc::of_json(&v, &dir);
        for edit in 0..3 {
            let a = doc.view();
            assert!(std::rc::Rc::ptr_eq(&a, &doc.view()), "{f}");
            let t = doc.truth();
            let g = doc.gui_view().clone();
            let b = DocView::build(&t, g.shown(), &g);
            assert_eq!(a.ids(), b.ids(), "{f}");
            let read = |v: &DocView| -> Vec<_> {
                (0..v.len())
                    .map(|k| (v.label(k), v.kind(k), v.locked(k), v.fixed(k)))
                    .collect()
            };
            assert_eq!(read(&a), read(&b), "{f}");
            assert_eq!(a.lead_stop, b.lead_stop, "{f}");
            // 変える: 状態を切り替える・要素をロックする
            match edit {
                0 => {
                    let s = t.states.first().map(|s| s.name.clone());
                    view(&mut doc, |v| v.state = s);
                }
                _ => {
                    let id = a.ids()[edit - 1].clone();
                    view(&mut doc, |v| v.set_lock(&id, true, false));
                    assert!(doc.view().locked(edit - 1), "{f}");
                }
            }
            n += 1;
        }
    }
    assert_eq!(n, 9);
}

/// 状態で面の上書きを変えても、行の基本の上書き（レンズデータの表の印）は基本のブロックのもの
#[test]
fn base_edits_ignore_state_edits() {
    use serde_json::json;
    let mut l = lensbench_gui_model::combo_doc::test_lens("L1");
    l["surface_edits"] = json!([{"surface": 0, "set": {"conic": -0.5}}]);
    let mut v = serde_json::to_value(lensbench_gui_model::combo_doc::test_doc(
        json!({"type": "epd", "value": 5.0}),
        vec![l, json!({"type": "air", "t": 5.0})],
    ))
    .unwrap();
    v["states"] = json!([{"name": "A", "set": {"L1": {"surface_edits": [
        {"surface": 0, "set": {"conic": -0.5, "radius": 40.0}}]}}}]);
    let mut doc = ComboDoc::of_json(&v, std::path::Path::new(""));
    let k = doc.view().ids().iter().position(|x| x == "L1").unwrap();
    let base = doc.view().base_edits(k).to_vec();
    view(&mut doc, |v| v.state = Some("A".into()));
    let v = doc.view();
    assert_eq!(v.base_edits(k), base.as_slice());
    assert_eq!(base.len(), 1);
    // 行のブロック（状態を当てたもの）は状態の上書きも持つ
    use lensbench_docedit::block_read::BlockRead;
    assert_eq!(v.rows[k].block.edits().len(), 2);
}

/// 組合せの窓が読む行の値（反転・分岐・深さ・後ろの空気・入れ替えられるか・寸法・口の先の場所・群・BS の有無・
/// 面の並びの行の数・前の絞りの半径・状態と経路）。例題全部と、そのそれぞれの状態で、期待値（組合せから読んだ値と
/// 同じだった値）と比べる
#[test]
fn window_rows_match_the_expected_values() {
    use serde_json::json;
    let root = super::expect::root();
    let dir = root.join("examples/projects");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    // 群の中に分岐した BS を置いた系（群の順と口の先の場所）
    files.push(root.join("crates/lensbench-docedit/tests/data/bs_in_group.json"));
    let mut ex = super::expect::Expect::new("window_rows");
    let (mut rows, mut swaps, mut airs, mut branched) = (0, 0, 0, 0);
    let (mut wheres, mut grouped, mut group_lists, mut edited) = (0, 0, 0, 0);
    for f in &files {
        let name = f.file_stem().unwrap().to_string_lossy().into_owned();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
        let base = f.parent().unwrap();
        if lensbench_docedit::doc::Doc::open(&v, base, None).is_err() {
            continue;
        }
        let doc0 = ComboDoc::of_json(&v, base);
        let states: Vec<Option<String>> = std::iter::once(None)
            .chain(doc0.truth_ref().states.iter().map(|s| Some(s.name.clone())))
            .collect();
        for st in states {
            let mut doc = ComboDoc::of_mark(doc0.mark_ref());
            view(&mut doc, |v| v.state = st.clone());
            let w = doc.view();
            let win = doc.win(&w);
            let groups: Vec<_> = w
                .groups()
                .iter()
                .map(|d| json!([d.id, d.role, d.shift, d.state_shift]))
                .collect();
            group_lists += usize::from(!groups.is_empty());
            let states: Vec<&str> = win.p.states.iter().map(|s| s.name.as_str()).collect();
            let mut out = vec![json!({
                "groups": groups,
                "states": states,
                "state": win.state(),
                "path": win.p.path,
                "has_bs": w.has_bs(),
                "stop_gap": w.stop_gap(),
                "lead_semi": win.lead_semi(),
            })];
            for k in 0..w.len() {
                out.push(json!([
                    w.reversible(k),
                    w.reversed(k),
                    w.branched(k),
                    w.depth(k),
                    w.air(k),
                    w.gap_after(k),
                    w.where_label(k),
                    w.group_path(k),
                    w.can_swap(k, -1),
                    w.can_swap(k, 1),
                    format!("{:?}", w.base_edits(k)),
                ]));
                edited += usize::from(!w.base_edits(k).is_empty());
                wheres += usize::from(!w.where_label(k).is_empty());
                grouped += usize::from(!w.group_path(k).is_empty());
                for d in [-1, 1] {
                    swaps += usize::from(w.can_swap(k, d));
                }
                airs += usize::from(w.air(k).is_some());
                branched += usize::from(w.branched(k));
                rows += 1;
            }
            ex.line(format!("{name} {st:?}"), super::expect::digest(&out));
        }
    }
    ex.check();
    assert!(
        rows >= 100 && swaps >= 100 && airs >= 80 && branched >= 5,
        "{rows} {swaps} {airs} {branched}"
    );
    assert!(
        wheres >= 5 && grouped >= 10 && group_lists >= 3 && edited >= 1,
        "{wheres} {grouped} {group_lists} {edited}"
    );
}
