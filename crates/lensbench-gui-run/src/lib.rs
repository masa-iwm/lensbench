//! lensbench の GUI の計算の回し方。計算は serve と同じ口（[`lensbench_engine`] の `Session`）で、要求の順番待ち・中断・
//! 進み具合（[`worker`]。文書ごとの 2 本の列は [`lanes`]）、Web 版の計算の Web Worker との受け渡しと
//! ブラウザに残すファイル、拡張に見せ方を足す口（[`ext`]）を持つ。画面のツールキット（egui など）には依らない。結果が出たら、渡された関数で画面を
//! 描き直させるだけ。
//!
//! 計算のクレート（engine）に依るのは、GUI の共有の層のうちここだけ（画面の中身は `lensbench-gui-model`、部品の決まりは
//! `lensbench-gui-base`）。

pub mod ext;
#[cfg(target_arch = "wasm32")]
pub mod grow;
#[cfg(any(target_arch = "wasm32", test))]
pub mod keep_queue;
pub mod lanes;
pub mod nsc_ghosts;
pub mod panics;
#[cfg(any(target_arch = "wasm32", test))]
pub mod remote_plan;
#[cfg(target_arch = "wasm32")]
pub mod web_remote;
#[cfg(target_arch = "wasm32")]
pub mod web_store;
#[cfg(any(target_arch = "wasm32", test))]
mod wire;
pub mod work_fs;
pub mod worker;

#[cfg(test)]
#[path = "../../lensbench-gui/src/expect.rs"]
mod expect;
