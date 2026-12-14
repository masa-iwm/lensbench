//! 要素・空気の状態の値（ON/OFF・置き方・取り込みの構成・ブロックの項目・空気の厚さ）を、プロジェクトの
//! `states[].set` と同じ表（[`Combo::state_item`]）に、要素・空気の id で持つ。
//!
//! 状態の値を書くとき、要素・空気の id を固める（[`Pick::id`]・空気の id）。固めた id が無ければ状態の値も無い
//! （自動の id は要素を足す・消すと変わるので、値の鍵にしない）

#[cfg(feature = "combination")]
use super::air::first_mut;
#[cfg(feature = "combination")]
use super::Combo;
use super::{place_fields, ElemKind, Pick, StatePlace};
#[cfg(feature = "combination")]
use crate::sys_parts::SysParts;
use serde_json::{json, Map, Value};
#[cfg(feature = "combination")]
use std::ops::Deref;
#[cfg(feature = "combination")]
use std::ops::DerefMut;

#[cfg(feature = "combination")]
impl Combo {
    /// 場所 l の要素の状態の値の id（固めた id。空なら状態の値も無い）
    pub fn elem_key(&self, l: &[usize]) -> Option<&str> {
        self.get(l).map(|p| p.id()).filter(|s| !s.is_empty())
    }

    /// 場所 l の要素の id を固めて返す（状態の値を書く前に呼ぶ）
    pub fn freeze_elem(&mut self, l: &[usize]) -> Option<String> {
        let id = self
            .ids_all()
            .into_iter()
            .find(|(x, _)| x.as_slice() == l)?
            .1;
        let p = self.get_mut(l)?;
        if p.id() != id {
            *p.id_mut() = id.clone();
        }
        Some(id)
    }

    /// 場所 l の要素の後の k 番目の空気の id（空なら状態の値も無い）
    pub fn air_key(&self, l: &[usize], k: usize) -> Option<&str> {
        self.get(l)?
            .after
            .get(k)
            .map(|a| a.id.as_str())
            .filter(|s| !s.is_empty())
    }

    /// 場所 l の要素の後の k 番目の空気の id（固めていなければ [`Combo::freeze_air`] が付ける名前。空気が無ければ None）。
    /// 多くの空気の名前を引くときは [`Combo::air_names`] で（id の表を 1 度だけ作る）
    pub fn air_name(&self, l: &[usize], k: usize) -> Option<String> {
        self.air_names().name(l, k)
    }

    /// 空気の名前（[`Combo::air_name`]）を引く表。要素の id とほかの id の集まりを 1 度だけ作る
    #[cfg(feature = "combination")]
    pub fn air_names(&self) -> AirNames<'_> {
        AirNames {
            c: self,
            elems: self.ids_all().into_iter().collect(),
            taken: self.all_ids(),
        }
    }

    /// 場所 l の要素の後の k 番目の空気の id を固めて返す（最初の空気は無ければ作る）。名前は「要素の id_air」
    /// （2 つ目からは `_air2`…）で、ほかの id と重なれば `#2`… を付ける
    pub fn freeze_air(&mut self, l: &[usize], k: usize) -> Option<String> {
        if let Some(id) = self.air_key(l, k) {
            return Some(id.to_string());
        }
        self.freeze_elem(l)?;
        let id = self.air_name(l, k)?;
        let p = self.get_mut(l)?;
        let a = if k == 0 {
            first_mut(&mut p.after)
        } else {
            p.after.get_mut(k)?
        };
        a.id = id.clone();
        Some(id)
    }

    /// 要素・空気・群・.zmx の中の群の id の全部
    fn all_ids(&self) -> std::collections::BTreeSet<String> {
        let mut s: std::collections::BTreeSet<String> =
            self.ids_all().into_iter().map(|x| x.1).collect();
        for l in self.all() {
            if let Some(p) = self.get(&l) {
                s.extend(
                    p.after
                        .iter()
                        .chain(p.ports.iter().flat_map(|b| &b.lead))
                        .map(|a| a.id.clone()),
                );
                s.extend(p.zgroups().iter().map(|g| g.key().to_string()));
            }
        }
        s.extend(self.groups().iter().map(|g| g.name.clone()));
        s.remove("");
        s
    }

    /// 場所 l の要素の、状態 n の項目 k
    fn elem_item(&self, l: &[usize], n: &str, k: &str) -> Option<&Value> {
        self.state_item(n, self.elem_key(l)?, k)
    }

    /// 場所 l の要素の、状態 n の項目 k を v に（書くときは id を固める）
    fn set_elem_item(&mut self, l: &[usize], n: &str, k: &str, v: Option<Value>) {
        let id = match &v {
            Some(_) => self.freeze_elem(l),
            None => self.elem_key(l).map(str::to_string),
        };
        if let Some(id) = id {
            self.set_state_item(n, &id, k, v);
        }
    }

    /// 場所 l の要素の項目 k を値に持つ状態があるか
    fn elem_has_item(&self, l: &[usize], k: &str) -> bool {
        self.elem_key(l)
            .is_some_and(|id| self.state_item_count(id, k) > 0)
    }
}

