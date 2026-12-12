//! 文書の見え方: 保存の形（ブロックと `gui.view`）から作る行（経路に沿った要素 1 つと後ろの空気）の並び。
//!
//! 読むだけの所（図・面の表・差し替え・状態の行など）は行を読み、組合せの要素（[`crate::combo::Pick`]）を読まない。
//! 行はブロックの木から毎回作る見え方で、組合せが変わったときだけ作り直す（[`crate::combo_doc::ComboDoc::view`]）。
//! 状態を選んでいれば、その状態を当てたブロックから作る。経路は組合せの経路（要素の番号を組合せと合わせる）

use crate::combo::{Combo, ElemKind};
#[cfg(test)]
use lensbench_combo::sys_parts::SysParts;
use lensbench_project::rows::{self, Row};

/// 文書の行の写し（組合せと別に借りられるよう、文書と別の値）。組合せの版（[`ComboDoc::sync`] が画面ごとに 1 回
/// 進める）と経路の要素の数・前の絞りの有無が作ったときと同じ間は作り直さない。組合せを毎回比べない（大きい組合せでは
/// 比べるだけで 1 回 0.1 ms ほどかかる）ので、同じ画面の中で要素の数も前の絞りも変えない書き換え（名前・ロック・
/// ON/OFF・間隔）は次の画面から見える。組合せを書き換えた直後に同じ画面で読む所は、組合せから読む
///
/// [`ComboDoc::sync`]: crate::combo_doc::ComboDoc::sync
#[derive(Default)]
pub(crate) struct ViewCache {
    view: std::cell::RefCell<Option<std::rc::Rc<DocView>>>,
    /// 仕上げの一覧と選べる対象（[`ViewCache::finishes`]）
    finishes: std::cell::RefCell<Option<std::rc::Rc<crate::combo::beams::finishes::FinishView>>>,
    /// 組合せの版（[`ViewCache::set_rev`]）
    rev: std::cell::Cell<u64>,
    /// 多重構成の表が読む文書と、作ったときの版（[`ViewCache::mc`]）
    mc: std::cell::RefCell<Option<(u64, std::rc::Rc<crate::state_table::McDoc>)>>,
}

impl ViewCache {
    /// 組合せ c の行。版の行（[`ViewCache::put`]）があれば、経路の要素の数と前の絞りの有無が同じ間はそれを使う。
    /// 無いか違えば（同じ画面の中で並びを変えた後）、組合せの文書から作る
    pub(crate) fn get(&self, c: &Combo) -> std::rc::Rc<DocView> {
        let mut v = self.view.borrow_mut();
        let rev = self.rev.get();
        match &*v {
            Some(x) if x.rev == rev && x.len() == c.len() && x.lead_stop == c.lead_stop() => {
                x.clone()
            }
            _ => {
                let x = std::rc::Rc::new(DocView::of_combo(c, rev));
                *v = Some(x.clone());
                x
            }
        }
    }

    /// 版 rev の多重構成の表の読み口（版が進むまで作り直さない）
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
    pub(crate) fn put(&self, rev: u64, mut x: DocView) {
        x.rev = rev;
        self.set_rev(rev);
        *self.view.borrow_mut() = Some(std::rc::Rc::new(x));
    }

    /// 組合せ c の仕上げの一覧と選べる対象（道具の列の「仕上げ」が毎画面読む。版が進むまで作り直さない）
    pub(crate) fn finishes(
        &self,
        c: &Combo,
    ) -> std::rc::Rc<crate::combo::beams::finishes::FinishView> {
        self.finishes
            .borrow_mut()
            .get_or_insert_with(|| {
                std::rc::Rc::new(crate::combo::beams::finishes::FinishView::build(c))
            })
            .clone()
    }

    /// 組合せの版が進んだ（次に読むとき作り直す）
    pub(crate) fn set_rev(&self, rev: u64) {
        if self.rev.replace(rev) != rev {
            self.view.borrow_mut().take();
            self.finishes.borrow_mut().take();
        }
    }
}

/// 文書の行と、行ごとの見え方
#[derive(Default)]
pub(crate) struct DocView {
    /// 作ったときの組合せの版
    rev: u64,
    pub(crate) rows: Vec<Row>,
    labels: Vec<String>,
    kinds: Vec<ElemKind>,
    /// ロックした行・位置もロックした行（`gui.view`）
    locked: Vec<bool>,
    lock_place: Vec<bool>,
    /// 最上位の頭に系の入射の絞りがある（その後の空気は最初の行の前の空気）
    pub(crate) lead_stop: bool,
    /// 行ごとの基本（状態を当てる前）のブロックの面の上書き（レンズデータの表の印。状態の上書きは多重構成の表）
    base_edits: Vec<Vec<lensbench_combo::combo::SurfEdit>>,
}

