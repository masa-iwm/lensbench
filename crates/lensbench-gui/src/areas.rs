//! 文書のパネルを区画（[`Area`]）ごとに持つ。パネルの種類が入る区画は決まっていて（[`Kind::area`]）、構造・図・設定の
//! 区画は決まったパネル 1 枚、表の区画はタブと分割（egui_dock）、結果の区画は解析のカードの並び（[`crate::app`] の
//! 結果のボード）を持つ。区画をまたいでパネルを動かすことはない。
//! 区画の大きさ・たたみはアプリの設定（[`lensbench_gui_base::frame::Frame`]）で、ここには持たない

use std::collections::BTreeMap;

use egui_dock::{DockState, Node, NodeIndex, NodePath, Split, SurfaceIndex, TabIndex, TabPath};
use serde::{Deserialize, Serialize};

use crate::layout::{home_of, probe, redock, Home, Kind, Pane};
use lensbench_docedit::board::Space;
use lensbench_gui_base::frame::Area;

/// 決まったパネル 1 枚の区画（構造・図・設定。別の窓に出している間は None）、表のドック、結果のボードのカード（解析の
/// パネル、並びの順）
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Areas {
    pub structure: Option<Pane>,
    pub figure: Option<Pane>,
    pub table: DockState<Pane>,
    pub settings: Option<Pane>,
    pub cards: Vec<Pane>,
    /// `cards` を出しているワークスペース
    pub space: Space,
    /// ほかの場のカード（開いたことのある場。計算も描きもしない）
    pub parked: BTreeMap<Space, Vec<Pane>>,
    /// 最後に表に出した（足した・選んだ）カード
    #[serde(skip)]
    pub card: Option<u64>,
}

/// パネルのある所
#[derive(Clone, Copy)]
enum At {
    Fixed(Area),
    Table(TabPath),
    Card(usize),
}

impl At {
    fn area(self) -> Area {
        match self {
            At::Fixed(a) => a,
            At::Table(_) => Area::Table,
            At::Card(_) => Area::Results,
        }
    }
}

impl Default for Areas {
    fn default() -> Self {
        Areas {
            structure: None,
            figure: None,
            table: DockState::new(Vec::new()),
            settings: None,
            cards: Vec::new(),
            space: Space::default(),
            parked: BTreeMap::new(),
            card: None,
        }
    }
}

impl Areas {
    /// 決まったパネル 1 枚の区画の中身（表・結果の区画は None）
    pub(crate) fn fixed(&self, a: Area) -> Option<&Pane> {
        match a {
            Area::Structure => self.structure.as_ref(),
            Area::Figure => self.figure.as_ref(),
            Area::Settings => self.settings.as_ref(),
            Area::Table | Area::Results => None,
        }
    }

    pub(crate) fn fixed_mut(&mut self, a: Area) -> Option<&mut Option<Pane>> {
        match a {
            Area::Structure => Some(&mut self.structure),
            Area::Figure => Some(&mut self.figure),
            Area::Settings => Some(&mut self.settings),
            Area::Table | Area::Results => None,
        }
    }

    /// 区画のパネル
    pub(crate) fn panes(&self, a: Area) -> impl Iterator<Item = &Pane> {
        let cards = match a {
            Area::Results => &self.cards[..],
            _ => &[],
        };
        let table = (a == Area::Table).then_some(&self.table);
        self.fixed(a)
            .into_iter()
            .chain(
                table
                    .into_iter()
                    .flat_map(|d| d.iter_all_tabs().map(|(_, p)| p)),
            )
            .chain(cards)
    }

    /// 全部の区画のパネル（区画の順）
    pub(crate) fn tabs(&self) -> impl Iterator<Item = &Pane> {
        Area::ALL.into_iter().flat_map(move |a| self.panes(a))
    }

    pub(crate) fn tabs_mut(&mut self) -> impl Iterator<Item = &mut Pane> {
        (self.structure.iter_mut())
            .chain(&mut self.figure)
            .chain(self.table.iter_all_tabs_mut().map(|(_, p)| p))
            .chain(&mut self.settings)
            .chain(&mut self.cards)
    }

