//! 組合せの群: 名前の一覧・欄の補完の候補と、レンズデータの表から群にする・群を解除する操作。
//! 群は要素の並び（[`crate::combo::Elems`]）の中の群のノード（入れ子も）で持つ。群は BS の 1 つの腕（同じ並び）の中に閉じる

#[cfg(feature = "combination")]
use crate::combo::Combo;
#[cfg(feature = "combination")]
use crate::combo::{GroupNode, Node};
#[cfg(feature = "combination")]
use crate::combo_tree::Loc;
use crate::i18n::tr;
#[cfg(feature = "combination")]
use crate::i18n::trf;

/// 欄の文字（外から内を `/` で区切る）を群の道に
pub fn group_path_of(text: &str) -> Vec<String> {
    text.split('/')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 群の名前に使えるか（空・`/` を含む名前は使えない）
pub(crate) fn name_ok(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err(tr("Enter a group name").into());
    }
    if name.contains('/') {
        return Err(tr("A group name cannot contain /").into());
    }
    Ok(())
}

#[cfg(feature = "combination")]
impl Combo {
    /// 全部の群（最上位の並びから、BS の口の先も。入れ子は外の群の後に内の群）
    pub fn groups(&self) -> Vec<&GroupNode> {
        let mut v = Vec::new();
        self.each_list(&mut |e| v.extend(e.groups()));
        v
    }

    /// [`Combo::groups`] の k 番目の群（変える）
    pub fn group_at_mut(&mut self, k: usize) -> Option<&mut GroupNode> {
        let name = self.groups().get(k)?.name.clone();
        self.group_mut(&name)
    }

    /// 名前の群
    pub fn group(&self, name: &str) -> Option<&GroupNode> {
        self.groups().into_iter().find(|g| g.name == name)
    }

    /// 名前の群（変える）
    pub fn group_mut(&mut self, name: &str) -> Option<&mut GroupNode> {
        fn go<'a>(e: &'a mut crate::combo::Elems, name: &str) -> Option<&'a mut GroupNode> {
            if let Some(k) =
                e.0.iter()
                    .position(|n| matches!(n, Node::Group(g) if g.name == name))
            {
                return match &mut e.0[k] {
                    Node::Group(g) => Some(g),
                    Node::Elem(_) => None,
                };
            }
            for n in &mut e.0 {
                match n {
                    Node::Group(g) => {
                        if let Some(x) = go(&mut g.items, name) {
                            return Some(x);
                        }
                    }
                    Node::Elem(p) => {
                        for b in p.ports.iter_mut() {
                            if let Some(x) = go(&mut b.picks, name) {
                                return Some(x);
                            }
                        }
                    }
                }
            }
            None
        }
        go(&mut self.picks, name)
    }

    /// 場所の要素の群の名前の並び（外から内）
    pub fn group_path(&self, loc: &[usize]) -> Vec<String> {
        let Some((&i, prefix)) = loc.split_last() else {
            return Vec::new();
        };
        self.list_at(prefix)
            .map(|e| e.group_path(i))
            .unwrap_or_default()
    }

    /// 場所の要素の群の道を path に（並びの要素の群の道を変えて組み直す: 続く同じ名前の要素が 1 つの群、
    /// 同じ名前の群は最初の続きだけ。役割・移動は名前で引き継ぐ）
    pub fn set_group_path(&mut self, loc: &[usize], path: Vec<String>) {
        self.keep_group_rows(|c| c.set_group_path_in(loc, path))
    }

    fn set_group_path_in(&mut self, loc: &[usize], path: Vec<String>) {
        // 要素の名前と同じ名前は群にしない（ブロックの id が重なる）
        let ids: Vec<String> = self.ids_all().into_iter().map(|x| x.1).collect();
        let path: Vec<String> = path.into_iter().filter(|g| !ids.contains(g)).collect();
        let Some((&i, prefix)) = loc.split_last() else {
            return;
        };
        let Some(e) = self.list_at_mut(prefix) else {
            return;
        };
        let mut paths: Vec<Vec<String>> = (0..e.len()).map(|k| e.group_path(k)).collect();
        if let Some(x) = paths.get_mut(i) {
            *x = path;
        }
        e.regroup(&paths);
    }

    /// 要素の群の名前（外の群から、出てくる順に 1 回ずつ）
    pub fn group_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for g in self.groups() {
            if !names.contains(&g.name) {
                names.push(g.name.clone());
            }
        }
        names
    }

    /// 要素 `me` の群の欄の補完の候補: ほかの要素の群の道（外の群だけのものも、`G1`・`G1/G2`）
    pub fn group_choices(&self, me: &[usize]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for l in self.all().iter().filter(|l| l.as_slice() != me) {
            let g = self.group_path(l);
            for n in 1..=g.len() {
                let t = g[..n].join("/");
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
        self.keep_group_rows(|c| c.make_group_in(locs, name))
    }

    fn make_group_in(&mut self, locs: &[Loc], name: &str) -> Result<(), String> {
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
        if (*a..=*b).any(|i| list.get(i).is_some_and(|p| p.is_branched())) {
            return Err(tr("A beam splitter with arms cannot be put in a group").into());
        }
        if !list.can_wrap(*a, *b) {
            return Err(tr(
                "The range covers only part of a group (select the whole group, or only inside it)",
            )
            .into());
        }
        let list = self.list_at_mut(prefix).ok_or("loc")?;
        list.wrap(
            *a,
            *b,
            GroupNode {
                name: name.to_string(),
                ..Default::default()
            },
        );
        Ok(())
    }

    /// 群 `name` を解除する（中の要素・内側の群は残す）。役割・移動も消す
    pub fn ungroup(&mut self, name: &str) -> Result<(), String> {
        self.keep_group_rows(|c| c.ungroup_in(name))
    }

    fn ungroup_in(&mut self, name: &str) -> Result<(), String> {
        let mut done = false;
        self.each_list_mut(&mut |e| done = done || e.ungroup(name));
        if !done {
            return Err(trf("{} is not a group of the combination", &[&name]));
        }
        self.forget_id(name);
        Ok(())
    }

    /// 群 `name` の役割・移動（解除で消えるもの）の説明。無ければ None
    pub fn group_settings(&self, name: &str) -> Option<String> {
        let d = self.group(name)?;
        let mut v: Vec<String> = Vec::new();
        if !d.role.is_empty() {
            v.push(trf("role {}", &[&d.role]));
        }
        if d.shift != 0.0 {
            v.push(trf("shift {} mm", &[&d.shift]));
        }
        let k = self.state_item_count(name, "shift");
        if k > 0 {
            v.push(trf("shift in {} states", &[&k]));
        }
        (!v.is_empty()).then(|| v.join(", "))
    }
}
