//! レイアウト図の見る面

use lensbench_gui_base::i18n::tr;
use serde::{Deserialize, Serialize};

/// レイアウト図の見る面（serve の layout の plane）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ViewPlane {
    #[default]
    Yz,
    Xz,
    /// 光路に沿って展開した YZ 面の図
    Unfold,
    /// 3D 表示
    #[serde(rename = "3d")]
    D3,
}

impl ViewPlane {
    pub(crate) const ALL: [ViewPlane; 4] = [
        ViewPlane::Yz,
        ViewPlane::Xz,
        ViewPlane::Unfold,
        ViewPlane::D3,
    ];

    /// serve の layout の plane
    pub(crate) fn view(self) -> lensbench_engine::layout::View {
        use lensbench_engine::layout::View;
        match self {
            ViewPlane::Yz | ViewPlane::Unfold => View::YZ,
            ViewPlane::Xz => View::XZ,
            ViewPlane::D3 => View::D3,
        }
    }
    /// 図の縦の軸の名前
    pub(crate) fn vert(self) -> &'static str {
        match self {
            ViewPlane::Xz => "x",
            _ => "y",
        }
    }
    /// 見る面の選択の表示
    pub(crate) fn label(self) -> &'static str {
        match self {
            ViewPlane::Yz => "YZ",
            ViewPlane::Xz => "XZ",
            ViewPlane::Unfold => tr("Unfolded"),
            ViewPlane::D3 => "3D",
        }
    }
}
