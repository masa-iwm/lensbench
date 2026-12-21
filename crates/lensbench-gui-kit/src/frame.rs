//! 画面の区画の枠: 役割の決まった区画（構造・図・表・設定・結果）の大きさとたたみ。GUI のツールキットに依らない
//! （egui を使わない）ので、枠の描き方が替わってもこのまま使える。
//!
//! - 区画の並びは固定: 左に構造、中央の上に図、中央の下に表、右に設定、右端に結果
//! - 大きさ（左右の区画は幅、表は高さ、論理ピクセル）は利用者がドラッグで決め、[`Frame`] がアプリの設定として覚える。
//!   決めていない区画は窓の大きさの割合（[`Area::default_frac`]）。ダブルクリックで既定に戻す（[`Frame::reset`]）
//! - 図のほかの区画は端の細い帯にたためる（[`Frame::fold`]）。たたんだ区画は勝手に開かない
//! - 窓が狭くて最小の大きさでも入らないときは、決めた大きさを変えずに、その場だけ縮める・帯にする（[`Frame::place`]）

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::i18n::n_;

/// たたんだ区画の帯の太さ（論理ピクセル）
pub const STRIP: f32 = 24.0;

/// 図の区画に残す最小の幅
pub const FIGURE_MIN_W: f32 = 360.0;

/// 図の区画に残す最小の高さ
pub const FIGURE_MIN_H: f32 = 200.0;

/// 区画
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Area {
    /// 左: 構造（部品の検索、要素の木）
    Structure,
    /// 中央の上: 光学系の図（たたまない）
    Figure,
    /// 中央の下: 表（レンズデータ・状態の表など）
    Table,
    /// 右: 選んだ物の設定（選ばなければシステムの設定）
    Settings,
    /// 右端: 結果（解析）
    Results,
}

/// 区画の置き場
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Bottom,
    Center,
}

impl Area {
    pub const ALL: [Area; 5] = [
        Area::Structure,
        Area::Figure,
        Area::Table,
        Area::Settings,
        Area::Results,
    ];

    /// 名前（tr の鍵）
    pub fn name(self) -> &'static str {
        match self {
            Area::Structure => n_("Structure"),
            Area::Figure => n_("Figure"),
            Area::Table => n_("Tables"),
            Area::Settings => n_("Settings"),
            Area::Results => n_("Results"),
        }
    }

    pub fn side(self) -> Side {
        match self {
            Area::Structure => Side::Left,
            Area::Figure => Side::Center,
            Area::Table => Side::Bottom,
            Area::Settings | Area::Results => Side::Right,
        }
    }

    /// たためるか（図のほか）
    pub fn foldable(self) -> bool {
        self != Area::Figure
    }

    /// 既定の大きさ（窓の幅か高さに対する割合）
    pub fn default_frac(self) -> f32 {
        match self {
            Area::Structure => 0.14,
            Area::Settings => 0.17,
            Area::Results => 0.26,
            Area::Table => 0.3,
            Area::Figure => 1.0,
        }
    }

    /// 最小の大きさ（論理ピクセル。結果のカードは 320 より細くしない）
    pub fn min(self) -> f32 {
        match self {
            Area::Structure => 200.0,
            Area::Settings => 260.0,
            Area::Results => 320.0,
            Area::Table => 180.0,
            Area::Figure => FIGURE_MIN_W,
        }
    }
}

/// 左右の区画を縮める順（先に縮める）と、それでも入らないときに帯にする順
const SHRINK: [Area; 3] = [Area::Results, Area::Settings, Area::Structure];
const AUTO_FOLD: [Area; 3] = [Area::Structure, Area::Results, Area::Settings];

/// 区画の大きさとたたみ（アプリの設定として覚える）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Frame {
    /// 利用者が決めた大きさ（論理ピクセル）。無い区画は既定
    pub size: BTreeMap<Area, f32>,
    /// たたんだ区画
    pub folded: BTreeSet<Area>,
}

/// 1 つの区画の見え方
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shown {
    /// 開いている（幅か高さ）
    Open(f32),
    /// 帯。`auto` は窓が狭くてその場だけ帯にしたもの（利用者はたたんでいない）
    Strip { auto: bool },
}

impl Shown {
    pub fn is_open(self) -> bool {
        matches!(self, Shown::Open(_))
    }

