//! 文書の注意の一覧の型（serve の `notices` の答え）。書く側（engine）と読む側（GUI の注意の一覧）が同じ型を使う

use serde::{Deserialize, Serialize};

/// 注意 1 つ（`notices` の 1 行）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    /// 種類: `fit`（ボタンで合わせた値が今の光源・カメラに合っていない）・`catalog`（カタログの品の値の出どころ、
    /// 引けない品）・`no_qe`（QE の無いセンサ）・`nominal_spectrum`（公称の波長だけの光源）・`mech`（機構部品の当たり・
    /// はみ出し・重なりなど）・`load`（読んだときの注意: ガラスの波長の範囲・マクロ・取り込み）
    pub kind: String,
    /// 誤り（true）か注意（false）。誤りは結果が出ない・正しくないもの（引けない品、部品の当たり）
    pub error: bool,
    /// 文（英語）
    pub text: String,
    /// 指す物（無ければ文書の全体）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
}

/// 注意が指す物
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// ブロック（要素・検出器）の id
    Block(String),
    /// 光源（プロジェクトの `sources`）の id
    Source(String),
    /// 光束（プロジェクトの `beams`）の名前
    Beam(String),
    /// 機構部品の名前
    Mech(String),
}

/// `notices` の結果
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NoticesView {
    pub notices: Vec<Notice>,
}
