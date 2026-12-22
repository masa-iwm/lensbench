//! 文書のパネルを区画（[`Area`]）ごとのドックに持つ。パネルの種類が入る区画は決まっていて（[`Kind::area`]）、
//! 区画の中ではタブ・分割を egui_dock に任せる。区画をまたいでパネルを動かすことはない。
//! 区画の大きさ・たたみはアプリの設定（[`lensbench_gui_base::frame::Frame`]）で、ここには持たない

use egui_dock::{DockState, NodeIndex, SurfaceIndex, TabPath};
use serde::{Deserialize, Serialize};

use crate::layout::{home_of, probe, redock, Home, Kind, Pane};
use lensbench_gui_base::frame::Area;

/// 区画ごとのドック（図・構造・表・設定・結果）
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Areas {
    pub structure: DockState<Pane>,
    pub figure: DockState<Pane>,
    pub table: DockState<Pane>,
    pub settings: DockState<Pane>,
    pub results: DockState<Pane>,
}

impl Default for Areas {
    fn default() -> Self {
        let e = || DockState::new(Vec::new());
        Areas {
            structure: e(),
            figure: e(),
            table: e(),
            settings: e(),
            results: e(),
        }
    }
}

impl Areas {
    pub(crate) fn dock(&self, a: Area) -> &DockState<Pane> {
        match a {
            Area::Structure => &self.structure,
            Area::Figure => &self.figure,
            Area::Table => &self.table,
            Area::Settings => &self.settings,
            Area::Results => &self.results,
        }
    }

    pub(crate) fn dock_mut(&mut self, a: Area) -> &mut DockState<Pane> {
        match a {
            Area::Structure => &mut self.structure,
            Area::Figure => &mut self.figure,
            Area::Table => &mut self.table,
            Area::Settings => &mut self.settings,
            Area::Results => &mut self.results,
        }
    }

    /// 区画のパネルを入れ替える（タブ 1 列）
    pub(crate) fn set(&mut self, a: Area, tabs: Vec<Pane>) {
        *self.dock_mut(a) = DockState::new(tabs);
    }

    /// 全部の区画のパネル（区画の順）
    pub(crate) fn tabs(&self) -> impl Iterator<Item = &Pane> {
        Area::ALL
            .into_iter()
            .flat_map(move |a| self.dock(a).iter_all_tabs().map(|(_, p)| p))
    }

    pub(crate) fn tabs_mut(&mut self) -> impl Iterator<Item = &mut Pane> {
        [
            &mut self.structure,
            &mut self.figure,
            &mut self.table,
            &mut self.settings,
            &mut self.results,
        ]
        .into_iter()
        .flat_map(|d| d.iter_all_tabs_mut().map(|(_, p)| p))
    }

    /// パネルのある区画と場所
    pub(crate) fn find(&self, id: u64) -> Option<(Area, TabPath)> {
        let probe = probe(id);
        Area::ALL
            .into_iter()
            .find_map(|a| self.dock(a).find_tab(&probe).map(|p| (a, p)))
    }

    /// パネルを区画の中で表に出して選ぶ。あった区画を返す
    pub(crate) fn focus(&mut self, id: u64) -> Option<Area> {
        let (a, path) = self.find(id)?;
        let d = self.dock_mut(a);
        // 見つけたばかりの所なので失敗しない
        let _ = d.set_active_tab(path);
        d.set_focused_node_and_surface(path.node_path());
        Some(a)
    }

    /// 区画で選んでいるパネル（フォーカスのある葉の表のタブ。無ければ区画の最初のパネル）
    pub(crate) fn shown(&self, a: Area) -> Option<&Pane> {
        let d = self.dock(a);
        d.focused_leaf()
            .and_then(|path| d.leaf(path).ok())
            .and_then(|leaf| leaf.tabs.get(leaf.active.0))
            .or_else(|| d.iter_all_tabs().next().map(|(_, p)| p))
    }

    /// パネルを取り出す。戻す先（[`Self::put_back`]）も返す
    pub(crate) fn take(&mut self, id: u64) -> Option<(Pane, Option<Home>)> {
        let (a, path) = self.find(id)?;
        let d = self.dock_mut(a);
        let home = home_of(d, path);
        d.remove_tab(path).map(|p| (p, home))
    }

    /// 取り出したパネルを、自分の区画の覚えた所（無ければ選んでいる所）に戻す
    pub(crate) fn put_back(&mut self, pane: Pane, home: Option<&Home>) {
        let d = self.dock_mut(pane.kind.area());
        redock(d, pane, home);
    }

    /// パネルを自分の区画に足す。区画のいちばん広い葉のタブに（フォーカスのある小さな所に入って潰れない）
    pub(crate) fn push(&mut self, pane: Pane) {
        let d = self.dock_mut(pane.kind.area());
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

    /// 自分の区画に無いパネル（手で書いた設定など）を自分の区画へ移す
    pub(crate) fn tidy(&mut self) {
        let mut stray = Vec::new();
        for a in Area::ALL {
            let d = self.dock(a);
            for (_, p) in d.iter_all_tabs() {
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
    pub(crate) fn retain(&mut self, keep: impl Fn(&Pane) -> bool) {
        for a in Area::ALL {
            self.dock_mut(a).retain_tabs(|p| keep(p));
        }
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
        assert_eq!(a.find(2).map(|x| x.0), Some(Area::Results));
        assert_eq!(a.find(3).map(|x| x.0), Some(Area::Table));
        let (p, home) = a.take(2).unwrap();
        assert!(a.find(2).is_none());
        a.put_back(p, home.as_ref());
        assert_eq!(a.find(2).map(|x| x.0), Some(Area::Results));
        // 手で書いた並び: カタログが結果の区画に
        a.dock_mut(Area::Results)
            .push_to_focused_leaf(pane(4, Kind::Catalog));
        a.tidy();
        assert_eq!(a.find(4).map(|x| x.0), Some(Area::Structure));
        assert_eq!(a.tabs().count(), 4);
        assert_eq!(a.single_of(&Kind::LensData), Some(3));
        assert_eq!(a.focus(3), Some(Area::Table));
        assert_eq!(a.shown(Area::Table).map(|p| p.id), Some(3));
    }
}
