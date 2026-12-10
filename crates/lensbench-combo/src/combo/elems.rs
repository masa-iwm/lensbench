//! 要素の並び（最上位か BS の口の先）を、プロジェクトのブロックの木のまま持つ型 [`Elems`]。群は群のブロック
//! （[`GroupNode`]）として入れ子に持ち、要素は群をまたいで前から数えた番号（[`crate::combo_tree::Loc`] の 1 段）で引く。
//!
//! 要素の後の空気は、群の最後の要素でも要素の `after`（群の中の空気と群の後の空気を続けて）。群の中に入るのは
//! そのうち前から [`GroupNode::tail_air`] 個

use lensbench_project::Place;
use serde::{Deserialize, Serialize};

use super::Pick;

/// 並びの 1 つ: 要素か群（保存の形は要素ならそのまま、群なら群の欄。要素は知らない欄を読まないので見分けられる）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Node {
    Elem(Box<Pick>),
    Group(GroupNode),
}

/// 群のブロック（id・役割・移動・置き方と中の並び）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GroupNode {
    /// 群のブロックの id（id の無い群は仮の名前で、書き出しでは id を書かない）
    pub name: String,
    /// zoom・focus・fixed（空は無し）
    pub role: String,
    /// 群の移動 [mm]（光の進む向きが正。前の間隔に足し、後の間隔から引く）
    pub shift: f64,
    /// 置き方（ON/OFF・偏心・傾き。群のブロックの `on`・`off`・`decenter`・`tilt`）
    #[serde(skip_serializing_if = "crate::combo::is_default_place")]
    pub place: Place,
    /// 群の最後の要素の後の空気のうち、群の中にあるものの数（ほかは群の後）
    #[serde(skip_serializing_if = "crate::combo::is_zero_usize")]
    pub tail_air: usize,
    /// プロジェクトの群に id が無い（name は仮の名前）
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub anon: bool,
    pub(crate) items: Elems,
}

/// 要素の並び（群の木）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Elems(pub(crate) Vec<Node>);

impl GroupNode {
    /// 中の並び
    pub fn items(&self) -> &Elems {
        &self.items
    }

    /// 中身の無い群の見出し（名前・役割・移動・置き方・空気の数）
    fn head(&self) -> GroupNode {
        GroupNode {
            items: Elems::default(),
            ..self.clone_head()
        }
    }

    fn clone_head(&self) -> GroupNode {
        GroupNode {
            name: self.name.clone(),
            role: self.role.clone(),
            shift: self.shift,
            place: self.place.clone(),
            tail_air: self.tail_air,
            anon: self.anon,
            items: Elems::default(),
        }
    }
}

impl From<Vec<Pick>> for Elems {
    fn from(v: Vec<Pick>) -> Elems {
        Elems(v.into_iter().map(|p| Node::Elem(Box::new(p))).collect())
    }
}

