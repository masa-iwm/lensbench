//! 状態（多重構成の構成に当たる）を足す・写す・名前を変える・消す（状態の表・配置のパネルから）

use super::*;

/// 状態の名前 → 値の表の、状態 from の値を to にも（from が無ければ to を外す）
fn copy_key<V: Clone>(m: &mut BTreeMap<String, V>, from: &str, to: &str) {
    match m.get(from).cloned() {
        Some(v) => {
            m.insert(to.to_string(), v);
        }
        None => {
            m.remove(to);
        }
    }
}

fn rename_key<V>(m: &mut BTreeMap<String, V>, from: &str, to: &str) {
    if let Some(v) = m.remove(from) {
        m.insert(to.to_string(), v);
    }
}

/// 多重構成のピックアップ: 状態 to の行 key の値を、状態 from（空なら基本）の行 row（空なら同じ行）の値 × scale ＋ offset
/// にする（数でない値は写すだけ。OpticStudio の構成のピックアップの構成と行）。key・row は行の持ち主（要素か組合せ）の中での
/// 名前（`face:面:欄[:番号]`・`air` など）で、row は同じ持ち主の行か組合せの行（系の値・絞り）。
/// 保存はプロジェクトの `gui.view.mc_picks`（要素の id ごと）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McPick {
    pub key: String,
    pub to: String,
    pub from: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub row: String,
    pub scale: f64,
    pub offset: f64,
}

/// 多重構成の表のコメント行（OpticStudio の MCOM）: 基本と状態ごとの文
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct McComment {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
}

/// 面の値の行の名前の面の番号（座標ブレークの行は None）
fn key_surf(k: &str) -> Option<usize> {
    key_surf_of(k, false)
}

/// 面の値の行の名前の、cb なら座標ブレークの行の座標ブレークの番号、でなければ面の行の面の番号
fn key_surf_of(k: &str, cb: bool) -> Option<usize> {
    let (i, field) = k.strip_prefix("face:")?.split_once(':')?;
    if field.starts_with(crate::combo_tree::CB_FIELD) != cb {
        return None;
    }
    i.parse().ok()
}

/// 面の値の行の名前の面の番号を i に
fn key_with_surf(k: &str, i: usize) -> String {
    match k.strip_prefix("face:") {
        Some(rest) => format!("face:{i}:{}", rest.split_once(':').map_or("", |(_, t)| t)),
        None => k.to_string(),
    }
}

impl McPick {
    /// 面の値の行（先か元）なら要素の面の番号（先を先に）
    pub fn face_surf(&self) -> Option<usize> {
        key_surf(&self.key).or_else(|| key_surf(&self.row))
    }

    /// 先・元の面の値の行の面の番号を map で付け替える（無くなった面があれば false）
    fn map_face_surf(&mut self, map: &dyn Fn(usize) -> Option<usize>) -> bool {
        self.map_key_surf(map, false)
    }

    /// 面の行（cb なら座標ブレークの行）の番号を map で付け替える。None になれば false（ピックアップを外す）
    fn map_key_surf(&mut self, map: &dyn Fn(usize) -> Option<usize>, cb: bool) -> bool {
        for k in [&mut self.key, &mut self.row] {
            if let Some(i) = key_surf_of(k, cb) {
                match map(i) {
                    Some(j) => *k = key_with_surf(k, j),
                    None => return false,
                }
            }
        }
        true
    }
}

/// ピックアップの状態の名前を変える・消す・写す
fn picks_rename(v: &mut [McPick], from: &str, to: &str) {
    for m in v {
        if m.to == from {
            m.to = to.to_string();
        }
        if m.from == from {
            m.from = to.to_string();
        }
    }
}

fn picks_copy(v: &mut Vec<McPick>, from: &str, to: &str) {
    let add: Vec<McPick> = v
        .iter()
        .filter(|m| m.to == from)
        .map(|m| McPick {
            to: to.to_string(),
            ..m.clone()
        })
        .collect();
    v.retain(|m| m.to != to);
    v.extend(add);
}

impl Pick {
    /// 状態 st での ON/OFF
    pub fn on_in(&self, st: Option<&str>) -> bool {
        st.and_then(|n| self.state_on.get(n).copied())
            .unwrap_or(self.on())
    }

