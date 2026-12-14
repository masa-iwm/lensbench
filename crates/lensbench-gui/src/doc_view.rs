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
    /// 文書から作った読むだけの組合せと、作ったときの版（[`ViewCache::combo`]）
    combo: std::cell::RefCell<Option<(u64, std::rc::Rc<Combo>)>>,
}

impl ViewCache {
    /// 文書の正 p と見え方 v の行。版の行（[`ViewCache::put`]）があればそれを使い、無ければ（正が無い）空
    pub(crate) fn get(
        &self,
        p: Option<&lensbench_project::Project>,
        v: &crate::gui_view::GuiView,
    ) -> std::rc::Rc<DocView> {
        let mut x = self.view.borrow_mut();
        let rev = self.rev.get();
        match &*x {
            Some(d) if d.rev == rev => d.clone(),
            _ => {
                let mut d = match p {
                    Some(p) => DocView::build(p, v.state.as_deref(), v),
                    None => DocView::default(),
                };
                d.rev = rev;
                let d = std::rc::Rc::new(d);
                *x = Some(d.clone());
                d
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

    /// 版 rev の読むだけの組合せ（版が進むまで作り直さない）
    pub(crate) fn combo(&self, rev: u64, make: impl FnOnce() -> Combo) -> std::rc::Rc<Combo> {
        let mut m = self.combo.borrow_mut();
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
    /// 行ごとの BS の口の先の場所（「BS1:C › BS2:B」。最上位は空）
    wheres: Vec<String>,
    /// 木の群（[`DocView::groups`]）
    groups: Vec<DocGroup>,
    /// 行ごとの入っている群の id（外から内、行の並びの中だけ。[`DocView::group_path`]）
    group_paths: Vec<Vec<String>>,
    /// 木（経路の外の口の先も）に BS がある
    has_bs: bool,
    /// 木の面の並び（Surfaces）の表のいちばん多い行の数（面の数＋足す行、面の並びが無ければ 0）
    surf_rows: usize,
}

/// 木の群 1 つ（組合せの窓の上の並びと要素の欄の「群」）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DocGroup {
    /// 群のブロックの id（群の名前として出す）
    pub(crate) id: String,
    /// 役割（`zoom`・`focus`・`fixed`、無ければ空）
    pub(crate) role: String,
    /// 基本の移動 [mm]
    pub(crate) shift: f64,
    /// 今の状態の移動（状態が書いていなければ None）
    pub(crate) state_shift: Option<f64>,
}

/// 木を見て、群（並びごとに、並びの群を前から入れ子ごと、その後に並びの BS の口の先）・BS の有無・面の並びの
/// 表のいちばん多い行の数・id ごとの口の先の場所を集める。群の順は組合せの `groups` と同じ
struct TreeScan<'a> {
    state: Option<&'a lensbench_project::State>,
    groups: Vec<DocGroup>,
    has_bs: bool,
    surf_rows: usize,
    wheres: std::collections::HashMap<String, String>,
    /// id ごとの入っている群（同じ並びの中だけ）
    group_paths: std::collections::HashMap<String, Vec<String>>,
}

impl TreeScan<'_> {
    fn list(&mut self, blocks: &[lensbench_project::Block], at: &[String]) {
        self.groups_in(blocks);
        self.elems_in(blocks, at, &[]);
    }

    fn groups_in(&mut self, blocks: &[lensbench_project::Block]) {
        for b in blocks {
            if let lensbench_project::Block::Group {
                id,
                role,
                shift,
                blocks,
                ..
            } = b
            {
                let role = role
                    .and_then(|r| serde_json::to_value(r).ok())
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                let state_shift = self
                    .state
                    .and_then(|s| s.set.get(id))
                    .and_then(|m| m.get("shift"))
                    .and_then(serde_json::Value::as_f64);
                self.groups.push(DocGroup {
                    id: id.clone(),
                    role,
                    shift: *shift,
                    state_shift,
                });
                self.groups_in(blocks);
            }
        }
    }

    /// 並びの要素（gp は並びの中で入っている群、BS の口の先で空に戻る）
    fn elems_in(&mut self, blocks: &[lensbench_project::Block], at: &[String], gp: &[String]) {
        use lensbench_project::Block;
        for b in blocks {
            if !b.id().is_empty() {
                self.wheres.insert(b.id().to_string(), at.join(" › "));
                self.group_paths.insert(b.id().to_string(), gp.to_vec());
            }
            match b {
                Block::Group { id, blocks, .. } => {
                    let mut g = gp.to_vec();
                    g.push(id.clone());
                    self.elems_in(blocks, at, &g);
                }
                Block::Surfaces { surfaces, .. } => {
                    self.surf_rows = self.surf_rows.max(surfaces.len() + 1)
                }
                Block::Splitter { id, spec, .. } => {
                    self.has_bs = true;
                    let ports = [&spec.ports.b, &spec.ports.c, &spec.ports.d];
                    for (i, list) in ports.into_iter().enumerate() {
                        let mut sub = at.to_vec();
                        sub.push(format!("{id}:{}", lensbench_combo::combo_tree::PORTS[i]));
                        self.list(list, &sub);
                    }
                }
                _ => {}
            }
        }
    }
}

impl DocView {
    /// 文書 p（文書の正）から作る。state は今の状態、見え方（`gui.view` のロック）は view から
    pub(crate) fn build(
        p: &lensbench_project::Project,
        state: Option<&str>,
        view: &crate::gui_view::GuiView,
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
        let mut scan = TreeScan {
            state: state.and_then(|n| p.states.iter().find(|s| s.name == n)),
            groups: Vec::new(),
            has_bs: false,
            surf_rows: 0,
            wheres: Default::default(),
            group_paths: Default::default(),
        };
        scan.list(&p.blocks, &[]);
        let mut groups: Vec<DocGroup> = Vec::new();
        for g in scan.groups {
            if !groups.iter().any(|x| x.id == g.id) {
                groups.push(g);
            }
        }
        DocView {
            wheres: rows
                .iter()
                .map(|r| scan.wheres.get(&r.id).cloned().unwrap_or_default())
                .collect(),
            group_paths: rows
                .iter()
                .map(|r| scan.group_paths.get(&r.id).cloned().unwrap_or_default())
                .collect(),
            groups,
            has_bs: scan.has_bs,
            surf_rows: scan.surf_rows,
            rev: 0,
            labels,
            kinds: rows
                .iter()
                .map(|r| lensbench_combo::row_view::kind(&r.block))
                .collect(),
            locked: rows.iter().map(|r| view.is_locked(&r.id)).collect(),
            lock_place: rows.iter().map(|r| view.place_locked(&r.id)).collect(),
            rows,
            lead_stop: rows::lead_stop(p),
            base_edits,
        }
    }

