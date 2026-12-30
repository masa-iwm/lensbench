//! 画面の中身: 文書と計算の答えから、画面に出す行・列・字と、打った字の読み方を作る。GUI のツールキット（今は egui）に
//! 依らず、計算も呼ばない（lensbench-engine に依らない）。
//!
//! 文書を知らない決まり（表のセルの型・数の刻み・訳を引く口）は lensbench-gui-base、文書の書き換えは
//! lensbench-docedit、描きと入力は lensbench-gui。
//!
//! - 画面が持つ文書とその行の覚え（[`combo_doc`]）、元に戻す・やり直すの段（[`undo`]）
//! - 上の帯のメニューとパレット（[`menu`]）、キーの一覧（[`keys`]）
//! - メニューから開く物の一覧: 並びに足す物（[`add`]）・パネル（[`panel`]）・システムの設定の節（[`sections`]）・
//!   図の表示面（[`plane`]）
//! - グローバル座標の基準の選び（[`global_ref`]）
//! - 絞りのスライダーの目盛り（[`iris`]）、動きのスライダーの目盛りと、文書ごとの動き・絞りの位置（[`position`]）
//! - 図に重ねる状態（[`overlay`]）、2D の図に出すもの（[`show2`]）
//! - 構造の木の物への操作（[`node`]）
//! - 注意の一覧（[`notices`]）、誤りの案内と操作の履歴（[`status`]）
//! - 値を動かしている間に、どの解析をいつ・どの格子で回すか（[`pace`]）
//! - 光束の組（[`beams`]）、光源（[`lights`]）、表面の仕上げ（[`finish`]）、コーティングなどの定義（[`definitions`]）
//! - レンズデータの表（[`lens_data`]）
//! - 状態の表（[`state_table`]）
//! - 右の設定の要素と群（[`elem_fields`]。欄の並びの型は [`fields`]）・システム（[`sys_fields`]）・面の詳細（[`surf_fields`]）・機構部品（[`mech`]、寸法の断面図は [`mech_section`]）
//! - 実行（最適化・差し替え探索・ズーム軌跡・公差・熱の構成）の設定（[`run_set`]）
//! - 操作の記録と流し直し（[`record`]）
//! - 拡張が足す解析・検出器の見せ方と、解析の一覧（[`ext`]）
//! - 非順次の追跡（[`nsc`]）と迷光の PST（[`pst`]）の結果の見せ方、系のまとめの並び（[`report_order`]）
//! - 解析の結果の表と書き出し（[`results`]）、スクリプトの実行の中身（[`script`]。アプリ版だけ）、印刷の
//!   ページ（[`print`]）
//! - カタログの品（[`catalog`]）、カタログに無いガラスで開けなかった系（[`missing_glass`]）

pub mod add;
pub mod beams;
pub mod catalog;
pub mod combo_doc;
pub mod definitions;
pub mod doc_core;
pub mod elem_fields;
pub mod ext;
pub mod fields;
pub mod finish;
pub mod global_ref;
pub mod iris;
pub mod key_numbers;
pub mod keys;
pub mod lens_data;
pub mod lights;
pub mod macros;
pub mod mech;
pub mod mech_section;
pub mod menu;
pub mod missing_files;
pub mod missing_glass;
pub mod node;
pub mod notices;
pub mod nsc;
pub mod overlay;
pub mod pace;
pub mod panel;
pub mod plane;
pub mod position;
pub mod print;
pub mod pst;
pub mod record;
pub mod refocus;
pub mod report_order;
pub mod results;
pub mod run_apply;
pub mod run_out;
pub mod run_result;
pub mod run_set;
#[cfg(not(target_arch = "wasm32"))]
pub mod script;
pub mod script_set;
pub mod sections;
pub mod show2;
pub mod state_table;
pub mod status;
pub mod surf_fields;
pub mod sys_fields;
pub mod table_ask;
pub mod undo;
