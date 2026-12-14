//! 組合せの分岐: BS の口 B・C・D の先の要素の並び（分岐の木）、BS を通る順の経路、
//! 今の経路に沿った要素の並び（[`Combo::chain`]）。
//!
//! 組合せの要素は木になる。最上位の並び [`Combo::picks`] の BS が分岐を持つと（[`Pick::branched`]）、
//! その BS は並びの最後に置き、口 B（透過）・C（反射）・D（B から戻る光の反射）の先にそれぞれの並び
//! [`Branch`] を持つ。図・キー・面の表は「今の経路に沿った要素の並び」を番号で扱う（分岐が無ければ
//! 最上位の並びそのもの）。

#[cfg(feature = "combination")]
use crate::sys_parts::SysParts;
#[cfg(feature = "combination")]
use lensbench_project::Block;

use serde_json::{json, Value};

#[cfg(feature = "combination")]
use crate::combo::Combo;
use crate::combo::{Air, ElemKind, Elems, Pick};
#[cfg(feature = "combination")]
use crate::combo::{GroupNode, Node};

/// BS の口の先の並び
#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    /// BS の口から最初の要素までの空気のブロックの並び（要素が無ければ像面まで）
    pub(crate) lead: Vec<Air>,
    pub(crate) picks: Elems,
}

impl Default for Branch {
    fn default() -> Self {
        Branch {
            lead: vec![Air::new(20.0)],
            picks: Elems::default(),
        }
    }
}

/// 口の名前（[`Pick::ports`] の番号の順）
pub const PORTS: [&str; 3] = ["B", "C", "D"];

/// 要素の場所: 並びの中の番号と口の番号（0 = B, 1 = C, 2 = D）を交互に並べる。
/// `[i]` は最上位の i 番目、`[i, p, j]` は最上位の i 番目の BS の口 p の先の j 番目
pub type Loc = Vec<usize>;

/// 間隔（空気）の場所
#[derive(Debug, Clone, PartialEq)]
pub enum Gap {
    /// 前の絞りから最初の要素まで
    Stop,
    /// 要素の後の空気
    Air(Loc),
    /// BS（場所）の口の先の最初の空気
    Lead(Loc, usize),
}

/// 今の経路に沿った要素の 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub loc: Loc,
    /// BS: 光が出る口（0 = B, 1 = C）
    pub port: Option<usize>,
    /// 前の間隔（無ければ動かしても前は変えない）
    pub before: Option<Gap>,
    /// 後の間隔（往路を戻る鏡は無し）
    pub after: Option<Gap>,
}

#[cfg(feature = "combination")]
enum Flow {
    /// 並びの終わりまで進んだ
    On,
    /// 往路を戻る鏡で戻り始めた（並びの中で通った分岐の無い BS の数）
    Back(usize),
}

impl Pick {
    /// 分岐を持つ BS
    pub fn is_branched(&self) -> bool {
        self.kind == ElemKind::Splitter && !self.ports.is_empty()
    }
}

#[cfg(feature = "combination")]
/// 経路の文字（T・R）。足りなければ BS の既定
fn next_letter(letters: &mut std::vec::IntoIter<char>, p: &Pick) -> char {
    letters
        .next()
        .unwrap_or(if p.bs().arm_r { 'R' } else { 'T' })
}

