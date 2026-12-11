//! 状態の系の値（プロジェクトの `states[].system`）: 状態はプロジェクトの形のまま持ち、GUI の欄はそのつど基本の値に
//! 当てた見え方（[`SysSnap`]）を作って読み書きする。持つのは基本と違う項目だけ

use super::Combo;
use crate::sysset::{SysDiff, SysSnap};
use lensbench_project::state_picks::StatePick;
use lensbench_project::State;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// 状態ごとに変えられる系の値の項目（[`SysSnap`] が読み書きするもの。書く順もこの順）
pub const SNAP_KEYS: [&str; 9] = [
    "wavelengths",
    "primary",
    "aperture",
    "fields",
    "object_distance",
    "telecentric",
    "aiming",
    "afocal",
    "afocal_unit",
];

impl SysSnap {
    /// 状態の `system` に持つ形の項目（[`SNAP_KEYS`] の全部。書かない既定の値も書く）。テレセントリックは物体が無限遠
    /// でも持つ（ファイルには書かない、[`Self::file_items`]）
    pub fn items(&self) -> Map<String, Value> {
        let mut m = self.file_items();
        m["telecentric"] = json!(self.telecentric);
        m
    }

    /// ファイルに書く形の項目（物体が無限遠ならテレセントリックは書かない＝なし）
    pub fn file_items(&self) -> Map<String, Value> {
        let mut t = Combo::default();
        t.apply_snap(self);
        let mut v = json!({});
        t.put_settings(&mut v);
        SNAP_KEYS
            .iter()
            .map(|&k| {
                // 書かない項目は既定（無限遠・テレセントリックなし・エイミングなし・アフォーカルなし）
                let x = v.get(k).cloned().unwrap_or(match k {
                    "telecentric" => json!(false),
                    "aiming" => json!("off"),
                    "afocal" => json!(false),
                    "afocal_unit" => json!(lensbench_core::system::AfocalUnit::default()),
                    _ => Value::Null,
                });
                (k.to_string(), x)
            })
            .collect()
    }
}

/// 基本の値 base に、状態の `system` の系の値の項目を当てた値。読めなければ誤り
pub(crate) fn snap_of(base: &SysSnap, sys: &Map<String, Value>) -> Result<SysSnap, String> {
    let mut t = Combo::default();
    t.apply_snap(base);
    let mut v = json!({});
    t.put_settings(&mut v);
    for k in SNAP_KEYS {
        match sys.get(k) {
            Some(Value::Null) => {
                v.as_object_mut().map(|o| o.remove(k));
            }
            Some(x) => v[k] = x.clone(),
            None => {}
        }
    }
    crate::combo_from::snap_from(base, &v)
}

impl Combo {
    /// 状態の名前（並びの順）
    pub fn state_names(&self) -> impl Iterator<Item = &str> {
        self.states.iter().map(|s| s.name.as_str())
    }

    /// 状態の名前の並び
    pub fn state_list(&self) -> Vec<String> {
        self.state_names().map(str::to_string).collect()
    }

    /// 状態の数
    pub fn state_count(&self) -> usize {
        self.states.len()
    }

    /// 状態 n があるか
    pub fn has_state(&self, n: &str) -> bool {
        self.states.iter().any(|s| s.name == n)
    }

    /// 値の無い状態 n を最後に足す（今の状態は変えない。同じ名前があれば何もしない）
    pub fn push_state(&mut self, n: &str) {
        if !self.has_state(n) {
            self.states.push(State {
                name: n.to_string(),
                ..Default::default()
            });
        }
    }

    /// 状態の名前を並びごと置き換える（値の無い状態。試験・例の組み立て）
    pub fn set_state_names(&mut self, names: &[&str]) {
        self.states = names
            .iter()
            .map(|n| State {
                name: n.to_string(),
                ..Default::default()
            })
            .collect();
    }

    /// 状態 n（組合せが持つ形。要素・空気・群の値は書いたまま）
    pub fn state_ref(&self, n: &str) -> Option<&State> {
        self.states.iter().find(|s| s.name == n)
    }

    pub(crate) fn state_mut(&mut self, n: &str) -> Option<&mut State> {
        self.states.iter_mut().find(|s| s.name == n)
    }

    /// 状態 n の系の値の項目（状態の `system`）
    pub fn state_system(&self, n: &str) -> Option<&Map<String, Value>> {
        self.state_ref(n).map(|s| &s.system)
    }

    /// 状態 n が自分の系の値（[`SNAP_KEYS`]）を使うか
    pub fn state_has_sys(&self, n: &str) -> bool {
        self.sys_own.contains(n)
            || self
                .state_ref(n)
                .is_some_and(|s| SNAP_KEYS.iter().any(|k| s.system.contains_key(*k)))
    }

    /// 自分の系の値を使うと決めた状態（まだ値を持たないものも。ブロックと状態には出ず、見え方の `gui.view.sys_own`）
    pub fn sys_own(&self) -> &std::collections::BTreeSet<String> {
        &self.sys_own
    }

    /// [`Combo::sys_own`] を替える
    pub fn set_sys_own(&mut self, v: std::collections::BTreeSet<String>) {
        self.sys_own = v;
    }

    /// 状態 n が自分の系の値を使うか決める（やめると状態の系の値を消す）
    pub fn set_state_has_sys(&mut self, n: &str, on: bool) {
        if on {
            self.sys_own.insert(n.to_string());
        } else {
            self.sys_own.remove(n);
            if let Some(s) = self.state_mut(n) {
                s.system.retain(|k, _| !SNAP_KEYS.contains(&k.as_str()));
            }
        }
    }

    /// どれかの状態が自分の系の値を使うか
    pub fn any_state_sys(&self) -> bool {
        self.states.iter().any(|s| self.state_has_sys(&s.name))
    }