    /// ワークスペースを `to` に替える: 今のカードをしまい、`to` のカードを出す。`to` を初めて開くなら false（カードは空）
    pub(crate) fn switch(&mut self, to: Space) -> bool {
        let now = std::mem::take(&mut self.cards);
        self.parked.insert(self.space, now);
        self.space = to;
        self.card = None;
        match self.parked.remove(&to) {
            Some(c) => {
                self.cards = c;
                true
            }
            None => false,
        }
    }

    fn find(&self, id: u64) -> Option<At> {
        Area::ALL
            .into_iter()
            .find(|&a| self.fixed(a).is_some_and(|p| p.id == id))
            .map(At::Fixed)
            .or_else(|| self.table.find_tab(&probe(id)).map(At::Table))
            .or_else(|| self.cards.iter().position(|p| p.id == id).map(At::Card))
    }

    /// パネルのある区画
    #[cfg(test)]
    pub(crate) fn area_of(&self, id: u64) -> Option<Area> {
        self.find(id).map(At::area)
    }

    /// パネルを区画の中で表に出して選ぶ。あった区画を返す
    pub(crate) fn focus(&mut self, id: u64) -> Option<Area> {
        let at = self.find(id)?;
        match at {
            At::Fixed(_) => {}
            At::Table(path) => {
                // 見つけたばかりの所なので失敗しない
                let _ = self.table.set_active_tab(path);
                self.table.set_focused_node_and_surface(path.node_path());
            }
            At::Card(_) => self.card = Some(id),
        }
        Some(at.area())
    }

    /// 区画で選んでいるパネル（フォーカスのある葉の表のタブ・最後に表に出したカード。無ければ区画の最初のパネル）
    pub(crate) fn shown(&self, a: Area) -> Option<&Pane> {
        let cur = match a {
            Area::Table => (self.table.focused_leaf())
                .and_then(|path| self.table.leaf(path).ok())
                .and_then(|leaf| leaf.tabs.get(leaf.active.0)),
            Area::Results => self.cards.iter().find(|p| Some(p.id) == self.card),
            _ => None,
        };
        cur.or_else(|| self.panes(a).next())
    }

    /// パネルを取り出す。戻す先（[`Self::put_back`]）も返す
    pub(crate) fn take(&mut self, id: u64) -> Option<(Pane, Option<Home>)> {
        match self.find(id)? {
            At::Fixed(a) => self.fixed_mut(a)?.take().map(|p| (p, None)),
            At::Table(path) => {
                let home = home_of(&self.table, path);
                self.table.remove_tab(path).map(|p| (p, home))
            }
            At::Card(k) => {
                let after = self.cards[..k].iter().map(|p| p.id).collect();
                let space = self.space;
                Some((self.cards.remove(k), Some(Home::Card { after, space })))
            }
        }
    }

    /// 取り出したパネルを、自分の区画の覚えた所（無ければ選んでいる所・ボードの最後）に戻す
    pub(crate) fn put_back(&mut self, pane: Pane, home: Option<&Home>) {
        match pane.kind.area() {
            Area::Table => redock(&mut self.table, pane, home),
            Area::Results => match home {
                // 取り出した場のボードへ（今の場でなければ、しまってあるカードの並びに）
                Some(Home::Card { after, space }) => {
                    let cards = match *space == self.space {
                        true => &mut self.cards,
                        false => self.parked.entry(*space).or_default(),
                    };
                    let before = cards.iter().rposition(|p| after.contains(&p.id));
                    cards.insert(before.map_or(0, |k| k + 1), pane);
                }
                _ => self.cards.push(pane),
            },
            _ => self.push(pane),
        }
    }

    /// パネルを自分の区画に足す。解析はボードの最後のカードに、表は区画のいちばん広い葉のタブに（フォーカスのある
    /// 小さな所に入って潰れない）、ほかは区画のただ 1 枚に
    pub(crate) fn push(&mut self, pane: Pane) {
        let a = pane.kind.area();
        if let Some(slot) = self.fixed_mut(a) {
            *slot = Some(pane);
            return;
        }
        if a == Area::Results {
            self.cards.push(pane);
            return;
        }
        let d = &mut self.table;
        let big = d
            .main_surface()
            .iter()
            .enumerate()
            .filter(|(_, n)| n.is_leaf())
            .filter_map(|(i, n)| n.rect().map(|r| (i, r.area())))
            .filter(|(_, a)| a.is_finite() && *a > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| NodeIndex(i));
        if let Some(n) = big {
            d.set_focused_node_and_surface(NodePath {
                surface: SurfaceIndex::main(),
                node: n,
            });
        }
        d.push_to_focused_leaf(pane);
    }

