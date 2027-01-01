//! `lensbench_core::vfs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lensbench_core::vfs::{self, Fs, MemFs};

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

/// ある版より後の変更は、同じファイルを何度書き・消し・作り直しても、今の姿の 1 つだけが版の順に出る
#[test]
fn mem_changes_hold_each_file_once() {
    let mem = MemFs::new();
    let names = |since| -> Vec<(String, bool)> {
        let l = mem.changes_since(since);
        assert!(l.is_sorted_by_key(|c| c.2));
        l.into_iter().map(|c| (c.0, c.1.is_some())).collect()
    };
    let (a, b) = (Path::new("/a"), Path::new("/b"));
    mem.write(a, b"1").unwrap();
    mem.write(b, b"1").unwrap();
    let s = mem.seq();
    mem.write(a, b"2").unwrap();
    mem.remove_file(a).unwrap();
    assert_eq!(names(0), [("/b".into(), true), ("/a".into(), false)]);
    assert_eq!(names(s), [("/a".into(), false)]);
    mem.write(a, b"3").unwrap();
    mem.append(a, b"4").unwrap();
    mem.rename(b, Path::new("/c")).unwrap();
    let want = [("/a", true), ("/b", false), ("/c", true)].map(|(k, x)| (k.to_string(), x));
    assert_eq!(names(s), want);
    assert_eq!(names(0), want);
}

