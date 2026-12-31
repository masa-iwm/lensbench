//! lensbench の文書の編集: GUI の編集（要素の欄・図のキーと差し込み・マルチコンフィグの表・系の設定・面の表）を、プロジェクトの
//! 文書（`lensbench_project::Project`）への文書の操作（`lensbench_project::doc_ops`）にする層と、ファイル・.zmx を開いて
//! 編集する文書にする所（[`doc_open`]）。編集している文書 1 つの形は [`doc::Doc`]、開いている文書の並びと
//! 閉じる・保存の決まりは [`docs`]・[`doc_save`]。元に戻す段の名前（[`steps`]）と、文書を図の要素・寸法線に読む所（[`figure`]）もここ。画面に依らない（画面は lensbench-gui）。
//!
//! 文書の操作そのもの（id で指して変える・足す・消す、参照の付け替え、差）は lensbench-project の `doc_ops` が持ち、
//! このクレートは画面の言葉（行・欄・図の場所）から操作を作るだけ。境目はマニュアルの「ライブラリ（Rust）」の「文書の編集」。
//! 文言の和訳の表は GUI が持ち、[`i18n::install`] で渡す（渡さなければ英語）
#![allow(clippy::unwrap_used, clippy::panic)] // GUI から移したコード（試験の外の unwrap は GUI と同じく許す）

pub mod bar_edit;
pub mod beam_doc;
pub mod block_read;
pub mod board;
pub mod conditions;
pub mod doc;
pub mod doc_edit;
pub mod doc_from;
pub mod doc_open;
pub mod doc_save;
pub mod doc_view;
pub mod docs;
pub mod elem;
pub mod elem_doc;
pub mod face_edit;
pub mod face_error;
pub mod face_items;
pub mod fig_edit;
pub mod figure;
pub(crate) mod gap_keep;
pub mod group_edit;
pub mod gui_view;
pub mod i18n;
pub mod lens_table;
pub mod merge_states;
pub mod names;
pub mod port_edit;
pub mod reshape;
pub(crate) mod row_list;
pub mod row_view;
pub mod runs;
pub mod selection;
pub mod shared;
pub mod split;
pub mod steps;
pub mod sys_doc;
pub mod sys_parts;
pub mod sysset;
pub mod trail;
pub mod tree;
pub mod tree_move;
pub mod undo_part;
