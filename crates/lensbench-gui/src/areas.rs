//! 文書のパネルを区画（[`Area`]）ごとに持つ。パネルの種類が入る区画は決まっていて（[`Kind::area`]）、図・構造・表・設定の
//! 区画の中ではタブ・分割を egui_dock に任せ、結果の区画は解析のカードの並び（[`crate::app`] の結果のボード）を持つ。区画をまたいでパネルを動かすことはない。
//! 区画の大きさ・たたみはアプリの設定（[`lensbench_gui_base::frame::Frame`]）で、ここには持たない

use egui_dock::{DockState, NodeIndex, SurfaceIndex, TabPath};
use serde::{Deserialize, Serialize};

use crate::layout::{home_of, probe, redock, Home, Kind, Pane};
use lensbench_gui_base::frame::Area;

/// 区画ごとのドック（図・構造・表・設定）と、結果のボードのカード（解析のパネル、並びの順）
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Areas {
    pub structure: DockState<Pane>,
    pub figure: DockState<Pane>,
    pub table: DockState<Pane>,
    pub settings: DockState<Pane>,
    pub cards: Vec<Pane>,
    /// 最後に表に出した（足した・選んだ）カード
    #[serde(skip)]
    pub card: Option<u64>,
}

/// パネルのある所
#[derive(Clone, Copy)]
enum At {
    Dock(Area, TabPath),
    Card(usize),
}

impl At {
    fn area(self) -> Area {
        match self {
            At::Dock(a, _) => a,
            At::Card(_) => Area::Results,
        }
    }
}

impl Default for Areas {
    fn default() -> Self {
        let e = || DockState::new(Vec::new());
        Areas {
            structure: e(),
            figure: e(),
            table: e(),
            settings: e(),
            cards: Vec::new(),
            card: None,
        }
    }
}

impl Areas {
    /// 区画のドック（結果の区画はカードの格子なので無い）
    pub(crate) fn dock(&self, a: Area) -> Option<&DockState<Pane>> {
        match a {
            Area::Structure => Some(&self.structure),
            Area::Figure => Some(&self.figure),
            Area::Table => Some(&self.table),
            Area::Settings => Some(&self.settings),
            Area::Results => None,
        }
    }

    pub(crate) fn dock_mut(&mut self, a: Area) -> Option<&mut DockState<Pane>> {
        match a {
            Area::Structure => Some(&mut self.structure),
            Area::Figure => Some(&mut self.figure),
            Area::Table => Some(&mut self.table),
            Area::Settings => Some(&mut self.settings),
            Area::Results => None,
        }
    }

    /// 区画のパネルを入れ替える（ドックはタブ 1 列）
    pub(crate) fn set(&mut self, a: Area, tabs: Vec<Pane>) {
        match self.dock_mut(a) {
            Some(d) => *d = DockState::new(tabs),
            None => self.cards = tabs,
        }
    }

    /// 区画のパネル
    pub(crate) fn panes(&self, a: Area) -> impl Iterator<Item = &Pane> {
        let cards = match a {
            Area::Results => &self.cards[..],
            _ => &[],
        };
        self.dock(a)
            .into_iter()
            .flat_map(|d| d.iter_all_tabs().map(|(_, p)| p))
            .chain(cards)
    }

    /// 全部の区画のパネル（区画の順）
    pub(crate) fn tabs(&self) -> impl Iterator<Item = &Pane> {
        Area::ALL.into_iter().flat_map(move |a| self.panes(a))
    }

    pub(crate) fn tabs_mut(&mut self) -> impl Iterator<Item = &mut Pane> {
        [
            &mut self.structure,
            &mut self.figure,
            &mut self.table,
            &mut self.settings,
        ]
        .into_iter()
        .flat_map(|d| d.iter_all_tabs_mut().map(|(_, p)| p))
        .chain(&mut self.cards)
    }

    fn find(&self, id: u64) -> Option<At> {
        let probe = probe(id);
        Area::ALL
            .into_iter()
            .find_map(|a| Some(At::Dock(a, self.dock(a)?.find_tab(&probe)?)))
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
            At::Dock(a, path) => {
                let d = self.dock_mut(a)?;
                // 見つけたばかりの所なので失敗しない
                let _ = d.set_active_tab(path);
                d.set_focused_node_and_surface(path.node_path());
            }
            At::Card(_) => self.card = Some(id),
        }
        Some(at.area())
    }

    /// 区画で選んでいるパネル（フォーカスのある葉の表のタブ・最後に表に出したカード。無ければ区画の最初のパネル）
    pub(crate) fn shown(&self, a: Area) -> Option<&Pane> {
        let cur = match self.dock(a) {
            Some(d) => d
                .focused_leaf()
                .and_then(|path| d.leaf(path).ok())
                .and_then(|leaf| leaf.tabs.get(leaf.active.0)),
            None => self.cards.iter().find(|p| Some(p.id) == self.card),
        };
        cur.or_else(|| self.panes(a).next())
    }

    /// パネルを取り出す。戻す先（[`Self::put_back`]）も返す
    pub(crate) fn take(&mut self, id: u64) -> Option<(Pane, Option<Home>)> {
        match self.find(id)? {
            At::Dock(a, path) => {
                let d = self.dock_mut(a)?;
                let home = home_of(d, path);
                d.remove_tab(path).map(|p| (p, home))
            }
            At::Card(index) => Some((self.cards.remove(index), Some(Home::Card { index }))),
        }
    }

    /// 取り出したパネルを、自分の区画の覚えた所（無ければ選んでいる所・ボードの最後）に戻す
    pub(crate) fn put_back(&mut self, pane: Pane, home: Option<&Home>) {
        match self.dock_mut(pane.kind.area()) {
            Some(d) => redock(d, pane, home),
            None => {
                let at = match home {
                    Some(Home::Card { index }) => (*index).min(self.cards.len()),
                    _ => self.cards.len(),
                };
                self.cards.insert(at, pane);
            }
        }
    }

    /// パネルを自分の区画に足す。解析はボードの最後のカードに、ほかは区画のいちばん広い葉のタブに（フォーカスのある
    /// 小さな所に入って潰れない）
    pub(crate) fn push(&mut self, pane: Pane) {
        let Some(d) = self.dock_mut(pane.kind.area()) else {
            self.cards.push(pane);
            return;
        };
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
            d.set_focused_node_and_surface(egui_dock::NodePath {
                surface: SurfaceIndex::main(),
                node: n,
            });
        }
        d.push_to_focused_leaf(pane);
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
            if let Some(d) = self.dock_mut(a) {
                d.retain_tabs(|p| keep(p));
            }
        }
        self.cards.retain(|p| keep(p));
    }

    /// 1 枚だけ置く種類のパネルがあればその id
    pub(crate) fn single_of(&self, k: &Kind) -> Option<u64> {
        let same = |x: &Kind| std::mem::discriminant(x) == std::mem::discriminant(k);
        self.tabs().find(|p| same(&p.kind)).map(|p| p.id)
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
        assert_eq!(a.focus(3), Some(Area::Results));
        assert_eq!(a.shown(Area::Results).map(|p| p.id), Some(3));
    }
}
