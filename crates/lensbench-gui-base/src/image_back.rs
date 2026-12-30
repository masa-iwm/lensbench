//! 写す・保存する図の画像の背景の選び（図の右クリックと「…」のコピー・画像の保存）

use crate::i18n::n_;
use serde::{Deserialize, Serialize};

/// 図の画像の背景。画面のとおりのほかは、図を画面の外で描き直して作る
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageBack {
    /// 画面の写し
    #[default]
    Screen,
    /// 白い地に、明るいテーマの色
    White,
    /// 透明な地に、明るいテーマの色（白い資料に貼る）
    Clear,
    /// 透明な地に、画面のテーマの色（暗いテーマなら、暗い資料に貼る）
    ClearScreen,
}

impl ImageBack {
    pub const ALL: [ImageBack; 4] = [
        ImageBack::Screen,
        ImageBack::White,
        ImageBack::Clear,
        ImageBack::ClearScreen,
    ];

    /// 選びの名前（英語。[`crate::i18n::tr`] で訳す）
    pub fn label(self) -> &'static str {
        match self {
            ImageBack::Screen => n_("As on screen"),
            ImageBack::White => n_("White"),
            ImageBack::Clear => n_("Transparent"),
            ImageBack::ClearScreen => n_("Transparent, screen colors"),
        }
    }

    /// 選びの説明
    pub fn why(self) -> &'static str {
        match self {
            ImageBack::Screen => n_("The figure exactly as the screen shows it"),
            ImageBack::White => n_("Drawn in the colors of the light theme on white"),
            ImageBack::Clear => n_(
                "Drawn in the colors of the light theme with no background, for white slides and documents",
            ),
            ImageBack::ClearScreen => n_(
                "Drawn in the colors of the current theme with no background. With the dark theme, for dark slides",
            ),
        }
    }

    /// 明るいテーマの色で描くか
    pub fn light(self) -> bool {
        matches!(self, ImageBack::White | ImageBack::Clear)
    }
}
