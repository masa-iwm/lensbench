//! レイアウト図の見る面

use lensbench_gui_base::i18n::tr;
use serde::{Deserialize, Serialize};

/// レイアウト図の見る面（serve の layout の plane）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewPlane {
    #[default]
    Yz,
    Xz,
    /// 光路に沿って展開した YZ 面の図
    Unfold,
    /// 3D 表示
    #[serde(rename = "3d")]
    D3,
}

/// 3D の図の操作（「3D」のホバーと「?」。図には重ねない）
pub fn turn_hint() -> &'static str {
    tr("Drag to rotate, Shift- or middle-drag to pan, wheel or pinch to zoom, double-click an element to see its surfaces in the lens data or an empty place to reset, right-click for more")
}

impl ViewPlane {
    pub const ALL: [ViewPlane; 4] = [
        ViewPlane::Yz,
        ViewPlane::Xz,
        ViewPlane::Unfold,
        ViewPlane::D3,
    ];

    /// 図の縦の軸の名前
    pub fn vert(self) -> &'static str {
        match self {
            ViewPlane::Xz => "x",
            _ => "y",
        }
    }

    /// 見る面の選択の表示
    pub fn label(self) -> &'static str {
        match self {
            ViewPlane::Yz => "YZ",
            ViewPlane::Xz => "XZ",
            ViewPlane::Unfold => tr("Unfolded"),
            ViewPlane::D3 => "3D",
        }
    }
}
