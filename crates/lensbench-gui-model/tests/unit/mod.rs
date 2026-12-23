mod catalog;
mod catalog_fill;
mod catalog_refs;
mod elem_fields;
/// 期待値（GUI の試験と同じ決まり。値はこのクレートの `tests/data/expect`）
#[path = "../../../lensbench-gui/src/expect.rs"]
mod expect;
mod global_ref;
mod lens_data;
mod lens_data_edit;
mod lens_data_faces;
mod lens_data_paste;
mod mech;
mod menu;
mod missing_glass;
mod notices;
mod overlay;
mod run_set_opt;
mod run_set_others;
mod run_set_swap;
mod state_table;
mod state_table_devices;
mod state_table_ops;
mod state_table_read;
mod surf_fields;
mod sys_fields;