#[cfg(feature = "combination")]
fn walk(
    list: &Elems,
    prefix: &[usize],
    letters: &mut std::vec::IntoIter<char>,
    out: &mut Vec<Step>,
) -> Flow {
    let mut passed = 0;
    for (i, p) in list.iter().enumerate() {
        let mut loc = prefix.to_vec();
        loc.push(i);
        if p.kind == ElemKind::Splitter {
            let port = usize::from(next_letter(letters, p) == 'R');
            if !p.is_branched() {
                passed += 1;
                out.push(Step {
                    loc: loc.clone(),
                    port: Some(port),
                    before: None,
                    after: Some(Gap::Air(loc)),
                });
                continue;
            }
            out.push(Step {
                loc: loc.clone(),
                port: Some(port),
                before: None,
                after: Some(Gap::Lead(loc.clone(), port)),
            });
            let mut sub = loc.clone();
            sub.push(port);
            return match walk(&p.ports[port].picks, &sub, letters, out) {
                Flow::On => Flow::On,
                Flow::Back(n) => {
                    // 戻る途中で通る分岐の無い BS の文字（A へ戻るとする）
                    for _ in 0..n {
                        letters.next();
                    }
                    // B から戻る: 透過で A・反射で D。C から戻る: 透過で D・反射で A
                    let l = next_letter(letters, p);
                    if (port == 0) == (l == 'R') {
                        let start = out.len();
                        let mut d = loc.clone();
                        d.push(2);
                        walk(&p.ports[2].picks, &d, letters, out);
                        if let Some(s) = out.get_mut(start) {
                            s.before = Some(Gap::Lead(loc, 2));
                        }
                        Flow::On
                    } else {
                        Flow::Back(passed)
                    }
                }
            };
        }
        let back = p.kind == ElemKind::Mirror && p.mirror().back;
        if p.is_join() {
            // 合流の先（別の腕に置いた BS）は組合せの経路ではたどらない
            out.push(Step {
                loc,
                port: None,
                before: None,
                after: None,
            });
            return Flow::On;
        }
        out.push(Step {
            loc: loc.clone(),
            port: None,
            before: None,
            after: (!back).then_some(Gap::Air(loc)),
        });
        if back {
            return Flow::Back(passed);
        }
    }
    Flow::On
}

/// 経路に沿った要素（[`Combo::chain_view`]）。steps と elems は同じ長さ
pub struct ChainView<'a> {
    pub steps: Vec<Step>,
    pub elems: Vec<&'a Pick>,
}

#[cfg(feature = "combination")]
impl Combo {
    /// 場所の並び（場所の長さは偶数: 番号と口の組の並び）
    pub fn list_at(&self, prefix: &[usize]) -> Option<&Elems> {
        let mut l: &Elems = &self.picks;
        for c in prefix.chunks(2) {
            l = &l.get(c[0])?.ports.get(c[1])?.picks;
        }
        Some(l)
    }

    pub fn list_at_mut(&mut self, prefix: &[usize]) -> Option<&mut Elems> {
        let mut l: &mut Elems = &mut self.picks;
        for c in prefix.chunks(2) {
            l = &mut l.get_mut(c[0])?.ports.get_mut(c[1])?.picks;
        }
        Some(l)
    }

    pub fn get(&self, loc: &[usize]) -> Option<&Pick> {
        let (last, prefix) = loc.split_last()?;
        self.list_at(prefix)?.get(*last)
    }

    pub fn get_mut(&mut self, loc: &[usize]) -> Option<&mut Pick> {
        let (last, prefix) = loc.split_last()?;
        self.list_at_mut(prefix)?.get_mut(*last)
    }

    /// 全部の要素を [`Combo::all`] と同じ順に（場所を作らない。毎フレーム読む所で使う）
    pub fn each_pick<'a>(&'a self, f: &mut impl FnMut(&'a Pick)) {
        fn go<'a>(list: &'a Elems, f: &mut impl FnMut(&'a Pick)) {
            for p in list.iter() {
                f(p);
                if p.is_branched() {
                    for b in &p.ports {
                        go(&b.picks, f);
                    }
                }
            }
        }
        go(&self.picks, f);
    }

    /// 全部の要素の並び（最上位と BS の口の先。木を深さ優先で）
    pub fn each_list<'a>(&'a self, f: &mut impl FnMut(&'a Elems)) {
        fn go<'a>(list: &'a Elems, f: &mut impl FnMut(&'a Elems)) {
            f(list);
            for p in list.iter() {
                for b in &p.ports {
                    go(&b.picks, f);
                }
            }
        }
        go(&self.picks, f);
    }

    /// 全部の要素の並び（変える）
    pub fn each_list_mut(&mut self, f: &mut impl FnMut(&mut Elems)) {
        fn go(list: &mut Elems, f: &mut impl FnMut(&mut Elems)) {
            f(list);
            for p in list.iter_mut() {
                for b in p.ports.iter_mut() {
                    go(&mut b.picks, f);
                }
            }
        }
        go(&mut self.picks, f);
    }

