//! レンズデータの表で変えた面の値を、要素の中身に書く（文書モデル）。中身が面そのものの要素（自作の玉・
//! 平板・鏡・絞り・面の並び）は欄を書き換え（平板の半径は 2 面で 1 つの欄なので面ごとには上書き）、中身を変えない要素（カタログの玉・.zmx の玉・取り込み・BS・書けない
//! ブロック）と、欄で書けない値だけ面の上書き（`edits`）にする

use super::*;

/// 面の曲率半径の値（数・null・{"$f": "inf"}）。平面は 0
fn radius_of(v: &Value) -> Option<f64> {
    match v {
        Value::Null => Some(0.0),
        Value::Object(o) => match o.get("$f").and_then(Value::as_str) {
            Some("inf" | "-inf") => Some(0.0),
            _ => None,
        },
        _ => v.as_f64().map(|r| if r.is_finite() { r } else { 0.0 }),
    }
}

/// 面の表の 1 行に値 key を書く。書けたか
fn write_row(row: &mut SurfRow, key: &str, v: &Value, sign: f64) -> bool {
    // 欄で値を変えられない面（Zernike・Grid Sag など）は、どの値も上書きにする
    if row.special() {
        return false;
    }
    // クリア半径は標準でない面（偏光子・波長板・Jones）の行にも書く（数も auto も同じ所に）
    if key == "semi" {
        return write_semi(row, v);
    }
    if row.kind != SurfKind::Standard {
        return false;
    }
    match key {
        "r" => radius_of(v).map(|r| row.radius = sign * r).is_some(),
        // 曲率（0 は平面: 半径 0 の約束）
        "c" => v
            .as_f64()
            .map(|c| row.radius = if c == 0.0 { 0.0 } else { sign / c })
            .is_some(),
        "k" => v.as_f64().map(|k| row.conic = k).is_some(),
        "semi_auto" => v.as_bool().map(|b| row.semi_auto = b).is_some(),
        // 欄の無い SurfSpec の値（more）。空にすると外す
        "comment" | "coating" => match v {
            Value::String(t) => {
                set_more(row, key, (!t.is_empty()).then(|| json!(t)));
                true
            }
            Value::Null => {
                set_more(row, key, None);
                true
            }
            _ => false,
        },
        // 偶数次非球面の係数（反転した玉では形が逆なので符号も逆。標準面の形のときだけ）
        "asph" if row.more.get("shape").is_none() => match v {
            Value::Array(a) => {
                let Some(c) = a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>() else {
                    return false;
                };
                let c: Vec<f64> = c.iter().map(|x| sign * x).collect();
                set_more(row, "asph", c.iter().any(|x| *x != 0.0).then(|| json!(c)));
                true
            }
            Value::Null => {
                set_more(row, "asph", None);
                true
            }
            _ => false,
        },
        _ => false,
    }
}

/// 面の行のクリア半径を書く: 数なら固定、"auto" なら自動（数を書いたときと同じく行に書く）
fn write_semi(row: &mut SurfRow, v: &Value) -> bool {
    if v == "auto" {
        row.semi_auto = true;
        return true;
    }
    v.as_f64()
        .filter(|s| *s >= 0.0)
        .map(|s| {
            row.semi = s;
            row.semi_auto = false;
        })
        .is_some()
}

/// more の鍵 k を v にする（None なら外す）
fn set_more(row: &mut SurfRow, k: &str, v: Option<Value>) {
    match v {
        Some(v) => {
            row.more.insert(k.into(), v);
        }
        None => {
            row.more.remove(k);
        }
    }
}

/// 面の後の値（厚さ・ガラス）を行に書く。書けたか
fn write_after(row: &mut SurfRow, key: &str, v: &Value) -> bool {
    if row.special() {
        return false;
    }
    match key {
        "t" => v.as_f64().map(|t| row.t = t).is_some(),
        "material" => match v {
            Value::Null => {
                row.glass.clear();
                true
            }
            Value::String(s) => {
                row.glass = s.trim().to_string();
                true
            }
            _ => false,
        },
        _ => false,
    }
}

