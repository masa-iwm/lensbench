//! GUI の決まりと値のうち、GUI のツールキット（今は egui）に依らない所。計算も呼ばない（依るのは図の描き手を通した図の記述の型だけ）。
//! 部品（egui の欄・表・メニュー）は lensbench-gui-kit、図の描き手は lensbench-draw。
//!
//! - 同梱の解析の一覧（[`analyses`]）・引数の欄の値の決まり（[`argform`]）・計算に渡す引数の組み立て（[`ana_params`]）
//! - 候補の一覧の絞り込み（[`choices`]）
//! - 数の欄のキーの増減（[`num`]）
//! - 訳を引く口（[`i18n`]）
//! - カタログの部品の区画の絞り込みと高さの分け方（[`parts`]）
//! - 区画の枠の大きさとたたみ（[`frame`]）
//! - 窓を画面に収める（[`on_screen`]）
//! - ブラウザでのファイルの置き場（[`browser_files`]）
//! - コマンドパレットの絞り込みと並び（[`palette`]）
//! - 書き換える表のセルの型・表の口・行の操作・貼り付けの段取り（[`sheet`]）
//! - 表と表計算の行き来（[`table_io`]）
//! - 表計算と行き来するソルブ・ピックアップの字（[`links`]）
//! - 配色の設定と、文字の印・図の色（[`colors`]）
//! - 値の文字（[`text`]）

pub mod ana_params;
pub mod analyses;
pub mod argform;
pub mod browser_files;
pub mod choices;
pub mod colors;
pub mod frame;
pub mod i18n;
pub mod image_back;
pub mod links;
pub mod num;
pub mod on_screen;
pub mod palette;
pub mod parts;
pub mod save_name;
pub mod sheet;
pub mod table_io;
pub mod text;
