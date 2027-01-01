//! 組んだ系の面と、要素の面の番号の対応（面の行の基本の値・絞りの候補・系の通しの面番号）

use std::collections::{BTreeMap, BTreeSet, HashMap};

use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::{place_fields, ElemKind, MODEL_NUMS};
use lensbench_docedit::face_edit::{block_sign, block_signed};
use lensbench_docedit::face_items::CB_FIELD;
use lensbench_gui_base::i18n::tr;
use lensbench_project::turn_edits::{turned_face, turned_field, Coefs};
use lensbench_project::Block;
use serde_json::Value;

use super::{face_val, row_addable, Face, Id, Item, McRead, RowNow, Solved, SurfNo, Val};
use crate::lens_data::{
    elem_spans, face_value, glass_thickness, mc_field, solved_by, solved_reason, BlockSpans, Built,
    Col, MatKind, Row,
};

/// 要素の id・要素の中の番号 → 系の面
pub type FaceIndex = HashMap<(Id, usize), usize>;

/// 今の系の要素の面（今の経路の要素だけ）。番号は光が当たる順。状態の表の面の行（[`Face`]）は基本の向きの番号と値なので、
/// 今の状態が向きを変える要素では [`SysFaces::at`] で読み替える
#[derive(Debug, Clone, Default)]
pub struct SysFaces {
    /// 座標ブレークを除いた番号で
    pub faces: FaceIndex,
    /// 座標ブレークだけを数えた番号で
    pub breaks: FaceIndex,
    /// 光束が復路でもう一度通る要素
    back: BTreeSet<Id>,
    /// 光束が中で折り返す要素
    turned: BTreeSet<Id>,
    /// 今の状態が向きを基本と変える要素と、その面の数
    flipped: BTreeMap<Id, usize>,
    /// 光束が来た道を戻るミラーの系の面
    returns: BTreeSet<usize>,
}

impl SysFaces {
    /// 組んだ系の行 rows・ブロックの面の範囲 built と、今の状態の要素 view から
    pub fn new(rows: &[Row], built: Built, view: &DocView) -> SysFaces {
        let some = |v: &BlockSpans| -> BTreeSet<Id> {
            (v.iter().filter(|b| !b.1.is_empty()))
                .map(|b| b.0.clone())
                .collect()
        };
        let mut out = SysFaces {
            back: some(built.back),
            turned: some(built.turned),
            returns: returns(rows, built.back),
            ..SysFaces::default()
        };
        if rows.is_empty() {
            return out;
        }
        let ids = view.span_ids();
        for (k, span) in elem_spans(&ids, built.fwd, view.lead_stop, rows)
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
            // 復路に id のある要素が 1 つも無い系（前に id の無い絞りだけなど）でも、戻るミラーは要素で分かる
            if (view.rows.get(k))
                .is_some_and(|r| matches!(r.block, Block::Mirror { back: true, .. }))
            {
                out.returns.extend(of(false));
            }
            if view.turned.contains(id) {
                out.flipped.insert(id.clone(), of(false).len());
            }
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
        let (id, surf) = (id.clone(), *surf);
        let it = if col == Col::T && ends(&|id, i, cb| self.surf_no(id, i, cb), &id, surf) {
            Item::Air(id)
        } else {
            let surf = (self.flip(&id, surf, field))
                .ok_or_else(|| tr("This value cannot be changed here").to_string())?;
            Item::Face(Face {
                id,
                surf,
                field: field.into(),
                idx,
            })
        };
        if let Some(why) = self.refused(rows, &it) {
            return Err(why);
        }
        if it.locked(c) {
            return Err(tr("A locked element cannot be changed").into());
        }
        if !row_addable(c, &it) {
            return Err(tr("This value cannot be changed here").into());
        }
        Ok(it)
    }

    /// 行 it を足すと、今の系 rows が組めなくなる（か、値が効かない）理由: ソルブ・ピックアップで決まる値、光束が往復する
    /// 要素の最後の面の後ろの媒質、光束が来た道を戻るミラーの後ろの媒質と厚み、光束が中で折り返す要素の媒質と厚み。今の系に無い面は分からないので None
    pub fn refused(&self, rows: &[Row], it: &Item) -> Option<String> {
        let (j, field) = self.place(it)?;
        let model = MODEL_NUMS.contains(&field);
        if model && MatKind::of(&rows.get(j)?.material) != MatKind::Model {
            return Some(tr("Only a material written as nd and νd has this value").into());
        }
        if field.starts_with("err_") && face_value(rows.get(j)?, field).is_none() {
            return Some(tr("This surface has no such figure error value (add the error in the properties of the surface)").into());
        }
        if let (Item::Face(f), true) = (it, model || matches!(field, "t" | "material")) {
            if self.turned.contains(&f.id) {
                return Some(tr("The thickness and material of this lens can't be changed while the beam turns back inside it (change the lens itself)").into());
            }
            if self.returns.contains(&j) {
                return Some(tr("The beam goes back the way it came at this mirror, so the thickness and medium after it are those of the gap in front of it").into());
            }
            if field != "t"
                && self.back.contains(&f.id)
                && self
                    .flip(&f.id, f.surf, field)
                    .is_some_and(|i| self.surf_no(&f.id, i + 1, false).is_none())
            {
                return Some(tr("The beam passes this element again on its way back, so the medium after its last surface is that of the gap after it").into());
            }
        }
        solved_reason(rows.get(j)?, field)
    }

