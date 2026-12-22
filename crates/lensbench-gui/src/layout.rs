//! パネルと並び（レイアウト）。パネルは種類ごとに役割の決まった区画（[`Area`]、[`crate::areas`]）に入り、区画の
//! 中では egui_dock でタブ・分割でき（解析は結果のボードのカード）、別の OS の窓（別モニター）にも出せる。初期の並びをいくつか用意する。
//!
//! 保存するのはパネルの種類と設定（解析の種類・視野・波長など）だけで、計算結果は保存しない。

use std::collections::BTreeMap;

use egui_dock::{DockState, NodeIndex};

pub(crate) use crate::areas::Areas;
pub(crate) use lensbench_gui_base::frame::{Area, WinPlace};
use serde::{Deserialize, Serialize};

use lensbench_docedit::runs::{RunKind, RunTable};
use lensbench_gui_base::analyses;
use lensbench_gui_base::i18n::{n_, tr, trf};

pub(crate) use lensbench_docedit::conditions::Conds;

/// 解析の一覧（同梱の [`analyses::ANALYSES`] と拡張の解析 [`crate::ext`]）: (cmd, 表示名（日本語）, 視野・波長を選べるか)
pub(crate) fn analyses() -> Vec<(&'static str, &'static str, bool)> {
    let mut v = analyses::ANALYSES.to_vec();
    v.extend(
        crate::ext::list()
            .iter()
            .map(|a| (a.cmd, a.label, a.select)),
    );
    v
}

/// 名前のパネルの種類（解析でないパネルの英語の名前 [`Tool::name`]（大文字小文字を問わない）か、解析のサブコマンドの名前。
/// 拡張の解析も）。serve の `gui_open` の `panel`
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn panel_kind(name: &str) -> Option<Kind> {
    if let Some(t) = TOOLS.iter().find(|t| t.name.eq_ignore_ascii_case(name)) {
        return Some(t.kind.clone());
    }
    find_analysis(name).map(|_| Kind::Analysis(AnaCfg::new(name)))
}

/// cmd の解析（同梱、無ければ拡張）。一覧を作らずに引く（タブの名前などで毎フレーム呼ぶ）
fn find_analysis(cmd: &str) -> Option<(&'static str, &'static str, bool)> {
    analyses::find(cmd).or_else(|| crate::ext::get(cmd).map(|a| (a.cmd, a.label, a.select)))
}

/// 解析の表示名（今の言語）
pub(crate) fn analysis_label(cmd: &str) -> String {
    find_analysis(cmd)
        .map(|a| tr(a.1).to_string())
        .unwrap_or_else(|| cmd.to_string())
}

pub(crate) fn takes_sel(cmd: &str) -> bool {
    find_analysis(cmd).is_some_and(|a| a.2)
}

/// 解析の結果の見せ方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(crate) enum View {
    /// 図（figures::has_figure の解析）。図の無い解析は表
    #[default]
    Figure,
    Table,
    Json,
}

/// 解析パネルの設定
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct AnaCfg {
    pub cmd: String,
    /// 留めた視野・波長（None は条件の帯に従う、[`lensbench_docedit::conditions::effective`]）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<Conds>,
    /// 追加の引数（JSON のオブジェクト。欄の値より後に当てる、上級者向け）
    pub extra: String,
    /// 引数の欄の値（名前 → 文字列。空の欄は持たない）
    pub args: BTreeMap<String, String>,
    /// 設定のオブジェクトの欄の値（拡張の解析の [`crate::ext::ObjectArg`]。入れ子を「.」でつないだ名前）
    pub sensor: BTreeMap<String, String>,
    /// 引数の欄を開いているか（別の窓・狭い画面で 1 枚で出しているとき。ボードのカードの設定は右の設定に出す）
    pub args_open: bool,
    pub view: View,
    /// 系の値が変わったら計算し直す
    pub live: bool,
    /// 図の見せ方（干渉縞・対数・選んだ視野・拡大など。大きいので箱に）
    pub fig: Box<crate::figures::FigState>,
    /// ボードの格子での大きさ
    pub size: lensbench_docedit::board::CardSize,
}

