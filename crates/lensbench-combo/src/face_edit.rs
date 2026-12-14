//! 組合せの系の面の値の変更を、組合せの要素に当てる（GUI の面の表の編集と、serve の `set`・`edit` で同じ当て方）。
//!
//! 系の面の番号から要素と要素の面を引くのに、組んだ系の面の表の要るところ（[`FaceAt`]）と、要素のブロックの面の範囲
//! （serve の `blocks`）を使う。

#[cfg(feature = "combination")]
use crate::combo::Combo;
use crate::combo::ElemKind;
use crate::i18n::tr;
use serde_json::{Map, Value};

/// 組んだ系の面の表の 1 行のうち、要素への当て方に要るところ
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FaceAt {
    /// 座標ブレーク
    pub cb: bool,
    /// 絞り
    pub stop: bool,
    /// 次の面までの厚さ（鏡の後は負）
    pub t: f64,
    /// 鏡の面
    pub mirror: bool,
}

impl FaceMap {
    /// 系の面 j の値を、要素（ブロックを光が進む向き）の値に: j の前の鏡の数が奇数なら曲率・非球面の係数の符号、
    /// 鏡の面の後と合わせて奇数なら厚さの符号が逆（[`lensbench_project::surface_edit::signs_at`] と同じ）
    pub fn block_value(&self, j: usize, key: &str, v: Value) -> Value {
        let n = self.rows.iter().take(j).filter(|r| r.mirror).count();
        let sc = if n % 2 == 0 { 1.0 } else { -1.0 };
        let st = if self.rows.get(j).is_some_and(|r| r.mirror) {
            -sc
        } else {
            sc
        };
        let s = match key {
            "r" | "c" | "cx" | "asph" => sc,
            "t" => st,
            _ => 1.0,
        };
        if s == 1.0 {
            return v;
        }
        match v {
            Value::Number(_) => serde_json::json!(v.as_f64().unwrap_or(0.0) * s),
            Value::Array(a) => Value::Array(
                a.into_iter()
                    .map(|x| match x.as_f64() {
                        Some(f) => serde_json::json!(f * s),
                        None => x,
                    })
                    .collect(),
            ),
            x => x,
        }
    }
}

/// 組んだ系の面と組合せの要素の対応
#[derive(Debug, Clone, Default)]
pub struct FaceMap {
    pub rows: Vec<FaceAt>,
    /// 経路に沿った要素ごとの往路の面の範囲（[`crate::combo::spans_in`]）
    pub spans: Vec<Option<[usize; 2]>>,
    /// 要素のブロックの id（[`Combo::span_ids`]）
    pub ids: Vec<String>,
    /// serve の `blocks` の往路・復路の範囲
    pub fwd: Vec<(String, Vec<[usize; 2]>)>,
    pub back: Vec<(String, Vec<[usize; 2]>)>,
}

impl FaceMap {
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

/// [`FaceMap::route`] の結果
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FaceEdit {
    /// 知らせ（往路・復路のほかの通りにも当たる、など）
    pub notes: Vec<String>,
}

/// 面の表の値の変更の当て先（[`FaceMap::route`]。組合せに当てるのは [`Combo::apply_face_write`]、文書の操作に
/// するのは [`crate::doc_edit::face_ops`]）
#[derive(Debug, Clone, PartialEq)]
pub enum FaceWrite {
    /// 物体面（image でない）・像面の値。row_t は今の系の物体面の厚さ
    End {
        image: bool,
        j: usize,
        row_t: f64,
        fields: Map<String, Value>,
    },
    /// 前の絞りから最初の要素までの間隔
    StopGap(f64),
    /// 経路に沿った要素 k の後の空気（0 以上）
    Gap { k: usize, t: f64 },
    /// 要素 k の面 rel（座標ブレークを除く、系の並びの向き）の値。値はブロックを光が進む向きの符号
    Face {
        k: usize,
        rel: usize,
        key: String,
        value: Value,
    },
    /// 硝材の変更で要素を分け直す（glass が空なら自作の玉の中を空気に）
    Reshape { k: usize, rel: usize, glass: String },
}

/// 硝材の変更が要素の分け直しになるか（kind は要素 k の種類）: 面の並びにガラスを入れる、または自作の玉の最後で
/// ない面の後を空気にする
pub fn material_reshapes(
    kind: Option<ElemKind>,
    m: &FaceMap,
    k: usize,
    j: usize,
    value: &Value,
) -> bool {
    let air = value.as_str().is_none_or(|g| g.trim().is_empty());
    let last = m.spans[k].is_some_and(|s| s[1] == j);
    match kind {
        Some(ElemKind::Surfaces) => !air,
        Some(ElemKind::Lens) => air && !last,
        _ => false,
    }
}

impl FaceMap {
    /// 組んだ系の面 j の値 fields の当て先（往路の 2 回目以降・復路の行は、同じ面の往路の行へ）。solved は面の行と
    /// 値の名前から、ソルブ・ピックアップで決まっていて変えられない理由、kind は経路に沿った要素の種類。当てられ
    /// なければ理由の誤り
    pub fn route(
        &self,
        j: usize,
        fields: Map<String, Value>,
        solved: &dyn Fn(usize, &str) -> Option<String>,
        kind: &dyn Fn(usize) -> Option<ElemKind>,
    ) -> Result<(Vec<FaceWrite>, FaceEdit), String> {
        let m = self;
        let mut out = FaceEdit::default();
        // 物体面・像面はプロジェクトの object・image と物体距離
        let last = m.rows.len().saturating_sub(1);
        if j == 0 || (j == last && last > 0) {
            let row_t = m.rows.get(j).map_or(0.0, |r| r.t);
            let w = FaceWrite::End {
                image: j != 0,
                j,
                row_t,
                fields,
            };
            return Ok((vec![w], out));
        }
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
        if to.len() > 1 {
            let fields: Vec<(usize, &str, &Value)> =
                to.iter().map(|(r, k, v)| (*r, k.as_str(), v)).collect();
            m.reshape_alone(&fields, kind)?;
        }
        if let Some(why) = to.iter().find_map(|(row, k, _)| solved(*row, k)) {
            return Err(why);
        }
        let writes = to
            .into_iter()
            .map(|(row, key, value)| m.write_of(row, &key, value, kind))
            .collect::<Result<Vec<_>, _>>()?;
        Ok((writes, out))
    }