    /// 行 it の値がある、今の系の面の番号と値の名前（要素の後の空気は、要素の最後の面の厚み）
    fn place<'a>(&self, it: &'a Item) -> Option<(usize, &'a str)> {
        match it {
            Item::Face(f) => self.at(f),
            Item::Air(id) => {
                let surf_no = |id: &str, i: usize, cb: bool| self.surf_no(id, i, cb);
                let i = (0..)
                    .take_while(|&i| surf_no(id, i, false).is_some())
                    .last()?;
                let j = surf_no(id, i, false).filter(|_| ends(&surf_no, id, i))?;
                Some((j, "t"))
            }
            _ => None,
        }
    }

    /// 行 it の値の、今の系 rows で決まる性質
    pub fn row_now(&self, rows: &[Row], it: &Item) -> RowNow {
        let Some((j, field)) = self.place(it) else {
            return RowNow::default();
        };
        let solved = rows.get(j).and_then(|r| {
            let (mark, what) = solved_by(r, field)?;
            let value = match it {
                // 空気の行は、光の進む向きの長さ
                Item::Air(_) => Val::Num(
                    r.gap() * block_sign(j, ("t", None), Coefs::Power, |i| is_mirror(&rows[i])),
                ),
                Item::Face(f) => face_val(field, f.idx, face_value(r, field).as_ref()),
                _ => return None,
            };
            Some(Solved { value, mark, what })
        });
        RowNow {
            surf: Some(j),
            solved,
            glass: matches!(it, Item::Face(_)) && field == "t" && glass_thickness(rows, j),
        }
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
        let i = if cb {
            f.surf
        } else {
            self.flip(&f.id, f.surf, field)?
        };
        Some((self.surf_no(&f.id, i, cb)?, field))
    }

    /// 要素 id の値 field の、基本の向きの面の番号 i と光が当たる順の番号の読み替え（どちらからも同じ）
    fn flip(&self, id: &str, i: usize, field: &str) -> Option<usize> {
        match self.flipped.get(id) {
            Some(&n) => turned_face(field, i, n),
            None => Some(i),
        }
    }

    /// 面の行 f の、今の系の値。文書の面の値と同じ、基本の向きで要素を光が進む向きの符号で（折り返した後は系の行の値と逆になる）
    pub fn now(&self, rows: &[Row], f: &Face) -> Option<Value> {
        let (j, field) = self.at(f)?;
        let r = rows.get(j)?;
        let coefs = Coefs::of_type(&r.typ);
        let v = face_value(r, field)?;
        let v = block_signed(j, field, v, coefs, |i| is_mirror(&rows[i]));
        let Some(&n) = self.flipped.get(&f.id) else {
            return Some(v);
        };
        let kind = |_| Some(coefs);
        turned_field(field, f.surf, n, &v, &kind).map(|x| x.1)
    }

    /// 面の行 f の、文書の値と今の系の行の値の符号の比（±1。今の系に無い面は 1）
    pub fn sign(&self, rows: &[Row], f: &Face) -> f64 {
        self.at(f)
            .filter(|(j, _)| *j < rows.len())
            .map_or(1.0, |(j, field)| {
                let coefs = Coefs::of_type(&rows[j].typ);
                block_sign(j, (field, f.idx), coefs, |i| is_mirror(&rows[i]))
            })
    }

    /// 今の系 rows での面の値の符号（後で文書の差を面の表の符号で言うための写し）
    pub fn signs(&self, rows: &[Row]) -> FaceSigns {
        FaceSigns {
            faces: self.faces.clone(),
            mirrors: rows.iter().map(is_mirror).collect(),
            coefs: rows.iter().map(|r| Coefs::of_type(&r.typ)).collect(),
        }
    }
}

/// ある系での、要素の面の値の符号（[`SysFaces::signs`]）
#[derive(Debug, Clone, Default)]
pub struct FaceSigns {
    faces: FaceIndex,
    mirrors: Vec<bool>,
    coefs: Vec<Coefs>,
}

impl FaceSigns {
    /// 要素 id の面 i（座標ブレークを除く）の値 key（並びの 1 つなら番号も）の、文書の値と系の行の値の符号の比（±1。系に無い
    /// 面は 1）
    pub fn of(&self, id: &str, i: usize, key: (&str, Option<usize>)) -> f64 {
        (self.faces.get(&(id.to_string(), i)))
            .filter(|j| **j < self.mirrors.len())
            .map_or(1.0, |&j| {
                block_sign(j, key, self.coefs[j], |i| self.mirrors[i])
            })
    }
}

/// 来た道を戻るミラーの行: 置き方の座標ブレークを挟んで、次の面から復路（要素の範囲 back）
fn returns(rows: &[Row], back: &BlockSpans) -> BTreeSet<usize> {
    let starts = back.iter().flat_map(|b| b.1.iter().map(|r| r[0]));
    starts
        .filter_map(|a| (0..a.min(rows.len())).rev().find(|&j| !rows[j].is_cb()))
        .filter(|&j| is_mirror(&rows[j]))
        .collect()
}

fn is_mirror(r: &Row) -> bool {
    r.material.eq_ignore_ascii_case("MIRROR")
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
