//! パネルの状態（文書モデルの 3 段目）。各パネルの型はそれぞれのファイルにあり、ここはその置き場だけ。
//! 文書に付く物（[`DocPanels`]、文書ごとに 1 つ）とアプリに付く物（[`Panels`]）に分ける

use super::*;

/// パネルの状態のうちアプリに付く物（カタログの品を扱う窓。開いている文書によらない）
#[derive(Default)]
pub(super) struct Panels {
    /// 組合せの要素をユーザーカタログに保存する窓
    pub(super) cat_save: CatSave,
    /// 未完のカタログ品を補う窓
    pub(super) fill: crate::fill::FillWin,
    /// スクリプトを流す所（中身は始めた文書の履歴が持つ）
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) scripts: crate::scripts::Runner,
}

/// パネルの状態のうち文書に付く物（面の表の選択・図の見方・最適化などの設定と実行の履歴）
pub(super) struct DocPanels {
    /// 面の表: 状態、面の値、玉・群、木
    pub(super) ld: lens_data::LensData,
    /// 選んだ物（図・札・面の表・機構部品の欄で同じ物。パネルへは描く前に写す、[`super::sel_sync`]）
    pub(super) sel: lensbench_docedit::selection::Selection,
    /// 選択を番号に直す並びの写し（[`super::sel_sync`]）
    pub(super) sel_path: Option<std::rc::Rc<super::sel_sync::SelPath>>,
    /// 右の設定の機構部品の欄で打ちかけの名前
    pub(super) mech_name: crate::catalog::mech_rows::NameDraft,
    /// 右の設定に出ているガラスの欄（ガラスの一覧の「使う」の行き先）と、そこへ入れる名前
    pub(super) glass_to: Option<crate::glass_edit::Field>,
    pub(super) glass_put: Option<(crate::glass_edit::Field, String)>,
    /// 構造の木の開閉と今の行（[`super::tree_ui`]）
    pub(super) tree: lensbench_docedit::tree::TreeView,
    /// 組合せのレイアウト図の拡大・ドラッグと、写した選択
    pub(super) combo_view: combo::View,
    /// 組合せの状態の表（組合せではマルチコンフィグの表の代わり）
    pub(super) states: lensbench_gui_model::state_table::View,
    /// その表の選択と書き換え中の文字
    pub(super) states_sheet: lensbench_gui_kit::widgets::sheet::SheetState,
    /// 最適化の設定
    pub(super) opt: crate::optim_panel::OptPanel,
    /// 差し替え探索の設定
    pub(super) swap: crate::swap_panel::SwapPanel,
    /// モンテカルロ公差の設定
    pub(super) tol: crate::tol_panel::TolPanel,
    /// ズームの設定
    pub(super) zoom: crate::zoom_panel::ZoomPanel,
    pub(super) thermal: crate::thermal_panel::ThermalPanel,
    /// 実行のパネルで回す解析の設定
    pub(super) ana: super::run_ana::RunAna,
    /// 今の実行の種類（上の帯の実行のボタン・F9・右の設定・表のタブが見る）
    pub(super) run_kind: RunKind,
    /// 実行のカードのボードでの大きさ（種類ごと。無ければ 1×1）
    pub(super) run_size: HashMap<RunKind, lensbench_docedit::board::CardSize>,
    /// 実行（最適化・差し替え探索・ズーム軌跡・公差）の状態と履歴
    pub(super) runs: crate::run_data::Runs,
    /// 反映の印を文書に合わせたときの文書の版
    pub(super) runs_rev: u64,
    /// タブ「定義」の一覧で選んだ物
    pub(super) def_sel: super::definitions_ui::DefSel,
    /// タブ「定義」の「システムの表から写す」の一覧
    pub(super) sys_tables: crate::coat_defs::SysTables,
    /// 系の設定の窓が描く文書の写しと、作ったときの文書の版（版が進めば正から作り直す）
    pub(super) sys_doc: Option<(u64, lensbench_docedit::sys_doc::SysDoc)>,
    /// 系のまとめの並び（プロジェクトの `design.report`。None はアプリの既定、[`super::report_ui`]）
    pub(super) report: Option<lensbench_project::report_layout::ReportLayout>,
    /// 並びのタブ（[`super::report_ui`]）の欄
    pub(super) report_ed: super::report_ui::ReportEd,
    /// 結果のボードの比べる相手と控え（カードは並びの解析のパネルが持つ。保存の `gui.board`、[`super::board_doc`]）
    pub(super) board: lensbench_docedit::board::Board,
    /// 前に見た文書の、カードが従う物（[`Core::follow_cards`]）
    pub(super) cards_seen: Option<super::board_doc::CardsSeen>,
    /// 控えを残したか消してから、ファイルに保存していない
    pub(super) keeps_unsaved: bool,
    /// 場のカードをしまったときの系の世代と条件（計算の途中でしまった場は入れない）
    pub(super) parked_at: std::collections::BTreeMap<Space, (u64, Conds)>,
    /// 結果のボードの画面の様子
    pub(super) board_ui: super::board_ui::BoardUi,
}

impl Default for DocPanels {
    fn default() -> Self {
        Self {
            ld: Default::default(),
            sel: Default::default(),
            sel_path: None,
            mech_name: None,
            glass_to: None,
            glass_put: None,
            tree: Default::default(),
            combo_view: Default::default(),
            states: Default::default(),
            states_sheet: Default::default(),
            opt: crate::optim_panel::OptPanel::new(),
            swap: Default::default(),
            tol: Default::default(),
            zoom: Default::default(),
            thermal: Default::default(),
            ana: Default::default(),
            run_kind: RunKind::Optimize,
            run_size: Default::default(),
            runs: Default::default(),
            runs_rev: 0,
            def_sel: Default::default(),
            sys_tables: Default::default(),
            sys_doc: None,
            report: None,
            report_ed: Default::default(),
            board: Default::default(),
            cards_seen: None,
            keeps_unsaved: false,
            parked_at: Default::default(),
            board_ui: Default::default(),
        }
    }
}