impl DocView {
    /// 文書 p（文書の正）から作る。state は今の状態、組合せの見え方（`gui.view` のロック）は lock から
    pub(crate) fn build(
        p: &lensbench_project::Project,
        state: Option<&str>,
        lock: &Lock,
    ) -> DocView {
        let q = state.and_then(|n| p.with_state(n).ok()).map(|mut q| {
            q.path = p.path.clone();
            q
        });
        let rows = rows::rows(q.as_ref().unwrap_or(p));
        use lensbench_combo::block_read::BlockRead;
        let base_edits = match &q {
            // 状態を当てたら、基本のブロックの上書きを id で引く
            Some(_) => {
                let base: std::collections::HashMap<String, lensbench_project::Block> =
                    rows::rows(p).into_iter().map(|r| (r.id, r.block)).collect();
                rows.iter()
                    .map(|r| base.get(&r.id).map(|b| b.edits()).unwrap_or_default())
                    .collect()
            }
            None => rows.iter().map(|r| r.block.edits()).collect(),
        };
        let labels = rows.iter().map(lensbench_combo::row_view::label).collect();
        DocView {
            rev: 0,
            labels,
            kinds: rows
                .iter()
                .map(|r| lensbench_combo::row_view::kind(&r.block))
                .collect(),
            locked: rows.iter().map(|r| lock.locked.contains(&r.id)).collect(),
            lock_place: rows.iter().map(|r| lock.place.contains(&r.id)).collect(),
            rows,
            lead_stop: rows::lead_stop(p),
            base_edits,
        }
    }

    /// 組合せ c の文書から作る（文書の正がまだ無い・同じ画面の中で並びを変えた後）
    fn of_combo(c: &Combo, rev: u64) -> DocView {
        let mut x = match crate::app::doc_file::doc_of(c) {
            Ok(p) => DocView::build(&p, c.active_state(), &Lock::of(c)),
            Err(_) => DocView::default(),
        };
        x.rev = rev;
        x
    }

    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// 最上位の並び（BS の口の先でない）の行の数（行の頭から続く）
    pub(crate) fn top_len(&self) -> usize {
        self.rows
            .iter()
            .take_while(|r| {
                !r.node
                    .0
                    .iter()
                    .any(|s| matches!(s, lensbench_project::NodeStep::Arm(..)))
            })
            .count()
    }