impl Pick {
    /// 面の値の上書きを足す（同じ面・同じ値の前の上書きは置き換える）
    pub fn set_edit(&mut self, surface: usize, field: &str, value: Value) {
        self.with_edits(|v| {
            v.retain(|e| !(e.surface == surface && e.field == field));
            v.push(SurfEdit {
                surface,
                field: field.into(),
                value,
            });
        });
    }

    /// 状態 n の面 surface の値 field の上書き（多重構成の表の面の行）
    pub fn state_edit(&self, n: &str, surface: usize, field: &str) -> Option<&Value> {
        self.state_edits
            .get(n)?
            .iter()
            .find(|e| e.surface == surface && e.field == field)
            .map(|e| &e.value)
    }

    /// 基本の面 surface の値 field の上書き
    pub fn base_edit(&self, surface: usize, field: &str) -> Option<Value> {
        self.edits()
            .into_iter()
            .find(|e| e.surface == surface && e.field == field)
            .map(|e| e.value)
    }

    /// 状態 n の面 surface の値 field を value にする（同じ面・同じ値の上書きは置き換える）
    pub fn set_state_edit(&mut self, n: &str, surface: usize, field: &str, value: Value) {
        let v = self.state_edits.entry(n.to_string()).or_default();
        v.retain(|e| !(e.surface == surface && e.field == field));
        v.push(SurfEdit {
            surface,
            field: field.into(),
            value,
        });
        // 面の数え方の印（並びが変わったら外す、[`Pick::drop_stale_edits`]）
        if self.edits_for.is_empty() {
            self.edits_for = self.surf_sig();
        }
    }

    /// 状態 n の面 surface の値 field の上書きをやめる（基本の値に戻す）
    pub fn clear_state_edit(&mut self, n: &str, surface: usize, field: &str) {
        if let Some(v) = self.state_edits.get_mut(n) {
            v.retain(|e| !(e.surface == surface && e.field == field));
            if v.is_empty() {
                self.state_edits.remove(n);
            }
        }
    }

    /// 状態 n で使う面の上書き: 基本の上書きに状態の上書きを重ねたもの（状態の上書きが無ければ None）。
    /// プロジェクトの状態の set の surface_edits（ブロックの surface_edits を丸ごと置き換える）
    pub fn edits_in(&self, n: &str) -> Option<Vec<SurfEdit>> {
        let own = self.state_edits.get(n).filter(|v| !v.is_empty())?;
        let mut out: Vec<SurfEdit> = self
            .edits()
            .into_iter()
            .filter(|e| {
                !own.iter()
                    .any(|o| o.surface == e.surface && o.field == e.field)
            })
            .collect();
        out.extend(own.iter().cloned());
        Some(out)
    }

    /// 要素の面 rel（座標ブレークを除いた番号、系の並びの向き）の値 key を変える。中身に書けなければ面の上書き。
    /// 上書きでも書けない値（カタログの玉・取り込みの面を、上書きで書けない種類にするなど）は誤りで、何も変えない
    pub fn write_face(&mut self, rel: usize, key: &str, value: Value) -> Result<(), String> {
        if self.write_source(rel, key, &value) {
            // 中身に書いた値を、前の上書きが隠さないように（クリア半径は固定・自動の上書きも）
            let same = |f: &str| f == key || (key == "semi" && f == "semi_auto");
            self.with_edits(|v| v.retain(|e| !(e.surface == rel && same(&e.field))));
        } else {
            let e = SurfEdit {
                surface: rel,
                field: key.to_string(),
                value: value.clone(),
            };
            if let Err(why) = crate::combo_tree::edit_set(&e) {
                return Err(crate::i18n::trf(
                    "{}: this element keeps its contents; unlock it and make it a custom lens to change this",
                    &[&why],
                ));
            }
            self.set_edit(rel, key, value);
        }
        Ok(())
    }