impl Elems {
    /// 要素の数（群の中も）
    pub fn len(&self) -> usize {
        self.0
            .iter()
            .map(|n| match n {
                Node::Elem(_) => 1,
                Node::Group(g) => g.items.len(),
            })
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|n| match n {
            Node::Elem(_) => false,
            Node::Group(g) => g.items.is_empty(),
        })
    }

    /// 並びのノード（群はそのまま）
    pub fn nodes(&self) -> &[Node] {
        &self.0
    }

    /// 要素を前から（群の中も）
    pub fn iter(&self) -> std::vec::IntoIter<&Pick> {
        let mut v = Vec::new();
        fn go<'a>(e: &'a Elems, v: &mut Vec<&'a Pick>) {
            for n in &e.0 {
                match n {
                    Node::Elem(p) => v.push(p),
                    Node::Group(g) => go(&g.items, v),
                }
            }
        }
        go(self, &mut v);
        v.into_iter()
    }

    pub fn iter_mut(&mut self) -> std::vec::IntoIter<&mut Pick> {
        let mut v = Vec::new();
        fn go<'a>(e: &'a mut Elems, v: &mut Vec<&'a mut Pick>) {
            for n in &mut e.0 {
                match n {
                    Node::Elem(p) => v.push(p),
                    Node::Group(g) => go(&mut g.items, v),
                }
            }
        }
        go(self, &mut v);
        v.into_iter()
    }

    /// i 番目の要素のノードの番号と、そのノードの中での番号
    fn find(&self, i: usize) -> Option<(usize, usize)> {
        let mut i = i;
        for (k, n) in self.0.iter().enumerate() {
            let len = match n {
                Node::Elem(_) => 1,
                Node::Group(g) => g.items.len(),
            };
            if i < len {
                return Some((k, i));
            }
            i -= len;
        }
        None
    }

    pub fn get(&self, i: usize) -> Option<&Pick> {
        let (k, j) = self.find(i)?;
        match &self.0[k] {
            Node::Elem(p) => Some(p),
            Node::Group(g) => g.items.get(j),
        }
    }

    pub fn get_mut(&mut self, i: usize) -> Option<&mut Pick> {
        let (k, j) = self.find(i)?;
        match &mut self.0[k] {
            Node::Elem(p) => Some(p),
            Node::Group(g) => g.items.get_mut(j),
        }
    }

    pub fn first(&self) -> Option<&Pick> {
        self.get(0)
    }

    pub fn last(&self) -> Option<&Pick> {
        self.len().checked_sub(1).and_then(|i| self.get(i))
    }

    pub fn last_mut(&mut self) -> Option<&mut Pick> {
        self.len().checked_sub(1).and_then(|i| self.get_mut(i))
    }

    /// 最初に pred に合う要素の番号
    pub fn position(&self, pred: impl FnMut(&&Pick) -> bool) -> Option<usize> {
        let mut pred = pred;
        self.iter().position(|p| pred(&p))
    }

    /// 最後に（群の外）
    pub fn push(&mut self, p: Pick) {
        self.0.push(Node::Elem(Box::new(p)));
    }

    /// i 番目の前に差し込む（i が数以上なら最後）。前後の要素が同じ群にあれば、その群（両方を含む最も内の群）の中
    pub fn insert(&mut self, i: usize, p: Pick) {
        match self.find(i) {
            None => self.push(p),
            Some((k, 0)) => self.0.insert(k, Node::Elem(Box::new(p))),
            Some((k, j)) => match &mut self.0[k] {
                Node::Group(g) => g.items.insert(j, p),
                Node::Elem(_) => unreachable!("要素の中の番号は 0"),
            },
        }
    }

    /// i 番目の要素を外す。空になった群は群ごと外す
    pub fn remove(&mut self, i: usize) -> Option<Pick> {
        let (k, j) = self.find(i)?;
        match &mut self.0[k] {
            Node::Elem(_) => match self.0.remove(k) {
                Node::Elem(p) => Some(*p),
                Node::Group(_) => None,
            },
            Node::Group(g) => {
                let p = g.items.remove(j);
                if g.items.is_empty() {
                    self.0.remove(k);
                }
                p
            }
        }
    }

    /// i 番目と j 番目の要素を入れ替える（群は場所のまま。中の要素だけが入れ替わる）
    pub fn swap(&mut self, i: usize, j: usize) {
        if i == j {
            return;
        }
        let (a, b) = (i.min(j), i.max(j));
        let mut v: Vec<&mut Pick> = self.iter_mut().collect();
        if b >= v.len() {
            return;
        }
        let (lo, hi) = v.split_at_mut(b);
        std::mem::swap(&mut *lo[a], &mut *hi[0]);
    }

    /// i 番目からの要素を外して返す。i 番目が群の途中なら、その群の後ろの部分は群の外へ出し（前の部分は群に
    /// 残る）、i 番目から始まる群は群のまま返す
    pub fn split_off(&mut self, i: usize) -> Vec<Node> {
        let Some((k, j)) = self.find(i) else {
            return Vec::new();
        };
        if j == 0 {
            return self.0.split_off(k);
        }
        let mut rest = self.0.split_off(k + 1);
        let mut out = match &mut self.0[k] {
            Node::Group(g) => g.items.split_off(j),
            Node::Elem(_) => unreachable!("要素の中の番号は 0"),
        };
        out.append(&mut rest);
        out
    }

    /// i 番目が群（入れ子も）の先頭なら、その群の前へ出す（群にほかの要素があるときだけ。群は後ろの要素で残る）
    pub fn pull_front(&mut self, i: usize) {
        let Some((k, j)) = self.find(i) else {
            return;
        };
        let Node::Group(g) = &mut self.0[k] else {
            return;
        };
        g.items.pull_front(j);
        if j == 0 && g.items.0.len() > 1 && matches!(g.items.0[0], Node::Elem(_)) {
            let n = g.items.0.remove(0);
            self.0.insert(k, n);
        }
    }

    /// [`Elems::split_off`] と同じだが、i 番目を含む群（入れ子も）からは群の先頭でも外へ出す（空になった群は外す）
    pub fn split_lift(&mut self, i: usize) -> Vec<Node> {
        let Some((k, j)) = self.find(i) else {
            return Vec::new();
        };
        let Node::Group(g) = &mut self.0[k] else {
            return self.0.split_off(k);
        };
        let mut out = g.items.split_lift(j);
        let empty = g.items.is_empty();
        let mut rest = self.0.split_off(k + 1);
        if empty {
            self.0.truncate(k);
        }
        out.append(&mut rest);
        out
    }

    /// ノードを最後に足す
    pub fn extend(&mut self, nodes: Vec<Node>) {
        self.0.extend(nodes);
    }

    /// 全部の要素（群をほどいて）
    pub fn into_picks(self) -> Vec<Pick> {
        let mut v = Vec::new();
        fn go(e: Elems, v: &mut Vec<Pick>) {
            for n in e.0 {
                match n {
                    Node::Elem(p) => v.push(*p),
                    Node::Group(g) => go(g.items, v),
                }
            }
        }
        go(self, &mut v);
        v
    }

    /// i 番目の要素が入っている群（外から内）
    pub fn groups_of(&self, i: usize) -> Vec<&GroupNode> {
        let mut out = Vec::new();
        let mut e = self;
        let mut i = i;
        while let Some((k, j)) = e.find(i) {
            match &e.0[k] {
                Node::Elem(_) => break,
                Node::Group(g) => {
                    out.push(g);
                    e = &g.items;
                    i = j;
                }
            }
        }
        out
    }

    /// i 番目の要素の群の名前の並び（外から内）
    pub fn group_path(&self, i: usize) -> Vec<String> {
        self.groups_of(i)
            .into_iter()
            .map(|g| g.name.clone())
            .collect()
    }

    /// 群を前から（入れ子は外の群の後に内の群）
    pub fn groups(&self) -> Vec<&GroupNode> {
        let mut v = Vec::new();
        self.each_group(&mut |g| v.push(g));
        v
    }

    /// 群を [`Elems::groups`] と同じ順に
    pub fn each_group<'a>(&'a self, f: &mut impl FnMut(&'a GroupNode)) {
        for n in &self.0 {
            if let Node::Group(g) = n {
                f(g);
                g.items.each_group(f);
            }
        }
    }

    /// 群を [`Elems::groups`] と同じ順に（変える）
    pub fn each_group_mut(&mut self, f: &mut impl FnMut(&mut GroupNode)) {
        for n in &mut self.0 {
            if let Node::Group(g) = n {
                f(g);
                g.items.each_group_mut(f);
            }
        }
    }

    /// 名前の群のノード（入っている並びと、その中の番号）を見つけて f に
    fn with_group<T>(
        &mut self,
        name: &str,
        f: &mut impl FnMut(&mut Vec<Node>, usize) -> T,
    ) -> Option<T> {
        if let Some(k) = self
            .0
            .iter()
            .position(|n| matches!(n, Node::Group(g) if g.name == name))
        {
            return Some(f(&mut self.0, k));
        }
        for n in &mut self.0 {
            if let Node::Group(g) = n {
                if let Some(t) = g.items.with_group(name, f) {
                    return Some(t);
                }
            }
        }
        None
    }

    /// 名前の群を解除する（中身はその場所に残す）。解除したか
    pub fn ungroup(&mut self, name: &str) -> bool {
        self.with_group(name, &mut |v, k| {
            if let Node::Group(g) = v.remove(k) {
                for (i, n) in g.items.0.into_iter().enumerate() {
                    v.insert(k + i, n);
                }
            }
        })
        .is_some()
    }

    /// 番号 a..=b の要素を群 g（中身は空の見出し）にする。範囲は群の一部だけにかからない（[`Elems::can_wrap`]）
    pub fn wrap(&mut self, a: usize, b: usize, g: GroupNode) -> bool {
        let (Some((ka, ja)), Some((kb, jb))) = (self.find(a), self.find(b)) else {
            return false;
        };
        if ka == kb {
            if let Node::Group(inner) = &mut self.0[ka] {
                return inner.items.wrap(ja, jb, g);
            }
        }
        let last_len = match &self.0[kb] {
            Node::Elem(_) => 1,
            Node::Group(x) => x.items.len(),
        };
        if ja != 0 || jb + 1 != last_len {
            return false;
        }
        let nodes: Vec<Node> = self.0.drain(ka..=kb).collect();
        self.0.insert(
            ka,
            Node::Group(GroupNode {
                items: Elems(nodes),
                ..g
            }),
        );
        true
    }

    /// 番号 a..=b の要素を群にできるか（群の一部だけにかからない）
    pub fn can_wrap(&self, a: usize, b: usize) -> bool {
        let (Some((ka, ja)), Some((kb, jb))) = (self.find(a), self.find(b)) else {
            return false;
        };
        if ka == kb {
            if let Node::Group(inner) = &self.0[ka] {
                return inner.items.can_wrap(ja, jb);
            }
        }
        let last_len = match &self.0[kb] {
            Node::Elem(_) => 1,
            Node::Group(x) => x.items.len(),
        };
        ja == 0 && jb + 1 == last_len
    }

    /// 要素ごとの群の道を変えて組み直す: 群の道が `paths` のとおりになるよう、続く同じ名前の要素を群にする
    /// （同じ名前の群は最初の続きだけ）。群の見出し（役割・移動など）は名前で引き継ぐ
    pub fn regroup(&mut self, paths: &[Vec<String>]) {
        let mut heads: Vec<GroupNode> = Vec::new();
        self.each_group(&mut |g| heads.push(g.head()));
        let picks = std::mem::take(self).into_picks();
        let parts: Vec<(Pick, &[String])> = picks
            .into_iter()
            .zip(
                paths
                    .iter()
                    .map(Vec::as_slice)
                    .chain(std::iter::repeat(&[][..])),
            )
            .collect();
        let mut used = std::collections::BTreeSet::new();
        *self = build(parts, 0, &heads, &mut used);
    }
}

