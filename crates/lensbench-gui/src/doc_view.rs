//! 文書の見え方: 保存の形（ブロックと `gui.view`）から作る行（経路に沿った要素 1 つと後ろの空気）の並び。
//!
//! 読むだけの所（図・面の表・差し替え・状態の行など）は行を読み、組合せの要素（[`crate::combo::Pick`]）を読まない。
//! 行はブロックの木から毎回作る見え方で、組合せが変わったときだけ作り直す（[`crate::combo_doc::ComboDoc::view`]）。
//! 状態を選んでいれば、その状態を当てたブロックから作る。経路は組合せの経路（要素の番号を組合せと合わせる）

use crate::combo::{Combo, ElemKind};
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
}

impl ViewCache {
    /// 組合せ c の行
    pub(crate) fn get(&self, c: &Combo) -> std::rc::Rc<DocView> {
        let mut v = self.view.borrow_mut();
        let rev = self.rev.get();
        match &*v {
            Some(x) if x.rev == rev && x.len() == c.len() && x.lead_stop == c.lead_stop() => {
                x.clone()
            }
            _ => {
                let mut x = DocView::build(c);
                x.rev = rev;
                let x = std::rc::Rc::new(x);
                *v = Some(x.clone());
                x
            }
        }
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
}

impl DocView {
    /// 組合せ c の保存の形から作る
    pub(crate) fn build(c: &Combo) -> DocView {
        let v = crate::app::project_file(c);
        let mut lead_stop = false;
        let rows = match serde_json::from_value::<lensbench_project::Project>(v.clone()) {
            Ok(p) => {
                lead_stop = rows::lead_stop(&p);
                let q = c
                    .active_state()
                    .and_then(|n| p.with_state(n).ok())
                    .map(|mut q| {
                        q.path = p.path.clone();
                        q
                    });
                rows::rows(q.as_ref().unwrap_or(&p))
            }
            Err(_) => Vec::new(),
        };
        let view = &v["gui"]["view"];
        let has = |k: &str, id: &str| {
            view[k]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(id)))
        };
        let labels = rows.iter().map(lensbench_combo::row_view::label).collect();
        DocView {
            rev: 0,
            labels,
            kinds: rows
                .iter()
                .map(|r| lensbench_combo::row_view::kind(&r.block))
                .collect(),
            locked: rows.iter().map(|r| has("locked", &r.id)).collect(),
            lock_place: rows.iter().map(|r| has("lock_place", &r.id)).collect(),
            rows,
            lead_stop,
        }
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

    /// 中身をロックしている
    pub(crate) fn locked(&self, k: usize) -> bool {
        self.locked.get(k).copied().unwrap_or(false)
    }

    /// 位置もロックしている（図・キーで動かせない）
    pub(crate) fn fixed(&self, k: usize) -> bool {
        self.locked(k) && self.lock_place.get(k).copied().unwrap_or(false)
    }
}