    /// 前に保存した面の上書きのうち、中身に書けるものを中身に移す（開いたとき。前は自作の玉の値も上書きだった）
    pub fn bake_edits(&mut self) {
        if !self.has_edits() {
            return;
        }
        let edits = self.edits();
        let mut keep = Vec::new();
        for e in edits {
            if !self.write_source(e.surface, &e.field, &e.value) {
                keep.push(e);
            }
        }
        self.set_edits(&keep);
        // 面の数え方の印（自作の玉は面の表にすると変わる）
        self.edits_for = if keep.is_empty() && self.ops().is_empty() {
            String::new()
        } else {
            self.surf_sig()
        };
    }

    /// 中身（種類ごとの欄）に書く。書けたか
    fn write_source(&mut self, rel: usize, key: &str, v: &Value) -> bool {
        // 座標ブレークの値は上書きで持つ
        if key.starts_with(crate::combo_tree::CB_FIELD) {
            return false;
        }
        match self.kind {
            ElemKind::Lens => self.write_lens(rel, key, v),
            ElemKind::Surfaces => {
                // 面の並びの面 rel は、座標ブレークを除いて数えた rel 番目の行（向きは変えない）
                let mut rows = self.surf_rows();
                let n = rows.len();
                let Some(i) = (0..n)
                    .filter(|&i| rows[i].kind != SurfKind::Coordbrk)
                    .nth(rel)
                else {
                    return false;
                };
                let row = &mut rows[i];
                // 面の並びは空気中だけ（ガラスは書かない）。最後の面の後は要素の後の空気。偏光子・波長板・Jones の
                // 面は厚さ・半径だけ（形は持てない）。種類ごとの値は要素の設定欄で
                let ok = match key {
                    "t" => i + 1 < n && write_after(row, key, v),
                    _ => write_row(row, key, v, 1.0),
                };
                if ok {
                    self.set_surf_rows(&rows);
                }
                ok
            }
            ElemKind::Plate => match (rel, key) {
                (0, "t") => v
                    .as_f64()
                    .map(|t| {
                        let c = self.custom();
                        self.set_custom(&CustomLens { t, ..c })
                    })
                    .is_some(),
                (0, "material") => v
                    .as_str()
                    .map(|g| {
                        let c = self.custom();
                        let glass = g.trim().to_string();
                        self.set_custom(&CustomLens { glass, ..c })
                    })
                    .is_some(),
                _ => false,
            },
            // 行で書いた鏡（Zernike など）は欄を使わないので、面の上書きに回す
            ElemKind::Mirror
                if self.mirror_shaped().is_some() || self.mirror_source().is_some() =>
            {
                false
            }
            ElemKind::Mirror => match (rel, key) {
                (0, "r") => radius_of(v)
                    .map(|r| {
                        let m = self.mirror();
                        self.set_mirror(MirrorData { radius: r, ..m })
                    })
                    .is_some(),
                (0, "k") => v
                    .as_f64()
                    .map(|k| {
                        let m = self.mirror();
                        self.set_mirror(MirrorData { conic: k, ..m })
                    })
                    .is_some(),
                (0, "semi") => v
                    .as_f64()
                    .filter(|s| *s >= 0.0)
                    .map(|s| self.set_semi(s))
                    .is_some(),
                _ => false,
            },
            ElemKind::Stop => match (rel, key) {
                (0, "semi") => v
                    .as_f64()
                    .filter(|s| *s > 0.0)
                    .map(|s| self.set_semi(s))
                    .is_some(),
                _ => false,
            },
            _ => false,
        }
    }