impl Default for AnaCfg {
    fn default() -> Self {
        AnaCfg {
            cmd: "spot".into(),
            pin: None,
            extra: String::new(),
            args: BTreeMap::new(),
            sensor: BTreeMap::new(),
            args_open: false,
            view: View::Figure,
            live: true,
            fig: Default::default(),
            size: Default::default(),
        }
    }
}

impl AnaCfg {
    pub(crate) fn new(cmd: &str) -> AnaCfg {
        AnaCfg {
            cmd: cmd.into(),
            ..Default::default()
        }
    }
}

/// 解析のパネルの設定を JSON の引数（serve の `analyze` と同じ名前）で置き換える: 欄のある引数は欄に、視野・波長は選びに、
/// 残り（欄の無い引数・入れ子の値）は追加の引数の JSON に。serve の `gui_open` の `params`
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn set_params(cfg: &mut AnaCfg, m: &serde_json::Map<String, serde_json::Value>) {
    use serde_json::Value;
    let specs = crate::argform::analysis_specs(&cfg.cmd);
    let sel = takes_sel(&cfg.cmd);
    cfg.args.clear();
    cfg.sensor.clear();
    cfg.pin = None;
    let mut extra = serde_json::Map::new();
    for (k, v) in m {
        let n = |v: &Value| v.as_u64().map(|x| x as usize);
        // 視野・波長を与えたら留める（与えなければ帯に従う）
        match (k.as_str(), v) {
            ("field", v) if sel && n(v).is_some() => {
                cfg.pin.get_or_insert_with(Conds::default).field = n(v).unwrap_or(0)
            }
            ("wave", v) if sel && n(v).is_some() => {
                cfg.pin.get_or_insert_with(Conds::default).wave = n(v).unwrap_or(0)
            }
            (_, Value::Object(_)) => {
                extra.insert(k.clone(), v.clone());
            }
            (_, Value::Array(a)) if a.iter().any(|x| x.is_array() || x.is_object()) => {
                extra.insert(k.clone(), v.clone());
            }
            _ if specs.iter().any(|s| s.name == *k) => {
                cfg.args
                    .insert(k.clone(), lensbench_gui_base::argform::value_text(v));
            }
            _ => {
                extra.insert(k.clone(), v.clone());
            }
        }
    }
    cfg.extra = if extra.is_empty() {
        String::new()
    } else {
        Value::Object(extra).to_string()
    };
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Kind {
    /// 右の設定: 選んだ物（面・要素・寸法）の欄。何も選ばなければ系の要約とシステムの設定
    Settings,
    /// カタログの部品（レンズ・機構部品・カメラ・光源）
    Catalog,
    /// 組合せのレイアウト図と要素の操作
    Layout,
    Analysis(AnaCfg),
    /// 面の表（Lens Data 風）
    LensData,
    /// マルチコンフィグの表（Multi-Configuration Editor 風）
    MultiConfig,
    /// 実行の進みと結果のカード（種類ごとに 1 枚。回すと足され、その種類の実行が履歴に無くなると外れる）
    Run(RunKind),
    /// 実行の設定の表（変数・メリット関数・公差。今の種類の分を出す）
    RunTable(RunTable),
    /// 名前や設定で使う物の定義（コーティング・実測表のファイル・ガラス置換のテンプレート）
    Definitions,
    /// レポートと Excel のブックの並び
    ReportOrder,
    /// 文書の誤りと注意の一覧
    Notices,
    /// ガラスの一覧とガラスマップ
    Glasses,
}

impl Kind {
    /// 1 枚だけ置くパネル（解析のほかは全部）。足す操作は、あれば表に出す
    pub(crate) fn single(&self) -> bool {
        !matches!(self, Kind::Analysis(_))
    }

    /// 同じパネルか（1 枚だけ置くパネルを探す。実行のカードは種類ごと、実行の表は表ごとに 1 枚。解析は設定を問わない）
    pub(crate) fn same(&self, o: &Kind) -> bool {
        match (self, o) {
            (Kind::Run(a), Kind::Run(b)) => a == b,
            (Kind::RunTable(a), Kind::RunTable(b)) => a == b,
            _ => std::mem::discriminant(self) == std::mem::discriminant(o),
        }
    }

    /// 入る区画（区画の役割は固定）
    pub(crate) fn area(&self) -> Area {
        match self {
            Kind::Catalog => Area::Structure,
            Kind::Layout => Area::Figure,
            Kind::Settings => Area::Settings,
            Kind::Analysis(_) | Kind::Run(_) => Area::Results,
            Kind::LensData
            | Kind::MultiConfig
            | Kind::RunTable(_)
            | Kind::Definitions
            | Kind::ReportOrder
            | Kind::Notices
            | Kind::Glasses => Area::Table,
        }
    }

    /// 解析でないパネルの定義（解析は None）
    pub(crate) fn tool(&self) -> Option<&'static Tool> {
        TOOLS.iter().find(|t| t.kind == *self)
    }
}