    /// 全部の要素の場所（木を深さ優先で。BS の後に口 B・C・D の先）
    pub fn all(&self) -> Vec<Loc> {
        fn go(list: &Elems, prefix: &[usize], out: &mut Vec<Loc>) {
            for (i, p) in list.iter().enumerate() {
                let mut loc = prefix.to_vec();
                loc.push(i);
                out.push(loc.clone());
                if p.is_branched() {
                    for (k, b) in p.ports.iter().enumerate() {
                        let mut sub = loc.clone();
                        sub.push(k);
                        go(&b.picks, &sub, out);
                    }
                }
            }
        }
        let mut out = Vec::new();
        go(&self.picks, &[], &mut out);
        out
    }

    /// 今の経路（[`Combo::path`]）に沿った要素の並び。往路を戻る鏡で戻り、BS で口 D へ出れば D の先へ続く
    pub fn chain(&self) -> Vec<Step> {
        self.chain_on(self.path())
    }

    /// 経路 path（BS の経路の文字）に沿った要素の並び（[`Combo::chain`]）
    pub fn chain_on(&self, path: &str) -> Vec<Step> {
        let letters: Vec<char> = path
            .chars()
            .map(|c| c.to_ascii_uppercase())
            .filter(|c| matches!(c, 'T' | 'R'))
            .collect();
        let mut it = letters.into_iter();
        let mut out = Vec::new();
        walk(&self.picks, &[], &mut it, &mut out);
        for k in 0..out.len() {
            if out[k].before.is_some() {
                continue;
            }
            out[k].before = if k == 0 {
                self.lead_stop().then_some(Gap::Stop)
            } else {
                out[k - 1].after.clone()
            };
        }
        out
    }

    /// 経路に沿った要素の数
    pub fn len(&self) -> usize {
        self.chain().len()
    }

    pub fn is_empty(&self) -> bool {
        self.picks.is_empty()
    }

    /// 経路に沿った k 番目の要素
    pub fn el(&self, k: usize) -> Option<&Pick> {
        let c = self.chain();
        self.get(&c.get(k)?.loc)
    }

    pub fn el_mut(&mut self, k: usize) -> Option<&mut Pick> {
        let c = self.chain();
        let loc = c.get(k)?.loc.clone();
        self.get_mut(&loc)
    }

