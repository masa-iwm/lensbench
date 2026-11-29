//! 組合せの系の面の値の変更を、組合せの要素に当てる（GUI の面の表の編集と、serve の `set`・`edit` で同じ当て方）。
//!
//! 系の面の番号から要素と要素の面を引くのに、組んだ系の面の表の要るところ（[`FaceRow`]）と、要素のブロックの面の範囲
//! （serve の `blocks`）を使う。

use crate::combo::{Combo, ElemKind};
use crate::i18n::tr;
use serde_json::{Map, Value};

/// 組んだ系の面の表の 1 行のうち、要素への当て方に要るところ
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FaceRow {
    /// 座標ブレーク
    pub cb: bool,
    /// 絞り
    pub stop: bool,
    /// 次の面までの厚さ（鏡の後は負）
    pub t: f64,
}

/// 組んだ系の面と組合せの要素の対応
#[derive(Debug, Clone, Default)]
pub struct FaceMap {
    pub rows: Vec<FaceRow>,
    /// 経路に沿った要素ごとの往路の面の範囲（[`crate::combo::spans_in`]）
    pub spans: Vec<Option<[usize; 2]>>,
    /// 要素のブロックの id（[`Combo::span_ids`]）
    pub ids: Vec<String>,
    /// serve の `blocks` の往路・復路の範囲
    pub fwd: Vec<(String, Vec<[usize; 2]>)>,
    pub back: Vec<(String, Vec<[usize; 2]>)>,
}

impl FaceMap {
    /// 組合せ c を組んだ系の面の表 rows と serve の `blocks`（往路 fwd・復路 back）から
    pub fn new(
        c: &Combo,
        rows: Vec<FaceRow>,
        fwd: Vec<(String, Vec<[usize; 2]>)>,
        back: Vec<(String, Vec<[usize; 2]>)>,
    ) -> FaceMap {
        let ids = c.span_ids();
        let stop = rows.iter().position(|r| r.stop);
        let spans = crate::combo::spans_in(&fwd, stop, &ids, c.lead_stop());
        FaceMap {
            rows,
            spans,
            ids,
            fwd,
            back,
        }
    }

    /// 要素ごとの面の範囲を与えて（呼ぶ側で計算済みのとき）
    pub fn with_spans(
        c: &Combo,
        rows: Vec<FaceRow>,
        spans: Vec<Option<[usize; 2]>>,
        fwd: Vec<(String, Vec<[usize; 2]>)>,
        back: Vec<(String, Vec<[usize; 2]>)>,
    ) -> FaceMap {
        FaceMap {
            rows,
            spans,
            ids: c.span_ids(),
            fwd,
            back,
        }
    }

    /// 面 j を含む要素（経路に沿った番号）
    pub fn elem_at(&self, j: usize) -> Option<usize> {
        self.spans
            .iter()
            .position(|s| s.is_some_and(|s| s[0] <= j && j <= s[1]))
    }

    /// 面 j の要素と、要素の面の番号（座標ブレークを除く）
    pub fn face_of(&self, j: usize) -> Option<(usize, usize)> {
        let k = self.elem_at(j)?;
        let a = self.spans[k]?[0];
        if !self.rows.get(j).is_some_and(|r| !r.cb) {
            return None;
        }
        Some((k, self.rel(a, j)))
    }

    /// 面 a から j の前までの、座標ブレークでない面の数
    fn rel(&self, a: usize, j: usize) -> usize {
        (a..j).filter(|&i| !self.rows[i].cb).count()
    }

    /// 面 j が要素の往路の範囲の外で、同じ要素のブロックを往路でもう一度通る範囲か復路の範囲（範囲の面を往路の逆の順に
    /// 通る）にあれば、同じ面の往路の行。座標ブレークの行・範囲の中の行・どの要素にも無い行は None
    pub fn pass_row(&self, j: usize) -> Option<PassRow> {
        let rows = &self.rows;
        if !rows.get(j).is_some_and(|r| !r.cb)
            || self.spans.iter().flatten().any(|s| s[0] <= j && j <= s[1])
        {
            return None;
        }
        let faces = |r: [usize; 2]| -> Vec<usize> {
            (r[0]..=r[1].min(rows.len().saturating_sub(1)))
                .filter(|&i| !rows[i].cb)
                .collect()
        };
        let runs = |v: &[(String, Vec<[usize; 2]>)], id: &str| -> Vec<[usize; 2]> {
            v.iter()
                .filter(|(n, _)| n == id)
                .flat_map(|(_, r)| r.iter().copied())
                .filter(|r| r[0] <= j && j <= r[1])
                .collect()
        };
        for (k, id) in self.ids.iter().enumerate() {
            let Some(s) = self.spans.get(k).copied().flatten() else {
                continue;
            };
            if id.is_empty() {
                continue;
            }
            let own = faces(s);
            if let Some(r) = runs(&self.fwd, id).first() {
                let i = faces(*r).iter().position(|&x| x == j)?;
                return Some(PassRow {
                    own: *own.get(i)?,
                    prev: None,
                    back: false,
                });
            }
            if let Some(r) = runs(&self.back, id).first() {
                let f = faces(*r);
                let q = f.iter().position(|&x| x == j)?;
                let i = f.len() - 1 - q;
                return Some(PassRow {
                    own: *own.get(i)?,
                    prev: i.checked_sub(1).and_then(|p| own.get(p).copied()),
                    back: true,
                });
            }
        }
        None
    }
}

