//! 状態の面の上書き・絞り: プロジェクトの状態の set のブロックの `surface_edits`（ブロックの並びを丸ごと置き換える形）と
//! `stop`（状態の絞りの面）に持つ。要素の欄には持たない。基本の上書きを変えたときは
//! [`Combo::follow_base_edits`] で状態の並びの受け継いだ項目を合わせる

use super::*;
use crate::sys_parts::SysParts;

/// 値が同じか（数は 1 と 1.0 を同じに）
fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// ブロックの形の面の上書きの並びを、要素の上書き（面・名前・値）に開く
fn items_of(list: &Value) -> Vec<SurfEdit> {
    list.as_array()
        .into_iter()
        .flatten()
        .flat_map(|e| crate::combo_tree::edit_items(e).unwrap_or_default())
        .map(|(surface, field, value)| SurfEdit {
            surface,
            field,
            value,
        })
        .collect()
}

fn find<'a>(v: &'a [SurfEdit], surface: usize, field: &str) -> Option<&'a Value> {
    v.iter()
        .find(|e| e.surface == surface && e.field == field)
        .map(|e| &e.value)
}

/// 並び a と b が同じ項目を持つか（順は問わない）
fn same_items(a: &[SurfEdit], b: &[SurfEdit]) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|e| same(find(b, e.surface, &e.field), Some(&e.value)))
}

impl Combo {
    /// 場所 l の要素の、状態 n で使う面の上書きの並び（状態が持つ丸ごとの並び。持たなければ None）
    pub fn edits_in(&self, l: &[usize], n: &str) -> Option<Vec<SurfEdit>> {
        let id = self.elem_key(l)?;
        self.state_item(n, id, "surface_edits").map(items_of)
    }

    /// 場所 l の要素の、状態 n で変えた面 surface の値 field（基本の上書きと違う値だけ）
    pub fn state_edit(&self, l: &[usize], n: &str, surface: usize, field: &str) -> Option<Value> {
        let list = self.edits_in(l, n)?;
        let own = find(&list, surface, field)?;
        let base = self.get(l)?.base_edit(surface, field);
        (!same(Some(own), base.as_ref())).then(|| own.clone())
    }

    /// 場所 l の要素の、状態ごとの変えた面の上書き（基本の上書きと違う項目だけ。状態の名前 → 項目）
    pub fn state_edits(&self, l: &[usize]) -> BTreeMap<String, Vec<SurfEdit>> {
        let Some(p) = self.get(l) else {
            return BTreeMap::new();
        };
        let base = p.edits();
        self.state_list()
            .into_iter()
            .filter_map(|n| {
                let own: Vec<SurfEdit> = self
                    .edits_in(l, &n)?
                    .into_iter()
                    .filter(|e| !same(find(&base, e.surface, &e.field), Some(&e.value)))
                    .collect();
                (!own.is_empty()).then_some((n, own))
            })
            .collect()
    }

    /// 場所 l の要素の状態 n の面 surface の値 field を value に（状態の並びが無ければ基本の並びから始める）
    pub fn set_state_edit(
        &mut self,
        l: &[usize],
        n: &str,
        surface: usize,
        field: &str,
        value: Value,
    ) {
        if !self.get(l).is_some_and(|p| p.block.faces().is_some()) {
            return;
        }
        let Some(id) = self.freeze_elem(l) else {
            return;
        };
        let base = self.get(l).map(Pick::edits).unwrap_or_default();
        let mut list = self.edits_in(l, n).unwrap_or_else(|| base.clone());
        list.retain(|e| !(e.surface == surface && e.field == field));
        list.push(SurfEdit {
            surface,
            field: field.into(),
            value,
        });
        self.put_state_edits(&id, n, &list, &base);
        // 面の数え方の印（並びが変わったら外す、[`Combo::drop_stale_edits`]）
        if let Some(p) = self.get_mut(l).filter(|p| p.edits_for.is_empty()) {
            p.edits_for = p.surf_sig();
        }
    }

    /// 場所 l の要素の状態 n の面 surface の値 field を基本の値に戻す
    pub fn clear_state_edit(&mut self, l: &[usize], n: &str, surface: usize, field: &str) {
        let (Some(mut list), Some(id)) = (self.edits_in(l, n), self.elem_key(l).map(String::from))
        else {
            return;
        };
        let base = self.get(l).map(Pick::edits).unwrap_or_default();
        list.retain(|e| !(e.surface == surface && e.field == field));
        if let Some(b) = base
            .iter()
            .find(|e| e.surface == surface && e.field == field)
        {
            list.push(b.clone());
        }
        self.put_state_edits(&id, n, &list, &base);
    }

    /// 状態 n のブロック id の面の上書きの並びを list に（基本と同じなら持たない）
    fn put_state_edits(&mut self, id: &str, n: &str, list: &[SurfEdit], base: &[SurfEdit]) {
        let v = (!same_items(list, base)).then(|| crate::combo_tree::edits_json(list));
        self.set_state_item(n, id, "surface_edits", v);
    }