    /// 系の面 j の値 key の当て先（要素の最後の面の厚さは後の空気、ほかは要素の中身か面の上書き）。往路の 2 回目以降・
    /// 復路の行の写し替えとソルブの確かめはしない（[`FaceMap::route`]）
    pub fn write_of(
        &self,
        j: usize,
        key: &str,
        value: Value,
        kind: &dyn Fn(usize) -> Option<ElemKind>,
    ) -> Result<FaceWrite, String> {
        let m = self;
        let cannot = || tr("This value cannot be changed here").to_string();
        let row = m.rows.get(j).ok_or_else(cannot)?;
        let k = m.elem_at(j);
        let x = value.as_f64();
        Ok(match (k, key, x) {
            // 前の絞りの厚さ = 絞りから最初の要素まで
            (None, "t", Some(x)) if x >= 0.0 && row.stop => FaceWrite::StopGap(x),
            (Some(k), "t", Some(x)) if m.spans[k].is_some_and(|s| s[1] == j) => {
                // 要素の最後の面の厚さ = 後の空気（鏡の後は符号が逆）
                let t = if row.t < 0.0 { -x } else { x };
                if t < 0.0 {
                    return Err(tr("The spacing must be 0 or more").into());
                }
                FaceWrite::Gap { k, t }
            }
            (Some(k), "material", _) if material_reshapes(kind(k), m, k, j, &value) => {
                // 面の並びにガラスを入れる・自作の玉の中を空気にする: 要素を玉と面の並びに分け直す（11/16 masa 決定）
                let a = m.spans[k].map(|s| s[0]).unwrap_or(j);
                let glass = value
                    .as_str()
                    .map(str::trim)
                    .unwrap_or_default()
                    .to_string();
                FaceWrite::Reshape {
                    k,
                    rel: m.rel(a, j),
                    glass,
                }
            }
            (Some(k), _, _) => {
                let a = m.spans[k].map(|s| s[0]).unwrap_or(j);
                // 表の値は系の符号、要素の値はブロックを光が進む向きの符号
                FaceWrite::Face {
                    k,
                    rel: m.rel(a, j),
                    key: key.to_string(),
                    value: m.block_value(j, key, value),
                }
            }
            _ => return Err(cannot()),
        })
    }

    /// 面の値の変更の並び（系の面の番号・値の名前・値）に、要素を分け直す硝材の変更（[`material_reshapes`]）が
    /// あれば誤り（分け直すと要素の番号と面の範囲が変わり、続く値が別の要素に当たるので、分け直しは 1 つの値だけで）
    pub fn reshape_alone(
        &self,
        changes: &[(usize, &str, &Value)],
        kind: &dyn Fn(usize) -> Option<ElemKind>,
    ) -> Result<(), String> {
        let reshape = changes.iter().any(|(j, key, v)| {
            *key == "material"
                && self
                    .elem_at(*j)
                    .is_some_and(|k| material_reshapes(kind(k), self, k, *j, v))
        });
        if reshape && changes.len() > 1 {
            return Err(tr("A glass change that splits an element must be made alone (change the other values separately)").into());
        }
        Ok(())
    }
}

#[cfg(feature = "combination")]
impl Combo {
    /// 経路に沿った要素の種類（[`FaceMap::route`] の kind）
    pub fn elem_kind_at(&self, k: usize) -> Option<ElemKind> {
        self.el(k).map(|p| p.kind)
    }

    /// 当て先 w を組合せに当てる。当てられなければ誤り（途中まで変えていることがあるので、呼ぶ側は写しに当てる）
    pub fn apply_face_write(&mut self, w: FaceWrite) -> Result<(), String> {
        let cannot = || tr("This value cannot be changed here").to_string();
        match w {
            FaceWrite::End {
                image,
                j,
                row_t,
                fields,
            } => self.end_fields(image, j, row_t, fields)?,
            FaceWrite::StopGap(x) => *self.stop_gap_mut() = x,
            FaceWrite::Gap { k, t } => *self.gap_after(k).ok_or_else(cannot)? = t,
            FaceWrite::Reshape { k, rel, glass } if glass.is_empty() => {
                self.glass_out_of_lens(k, rel)?
            }
            FaceWrite::Reshape { k, rel, glass } => self.glass_into_surfaces(k, rel, &glass)?,
            FaceWrite::Face { k, rel, key, value } => {
                if let Some(p) = self.el_mut(k) {
                    p.write_face(rel, &key, value)?;
                }
            }
        }
        Ok(())
    }

    /// 組合せの系の面 j の値 key を、組合せの要素に当てる（[`FaceMap::write_of`] と [`Combo::apply_face_write`]）。
    /// 往路の 2 回目以降・復路の行の写し替えとソルブの確かめはしない
    pub fn system_face(
        &mut self,
        m: &FaceMap,
        j: usize,
        key: &str,
        value: Value,
    ) -> Result<(), String> {
        let w = m.write_of(j, key, value, &|k| self.elem_kind_at(k))?;
        self.apply_face_write(w)
    }
}
