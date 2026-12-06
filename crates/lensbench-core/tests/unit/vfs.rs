//! `lensbench_core::vfs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use std::path::{Path, PathBuf};

use lensbench_core::vfs::{Fs, MemFs};

/// 保存は一時ファイルから名前を変える: 上書きでき、一時ファイルは残らない
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn native_write_is_atomic_replace() {
    let d = std::env::temp_dir().join(format!("lb-vfs-atomic-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("a.zmx");
    lensbench_core::vfs::imp::write(&p, b"old").unwrap();
    lensbench_core::vfs::imp::write(&p, b"new").unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), b"new");
    let names: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(lensbench_core::vfs::imp::write(&d.join("no/such/dir.zmx"), b"x").is_err());
    // シンボリックリンクはリンクの先を書き換え、リンクは残す
    #[cfg(unix)]
    {
        let link = d.join("link.zmx");
        std::os::unix::fs::symlink(&p, &link).unwrap();
        lensbench_core::vfs::imp::write(&link, b"via link").unwrap();
        assert!(std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(std::fs::read(&p).unwrap(), b"via link");
        // 普通のファイルでない書き先（/dev/null）は置き換えずに直接書く
        lensbench_core::vfs::imp::write(Path::new("/dev/null"), b"x").unwrap();
        assert!(!std::fs::metadata("/dev/null").unwrap().is_file());
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn memory_store_reads_lists_and_stamps() {
    let mem = MemFs::new();
    let d = Path::new("/vfs-test");
    mem.write(&d.join("a/x.agf"), b"1").unwrap();
    mem.write(&d.join("a/./b/../y.agf"), b"22").unwrap();
    mem.write(Path::new("\\vfs-test\\a\\sub\\z.zmx"), b"3")
        .unwrap();
    assert_eq!(mem.read(&d.join("a/y.agf")).unwrap(), b"22");
    assert!(mem.is_dir(&d.join("a")) && mem.is_dir(d) && !mem.is_dir(&d.join("a/x.agf")));
    assert!(mem.is_file(&d.join("a/x.agf")) && !mem.is_file(&d.join("a")));
    let mut l = mem.read_dir(&d.join("a")).unwrap();
    l.sort();
    let want: Vec<PathBuf> = ["/vfs-test/a/sub", "/vfs-test/a/x.agf", "/vfs-test/a/y.agf"]
        .iter()
        .map(PathBuf::from)
        .collect();
    assert_eq!(l, want);
    assert!(mem.read_dir(&d.join("none")).is_err());
    // 同じ大きさで書き直しても印が変わる
    let s0 = mem.stamp(&d.join("a/x.agf")).unwrap();
    mem.write(&d.join("a/x.agf"), b"9").unwrap();
    assert_ne!(mem.stamp(&d.join("a/x.agf")).unwrap(), s0);
    mem.append(&d.join("a/x.agf"), b"8").unwrap();
    assert_eq!(mem.read(&d.join("a/x.agf")).unwrap(), b"98");
    mem.rename(&d.join("a/x.agf"), &d.join("a/w.agf")).unwrap();
    assert!(mem.read(&d.join("a/x.agf")).is_err());
    assert_eq!(mem.read(&d.join("a/w.agf")).unwrap(), b"98");
    mem.rename(&d.join("a/w.agf"), &d.join("a/x.agf")).unwrap();
    // 別の置き場へ写す変更: 書いたものと消したもの
    let s0 = mem.seq();
    mem.remove_file(&d.join("a/x.agf")).unwrap();
    mem.write(&d.join("a/new.agf"), b"n").unwrap();
    let mut ch: Vec<(String, Option<Vec<u8>>)> = mem
        .changes_since(s0)
        .into_iter()
        .filter(|c| c.0.starts_with("/vfs-test/"))
        .map(|c| (c.0, c.1))
        .collect();
    ch.sort();
    assert_eq!(
        ch,
        vec![
            ("/vfs-test/a/new.agf".to_string(), Some(b"n".to_vec())),
            ("/vfs-test/a/x.agf".to_string(), None),
        ]
    );
    assert!(mem.changes_since(mem.seq()).is_empty());
    mem.apply("/vfs-test/a/x.agf", Some(b"r".to_vec()));
    assert_eq!(mem.read(&d.join("a/x.agf")).unwrap(), b"r");
    mem.apply("/vfs-test/a/x.agf", None);
    assert!(mem.read(&d.join("a/x.agf")).is_err());
}

/// 書き替えは一時ファイルを残さず、前の中身を置き換える
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn write_atomic_replaces() {
    let d = std::env::temp_dir().join(format!("lb-vfs-write-atomic-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("cat.json");
    lensbench_core::vfs::write_atomic(&p, "a").unwrap();
    lensbench_core::vfs::write_atomic(&p, "bb").unwrap();
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "bb");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    std::fs::remove_dir_all(&d).unwrap();
}
