//! 組んだ系の面と、要素の面の番号の対応（面の行の基本の値・絞りの候補・系の通しの面番号）

use std::collections::HashMap;

use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::{place_fields, ElemKind};
use lensbench_docedit::face_edit::{block_sign, with_sign};
use lensbench_docedit::face_items::CB_FIELD;
use lensbench_gui_base::i18n::tr;
use serde_json::Value;

use super::{row_addable, Face, Id, Item, McRead, SurfNo};
use crate::lens_data::{elem_spans, face_value, mc_field, solved_reason, BlockSpans, Col, Row};

/// 要素の id・要素の中の番号 → 系の面
pub type FaceIndex = HashMap<(Id, usize), usize>;

/// 今の系の要素の面（今の経路の要素だけ）
#[derive(Debug, Clone, Default)]
pub struct SysFaces {
    /// 座標ブレークを除いた番号で
    pub faces: FaceIndex,
    /// 座標ブレークだけを数えた番号で
    pub breaks: FaceIndex,
}

impl SysFaces {
    /// 組んだ系の行 rows・ブロックの面の範囲 blocks（往路）と、今の状態の要素 view から
    pub fn new(rows: &[Row], blocks: &BlockSpans, view: &DocView) -> SysFaces {
        let mut out = SysFaces::default();
        if rows.is_empty() {
            return out;
        }
        let ids = view.span_ids();
        for (k, span) in elem_spans(&ids, blocks, view.lead_stop, rows)
            .into_iter()
            .enumerate()
        {
            let Some([a, b]) = span else { continue };
            let Some(id) = ids.get(k).filter(|id| !id.is_empty()) else {
                continue;
            };
            let of = |cb: bool| -> Vec<usize> {
                (a..=b)
                    .filter(|&j| rows.get(j).is_some_and(|r| r.is_cb() == cb))
                    .collect()
            };
            for (i, j) in of(false).into_iter().enumerate() {
                out.faces.insert((id.clone(), i), j);
            }
            for (i, j) in own_breaks(view, k, of(true)).iter().enumerate() {
                out.breaks.insert((id.clone(), i), *j);
            }
        }
        out
    }

    /// 要素 id の面 i（cb なら座標ブレークだけを数えた番号）の、系の通しの面番号（物体面が 0）
    pub fn surf_no(&self, id: &str, i: usize, cb: bool) -> Option<usize> {
        let map = if cb { &self.breaks } else { &self.faces };
        map.get(&(id.to_string(), i)).copied()
    }

    /// 面の表の行 j（今の系の行 rows）の列 col の値の、状態の表の行。要素の最後の面の厚みは要素の後の空気（[`ends`]）。
    /// 状態で変えられない値（ソルブで決まる値・ロックした要素など）なら理由の誤り
    pub fn item(&self, rows: &[Row], c: &dyn McRead, j: usize, col: Col) -> Result<Item, String> {
        // 要素の面の範囲は重ならないので当たるのは高々 1 つ（min は HashMap の順に依らないようにするだけ）
        let at = self.faces.iter().filter(|x| *x.1 == j).map(|x| x.0).min();
        let field = rows.get(j).and_then(|r| mc_field(r, col));
        let (Some((id, surf)), Some((field, idx))) = (at, field) else {
            return Err(tr("Only surfaces of elements can be changed per state").into());
        };
        // ソルブ・ピックアップで決まる値は、状態の値にしても系が組めない
        if let Some(why) = solved_reason(&rows[j], field) {
            return Err(why);
        }
        let (id, surf) = (id.clone(), *surf);
        let it = if col == Col::T && ends(&|id, i, cb| self.surf_no(id, i, cb), &id, surf) {
            Item::Air(id)
        } else {
            Item::Face(Face {
                id,
                surf,
                field: field.into(),
                idx,
            })
        };
        if it.locked(c) {
            return Err(tr("A locked element cannot be changed").into());
        }
        if !row_addable(c, &it) {
            return Err(tr("This value cannot be changed here").into());
        }
        Ok(it)
    }

    /// 絞りにできる面（経路の順、面の順）
    pub fn stops(&self) -> Vec<(Id, usize)> {
        let mut v: Vec<(Id, usize)> = self.faces.keys().cloned().collect();
        v.sort_by_key(|k| self.faces[k]);
        v
    }

    /// 面の行 f の、今の系の面の番号と値の名前（座標ブレークの項目は座標ブレークの番号で引く）
    fn at<'a>(&self, f: &'a Face) -> Option<(usize, &'a str)> {
        let (cb, field) = match f.field.strip_prefix(CB_FIELD) {
            Some(k) => (true, k),
            None => (false, f.field.as_str()),
        };
        Some((self.surf_no(&f.id, f.surf, cb)?, field))
    }

    /// 面の行 f の、今の系の値。文書の面の値と同じ、要素を光が進む向きの符号で（折り返した後は系の行の値と逆になる）
    pub fn now(&self, rows: &[Row], f: &Face) -> Option<Value> {
        let (j, field) = self.at(f)?;
        let v = face_value(rows.get(j)?, field)?;
        Some(with_sign(v, self.sign(rows, f)))
    }

    /// 面の行 f の、文書の値と今の系の行の値の符号の比（±1。今の系に無い面は 1）
    pub fn sign(&self, rows: &[Row], f: &Face) -> f64 {
        let mirror = |i: usize| rows[i].material.eq_ignore_ascii_case("MIRROR");
        self.at(f)
            .filter(|(j, _)| *j < rows.len())
            .map_or(1.0, |(j, field)| block_sign(j, field, mirror))
    }
}

/// 要素 id の面 i が、今の系で要素の最後の面か（後ろに要素の面も、要素の面の座標ブレークも無い）。その後の間隔は面の値では
/// なく、要素の後の空気（[`Item::Air`]）
pub(super) fn ends(surf_no: SurfNo, id: &str, i: usize) -> bool {
    let Some(j) = surf_no(id, i, false) else {
        return false;
    };
    surf_no(id, i + 1, false).is_none()
        && (0..).map_while(|k| surf_no(id, k, true)).all(|cb| cb < j)
}

/// 要素 k の範囲の座標ブレークの行 js のうち、要素の面のもの。偏心・傾きを付けた要素の入口・戻りの座標ブレークは要素の
/// 面ではなく、鏡の座標ブレークは傾きのものだけ
fn own_breaks(view: &DocView, k: usize, mut js: Vec<usize>) -> Vec<usize> {
    if view.kind(k) == ElemKind::Mirror {
        return Vec::new();
    }
    // 行のブロックは今の状態を当てたもの
    let moved = (view.rows.get(k).and_then(|r| r.block.place()))
        .filter(|_| place_fields(view.kind(k)))
        .is_some_and(|pl| pl.decenter.iter().chain(&pl.tilt).any(|v| *v != 0.0));
    if moved {
        if js.len() < 2 {
            return Vec::new();
        }
        js.pop();
        js.remove(0);
    }
    js
}