    /// 経路に沿った要素の借用のビュー（経路を 1 度だけ作り、要素を写さない）
    pub fn chain_view(&self) -> ChainView<'_> {
        let steps = self.chain();
        let picks = steps
            .iter()
            .map(|s| self.get(&s.loc).expect("経路の場所"))
            .collect();
        ChainView {
            steps,
            elems: picks,
        }
    }

    /// 間隔を変える。要素の後の空気は、状態を選んでいればその状態の値（無ければ作る）
    #[cfg(feature = "combination")]
    pub fn gap(&mut self, g: &Gap) -> Option<crate::combo::F64Mut<'_>> {
        use crate::combo::F64Mut;
        let st = self.active_state().map(str::to_string);
        match g {
            Gap::Stop => Some(F64Mut::Plain(self.stop_gap_mut())),
            Gap::Air(l) => self.air_mut_in(l, st.as_deref()),
            // 状態の値は id のある空気だけが持てる（書き出しで状態の set に書けるのは id のある空気）
            Gap::Lead(l, k) => self.lead_mut_in(l, *k, st.as_deref()),
        }
    }

    /// 間隔の今の値（状態の値。読むだけで状態の値を作らない）
    pub fn gap_val(&self, g: &Gap) -> Option<f64> {
        let st = self.active_state();
        match g {
            Gap::Stop => Some(self.stop_gap()),
            Gap::Air(l) => self.get(l).map(|_| self.air_at(l, st)),
            Gap::Lead(l, k) => {
                let base = self.lead_air(l, *k)?;
                Some(
                    st.and_then(|n| self.lead_state_air(l, *k, n))
                        .unwrap_or(base),
                )
            }
        }
    }

    /// 経路に沿った k 番目の要素の後の間隔の値
    pub fn gap_after_val(&self, k: usize) -> Option<f64> {
        let g = self.chain().get(k)?.after.clone()?;
        self.gap_val(&g)
    }

    /// 経路に沿った k 番目の要素の後の間隔
    #[cfg(feature = "combination")]
    pub fn gap_after(&mut self, k: usize) -> Option<crate::combo::F64Mut<'_>> {
        let g = self.chain().get(k)?.after.clone()?;
        self.gap(&g)
    }

    /// 像面までの空気（経路の最後の要素の後。最上位の往路を戻る鏡なら、戻った後の空気）
    #[cfg(feature = "combination")]
    pub fn image_gap(&mut self) -> Option<crate::combo::F64Mut<'_>> {
        let last = self.chain().pop()?;
        match last.after {
            Some(g) => self.gap(&g),
            None if last.loc.len() == 1 => {
                let st = self.active_state().map(str::to_string);
                self.air_mut_in(&last.loc, st.as_deref())
            }
            None => None,
        }
    }

    /// 要素のブロックの id（場所と組）。カタログの玉は型番（重なれば）、ほかは種類の頭と番号。
    /// 木の全部の要素で重ならない
    pub fn ids_all(&self) -> Vec<(Loc, String)> {
        let mut ids: Vec<(Loc, String)> = Vec::new();
        // 要素が持つ id（開いたプロジェクトの id）は先に取っておく。重なれば前の要素だけ
        let locs = self.all();
        let mut taken = std::collections::BTreeSet::new();
        let fixed: Vec<bool> = locs
            .iter()
            .map(|l| {
                let p = self.get(l).expect("all の場所");
                !p.id().is_empty() && taken.insert(p.id().to_string())
            })
            .collect();
        for (loc, fixed) in locs.into_iter().zip(fixed) {
            let p = self.get(&loc).expect("all の場所");
            if fixed {
                ids.push((loc, p.id().to_string()));
                continue;
            }
            let base = if p.kind == ElemKind::Catalog && !p.part_no().is_empty() {
                p.part_no().to_string()
            } else {
                p.kind.prefix().to_string()
            };
            let numbered = p.kind != ElemKind::Catalog;
            let mut k = 1;
            let mut id = if numbered {
                format!("{base}{k}")
            } else {
                base.clone()
            };
            while taken.contains(&id) {
                k += 1;
                id = if numbered {
                    format!("{base}{k}")
                } else {
                    format!("{base}#{k}")
                };
            }
            taken.insert(id.clone());
            ids.push((loc, id));
        }
        ids
    }

    /// id（[`Combo::ids_all`] の）の要素の場所。要素が持つ id は木を一度歩くだけで引く
    pub fn loc_of(&self, id: &str) -> Option<Loc> {
        if id.is_empty() {
            return None;
        }
        let all = self.all();
        if let Some(l) = all
            .iter()
            .find(|l| self.get(l).is_some_and(|p| p.id() == id))
        {
            return Some(l.clone());
        }
        self.ids_all()
            .into_iter()
            .find(|(_, x)| x == id)
            .map(|(l, _)| l)
    }

    /// 場所 l の要素の id（[`Combo::ids_all`] の）
    pub fn id_at(&self, l: &[usize]) -> Option<String> {
        self.ids_all()
            .into_iter()
            .find(|(x, _)| x == l)
            .map(|(_, id)| id)
    }

    /// id を持たない要素に [`Combo::ids_all`] の id を持たせる（文書の正のブロックの id は、利用者が変えるまで
    /// 変わらない。前に要素を足しても後の要素の id はずれない）
    /// 共有で持つ大きい欄（要素の並び・状態）が other と同じ中身なら、other と同じ中身を指す。組合せを作り直して
    /// 中身が同じだったとき、次からの比べで中を見ないため
    #[cfg(feature = "combination")]
    pub fn share_with(&mut self, other: &Combo) {
        self.picks.unify(&other.picks);
        self.states.unify(&other.states);
    }

    pub fn freeze_ids(&mut self) {
        // 付ける所が無ければ要素の並びに書きに行かない（共有の並びを写さない、[`crate::shared::Shared`]）
        let todo: Vec<_> = self
            .ids_all()
            .into_iter()
            .filter(|(loc, _)| self.get(loc).is_some_and(|p| p.id().is_empty()))
            .collect();
        for (loc, id) in todo {
            if let Some(p) = self.get_mut(&loc) {
                *p.id_mut() = id;
            }
        }
    }

    /// 要素のブロックの並び（分岐は BS のブロックの t・r・d に。面の上書き・操作は各ブロックに）。
    /// 木のブロックを blocks へ。群のブロックにした名前を返す
    pub fn blocks(&self, blocks: &mut Vec<Block>) -> std::collections::BTreeSet<String> {
        let ids = self.ids_all();
        let map: std::collections::BTreeMap<Loc, String> = ids.into_iter().collect();
        let id_of = |loc: &[usize]| map.get(loc).cloned().unwrap_or_default();
        let mut used = std::collections::BTreeSet::new();
        let cx = Cx { id_of: &id_of };
        go(&self.picks, &[], &cx, &mut used, blocks);
        used
    }

    /// 分岐のある BS の後の要素は、その BS の既定の口（透過なら B、反射なら C）の先の頭へ移す
    pub fn normalize(&mut self) {
        fn go(list: &mut Elems) {
            if let Some(i) = list.position(|p| p.is_branched()) {
                if i + 1 < list.len() {
                    list.pull_front(i);
                    let rest = list.split_off(i + 1);
                    let bs = list.split_lift(i);
                    list.extend(bs);
                    let bs = list.last_mut().expect("BS");
                    let port = usize::from(bs.bs().arm_r);
                    let b = &mut bs.ports[port].picks;
                    let tail = std::mem::take(&mut b.0);
                    b.0 = rest;
                    b.0.extend(tail);
                }
            }
            for p in list.iter_mut() {
                for b in p.ports.iter_mut() {
                    go(&mut b.picks);
                }
            }
        }
        // 並べ直す所が無ければ要素の並びに書きに行かない（共有の並びを写さない）
        fn needs(list: &Elems) -> bool {
            list.position(|p| p.is_branched())
                .is_some_and(|i| i + 1 < list.len())
                || list.iter().any(|p| p.ports.iter().any(|b| needs(&b.picks)))
        }
        if needs(&self.picks) {
            go(&mut self.picks);
        }
    }

    /// BS（場所）の分岐を作る・やめる。作るときは、並びの BS の後の要素を既定の口の先へ移す
    /// （BS の後の空気は口の先の最初の空気に）。やめるときは既定の口の先を BS の後へ戻し、ほかの口の先は捨てる
    pub fn set_branched(&mut self, loc: &[usize], on: bool) {
        let Some((&i, prefix)) = loc.split_last() else {
            return;
        };
        let Some(list) = self.list_at_mut(prefix) else {
            return;
        };
        let Some(bs) = list.get(i) else {
            return;
        };
        if bs.kind != ElemKind::Splitter || bs.is_branched() == on {
            return;
        }
        let port = usize::from(bs.bs().arm_r);
        if on {
            // BS とその後の要素は群から出す（分岐のある BS は並びの最後で、群に入れない）
            // 群の先頭の BS は群の前へ出す（後ろの要素は群のまま口の先へ移る）
            list.pull_front(i);
            let rest = list.split_off(i + 1);
            let me = list.split_lift(i);
            list.extend(me);
            let bs = list.last_mut().expect("BS");
            bs.ports = vec![Branch::default(); 3];
            bs.ports[port] = Branch {
                lead: std::mem::take(&mut bs.after),
                picks: Elems(rest),
            };
        } else {
            let bs = list.get_mut(i).expect("BS");
            let b = std::mem::take(&mut bs.ports).swap_remove(port);
            bs.after = b.lead;
            list.extend(b.picks.0);
        }
    }

    /// 経路に沿った at 番目の前に差し込む（at が数以上なら最後の要素の後）。間に入れるときは前の空気を
    /// 半分ずつ分ける。差し込んだ要素の、経路に沿った番号を返す
    pub fn insert_chain(&mut self, at: usize, p: Pick, air: f64) -> usize {
        self.insert_chain_with(at, p, air, true)
    }

    /// [`Combo::insert_chain`]。split が false なら前の空気を分けない
    pub fn insert_chain_with(&mut self, at: usize, mut p: Pick, air: f64, split: bool) -> usize {
        p.after = vec![Air::new(air)];
        let chain = self.chain();
        if chain.is_empty() {
            self.picks.push(p);
            return 0;
        }
        let mut at = at.min(chain.len());
        // 往路を戻る鏡の後ろには置けない（鏡の前、腕の中へ）
        if at == chain.len() && chain[at - 1].after.is_none() {
            at -= 1;
        }
        // 差し込む並びと位置、前の空気
        let (prefix, idx, before) = if at < chain.len() {
            let loc = &chain[at].loc;
            let (i, pre) = loc.split_last().expect("場所");
            (pre.to_vec(), *i, chain[at].before.clone())
        } else {
            let last = &chain[at - 1];
            match (
                self.get(&last.loc).is_some_and(Pick::is_branched),
                last.port,
            ) {
                // 分岐のある BS の後: 今の経路の口の先の頭
                (true, Some(port)) => {
                    let mut pre = last.loc.clone();
                    pre.push(port);
                    (pre, 0, last.after.clone())
                }
                _ => {
                    let (i, pre) = last.loc.split_last().expect("場所");
                    (pre.to_vec(), i + 1, None)
                }
            }
        };
        if let Some(g) = before.filter(|_| split) {
            if at > 0 || g != Gap::Stop {
                if let Some(mut v) = self.gap(&g) {
                    let half = *v / 2.0;
                    *v = half;
                    p.after[0].t = half;
                }
            }
        }
        if let Some(list) = self.list_at_mut(&prefix) {
            let idx = idx.min(list.len());
            list.insert(idx, p);
        }
        let mut loc = prefix;
        loc.push(idx);
        self.chain().iter().position(|s| s.loc == loc).unwrap_or(at)
    }

    /// 経路に沿った k 番目の要素を外す（分岐のある BS なら分岐ごと）
    /// 空になった群は群ごと外す（群を番号で指す行は付け替える）
    pub fn remove_chain(&mut self, k: usize) {
        let Some(s) = self.chain().get(k).cloned() else {
            return;
        };
        let (i, pre) = s.loc.split_last().expect("場所");
        self.keep_group_rows(|c| {
            if let Some(l) = c.list_at_mut(pre) {
                l.remove(*i);
            }
        });
    }

    /// 経路に沿った k 番目の要素を、同じ並びの中で前（-1）・後（+1）と入れ替える。入れ替えた先の、経路に
    /// 沿った番号を返す
    pub fn swap_chain(&mut self, k: usize, dir: i32) -> Option<usize> {
        let s = self.chain().get(k)?.clone();
        let (&i, pre) = s.loc.split_last()?;
        let l = self.list_at_mut(pre)?;
        let j = if dir < 0 { i.checked_sub(1)? } else { i + 1 };
        let branched = |k: usize| l.get(k).is_some_and(Pick::is_branched);
        if j >= l.len() || branched(i) || branched(j) {
            return None;
        }
        l.swap(i, j);
        let mut loc = pre.to_vec();
        loc.push(j);
        self.chain().iter().position(|x| x.loc == loc)
    }

    /// 経路に沿った k 番目の要素を同じ並びの中で前・後と入れ替えられるか
    pub fn can_swap(&self, k: usize, dir: i32) -> bool {
        let Some(s) = self.chain().get(k).cloned() else {
            return false;
        };
        let Some((&i, pre)) = s.loc.split_last() else {
            return false;
        };
        let Some(l) = self.list_at(pre) else {
            return false;
        };
        let j = if dir < 0 {
            match i.checked_sub(1) {
                Some(j) => j,
                None => return false,
            }
        } else {
            i + 1
        };
        let branched = |k: usize| l.get(k).is_some_and(Pick::is_branched);
        j < l.len() && !branched(i) && !branched(j)
    }

    /// 場所の分かりやすい名前（「BS1 の C の先」など）
    pub fn where_label(&self, loc: &[usize]) -> String {
        let ids = self.ids_all();
        let mut v = Vec::new();
        for i in (0..loc.len().saturating_sub(1)).step_by(2) {
            let bs = &loc[..=i];
            let id = ids
                .iter()
                .find(|x| x.0 == bs)
                .map(|x| x.1.clone())
                .unwrap_or_default();
            v.push(format!("{id}:{}", PORTS[loc[i + 1].min(2)]));
        }
        v.join(" › ")
    }
}