/// 解析でないパネル（1 枚だけ）の定義。メニュー・パレット・タブの名前はここから作る
pub(crate) struct Tool {
    pub kind: Kind,
    /// 名前（tr の鍵）
    pub title: &'static str,
    /// パレットで引く英語の語（パネルを出す）
    pub keywords: &'static str,
    /// パレットで引く英語の名前（開いているパネルへ移る）
    pub name: &'static str,
}

/// 解析でないパネルの一覧（メニューの順）
pub(crate) const TOOLS: &[Tool] = &[
    Tool {
        kind: Kind::Settings,
        title: n_("Settings"),
        keywords: "settings system aperture field wavelength aiming inspector properties",
        name: "settings",
    },
    Tool {
        kind: Kind::Catalog,
        title: n_("Parts"),
        keywords: "parts catalog lens mechanics camera source",
        name: "catalog",
    },
    Tool {
        kind: Kind::Layout,
        title: n_("Layout"),
        keywords: "layout combo",
        name: "layout",
    },
    Tool {
        kind: Kind::LensData,
        title: n_("Lens Data"),
        keywords: "lens data surfaces table",
        name: "lens data",
    },
    Tool {
        kind: Kind::MultiConfig,
        title: n_("States"),
        keywords: "multi configuration editor mce multi-config",
        name: "multi configuration",
    },
    Tool {
        kind: Kind::RunTable(RunTable::Variables),
        title: n_("Variables"),
        keywords: "variables compensators optimize parameters",
        name: "variables",
    },
    Tool {
        kind: Kind::RunTable(RunTable::Merit),
        title: n_("Merit function"),
        keywords: "merit function editor terms operands mfe",
        name: "merit function",
    },
    Tool {
        kind: Kind::RunTable(RunTable::Tolerances),
        title: n_("Tolerances"),
        keywords: "tolerances editor tde lens group surface",
        name: "tolerances",
    },
    Tool {
        kind: Kind::Run(RunKind::Optimize),
        title: n_("Optimize"),
        keywords: "optimize optimization merit function dls",
        name: "optimize",
    },
    Tool {
        kind: Kind::Run(RunKind::Swap),
        title: n_("Lens swap"),
        keywords: "swap search catalog lens replace",
        name: "swap",
    },
    Tool {
        kind: Kind::Run(RunKind::Tolerance),
        title: n_("Tolerance"),
        keywords: "tolerance monte carlo sensitivity",
        name: "tolerance",
    },
    Tool {
        kind: Kind::Run(RunKind::Zoom),
        title: n_("Zoom curves"),
        keywords: "zoom cam track states focal length",
        name: "zoom",
    },
    Tool {
        kind: Kind::Run(RunKind::Thermal),
        title: n_("Thermal states"),
        keywords: "thermal temperature pressure make configurations zmx",
        name: "thermal",
    },
    Tool {
        kind: Kind::Run(RunKind::Nsc),
        title: n_("Non-sequential trace"),
        keywords: "non-sequential nsc stray light ghost irradiance detector",
        name: "non-sequential",
    },
    Tool {
        kind: Kind::Run(RunKind::Pst),
        title: n_("Stray light PST"),
        keywords: "stray light pst point source transmittance",
        name: "stray light",
    },
    Tool {
        kind: Kind::Run(RunKind::Ghost),
        title: n_("Ghosts"),
        keywords: "ghost double reflection bounce",
        name: "ghosts",
    },
    Tool {
        kind: Kind::Definitions,
        title: n_("Definitions"),
        keywords: "definitions coating filter table glass substitution template",
        name: "definitions",
    },
    Tool {
        kind: Kind::ReportOrder,
        title: n_("Report order"),
        keywords: "report order sections excel output",
        name: "report order",
    },
    Tool {
        kind: Kind::Notices,
        title: n_("Notices"),
        keywords: "notices warnings errors problems list",
        name: "notices",
    },
    Tool {
        kind: Kind::Glasses,
        title: n_("Glasses"),
        keywords: "glasses glass catalog map abbe nd vd",
        name: "glasses",
    },
    #[cfg(not(target_arch = "wasm32"))]
    Tool {
        kind: Kind::Run(RunKind::Script),
        title: n_("Script"),
        keywords: "scripts python run macro",
        name: "script",
    },
];