/// ON/OFF
#[cfg(feature = "combination")]
impl Combo {
    /// 場所 l の要素の状態 st での ON/OFF
    pub fn on_in(&self, l: &[usize], st: Option<&str>) -> bool {
        let Some(p) = self.get(l) else {
            return false;
        };
        st.and_then(|n| self.state_on(l, n)).unwrap_or(p.on())
    }

    /// 場所 l の要素の状態 n の ON/OFF（状態の値が無ければ None）
    pub fn state_on(&self, l: &[usize], n: &str) -> Option<bool> {
        self.elem_item(l, n, "on")?.as_bool()
    }

    pub fn set_state_on(&mut self, l: &[usize], n: &str, on: Option<bool>) {
        self.set_elem_item(l, n, "on", on.map(Value::from));
    }

    /// 場所 l の要素の ON/OFF を変える状態があるか
    pub fn has_state_on(&self, l: &[usize]) -> bool {
        self.elem_has_item(l, "on")
    }
}

/// 置き方（偏心・傾き。鏡は傾きの欄）
#[cfg(feature = "combination")]
impl Combo {
    /// 場所 l の要素の状態 n の偏心・傾き（状態の値が無ければ None）
    pub fn state_place(&self, l: &[usize], n: &str) -> Option<StatePlace> {
        let p = self.get(l)?;
        let m = self.state_block(n, self.elem_key(l)?)?;
        read_place(p, m)
    }

    /// 場所 l の要素の状態 st での偏心・傾き
    pub fn place_in(&self, l: &[usize], st: Option<&str>) -> StatePlace {
        let Some(p) = self.get(l) else {
            return StatePlace::default();
        };
        st.and_then(|n| self.state_place(l, n))
            .filter(|_| p.has_state_place())
            .unwrap_or_else(|| p.base_place())
    }

    /// 場所 l の要素の状態 st での偏心・傾きを pl に（状態なら状態の値。鏡はブロックの傾き）
    pub fn set_place(&mut self, l: &[usize], st: Option<&str>, pl: StatePlace) {
        let Some(p) = self.get(l) else {
            return;
        };
        match st {
            Some(n) if p.has_state_place() => self.set_state_place(l, n, Some(pl)),
            _ => {
                if let Some(p) = self.get_mut(l) {
                    p.set_base_place(pl);
                }
            }
        }
    }

    /// 場所 l の要素の状態 n の偏心・傾きを pl に（None は基本の置き方に従う）
    pub fn set_state_place(&mut self, l: &[usize], n: &str, pl: Option<StatePlace>) {
        let Some(p) = self.get(l) else {
            return;
        };
        let items = place_items(p, pl.as_ref());
        for (k, v) in items {
            self.set_elem_item(l, n, k, v);
        }
    }

    /// 場所 l の要素の置き方を変える状態があるか
    pub fn has_state_place_values(&self, l: &[usize]) -> bool {
        self.get(l)
            .is_some_and(|p| place_keys(p).iter().any(|k| self.elem_has_item(l, k)))
    }
}