/// 本人だけの一時フォルダは、呼ぶたびに新しく作る
#[cfg(unix)]
#[test]
fn private_dirs_are_new_and_closed() {
    use std::os::unix::fs::PermissionsExt;
    let d = [0, 1].map(|_| vfs::new_private_dir("lb-private-test").unwrap());
    assert_ne!(d[0], d[1]);
    for d in d {
        let mode = std::fs::metadata(&d).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        std::fs::remove_dir(d).unwrap();
    }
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

/// 読み込み前後の印が食い違う場合や取得失敗時は無効な印（matches=false）になり、正常時は同長上書きを検知する
#[test]
fn from_read_poisons_torn_reads_and_matches_valid_reads() {
    use lensbench_core::vfs::{self, Fs as _, MemFs, PathStamp};

    let mem = Arc::new(MemFs::default());
    mem.write(Path::new("/a.txt"), b"old").unwrap();
    let pre = mem.stamp(Path::new("/a.txt")).ok();
    mem.write(Path::new("/a.txt"), b"new").unwrap();
    let post = mem.stamp(Path::new("/a.txt")).ok();

    vfs::with(mem.clone(), || {
        let torn = PathStamp::from_read("/a.txt", pre, post, b"old");
        assert!(!torn.is_valid());
        assert!(!torn.matches());

        let missing = PathStamp::from_read("/a.txt", None, post, b"new");
        assert!(!missing.is_valid());
        assert!(!missing.matches());

        let (bytes, valid) = vfs::read_stamped("/a.txt").unwrap();
        assert_eq!(bytes, b"new");
        assert!(valid.is_valid());
        assert!(valid.matches());

        // 同じ長さの上書きでも無効化される
        vfs::write("/a.txt", b"xyz").unwrap();
        assert!(!valid.matches());
    });
}

/// MemFs のフォルダ印は中のファイル追加・更新・削除をすべて検知する
#[test]
fn memfs_dir_stamp_invalidates_on_add_overwrite_and_remove() {
    use lensbench_core::vfs::{self, PathStamp};

    let mem = Arc::new(vfs::MemFs::default());
    vfs::with(mem, || {
        let empty = PathStamp::capture("/cat");
        assert!(empty.is_valid());
        assert!(empty.matches());

        vfs::write("/cat/A.agf", b"111").unwrap();
        assert!(!empty.matches());

        let with_file = PathStamp::capture("/cat");
        assert!(with_file.is_valid());
        assert!(with_file.matches());

        vfs::write("/cat/A.agf", b"222").unwrap();
        assert!(!with_file.matches());

        let updated = PathStamp::capture("/cat");
        assert!(updated.matches());
        vfs::remove_file("/cat/A.agf").unwrap();
        assert!(!updated.matches());
    });
}

/// recording_stamps は par::map の作業スレッド上の読み込みも漏れなく記録し、途中書き換えを検知して無効化する
#[test]
fn recording_stamps_captures_parallel_par_reads_and_poisons_conflicts() {
    use lensbench_core::{par, vfs};

    let mem = Arc::new(vfs::MemFs::default());
    vfs::with(mem, || {
        let paths: Vec<PathBuf> = (0..4)
            .map(|i| PathBuf::from(format!("/p{i}.txt")))
            .collect();
        for (i, p) in paths.iter().enumerate() {
            vfs::write(p, format!("v{i}")).unwrap();
        }
        let (reads, stamps) = vfs::recording_stamps(|| par::map(&paths, |p| vfs::read(p).unwrap()));
        assert_eq!(reads.len(), 4);
        assert_eq!(stamps.len(), 4);
        assert!(stamps.iter().all(|s| s.is_valid() && s.matches()));

        // 同じ recording_stamps の間に別の中身に書き換わったらそのパスの印は無効（poisoned）になる
        let (_, conflict_stamps) = vfs::recording_stamps(|| {
            let _ = vfs::read("/p0.txt").unwrap();
            vfs::write("/p0.txt", b"changed").unwrap();
            let _ = vfs::read("/p0.txt").unwrap();
        });
        let p0 = conflict_stamps
            .iter()
            .find(|s| s.path() == Path::new("/p0.txt"))
            .unwrap();
        assert!(!p0.is_valid());
        assert!(!p0.matches());
    });
}

/// 1 度調べたことを覚える口: 包みの中では調べ直さず（消えたファイルも前の答えのまま）、中身は元の口から読む。
/// 包みの外の判定は変更を見つける。包みを通して書けば、調べ直す
#[test]
fn snapshot_answers_from_what_it_saw() {
    let mem = Arc::new(MemFs::default());
    vfs::with(mem.clone(), || {
        vfs::write("/s/a.txt", "one").unwrap();
        let snap = vfs::Snapshot::of_current();
        let (_, stamps) = vfs::with(snap.clone(), || {
            vfs::recording_stamps(|| {
                assert!(vfs::is_file("/s/a.txt") && !vfs::exists("/s/b.txt"));
                assert_eq!(vfs::read_dir("/s").unwrap().len(), 1);
                assert_eq!(
                    vfs::stamp("/s/b.txt").unwrap_err().kind(),
                    std::io::ErrorKind::NotFound
                );
            })
        });
        assert!(stamps.iter().all(|s| s.is_valid() && s.matches()));
        vfs::write("/s/a.txt", "longer").unwrap();
        vfs::write("/s/b.txt", "two").unwrap();
        vfs::with(snap.clone(), || {
            assert!(!vfs::is_file("/s/b.txt"));
            assert_eq!(vfs::read_dir("/s").unwrap().len(), 1);
            assert_eq!(vfs::read_to_string("/s/a.txt").unwrap(), "longer");
        });
        assert!(stamps.iter().any(|s| !s.matches()));
        vfs::with(snap, || {
            vfs::write("/s/c.txt", "three").unwrap();
            assert!(vfs::is_file("/s/b.txt"));
            assert_eq!(vfs::read_dir("/s").unwrap().len(), 3);
        });
    });
}

/// 同じファイルへ並べて保存しても、一時ファイルがぶつからない（どれも成功し、中身は書いたどれか 1 つそのもの）
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn parallel_atomic_writes_do_not_share_a_temporary_file() {
    let d = std::env::temp_dir().join(format!("lb-vfs-parallel-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("a.json");
    // 同じ書き先への並行は Unix だけで見る（Windows は開いているファイルの置き換えを断ることがある）
    #[cfg(unix)]
    std::thread::scope(|s| {
        for t in 0..8u8 {
            let p = &p;
            s.spawn(move || {
                let body = vec![b'a' + t; 20_000 + 1000 * t as usize];
                for _ in 0..20 {
                    vfs::write_atomic(p, &body).unwrap();
                    let got = std::fs::read(p).unwrap();
                    let n = (got[0] - b'a') as usize;
                    assert_eq!(got.len(), 20_000 + 1000 * n);
                    assert!(got.iter().all(|&b| b == got[0]));
                }
            });
        }
    });
    vfs::write_atomic(&p, b"last").unwrap();
    let names = std::fs::read_dir(&d).unwrap().count();
    assert_eq!(names, 1);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn names_below_a_folder() {
    for ok in ["a.step", "sub/a.step", "sub\\a.step", "..a", "a b.DAT"] {
        assert!(vfs::is_below(ok), "{ok}");
    }
    for bad in [
        "", "/a", "\\a", "../a", "a/../b", "a\\..\\b", "C:\\a", "C:a", "a//b", "./a",
    ] {
        assert!(!vfs::is_below(bad), "{bad}");
    }
}
