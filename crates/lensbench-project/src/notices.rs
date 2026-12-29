//! 文書の注意の一覧の型（serve の `notices` の答え）。書く側（engine）と読む側（GUI の注意の一覧）が同じ型を使う

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::MediumSpec;

/// 注意 1 つ（`notices` の 1 行）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    /// 種類: `fit`（ボタンで合わせた値が今の光源・カメラに合っていない）・`catalog`（カタログの品の値の出どころ、
    /// 引けない品）・`no_qe`（QE の無いセンサ）・`nominal_spectrum`（公称の波長だけの光源）・`mech`（機構部品の当たり・
    /// はみ出し・重なりなど）・`model_glass`（カタログに無いガラスの代わりのモデルガラス）・`coating`（データの無い膜）・
    /// `glass_thickness`（厚みが負のガラス）・`overlap`（間の空気の合計が負の玉・鏡）・`overfill`（光束が玉や鏡より太く、光線の多くが届かない）・
    /// `spill`（ミラーの固定したクリア半径の外で反射する光が、切られずに結果に入る）・
    /// `macro`（途中で止まる・外して値で固定した ZPL マクロのソルブ）・`load`（読んだときの注意: ガラスの波長の範囲・取り込み）
    pub kind: String,
    /// 誤り（true）か注意（false）。誤りは結果が出ない・正しくないもの（引けない品、部品の当たり、止まるマクロのソルブ）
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

/// カタログに無いガラスの代わりに入れたモデルガラス 1 つ（[`Project::glass_stand_ins`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GlassStandIn {
    /// 元のガラスの名前
    pub glass: String,
    /// 代わりに入れた媒質
    pub medium: MediumSpec,
}

/// `notices` の結果
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NoticesView {
    pub notices: Vec<Notice>,
}

/// 文 text の中の面の番号（`surface N` の最初のもの）
pub fn surface_in(text: &str) -> Option<usize> {
    text.match_indices("surface ").find_map(|(i, w)| {
        let own = !text[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let rest = &text[i + w.len()..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        rest[..end].parse().ok().filter(|_| own)
    })
}

/// 文 text が、ファイルの中の場所（面かマルチコンフィグの行の番号）を言う
pub fn names_place(text: &str) -> bool {
    surface_in(text).is_some() || text.starts_with("multi-configuration row ")
}

#[cfg(test)]
#[test]
fn surface_numbers_are_read_from_the_text() {
    assert_eq!(surface_in("surface 12: x"), Some(12));
    assert_eq!(
        surface_in("the surface is; solve of surface 3 (r)"),
        Some(3)
    );
    assert_eq!(surface_in("subsurface 3"), None);
    assert_eq!(surface_in("glass X: surface quality"), None);
    assert!(names_place("multi-configuration row 2 configuration 1: x"));
    assert!(!names_place("glass N-SK16: same name"));
}
