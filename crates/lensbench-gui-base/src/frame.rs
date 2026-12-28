//! 画面の区画の枠: 役割の決まった区画（構造・図・表・設定・結果）の大きさとたたみ。GUI のツールキットに依らない
//! （egui を使わない）ので、枠の描き方が替わってもこのまま使える。
//!
//! - 区画の並びは固定: 左に構造、中央の上に図、中央の下に表、右に設定、右端に結果
//! - 大きさ（左右の区画は幅、表は高さ、論理ピクセル）は利用者がドラッグで決め、[`Frame`] がアプリの設定として覚える。
//!   決めていない区画は窓の大きさの割合（[`Area::default_frac`]）。ダブルクリックで既定に戻す（[`Frame::reset`]）
//! - 図のほかの区画は端の細い帯にたためる（[`Frame::fold`]）。たたんだ区画は勝手に開かない
//! - 窓が狭くて最小の大きさでも入らないときは、決めた大きさを変えずに、その場だけ縮める・帯にする（[`Frame::place`]）
//! - 小さい画面は窓の幅で 3 段（[`Tier`]）: 広ければ全部、中くらいなら結果は中央で図と切り替えるか半分ずつ
//!   （[`View`]）、狭ければ 1 区画ずつ。切り替えただけの区画をたたんだことにはしない
//! - どの区画も別の窓に出せる（[`Frame::detach`]）。出した区画は本体の枠で場所を取らず、図を出したら表が中央を埋める。
//!   別の窓の位置と大きさは、本体に戻した後も次に出すときのために覚える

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
            Area::Structure => n_("Tree"),
            Area::Figure => n_("Layout"),
            Area::Table => n_("Tables"),
            Area::Settings => n_("Properties"),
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

    /// 別の窓に初めて出すときの大きさ
    pub fn window_size(self) -> [f32; 2] {
        match self {
            Area::Structure => [420.0, 760.0],
            Area::Figure => [1100.0, 720.0],
            Area::Table => [1200.0, 420.0],
            Area::Settings => [460.0, 760.0],
            Area::Results => [720.0, 800.0],
        }
    }

    /// 決めていないときの大きさの下限（論理ピクセル）。表は、低い窓（1366×768 など）でも割合のままにせず、見出しと数行が
    /// 入る高さに
    fn default_min(self) -> f32 {
        match self {
            Area::Table => 236.0,
            _ => 0.0,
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

/// これ以上の幅の窓では全部の区画を並べる（論理ピクセル）
pub const WIDE_W: f32 = 1600.0;

/// これより狭い窓では 1 区画ずつ出す
pub const ONE_W: f32 = 1100.0;
/// これより狭ければ携帯の幅。Web 版だけが見る（デスクトップの窓は 640 までで、題の帯の役も持つ上の帯が入る）
pub const PHONE_W: f32 = 720.0;

/// 中くらいの幅で、これより狭ければ構造の区画をその場だけ帯にする
pub const STRUCTURE_W: f32 = 1280.0;

/// 窓の幅（論理ピクセル）で決まる並べ方の段
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tier {
    /// 全部の区画を並べる
    #[default]
    Wide,
    /// 結果は中央で図と切り替えるか半分ずつ（[`View`]）
    Mid,
    /// 1 区画ずつ
    One,
}

impl Tier {
    /// 幅 `w` の窓の段
    pub fn of(w: f32) -> Tier {
        if w >= WIDE_W {
            Tier::Wide
        } else if w >= ONE_W {
            Tier::Mid
        } else {
            Tier::One
        }
    }
}

/// 中くらいの幅（[`Tier::Mid`]）で中央に出すもの
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum View {
    /// 図だけ（結果は帯）
    Figure,
    /// 図と結果を半分ずつ
    #[default]
    Both,
    /// 結果だけ
    Results,
}

impl View {
    pub const ALL: [View; 3] = [View::Figure, View::Both, View::Results];

    /// 次の見せ方（図 → 半分 → 結果 → 図）
    pub fn next(self) -> View {
        match self {
            View::Figure => View::Both,
            View::Both => View::Results,
            View::Results => View::Figure,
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
    /// 中くらいの幅で中央に出すもの
    pub view: View,
    /// 中くらいの幅で図と結果を並べるとき、結果の取る割合。無ければ半分
    pub half: Option<f32>,
    /// ほかのワークスペースでの大きさとたたみ（場の鍵ごと。今の場の分は `size`・`folded`・`view`・`half`）
    pub kept: BTreeMap<String, Sizes>,
    /// 別の窓に出している区画
    pub away: BTreeSet<Area>,
    /// 別の窓の位置と大きさ（出したことのある区画。戻しても残す）
    pub windows: BTreeMap<Area, WinPlace>,
    /// パネルを 1 枚ずつ出した別の窓の位置と大きさ（パネルの種類ごと。次に同じ種類を出すときの既定）
    pub pane_windows: BTreeMap<String, WinPlace>,
}

/// 1 つのワークスペースでの区画の大きさとたたみ
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sizes {
    pub size: BTreeMap<Area, f32>,
    pub folded: BTreeSet<Area>,
    pub view: View,
    pub half: Option<f32>,
}

/// 別の窓の最小の大きさ
pub const WINDOW_MIN: [f32; 2] = [360.0, 240.0];

/// 別の窓の位置と大きさ（論理ピクセル）
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WinPlace {
    /// 画面上の左上。None は OS に任せる
    pub pos: Option<[f32; 2]>,
    pub size: [f32; 2],
}

impl WinPlace {
    /// 窓の題の帯（つかんで動かす所）が、つながっているモニタ（`[左, 上, 右, 下]`）のどれかに見えているか。モニタが
    /// 分からなければ見えているとみなす
    pub fn reachable(&self, screens: &[[f32; 4]]) -> bool {
        let Some([x, y]) = self.pos else {
            return true;
        };
        // つかめる幅と、題の帯の高さ（上は半分まで隠れてよい）
        let (grab, bar) = (80.0f32.min(self.size[0]), 24.0);
        screens.is_empty()
            || screens.iter().any(|s| {
                (x + self.size[0]).min(s[2]) - x.max(s[0]) >= grab
                    && y >= s[1] - bar / 2.0
                    && y + bar <= s[3]
            })
    }

    /// 窓を出す位置。つかめる所にあれば覚えた位置のまま。左上の角がどれかのモニタの上（縁から少し外まで）にあるのに
    /// つかめないとき（画面の端で離した窓）は、そのモニタの中へ寄せる。もう無いモニタの窓は、本体の左上 `main` の上に
    pub fn start(&self, screens: &[[f32; 4]], main: Option<[f32; 2]>) -> Option<[f32; 2]> {
        const NEAR: f32 = 40.0;
        let p = self.pos.filter(|_| !self.reachable(screens));
        let Some([x, y]) = p else { return self.pos };
        let on =
            |s: &&[f32; 4]| (s[0] - NEAR..s[2]).contains(&x) && (s[1] - NEAR..s[3]).contains(&y);
        if let Some(s) = screens.iter().find(on) {
            let put = |v: f32, k: usize| v.min(s[k + 2] - self.size[k]).max(s[k]);
            return Some([put(x, 0), put(y, 1)]);
        }
        main.map(|m| m.map(|v| v + 48.0)).or(self.pos)
    }
}

/// 1 つの区画の見え方
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shown {
    /// 開いている（幅か高さ）
    Open(f32),
    /// 帯。`auto` は窓が狭くてその場だけ帯にしたもの（利用者はたたんでいない）
    Strip { auto: bool },
    /// 本体の枠の縁では場所を取らない: 別の窓に出している・中央を埋めている（図を出したときの表、一時的に広げた
    /// 区画）・ほかの区画を広げている
    Away,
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
            Shown::Away => 0.0,
        }
    }
}

/// 窓の大きさに当てた区画の見え方（中央は残り）
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// どの段の並べ方か
    pub tier: Tier,
    /// 中央を埋める区画: ふつうは図、図を別の窓に出したら表、どちらも出したら無し。広げている区画・1 区画ずつの段で
    /// 選んでいる区画・中くらいの幅で結果だけを出しているなら結果
    pub center: Option<Area>,
    pub structure: Shown,
    pub table: Shown,
    pub settings: Shown,
    pub results: Shown,
}

impl Placed {
    /// 区画 a だけを枠いっぱいに出す（見出しのダブルクリックで一時的に広げたとき・1 区画ずつの段）
    pub fn only(tier: Tier, a: Option<Area>) -> Placed {
        Placed {
            tier,
            center: a,
            structure: Shown::Away,
            table: Shown::Away,
            settings: Shown::Away,
            results: Shown::Away,
        }
    }

    pub fn get(&self, a: Area) -> Shown {
        match a {
            Area::Structure => self.structure,
            Area::Table => self.table,
            Area::Settings => self.settings,
            Area::Results => self.results,
            Area::Figure if self.center == Some(Area::Figure) => Shown::Open(f32::INFINITY),
            Area::Figure => Shown::Away,
        }
    }

    /// 本体の枠の中で中身を描くか（開いた区画と中央）
    pub fn in_main(&self, a: Area) -> bool {
        self.center == Some(a) || self.get(a).is_open()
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
    /// ワークスペースを `from` から `to` に替える: 今の大きさとたたみを `from` に残し、`to` で前に使っていたものにする（初めて
    /// なら今のまま）
    pub fn switch(&mut self, from: &str, to: &str) {
        if from == to {
            return;
        }
        let now = Sizes {
            size: self.size.clone(),
            folded: self.folded.clone(),
            view: self.view,
            half: self.half,
        };
        self.kept.insert(from.to_string(), now);
        if let Some(s) = self.kept.remove(to) {
            self.size = s.size;
            self.folded = s.folded;
            self.view = s.view;
            self.half = s.half;
        }
    }

    /// 区画の大きさ（決めた値か、窓の大きさ `len`（左右の区画は幅、表は高さ）の割合）。最小より小さくしない
    pub fn wanted(&self, a: Area, len: f32) -> f32 {
        self.size
            .get(&a)
            .copied()
            .unwrap_or((a.default_frac() * len).max(a.default_min()))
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

    /// 今の場の区画の大きさを全部既定に
    pub fn reset_all(&mut self) {
        self.size.clear();
        self.half = None;
    }

    /// 中くらいの幅で実際に中央に出しているもの。たたんだ結果の区画は半分ずつにしても開かない
    pub fn mid_view(&self) -> View {
        match self.view {
            View::Both if self.is_folded(Area::Results) => View::Figure,
            v => v,
        }
    }

    /// 中くらいの幅で中央に出すものを選ぶ（結果を出すなら、たたんでいても開く）
    pub fn set_view(&mut self, v: View) {
        self.view = v;
        if v != View::Figure {
            self.fold(Area::Results, false);
        }
    }

    pub fn is_folded(&self, a: Area) -> bool {
        self.folded.contains(&a)
    }

    pub fn is_away(&self, a: Area) -> bool {
        self.away.contains(&a)
    }

    /// 別の窓に出す。初めてなら既定の大きさで、OS に置き場を任せる
    pub fn detach(&mut self, a: Area) {
        self.away.insert(a);
        self.windows.entry(a).or_insert(WinPlace {
            pos: None,
            size: a.window_size(),
        });
    }

    /// 本体に戻す（窓の位置と大きさは覚えたまま）
    pub fn attach(&mut self, a: Area) {
        self.away.remove(&a);
    }

    /// 別の窓の位置と大きさを覚える（窓を動かした・大きさを変えたとき）
    pub fn set_window(&mut self, a: Area, w: WinPlace) {
        if w.size.iter().all(|v| v.is_finite() && *v > 0.0) {
            self.windows.insert(a, w);
        }
    }

    /// 別の窓の位置と大きさ（覚えていなければ既定）
    pub fn window(&self, a: Area) -> WinPlace {
        self.windows.get(&a).copied().unwrap_or(WinPlace {
            pos: None,
            size: a.window_size(),
        })
    }

    /// パネルの種類 `key` の窓を次に出すときの位置と大きさ（覚えていなければ `size` で OS に任せる）
    pub fn pane_window(&self, key: &str, size: [f32; 2]) -> WinPlace {
        let new = WinPlace { pos: None, size };
        self.pane_windows.get(key).copied().unwrap_or(new)
    }

    /// 今たためるか: 図と、図を別の窓に出して中央を埋めている表はたたまない
    pub fn can_fold(&self, a: Area) -> bool {
        a.foldable() && !(a == Area::Table && self.is_away(Area::Figure))
    }

    /// たたむ（true）・開く（false）。今たためない区画（[`Frame::can_fold`]）はたたまない
    pub fn fold(&mut self, a: Area, on: bool) {
        if !a.foldable() || (on && !self.can_fold(a)) {
            return;
        }
        if on {
            self.folded.insert(a);
        } else {
            self.folded.remove(&a);
        }
    }

    /// 1 区画ずつの段（[`Tier::One`]）の見え方: 選んでいる区画 `one`。別の窓に出していれば、残っている最初の区画
    pub fn place_one(&self, one: Area) -> Placed {
        let main = [
            one,
            Area::Figure,
            Area::Table,
            Area::Settings,
            Area::Results,
        ];
        let a = main.into_iter().find(|&a| !self.is_away(a));
        Placed::only(Tier::One, a)
    }

    /// 幅 `window` の窓の、区画の枠に使える所（`w`×`h`）に区画を並べる。決めた大きさで入らなければ、結果・設定・構造の
    /// 順に最小まで縮め、それでも図の最小の幅が残らなければ構造・結果・設定の順にその場だけ帯にする。表は図の最小の
    /// 高さを残して縮め、入らなければ帯にする。覚えた大きさは変えない。別の窓に出した区画は場所を取らず、図を
    /// 出したら表（たたんであっても）が中央を埋める。
    ///
    /// 中くらいの幅（[`Tier::Mid`]）では、結果は左右の区画と表を並べた残りの中央に、[`View`] のとおり図と並べるか
    /// 切り替えて出す。1 区画ずつの幅の窓は [`Frame::place_one`]
    pub fn place(&self, window: f32, w: f32, h: f32) -> Placed {
        let mid = window < WIDE_W;
        let view = self.mid_view();
        let results_in = mid && !self.is_away(Area::Results);
        let alone = results_in && view == View::Results;
        let halves = results_in && view == View::Both;
        let center = [Area::Results, Area::Figure, Area::Table]
            .into_iter()
            .filter(|&a| a != Area::Results || alone)
            .find(|&a| !self.is_away(a));
        let open = |a: Area, len: f32| {
            if self.is_away(a) || center == Some(a) {
                Shown::Away
            } else if self.is_folded(a) {
                Shown::Strip { auto: false }
            } else {
                Shown::Open(self.wanted(a, len))
            }
        };
        let mut p = Placed {
            tier: if mid { Tier::Mid } else { Tier::Wide },
            center,
            structure: open(Area::Structure, w),
            table: open(Area::Table, h),
            settings: open(Area::Settings, w),
            results: open(Area::Results, w),
        };
        if mid && window < STRUCTURE_W && p.structure.is_open() {
            p.structure = Shown::Strip { auto: true };
        }
        // 中央に残す幅。半分ずつなら、左右を決めてから結果の幅を決める
        let mut keep = FIGURE_MIN_W;
        if halves {
            p.results = Shown::Away;
            keep += Area::Results.min();
        } else if results_in && p.results.is_open() {
            p.results = Shown::Strip { auto: true };
        }
        let sides = |p: &Placed| -> f32 {
            [Area::Structure, Area::Settings, Area::Results]
                .iter()
                .map(|&a| p.get(a).extent())
                .sum()
        };
        let mut over = sides(&p) + keep - w;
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
        if halves {
            let room = w - sides(&p);
            let v = self.half.unwrap_or(0.5) * room;
            let v = v.min(room - FIGURE_MIN_W).max(Area::Results.min());
            p.results = Shown::Open(v);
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
                    .map(|&b| match placed.get(b) {
                        // 半分ずつの結果は、残りに合わせて縮む
                        Shown::Open(_) if placed.tier == Tier::Mid && b == Area::Results => b.min(),
                        s => s.extent(),
                    })
                    .sum();
                (w - others - FIGURE_MIN_W).max(a.min())
            }
            Side::Center => f32::INFINITY,
        }
    }

    /// 境を引きずって大きさを `v` にする（上限は [`Frame::max_for`]）。中くらいの幅の結果は、図と分ける割合を決める
    pub fn drag(&mut self, a: Area, v: f32, placed: &Placed, w: f32, h: f32) {
        let v = v.clamp(a.min(), self.max_for(a, placed, w, h));
        if placed.tier == Tier::Mid && a == Area::Results {
            let room = w - placed.structure.extent() - placed.settings.extent();
            self.half = Some(v / room);
        } else {
            self.set(a, v);
        }
    }

    /// 境のダブルクリック: 今の並べ方での大きさを既定に
    pub fn undrag(&mut self, a: Area, tier: Tier) {
        if tier == Tier::Mid && a == Area::Results {
            self.half = None;
        } else {
            self.reset(a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 覚えた窓の題の帯がどのモニタにも無ければ、届かないとみなす（外したモニタに置いてあった窓）
    #[test]
    fn windows_on_a_missing_screen_are_unreachable() {
        let at = |x: f32, y: f32| WinPlace {
            pos: Some([x, y]),
            size: [700.0, 500.0],
        };
        let one = [[0.0, 0.0, 1920.0, 1080.0]];
        let two = [one[0], [1920.0, 0.0, 3840.0, 1080.0]];
        assert!(at(100.0, 100.0).reachable(&one));
        assert!(!at(2200.0, 100.0).reachable(&one));
        assert!(at(2200.0, 100.0).reachable(&two));
        // 端に 80 だけ残っていればつかめる。下・上に隠れた題はつかめない
        assert!(at(1840.0, 100.0).reachable(&one));
        assert!(!at(1850.0, 100.0).reachable(&one));
        assert!(!at(100.0, 1070.0).reachable(&one));
        assert!(at(100.0, -8.0).reachable(&one));
        assert!(!at(100.0, -20.0).reachable(&one));
        assert!(!at(100.0, -100.0).reachable(&one));
        assert!(at(9999.0, 0.0).reachable(&[]));
        // 端で離した窓は、その画面の中へ寄せる。無い画面の窓は本体の上
        let start = |x, y, s: &[[f32; 4]]| at(x, y).start(s, Some([7.0, 0.0]));
        assert_eq!(start(1865.0, 300.0, &one), Some([1220.0, 300.0]));
        assert_eq!(start(1865.0, 1063.0, &one), Some([1220.0, 580.0]));
        assert_eq!(start(300.0, -12.5, &one), Some([300.0, 0.0]));
        assert_eq!(start(3800.0, 300.0, &two), Some([3140.0, 300.0]));
        assert_eq!(start(2200.0, 100.0, &one), Some([55.0, 48.0]));
        assert_eq!(start(1700.0, 300.0, &one), Some([1700.0, 300.0]));
        let os = WinPlace {
            pos: None,
            size: [700.0, 500.0],
        };
        assert!(os.reachable(&one));
    }

    /// 4K・175 %（論理 約 2194×1234）では既定の割合で全部開く
    #[test]
    fn wide_screen_opens_every_area_at_the_default() {
        let f = Frame::default();
        let p = f.place(2194.0, 2194.0, 1150.0);
        assert_eq!(p.structure, Shown::Open(0.14 * 2194.0));
        assert_eq!(p.results, Shown::Open(0.26 * 2194.0));
        assert_eq!(p.table, Shown::Open(0.3 * 1150.0));
    }

    /// 狭い窓では結果・設定・構造の順に最小まで縮め、図の最小の幅を残す
    #[test]
    fn narrow_window_shrinks_results_first() {
        let mut f = Frame::default();
        f.set(Area::Results, 700.0);
        let p = f.place(1600.0, 1240.0, 700.0);
        let sum = p.structure.extent() + p.settings.extent() + p.results.extent();
        assert!(sum + FIGURE_MIN_W <= 1240.0 + 1e-3, "{p:?}");
        assert_eq!(p.structure, Shown::Open(200.0));
        // 覚えた大きさは変わらない
        assert_eq!(f.size[&Area::Results], 700.0);
    }

    /// 最小でも入らなければ、構造から順にその場だけ帯にする（たたんだことにはしない）
    #[test]
    fn too_narrow_folds_for_the_moment() {
        let f = Frame::default();
        let p = f.place(1600.0, 900.0, 600.0);
        assert_eq!(p.structure, Shown::Strip { auto: true });
        assert!(!f.is_folded(Area::Structure));
        let sum = p.structure.extent() + p.settings.extent() + p.results.extent();
        assert!(sum + FIGURE_MIN_W <= 900.0 + 1e-3, "{p:?}");
        // 低い窓では表を帯に
        assert_eq!(
            f.place(2000.0, 2000.0, 300.0).table,
            Shown::Strip { auto: true }
        );
    }

    /// 帯にして空いた幅は、縮めた区画に戻す（幅 1100、結果を 700 に決めた場合）
    #[test]
    fn folding_gives_the_room_back() {
        let mut f = Frame::default();
        f.set(Area::Results, 700.0);
        let p = f.place(1600.0, 1100.0, 900.0);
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
            f.place(2000.0, 2000.0, 1000.0).settings,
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

    /// 別の窓に出した区画は場所を取らない。図を出したら表が中央を埋め、戻しても窓の位置は覚えている
    #[test]
    fn detached_areas_leave_the_frame() {
        let mut f = Frame::default();
        f.detach(Area::Results);
        let p = f.place(2194.0, 2194.0, 1150.0);
        assert_eq!(p.results, Shown::Away);
        assert!(!p.in_main(Area::Results));
        assert_eq!(p.center, Some(Area::Figure));
        f.fold(Area::Table, true);
        f.fold(Area::Table, false);
        f.detach(Area::Figure);
        // 中央を埋めている表はたたまない
        assert!(!f.can_fold(Area::Table));
        f.fold(Area::Table, true);
        assert!(!f.is_folded(Area::Table));
        let p = f.place(2194.0, 2194.0, 1150.0);
        assert_eq!(p.center, Some(Area::Table));
        assert!(p.in_main(Area::Table) && !p.in_main(Area::Figure));
        f.detach(Area::Table);
        assert_eq!(f.place(2194.0, 2194.0, 1150.0).center, None);
        let at = WinPlace {
            pos: Some([3000.0, 40.0]),
            size: [800.0, 600.0],
        };
        f.set_window(Area::Results, at);
        f.attach(Area::Results);
        assert!(f.place(2194.0, 2194.0, 1150.0).results.is_open());
        f.detach(Area::Results);
        assert_eq!(f.window(Area::Results), at);
    }

    /// 段の境
    #[test]
    fn tiers_by_window_width() {
        let t = [2194.0, 1600.0, 1599.0, 1100.0, 1099.0, 400.0].map(Tier::of);
        use Tier::*;
        assert_eq!(t, [Wide, Wide, Mid, Mid, One, One]);
    }

    /// 中くらいの幅: 図と結果を半分ずつ・図だけ（結果はその場だけの帯）・結果だけ。1280 より狭ければ構造も帯。
    /// どの見せ方でも、たたんだことにはしない
    #[test]
    fn middle_width_swaps_figure_and_results() {
        let mut f = Frame::default();
        for (win, structure) in [
            (1599.0, false),
            (1280.0, false),
            (1279.0, true),
            (1100.0, true),
        ] {
            f.view = View::Both;
            let w = win - 60.0;
            let p = f.place(win, w, 640.0);
            assert_eq!(p.center, Some(Area::Figure));
            assert_eq!(
                p.structure == Shown::Strip { auto: true },
                structure,
                "{win}"
            );
            let room = w - p.structure.extent() - p.settings.extent();
            assert!((p.results.extent() - room / 2.0).abs() < 1e-3, "{p:?}");
            assert!(p.settings.is_open() && p.table.is_open(), "{p:?}");
            f.view = View::Figure;
            let p = f.place(win, w, 640.0);
            assert_eq!(p.results, Shown::Strip { auto: true });
            f.view = View::Results;
            let p = f.place(win, w, 640.0);
            assert_eq!(p.center, Some(Area::Results));
            assert!(!p.in_main(Area::Figure) && p.table.is_open());
        }
        assert!(f.folded.is_empty());
        // 広い窓では見せ方に依らず全部並ぶ
        let p = f.place(2194.0, 2134.0, 1150.0);
        assert!(p.in_main(Area::Figure) && p.results.is_open());
    }

    /// 広い窓でたたんだ結果は、中くらいの幅でも開かない。見せ方で結果を選べば開く
    #[test]
    fn folded_results_stay_folded_in_the_middle_width() {
        let mut f = Frame::default();
        f.fold(Area::Results, true);
        assert_eq!(f.mid_view(), View::Figure);
        let p = f.place(1366.0, 1306.0, 640.0);
        assert_eq!(p.results, Shown::Strip { auto: false });
        f.set_view(f.mid_view().next());
        assert_eq!(f.mid_view(), View::Both);
        assert!(f.place(1366.0, 1306.0, 640.0).results.is_open());
    }

    /// 中くらいの幅で図と結果の境を動かすと割合を覚え、広い窓の結果の幅は変えない
    #[test]
    fn dragging_between_figure_and_results_keeps_the_ratio() {
        let mut f = Frame::default();
        f.set(Area::Results, 700.0);
        let p = f.place(1500.0, 1440.0, 800.0);
        let v = p.results.extent();
        f.drag(Area::Results, v + 50.0, &p, 1440.0, 800.0);
        let q = f.place(1500.0, 1440.0, 800.0);
        assert!((q.results.extent() - v - 50.0).abs() < 1e-3, "{q:?}");
        assert_eq!(f.size[&Area::Results], 700.0);
        // 図の最小の幅は残す
        f.drag(Area::Results, 5000.0, &p, 1440.0, 800.0);
        let q = f.place(1500.0, 1440.0, 800.0);
        let sum = q.structure.extent() + q.settings.extent() + q.results.extent();
        assert!((1440.0 - sum - FIGURE_MIN_W).abs() < 1e-3, "{q:?}");
        f.undrag(Area::Results, Tier::Mid);
        assert_eq!(f.half, None);
        assert_eq!(f.size[&Area::Results], 700.0);
    }

    /// 1 区画ずつ: 選んだ区画だけ。別の窓に出していれば残りの最初の区画
    #[test]
    fn one_area_at_a_time() {
        let mut f = Frame::default();
        assert_eq!(f.place_one(Area::Table).center, Some(Area::Table));
        f.detach(Area::Table);
        let p = f.place_one(Area::Table);
        assert_eq!((p.tier, p.center), (Tier::One, Some(Area::Figure)));
        assert!(!p.in_main(Area::Results));
    }

    /// 場ごとに大きさとたたみを覚える。初めての場は今のまま始まる
    #[test]
    fn each_space_keeps_its_sizes() {
        let mut f = Frame::default();
        f.set(Area::Table, 300.0);
        f.switch("build", "design");
        assert_eq!(f.size[&Area::Table], 300.0);
        f.set(Area::Table, 420.0);
        f.fold(Area::Structure, true);
        f.switch("design", "build");
        assert_eq!(f.size[&Area::Table], 300.0);
        assert!(f.folded.is_empty());
        f.switch("build", "build");
        f.switch("build", "design");
        assert_eq!(f.size[&Area::Table], 420.0);
        assert!(f.is_folded(Area::Structure));
        assert_eq!(f.kept.len(), 1);
    }

    /// アプリの設定として書いて読み戻せる
    #[test]
    fn frame_roundtrips_as_json() {
        let mut f = Frame::default();
        f.set(Area::Structure, 280.0);
        f.fold(Area::Results, true);
        f.detach(Area::Settings);
        let s = serde_json::to_string(&f).unwrap();
        assert_eq!(serde_json::from_str::<Frame>(&s).unwrap(), f);
    }
}