    /// 表の区画を割っているか（フロートの窓は数えない）
    pub(crate) fn table_split(&self) -> bool {
        self.table.main_surface().iter().any(|n| n.is_parent())
    }

    /// 表の区画を 2 つに割る（`side` は左右、でなければ上下）: 選んでいるタブを残し、隣のタブを向こう側に出す。
    /// 並びの順は保つ（隣が前のタブなら左・上に）。タブが 1 枚なら何もしない
    pub(crate) fn split_table(&mut self, side: bool) {
        let root = NodePath {
            surface: SurfaceIndex::main(),
            node: NodeIndex::root(),
        };
        let Some((n, active)) = (self.table.leaf(root).ok()).map(|l| (l.tabs.len(), l.active.0))
        else {
            return;
        };
        if n < 2 {
            return;
        }
        let (k, before) = if active + 1 < n {
            (active + 1, false)
        } else {
            (active - 1, true)
        };
        let Some(p) = self.table.remove_tab((root, TabIndex(k)).into()) else {
            return;
        };
        let to = match (side, before) {
            (true, false) => Split::Right,
            (true, true) => Split::Left,
            (false, false) => Split::Below,
            (false, true) => Split::Above,
        };
        let [stay, _] = self.table.split(root, to, 0.5, Node::leaf(p));
        self.table.set_focused_node_and_surface(NodePath {
            surface: SurfaceIndex::main(),
            node: stay,
        });
    }

    /// 割った表の区画を 1 つのタブの並びに戻す（選んでいるタブはそのまま。フロートの窓も入れる）
    pub(crate) fn join_table(&mut self) {
        let cur = self.shown(Area::Table).map(|p| p.id);
        let tabs: Vec<Pane> = self.panes(Area::Table).cloned().collect();
        let t = self.table.translations.clone();
        self.table = DockState::new(tabs).with_translations(t);
        if let Some(id) = cur {
            self.focus(id);
        }
    }

    /// カード id を、カード to の前（after なら後ろ）へ動かす
    pub(crate) fn move_card(&mut self, id: u64, to: u64, after: bool) {
        let at = |v: &[Pane], id: u64| v.iter().position(|p| p.id == id);
        let (Some(i), Some(_)) = (at(&self.cards, id), at(&self.cards, to)) else {
            return;
        };
        if id == to {
            return;
        }
        let p = self.cards.remove(i);
        let k = at(&self.cards, to).unwrap_or(self.cards.len());
        self.cards.insert(k + usize::from(after), p);
    }

    /// 自分の区画に無いパネル（手で書いた設定など）を自分の区画へ移す
    pub(crate) fn tidy(&mut self) {
        let mut stray = Vec::new();
        for a in Area::ALL {
            for p in self.panes(a) {
                if p.kind.area() != a {
                    stray.push(p.id);
                }
            }
        }
        for id in stray {
            if let Some((p, _)) = self.take(id) {
                self.push(p);
            }
        }
    }

    /// 1 枚のパネルだけの並び（Web 版の別の窓・試験）
    #[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
    pub(crate) fn one(pane: Pane) -> Areas {
        let mut a = Areas::default();
        a.push(pane);
        a
    }

    /// `keep` が true のパネルだけ残す（試験）
    #[cfg(test)]
    pub(crate) fn retain(&mut self, keep: impl Fn(&Pane) -> bool) {
        for a in Area::ALL {
            if let Some(slot) = self.fixed_mut(a) {
                *slot = slot.take().filter(|p| keep(p));
            }
        }
        self.table.retain_tabs(|p| keep(p));
        self.cards.retain(|p| keep(p));
    }

