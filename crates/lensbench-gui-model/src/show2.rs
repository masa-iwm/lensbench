//! 図の「表示の設定」の「2D に出すもの」: 要素の名前・寸法線・カーソルの座標

use lensbench_gui_base::i18n::n_;
use serde::{Deserialize, Serialize};

/// 2D の図に出すもの（初めは全部。アプリに 1 つで、次に開いたときも使う）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Show2 {
    /// 要素の名前
    pub names: bool,
    /// 間隔の寸法線
    pub dims: bool,
    /// 指した点の座標と、そこを通るクロスライン・原点の印
    pub cursor: bool,
}

impl Default for Show2 {
    fn default() -> Self {
        Show2 {
            names: true,
            dims: true,
            cursor: true,
        }
    }
}

/// 描く光線の選び「像面まで届く光線だけ」（2D・3D の図と書き出し。初めは切: けられに気づけるように）の名前と説明
pub const WHOLE_RAYS: (&str, &str) = (
    n_("Only rays that reach the image"),
    n_("Leaves out the rays stopped on the way by an aperture, a mechanical part or a ray error (2D, 3D and exports). The figure says how many are left out"),
);

/// 項目 1 つの、[`Show2`] の中の場所
pub type Item = fn(&mut Show2) -> &mut bool;

/// 欄に並べる項目（訳す前の名前と場所）
pub const ITEMS: [(&str, Item); 3] = [
    (n_("Element names"), |s| &mut s.names),
    (n_("Dimensions"), |s| &mut s.dims),
    (n_("Cursor coordinates and crosshair"), |s| &mut s.cursor),
];