#[cfg(feature = "combination")]
impl Combo {
    /// 例: Twyman-Green 干渉計（examples の P16 と同じ並び。通し確認・テスト）。絞り → キューブ BS、
    /// 口 B の先に試験レンズと往路を戻る鏡、口 C の先に参照の鏡、口 D の先は像面まで 50 mm
    #[cfg(feature = "combination")]
    pub fn twyman_green() -> Combo {
        let mut c = Combo {
            name: "Twyman-Green".into(),
            ..Combo::default()
        };
        let mut bs = Pick::new(ElemKind::Splitter);
        bs.edit_bs(|b| b.size = 20.0);
        bs.ports = vec![Branch::default(); 3];
        bs.ports[0].lead = vec![Air::new(30.0)];
        bs.ports[0].picks = Elems::from(vec![
            {
                let mut l = Pick::new(ElemKind::Lens);
                l.set_custom(&crate::combo::CustomLens {
                    r1: 60.0,
                    r2: -60.0,
                    t: 5.0,
                    semi: 10.0,
                    ..Default::default()
                });
                l.set_air(40.0);
                l
            },
            {
                let mut m = Pick::new(ElemKind::Mirror);
                m.set_mirror_tilt([0.0; 2]);
                m.set_mirror(crate::combo::MirrorData {
                    back: true,
                    ..m.mirror()
                });
                m
            },
        ]);
        bs.ports[1].lead = vec![Air::new(75.0)];
        bs.ports[1].picks = Elems::from(vec![{
            let mut m = Pick::new(ElemKind::Mirror);
            m.set_mirror_tilt([0.0; 2]);
            m.set_mirror(crate::combo::MirrorData {
                back: true,
                ..m.mirror()
            });
            m
        }]);
        bs.ports[2].lead = vec![Air::new(50.0)];
        let mut stop = Pick::new(ElemKind::Stop);
        stop.set_semi(3.0);
        stop.set_air(20.0);
        c.picks.push(stop);
        c.picks.push(bs);
        c
    }
}