    /// 面の並びが edits・ops を付けたときから変わっていれば、上書きを外して外した数を返す。
    /// 上書きが無ければ印を消し、印が無い（前の保存）上書きは今の並びのものとみなす
    pub fn drop_stale_edits(&mut self) -> usize {
        // 前面（0）・.zmx の絞りの面は面の数が変わっても同じ面を指す
        let stale_stop = self.stop().is_some_and(|i| i > 0) && self.kind != ElemKind::ZmxRange;
        if self.edits.is_empty()
            && !stale_stop
            && self.ops().is_empty()
            && self.state_edits.is_empty()
            && self.state_stop.is_empty()
            && !self.mc_picks.iter().any(|m| m.face_surf().is_some())
        {
            self.edits_for.clear();
            return 0;
        }
        let sig = self.surf_sig();
        if self.edits_for.is_empty() {
            self.edits_for = sig;
            return 0;
        }
        if self.edits_for == sig {
            return 0;
        }
        let n = self.edits.len()
            + self.ops().len()
            + usize::from(stale_stop)
            + self.state_edits.values().map(Vec::len).sum::<usize>()
            + self.state_stop.len()
            + self
                .mc_picks
                .iter()
                .filter(|m| m.face_surf().is_some())
                .count();
        self.edits.clear();
        if let Some(o) = self.ops_mut() {
            o.clear();
        }
        if stale_stop {
            self.set_stop(None);
        }
        self.state_edits.clear();
        self.state_stop.clear();
        self.mc_picks.retain(|m| m.face_surf().is_none());
        self.edits_for.clear();
        n
    }

    /// 面の番号を map で付け替える（ピックアップの面の行）
    pub fn shift_face_picks(&mut self, map: &dyn Fn(usize) -> Option<usize>) {
        self.mc_picks.retain_mut(|m| m.map_face_surf(map));
        self.shift_rank_surf(map, false);
    }

    /// 多重構成の表の行の順位の、面（cb なら座標ブレーク）の行の番号を map で付け替える
    fn shift_rank_surf(&mut self, map: &dyn Fn(usize) -> Option<usize>, cb: bool) {
        remap_rank(&mut self.mc_rank, &|k| {
            key_surf_of(k, cb).map(|i| map(i).map(|j| key_with_surf(k, j)))
        });
    }

    /// 座標ブレークの行のピックアップの座標ブレークの番号を map で付け替える
    pub fn shift_cb_picks(&mut self, map: &dyn Fn(usize) -> Option<usize>) {
        self.mc_picks.retain_mut(|m| m.map_key_surf(map, true));
        self.shift_rank_surf(map, true);
    }

    /// 状態 n で変えた値があるか
    pub fn has_state_values(&self, n: &str) -> bool {
        self.state_on.contains_key(n)
            || self.after.iter().any(|a| a.state.contains_key(n))
            || self.state_place.contains_key(n)
            || self.zmx().state_config.contains_key(n)
            || self.state_edits.contains_key(n)
            || self.state_stop.contains_key(n)
            || self.state_raw.contains_key(n)
            || self
                .ports
                .iter()
                .flat_map(|b| &b.lead)
                .any(|a| a.state.contains_key(n))
            || self.mc_picks.iter().any(|m| m.to == n)
    }

    /// 状態 n で変えた値をやめる
    pub fn clear_state(&mut self, n: &str) {
        self.state_on.remove(n);
        for a in &mut self.after {
            a.state.remove(n);
        }
        self.state_place.remove(n);
        self.state_edits.remove(n);
        self.state_stop.remove(n);
        self.state_raw.remove(n);
        for a in self.ports.iter_mut().flat_map(|b| &mut b.lead) {
            a.state.remove(n);
        }
        self.mc_picks.retain(|m| m.to != n);
        if let Some(KindData::Zmx(z)) = self.data.as_deref_mut() {
            z.state_config.remove(n);
        }
    }
}

impl Combo {
    /// ピックアップの並びの全部（組合せ・要素）に f を当てる
    pub fn each_pick_list(&mut self, f: &mut dyn FnMut(&mut Vec<McPick>)) {
        for l in self.all() {
            if let Some(p) = self.get_mut(&l) {
                f(&mut p.mc_picks);
            }
        }
        f(&mut self.mc_picks);
    }