    /// 状態 n の系の値（状態で変えていない値は基本の値）。状態で系の値を持たなければ None
    pub fn state_snap(&self, n: &str) -> Option<SysSnap> {
        if !self.state_has_sys(n) {
            return None;
        }
        let base = self.snap();
        let sys = &self.state_ref(n)?.system;
        Some(snap_of(&base, sys).unwrap_or(base))
    }

    /// 状態 n の系の値を s に（基本と違う項目だけを持つ）
    pub fn set_state_snap(&mut self, n: &str, s: &SysSnap) {
        let base = self.snap().items();
        let items = s.items();
        self.sys_own.insert(n.to_string());
        if let Some(st) = self.state_mut(n) {
            for k in SNAP_KEYS {
                if items[k] == base[k] {
                    st.system.remove(k);
                } else {
                    st.system.insert(k.into(), items[k].clone());
                }
            }
        }
    }

    /// 基本の系の値を変えた後（before は変える前の基本）: 状態が持つ値のうち前の基本と同じものは新しい基本に付いて
    /// いかせ、視野・波長を足す・消す・入れ替えたら、状態で変えた点を同じ点に付いていかせる
    pub fn base_sys_changed(&mut self, before: &SysSnap) {
        let now = self.snap();
        if now == *before {
            return;
        }
        let fm = crate::sysset::diff::list_map(&before.fields, &now.fields);
        let wm = crate::sysset::diff::list_map(&before.waves, &now.waves);
        let names: Vec<String> = self
            .states
            .iter()
            .filter(|s| SNAP_KEYS.iter().any(|k| s.system.contains_key(*k)))
            .map(|s| s.name.clone())
            .collect();
        for n in names {
            let Some(sys) = self.state_system(&n) else {
                continue;
            };
            let Ok(old) = snap_of(before, sys) else {
                continue;
            };
            let mut d = SysDiff::of(before, &old);
            if let Some(m) = &fm {
                d.fields.remap(m, before.fields.len(), now.fields.len());
            }
            if let Some(m) = &wm {
                d.waves.remap(m, before.waves.len(), now.waves.len());
            }
            let s = d.apply(&now);
            self.set_state_snap(&n, &s);
        }
    }

    /// [`Self::apply_snap`] で基本の系の値を s にし、状態の値を付いていかせる（[`Self::base_sys_changed`]）
    pub fn set_base_snap(&mut self, s: &SysSnap) {
        let before = self.snap();
        self.apply_snap(s);
        self.base_sys_changed(&before);
    }

    /// 状態 n の BS の経路（無ければ None で基本の経路）
    pub fn state_path(&self, n: &str) -> Option<String> {
        let x = self.state_ref(n)?.system.get("path")?;
        Some(x.as_str().unwrap_or_default().to_string())
    }

    /// 状態 n の BS の経路を p に（None は基本の経路に従う）
    pub fn set_state_path(&mut self, n: &str, p: Option<String>) {
        if let Some(s) = self.state_mut(n) {
            match p {
                Some(p) => s.system.insert("path".into(), json!(p)),
                None => s.system.remove("path"),
            };
        }
    }

    /// どれかの状態が BS の経路を持つか
    pub fn any_state_path(&self) -> bool {
        self.states.iter().any(|s| s.system.contains_key("path"))
    }

    /// 状態 n が、欄の無い系の値（温度・気圧、GLRS、像面など）を持つか
    pub fn has_state_more(&self, n: &str) -> bool {
        self.state_ref(n).is_some_and(|s| {
            s.system
                .keys()
                .any(|k| k != "path" && !SNAP_KEYS.contains(&k.as_str()))
        })
    }

    /// 状態 n のピックアップ（プロジェクトの `states[].picks` のうち、GUI の行にしていないもの）
    pub fn state_picks(&self, n: &str) -> &[StatePick] {
        self.state_ref(n).map_or(&[], |s| &s.picks)
    }

    /// 状態のピックアップを全部取り出す（状態の名前 → ピックアップ）
    pub fn take_state_picks(&mut self) -> BTreeMap<String, Vec<StatePick>> {
        self.states
            .iter_mut()
            .filter(|s| !s.picks.is_empty())
            .map(|s| (s.name.clone(), std::mem::take(&mut s.picks)))
            .collect()
    }

    /// 状態 n のピックアップを v に
    pub fn set_state_picks(&mut self, n: &str, v: Vec<StatePick>) {
        if let Some(s) = self.state_mut(n) {
            s.picks = v;
        }
    }

    /// 状態 n の系の値を基本と比べ、違う項目をプロジェクトの状態の `system` の形で返す（欄の無い項目はそのまま）
    pub fn state_project(&self, n: &str) -> Map<String, Value> {
        let mut out = Map::new();
        let Some(st) = self.state_ref(n) else {
            return out;
        };
        if let Some(s) = self.state_snap(n) {
            let (a, b) = (self.snap().file_items(), s.file_items());
            for k in SNAP_KEYS {
                if a[k] != b[k] {
                    out.insert(k.into(), b[k].clone());
                }
            }
        }
        if let Some(p) = self.state_path(n) {
            let p: String = p
                .chars()
                .map(|c| c.to_ascii_uppercase())
                .filter(|c| matches!(c, 'T' | 'R'))
                .collect();
            let base: String = self
                .path()
                .chars()
                .map(|c| c.to_ascii_uppercase())
                .collect();
            if p != base {
                out.insert(
                    "path".into(),
                    if p.is_empty() { Value::Null } else { json!(p) },
                );
            }
        }
        for (k, x) in &st.system {
            if k != "path" && !SNAP_KEYS.contains(&k.as_str()) {
                out.insert(k.clone(), x.clone());
            }
        }
        out
    }
}
