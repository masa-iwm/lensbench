//! `lensbench_engine::session` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// 場ごとの計算の既定（[`Scope`]）: 同じプロセスの 2 つの場が、別々のガラスのフォルダで系を読み、互いに響かない

use lensbench_engine::session::*;

/// ガラス LBSCOPE1（同梱のカタログに無い名前）を持つカタログ LBSCOPE のフォルダと、それを使う系
fn fixture(dir: &Path) -> PathBuf {
    let g = dir.join("glass");
    std::fs::create_dir_all(&g).unwrap();
    std::fs::write(
        g.join("LBSCOPE.AGF"),
        "CC lensbench scope test\nNM LBSCOPE1 2 517642.251 1.51680 64.17 0 1\n\
         CD 1.039612120E+00 6.000698670E-03 2.317923440E-01 2.001791440E-02 1.010469450E+00 1.035606530E+02 0.0 0.0\n\
         TD 0 0 0 0 0 0 20.0\nLD 3.00000E-01 2.50000E+00\n",
    )
    .unwrap();
    let p = dir.join("scope.json");
    std::fs::write(
        &p,
        r#"{"glass_catalogs": ["LBSCOPE"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 4},
            "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "t": 5},
              {"type": "lens", "id": "L", "source": {"surfaces": [
                { "radius": 40, "t": 4, "medium": "LBSCOPE1", "semi": 8 }, {"radius": -60, "semi": 8}]}},
              {"type": "air", "t": 60}]}"#,
    )
    .unwrap();
    p
}