#[cfg(feature = "combination")]
impl Pick {
    /// 後の空気のブロック（状態の値を持つ空気は id を固めてある）
    fn air_blocks(&self) -> Vec<Block> {
        self.after.iter().map(Air::block).collect()
    }
}

#[cfg(feature = "combination")]
/// 木からブロックを作るときの共通の値
struct Cx<'a> {
    id_of: &'a dyn Fn(&[usize]) -> String,
}

/// 座標ブレークの面の上書きの項目の名前の頭（surface は要素の座標ブレークだけを数えた番号。プロジェクトの
/// surface_edits の coordbrk）
pub const CB_FIELD: &str = "cb:";

/// プロジェクトの surface_edits の 1 つ e を、要素の上書き（面、名前、値）に。名前は系の面の値の名前で、座標ブレークなら
/// 頭に [`CB_FIELD`]。半径（`semi`・`mech`）は数か "auto" のまま 1 つの名前
pub fn edit_items(e: &Value) -> Result<Vec<(usize, String, Value)>, String> {
    let (i, cb) = match (e["surface"].as_u64(), e["coordinate_break"].as_u64()) {
        (Some(i), None) => (i as usize, false),
        (None, Some(i)) => (i as usize, true),
        _ => return Err("surface_edits: surface or coordinate_break".into()),
    };
    let name = |k: &str| {
        if cb {
            format!("{CB_FIELD}{k}")
        } else {
            k.to_string()
        }
    };
    let set = e["set"].as_object().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for (k, v) in &set {
        if matches!(k.as_str(), "semi" | "mech") {
            out.push((
                i,
                name(k),
                if v.is_null() {
                    json!("auto")
                } else {
                    v.clone()
                },
            ));
            continue;
        }
        let one: serde_json::Map<String, Value> = [(k.clone(), v.clone())].into_iter().collect();
        for (f, x) in lensbench_project::surface_edit::set_to_fields(&one, cb, 1.0, 1.0)? {
            out.push((i, name(&f), x));
        }
    }
    Ok(out)
}