/// 往路の 2 回目以降・復路の行を、要素の往路の範囲の面の行へ写したもの（[`FaceMap::pass_row`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassRow {
    /// 同じ面の往路（要素の範囲）の行
    pub own: usize,
    /// 復路の行の後ろの媒質・間隔を持つ往路の行（往路の 1 つ前の面。要素の最初の面なら None）
    pub prev: Option<usize>,
    /// 復路の行
    pub back: bool,
}

impl PassRow {
    /// 欄 field を書く往路の行（復路の行の媒質・間隔は 1 つ前の面）。書けなければ None
    pub fn row_for(&self, field: &str) -> Option<usize> {
        if self.back && matches!(field, "t" | "material" | "dn" | "disp") {
            self.prev
        } else {
            Some(self.own)
        }
    }
}

/// [`Combo::surface_fields`] の結果
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FaceEdit {
    /// 知らせ（往路・復路のほかの通りにも当たる、など）
    pub notes: Vec<String>,
}

impl Combo {
    /// 組合せを組んだ系の面 j の値 fields を、組合せの要素に当てる（往路の 2 回目以降・復路の行は、同じ面の往路の行へ書く）。
    /// solved は面の行と値の名前から、ソルブ・ピックアップで決まっていて変えられない理由。当てられなければ理由の誤りで、
    /// そのときは組合せを変えない
    pub fn surface_fields(
        &mut self,
        m: &FaceMap,
        j: usize,
        fields: Map<String, Value>,
        solved: &dyn Fn(usize, &str) -> Option<String>,
    ) -> Result<FaceEdit, String> {
        let mut out = FaceEdit::default();
        let mut to: Vec<(usize, String, Value)> = Vec::new();
        match m.pass_row(j) {
            None => to.extend(fields.into_iter().map(|(k, v)| (j, k, v))),
            Some(p) => {
                for (key, value) in fields {
                    let row = p.row_for(&key).ok_or_else(|| {
                        tr("On the return pass, the medium and spacing after the first surface of an element are those in front of it (change them there)").to_string()
                    })?;
                    let last = m.spans.iter().flatten().any(|s| s[1] == row);
                    if !p.back && key == "t" && last {
                        return Err(
                            tr("Change the spacing after an element on its first pass").into()
                        );
                    }
                    // 復路の間隔は往路と符号が逆
                    let value = match (p.back, key.as_str(), value.as_f64()) {
                        (true, "t", Some(t)) => Value::from(-t),
                        _ => value,
                    };
                    to.push((row, key, value));
                }
                out.notes.push(
                    tr("The value also applies to the other passes through the element").into(),
                );
            }
        }
        let n = to.len();
        let fields: Vec<(usize, &str, &Value)> =
            to.iter().map(|(r, k, v)| (*r, k.as_str(), v)).collect();
        if n > 1 {
            self.reshape_alone(m, &fields)?;
        }
        if let Some(why) = to.iter().find_map(|(row, k, _)| solved(*row, k)) {
            return Err(why);
        }
        let mut c = self.clone();
        for (row, key, value) in to {
            c.system_face(m, row, &key, value)?;
        }
        *self = c;
        Ok(out)
    }

    /// 組合せの系の面 j の値 key を、組合せの要素に当てる（要素の最後の面の厚さは後の空気、ほかは要素の中身か面の上書き）。
    /// 往路の 2 回目以降・復路の行の写し替えとソルブの確かめはしない（[`Combo::surface_fields`]）
    pub fn system_face(
        &mut self,
        m: &FaceMap,
        j: usize,
        key: &str,
        value: Value,
    ) -> Result<(), String> {
        let rows = &m.rows;
        let cannot = || tr("This value cannot be changed here").to_string();
        let row = rows.get(j).ok_or_else(cannot)?;
        let k = m.elem_at(j);
        let x = value.as_f64();
        match (k, key, x) {
            // 前の絞りの厚さ = 絞りから最初の要素まで
            (None, "t", Some(x)) if x >= 0.0 && row.stop => self.stop_gap = x,
            (Some(k), "t", Some(x)) if m.spans[k].is_some_and(|s| s[1] == j) => {
                // 要素の最後の面の厚さ = 後の空気（鏡の後は符号が逆）
                let air = if row.t < 0.0 { -x } else { x };
                if air < 0.0 {
                    return Err(tr("The spacing must be 0 or more").into());
                }
                *self.gap_after(k).ok_or_else(cannot)? = air;
            }
            (Some(k), "material", _) if self.material_reshapes(m, k, j, &value) => {
                // 面の並びにガラスを入れる・自作の玉の中を空気にする: 要素を玉と面の並びに分け直す（11/16 masa 決定）
                let a = m.spans[k].map(|s| s[0]).unwrap_or(j);
                let rel = m.rel(a, j);
                let glass = value
                    .as_str()
                    .map(str::trim)
                    .unwrap_or_default()
                    .to_string();
                if glass.is_empty() {
                    self.glass_out_of_lens(k, rel)?;
                } else {
                    self.glass_into_surfaces(k, rel, &glass)?;
                }
            }
            (Some(k), _, _) => {
                let a = m.spans[k].map(|s| s[0]).unwrap_or(j);
                let rel = m.rel(a, j);
                if let Some(p) = self.el_mut(k) {
                    p.write_face(rel, key, value);
                }
            }
            _ => return Err(cannot()),
        }
        Ok(())
    }