/// 1 つのパネル。id で見分ける
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Pane {
    pub id: u64,
    pub kind: Kind,
}

impl PartialEq for Pane {
    fn eq(&self, o: &Pane) -> bool {
        self.id == o.id
    }
}

impl Pane {
    pub(crate) fn title(&self) -> String {
        match &self.kind {
            Kind::Analysis(a) => analysis_label(&a.cmd),
            Kind::Run(k) => trf("Run: {}", &[&tr(k.label())]),
            k => k
                .tool()
                .map(|t| tr(t.title).to_string())
                .unwrap_or_default(),
        }
    }
}

/// 別の窓に出したパネル。1 つの窓にタブで何枚でも持てる
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct OsWin {
    /// 窓の番号（パネルの id と同じ並びから取る）
    pub id: u64,
    pub tabs: Vec<WinTab>,
    /// 表に出ているタブ
    pub shown: usize,
    /// 画面上の位置（論理座標。None は OS に任せる）と大きさ
    pub place: WinPlace,
}

/// 別の窓のタブ 1 枚
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct WinTab {
    pub pane: Pane,
    /// 本体のどこから出したか（戻すときに同じ所へ）
    pub home: Option<Home>,
}

impl OsWin {
    pub(crate) fn has(&self, pane: u64) -> bool {
        self.tabs.iter().any(|t| t.pane.id == pane)
    }

    /// 表に出ているパネル（タブが 1 枚も無い窓は残さないので、必ずある）
    pub(crate) fn front(&self) -> Option<&Pane> {
        self.tabs
            .get(self.shown)
            .or(self.tabs.last())
            .map(|t| &t.pane)
    }

    /// 窓の題に出す名前: 表のパネルと、ほかのタブの数
    pub(crate) fn title(&self) -> String {
        let name = self.front().map(Pane::title).unwrap_or_default();
        match self.tabs.len() {
            0 | 1 => name,
            n => format!("{name} +{}", n - 1),
        }
    }

    /// タブを最後に足して表に出す
    pub(crate) fn push(&mut self, t: WinTab) {
        self.tabs.push(t);
        self.shown = self.tabs.len() - 1;
    }
}

impl Kind {
    /// 別の窓の位置と大きさを覚える鍵（解析のカードは 1 つにまとめる）
    pub(crate) fn window_key(&self) -> &'static str {
        match self {
            Kind::Analysis(_) => "card",
            Kind::Run(_) => "run",
            k => k.tool().map_or("panel", |t| t.name),
        }
    }

    /// 別の窓に初めて出すときの大きさ
    pub(crate) fn window_size(&self) -> [f32; 2] {
        match self.area() {
            Area::Results => [720.0, 560.0],
            a => a.window_size(),
        }
    }
}