    /// 要素 id の状態の面の上書き・絞りの面を map で付け替える（None を返した面の項目は外す。cb なら座標ブレークの
    /// 上書きだけ、でなければ面の上書きと絞り）。要素の基本の上書きは先に付け替えておく
    pub(crate) fn shift_state_faces(
        &mut self,
        id: &str,
        cb: bool,
        map: &dyn Fn(usize) -> Option<usize>,
    ) {
        if id.is_empty() {
            return;
        }
        // 要素の基本の上書き（呼ぶ側が先に付け替えたもの）。付け替えた状態の並びが基本と同じになれば持たない
        let base = self
            .all()
            .into_iter()
            .filter_map(|l| self.get(&l))
            .find(|p| p.id() == id)
            .map(Pick::edits)
            .unwrap_or_default();
        for st in &mut self.states {
            let Some(m) = st.set.get_mut(id) else {
                continue;
            };
            if let Some(list) = m.get("surface_edits") {
                let mut v = items_of(list);
                v.retain_mut(|e| {
                    if e.field.starts_with(crate::combo_tree::CB_FIELD) != cb {
                        return true;
                    }
                    match map(e.surface) {
                        Some(i) => {
                            e.surface = i;
                            true
                        }
                        None => false,
                    }
                });
                if same_items(&v, &base) {
                    m.remove("surface_edits");
                } else {
                    m.insert("surface_edits".into(), crate::combo_tree::edits_json(&v));
                }
            }
            if !cb {
                if let Some(i) = m.get("stop").and_then(Value::as_u64) {
                    match map(i as usize) {
                        Some(j) => {
                            m.insert("stop".into(), json!(j));
                        }
                        None => {
                            m.remove("stop");
                        }
                    }
                }
            }
            if m.is_empty() {
                st.set.remove(id);
            }
        }
    }

    /// 基本の面の上書きが old（前の文書）から変わった要素の、状態の並びの受け継いだ項目を合わせる
    /// （規則は文書の操作の `set_block` と同じ [`lensbench_project::doc_ops::follow_base_edits`]）
    pub fn follow_base_edits(&mut self, old: &lensbench_project::Project) {
        let mut moved: Vec<(String, Value, Value)> = Vec::new();
        for l in self.all() {
            let Some(p) = self.get(&l).filter(|p| !p.id().is_empty()) else {
                continue;
            };
            let Some(was) =
                lensbench_project::doc_ops::find_block(&old.blocks, p.id()).and_then(|b| b.faces())
            else {
                continue;
            };
            let now = p.block.faces().map(|f| &f.surface_edits);
            if now == Some(&was.surface_edits) {
                continue;
            }
            let as_json = |v| serde_json::to_value(v).unwrap_or_default();
            moved.push((
                p.id().to_string(),
                as_json(&was.surface_edits),
                now.map(as_json).unwrap_or_else(|| json!([])),
            ));
        }
        if moved.is_empty() || !self.states.iter().any(|s| !s.set.is_empty()) {
            return;
        }
        let mut v = json!({ "states": serde_json::to_value(&self.states).unwrap_or_default() });
        for (id, a, b) in &moved {
            lensbench_project::doc_ops::follow_base_edits(&mut v, id, a, b);
        }
        if let Ok(st) = serde_json::from_value(v["states"].take()) {
            self.states = st;
        }
        // 組合せの書き方（1 項目ずつ）にそろえる（読み直しても同じ文書になるように）
        for st in &mut self.states {
            for (id, m) in st.set.iter_mut() {
                if !moved.iter().any(|x| x.0 == *id) {
                    continue;
                }
                if let Some(list) = m.get_mut("surface_edits") {
                    *list = crate::combo_tree::edits_json(&items_of(list));
                }
            }
        }
    }

    /// 場所 l の要素の状態の面の上書き（基本と違う項目）と絞りの数
    pub(crate) fn edits_count_in_states(&self, l: &[usize]) -> usize {
        self.state_edits(l).values().map(Vec::len).sum::<usize>() + self.state_stops(l).len()
    }

    /// 場所 l の要素が状態の面の上書きか絞りを持つか
    pub fn has_state_faces(&self, l: &[usize]) -> bool {
        self.elem_key(l).is_some_and(|id| {
            self.state_item_count(id, "surface_edits") + self.state_item_count(id, "stop") > 0
        })
    }

    /// 場所 l の要素が状態の絞りの面になる状態（状態の名前 → 要素の面）
    pub fn state_stops(&self, l: &[usize]) -> BTreeMap<String, usize> {
        let Some(id) = self.elem_key(l) else {
            return BTreeMap::new();
        };
        self.state_list()
            .into_iter()
            .filter_map(|n| {
                let i = self.state_item(&n, id, "stop")?.as_u64()?;
                Some((n, i as usize))
            })
            .collect()
    }