#[test]
fn two_sessions_keep_their_own_glass_folders() {
    let dir = std::env::temp_dir().join(format!("lensbench-scope-{}", std::process::id()));
    let file = fixture(&dir);
    let a = Arc::new(Session::with_scope(
        Files::Any,
        Scope {
            glass_dirs: Some(vec![dir.join("glass")]),
            ..Default::default()
        },
    ));
    let b = Arc::new(Session::new());
    let load = json!({ "file": file.display().to_string() });
    // 同時に何度も読む: a はいつも読め、b（プロセスの既定のフォルダ）はいつもガラスが無い
    let hs: Vec<_> = (0..4)
        .map(|i| {
            let (s, load) = (if i % 2 == 0 { a.clone() } else { b.clone() }, load.clone());
            std::thread::spawn(move || {
                (0..3)
                    .map(|_| s.call("load", &load, Some(1)).map(|_| ()))
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    for (i, h) in hs.into_iter().enumerate() {
        for r in h.join().unwrap() {
            if i % 2 == 0 {
                assert!(r.is_ok(), "{r:?}");
            } else {
                let e = r.unwrap_err();
                assert!(format!("{e:?}").contains("LBSCOPE"), "{e:?}");
            }
        }
    }
    // 場の外（プロセスの既定）には漏れない
    assert!(!lensbench_core::glass::catalog_dirs(&[]).contains(&dir.join("glass")));
    assert!(a.scope().glass_dirs.is_some() && b.scope().glass_dirs.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 読み込みに続けた変更の途中の文書を付けると、1 つずつの段になる。途中の文書は戻るときに読み、読めない文書は飛ばす
#[test]
fn load_steps_undo_one_by_one() {
    let dir = std::env::temp_dir().join(format!("lensbench-steps-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = |t: f64, glass: &str| {
        json!({ "wavelengths": [{ "um": 0.5875618 }], "aperture": { "type": "epd", "value": 4 },
            "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": t },
              { "type": "lens", "id": "L", "source": { "surfaces": [
                { "radius": 40, "t": 4, "medium": glass, "semi": 8 }, { "radius": -60, "semi": 8 }]}},
              { "type": "air", "t": 60 }] })
        .to_string()
    };
    let sess = Session::new();
    let load = |file: &str, text: String, history, step: Option<&str>, steps| {
        let file = dir.join(file);
        std::fs::write(&file, text).unwrap();
        let r = LoadReq {
            file,
            history,
            step: step.map(String::from),
            steps,
            ..Default::default()
        };
        sess.request(Request::Load(Box::new(r)), None).unwrap();
    };
    let step = |name: &str, project: String| LoadStep {
        name: name.into(),
        project,
        file: dir.join("step.json"),
        state: None,
    };
    load(
        "a.json",
        doc(1.0, "N-BK7"),
        LoadHistory::Clear,
        None,
        vec![],
    );
    let steps = vec![
        step("one", doc(2.0, "N-BK7")),
        step("bad", doc(2.0, "NO-SUCH-GLASS")),
        step("three", doc(3.0, "N-BK7")),
    ];
    load(
        "b.json",
        doc(4.0, "N-BK7"),
        LoadHistory::Push,
        Some("four"),
        steps,
    );
    let go = |m: &str, n: usize| sess.call(m, &json!({ "steps": n }), None).unwrap();
    let air = |v: &serde_json::Value| v["project"]["blocks"][1]["t"].as_f64().unwrap();
    let v = go("undo", 1);
    assert_eq!((air(&v), v["undo"].as_u64()), (3.0, Some(3)));
    let names: Vec<_> = (v["undo_list"].as_array().unwrap().iter())
        .map(|x| x["gui"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["three", "bad", "one"]);
    // 読めない文書は飛ばす
    let v = go("undo", 1);
    assert_eq!((air(&v), v["undo"].as_u64()), (2.0, Some(1)));
    assert_eq!(air(&go("undo", 1)), 1.0);
    assert!(sess.call("undo", &json!({}), None).is_err());
    assert_eq!(air(&go("redo", 1)), 2.0);
    assert_eq!(air(&go("redo", 1)), 3.0);
    assert_eq!(air(&go("redo", 1)), 4.0);
    // まとめて戻す（段の数より多ければ、ある所まで）
    assert_eq!(air(&go("undo", 9)), 1.0);
    assert_eq!(air(&go("redo", 9)), 4.0);
    // 書けない・中断は文書のせいではない: 飛ばさずに誤りにし、段も今の系も元のまま。直れば続きから戻れる
    let steps = ["six", "seven"].map(|n| step(n, doc(6.0, "N-BK7")));
    load(
        "d.json",
        doc(8.0, "N-BK7"),
        LoadHistory::Push,
        Some("eight"),
        steps.into(),
    );
    let stays = |e: Result<serde_json::Value, _>| {
        assert!(e.is_err());
        let v = sess.call("doc_get", &json!({}), None).unwrap();
        assert_eq!((air(&v), v["undo"].as_u64()), (8.0, Some(7)));
    };
    std::fs::remove_file(dir.join("step.json")).unwrap();
    std::fs::create_dir(dir.join("step.json")).unwrap();
    stays(sess.call("undo", &json!({}), None));
    std::fs::remove_dir(dir.join("step.json")).unwrap();
    let t = lensbench_core::par::CancelToken::new();
    t.cancel();
    stays(lensbench_core::par::with_cancel(Some(&t), || {
        sess.call("undo", &json!({}), None)
    }));
    let v = go("undo", 1);
    assert_eq!((air(&v), v["undo"].as_u64()), (6.0, Some(6)));
    // 段の上限で読める段が押し出され、読めない段だけが残った: 誤りにし、段も今の系も元のまま
    let bad = (0..101).map(|_| step("bad", doc(2.0, "NO-SUCH-GLASS")));
    load(
        "c.json",
        doc(5.0, "N-BK7"),
        LoadHistory::Push,
        Some("last"),
        bad.collect(),
    );
    for n in [1, 200] {
        assert!(sess.call("undo", &json!({ "steps": n }), None).is_err());
        let v = sess.call("doc_get", &json!({}), None).unwrap();
        assert_eq!(
            (air(&v), v["undo"].as_u64(), v["redo"].as_u64()),
            (5.0, Some(100), Some(0))
        );
        assert_eq!(v["undo_list"][0]["gui"], "last");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// ズームカーブの結果の `own` は、範囲と同じ要素の値（点の状態の群の移動を除く。間の点は前の状態のもの）
#[test]
fn zoom_results_are_also_in_element_terms() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = Session::new();
    let f = root.join("examples/projects/P17_zoom_three_groups.json");
    let q = json!({ "file": f, "glass_dirs": [root.join("tests/glass")] });
    s.call("load", &q, None).unwrap();
    let q = json!({ "vars": ["d1.t=30:39"], "steps": 1 });
    let z = s.call("zoom", &q, None).unwrap();
    let path = z["path"].as_array().unwrap();
    assert_eq!(path.len(), 5);
    for (p, shift) in path.iter().zip([0.0, 0.0, 2.0, 2.0, 5.0]) {
        let (x, own) = (p["d1.t"].as_f64().unwrap(), p["own"][0].as_f64().unwrap());
        assert!((x - shift - own).abs() < 1e-9, "{p}");
        assert!((30.0 - 1e-9..=39.0 + 1e-9).contains(&own), "{p}");
    }
}

/// 段の文書を読む途中で panic しても、段も系も元のまま（前は段だけが進み、次の undo が別の段を当てた）
#[test]
fn a_panic_while_reading_an_undo_step_leaves_the_history() {
    use lensbench_core::vfs::{self, Fs, MemFs, Stamp};
    use std::io::Result as Io;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    /// step.json を書くところで panic する口（broken の間だけ）
    struct Bad(MemFs, AtomicBool);
    impl Fs for Bad {
        fn read(&self, p: &Path) -> Io<Vec<u8>> {
            self.0.read(p)
        }
        fn write(&self, p: &Path, b: &[u8]) -> Io<()> {
            assert!(!(self.1.load(Ordering::SeqCst) && p.ends_with("step.json")));
            self.0.write(p, b)
        }
        fn append(&self, p: &Path, b: &[u8]) -> Io<()> {
            self.0.append(p, b)
        }
        fn is_file(&self, p: &Path) -> bool {
            self.0.is_file(p)
        }
        fn is_dir(&self, p: &Path) -> bool {
            self.0.is_dir(p)
        }
        fn read_dir(&self, p: &Path) -> Io<Vec<PathBuf>> {
            self.0.read_dir(p)
        }
        fn create_dir_all(&self, p: &Path) -> Io<()> {
            self.0.create_dir_all(p)
        }
        fn remove_file(&self, p: &Path) -> Io<()> {
            self.0.remove_file(p)
        }
        fn rename(&self, a: &Path, b: &Path) -> Io<()> {
            self.0.rename(a, b)
        }
        fn stamp(&self, p: &Path) -> Io<Stamp> {
            self.0.stamp(p)
        }
        fn canonicalize(&self, p: &Path) -> Io<PathBuf> {
            self.0.canonicalize(p)
        }
    }
    let fs = std::sync::Arc::new(Bad(MemFs::new(), AtomicBool::new(false)));
    let doc = |t: f64| {
        json!({ "wavelengths": [{ "um": 0.5 }], "aperture": { "type": "epd", "value": 4 },
            "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": t }] })
        .to_string()
    };
    let sess = Session::new();
    vfs::with(fs.clone(), || {
        let load = |file: &str, t: f64, history, steps| {
            vfs::write(file, doc(t)).unwrap();
            let r = LoadReq {
                file: file.into(),
                history,
                steps,
                ..Default::default()
            };
            sess.request(Request::Load(Box::new(r)), None).unwrap();
        };
        load("/a.json", 1.0, LoadHistory::Clear, vec![]);
        let step = LoadStep {
            name: "two".into(),
            project: doc(2.0),
            file: "/step.json".into(),
            state: None,
        };
        load("/b.json", 3.0, LoadHistory::Push, vec![step]);
        let air = |v: &serde_json::Value| v["project"]["blocks"][1]["t"].as_f64().unwrap();
        let before = sess.call("history", &json!({}), None).unwrap();
        fs.1.store(true, Ordering::SeqCst);
        let e = sess.call("undo", &json!({}), None).unwrap_err();
        assert!(e.message.contains("panic"), "{}", e.message);
        assert_eq!(sess.call("history", &json!({}), None).unwrap(), before);
        fs.1.store(false, Ordering::SeqCst);
        assert_eq!(air(&sess.call("undo", &json!({}), None).unwrap()), 2.0);
        assert_eq!(air(&sess.call("undo", &json!({}), None).unwrap()), 1.0);
        assert_eq!(
            air(&sess.call("redo", &json!({ "steps": 2 }), None).unwrap()),
            3.0
        );
    });
}