    /// 行のブロックの id（経路の順）
    pub(crate) fn ids(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.id.clone()).collect()
    }

    /// 要素と系の玉の対応に使う id（OFF の行は空）
    pub(crate) fn span_ids(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|r| if r.on() { r.id.clone() } else { String::new() })
            .collect()
    }

    pub(crate) fn label(&self, k: usize) -> String {
        self.labels.get(k).cloned().unwrap_or_default()
    }

    /// 行 k の要素の種類（範囲の外は [`ElemKind::Raw`]）
    pub(crate) fn kind(&self, k: usize) -> ElemKind {
        self.kinds.get(k).copied().unwrap_or(ElemKind::Raw)
    }

    /// 玉（カタログの玉・自作の玉・.zmx の玉。差し替えられる）
    pub(crate) fn lens_like(&self, k: usize) -> bool {
        matches!(
            self.kind(k),
            ElemKind::Catalog | ElemKind::Lens | ElemKind::Zmx
        )
    }

    /// 行 k がカタログの玉（メーカーと型番）なら、その組
    pub(crate) fn catalog_part(&self, k: usize) -> Option<(&str, &str)> {
        match &self.rows.get(k)?.block {
            lensbench_project::Block::Lens {
                source: lensbench_project::LensSource::Catalog { vendor, part },
                ..
            } => Some((vendor, part)),
            _ => None,
        }
    }

    /// 行 k の基本（状態を当てる前）の面の上書き
    pub(crate) fn base_edits(&self, k: usize) -> &[lensbench_combo::combo::SurfEdit] {
        self.base_edits.get(k).map_or(&[], Vec::as_slice)
    }

    /// 中身をロックしている
    pub(crate) fn locked(&self, k: usize) -> bool {
        self.locked.get(k).copied().unwrap_or(false)
    }

    /// 位置もロックしている（図・キーで動かせない）
    pub(crate) fn fixed(&self, k: usize) -> bool {
        self.locked(k) && self.lock_place.get(k).copied().unwrap_or(false)
    }

    /// 行 k の玉を反転して置いている
    pub(crate) fn reversed(&self, k: usize) -> bool {
        matches!(
            self.rows.get(k).map(|r| &r.block),
            Some(lensbench_project::Block::Lens { reversed: true, .. })
        )
    }

    /// 行 k を反転できる種類（玉。lensbench 形式の品は群として入るので除く）
    pub(crate) fn reversible(&self, k: usize) -> bool {
        self.lens_like(k)
            && self
                .rows
                .get(k)
                .is_some_and(|r| r.block.item_source().is_none())
    }

    /// 行 k が口の先に並びを持つ BS（分岐の先は組合せの図・要素の設定で）
    pub(crate) fn branched(&self, k: usize) -> bool {
        match self.rows.get(k).map(|r| &r.block) {
            Some(lensbench_project::Block::Splitter { spec, .. }) => {
                [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                    .iter()
                    .any(|l| !l.is_empty())
            }
            _ => false,
        }
    }

    /// 行 k の入れ子の深さ（BS の口の先に入るたびに 1）
    pub(crate) fn depth(&self, k: usize) -> usize {
        self.rows.get(k).map_or(0, |r| {
            r.node
                .0
                .iter()
                .filter(|s| matches!(s, lensbench_project::NodeStep::Arm(..)))
                .count()
        })
    }

    /// 行 k の後ろの空気の厚さ（今の状態の値。空気のブロックが無ければ 0）。空気を持てない行（往路を戻る鏡・合流・
    /// 口の先に並びを持つ BS。BS の空気は口の先の頭の空気で、組合せの図・要素の設定で）は None
    pub(crate) fn air(&self, k: usize) -> Option<f64> {
        use lensbench_project::Block;
        let r = self.rows.get(k)?;
        let none = self.branched(k)
            || matches!(
                r.block,
                Block::Mirror { back: true, .. } | Block::Join { .. }
            );
        (!none).then(|| r.air_t().unwrap_or(0.0))
    }

    /// 行 k を同じ並び（最上位か、同じ BS の同じ口の先。群は行の範囲なので越えられる）の前（-1）・後（+1）の行と
    /// 入れ替えられるか。口の先に並びを持つ BS は動かさない
    pub(crate) fn can_swap(&self, k: usize, dir: i32) -> bool {
        let Some(j) = k.checked_add_signed(dir as isize) else {
            return false;
        };
        let list = |k: usize| {
            self.rows.get(k).map(|r| {
                let s = &r.node.0;
                let end = s
                    .iter()
                    .rposition(|x| matches!(x, lensbench_project::NodeStep::Arm(..)));
                match end {
                    Some(e) => {
                        let mut v = s[..e].to_vec();
                        if let lensbench_project::NodeStep::Arm(a, _) = s[e] {
                            v.push(lensbench_project::NodeStep::Arm(a, 0));
                        }
                        v
                    }
                    None => Vec::new(),
                }
            })
        };
        list(k).is_some() && list(k) == list(j) && !self.branched(k) && !self.branched(j)
    }
}

/// 組合せの見え方のロック（`gui.view` の `locked`・`lock_place`。段 5c で文書に移すまで組合せが持つ）
#[derive(Default)]
pub(crate) struct Lock {
    locked: std::collections::HashSet<String>,
    place: std::collections::HashSet<String>,
}