    /// 自作の玉の面に書く。反転した玉は、系の面 rel が面の表の後ろから rel 番目（半径の符号も逆）
    fn write_lens(&mut self, rel: usize, key: &str, v: &Value) -> bool {
        let mut rows = self.lens_rows();
        let n = rows.len();
        if rel >= n {
            return false;
        }
        let (face, sign) = if self.reversed() {
            (n - 1 - rel, -1.0)
        } else {
            (rel, 1.0)
        };
        let ok = match key {
            // 面の後の値: 反転した玉では、系の面 rel の後は表の面 face の前（face−1 の後）
            "t" | "material" => {
                let after = if self.reversed() {
                    face.checked_sub(1)
                } else {
                    Some(face)
                };
                // 最後の面の後は要素の後の空気（呼ぶ側で扱う）。玉の中の空気（ガラスを空に）は玉のブロックに書けない
                // ので面の上書きのまま（前と同じく系の上で空気になる）
                let air = key == "material" && v.as_str().is_none_or(|g| g.trim().is_empty());
                match after.filter(|&i| i + 1 < n && !air) {
                    Some(i) => write_after(&mut rows[i], key, v),
                    None => false,
                }
            }
            _ => write_row(&mut rows[face], key, v, sign),
        };
        if !ok {
            return false;
        }
        self.set_lens_rows(&rows);
        true
    }
}

impl Pick {
    /// 要素に面を足す（レンズデータの表の挿入）。pos は系の並びの向きで、足す面の前にある要素の面の数
    /// （座標ブレークを除く）。足した面は厚さ 0 の平面で、前後と同じ媒質にするので系は変わらない
    fn insert_rows(&mut self, pos: usize) -> Result<(), String> {
        match self.kind {
            ElemKind::Lens => {
                let mut rows = self.lens_rows();
                let n = rows.len();
                if pos > n {
                    return Err(tr("Surface outside the combination elements").into());
                }
                let at = if self.reversed() { n - pos } else { pos };
                // 足した面は厚さ 0。玉の中は前の面の後のガラスの平面。両端は端の面の形を写し、端の面は同じガラスの
                // 間の面（屈折しない）になる（玉のブロックは面の間にガラスが要るので空気は挟めない）
                let mut new = SurfRow {
                    semi: rows[at.min(n - 1)].semi,
                    semi_auto: rows[at.min(n - 1)].semi_auto,
                    ..Default::default()
                };
                if at == 0 {
                    new.radius = rows[0].radius;
                    new.conic = rows[0].conic;
                    new.glass = rows[0].glass.clone();
                    rows.insert(0, new);
                } else if at == n {
                    new.radius = rows[n - 1].radius;
                    new.conic = rows[n - 1].conic;
                    rows[n - 1].glass = rows[n - 2].glass.clone();
                    rows[n - 1].t = 0.0;
                    rows.push(new);
                } else {
                    new.glass = rows[at - 1].glass.clone();
                    rows.insert(at, new);
                }
                self.set_lens_rows(&rows);
                Ok(())
            }
            ElemKind::Surfaces => {
                let mut rows = self.surf_rows();
                let at = (0..rows.len())
                    .filter(|&i| rows[i].kind != SurfKind::Coordbrk)
                    .nth(pos)
                    .unwrap_or(rows.len());
                rows.insert(at, SurfRow::default());
                self.set_surf_rows(&rows);
                Ok(())
            }
            _ => Err(tr(
                "Surfaces can be added or removed only in a custom lens or a surface list",
            )
            .into()),
        }
    }