/// 別の窓に出す前のドックの位置。ドックの番号は並べ替えで変わるので、近くのタブの id で覚える
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) enum Home {
    /// 同じタブの並びに残ったタブと、その並びの何番目にあったか
    With { tab: u64, index: usize },
    /// 並びに 1 つだけだったとき: 隣の側のタブ、そのタブから何段上が隣の側の根か、分け方（0 左・1 右・2 上・3 下）と割合
    Beside {
        tab: u64,
        up: usize,
        side: u8,
        fraction: f32,
    },
    /// 結果のボードで前に並んでいたカード。別の窓に出してあるカードも数える（[`Layout::take`]。何枚も出して、
    /// どの順に戻しても元の並びになるように）
    Card { after: Vec<u64> },
}

fn node_at(t: &egui_dock::Tree<Pane>, k: NodeIndex) -> Option<&egui_dock::Node<Pane>> {
    (k.0 < t.len()).then(|| &t[k])
}

pub(crate) fn probe(id: u64) -> Pane {
    Pane {
        id,
        kind: Kind::Settings,
    }
}

/// ドックの (面, ノード, タブ) にあるパネルの、戻す先を覚える（取り出す前に呼ぶ）
pub(crate) fn home_of(
    dock: &DockState<Pane>,
    egui_dock::TabPath {
        surface: s,
        node: n,
        tab: t,
    }: egui_dock::TabPath,
) -> Option<Home> {
    let tree = dock.get_surface(s)?.node_tree()?;
    let tabs = node_at(tree, n)?.tabs()?;
    if let Some(other) = tabs.iter().enumerate().find(|(k, _)| *k != t.0) {
        return Some(Home::With {
            tab: other.1.id,
            index: t.0,
        });
    }
    let parent = n.parent()?;
    let (horizontal, fraction) = match node_at(tree, parent)? {
        egui_dock::Node::Horizontal(sp) => (true, sp.fraction),
        egui_dock::Node::Vertical(sp) => (false, sp.fraction),
        _ => return None,
    };
    let sib = if n.is_left() {
        parent.right()
    } else {
        parent.left()
    };
    // 隣の側の一番浅いタブ
    let mut stack = vec![(sib, 0usize)];
    let mut best: Option<(u64, usize)> = None;
    while let Some((k, d)) = stack.pop() {
        match node_at(tree, k) {
            Some(node) if node.is_leaf() => {
                if let Some(p) = node.tabs().and_then(|t| t.first()) {
                    if !best.is_some_and(|b| b.1 <= d) {
                        best = Some((p.id, d));
                    }
                }
            }
            Some(node) if node.is_parent() => {
                stack.push((k.left(), d + 1));
                stack.push((k.right(), d + 1));
            }
            _ => {}
        }
    }
    let (tab, up) = best?;
    let side = match (horizontal, n.is_left()) {
        (true, true) => 0,
        (true, false) => 1,
        (false, true) => 2,
        (false, false) => 3,
    };
    Some(Home::Beside {
        tab,
        up,
        side,
        fraction,
    })
}