/// 状態の置き方の項目（鏡の傾きは fold、往路を戻る鏡は置き方の tilt。ほかは decenter・tilt）
pub(crate) fn place_keys(p: &Pick) -> &'static [&'static str] {
    match p.kind {
        ElemKind::Mirror => &["fold", "tilt"],
        _ => &["decenter", "tilt"],
    }
}

/// 状態の値の表 m から要素 p の偏心・傾きを読む（片方だけなら、もう片方は基本の値）
pub(crate) fn read_place(p: &Pick, m: &Map<String, Value>) -> Option<StatePlace> {
    let arr = |v: &Value, i: usize| v.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    if p.kind == ElemKind::Mirror {
        // 往路を戻るかを後から変えても、持っている方を読む
        let t = m.get("fold").or_else(|| m.get("tilt"))?;
        return Some(StatePlace {
            decenter: [0.0; 2],
            tilt: [arr(t, 0), arr(t, 1), 0.0],
        });
    }
    let (dc, tl) = (m.get("decenter"), m.get("tilt"));
    if dc.is_none() && tl.is_none() {
        return None;
    }
    let base = p.base_place();
    Some(StatePlace {
        decenter: dc.map_or(base.decenter, |v| [arr(v, 0), arr(v, 1)]),
        tilt: tl.map_or(base.tilt, |v| [arr(v, 0), arr(v, 1), arr(v, 2)]),
    })
}

/// 要素 p の偏心・傾き pl を状態の値の項目にする（None はどの項目も外す）
pub(crate) fn place_items(p: &Pick, pl: Option<&StatePlace>) -> Vec<(&'static str, Option<Value>)> {
    let keys = place_keys(p);
    let Some(pl) = pl else {
        return keys.iter().map(|k| (*k, None)).collect();
    };
    match p.kind {
        ElemKind::Mirror if p.mirror().back => vec![
            ("fold", None),
            ("tilt", Some(json!([pl.tilt[0], pl.tilt[1], 0.0]))),
        ],
        ElemKind::Mirror => vec![
            ("tilt", None),
            ("fold", Some(json!([pl.tilt[0], pl.tilt[1]]))),
        ],
        _ => vec![
            ("decenter", Some(json!(pl.decenter))),
            ("tilt", Some(json!(pl.tilt))),
        ],
    }
}

#[cfg(feature = "combination")]
/// 書き出す状態の値の表: 要素 p（id）の状態の値 m のうち、今の種類で書ける項目（取り込みの構成は今の出どころに
/// 当て直す）
pub(crate) fn elem_out(p: &Pick, id: &str, m: &Map<String, Value>) -> Map<String, Value> {
    let mut e = Map::new();
    let mut out: Option<lensbench_project::Block> = None;
    for (k, x) in m {
        match k.as_str() {
            "on" if p.kind.has_on() => {
                e.insert(k.clone(), x.clone());
            }
            "on" => {}
            // 状態の set は項目ごとに置き換えるので、出どころをまるごと書く
            "source" if p.kind == ElemKind::ZmxRange => {
                let v = match config_of(p, x) {
                    Some(c) => {
                        let mut src = p.block(id)["source"].clone();
                        src["file"]["config"] = json!(c);
                        src
                    }
                    None => x.clone(),
                };
                e.insert(k.clone(), v);
            }
            k if p.has_state_place() && place_keys(p).contains(&k) => {
                // 置き方は今の種類の形で（鏡は往路を戻るかで fold・tilt）
                // （鏡でなければ書いてある項目だけ。片方だけの状態に基本の値を書き足さない）
                if let Some(pl) = read_place(p, m).filter(|_| p.has_state_place()) {
                    let mirror = p.kind == ElemKind::Mirror;
                    for (k2, v) in place_items(p, Some(&pl)) {
                        if let Some(v) = v.filter(|_| mirror || k2 == k) {
                            e.entry(k2).or_insert(v);
                        }
                    }
                }
            }
            // 面の操作・絞りの面は面の値と一緒に書く（[`Combo::state_faces`]）。ブロックをそのまま持つ要素は書いたまま
            "stop" | "surface_edits" if !super::raw::holds_block(p.kind) => {}
            // ほかの項目は書いたまま（組合せの欄が無い項目も落とさない）。要素の種類が替わって今のブロックが
            // 受けない項目は書かない（開き直せなくなる）
            _ => {
                if out
                    .get_or_insert_with(|| p.out_block(id))
                    .takes_state_value(k, x)
                {
                    e.insert(k.clone(), x.clone());
                }
            }
        }
    }
    e
}