    /// 枠の中で取る大きさ
    pub fn extent(self) -> f32 {
        match self {
            Shown::Open(v) => v,
            Shown::Strip { .. } => STRIP,
        }
    }
}

/// 窓の大きさに当てた区画の見え方（図は残り）
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub structure: Shown,
    pub table: Shown,
    pub settings: Shown,
    pub results: Shown,
}

impl Placed {
    pub fn get(&self, a: Area) -> Shown {
        match a {
            Area::Structure => self.structure,
            Area::Table => self.table,
            Area::Settings => self.settings,
            Area::Results => self.results,
            Area::Figure => Shown::Open(f32::INFINITY),
        }
    }

    fn get_mut(&mut self, a: Area) -> &mut Shown {
        match a {
            Area::Structure => &mut self.structure,
            Area::Table => &mut self.table,
            Area::Settings => &mut self.settings,
            Area::Results => &mut self.results,
            Area::Figure => unreachable!("the figure takes the rest"),
        }
    }
}

impl Frame {
    /// 区画の大きさ（決めた値か、窓の大きさ `len`（左右の区画は幅、表は高さ）の割合）。最小より小さくしない
    pub fn wanted(&self, a: Area, len: f32) -> f32 {
        self.size
            .get(&a)
            .copied()
            .unwrap_or(a.default_frac() * len)
            .max(a.min())
    }

    /// 大きさを決める（ドラッグ）。最小より小さくしない
    pub fn set(&mut self, a: Area, v: f32) {
        if a.foldable() && v.is_finite() {
            self.size.insert(a, v.max(a.min()));
        }
    }

    /// 既定の大きさに戻す（ダブルクリック）
    pub fn reset(&mut self, a: Area) {
        self.size.remove(&a);
    }

    pub fn is_folded(&self, a: Area) -> bool {
        self.folded.contains(&a)
    }

    /// たたむ（true）・開く（false）。図はたたまない
    pub fn fold(&mut self, a: Area, on: bool) {
        if !a.foldable() {
            return;
        }
        if on {
            self.folded.insert(a);
        } else {
            self.folded.remove(&a);
        }
    }

    /// 窓の大きさ（`w`×`h`、区画の枠に使える所）に区画を当てる。決めた大きさで入らなければ、結果・設定・構造の順に
    /// 最小まで縮め、それでも図の最小の幅が残らなければ構造・結果・設定の順にその場だけ帯にする。表は図の最小の
    /// 高さを残して縮め、入らなければ帯にする。覚えた大きさは変えない
    pub fn place(&self, w: f32, h: f32) -> Placed {
        let open = |a: Area, len: f32| {
            if self.is_folded(a) {
                Shown::Strip { auto: false }
            } else {
                Shown::Open(self.wanted(a, len))
            }
        };
        let mut p = Placed {
            structure: open(Area::Structure, w),
            table: open(Area::Table, h),
            settings: open(Area::Settings, w),
            results: open(Area::Results, w),
        };
        let sides = |p: &Placed| -> f32 {
            [Area::Structure, Area::Settings, Area::Results]
                .iter()
                .map(|&a| p.get(a).extent())
                .sum()
        };
        let mut over = sides(&p) + FIGURE_MIN_W - w;
        for a in SHRINK {
            if over <= 0.0 {
                break;
            }
            if let Shown::Open(v) = p.get(a) {
                let cut = over.min(v - a.min()).max(0.0);
                *p.get_mut(a) = Shown::Open(v - cut);
                over -= cut;
            }
        }
        for a in AUTO_FOLD {
            if over <= 0.0 {
                break;
            }
            if let Shown::Open(v) = p.get(a) {
                *p.get_mut(a) = Shown::Strip { auto: true };
                over -= v - STRIP;
            }
        }
        // 帯にして空いた分は、縮めた区画に戻す（後に縮めた方から）
        for a in SHRINK.into_iter().rev() {
            if over >= 0.0 {
                break;
            }
            if let Shown::Open(v) = p.get(a) {
                let add = (-over).min(self.wanted(a, w) - v).max(0.0);
                *p.get_mut(a) = Shown::Open(v + add);
                over += add;
            }
        }
        if let Shown::Open(v) = p.table {
            let room = h - FIGURE_MIN_H;
            p.table = if room >= Area::Table.min() {
                Shown::Open(v.min(room))
            } else {
                Shown::Strip { auto: true }
            };
        }
        p
    }

