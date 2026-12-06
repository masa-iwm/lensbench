//! `lensbench_engine::session::combo_doc` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）
#![cfg(target_os = "linux")]

use lensbench_engine::session::combo_doc::*;

/// 居ないプロセスの作業のフォルダは消え、居るプロセス・自分・名前の違うフォルダは残る
#[test]
fn sweep_removes_work_dirs_of_gone_processes() {
    let root = std::env::temp_dir().join(format!("lensbench-sweep-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    // PID の上限（4194304）より大きいので居ない
    let gone = root.join(format!("{WORK_PREFIX}4294967295-0"));
    let own = root.join(format!("{WORK_PREFIX}{}-0", std::process::id()));
    let alive = root.join(format!("{WORK_PREFIX}1-3"));
    let other = root.join(format!("{WORK_PREFIX}4294967295-x"));
    // 前の版の名前（場のアドレスの 16 進）
    let old = root.join(format!("{WORK_PREFIX}4294967295-7ff60de5cbe0"));
    let old_alive = root.join(format!("{WORK_PREFIX}1-7ff60de5cbe0"));
    for d in [&gone, &own, &alive, &other, &old, &old_alive] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("combo.json"), "{}").unwrap();
    }
    sweep_in(&root);
    assert!(!gone.exists() && !old.exists());
    assert!(own.exists() && alive.exists() && other.exists() && old_alive.exists());
    let _ = std::fs::remove_dir_all(&root);
}
