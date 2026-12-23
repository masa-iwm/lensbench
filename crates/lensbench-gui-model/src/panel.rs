//! 解析でないパネル（1 枚だけ置く物）の一覧。メニュー・パレット・タブの名前はここから作る

use lensbench_docedit::runs::{RunKind, RunTable};
use lensbench_gui_base::frame::Area;
use lensbench_gui_base::i18n::n_;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// 右の設定: 選んだ物（面・要素・寸法）の欄。何も選ばなければ系の要約とシステムの設定
    Settings,
    /// カタログの部品（レンズ・機構部品・カメラ・光源）
    Catalog,
    /// レイアウト図
    Layout,
    /// 面の表
    LensData,
    /// 状態の表
    MultiConfig,
    /// 実行の進みと結果のカード（種類ごとに 1 枚）
    Run(RunKind),
    /// 実行の設定の表（変数・メリット関数・公差）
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

impl Panel {
    /// 入る区画（区画の役割は固定）
    pub fn area(self) -> Area {
        match self {
            Panel::Catalog => Area::Structure,
            Panel::Layout => Area::Figure,
            Panel::Settings => Area::Settings,
            Panel::Run(_) => Area::Results,
            Panel::LensData
            | Panel::MultiConfig
            | Panel::RunTable(_)
            | Panel::Definitions
            | Panel::ReportOrder
            | Panel::Notices
            | Panel::Glasses => Area::Table,
        }
    }

    /// 定義（この版に無いパネルは None。Web 版のスクリプト）
    pub fn tool(self) -> Option<&'static Tool> {
        TOOLS.iter().find(|t| t.panel == self)
    }

    /// 名前（tr の鍵）と、パレットで引く英語の語（無いパネルは空）
    pub(crate) fn names(self) -> (&'static str, &'static str) {
        self.tool().map_or(("", ""), |t| (t.title, t.keywords))
    }
}

/// 1 つのパネルの定義
pub struct Tool {
    pub panel: Panel,
    /// 名前（tr の鍵）
    pub title: &'static str,
    /// パレットで引く英語の語（パネルを出す）
    pub keywords: &'static str,
    /// パレットで引く英語の名前（開いているパネルへ移る）
    pub name: &'static str,
}

/// パネルの一覧（足す一覧の順）
pub const TOOLS: &[Tool] = &[
    Tool {
        panel: Panel::Settings,
        title: n_("Properties"),
        keywords: "settings system aperture field wavelength aiming inspector properties",
        name: "settings",
    },
    Tool {
        panel: Panel::Catalog,
        title: n_("Parts"),
        keywords: "parts catalog lens mechanics camera source",
        name: "catalog",
    },
    Tool {
        panel: Panel::Layout,
        title: n_("Layout"),
        keywords: "layout combo",
        name: "layout",
    },
    Tool {
        panel: Panel::LensData,
        title: n_("Lens Data"),
        keywords: "lens data surfaces table",
        name: "lens data",
    },
    Tool {
        panel: Panel::MultiConfig,
        title: n_("States"),
        keywords: "multi configuration editor mce multi-config",
        name: "multi configuration",
    },
    Tool {
        panel: Panel::RunTable(RunTable::Variables),
        title: n_("Variables"),
        keywords: "variables compensators optimize parameters",
        name: "variables",
    },
    Tool {
        panel: Panel::RunTable(RunTable::Merit),
        title: n_("Merit function"),
        keywords: "merit function editor terms operands mfe",
        name: "merit function",
    },
    Tool {
        panel: Panel::RunTable(RunTable::Tolerances),
        title: n_("Tolerances"),
        keywords: "tolerances editor tde lens group surface",
        name: "tolerances",
    },
    Tool {
        panel: Panel::Run(RunKind::Optimize),
        title: n_("Optimize"),
        keywords: "optimize optimization merit function dls",
        name: "optimize",
    },
    Tool {
        panel: Panel::Run(RunKind::Swap),
        title: n_("Lens swap"),
        keywords: "swap search catalog lens replace",
        name: "swap",
    },
    Tool {
        panel: Panel::Run(RunKind::Tolerance),
        title: n_("Tolerance"),
        keywords: "tolerance monte carlo sensitivity",
        name: "tolerance",
    },
    Tool {
        panel: Panel::Run(RunKind::Zoom),
        title: n_("Zoom curves"),
        keywords: "zoom cam track states focal length",
        name: "zoom",
    },
    Tool {
        panel: Panel::Run(RunKind::Thermal),
        title: n_("Thermal states"),
        keywords: "thermal temperature pressure make configurations zmx",
        name: "thermal",
    },
    Tool {
        panel: Panel::Run(RunKind::Nsc),
        title: n_("Non-sequential trace"),
        keywords: "non-sequential nsc stray light ghost irradiance detector",
        name: "non-sequential",
    },
    Tool {
        panel: Panel::Run(RunKind::Pst),
        title: n_("Stray light PST"),
        keywords: "stray light pst point source transmittance",
        name: "stray light",
    },
    Tool {
        panel: Panel::Run(RunKind::Ghost),
        title: n_("Ghosts"),
        keywords: "ghost double reflection bounce",
        name: "ghosts",
    },
    Tool {
        panel: Panel::Definitions,
        title: n_("Definitions"),
        keywords: "definitions coating filter table glass substitution template",
        name: "definitions",
    },
    Tool {
        panel: Panel::ReportOrder,
        title: n_("Report order"),
        keywords: "report order sections excel output",
        name: "report order",
    },
    Tool {
        panel: Panel::Notices,
        title: n_("Notices"),
        keywords: "notices warnings errors problems list",
        name: "notices",
    },
    Tool {
        panel: Panel::Glasses,
        title: n_("Glasses"),
        keywords: "glasses glass catalog map abbe nd vd",
        name: "glasses",
    },
    #[cfg(not(target_arch = "wasm32"))]
    Tool {
        panel: Panel::Run(RunKind::Script),
        title: n_("Script"),
        keywords: "scripts python run macro",
        name: "script",
    },
];
