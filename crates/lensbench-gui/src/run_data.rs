//! 実行のパネルの操作。実行の状態と履歴は [`lensbench_docedit::runs`]、結果の型は [`lensbench_gui_model::run_result`]

use lensbench_docedit::runs::RunKind;
use serde::{Deserialize, Serialize};

pub(crate) use lensbench_gui_model::run_result::{
    applies_itself, auto_apply_label, finished, heads, incomplete, no_result, trim, unapplied,
    unapplied_text, Run, RunResult, Runs,
};

/// 「実行」のパネルの操作（id は履歴の番号）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RunAct {
    /// パネルを出して今の設定で回す（コマンドパレット）
    Open(RunKind),
    /// パネルに出ている種類を回す・回っていれば止める（F9）
    Toggle,
    /// 今の設定で回す
    Start(RunKind),
    /// 系を変えずに評価関数と項の値だけ求める（最適化）
    Evaluate,
    /// 組の数と候補だけ数える（差し替え探索）
    Count,
    /// 止める（そこまでの結果が出る）
    Stop(RunKind),
    /// 履歴の実行を見る
    Show(u64),
    /// 見ている実行と比べる（None はやめる）
    Compare(Option<u64>),
    /// 履歴から消す
    Remove(u64),
    /// 終わった実行を消す
    Clear,
    /// 結果を文書に反映する（row は差し替え探索の結果の行）
    Apply(u64, Option<usize>),
    /// 反映を戻す
    Revert(u64),
    /// 回したときの設定をパネルに戻す
    UseSettings(u64),
    /// 今の設定をファイルに保存する・読む
    Save(RunKind),
    Load(RunKind),
    /// 結果の JSON・試行ごとの補償子の CSV を保存する（公差）
    SaveResult(u64),
    SaveCsv(u64),
    /// 結果の系を .zmx に書き出す（熱の構成）
    Export(u64),
    /// 同じ設定の解析のカードをボードに足す（非順次・迷光・ゴースト）
    Board(u64),
    /// 状態に入れた値からズームの動きを作る（ズームカーブ）
    Motion(u64),
    /// フォルダに書いた実行の束を開いて履歴に足す（スクリプト）
    OpenBundle(std::path::PathBuf),
    /// 流しているスクリプトを、始めた文書のタブのカードで見る
    ShowScript,
}

impl RunAct {
    /// 文書も実行も変えない操作か（Web 版の別の窓は自分の写しでする）
    pub(crate) fn local(&self) -> bool {
        matches!(
            self,
            RunAct::Save(_) | RunAct::Load(_) | RunAct::SaveResult(_) | RunAct::SaveCsv(_)
        )
    }
}
