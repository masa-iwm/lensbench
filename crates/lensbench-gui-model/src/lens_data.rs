//! レンズデータの表（OpticStudio の Lens Data のような面の表）の中身。
//!
//! 行は serve の `surface`（全部の面と、玉・群の面の範囲 `units`）から作る（[`parse_view`]）。ブロックは玉・群の面の範囲の
//! 入れ子で木にする（[`tree`]。読込で作った玉 lens1 … は、名前のあるブロックの中にあれば出さない）。
//! ロックしたブロック（と、その中のブロック）の面は変えられない（[`locked_cell`]）。
//!
//! 列は [`Col`]。セルの字は [`Col::text`]、書き換えの初めの字は [`Col::edit_text`]、打った字の読みは [`Col::parse`]。

mod blocks;
mod choices;
mod col;
mod prefs;
mod row;
mod types;

pub use blocks::{block_locked, elem_spans, locked_at, locked_cell, path_to, tree, Block};
pub use choices::{list_choices, material_ok, GlassChoice};
pub use col::{config_param, mc_field, Col, MAX_PAR};
pub use prefs::{LensTable, Show};
pub use row::{face_value, parse_view, Row, Unit};
pub use types::{par_count, par_fields, par_label, par_value, type_matches, TYPE_NAMES};