    /// 面の値の変更の並び（系の面の番号・値の名前・値）に、要素を分け直す硝材の変更（[`Combo::material_reshapes`]）が
    /// あれば誤り（分け直すと要素の番号と面の範囲が変わり、続く値が別の要素に当たるので、分け直しは 1 つの値だけで）
    pub fn reshape_alone(
        &self,
        m: &FaceMap,
        changes: &[(usize, &str, &Value)],
    ) -> Result<(), String> {
        let reshape = changes.iter().any(|(j, key, v)| {
            *key == "material"
                && m.elem_at(*j)
                    .is_some_and(|k| self.material_reshapes(m, k, *j, v))
        });
        if reshape && changes.len() > 1 {
            return Err(tr("A glass change that splits an element must be made alone (change the other values separately)").into());
        }
        Ok(())
    }

    /// 硝材の変更が要素の分け直しになるか: 面の並びにガラスを入れる、または自作の玉の最後でない面の後を空気にする
    pub fn material_reshapes(&self, m: &FaceMap, k: usize, j: usize, value: &Value) -> bool {
        let air = value.as_str().is_none_or(|g| g.trim().is_empty());
        let last = m.spans[k].is_some_and(|s| s[1] == j);
        match self.el(k).map(|p| p.kind) {
            Some(ElemKind::Surfaces) => !air,
            Some(ElemKind::Lens) => air && !last,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(
        rows: Vec<FaceRow>,
        fwd: Vec<(String, Vec<[usize; 2]>)>,
        back: Vec<(String, Vec<[usize; 2]>)>,
    ) -> FaceMap {
        FaceMap {
            rows,
            spans: vec![Some([1, 3])],
            ids: vec!["L".to_string()],
            fwd,
            back,
        }
    }

    /// 座標ブレークの行は要素の面に数えない
    #[test]
    fn face_of_skips_cb_rows() {
        let mut rows = vec![FaceRow::default(); 5];
        rows[2].cb = true;
        let m = map(rows, Vec::new(), Vec::new());
        assert_eq!(m.face_of(3), Some((0, 1)));
        assert_eq!(m.face_of(2), None);
        assert_eq!(m.face_of(4), None);
    }

    /// 復路の行は同じ面の往路の行へ、後ろの媒質・間隔は往路の 1 つ前の面の行へ。往路の 2 回目は同じ番号の面
    #[test]
    fn later_pass_rows_map_to_the_element_span() {
        // 物体・玉 L（面 1〜3）・鏡 4・復路の L（5〜7）・像。L の往路の 2 回目に見立てた範囲 8〜10
        let mut rows = vec![FaceRow::default(); 12];
        rows[9].cb = true;
        let back = vec![("L".to_string(), vec![[5, 7]])];
        let m = map(rows.clone(), Vec::new(), back);
        assert_eq!(m.pass_row(2), None, "範囲の中");
        assert_eq!(m.pass_row(4), None, "鏡");
        assert_eq!(
            m.pass_row(5),
            Some(PassRow {
                own: 3,
                prev: Some(2),
                back: true
            })
        );
        let first = m.pass_row(7).unwrap();
        assert_eq!(
            first,
            PassRow {
                own: 1,
                prev: None,
                back: true
            }
        );
        assert_eq!(first.row_for("r"), Some(1));
        assert_eq!(first.row_for("t"), None);
        assert_eq!(m.pass_row(6).unwrap().row_for("material"), Some(1));
        let fwd = vec![("L".to_string(), vec![[1, 3], [8, 10]])];
        let m = map(rows, fwd, Vec::new());
        assert_eq!(m.pass_row(9), None, "座標ブレーク");
        assert_eq!(
            m.pass_row(10),
            Some(PassRow {
                own: 2,
                prev: None,
                back: false
            })
        );
        assert_eq!(m.pass_row(10).unwrap().row_for("t"), Some(2));
    }
}
