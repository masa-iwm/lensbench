//! ブロックで組む系（プロジェクトファイル、JSON）と、その順次の面の列への展開。
//!
//! ユーザーが編集するのはブロック（玉・空気・絞り・鏡・面の並び・.zmx から取り込んだ系・群）で、計算の直前に
//! [`expand`] で OpticStudio と同じ順次の面の列（[`System`]）にする。
//!
//! - 玉の向きと面のデータは「光の進む向き」で書く。鏡のあと（光が −z へ進む区間）では、展開で曲率・非球面・厚さの
//!   符号を変える（OpticStudio の約束: 鏡のあとは厚さが負）。
//! - 偏心・傾きは座標ブレークの組で入れる。ブロックの前で傾け、ブロックの後で元の軸へ戻す（戻る点は元の軸上で
//!   ブロックの長さだけ進んだ点）。鏡の傾き（折り曲げ）は戻さない。
//! - ON/OFF: OFF のブロックは「詰める」（長さごと除く）か「空気で残す」（同じ長さの空気にする）。
//! - 群（ズーム群・フォーカス群など）: 連続したブロック（.zmx の取り込みでは面の範囲）に名前と役割を付ける。
//!   移動 `shift` は前の間隔に足して後の間隔から引くので、群の外の合計長は変わらない（物体が無限遠で群が
//!   最初にあるときは、前の間隔は表さないので、後ろの間隔が縮むだけ）。
//! - ユーザーカタログ（[`UserCatalog`]、JSON）: 玉モードで得た玉や組んだブロックを名前で保存し、`"type": "import"`・
//!   `source.user` のブロックで他のプロジェクトから使う。
//! - 検出器（[`DetectorBlock`]、`"type"` は登録した種類の名前）: 最後のブロックに置く。像面に置き、面は足さない。
//!   種類と項目の確かめ方は [`detectors`] に登録する（非公開版などの拡張が足す）。
//! - 状態（マルチコンフィグに当たる）: ブロックの値（ON/OFF、間隔、群の移動、偏心・傾き、.zmx の構成番号など）と
//!   系の値（物体距離など）の変更の組に名前を付ける。[`expand`] に [`ExpandOpts::state`] を渡してその状態の系を展開する。

// 入力次第で panic しないように、ライブラリでは unwrap・panic を使わない。前に確かめた形は expect に理由を書く（試験は対象外）

/// ブロックの JSON の中のブロックの並び（群の `blocks`、BS の口の先 `ports.b`・`ports.c`・`ports.d`）の JSON ポインター
pub const BLOCK_LISTS: [&str; 4] = ["/blocks", "/ports/b", "/ports/c", "/ports/d"];
/// BS の口 B・C・D の先の並びの JSON ポインター
pub const PORT_LISTS: [&str; 3] = ["/ports/b", "/ports/c", "/ports/d"];