/// 別の窓から戻したパネルを、覚えた所（無ければ選んでいる所）に入れる
pub(crate) fn redock(dock: &mut DockState<Pane>, pane: Pane, home: Option<&Home>) {
    match home {
        Some(Home::With { tab, index }) => {
            if let Some(egui_dock::TabPath {
                surface: s,
                node: n,
                ..
            }) = dock.find_tab(&probe(*tab))
            {
                if let Some(node) = dock
                    .get_surface_mut(s)
                    .and_then(|x| x.node_tree_mut())
                    .filter(|t| n.0 < t.len())
                    .map(|t| &mut t[n])
                {
                    let i = (*index).min(node.tabs_count());
                    node.insert_tab(egui_dock::TabIndex(i), pane);
                    dock.set_focused_node_and_surface(egui_dock::NodePath {
                        surface: s,
                        node: n,
                    });
                    return;
                }
            }
        }
        Some(Home::Beside {
            tab,
            up,
            side,
            fraction,
        }) => {
            if let Some(egui_dock::TabPath {
                surface: s,
                node: mut n,
                ..
            }) = dock.find_tab(&probe(*tab))
            {
                for _ in 0..*up {
                    n = n.parent().unwrap_or(n);
                }
                let (split, f) = match side {
                    0 => (egui_dock::Split::Left, *fraction),
                    1 => (egui_dock::Split::Right, *fraction),
                    2 => (egui_dock::Split::Above, *fraction),
                    _ => (egui_dock::Split::Below, *fraction),
                };
                let [_, new] = dock.split(
                    egui_dock::NodePath {
                        surface: s,
                        node: n,
                    },
                    split,
                    f.clamp(0.05, 0.95),
                    egui_dock::Node::leaf(pane),
                );
                dock.set_focused_node_and_surface(egui_dock::NodePath {
                    surface: s,
                    node: new,
                });
                return;
            }
        }
        Some(Home::Card { .. }) | None => {}
    }
    dock.push_to_focused_leaf(pane);
}

/// 文書のパネルの並び: 区画ごとのパネルと、別の窓に出したパネル
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Layout {
    pub areas: Areas,
    #[serde(default)]
    pub wins: Vec<OsWin>,
}

impl Layout {
    /// パネルと窓の番号の最大
    pub(crate) fn max_id(&self) -> u64 {
        self.ids().into_iter().max().unwrap_or(0)
    }

    /// 保存した並びを今の区画に合わせる。実行の結果は保存しないので、別の窓の実行のカードは外す（ボードのカードは毎フレーム
    /// 見て外す）
    pub(crate) fn tidy(&mut self) {
        self.areas.tidy();
        for w in &mut self.wins {
            let front = w.front().map(|p| p.id);
            w.tabs.retain(|t| !matches!(t.pane.kind, Kind::Run(_)));
            // 残ったタブのうち、前に出ていたものを前に
            let at = w.tabs.iter().position(|t| Some(t.pane.id) == front);
            w.shown = at.unwrap_or(0);
        }
        self.wins.retain(|w| !w.tabs.is_empty());
    }

    /// パネルと窓の番号の一覧
    pub(crate) fn ids(&self) -> Vec<u64> {
        (self.areas.tabs().map(|p| p.id))
            .chain(self.away().map(|p| p.id))
            .chain(self.wins.iter().map(|w| w.id))
            .collect()
    }

    /// パネルと窓の番号を `by` だけずらす（ほかの文書のものと重ならないように）
    pub(crate) fn shift_ids(&mut self, by: u64) {
        for p in self.panes_mut() {
            p.id += by;
        }
        for w in &mut self.wins {
            w.id += by;
            for h in w.tabs.iter_mut().filter_map(|t| t.home.as_mut()) {
                match h {
                    Home::With { tab, .. } | Home::Beside { tab, .. } => *tab += by,
                    Home::Card { after } => after.iter_mut().for_each(|i| *i += by),
                }
            }
        }
    }

    /// 別の窓に出しているパネル
    pub(crate) fn away(&self) -> impl Iterator<Item = &Pane> {
        self.wins.iter().flat_map(|w| &w.tabs).map(|t| &t.pane)
    }

    /// 全部のパネル（区画、別の窓の順）
    pub(crate) fn panes(&self) -> impl Iterator<Item = &Pane> {
        self.areas.tabs().chain(self.away())
    }

    pub(crate) fn panes_mut(&mut self) -> impl Iterator<Item = &mut Pane> {
        let away = self.wins.iter_mut().flat_map(|w| &mut w.tabs);
        self.areas.tabs_mut().chain(away.map(|t| &mut t.pane))
    }

