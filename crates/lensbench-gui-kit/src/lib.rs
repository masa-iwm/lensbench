//! GUI の部品（計算のクレートに依らない葉のクレート）: 欄・表・メニュー・図の拡大縮小（[`widgets`]）、
//! グラフの道具（[`plot_tools`]）、色（[`theme`]・[`palette`]）、日本語のフォント（[`fonts`]）、画像（[`image_util`]）、
//! 訳を引く口（[`i18n`]）、表計算との行き来（[`table_io`]、egui に依らない）、区画の枠の大きさとたたみ（[`frame`]、egui に依らない）。パネルとアプリは lensbench-gui。

pub mod draw;
pub mod fonts;
pub mod frame;
pub mod i18n;
pub mod image_util;
pub mod palette;
pub mod plot_tools;
pub mod table_io;
pub mod theme;
pub mod widgets;