/// 面の上書き 1 つの `set`（面の鍵で書けない値は誤り）と、座標ブレークのか
pub(crate) fn edit_set(
    e: &crate::combo::SurfEdit,
) -> Result<(bool, serde_json::Map<String, Value>), String> {
    let (cb, k) = match e.field.strip_prefix(CB_FIELD) {
        Some(k) => (true, k),
        None => (false, e.field.as_str()),
    };
    let one: serde_json::Map<String, Value> =
        [(k.to_string(), e.value.clone())].into_iter().collect();
    lensbench_project::surface_edit::fields_to_set(&one, cb, 1.0, 1.0).map(|set| (cb, set))
}

/// 面の上書きをブロックの surface_edits の JSON に（1 項目ずつ。面の鍵で書けない値は書かない。書けない値は
/// [`Pick::write_face`] が編集のときに断る）
pub fn edits_json(edits: &[crate::combo::SurfEdit]) -> Value {
    Value::Array(
        edits
            .iter()
            .filter_map(|e| {
                let (cb, set) = edit_set(e).ok()?;
                if set.is_empty() {
                    return None;
                }
                Some(if cb {
                    json!({ "coordinate_break": e.surface, "set": set })
                } else {
                    json!({ "surface": e.surface, "set": set })
                })
            })
            .collect(),
    )
}