impl Pick {
    /// 状態ごとに偏心・傾きを変えられる要素か（置き方を持つ要素と鏡）
    pub fn has_state_place(&self) -> bool {
        place_fields(self.kind) || self.kind == ElemKind::Mirror
    }

    /// 状態によらない偏心・傾き（鏡はブロックの傾き）
    pub fn base_place(&self) -> StatePlace {
        if self.kind == ElemKind::Mirror {
            let [x, y] = self.mirror_tilt();
            return StatePlace {
                decenter: [0.0; 2],
                tilt: [x, y, 0.0],
            };
        }
        StatePlace {
            decenter: self.decenter(),
            tilt: self.tilt(),
        }
    }

    /// 状態によらない偏心・傾きを pl に（鏡はブロックの傾き）
    pub fn set_base_place(&mut self, pl: StatePlace) {
        if self.kind == ElemKind::Mirror {
            self.set_mirror_tilt([pl.tilt[0], pl.tilt[1]]);
        } else {
            self.set_decenter(pl.decenter);
            self.set_tilt(pl.tilt);
        }
    }
}

/// .zmx の取り込みの構成の番号
#[cfg(feature = "combination")]
impl Combo {
    /// 場所 l の取り込みの、状態 n でのマルチコンフィグの番号（出どころが構成の番号だけ違うときだけ。無ければ None）
    pub fn state_config(&self, l: &[usize], n: &str) -> Option<usize> {
        let p = self.get(l).filter(|p| p.kind == ElemKind::ZmxRange)?;
        config_of(p, self.elem_item(l, n, "source")?)
    }

    /// 場所 l の取り込みの、状態 st でのマルチコンフィグの番号
    pub fn config_in(&self, l: &[usize], st: Option<&str>) -> usize {
        st.and_then(|n| self.state_config(l, n))
            .or_else(|| self.get(l).map(Pick::zmx_config))
            .unwrap_or(1)
    }

    /// 場所 l の取り込みの、状態 n でのマルチコンフィグの番号を k に（None は基本の番号に従う）
    pub fn set_state_config(&mut self, l: &[usize], n: &str, k: Option<usize>) {
        let Some(p) = self.get(l).filter(|p| p.kind == ElemKind::ZmxRange) else {
            return;
        };
        // 構成の番号のほかも変えた出どころ（取り込んだまま持つ値）は、構成の番号の欄からは外さない
        if k.is_none() && self.state_config(l, n).is_none() {
            return;
        }
        let v = k.map(|k| {
            let mut src = p.block(p.id())["source"].clone();
            src["file"]["config"] = json!(k);
            src
        });
        self.set_elem_item(l, n, "source", v);
    }

    /// 場所 l の取り込みの構成を変える状態があるか
    pub fn has_state_config(&self, l: &[usize]) -> bool {
        self.state_names()
            .any(|n| self.state_config(l, n).is_some())
    }
}

/// 状態の出どころ src が要素 p の出どころと構成の番号だけ違えば、その番号
pub(crate) fn config_of(p: &Pick, src: &Value) -> Option<usize> {
    let mut f: lensbench_project::ImportFile = serde_json::from_value(src["file"].clone()).ok()?;
    let k = f.config;
    let base = p.block.import_file()?;
    f.config = base.config;
    (&f == base).then_some(k)
}

