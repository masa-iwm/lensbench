//! 文書の行（[`DocView`]）と、行から作る一覧の写し。組合せが変わったときだけ作り直す（[`crate::combo_doc::ComboDoc::view`]）

use lensbench_docedit::doc_view::DocView;

/// 文書の行の写し（組合せと別に借りられるよう、文書と別の値）。組合せの版（[`ComboDoc::sync`] が画面ごとに 1 回
/// 進める）と経路の要素の数・前の絞りの有無が作ったときと同じ間は作り直さない。組合せを毎回比べない（大きい組合せでは
/// 比べるだけで 1 回 0.1 ms ほどかかる）ので、同じ画面の中で要素の数も前の絞りも変えない書き換え（名前・ロック・
/// ON/OFF・間隔）は次の画面から見える。組合せを書き換えた直後に同じ画面で読む所は、組合せから読む
///
/// [`ComboDoc::sync`]: crate::combo_doc::ComboDoc::sync
#[derive(Default)]
pub(crate) struct ViewCache {
    /// 行と、作ったときの版
    view: std::cell::RefCell<Option<(u64, std::rc::Rc<DocView>)>>,
    /// 仕上げの一覧と選べる対象（[`ViewCache::finishes`]）
    finishes: std::cell::RefCell<Option<std::rc::Rc<crate::combo::beams::finishes::FinishView>>>,
    /// 構造の木の行（[`ViewCache::tree`]）
    tree: std::cell::RefCell<Option<std::rc::Rc<lensbench_docedit::tree::Tree>>>,
    /// 組合せの版（[`ViewCache::set_rev`]）
    rev: std::cell::Cell<u64>,
    /// マルチコンフィグの表が読む文書と、作ったときの版（[`ViewCache::mc`]）
    mc: std::cell::RefCell<Option<(u64, std::rc::Rc<crate::state_table::McDoc>)>>,
}

impl ViewCache {
    /// 文書の正 p と見え方 v の行。版の行（[`ViewCache::put`]）があればそれを使い、無ければ作る
    pub(crate) fn get(
        &self,
        p: &lensbench_project::Project,
        v: &lensbench_docedit::gui_view::GuiView,
    ) -> std::rc::Rc<DocView> {
        let mut x = self.view.borrow_mut();
        let rev = self.rev.get();
        match &*x {
            Some((r, d)) if *r == rev => d.clone(),
            _ => {
                let d = std::rc::Rc::new(DocView::build(p, v.shown(), v));
                *x = Some((rev, d.clone()));
                d
            }
        }
    }

    /// 版 rev のマルチコンフィグの表の読み口（版が進むまで作り直さない）
    pub(crate) fn mc(
        &self,
        rev: u64,
        make: impl FnOnce() -> crate::state_table::McDoc,
    ) -> std::rc::Rc<crate::state_table::McDoc> {
        let mut m = self.mc.borrow_mut();
        match &*m {
            Some((r, x)) if *r == rev => x.clone(),
            _ => {
                let x = std::rc::Rc::new(make());
                *m = Some((rev, x.clone()));
                x
            }
        }
    }

    /// 版 rev の行を置く（[`crate::combo_doc::ComboDoc::sync`] が文書の正から作る）
    pub(crate) fn put(&self, rev: u64, x: DocView) {
        self.set_rev(rev);
        *self.view.borrow_mut() = Some((rev, std::rc::Rc::new(x)));
    }

    /// 文書 p の仕上げの一覧と選べる対象（道具の列の「仕上げ」が毎画面読む。版が進むまで作り直さない）
    pub(crate) fn finishes(
        &self,
        p: &lensbench_project::Project,
    ) -> std::rc::Rc<crate::combo::beams::finishes::FinishView> {
        self.finishes
            .borrow_mut()
            .get_or_insert_with(|| {
                std::rc::Rc::new(crate::combo::beams::finishes::FinishView::build(p))
            })
            .clone()
    }

    /// 文書 p と見え方 v の構造の木（左の区画が毎画面読む。版が進むまで作り直さない）
    pub(crate) fn tree(
        &self,
        p: &lensbench_project::Project,
        v: &lensbench_docedit::gui_view::GuiView,
    ) -> std::rc::Rc<lensbench_docedit::tree::Tree> {
        let rows = self.get(p, v);
        self.tree
            .borrow_mut()
            .get_or_insert_with(|| {
                std::rc::Rc::new(lensbench_docedit::tree::Tree::build(p, v, &rows))
            })
            .clone()
    }

    /// 組合せの版が進んだ（次に読むとき作り直す）
    pub(crate) fn set_rev(&self, rev: u64) {
        if self.rev.replace(rev) != rev {
            self.view.borrow_mut().take();
            self.finishes.borrow_mut().take();
            self.tree.borrow_mut().take();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combo_doc::ComboDoc;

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
            let v: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap(),
            )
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
        let mut l = crate::combo::test_lens("L1");
        l["surface_edits"] = json!([{"surface": 0, "set": {"conic": -0.5}}]);
        let mut v = serde_json::to_value(crate::combo::test_doc(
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
        let root = crate::expect::root();
        let dir = root.join("examples/projects");
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        files.sort();
        // 群の中に分岐した BS を置いた系（群の順と口の先の場所）
        files.push(root.join("crates/lensbench-docedit/tests/data/bs_in_group.json"));
        let mut ex = crate::expect::Expect::new("window_rows");
        let (mut rows, mut swaps, mut airs, mut branched) = (0, 0, 0, 0);
        let (mut wheres, mut grouped, mut group_lists, mut edited) = (0, 0, 0, 0);
        for f in &files {
            let name = f.file_stem().unwrap().to_string_lossy().into_owned();
            let v: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
            let base = f.parent().unwrap();
            if crate::app::doc_file::opened(&v, base, None).is_err() {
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
                ex.line(format!("{name} {st:?}"), crate::expect::digest(&out));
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
}