#[cfg(feature = "combination")]
/// 並び list のブロックを out へ（群は群のブロックに、入れ子も）。群の最後の要素の後の空気のうち、群の
/// [`GroupNode::tail_air`] 個は群の中で、ほかは群の後
fn go(
    list: &Elems,
    prefix: &[usize],
    cx: &Cx,
    used: &mut std::collections::BTreeSet<String>,
    out: &mut Vec<Block>,
) {
    let mut i = 0;
    emit(list, prefix, &mut i, cx, used, out);
}

#[cfg(feature = "combination")]
/// 並びのノードを out へ。i は並びの中の要素の番号（群をまたいで数える）。out の終わりにある、最後の要素の
/// 後の空気の数と、並びが終わった（分岐のある BS・合流の後は書かない）かを返す
fn emit(
    list: &Elems,
    prefix: &[usize],
    i: &mut usize,
    cx: &Cx,
    used: &mut std::collections::BTreeSet<String>,
    out: &mut Vec<Block>,
) -> (usize, bool) {
    let mut trailing = 0;
    for n in list.nodes() {
        match n {
            Node::Elem(p) => {
                let mut loc = prefix.to_vec();
                loc.push(*i);
                *i += 1;
                let id = (cx.id_of)(&loc);
                // 面の上書き・操作・絞りはブロックの値（面はこの要素の面）
                let mut b = p.out_block(&id);
                if p.is_branched() {
                    if let Block::Splitter { spec, .. } = &mut b {
                        for (k, port) in [&mut spec.ports.b, &mut spec.ports.c, &mut spec.ports.d]
                            .into_iter()
                            .enumerate()
                        {
                            let mut sub = loc.clone();
                            sub.push(k);
                            let mut v: Vec<Block> =
                                p.ports[k].lead.iter().map(Air::block).collect();
                            go(&p.ports[k].picks, &sub, cx, used, &mut v);
                            *port = v;
                        }
                    }
                }
                out.push(b);
                // 分岐のある BS・合流は並びの最後（後の空気は置かない）
                if p.is_branched() || p.is_join() {
                    return (0, true);
                }
                // 分岐の中の往路を戻る鏡の後は、BS へ戻る（後の空気は置かない）
                if p.kind == ElemKind::Mirror && p.mirror().back && !prefix.is_empty() {
                    trailing = 0;
                    continue;
                }
                let air = p.air_blocks();
                trailing = air.len();
                out.extend(air);
            }
            Node::Group(g) => {
                used.insert(g.name.clone());
                let mut inner = Vec::new();
                let (t, end) = emit(&g.items, prefix, i, cx, used, &mut inner);
                // 群の中に残す空気（群の最後の要素の後の空気の前から）、ほかは群の後
                let keep = g.tail_air.min(t);
                let tail = inner.split_off(inner.len() - (t - keep));
                out.push(group_block(g, inner));
                trailing = tail.len();
                out.extend(tail);
                if end {
                    return (0, true);
                }
            }
        }
    }
    (trailing, false)
}

#[cfg(feature = "combination")]
/// 群のブロック（中のブロック inner）
pub(crate) fn group_block(g: &GroupNode, inner: Vec<Block>) -> Block {
    Block::Group {
        id: g.name.clone(),
        name: g.label.clone(),
        role: serde_json::from_value(json!(g.role)).ok(),
        shift: g.shift,
        blocks: inner,
        place: g.place.clone(),
        faces: Default::default(),
    }
}