    /// 別の窓のパネルを本体の元の所に戻す（空いた窓は閉じる）。戻したパネルを返す
    pub(crate) fn bring_back(&mut self, pane: u64) -> Option<&Pane> {
        let k = self.wins.iter().position(|w| w.has(pane))?;
        let w = &mut self.wins[k];
        let i = w.tabs.iter().position(|t| t.pane.id == pane)?;
        let t = w.tabs.remove(i);
        if i < w.shown || w.shown == w.tabs.len() {
            w.shown = w.shown.saturating_sub(1);
        }
        if w.tabs.is_empty() {
            self.wins.remove(k);
        }
        self.areas.put_back(t.pane, t.home.as_ref());
        self.areas.tabs().find(|p| p.id == pane)
    }

    /// 別の窓に出すパネルを取り出す。戻す先（[`Areas::put_back`]）も返す
    pub(crate) fn take(&mut self, id: u64) -> Option<(Pane, Option<Home>)> {
        let (pane, mut home) = self.areas.take(id)?;
        if let Some(Home::Card { after }) = home.as_mut() {
            // もう出してあるカードのうち、このカードを「前」に数えていないものは、このカードより前にあった
            for t in self.wins.iter().flat_map(|w| &w.tabs) {
                if matches!(&t.home, Some(Home::Card { after: a }) if !a.contains(&id)) {
                    after.push(t.pane.id);
                }
            }
        }
        Some((pane, home))
    }

    /// 窓を全部閉じて、パネルを本体に戻す（Web 版の起動。ブラウザの窓は押さないと開けない）
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn close_windows(&mut self) {
        while let Some(id) = self.wins.last().map(|w| w.id) {
            self.close_window(id);
        }
    }

    /// 窓を閉じて、中のパネルを全部本体に戻す（出したのと逆の順。元の所は隣のタブで覚えている）
    pub(crate) fn close_window(&mut self, win: u64) {
        let Some(k) = self.wins.iter().position(|w| w.id == win) else {
            return;
        };
        for t in self.wins.remove(k).tabs.into_iter().rev() {
            self.areas.put_back(t.pane, t.home.as_ref());
        }
    }
}

/// 初期の並び
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Preset {
    /// 結果にスポット・MTF・波面
    Analysis,
    /// 結果にスポットと MTF
    Catalog,
    /// 2 画面: 解析は別の窓
    TwoScreens,
}

impl Preset {
    pub(crate) const ALL: [Preset; 3] = [Preset::Analysis, Preset::Catalog, Preset::TwoScreens];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Preset::Analysis => tr("Analysis-focused"),
            Preset::Catalog => tr("Catalog and combination"),
            Preset::TwoScreens => tr("Two screens (analyses in separate windows)"),
        }
    }

    /// 区画は固定なので、違うのは結果の区画の解析だけ。ほかの区画は同じパネル
    pub(crate) fn build(self) -> Layout {
        let mut id = 0;
        let mut pane = |kind: Kind| {
            id += 1;
            Pane { id, kind }
        };
        let ana = |c: &str| Kind::Analysis(AnaCfg::new(c));
        let mut areas = Areas::default();
        for k in [
            Kind::Layout,
            Kind::Catalog,
            Kind::LensData,
            Kind::MultiConfig,
            Kind::Notices,
            Kind::Settings,
        ] {
            areas.push(pane(k));
        }
        // 表はレンズデータを表に出す
        if let Some(id) = areas.single_of(&Kind::LensData) {
            areas.focus(id);
        }
        let mut wins = Vec::new();
        match self {
            Preset::Analysis => {
                areas.cards = ["spot", "mtf", "wavefront"].map(|c| pane(ana(c))).into();
            }
            Preset::Catalog => {
                areas.cards = ["spot", "mtf"].map(|c| pane(ana(c))).into();
            }
            Preset::TwoScreens => {
                let cards = ["spot", "mtf"].map(|c| pane(ana(c)));
                for p in cards {
                    id += 1;
                    wins.push(OsWin {
                        id,
                        shown: 0,
                        place: WinPlace {
                            pos: None,
                            size: p.kind.window_size(),
                        },
                        tabs: vec![WinTab {
                            pane: p,
                            home: None,
                        }],
                    });
                }
            }
        }
        Layout { areas, wins }
    }
}

