//! lensbench の文書の編集: GUI の編集（要素の欄・図のキーと差し込み・多重構成の表・系の設定・面の表）を、プロジェクトの
//! 文書（`lensbench_project::Project`）への文書の操作（`lensbench_project::doc_ops`）にする層と、ファイル・.zmx を開いて
//! 編集する文書にする所（[`doc_open`]）。画面に依らない（画面は lensbench-gui）。
//!
//! 文書の操作そのもの（id で指して変える・足す・消す、参照の付け替え、差）は lensbench-project の `doc_ops` が持ち、
//! このクレートは画面の言葉（行・欄・図の場所）から操作を作るだけ。境目はマニュアルの「ライブラリ（Rust）」の「文書の編集」。
//! 文言の和訳の表は GUI が持ち、[`i18n::install`] で渡す（渡さなければ英語）
#![allow(clippy::unwrap_used, clippy::panic)] // GUI から移したコード（試験の外の unwrap は GUI と同じく許す）

pub mod bar_edit;
pub mod beam_doc;
pub mod block_read;
pub mod combo;
pub mod combo_from;
pub mod combo_groups;
pub mod combo_reshape;
pub mod combo_split;
pub mod combo_tree;
pub mod shared;

pub mod doc_edit;
pub mod doc_open;
pub mod elem_doc;
pub mod face_edit;
pub mod fig_edit;
pub mod i18n;
pub mod port_edit;
pub(crate) mod row_list;
pub mod row_view;
pub mod sys_doc;
pub mod sys_parts;
pub mod sysset;

/// 数の表示（整数はそのまま、とても小さい・大きい値は指数、ほかは小数 6 桁まで末尾の 0 を落とす）
pub fn fmt_num(x: f64) -> String {
    if x == x.trunc() && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else if x != 0.0 && (x.abs() < 1e-3 || x.abs() >= 1e6) {
        format!("{x:.5e}")
    } else {
        let s = format!("{x:.6}");
        let s = s.trim_end_matches('0');
        s.trim_end_matches('.').to_string()
    }
}
