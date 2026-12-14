//! lensbench の組合せ（カタログの玉などの要素の並びと系の条件）の文書と、そのプロジェクトファイルへの書き出し・
//! ファイルからの取り込み。画面に依らない（画面は lensbench-gui）。
//!
//! GUI のクレートから分けた（serve の場が組合せを文書として持てるように）。文言の和訳の表は GUI が持ち、
//! [`i18n::install`] で渡す（渡さなければ英語）
//!
//! 正は文書（`lensbench_project::Project`）で、編集は文書の操作（`doc_ops`）にする。要素の欄・図の差し込み・面の
//! 書き込みは、文書のブロックの写し（`combo::Pick`）に書いて操作にする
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