impl Lock {
    pub(crate) fn of(c: &Combo) -> Lock {
        let mut l = Lock::default();
        for (loc, id) in c.ids_all() {
            let Some(p) = c.get(&loc) else { continue };
            if p.locked() {
                l.locked.insert(id.clone());
            }
            if p.lock_place() {
                l.place.insert(id);
            }
        }
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combo_doc::ComboDoc;

    /// 画面の行は、開いた後と変えた後に文書の正から作る（組合せの文書を書き直して読まない）。作った行は、組合せの
    /// 文書から作った行と同じ（今の状態・ロックも）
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
            let mut c = Combo::from_project(&v, &dir).unwrap();
            crate::app::doc_file::apply_view(&mut c, v.get("gui"));
            let mut doc = ComboDoc::new(c);
            doc.sync();
            for edit in 0..3 {
                let a = doc.view();
                // 同じ版のうちは置いた行のまま（作り直さない）
                assert!(std::rc::Rc::ptr_eq(&a, &doc.view()), "{f}");
                let b = DocView::of_combo(doc.combo(), 0);
                assert_eq!(a.ids(), b.ids(), "{f}");
                assert_eq!(a.labels, b.labels, "{f}");
                assert_eq!(a.kinds, b.kinds, "{f}");
                assert_eq!(
                    (&a.locked, &a.lock_place),
                    (&b.locked, &b.lock_place),
                    "{f}"
                );
                assert_eq!(a.lead_stop, b.lead_stop, "{f}");
                // 面の上書きの印は基本のブロックの上書き（今の状態を選んでいても）
                let elems = doc.combo().chain_view().elems;
                for (k, p) in elems.iter().enumerate() {
                    assert_eq!(a.base_edits(k), p.edits().as_slice(), "{f} {k}");
                }
                // 変える: 状態を切り替える・最初の要素をロックする
                match edit {
                    0 => doc.combo_mut().state = doc.combo_mut().state_list().first().cloned(),
                    _ => doc.combo_mut().elem_mut(edit - 1).set_locked(true),
                }
                doc.sync();
                n += 1;
            }
        }
        assert_eq!(n, 9);
    }

    /// 状態で面の上書きを変えても、行の基本の上書き（レンズデータの表の印）は基本のブロックのもの
    #[test]
    fn base_edits_ignore_state_edits() {
        use lensbench_combo::combo::{ElemKind, Pick};
        use serde_json::json;
        let mut c = Combo::default();
        c.push_elem(Pick::new(ElemKind::Plate));
        c.set_state_names(&["A"]);
        c.elem_mut(0).set_edit(0, "k", json!(-0.5));
        c.freeze_ids();
        c.set_state_edit(&[0], "A", 0, "r", json!(40.0));
        let mut doc = ComboDoc::new(c);
        doc.sync();
        let base = doc.view().base_edits(0).to_vec();
        doc.combo_mut().state = Some("A".into());
        doc.sync();
        let v = doc.view();
        assert_eq!(v.base_edits(0), base.as_slice());
        assert_eq!(base.len(), 1);
        // 行のブロック（状態を当てたもの）は状態の上書きも持つ
        use lensbench_combo::block_read::BlockRead;
        assert_eq!(v.rows[0].block.edits().len(), 2);
    }

    /// 組合せの窓が読む行の値（反転・分岐・深さ・後ろの空気・入れ替えられるか）は、組合せから読んだ値と同じ。
    /// 例題全部と、そのそれぞれの状態で
    #[test]
    fn window_rows_match_the_combination() {
        let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let dir = root.join("examples/projects");
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        files.sort();
        let (mut rows, mut swaps, mut airs, mut branched) = (0, 0, 0, 0);
        for f in &files {
            let v: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
            let Ok(mut c) = Combo::from_project(&v, &dir) else {
                continue;
            };
            crate::app::doc_file::apply_view(&mut c, v.get("gui"));
            let states: Vec<Option<String>> = std::iter::once(None)
                .chain(c.state_list().into_iter().map(Some))
                .collect();
            for st in states {
                let mut c = c.clone();
                c.state = st.clone();
                let mut doc = ComboDoc::new(c);
                doc.sync();
                let (c, w) = (doc.combo(), doc.view());
                let chain = c.chain();
                assert_eq!(w.len(), chain.len(), "{f:?} {st:?}");
                for (k, step) in chain.iter().enumerate() {
                    let at = format!("{f:?} {st:?} row {k}");
                    let p = c.get(&step.loc).unwrap();
                    let lens =
                        matches!(p.kind(), ElemKind::Catalog | ElemKind::Lens | ElemKind::Zmx);
                    assert_eq!(w.reversible(k), lens && !p.is_user_item(), "{at}");
                    assert_eq!(w.reversed(k), p.reversed(), "{at}");
                    assert_eq!(w.branched(k), p.is_branched(), "{at}");
                    assert_eq!(w.depth(k) * 2, step.loc.len() - 1, "{at}");
                    let air = matches!(step.after, Some(crate::combo_tree::Gap::Air(_)))
                        .then(|| c.air_at(&step.loc, c.active_state()));
                    assert_eq!(w.air(k), air, "{at}");
                    for d in [-1, 1] {
                        assert_eq!(w.can_swap(k, d), c.can_swap(k, d), "{at} swap {d}");
                        swaps += usize::from(w.can_swap(k, d));
                    }
                    airs += usize::from(air.is_some());
                    branched += usize::from(p.is_branched());
                    rows += 1;
                }
            }
        }
        assert!(
            rows >= 100 && swaps >= 100 && airs >= 80 && branched >= 5,
            "{rows} {swaps} {airs} {branched}"
        );
    }
}