    /// 要素の面 rel（系の並びの向き、座標ブレークを除く）を消す（レンズデータの表の削除）
    fn delete_rows(&mut self, rel: usize) -> Result<(), String> {
        match self.kind {
            ElemKind::Lens => {
                let mut rows = self.lens_rows();
                let n = rows.len();
                if n <= 2 {
                    return Err(tr("A lens needs at least 2 surfaces").into());
                }
                if rel >= n {
                    return Err(tr("Surface outside the combination elements").into());
                }
                let at = if self.reversed() { n - 1 - rel } else { rel };
                rows.remove(at);
                // 最後の面の後は空気（要素の後の空気）
                if let Some(last) = rows.last_mut() {
                    last.glass.clear();
                }
                self.set_lens_rows(&rows);
                Ok(())
            }
            ElemKind::Surfaces => {
                let mut rows = self.surf_rows();
                let i = (0..rows.len())
                    .filter(|&i| rows[i].kind != SurfKind::Coordbrk)
                    .nth(rel)
                    .ok_or_else(|| tr("Surface outside the combination elements").to_string())?;
                if rows.len() <= 1 {
                    return Err(tr("A surface list needs at least 1 surface").into());
                }
                rows.remove(i);
                self.set_surf_rows(&rows);
                Ok(())
            }
            _ => Err(tr(
                "Surfaces can be added or removed only in a custom lens or a surface list",
            )
            .into()),
        }
    }
}

impl Pick {
    /// 面を足す（[`Self::insert_rows`]）。この要素の面の上書き・絞り・ソルブ・ピックアップは番号をずらして残す
    pub fn insert_face(&mut self, pos: usize) -> Result<(), String> {
        let n = self.lens_rows().len();
        self.insert_rows(pos)?;
        self.shift_faces(&|i| Some(if i >= pos { i + 1 } else { i }));
        // 玉の端に足すと、空気との境目は足した面に移る。端の面の膜の上書きも新しい端の面へ（透過・偏光を変えない）
        if self.kind == ElemKind::Lens && (pos == 0 || pos == n) {
            let (from, to) = if pos == 0 { (1, 0) } else { (n - 1, n) };
            self.with_edits(|v| {
                for e in v.iter_mut() {
                    if e.surface == from && e.field == "coating" {
                        e.surface = to;
                    }
                }
            });
        }
        Ok(())
    }

    /// 面を消す（[`Self::delete_rows`]）。消した面の上書き・操作は外し、後ろの面の番号を詰める
    pub fn delete_face(&mut self, rel: usize) -> Result<(), String> {
        self.delete_rows(rel)?;
        self.shift_faces(&|i| match i.cmp(&rel) {
            std::cmp::Ordering::Less => Some(i),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(i - 1),
        });
        Ok(())
    }

    /// この要素の面（座標ブレークを除く番号）を map で付け替える。None になった面の上書き・操作は外す
    pub fn shift_faces(&mut self, map: &dyn Fn(usize) -> Option<usize>) {
        let remap = |v: &mut Vec<SurfEdit>| {
            // 座標ブレークの上書きは座標ブレークの番号なので面の付け替えでは変えない
            v.retain_mut(|e| match map(e.surface) {
                _ if e.field.starts_with(crate::combo_tree::CB_FIELD) => true,
                Some(i) => {
                    e.surface = i;
                    true
                }
                None => false,
            })
        };
        self.with_edits(|v| remap(v));
        for v in self.state_edits.values_mut() {
            remap(v);
        }
        self.state_edits.retain(|_, v| !v.is_empty());
        self.shift_face_picks(map);
        self.set_stop(self.stop().and_then(map));
        self.state_stop.retain(|_, i| match map(*i) {
            Some(j) => {
                *i = j;
                true
            }
            None => false,
        });
        let own = |r: &mut BlockRef| match r {
            BlockRef::Sys(Ref::Index(i)) => map(*i).map(|j| *i = j).is_some(),
            _ => true,
        };
        if let Some(o) = self.ops_mut() {
            o.retain_mut(|o| map_refs(o, &own));
        }
        // 面の数え方の印も今の並びに（印が古いと、開いたときに上書きを外してしまう）
        if !self.edits_for.is_empty() {
            self.edits_for = self.surf_sig();
        }
    }
}

