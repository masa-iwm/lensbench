//! `lensbench_engine::session::doc` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）
#![cfg(target_os = "linux")]

use lensbench_engine::session::doc::*;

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
        std::fs::write(d.join("doc-0.json"), "{}").unwrap();
    }
    sweep_in(&root);
    assert!(!gone.exists() && !old.exists());
    assert!(own.exists() && alive.exists() && other.exists() && old_alive.exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// 誤りの文から作業のファイルの場所だけが消え、理由と、ほかのファイルの名前は残る（Windows の区切りでも）
#[test]
fn messages_leave_out_the_work_file() {
    for (dir, sep) in [
        ("/tmp/lensbench-serve-7-1", '/'),
        (r"C:\T\lensbench-serve-7-1", '\\'),
    ] {
        for (from, to) in [
            (format!("{dir}{sep}doc-12.json: no state 1"), "no state 1"),
            (
                format!("path A: {dir}{sep}doc-0.json: x: {dir}{sep}doc-0.json: y"),
                "path A: x: y",
            ),
            (
                format!("cannot read {dir}{sep}doc-3.json"),
                "cannot read (document)",
            ),
            (
                format!("{dir}{sep}lens.zmx: no such file"),
                "lens.zmx: no such file",
            ),
        ] {
            assert_eq!(without_work_dir(from, dir), to);
        }
        // 番号の違う場のフォルダは、そのまま
        let other = format!("{dir}2{sep}doc-1.json: x");
        assert_eq!(without_work_dir(other.clone(), dir), other);
    }
}