    /// 1 枚だけ置く種類のパネルがあればその id
    pub(crate) fn single_of(&self, k: &Kind) -> Option<u64> {
        self.tabs().find(|p| k.same(&p.kind)).map(|p| p.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::AnaCfg;

    fn pane(id: u64, kind: Kind) -> Pane {
        Pane { id, kind }
    }

    /// 足したパネルは種類の区画に入り、取り出して戻すと同じ区画に戻る。よその区画のパネルは tidy で移る
    #[test]
    fn panes_live_in_their_own_area() {
        let mut a = Areas::default();
        a.push(pane(1, Kind::Layout));
        a.push(pane(2, Kind::Analysis(AnaCfg::new("spot"))));
        a.push(pane(3, Kind::LensData));
        assert_eq!(a.area_of(2), Some(Area::Results));
        assert_eq!(a.area_of(3), Some(Area::Table));
        let (p, home) = a.take(2).unwrap();
        assert!(a.area_of(2).is_none());
        a.put_back(p, home.as_ref());
        assert_eq!(a.area_of(2), Some(Area::Results));
        // 手で書いた並び: カタログが結果の区画に
        a.cards.push(pane(4, Kind::Catalog));
        a.tidy();
        assert_eq!(a.area_of(4), Some(Area::Structure));
        assert_eq!(a.tabs().count(), 4);
        assert_eq!(a.single_of(&Kind::LensData), Some(3));
        assert_eq!(a.focus(3), Some(Area::Table));
        assert_eq!(a.shown(Area::Table).map(|p| p.id), Some(3));
    }

    /// 表の区画を割ると選んだタブと隣のタブが並び、順は変わらない。戻すと 1 つの並びになり、選んだタブはそのまま
    #[test]
    fn the_table_area_splits_and_joins() {
        let mut a = Areas::default();
        a.push(pane(1, Kind::LensData));
        a.split_table(true);
        assert!(!a.table_split(), "one tab does not split");
        a.push(pane(2, Kind::MultiConfig));
        a.push(pane(3, Kind::Glasses));
        let leaves = |a: &Areas| -> Vec<Vec<u64>> {
            (a.table.main_surface().iter())
                .filter_map(|n| n.tabs().map(|t| t.iter().map(|p| p.id).collect()))
                .collect()
        };
        for (cur, want) in [
            (1, vec![vec![1, 3], vec![2]]),
            (2, vec![vec![3], vec![1, 2]]),
        ] {
            a.focus(cur);
            a.split_table(cur == 1);
            assert!(a.table_split());
            assert_eq!(leaves(&a), want);
            assert_eq!(a.shown(Area::Table).map(|p| p.id), Some(cur));
            // 割り方は保存して読み戻せる（区画の大きさと違い、文書の並びと一緒に覚える）
            let s = ron::to_string(&a).unwrap();
            assert_eq!(leaves(&ron::from_str::<Areas>(&s).unwrap()), want);
            a.join_table();
            assert!(!a.table_split());
            assert_eq!(a.shown(Area::Table).map(|p| p.id), Some(cur));
        }
        assert_eq!(leaves(&a), [[3, 1, 2]]);
    }

    /// カードの並べ替えと、別の窓に出したカードを元の位置へ戻す
    #[test]
    fn cards_move_and_return_to_their_place() {
        let mut a = Areas::default();
        for id in 1..=4 {
            a.push(pane(id, Kind::Analysis(AnaCfg::new("spot"))));
        }
        let ids = |a: &Areas| a.cards.iter().map(|p| p.id).collect::<Vec<_>>();
        a.move_card(1, 3, true);
        assert_eq!(ids(&a), [2, 3, 1, 4]);
        a.move_card(4, 2, false);
        assert_eq!(ids(&a), [4, 2, 3, 1]);
        a.move_card(4, 4, true);
        a.move_card(9, 2, true);
        assert_eq!(ids(&a), [4, 2, 3, 1]);
        let (p, home) = a.take(2).unwrap();
        a.put_back(p, home.as_ref());
        assert_eq!(ids(&a), [4, 2, 3, 1]);
        // 別の場にいる間に戻しても、取り出した場の元の位置に
        let (p, home) = a.take(2).unwrap();
        a.switch(Space::Design);
        a.put_back(p, home.as_ref());
        assert!(a.cards.is_empty());
        a.switch(Space::Build);
        assert_eq!(ids(&a), [4, 2, 3, 1]);
        assert_eq!(a.focus(3), Some(Area::Results));
        assert_eq!(a.shown(Area::Results).map(|p| p.id), Some(3));
    }
}
