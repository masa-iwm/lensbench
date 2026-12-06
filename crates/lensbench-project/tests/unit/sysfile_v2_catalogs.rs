//! `lensbench_project::sysfile_v2::catalogs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::glass::{self};
use sha2::{Digest, Sha256};

/// 同梱の AGF の hash（起動のたびに求めないよう持っている値）が中身と合う
#[test]
fn builtin_hashes_match_the_files() {
    for ((f, t), h) in glass::builtin::FILES.iter().zip(glass::builtin::SHA256) {
        let hex: String = Sha256::digest(t.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            h,
            format!("sha256:{hex}"),
            "{f} を作り直したら SHA256 を直す"
        );
    }
}