/// 空気の厚さ
#[cfg(feature = "combination")]
impl Combo {
    /// 場所 l の要素の後の k 番目の空気の、状態 n の厚さ（状態の値が無ければ None）
    pub fn state_air_k(&self, l: &[usize], k: usize, n: &str) -> Option<f64> {
        self.state_item(n, self.air_key(l, k)?, "t")?.as_f64()
    }

    /// 場所 l の要素の後の最初の空気の、状態 n の厚さ
    pub fn state_air(&self, l: &[usize], n: &str) -> Option<f64> {
        self.state_air_k(l, 0, n)
    }

    /// 場所 l の要素の後の最初の空気の、状態 n の厚さを t に（None は基本の値に従う）
    pub fn set_state_air(&mut self, l: &[usize], n: &str, t: Option<f64>) {
        let id = match t {
            Some(_) => self.freeze_air(l, 0),
            None => self.air_key(l, 0).map(str::to_string),
        };
        if let Some(id) = id {
            self.set_state_item(n, &id, "t", t.map(Value::from));
        }
    }

    /// 場所 l の要素の後の最初の空気の厚さを変える状態があるか
    pub fn has_state_air(&self, l: &[usize]) -> bool {
        self.air_key(l, 0)
            .is_some_and(|id| self.state_item_count(id, "t") > 0)
    }

    /// 場所 l の要素の後の k 番目の空気の、状態 st の厚さ（状態に値が無ければ基本の値）
    pub fn air_k_in(&self, l: &[usize], k: usize, st: Option<&str>) -> f64 {
        let Some(a) = self.get(l).and_then(|p| p.after.get(k)) else {
            return 0.0;
        };
        st.and_then(|n| self.state_air_k(l, k, n)).unwrap_or(a.t)
    }

    /// 場所 l の要素の後の空気の厚さの和（状態 st）
    pub fn air_sum_in(&self, l: &[usize], st: Option<&str>) -> f64 {
        let n = self.get(l).map_or(0, |p| p.after.len());
        (0..n).map(|k| self.air_k_in(l, k, st)).sum()
    }

    /// BS（場所 l）の口 k の先の最初の空気の、状態 n の厚さ（id の無い空気は状態の値を持たない）
    pub fn lead_state_air(&self, l: &[usize], k: usize, n: &str) -> Option<f64> {
        let id = self.lead_air_id(l, k);
        if id.is_empty() {
            return None;
        }
        self.state_item(n, id, "t")?.as_f64()
    }

    /// 場所 l の要素の、状態 n で変えた値があるか（要素・空気の表、面の上書き・絞り・ピックアップ）
    pub fn has_state_values(&self, l: &[usize], n: &str) -> bool {
        let Some(p) = self.get(l) else {
            return false;
        };
        self.elem_key(l)
            .is_some_and(|id| self.state_block(n, id).is_some())
            || self
                .pick_air_ids(p)
                .iter()
                .any(|id| self.state_block(n, id).is_some())
            || p.mc_picks.iter().any(|m| m.to == n)
    }

    /// 場所 l の要素の、状態 n で変えた値をやめる
    pub fn clear_state(&mut self, l: &[usize], n: &str) {
        let Some(p) = self.get(l) else {
            return;
        };
        let mut ids = self.pick_air_ids(p);
        ids.extend(self.elem_key(l).map(str::to_string));
        if let Some(st) = self.state_mut(n) {
            for id in ids {
                st.set.remove(&id);
            }
        }
        if let Some(p) = self.get_mut(l) {
            p.mc_picks.retain(|m| m.to != n);
        }
    }

    /// 要素 p の後の空気・口の先の最初の空気の id（id のあるものだけ）
    fn pick_air_ids(&self, p: &Pick) -> Vec<String> {
        p.after
            .iter()
            .chain(p.ports.iter().flat_map(|b| &b.lead))
            .filter(|a| !a.id.is_empty())
            .map(|a| a.id.clone())
            .collect()
    }

