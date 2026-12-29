//! 品の CAD データ（メーカーの STEP）を取る・置き場に上げる・測る・詳しい形（三角形）にする。
//!
//! 以前は CLI クレートの中にあり、GUI・Web 版が CLI ごと（clap など）依存していた。
//! - [`detail`] は STEP を測る・三角形にする・gzip（ネイティブと Web 版の両方）。三角形にする部分（haecceity）は
//!   feature `mesh`（既定で有効）。外すか `--cfg lensbench_no_mesh` で組むと
//!   [`detail::details`] は何も読めない読み手（簡易外形で描く）
//! - 取る・置き場（[`Store`]）・アップロード（ネイティブだけ）
//! - [`measure_cached`] はキャッシュにある STEP を測る（ネイティブと Web 版。serve の `cad_step` の Web 版はこれだけ）
//! - [`cache`] は取った STEP のキャッシュのフォルダ・ファイルの名前（ネイティブと Web 版）
//! - [`coat_remote`] は膜のモデルを置き場から取る口（ネイティブだけ）

pub mod cache;
pub mod detail;
mod found;
pub use cache::{
    cached_step, cad_cache_dir, cad_cache_find, cad_cache_path, coat_cache_dir, set_cad_cache_dir,
    COAT_INDEX,
};
pub use found::{measure_cached, CadStep, Source};
#[cfg(not(target_arch = "wasm32"))]
mod fetch;
#[cfg(not(target_arch = "wasm32"))]
pub use fetch::*;
#[cfg(not(target_arch = "wasm32"))]
pub mod coat_remote;