mod auto_air;
pub mod bom;
pub mod catalog_spec;
mod design;
pub mod detectors;
pub mod device_item;
pub mod device_ref;
pub mod doc_ops;
pub mod edit_ops;
pub mod edit_spec;
pub mod end_surface;
pub mod filter;
pub mod finish;
pub mod finish_json;
pub mod fit_mark;
mod fold_mech;
pub mod group_faces;
mod groups;
mod held;
mod ids;
mod kept;
pub mod lenient;
pub mod light;
mod mech_source;
mod merge_blocks;
mod motion_pos;
pub mod motions;
pub mod open;
mod place_at;
mod screwed;
mod seats;
pub use place_at::block_frames;
pub mod notices;
mod place_motion;
pub mod prism;
pub mod ranges;
pub mod raypath;
pub mod refs;
pub mod report_layout;
mod reversed;
pub mod row_refs;
pub(crate) use reversed::reverse_group;
pub use reversed::{
    group_refusal, group_sizes, reverse_group_op, reversed_blocks, reversed_names, BlockSize,
    Change, ReversedNames, Sizes,
};
pub mod retarget;
pub mod rows;
pub mod scene;
mod scene_aperture;
pub mod schema;
pub mod solid;
pub mod source_waves;
mod spacer;
pub mod spell_out;
#[doc(hidden)]
pub mod splitter;
pub mod state_diff;
pub mod state_picks;
mod surf_aperture;
pub mod surface;
pub mod surface_edit;
pub mod surface_ops;
pub mod surface_view;
pub(crate) use surf_aperture::surf_ap;
mod validate;
pub mod value_at;
pub mod var_refs;
pub use surface::{
    medium_json, medium_text, CurvWord, MediumSpec, ShapeKind, SurfAction, SurfSpec,
};
pub mod sysfile;
pub mod sysfile_v2;
pub mod writeback;
use edit_spec::{BlockRef, EditOp, Ref};
pub use edit_spec::{EndSurf, SurfAt, SurfaceOp};
pub use splitter::{
    paths, paths_cached, splitter_frames, usage_angle, Arm, At, BsFace, PbsSpec, Ports, SplitFace,
    SplitForm, SplitterSpec, RING_TRIPS,
};
use splitter::{Level, SplitState};

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use lensbench_core::elements::{self, Element, Kind};
use lensbench_core::glass::{self, Glass};
use lensbench_core::math::{mv, rot, M3};
use lensbench_core::pickup::Pickup;
use lensbench_core::solves::Solve;
use lensbench_core::surface::{After, Aperture, Form, Material, SurfType, Surface};
use lensbench_core::system::{
    AfocalUnit, Aiming, ApertureKind, Field, FieldCond, FieldNorm, FieldType, System,
};
use lensbench_formats::zmx;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

mod defaults;
use defaults::{default_catalogs, is_yes, one, wave_weight, yes};

#[doc(hidden)]
pub mod back;
#[doc(hidden)]
pub mod beams;
#[doc(hidden)]
pub mod block_access;
#[doc(hidden)]
pub mod blocks;
#[doc(hidden)]
pub mod catalog;
#[doc(hidden)]
pub mod expand;
#[doc(hidden)]
pub mod expand_error;
#[doc(hidden)]
pub mod faces;
#[doc(hidden)]
pub mod import_source;
mod import_turn;
mod mirror_block;
#[doc(hidden)]
pub mod source_cache;
#[doc(hidden)]
pub mod turn;
pub mod turn_edits;
use turn::*;
#[doc(hidden)]
pub mod lens_edge;
#[doc(hidden)]
pub mod model;
mod polarizer;
mod replace_ret;
use replace_ret::*;
mod part_source;
mod registered;
pub use registered::{catalog_json_files, folder_name, load_lens_catalog, Registered};
mod twins;
mod user_items;
#[doc(hidden)]
pub mod zmx_beams;
#[doc(hidden)]
pub mod zmx_links;
#[doc(hidden)]
pub mod zmx_wrap;
pub use auto_air::air_name;
pub use back::*;
pub use beams::{face_surfaces, face_var, turn_points, Beam, BeamRole, TurnFace};
pub use block_access::{each_block, name_groups};
pub use blocks::*;
pub use catalog::*;
pub use defaults::value_with_defaults;
pub use design::{
    swap_gaps, zmx_notes, Design, FocusSaved, FocusVarRow, NotNumber, ZoomSaved, ZoomStateRow,
    ZoomVarRow,
};
pub use expand::*;
pub use expand_error::{BlockAt, ExpandError, Note, NoteKind};
use faces::*;
pub use fit_mark::FitMark;
pub use groups::Inside;
pub use import_source::{ImportFile, ImportSource, PartRef, PartSource, UserRef};
pub use light::{LightSource, Sensor};
pub use model::*;
pub use source_cache::*;
pub use zmx_beams::{zmx_beams, BS_ID};
pub use zmx_wrap::{same_system, zmx_project, ZMX_ID};