    /// 状態の表を今の要素に合わせる（要素を消した・写した後）。写して前の要素と同じ id を持つ後の要素（と後の空気）には
    /// 新しい id を固め、前の id の状態の値を写す。今の要素・空気・群・.zmx の中の群のどれでもない id の値は外す
    /// （前の id に付いていた値が後から足した要素に付かないよう）。外した数
    pub fn drop_stale_state_ids(&mut self) -> usize {
        if self.states.iter().all(|s| s.set.is_empty()) {
            return 0;
        }
        // 重なった id が無ければ要素の並びに書きに行かない（共有の並びを写さない、[`crate::shared::Shared`]）
        let (mut ids, mut airs) = (
            std::collections::BTreeSet::new(),
            std::collections::BTreeSet::new(),
        );
        let dup = self.all().iter().filter_map(|l| self.get(l)).any(|p| {
            (!p.id().is_empty() && !ids.insert(p.id().to_string()))
                || p.after
                    .iter()
                    .any(|a| !a.id.is_empty() && !airs.insert(a.id.clone()))
        });
        if dup {
            // 写しの要素・空気: 重なった id を空にし、後で新しい id を固めて値を写す
            let mut seen = std::collections::BTreeSet::new();
            let mut seen_air = std::collections::BTreeSet::new();
            let mut copies: Vec<Copied> = Vec::new();
            for l in self.all() {
                let Some(p) = self.get_mut(&l) else { continue };
                let mut elem = None;
                if !p.id().is_empty() && !seen.insert(p.id().to_string()) {
                    elem = Some(std::mem::take(p.id_mut()));
                }
                let mut airs = Vec::new();
                for (k, a) in p.after.iter_mut().enumerate() {
                    if !a.id.is_empty() && !seen_air.insert(a.id.clone()) {
                        airs.push((k, std::mem::take(&mut a.id)));
                    }
                }
                if elem.is_some() || !airs.is_empty() {
                    copies.push((l, elem, airs));
                }
            }
            for (l, elem, airs) in copies {
                if let Some(old) = elem {
                    if let Some(new) = self.freeze_elem(&l) {
                        self.copy_state_id(&old, &new);
                    }
                }
                for (k, old) in airs {
                    if let Some(new) = self.freeze_air(&l, k) {
                        self.copy_state_id(&old, &new);
                    }
                }
            }
        }
        let mut ids = self.all_ids();
        // 自動の id の要素は状態の値を持たない（固めた id だけを残す）
        for (l, id) in self.ids_all() {
            if self.get(&l).is_some_and(|p| p.id() != id) {
                ids.remove(&id);
            }
        }
        // 外す値が無ければ状態に書きに行かない（共有の状態を写さない）
        if self
            .states
            .iter()
            .all(|s| s.set.keys().all(|k| ids.contains(k)))
        {
            return 0;
        }
        let mut n = 0;
        for s in &mut self.states {
            let before = s.set.len();
            s.set.retain(|k, _| ids.contains(k));
            n += before - s.set.len();
        }
        n
    }
}

#[cfg(feature = "combination")]
/// 写しの要素の場所、重なった要素の id、重なった後の空気（番号と id）
type Copied = (Vec<usize>, Option<String>, Vec<(usize, String)>);

#[cfg(feature = "combination")]
impl Combo {
    /// どの状態でも、id from の状態の値を id to にも写す
    fn copy_state_id(&mut self, from: &str, to: &str) {
        for s in &mut self.states {
            if let Some(m) = s.set.get(from).cloned() {
                s.set.insert(to.to_string(), m);
            }
        }
    }
}

#[cfg(feature = "combination")]
/// 状態の値を書く厚さの口（[`Combo::gap`]・[`Combo::air_at_mut`]）。状態の値なら、離すときに状態の表へ書く
pub enum F64Mut<'a> {
    Plain(&'a mut f64),
    State(StateF64<'a>),
}

#[cfg(feature = "combination")]
/// 状態 n の id の項目 k の値。離すときに書く
pub struct StateF64<'a> {
    c: &'a mut Combo,
    n: String,
    id: String,
    k: &'static str,
    v: f64,
}

