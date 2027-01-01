//! lensbench のコア: 系（面・ガラス・膜）、順次光線追跡（偏光・GRIN・自由曲面）、ソルブ・ZPL、OPD（射出瞳の参照球）と瞳の標本。.zmx の読み書きは lensbench-formats、解析（MTF・スポット・Zernike・PSF・POP・ゴースト・干渉縞など）は lensbench-analysis。
//!
//! 外部のレンズカタログ（ZMF など）の読込は [`catalog::LensCatalogSource`] を実装した
//! 別クレートから差し込む。公開版にはその実装を含めない。
//!
//! ライブラリとして使うときの入口は [`prelude`]（追跡と結果の型。.zmx の読込と解析まで含むのは lensbench-analysis の prelude）。それ以外の `pub` のモジュールは
//! 上の層のクレート（analysis・project・engine など）と拡張のための口で、安定の度合いは低い。

// 入力次第で panic しないように、ライブラリでは unwrap・panic を使わない。前に確かめた形は expect に理由を書く（試験は対象外）
// `!(x >= 0.0)` は NaN も弾くための意図的な書き方。
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

pub mod error;
pub mod material;
pub mod math;

pub mod action;
#[doc(hidden)]
pub mod aim;
pub mod axis_points;
pub mod b64;
pub mod batch;
pub mod bfs;
pub mod biconic;
pub mod catalog;
pub mod coating;
pub mod configs;
pub mod conjugate;
pub mod coord_return;
pub mod density;
pub mod diffract;
pub mod dispersion;
pub mod edit;
pub mod elements;
pub mod ext;
pub mod fermat;
pub mod figure;
#[doc(hidden)]
pub mod fma;
pub mod focus;
pub mod fonts;
pub mod form;
pub mod freeform;
pub mod glass;
pub mod grid;
mod grid_points;
pub mod grin;
pub mod history;
pub mod i18n;
pub mod import;
pub mod interp;
mod interp2d;
pub mod iris;
pub mod jet;
pub mod landing;
mod light_way;
pub mod linalg;
pub mod mech;
mod media;
pub mod mem;
#[doc(hidden)]
pub mod newton2;
pub mod opd;
pub mod par;
pub mod param;
pub mod pchip;
pub mod phase;
pub mod pickup;
pub mod place_return;
pub mod plugin;
pub mod projection;
pub mod pupil;
pub mod quantity;
mod renumber;
pub mod report;
pub mod rng;
pub mod scatter;
pub mod seidel;
pub mod semi;
pub mod shape;
#[doc(hidden)]
pub mod shape_param;
pub mod solve;
pub mod solves;
pub mod surface;
pub mod sync;
pub mod system;
pub mod tansag;
pub mod text;
pub mod thermal;
pub mod tol;
pub mod trace;
pub mod trig;
pub mod units;
pub mod usercoating;
pub mod usermaterial;
pub mod usershape;
pub mod usersource;
pub mod usersurf;
pub mod vfs;
pub mod waves;
pub mod zip;
pub mod zpl;
pub mod zpl_solve;

/// ライブラリとして使うときの主な口（`use lensbench_core::prelude::*;`）。系を読む（.zmx は lensbench-formats の `zmx`。その
/// prelude はこれに `zmx`・`LoadOptions` を足したもの）→
/// 追跡する（[`System::try_trace`]・[`TraceOpts`]）の流れのうち core の分（解析まで含むのは lensbench-analysis の prelude）
pub mod prelude {
    pub use crate::error::{Error, Result};
    pub use crate::ext::{self, Ext};
    pub use crate::grid::Grid2;
    pub use crate::par::{with_threads, CancelToken};
    pub use crate::system::{
        FieldSel, Prescription, RecSel, SurfList, SurfName, SurfSel, System, TraceOpts,
    };
    pub use crate::tansag::TanSag;
    pub use crate::vfs;
    pub use crate::waves::Waves;
    pub use crate::{init_from_env, report};
}

pub use error::{Error, Result};
pub use par::with_threads;

/// 環境変数から決める既定（CLI・GUI の起動・Python の import で呼ぶ。core のほかの所は環境変数を読まない）:
/// スレッド数（LENSBENCH_THREADS、[`par::default_threads_from_env`]）、メモリの予算（LENSBENCH_MAX_MEMORY、[`mem`]）、ガラスのフォルダ（LENSBENCH_GLASSCAT、
/// [`glass::set_default_dirs`]）、マクロのフォルダ（LENSBENCH_MACROS、[`zpl_solve::set_default_dirs`]）。フォルダは OS の
/// パス区切りで並べる。消した環境変数が設定されていれば標準エラーに 1 回注意を出す
pub fn init_from_env() {
    par::default_threads_from_env();
    mem::default_budget_from_env();
    let dirs = |k: &str| {
        std::env::var_os(k)
            .map(|e| std::env::split_paths(&e).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    glass::set_default_dirs(dirs("LENSBENCH_GLASSCAT"));
    zpl_solve::set_default_dirs(dirs("LENSBENCH_MACROS"));
}
pub use sync::{LockExt, RwLockExt};
pub use system::{FieldSel, Prescription, RecSel, SurfList, SurfName, SurfSel, System, TraceOpts};
pub use tansag::TanSag;
pub use waves::Waves;

/// ライブラリの版。ビルド時に環境変数 LENSBENCH_VERSION があればその値（配布物のタグ名など）、
/// 無ければ Cargo.toml の版。GUI の版の欄・CLI の --version・serve の ping などに出る。
pub const VERSION: &str = match option_env!("LENSBENCH_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => env!("CARGO_PKG_VERSION"),
};