/// 面の並びの行を付け替えた（足す・消す・種類を変える）ときの、面（座標ブレークを除く番号）と座標ブレーク
/// （座標ブレークだけの番号）の付け替え。添字は前の番号、値は後の番号（無くなれば None）
#[derive(Debug, Clone, PartialEq)]
pub struct RowRemap {
    pub face: Vec<Option<usize>>,
    pub cb: Vec<Option<usize>>,
}

impl RowRemap {
    /// old・new は前と後の行ごとの座標ブレークか、row は前の行 → 後の行。種類が変わった行は無くなる
    pub fn of(old: &[bool], new: &[bool], row: &dyn Fn(usize) -> Option<usize>) -> RowRemap {
        let index =
            |kinds: &[bool], r: usize| kinds[..r].iter().filter(|&&c| c == kinds[r]).count();
        let mut out = RowRemap {
            face: Vec::new(),
            cb: Vec::new(),
        };
        for (r, &c) in old.iter().enumerate() {
            let to = row(r)
                .filter(|&n| new.get(n) == Some(&c))
                .map(|n| index(new, n));
            if c {
                out.cb.push(to);
            } else {
                out.face.push(to);
            }
        }
        out
    }

    /// 番号が変わらない
    pub fn is_identity(&self) -> bool {
        let same = |v: &[Option<usize>]| v.iter().enumerate().all(|(i, x)| *x == Some(i));
        same(&self.face) && same(&self.cb)
    }

    pub fn face_of(&self, i: usize) -> Option<usize> {
        self.face.get(i).copied().flatten()
    }

    pub fn cb_of(&self, i: usize) -> Option<usize> {
        self.cb.get(i).copied().flatten()
    }
}

impl Pick {
    /// 面の並びの行ごとの座標ブレークか
    pub fn cb_rows(&self) -> Vec<bool> {
        self.surf_rows()
            .iter()
            .map(|r| r.kind == SurfKind::Coordbrk)
            .collect()
    }

    /// 面の並びの行を足した（add）・消した（del）・種類を変えた後に、前の行の種類 before から番号を付け替える。
    /// 変わったらその付け替え
    pub fn rows_changed(
        &mut self,
        before: &[bool],
        add: Option<usize>,
        del: Option<usize>,
    ) -> Option<RowRemap> {
        let row = |r: usize| -> Option<usize> {
            match (add, del) {
                (Some(i), _) => Some(r + usize::from(r >= i)),
                (_, Some(i)) => (r != i).then(|| r - usize::from(r > i)),
                _ => Some(r),
            }
        };
        let m = RowRemap::of(before, &self.cb_rows(), &row);
        if m.is_identity() {
            return None;
        }
        self.shift_rows(&m);
        Some(m)
    }

    /// この要素の面・座標ブレークの番号を m で付け替える（上書き・ピックアップ・絞り・自分の面の操作）。
    /// ほかの要素からの参照は [`Combo::shift_block_refs`]・[`Combo::shift_block_cb_refs`]
    pub fn shift_rows(&mut self, m: &RowRemap) {
        self.shift_faces(&|i| m.face_of(i));
        let remap = |v: &mut Vec<SurfEdit>| {
            v.retain_mut(|e| {
                if !e.field.starts_with(crate::combo_tree::CB_FIELD) {
                    return true;
                }
                match m.cb_of(e.surface) {
                    Some(i) => {
                        e.surface = i;
                        true
                    }
                    None => false,
                }
            })
        };
        self.with_edits(|v| remap(v));
        for v in self.state_edits.values_mut() {
            remap(v);
        }
        self.state_edits.retain(|_, v| !v.is_empty());
        self.shift_cb_picks(&|i| m.cb_of(i));
    }
}

