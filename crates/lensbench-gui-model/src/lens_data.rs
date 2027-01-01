//! レンズデータの表（OpticStudio の Lens Data のような面の表）の中身。
//!
//! 行は serve の `surface`（全部の面と、玉・群の面の範囲 `units`）から作る（[`parse_view`]）。ブロックは玉・群の面の範囲の
//! 入れ子で木にする（[`tree`]。読込で作った玉 lens1 … は、名前のあるブロックの中にあれば出さない）。
//! ロックしたブロック（と、その中のブロック）の面は変えられない（[`locked_cell`]）。
//!
//! 列は [`Col`]。セルの字は [`Col::text`]、書き換えの初めの字は [`Col::edit_text`]、打った字の読みは [`Col::parse`]。
//!
//! 表から頼む操作は [`Act`]。打った字は [`typed_act`]、貼り付けは [`Paste`]、行の挿入・削除は [`TableRows`]、欄のソルブ・
//! ピックアップは [`solve_op`]・[`pickup_ops`] が作る。変えられない理由は [`cell_ro`] と、要素で組んだ系の [`Faces`]。
//! 行の番号の操作を文書の操作にするのは [`SysOps`]、値の変更は [`route`] と
//! [`write_ops`]、組み直しを待つ間の値は [`TypedRows`]。

mod act;
mod blocks;
mod choices;
mod col;
mod faces;
mod lines;
mod links;
mod material;
mod paste;
mod prefs;
mod range_pick;
mod row;
mod row_edit;
mod sys_ops;
mod typed;
mod types;
mod values;

pub use act::{
    batch, commit_act, fan_out, material_acts, name_glasses, typed_act, typed_text, write_act, Act,
};
pub use blocks::{
    block_locked, elem_spans, insert_after_face, insert_line, locked_at, locked_cell, path_to,
    tree, Block,
};
pub use choices::{
    coat_choices, doc_glasses, full_name, glass_check, glass_footer, glass_name, list_choices,
    settle, takes_choice, used_names, GlassChoice,
};
pub use col::{config_param, mc_field, step, var_names, Col, MAX_PAR};
pub use faces::{
    cell_ro, face_coefs, face_counts, face_map, face_of, glass_thickness, overridden,
    override_fields, solved_by, solved_reason, BlockSpans, Built, Faces,
};
pub(crate) use faces::{gap_fixed, gap_held};
pub use lensbench_docedit::group_edit::groups;
pub use lines::{in_block, lines_of, run_end, selection, visible_key, Line};
pub use links::{
    drop_pickup_ops, is_macro_kind, macro_solve_op, picks_name, pickup_ops, solve_kinds,
    solve_name, solve_op, PickText, SolveText,
};
pub use material::{
    mat_full, mat_nums, mat_short, to_mat_kind, with_mat_num, MatKind, MatNum, MatPlace,
};
pub use paste::{copy_text, csv_text, link_name, Paste};
pub use prefs::{LensTable, Show};
pub use range_pick::{range_pick_ops, range_src, RangePick};
pub use row::{face_value, parse_view, Biconic, FigureNums, Row, Unit, Zern};
pub use row_edit::{split_item, RowEdit, RowEdited, TableRows};
pub use sys_ops::{outside_face_after, SysOps};
pub use typed::{typed_before, TypedRows};
pub use types::{
    is_biconic, is_binary1, is_zernike, par_count, par_fields, par_label, par_value, type_footer,
    type_matches, type_off, xy_shown, TYPE_NAMES,
};
pub use values::{kind_in, route, write_ops, ValueOps};