#[cfg(feature = "combination")]
impl<'a> StateF64<'a> {
    /// 状態 n の id の項目 k（無ければ base で作る）
    #[cfg(feature = "combination")]
    pub(crate) fn new(c: &'a mut Combo, n: &str, id: String, k: &'static str, base: f64) -> Self {
        let v = c
            .state_item(n, &id, k)
            .and_then(Value::as_f64)
            .unwrap_or(base);
        StateF64 {
            c,
            n: n.to_string(),
            id,
            k,
            v,
        }
    }
}

#[cfg(feature = "combination")]
impl Drop for StateF64<'_> {
    fn drop(&mut self) {
        let (n, id, k, v) = (self.n.clone(), self.id.clone(), self.k, self.v);
        self.c.set_state_item(&n, &id, k, Some(json!(v)));
    }
}

#[cfg(feature = "combination")]
impl Deref for F64Mut<'_> {
    type Target = f64;
    fn deref(&self) -> &f64 {
        match self {
            F64Mut::Plain(v) => v,
            F64Mut::State(s) => &s.v,
        }
    }
}

#[cfg(feature = "combination")]
impl DerefMut for F64Mut<'_> {
    fn deref_mut(&mut self) -> &mut f64 {
        match self {
            F64Mut::Plain(v) => v,
            F64Mut::State(s) => &mut s.v,
        }
    }
}

#[cfg(feature = "combination")]
impl Combo {
    /// 場所 l の要素の後の最初の空気を変える口（状態 st なら状態の値。無ければ基本の値で作る）
    #[cfg(feature = "combination")]
    pub fn air_mut_in(&mut self, l: &[usize], st: Option<&str>) -> Option<F64Mut<'_>> {
        match st {
            Some(n) => {
                let base = self.air_k_in(l, 0, None);
                let id = self.freeze_air(l, 0)?;
                Some(F64Mut::State(StateF64::new(self, n, id, "t", base)))
            }
            None => self
                .get_mut(l)
                .map(|p| F64Mut::Plain(&mut first_mut(&mut p.after).t)),
        }
    }

    /// BS（場所 l）の口 k の先の最初の空気を変える口（状態の値は id のある空気だけ）
    #[cfg(feature = "combination")]
    pub fn lead_mut_in(&mut self, l: &[usize], k: usize, st: Option<&str>) -> Option<F64Mut<'_>> {
        let id = self.lead_air_id(l, k).to_string();
        match st.filter(|_| !id.is_empty()) {
            Some(n) => {
                let base = self.lead_air(l, k)?;
                Some(F64Mut::State(StateF64::new(self, n, id, "t", base)))
            }
            None => self
                .get_mut(l)?
                .ports
                .get_mut(k)
                .map(|b| F64Mut::Plain(&mut first_mut(&mut b.lead).t)),
        }
    }
}

#[cfg(feature = "combination")]
/// 空気の名前の表（[`Combo::air_names`]）
pub struct AirNames<'a> {
    c: &'a Combo,
    /// 要素の場所と id
    elems: std::collections::HashMap<crate::combo_tree::Loc, String>,
    /// 要素・空気・群の id の全部（付ける名前が重ならないよう）
    taken: std::collections::BTreeSet<String>,
}

#[cfg(feature = "combination")]
impl AirNames<'_> {
    /// 場所 l の要素の後の k 番目の空気の id（[`Combo::air_name`]）
    pub fn name(&self, l: &[usize], k: usize) -> Option<String> {
        if let Some(id) = self.c.air_key(l, k) {
            return Some(id.to_string());
        }
        if k > 0 && self.c.get(l)?.after.get(k).is_none() {
            return None;
        }
        let elem = self.elems.get(l)?;
        let base = if k == 0 {
            format!("{elem}_air")
        } else {
            format!("{elem}_air{}", k + 1)
        };
        let mut id = base.clone();
        let mut j = 2;
        while self.taken.contains(&id) {
            id = format!("{base}#{j}");
            j += 1;
        }
        Some(id)
    }
}