/// 操作の面を f で書き換える。f が false を返した面があれば false（その操作は外す）
fn map_refs(o: &mut SurfaceOp, f: &dyn Fn(&mut BlockRef) -> bool) -> bool {
    match o {
        SurfaceOp::AddMacroSolve(s) => f(&mut s.surface),
        SurfaceOp::AddSolve(s) => f(&mut s.surface) && s.other.as_mut().is_none_or(f),
        SurfaceOp::AddPickup(s) => f(&mut s.dst) && f(&mut s.src),
        SurfaceOp::RemoveSolve { surface, .. } => f(surface),
        SurfaceOp::RemoveMacroSolve { surface, .. } => f(surface),
        SurfaceOp::RemovePickup { dst, .. } => f(dst),
    }
}

impl Combo {
    /// 要素 id の面を map で付け替えたとき、ほかの要素の操作（{"block": id, "surface": i}）も合わせる
    pub fn shift_block_refs(&mut self, id: &str, map: &dyn Fn(usize) -> Option<usize>) {
        fn walk(ps: &mut [Pick], f: &dyn Fn(&mut BlockRef) -> bool) {
            for p in ps {
                if let Some(o) = p.ops_mut() {
                    o.retain_mut(|o| map_refs(o, f));
                }
                for b in p.ports.iter_mut() {
                    walk(&mut b.picks, f);
                }
            }
        }
        let f = |r: &mut BlockRef| match r {
            BlockRef::Block(b) if b.block == id && !b.coordbrk => {
                map(b.surface).map(|j| b.surface = j).is_some()
            }
            _ => true,
        };
        walk(&mut self.picks, &f);
        self.shift_glrs(id, false, map);
    }

    /// 大域座標の基準の面（`glrs` の {"block": id, "surface": i}、cb なら座標ブレーク）を map で付け替える。
    /// 面が無くなれば基準を既定（面 1）に戻す
    fn shift_glrs(&mut self, id: &str, cb: bool, map: &dyn Fn(usize) -> Option<usize>) {
        let Some(lensbench_project::SurfAt::Block(g)) = self.sys.glrs.as_mut() else {
            return;
        };
        if g.block != id || g.coordbrk != cb {
            return;
        }
        match map(g.surface) {
            Some(j) => g.surface = j,
            None => self.sys.glrs = None,
        }
    }

    /// 要素 id の座標ブレークを map で付け替えたとき、操作の座標ブレークの参照（coordbrk のブロックの面、自分のも）
    /// も合わせる
    pub fn shift_block_cb_refs(&mut self, id: &str, map: &dyn Fn(usize) -> Option<usize>) {
        fn walk(ps: &mut [Pick], f: &dyn Fn(&mut BlockRef) -> bool) {
            for p in ps {
                if let Some(o) = p.ops_mut() {
                    o.retain_mut(|o| map_refs(o, f));
                }
                for b in p.ports.iter_mut() {
                    walk(&mut b.picks, f);
                }
            }
        }
        let f = |r: &mut BlockRef| match r {
            BlockRef::Block(b) if b.block == id && b.coordbrk => {
                map(b.surface).map(|j| b.surface = j).is_some()
            }
            _ => true,
        };
        walk(&mut self.picks, &f);
        self.shift_glrs(id, true, map);
    }

    /// 要素 id の行を m で付け替えたとき、ほかの要素からの面・座標ブレークの参照を合わせる
    pub fn shift_row_refs(&mut self, id: &str, m: &RowRemap) {
        if id.is_empty() || m.is_identity() {
            return;
        }
        self.shift_block_refs(id, &|i| m.face_of(i));
        self.shift_block_cb_refs(id, &|i| m.cb_of(i));
    }
}

impl Combo {
    /// 要素（分岐の先も）の前に保存した面の上書きのうち、中身に書けるものを中身に移す（開いたとき）
    pub fn bake_edits(&mut self) {
        fn walk(ps: &mut [Pick]) {
            for p in ps {
                p.bake_edits();
                for b in p.ports.iter_mut() {
                    walk(&mut b.picks);
                }
            }
        }
        walk(&mut self.picks);
    }
}