    /// どれかの状態が絞りの面を変えているか
    pub fn has_state_stop(&self) -> bool {
        self.states.iter().any(|s| {
            s.set
                .values()
                .any(|m| m.get("stop").is_some_and(Value::is_u64))
        })
    }

    /// 状態 st（None は基本）の絞り
    pub fn stop_in(&self, st: Option<&str>) -> Option<(Loc, usize)> {
        st.and_then(|n| {
            self.all().into_iter().find_map(|l| {
                let i = self.state_item(n, self.elem_key(&l)?, "stop")?.as_u64()?;
                Some((l, i as usize))
            })
        })
        .or_else(|| self.base_stop())
    }

    /// 状態 n の絞りを場所 loc の要素の面 i に（None なら状態の絞りをやめて基本の絞りに）
    pub fn set_state_stop(&mut self, n: &str, at: Option<(Loc, usize)>) {
        let ids: Vec<String> = self
            .state_ref(n)
            .map(|s| s.set.keys().cloned().collect())
            .unwrap_or_default();
        for id in ids {
            self.set_state_item(n, &id, "stop", None);
        }
        if let Some((l, i)) = at {
            if let Some(id) = self.freeze_elem(&l) {
                self.set_state_item(n, &id, "stop", Some(json!(i)));
            }
        }
    }

    /// 状態 n での要素 p のブロックの stop（状態の絞りが無ければ None。どこかの要素が状態の絞りを持てば、
    /// その要素は Some(Some(面))、基本の絞りの要素は Some(None) で基本の絞りをやめる）
    pub fn state_stop_value(&self, p: &Pick, n: &str) -> Option<Option<usize>> {
        let st = self.state_ref(n)?;
        if !st
            .set
            .values()
            .any(|m| m.get("stop").is_some_and(Value::is_u64))
        {
            return None;
        }
        let own = (!p.id().is_empty())
            .then(|| st.set.get(p.id())?.get("stop")?.as_u64())
            .flatten();
        match own {
            Some(i) => Some(Some(i as usize)),
            None if p.stop().is_some() => Some(None),
            None => None,
        }
    }

    /// 状態 n の set のブロック id の項目に、状態の絞りの面（stop）と面の上書き（surface_edits）を書く
    pub fn state_faces(
        &self,
        p: &Pick,
        n: &str,
        id: &str,
        set: &mut serde_json::Map<String, Value>,
    ) {
        if let Some(st) = self.state_stop_value(p, n) {
            let e = set.entry(id.to_string()).or_insert_with(|| json!({}));
            e["stop"] = json!(st);
        }
        if let Some(es) = self.state_item(n, id, "surface_edits") {
            let e = set.entry(id.to_string()).or_insert_with(|| json!({}));
            e["surface_edits"] = es.clone();
        }
    }
}

/// 文書 p の状態 n の、要素 id の面 surface の値 field を value にする操作（None は基本の値に戻す）。状態の並びが
/// 無ければ基本の並びから始め、基本と同じ並びになれば状態の並びをやめる（[`Combo::set_state_edit`]・
/// [`Combo::clear_state_edit`] と同じ並び）。面を持たない要素・文書に無い要素は None
pub fn state_face_ops(
    p: &lensbench_project::Project,
    n: &str,
    id: &str,
    surface: usize,
    field: &str,
    value: Option<Value>,
) -> Option<Vec<lensbench_project::doc_ops::DocOp>> {
    use lensbench_project::doc_ops::DocOp;
    let b = lensbench_project::doc_ops::find_block(&p.blocks, id)?;
    b.faces()?;
    let pk = Pick::of_block(&serde_json::to_value(b).ok()?).ok()?;
    let base = pk.edits();
    let st = p.states.iter().find(|s| s.name == n)?;
    let own = st.set.get(id).and_then(|m| m.get("surface_edits"));
    let mut list = match (own, &value) {
        (Some(v), _) => items_of(v),
        (None, Some(_)) => base.clone(),
        // 状態の並びが無ければ基本の値のまま
        (None, None) => return Some(Vec::new()),
    };
    list.retain(|e| !(e.surface == surface && e.field == field));
    match value {
        Some(value) => list.push(SurfEdit {
            surface,
            field: field.into(),
            value,
        }),
        None => list.extend(
            base.iter()
                .find(|e| e.surface == surface && e.field == field)
                .cloned(),
        ),
    }
    let v = if same_items(&list, &base) {
        Value::Null
    } else {
        crate::combo_tree::edits_json(&list)
    };
    if v.is_null() && own.is_none() {
        return Some(Vec::new());
    }
    let mut f = serde_json::Map::new();
    f.insert("surface_edits".into(), v);
    Some(vec![DocOp::SetState {
        state: n.to_string(),
        block: Some(id.to_string()),
        fields: f,
    }])
}