    /// 状態ごとの値の表の全部に f を当てる（状態の名前 → 値の表）
    fn each_state_map(&mut self, f: &mut dyn FnMut(&mut dyn StateMap)) {
        for l in self.all() {
            if let Some(p) = self.get_mut(&l) {
                f(&mut p.state_on);
                for a in &mut p.after {
                    f(&mut a.state);
                }
                f(&mut p.state_place);
                f(&mut p.state_edits);
                f(&mut p.state_stop);
                f(&mut p.state_raw);
                for a in p.ports.iter_mut().flat_map(|b| &mut b.lead) {
                    f(&mut a.state);
                }
                if let Some(KindData::Zmx(z)) = p.data.as_deref_mut() {
                    f(&mut z.state_config);
                    for g in &mut z.zgroups {
                        f(&mut g.state_shift);
                        f(&mut g.state_place);
                    }
                }
            }
        }
        for g in &mut self.groups {
            f(&mut g.state_shift);
            f(&mut g.state_on);
            f(&mut g.state_place);
        }
        for m in &mut self.mc_comments {
            f(&mut m.values);
        }
    }

    /// 状態 name を足す（名前が空・同じ名前があれば何もしない）。from があればその状態の値を写す
    /// （OpticStudio の構成の挿入と同じく、今の構成の写し）。足した状態を今の状態にする。足したか
    pub fn add_state(&mut self, name: &str, from: Option<&str>) -> bool {
        let name = name.trim();
        if name.is_empty() || self.has_state(name) {
            return false;
        }
        if let Some(f) = from.filter(|f| self.has_state(f)) {
            let f = f.to_string();
            self.each_state_map(&mut |m| m.copy(&f, name));
            self.each_pick_list(&mut |v| picks_copy(v, &f, name));
            let at = self
                .states
                .iter()
                .position(|s| s.name == f)
                .map_or(self.states.len(), |i| i + 1);
            let mut st = self.states[at - 1].clone();
            st.name = name.to_string();
            self.states.insert(at, st);
            if self.sys_own.contains(&f) {
                self.sys_own.insert(name.to_string());
            }
        } else {
            self.states.push(lensbench_project::State {
                name: name.to_string(),
                ..Default::default()
            });
        }
        self.state = Some(name.to_string());
        true
    }

    /// 状態 n を消す（状態ごとの値も）。今の状態なら基本に
    pub fn remove_state(&mut self, n: &str) {
        self.states.retain(|s| s.name != n);
        self.sys_own.remove(n);
        self.each_state_map(&mut |m| m.remove(n));
        self.each_pick_list(&mut |v| v.retain(|m| m.to != n && m.from != n));
        if self.state.as_deref() == Some(n) {
            self.state = None;
        }
    }

    /// 状態 from の名前を to にする（空・同じ名前があれば誤り）
    pub fn rename_state(&mut self, from: &str, to: &str) -> Result<(), String> {
        let to = to.trim();
        if to.is_empty() {
            return Err(tr("The state name is empty").into());
        }
        if to == from {
            return Ok(());
        }
        if self.has_state(to) {
            return Err(trf("There is already a state named {}", &[&to]));
        }
        let Some(i) = self.states.iter().position(|s| s.name == from) else {
            return Err(trf("No state {}", &[&from]));
        };
        self.states[i].name = to.to_string();
        for s in &mut self.states {
            for p in &mut s.picks {
                if p.from == from {
                    p.from = to.to_string();
                }
            }
        }
        if self.sys_own.remove(from) {
            self.sys_own.insert(to.to_string());
        }
        self.each_state_map(&mut |m| m.rename(from, to));
        self.each_pick_list(&mut |v| picks_rename(v, from, to));
        if self.state.as_deref() == Some(from) {
            self.state = Some(to.to_string());
        }
        Ok(())
    }

    /// どれかの状態が絞りの面を変えているか
    pub fn has_state_stop(&self) -> bool {
        self.all()
            .iter()
            .any(|l| self.get(l).is_some_and(|p| !p.state_stop.is_empty()))
    }

    /// 基本の絞り（要素の場所と要素の面の番号）。None は先頭に自動で置く絞り
    pub fn base_stop(&self) -> Option<(Loc, usize)> {
        self.stop_face().or_else(|| {
            self.all()
                .into_iter()
                .find(|l| self.get(l).is_some_and(Pick::is_stop))
                .map(|l| (l, 0))
        })
    }

    /// 状態 st（None は基本）の絞り
    pub fn stop_in(&self, st: Option<&str>) -> Option<(Loc, usize)> {
        st.and_then(|n| {
            self.all().into_iter().find_map(|l| {
                let i = *self.get(&l)?.state_stop.get(n)?;
                Some((l, i))
            })
        })
        .or_else(|| self.base_stop())
    }