#[cfg(test)]
mod tests {

    /// 並べる解析はどれも設定の項目が引ける（欄が消えない。serve の analysis_args と同じ）
    #[test]
    fn every_listed_analysis_has_args() {
        for (cmd, _, _) in analyses::ANALYSES {
            assert!(
                lensbench_engine::params::analysis_args(cmd).is_some(),
                "{cmd}"
            );
        }
    }

    use super::*;

    /// 保存した並びの別の窓からは実行のカードだけを外す。前に出ていたタブは前のまま、空いた窓は無くなる
    #[test]
    fn tidy_drops_run_cards_from_windows() {
        let run = |id| Pane {
            id,
            kind: Kind::Run(RunKind::Swap),
        };
        let win = |id, panes: Vec<Pane>, shown| OsWin {
            id,
            tabs: panes
                .into_iter()
                .map(|pane| WinTab { pane, home: None })
                .collect(),
            shown,
            place: WinPlace {
                pos: None,
                size: [400.0, 300.0],
            },
        };
        let mut l = Layout {
            wins: vec![
                win(10, vec![run(1), probe(2), probe(3)], 2),
                win(11, vec![probe(4), run(5)], 1),
                win(12, vec![run(6)], 0),
            ],
            areas: Areas::default(),
        };
        l.tidy();
        let left: Vec<(u64, Option<u64>)> = (l.wins.iter())
            .map(|w| (w.id, w.front().map(|p| p.id)))
            .collect();
        assert_eq!(left, [(10, Some(3)), (11, Some(4))]);
    }

    /// 別の窓から戻したパネルは、出す前と同じ所（並びの何番目・分けた側と割合）に戻る
    #[test]
    fn redock_returns_to_the_same_place() {
        let mut d = DockState::new(vec![probe(1), probe(2), probe(3)]);
        let [_, r] = d
            .main_surface_mut()
            .split_right(NodeIndex::root(), 0.3, vec![probe(4)]);
        d.main_surface_mut().split_below(r, 0.6, vec![probe(5)]);
        let shape = |d: &DockState<Pane>| -> Vec<Vec<u64>> {
            d.main_surface()
                .iter()
                .filter_map(|n| n.tabs().map(|t| t.iter().map(|p| p.id).collect()))
                .collect()
        };
        let before = shape(&d);
        for id in [2, 1, 3, 4, 5] {
            let at = d.find_tab(&probe(id)).unwrap();
            let home = home_of(&d, at);
            let p = d.remove_tab(at).unwrap();
            assert_ne!(shape(&d), before);
            redock(&mut d, p, home.as_ref());
            assert_eq!(shape(&d), before, "{id}");
        }
        // 4 は上 0.6 の側
        let at = d.find_tab(&probe(4)).unwrap();
        assert!(matches!(
            home_of(&d, at),
            Some(Home::Beside {
                tab: 5,
                side: 2,
                ..
            })
        ));
    }

    /// 初期の並びはパネルの id が重ならず、どのパネルも自分の種類の区画にあり、保存して読み直せる
    #[test]
    fn presets_have_unique_ids_and_roundtrip() {
        for p in Preset::ALL {
            let l = p.build();
            let mut ids = l.ids();
            let n = ids.len();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), n, "{p:?}");
            assert!(n >= 3);
            assert_eq!(l.max_id(), n as u64);
            for a in Area::ALL {
                for t in l.areas.panes(a) {
                    assert_eq!(t.kind.area(), a, "{p:?} {}", t.title());
                }
            }
            // 保存して読み直せる（eframe の保存と同じ RON）
            let s = ron::to_string(&l).unwrap();
            let back: Layout = ron::from_str(&s).unwrap();
            assert_eq!(back.ids(), l.ids());
            assert_eq!(back.wins.len(), l.wins.len());
        }
    }
}
