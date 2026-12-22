//! GUI の決まりと値のうち、GUI のツールキット（今は egui）に依らない所。計算のクレートにも依らない。
//! 部品（egui の欄・表・メニュー）は lensbench-gui-kit、図の描き手は lensbench-draw。
//!
//! - 訳を引く口（[`i18n`]）
//! - 区画の枠の大きさとたたみ（[`frame`]）
//! - 表と表計算の行き来（[`table_io`]）
//! - 配色の設定と、文字の印・図の色（[`colors`]）
//! - 値の文字（[`text`]）

pub mod colors;
pub mod frame;
pub mod i18n;
pub mod table_io;
pub mod text;