    /// 状態 n の絞りを場所 loc の要素の面 i に（None なら状態の絞りをやめて基本の絞りに）
    pub fn set_state_stop(&mut self, n: &str, at: Option<(Loc, usize)>) {
        for l in self.all() {
            if let Some(p) = self.get_mut(&l) {
                p.state_stop.remove(n);
            }
        }
        if let Some((l, i)) = at {
            if let Some(p) = self.get_mut(&l) {
                p.state_stop.insert(n.to_string(), i);
            }
        }
    }

    /// 状態 n での要素 p のブロックの stop（状態の絞りが無ければ None。どこかの要素が状態の絞りを持てば、
    /// その要素は Some(Some(面))、基本の絞りの要素は Some(None) で基本の絞りをやめる）
    pub fn state_stop_value(&self, p: &Pick, n: &str) -> Option<Option<usize>> {
        let moved = self
            .all()
            .iter()
            .any(|l| self.get(l).is_some_and(|q| q.state_stop.contains_key(n)));
        if !moved {
            return None;
        }
        match p.state_stop.get(n) {
            Some(&i) => Some(Some(i)),
            None if p.stop().is_some() => Some(None),
            None => None,
        }
    }

    /// 状態 n の set のブロック id の項目に、状態の絞りの面（stop）と面の上書き（surface_edits、基本の上書きに
    /// 状態の上書きを重ねたもの。状態の set はブロックの項目を丸ごと置き換える）を書く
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
        if let Some(es) = p.edits_in(n) {
            let e = set.entry(id.to_string()).or_insert_with(|| json!({}));
            e["surface_edits"] = crate::combo_tree::edits_json(&es);
        }
    }

    /// 状態 n の名前の写しに使える名前（「n 2」「n 3」…で、まだ無いもの）
    /// 状態 n を d だけ動かす（列の入れ替え。状態は名前で指すので値・ピックアップはそのまま）。動かしたか
    pub fn move_state(&mut self, n: &str, d: isize) -> bool {
        let Some(i) = self.states.iter().position(|s| s.name == n) else {
            return false;
        };
        let j = i as isize + d;
        if j < 0 || j as usize >= self.states.len() {
            return false;
        }
        let s = self.states.remove(i);
        self.states.insert(j as usize, s);
        true
    }

    /// 状態 n を状態 after のすぐ右に置く
    pub fn place_state_after(&mut self, n: &str, after: &str) {
        if let Some(i) = self.states.iter().position(|s| s.name == n) {
            let s = self.states.remove(i);
            let at = self
                .states
                .iter()
                .position(|x| x.name == after)
                .map_or(self.states.len(), |k| k + 1);
            self.states.insert(at, s);
        }
    }

    /// 「Config N」の形の空いた名前
    pub fn next_config_name(&self) -> String {
        let name = format!("Config {}", self.states.len() + 1);
        if self.has_state(&name) {
            self.free_state_name(&name)
        } else {
            name
        }
    }

    pub fn free_state_name(&self, base: &str) -> String {
        (2..)
            .map(|k| format!("{base} {k}"))
            .find(|s| !self.has_state(s))
            .unwrap_or_default()
    }
}

/// 状態の名前 → 値の表（値の型によらずに写す・外す・名前を変える）
pub trait StateMap {
    fn copy(&mut self, from: &str, to: &str);
    fn remove(&mut self, n: &str);
    fn rename(&mut self, from: &str, to: &str);
}

impl<V: Clone> StateMap for BTreeMap<String, V> {
    fn copy(&mut self, from: &str, to: &str) {
        copy_key(self, from, to)
    }
    fn remove(&mut self, n: &str) {
        BTreeMap::remove(self, n);
    }
    fn rename(&mut self, from: &str, to: &str) {
        rename_key(self, from, to)
    }
}

/// 行の順位の鍵（行の名前）を f で付け替える（f が None なら変えない、Some(None) なら外す）
pub fn remap_rank(m: &mut BTreeMap<String, u32>, f: &dyn Fn(&str) -> Option<Option<String>>) {
    *m = std::mem::take(m)
        .into_iter()
        .filter_map(|(k, r)| match f(&k) {
            None => Some((k, r)),
            Some(n) => n.map(|n| (n, r)),
        })
        .collect();
}