/// 群の道の段 depth で、続く同じ名前の要素を群にする（同じ名前の群は最初の続きだけ）
fn build(
    parts: Vec<(Pick, &[String])>,
    depth: usize,
    heads: &[GroupNode],
    used: &mut std::collections::BTreeSet<String>,
) -> Elems {
    let mut out = Elems::default();
    let mut parts = parts.into_iter().peekable();
    while let Some((p, path)) = parts.next() {
        let Some(g) = path.get(depth).cloned() else {
            out.push(p);
            continue;
        };
        let mut run = vec![(p, path)];
        while let Some(x) = parts.next_if(|x| x.1.get(depth) == Some(&g)) {
            run.push(x);
        }
        let items = build(run, depth + 1, heads, used);
        if used.insert(g.clone()) {
            let head = heads
                .iter()
                .find(|h| h.name == g)
                .map(GroupNode::clone_head)
                .unwrap_or_else(|| GroupNode {
                    name: g,
                    ..Default::default()
                });
            out.0.push(Node::Group(GroupNode { items, ..head }));
        } else {
            out.0.extend(items.0);
        }
    }
    out
}

impl std::ops::Index<usize> for Elems {
    type Output = Pick;
    fn index(&self, i: usize) -> &Pick {
        self.get(i).expect("要素の番号")
    }
}

impl std::ops::IndexMut<usize> for Elems {
    fn index_mut(&mut self, i: usize) -> &mut Pick {
        self.get_mut(i).expect("要素の番号")
    }
}

impl<'a> IntoIterator for &'a Elems {
    type Item = &'a Pick;
    type IntoIter = std::vec::IntoIter<&'a Pick>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Elems {
    type Item = &'a mut Pick;
    type IntoIter = std::vec::IntoIter<&'a mut Pick>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
