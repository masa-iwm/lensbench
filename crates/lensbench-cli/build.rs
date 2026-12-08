//! ビルドの身元（`lensbench version --json`。../build_info.rs）
#![allow(clippy::unwrap_used, clippy::panic)] // 組み立ての補助は panic で知らせる

include!("../build_info.rs");

fn main() {
    emit_build_info();
}
