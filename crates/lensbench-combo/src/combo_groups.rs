//! 組合せの群: 名前の一覧・欄の補完の候補と、レンズデータの表から群にする・群を解除する操作。
//! 群は要素ごとに外から内の名前の並び（[`Pick::group`]）で持ち、続く同じ道の要素を群のブロック（入れ子も）にする。
//! 群は BS の 1 つの腕（同じ並び）の中に閉じる

use crate::combo::{Combo, ElemKind, Pick};
use crate::combo_tree::Loc;
use crate::i18n::{tr, trf};

/// 欄の文字（外から内を `/` で区切る）を群の道に
pub fn group_path_of(text: &str) -> Vec<String> {
    text.split('/')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 要素の群の欄を読む: 名前の並び（外から内）か、前の版の名前 1 つの文字（空は群に入れない）
pub fn group_path<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum G {
        One(String),
        Path(Vec<String>),
    }
    let v = match <G as serde::Deserialize>::deserialize(d)? {
        G::One(s) => vec![s],
        G::Path(v) => v,
    };
    Ok(v.into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect())
}

/// 群の名前に使えるか（空・`/` を含む名前は使えない）
fn name_ok(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err(tr("Enter a group name").into());
    }
    if name.contains('/') {
        return Err(tr("A group name cannot contain /").into());
    }
    Ok(())
}

impl Combo {
    /// 要素の群の名前（外の群から、出てくる順に 1 回ずつ）
    pub fn group_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for p in self.all().iter().filter_map(|l| self.get(l)) {
            for g in &p.group {
                if !names.contains(g) {
                    names.push(g.clone());
                }
            }
        }
        names
    }

    /// 要素 `me` の群の欄の補完の候補: ほかの要素の群の道（外の群だけのものも、`G1`・`G1/G2`）
    pub fn group_choices(&self, me: &[usize]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for l in self.all().iter().filter(|l| l.as_slice() != me) {
            let Some(p) = self.get(l) else { continue };
            for n in 1..=p.group.len() {
                let t = p.group[..n].join("/");
                if !out.contains(&t) {
                    out.push(t);
                }
            }
        }
        out
    }

    /// 並びの中の要素 `locs`（道の順）を群 `name` にする。群は同じ並びの続いた要素だけ。外の群の中の一部を
    /// 群にする（入れ子）・群を含む範囲を群にする（外へ入れ子）のどちらもでき、群の一部だけにかかる範囲は断る
    pub fn make_group(&mut self, locs: &[Loc], name: &str) -> Result<(), String> {
        let name = name.trim();
        name_ok(name)?;
        let ids: Vec<String> = self.ids_all().into_iter().map(|x| x.1).collect();
        if ids.iter().any(|i| i == name) {
            return Err(trf("{} is the same as an element name", &[&name]));
        }
        if self.group_names().iter().any(|g| g == name) {
            return Err(trf("A group named {} already exists", &[&name]));
        }
        let (first, last) = match (locs.first(), locs.last()) {
            (Some(a), Some(b)) => (a.clone(), b.clone()),
            _ => return Err(tr("Select whole elements to make a group").into()),
        };
        let (a, prefix) = first.split_last().expect("loc");
        let (b, prefix_b) = last.split_last().expect("loc");
        let one_list = prefix == prefix_b
            && locs.len() == b + 1 - a
            && locs
                .iter()
                .enumerate()
                .all(|(i, l)| l.split_last() == Some((&(a + i), prefix)));
        if !one_list {
            return Err(tr(
                "A group must be consecutive elements in one path (not across a beam splitter)",
            )
            .into());
        }
        let list = self.list_at(prefix).ok_or("loc")?;
        let range = &list[*a..=*b];
        if range
            .iter()
            .any(|p| p.kind == ElemKind::Splitter && p.branched)
        {
            return Err(tr("A beam splitter with arms cannot be put in a group").into());
        }
        // 範囲の要素に共通の外の群（深さ d）。範囲の端で、その次の段の群が範囲の外へ続いていれば一部だけ
        let d = common_depth(range);
        let cut = |inside: &Pick, outside: Option<&Pick>| {
            outside.is_some_and(|o| {
                inside.group.len() > d && o.group.len() > d && o.group[..=d] == inside.group[..=d]
            })
        };
        let before = a.checked_sub(1).and_then(|i| list.get(i));
        let after = list.get(b + 1);
        if cut(&range[0], before) || cut(&range[range.len() - 1], after) {
            return Err(tr(
                "The range covers only part of a group (select the whole group, or only inside it)",
            )
            .into());
        }
        let list = self.list_at_mut(prefix).ok_or("loc")?;
        for p in &mut list[*a..=*b] {
            p.group.insert(d, name.to_string());
        }
        // 役割・移動の欄（パネルが描くときに足すと、元に戻すの段が分かれる）
        if !self.groups.iter().any(|g| g.name == name) {
            self.groups.push(crate::combo::GroupDef {
                name: name.to_string(),
                ..Default::default()
            });
        }
        Ok(())
    }

    /// 群 `name` を解除する（中の要素・内側の群は残す）。役割・移動も消す
    pub fn ungroup(&mut self, name: &str) -> Result<(), String> {
        if !self.group_names().iter().any(|g| g == name) {
            return Err(trf("{} is not a group of the combination", &[&name]));
        }
        for l in self.all() {
            if let Some(p) = self.get_mut(&l) {
                p.group.retain(|g| g != name);
            }
        }
        self.groups.retain(|g| g.name != name);
        Ok(())
    }

    /// 群 `name` の役割・移動（解除で消えるもの）の説明。無ければ None
    pub fn group_settings(&self, name: &str) -> Option<String> {
        let d = self.groups.iter().find(|g| g.name == name)?;
        let mut v: Vec<String> = Vec::new();
        if !d.role.is_empty() {
            v.push(trf("role {}", &[&d.role]));
        }
        if d.shift != 0.0 {
            v.push(trf("shift {} mm", &[&d.shift]));
        }
        if !d.state_shift.is_empty() {
            v.push(trf("shift in {} states", &[&d.state_shift.len()]));
        }
        (!v.is_empty()).then(|| v.join(", "))
    }
}

/// 要素の並びに共通の外の群の深さ
fn common_depth(ps: &[Pick]) -> usize {
    let first = &ps[0].group;
    (0..first.len())
        .take_while(|&i| ps.iter().all(|p| p.group.get(i) == Some(&first[i])))
        .count()
}