    /// ドラッグで決められる大きさの上限（ほかの区画の今の見え方と図の最小を残す）
    pub fn max_for(&self, a: Area, placed: &Placed, w: f32, h: f32) -> f32 {
        match a.side() {
            Side::Bottom => (h - FIGURE_MIN_H).max(a.min()),
            Side::Left | Side::Right => {
                let others: f32 = [Area::Structure, Area::Settings, Area::Results]
                    .iter()
                    .filter(|&&b| b != a)
                    .map(|&b| placed.get(b).extent())
                    .sum();
                (w - others - FIGURE_MIN_W).max(a.min())
            }
            Side::Center => f32::INFINITY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 4K・175 %（論理 約 2194×1234）では既定の割合で全部開く
    #[test]
    fn wide_screen_opens_every_area_at_the_default() {
        let f = Frame::default();
        let p = f.place(2194.0, 1150.0);
        assert_eq!(p.structure, Shown::Open(0.14 * 2194.0));
        assert_eq!(p.results, Shown::Open(0.26 * 2194.0));
        assert_eq!(p.table, Shown::Open(0.3 * 1150.0));
    }

    /// 狭い窓では結果・設定・構造の順に最小まで縮め、図の最小の幅を残す
    #[test]
    fn narrow_window_shrinks_results_first() {
        let mut f = Frame::default();
        f.set(Area::Results, 700.0);
        let p = f.place(1366.0, 700.0);
        let sum = p.structure.extent() + p.settings.extent() + p.results.extent();
        assert!(sum + FIGURE_MIN_W <= 1366.0 + 1e-3, "{p:?}");
        assert_eq!(p.structure, Shown::Open(200.0));
        // 覚えた大きさは変わらない
        assert_eq!(f.size[&Area::Results], 700.0);
    }

    /// 最小でも入らなければ、構造から順にその場だけ帯にする（たたんだことにはしない）
    #[test]
    fn too_narrow_folds_for_the_moment() {
        let f = Frame::default();
        let p = f.place(900.0, 600.0);
        assert_eq!(p.structure, Shown::Strip { auto: true });
        assert!(!f.is_folded(Area::Structure));
        let sum = p.structure.extent() + p.settings.extent() + p.results.extent();
        assert!(sum + FIGURE_MIN_W <= 900.0 + 1e-3, "{p:?}");
        // 低い窓では表を帯に
        assert_eq!(f.place(2000.0, 300.0).table, Shown::Strip { auto: true });
    }

    /// 帯にして空いた幅は、縮めた区画に戻す（幅 1100、結果を 700 に決めた場合）
    #[test]
    fn folding_gives_the_room_back() {
        let mut f = Frame::default();
        f.set(Area::Results, 700.0);
        let p = f.place(1100.0, 900.0);
        assert_eq!(p.structure, Shown::Strip { auto: true });
        let sum = p.structure.extent() + p.settings.extent() + p.results.extent();
        assert!((sum + FIGURE_MIN_W - 1100.0).abs() < 1e-3, "{p:?}");
    }

    /// たたむ・開く・既定に戻す・最小。図はたたまない
    #[test]
    fn fold_set_and_reset() {
        let mut f = Frame::default();
        f.fold(Area::Settings, true);
        f.fold(Area::Figure, true);
        assert_eq!(
            f.place(2000.0, 1000.0).settings,
            Shown::Strip { auto: false }
        );
        assert!(!f.is_folded(Area::Figure));
        f.set(Area::Table, 10.0);
        assert_eq!(f.size[&Area::Table], Area::Table.min());
        f.reset(Area::Table);
        assert!(f.size.is_empty());
        f.fold(Area::Settings, false);
        assert!(f.folded.is_empty());
    }

    /// アプリの設定として書いて読み戻せる
    #[test]
    fn frame_roundtrips_as_json() {
        let mut f = Frame::default();
        f.set(Area::Structure, 280.0);
        f.fold(Area::Results, true);
        let s = serde_json::to_string(&f).unwrap();
        assert_eq!(serde_json::from_str::<Frame>(&s).unwrap(), f);
    }
}