    /// 組合せ c の文書から作る（文書の正がまだ無い・同じ画面の中で並びを変えた後）
    #[cfg(test)]
    fn of_combo(c: &Combo, rev: u64) -> DocView {
        let mut x = match crate::app::doc_file::doc_of(c) {
            Ok(p) => DocView::build(&p, c.active_state(), &crate::gui_view::GuiView::of(c)),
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

    /// 行 k の後の間隔の今の値（状態の値。図の寸法 k）。分岐した BS は出る口の先の頭の空気、空気のブロックが
    /// 無ければ 0。往路を戻る鏡・合流は間隔が無いので None
    pub(crate) fn gap_after(&self, k: usize) -> Option<f64> {
        use lensbench_project::Block;
        let r = self.rows.get(k)?;
        match r.block {
            Block::Mirror { back: true, .. } | Block::Join { .. } => None,
            _ if self.branched(k) => r.air_t(),
            _ => Some(r.air_t().unwrap_or(0.0)),
        }
    }

    /// 前の絞りから最初の要素までの間隔（前の絞りが無ければ None）
    pub(crate) fn stop_gap(&self) -> Option<f64> {
        if !self.lead_stop {
            return None;
        }
        Some(
            self.rows
                .first()
                .and_then(|r| r.lead.as_ref())
                .map_or(0.0, |a| a.t),
        )
    }

    /// 行 k の BS の口の先の場所（「BS1:C › BS2:B」。最上位は空）
    pub(crate) fn where_label(&self, k: usize) -> &str {
        self.wheres.get(k).map_or("", String::as_str)
    }

    /// 行 k の入っている群の id（外から内）。行の並びの中の群だけ（BS の口の先の要素に、BS を入れた外の群は
    /// 入れない。要素の欄の「群」の役割・移動に出す群）
    pub(crate) fn group_path(&self, k: usize) -> &[String] {
        self.group_paths.get(k).map_or(&[], Vec::as_slice)
    }

    /// 木の群（外の群から、出てくる順に 1 回ずつ。BS の口の先の群も）
    pub(crate) fn groups(&self) -> &[DocGroup] {
        &self.groups
    }

    /// 木（経路の外の口の先も）に BS がある
    pub(crate) fn has_bs(&self) -> bool {
        self.has_bs
    }

    /// 木の面の並びの表のいちばん多い行の数（面の数＋足す行、面の並びが無ければ 0）
    pub(crate) fn surf_rows(&self) -> usize {
        self.surf_rows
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

    /// 組合せの窓が読む行の値（反転・分岐・深さ・後ろの空気・入れ替えられるか・寸法・口の先の場所・群・BS の有無・
    /// 面の並びの行の数・前の絞りの半径・状態と経路）は、組合せから読んだ値と同じ。例題全部と、そのそれぞれの状態で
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
        // 群の中に分岐した BS を置いた系（群の順と口の先の場所）
        files.push(root.join("crates/lensbench-combo/tests/data/bs_in_group.json"));
        let (mut rows, mut swaps, mut airs, mut branched) = (0, 0, 0, 0);
        let (mut wheres, mut grouped, mut group_lists) = (0, 0, 0);
        for f in &files {
            let v: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
            let Ok(mut c) = Combo::from_project(&v, f.parent().unwrap()) else {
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
                let win = doc.win(&w).unwrap_or_else(|| panic!("{f:?} no document"));
                // 上の並び: 群（名前・役割・移動・状態の移動）・状態・経路・BS の有無・面の並びの行の数
                let gs: Vec<_> = c.groups().into_iter().cloned().collect();
                let names = c.group_names();
                let doc_names: Vec<String> = w.groups().iter().map(|g| g.id.clone()).collect();
                assert_eq!(doc_names, names, "{f:?} {st:?} groups");
                for (i, n) in names.iter().enumerate() {
                    let gi = gs.iter().position(|d| &d.name == n).unwrap();
                    let d = &w.groups()[i];
                    assert_eq!(
                        (&d.role, d.shift),
                        (&gs[gi].role, gs[gi].shift),
                        "{f:?} {n}"
                    );
                    let ss = st.as_deref().and_then(|s| c.group_state_shift(gi, s));
                    assert_eq!(st.as_ref().and(d.state_shift), ss, "{f:?} {st:?} {n}");
                }
                group_lists += usize::from(!names.is_empty());
                let states: Vec<String> = win.p.states.iter().map(|s| s.name.clone()).collect();
                assert_eq!(states, c.state_list(), "{f:?}");
                assert_eq!(win.state(), c.active_state(), "{f:?}");
                assert_eq!(win.p.path.clone().unwrap_or_default(), c.path(), "{f:?}");
                let any_bs = c
                    .all()
                    .iter()
                    .any(|l| c.get(l).is_some_and(|p| p.kind() == ElemKind::Splitter));
                assert_eq!(w.has_bs(), any_bs, "{f:?}");
                let surf_rows = c
                    .all()
                    .iter()
                    .filter_map(|l| c.get(l))
                    .filter(|p| p.kind() == ElemKind::Surfaces)
                    .map(|p| p.surf_count() + 1)
                    .max()
                    .unwrap_or(0);
                assert_eq!(w.surf_rows(), surf_rows, "{f:?}");
                if c.lead_stop() {
                    assert_eq!(w.stop_gap(), Some(c.stop_gap()), "{f:?} {st:?}");
                }
                assert_eq!(win.lead_semi(), c.lead_semi(), "{f:?}");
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
                    assert_eq!(w.gap_after(k), c.gap_after_val(k), "{at} gap");
                    assert_eq!(w.where_label(k), c.where_label(&step.loc), "{at} where");
                    assert_eq!(w.group_path(k), c.group_path(&step.loc).as_slice(), "{at}");
                    wheres += usize::from(!w.where_label(k).is_empty());
                    grouped += usize::from(!w.group_path(k).is_empty());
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
        assert!(
            wheres >= 5 && grouped >= 10 && group_lists >= 3,
            "{wheres} {grouped} {group_lists}"
        );
    }
}
