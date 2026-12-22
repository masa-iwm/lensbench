//! GUI の部品（計算のクレートに依らない葉のクレート）: 欄・表・メニュー・図の拡大縮小（[`widgets`]）、
//! グラフの道具（[`plot_tools`]）、色（[`theme`]・[`palette`]）、日本語のフォント（[`fonts`]）、画像（[`image_util`]）。
//! egui に依らない所（訳を引く口・表計算との行き来・区画の枠・色の値）は lensbench-gui-base、パネルとアプリは lensbench-gui。

pub mod draw;
pub mod fonts;
pub mod image_util;
pub mod palette;
pub mod plot_tools;
pub mod theme;
pub mod widgets;
