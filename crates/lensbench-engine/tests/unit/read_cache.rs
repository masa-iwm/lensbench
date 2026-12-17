//! `lensbench_engine::session::read_cache` の試験（同時 `preview` + `load` とファイル更新時の無効化）

use std::path::PathBuf;
use std::sync::Arc;

use lensbench_core::vfs;
use lensbench_engine::session::{Files, Session};
use serde_json::json;

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lb_rc_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn project_json(radius: f64, catalog: Option<&str>, medium: &str) -> String {
    let mut v = json!({
        "wavelengths": [{ "um": 0.5875618 }],
        "aperture": { "type": "epd", "value": 4.0 },
        "blocks": [
            { "type": "stop", "semi": 2.0 },
            { "type": "air", "t": 5.0 },
            { "type": "lens", "id": "L1", "source": { "surfaces": [
                { "radius": radius, "t": 4.0, "medium": medium, "semi": 8.0 },
                { "radius": -60.0, "semi": 8.0 }
            ]}},
            { "type": "air", "t": 50.0 }
        ]
    });
    if let Some(c) = catalog {
        v["glass_catalogs"] = json!([c]);
    }
    v.to_string()
}

#[test]
fn concurrent_preview_and_load_agree_and_edits_invalidate_cache() {
    let dir = temp_dir("concurrent");
    let glass_dir = dir.join("glass");
    std::fs::create_dir_all(&glass_dir).unwrap();
    let agf = glass_dir.join("LBRC.AGF");
    let agf_body = |nd: f64| {
        let n2 = nd * nd;
        format!(
            "CC test\nNM LBRC 1 517642.251 {nd:.5} 64.17 0 1\n\
             CD {n2:.9} 0.0 0.0 0.0 0.0 0.0 0.0 0.0\n\
             TD 0 0 0 0 0 0 20.0\nLD 3.00000E-01 2.50000E+00\n"
        )
    };
    std::fs::write(&agf, agf_body(1.51680)).unwrap();

    let proj = dir.join("p.json");
    std::fs::write(&proj, project_json(40.0, Some("LBRC"), "LBRC")).unwrap();

    let sess = Arc::new(Session::new());
    let load_params = json!({
        "file": proj.display().to_string(),
        "glass_dirs": [glass_dir.display().to_string()],
    });

    // 同時 preview + load を繰り返しても同じ結果を返し壊れない
    for k in 0..4 {
        let r = 40.0 + k as f64;
        std::fs::write(&proj, project_json(r, Some("LBRC"), "LBRC")).unwrap();
        let s1 = sess.clone();
        let lp = load_params.clone();
        let t1 = std::thread::spawn(move || s1.preview_layout(&lp, &json!({})));
        let load_ans = sess.call("load", &load_params, Some(1)).unwrap();
        let prev_ans = t1.join().unwrap().unwrap();
        assert_eq!(load_ans["blocks"], prev_ans["blocks"]);
    }

    // 主ファイルの中身を同じバイト長で書き換えてもキャッシュは即座に外れる
    std::fs::write(&proj, project_json(55.0, Some("LBRC"), "LBRC")).unwrap();
    let _ = sess.call("load", &load_params, Some(1)).unwrap();
    let c = sess
        .call("get", &json!({ "param": "2.c" }), Some(1))
        .unwrap();
    assert!((c["value"].as_f64().unwrap() - 1.0 / 55.0).abs() < 1e-12);

    // 参照先 .AGF を sleep なしの同一 tick・同じ長さで書き換えても、同じ load で読み直される
    std::fs::write(&agf, agf_body(1.62000)).unwrap();
    let _ = sess.call("load", &load_params, Some(1)).unwrap();
    let efl1 = sess
        .call("analyze", &json!({ "cmd": "cardinal" }), Some(1))
        .unwrap()["efl"]
        .as_f64()
        .unwrap();
    assert!(
        efl1 < 50.0,
        "expected shorter EFL after refractive index bump, got {efl1}"
    );
    std::fs::write(&agf, agf_body(1.80000)).unwrap();
    let _ = sess.call("load", &load_params, Some(1)).unwrap();
    let efl2 = sess
        .call("analyze", &json!({ "cmd": "cardinal" }), Some(1))
        .unwrap()["efl"]
        .as_f64()
        .unwrap();
    assert!(
        efl2 < 40.0 && efl2 < efl1,
        "expected even shorter EFL after second same-tick bump, got {efl2} (efl1={efl1})"
    );

    // Reload は直前キャッシュを飛ばして必ず読み直す
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&agf, agf_body(1.51680)).unwrap();
    let _ = sess.call("reload", &json!({}), Some(1)).unwrap();
    let efl2 = sess
        .call("analyze", &json!({ "cmd": "cardinal" }), Some(1))
        .unwrap()["efl"]
        .as_f64()
        .unwrap();
    assert!(
        efl2 > 55.0,
        "expected restored EFL after Reload, got {efl2}"
    );

    // MemFs で同一サイズ上書きでも bytes 比較で確実に無効化される
    let mem = Arc::new(vfs::MemFs::default());
    let mem_sess = Arc::new(Session::with_files(Files::Any));
    vfs::with(mem, || {
        vfs::write("/a.json", project_json(40.0, None, "N-BK7")).unwrap();
        let _ = mem_sess
            .call("load", &json!({ "file": "/a.json" }), Some(1))
            .unwrap();
        vfs::write("/a.json", project_json(80.0, None, "N-BK7")).unwrap();
        let _ = mem_sess
            .call("load", &json!({ "file": "/a.json" }), Some(1))
            .unwrap();
        let c2 = mem_sess
            .call("get", &json!({ "param": "2.c" }), Some(1))
            .unwrap();
        assert!((c2["value"].as_f64().unwrap() - 1.0 / 80.0).abs() < 1e-12);
    });

    let _ = std::fs::remove_dir_all(&dir);
}

type ReadHook = Box<dyn Fn(&vfs::MemFs, &std::path::Path, &[u8]) + Send + Sync>;

struct InterceptFs {
    inner: Arc<vfs::MemFs>,
    on_read: ReadHook,
}

impl vfs::Fs for InterceptFs {
    fn read(&self, p: &std::path::Path) -> std::io::Result<Vec<u8>> {
        let bytes = self.inner.read(p)?;
        (self.on_read)(&self.inner, p, &bytes);
        Ok(bytes)
    }
    fn write(&self, p: &std::path::Path, b: &[u8]) -> std::io::Result<()> {
        self.inner.write(p, b)
    }
    fn write_atomic(&self, p: &std::path::Path, b: &[u8]) -> std::io::Result<()> {
        self.inner.write_atomic(p, b)
    }
    fn append(&self, p: &std::path::Path, b: &[u8]) -> std::io::Result<()> {
        self.inner.append(p, b)
    }
    fn is_file(&self, p: &std::path::Path) -> bool {
        self.inner.is_file(p)
    }
    fn is_dir(&self, p: &std::path::Path) -> bool {
        self.inner.is_dir(p)
    }
    fn read_dir(&self, p: &std::path::Path) -> std::io::Result<Vec<PathBuf>> {
        self.inner.read_dir(p)
    }
    fn create_dir_all(&self, p: &std::path::Path) -> std::io::Result<()> {
        self.inner.create_dir_all(p)
    }
    fn remove_file(&self, p: &std::path::Path) -> std::io::Result<()> {
        self.inner.remove_file(p)
    }
    fn rename(&self, a: &std::path::Path, b: &std::path::Path) -> std::io::Result<()> {
        self.inner.rename(a, b)
    }
    fn stamp(&self, p: &std::path::Path) -> std::io::Result<vfs::Stamp> {
        self.inner.stamp(p)
    }
    fn canonicalize(&self, p: &std::path::Path) -> std::io::Result<PathBuf> {
        self.inner.canonicalize(p)
    }
}

fn simple_zmx(radius: f64, glass: &str) -> String {
    format!(
        "UNIT MM\n\
         ENPD 4.0\n\
         GCAT {glass}\n\
         WAVL 0.5875618\n\
         PWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  TYPE STANDARD\n  STOP\n  CURV 0.0\n  DISZ 5.0\n  DIAM 2.0\n\
         SURF 2\n  TYPE STANDARD\n  CURV {:.9}\n  DISZ 4.0\n  DIAM 8.0\n  GLAS {glass}\n\
         SURF 3\n  TYPE STANDARD\n  CURV {:.9}\n  DISZ 50.0\n  DIAM 8.0\n\
         SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0.0\n",
        1.0 / radius,
        -1.0 / 60.0
    )
}

fn agf_entry(name: &str, nd: f64) -> String {
    let n2 = nd * nd;
    format!(
        "CC test\nNM {name} 1 517642.251 {nd:.5} 64.17 0 1\n\
         CD {n2:.9} 0.0 0.0 0.0 0.0 0.0 0.0 0.0\n\
         TD 0 0 0 0 0 0 20.0\nLD 3.00000E-01 2.50000E+00\n"
    )
}

/// 依存ファイル（.zmx と .agf）の読み込み直中（stamp 取得と再取得の間）に上書きされても古い系をキャッシュしない
#[test]
fn mid_read_overwrite_between_pre_and_post_stamp_is_not_cached() {
    use lensbench_core::vfs::Fs as _;
    use std::sync::atomic::{AtomicBool, Ordering};

    let mem = Arc::new(vfs::MemFs::default());
    mem.write(
        std::path::Path::new("/mid_torn/glass/MIDT.agf"),
        agf_entry("MIDT", 1.51680).as_bytes(),
    )
    .unwrap();
    mem.write(
        std::path::Path::new("/mid_torn/sub.zmx"),
        simple_zmx(40.0, "MIDT").as_bytes(),
    )
    .unwrap();
    mem.write(
        std::path::Path::new("/mid_torn/main.json"),
        json!({
            "glass_catalogs": ["MIDT"],
            "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 4.0 },
            "blocks": [
                { "type": "import", "id": "IMP", "source": { "file": { "path": "sub.zmx" } }, "stop": 0 }
            ]
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();

    let fired_zmx = Arc::new(AtomicBool::new(false));
    let fired_agf = Arc::new(AtomicBool::new(false));
    let fs = Arc::new(InterceptFs {
        inner: mem,
        on_read: {
            let fz = fired_zmx.clone();
            let fa = fired_agf.clone();
            Box::new(move |m, p, _| {
                if p.ends_with("sub.zmx") && !fz.swap(true, Ordering::AcqRel) {
                    m.write(p, simple_zmx(80.0, "MIDT").as_bytes()).unwrap();
                } else if p.ends_with("MIDT.agf") && !fa.swap(true, Ordering::AcqRel) {
                    m.write(p, agf_entry("MIDT", 1.75000).as_bytes()).unwrap();
                }
            })
        },
    });

    let sess = Arc::new(Session::with_files(Files::Any));
    let load_params = json!({
        "file": "/mid_torn/main.json",
        "glass_dirs": ["/mid_torn/glass"],
    });
    vfs::with(fs, || {
        // 1 回目の読み込みは読み取り途中で .zmx と .agf の両方が書き換わる（古い中身を読んでいる）
        let _ = sess.call("load", &load_params, Some(1)).unwrap();
        assert!(fired_zmx.load(Ordering::Acquire));
        assert!(fired_agf.load(Ordering::Acquire));

        // 2 回目の load と preview_layout は毒入れされたキャッシュを使わず最新の中身を返す
        let _ = sess.call("load", &load_params, Some(1)).unwrap();
        let c = sess
            .call("get", &json!({ "param": "2.c" }), Some(1))
            .unwrap();
        assert!((c["value"].as_f64().unwrap() - 1.0 / 80.0).abs() < 1e-12);
        let efl = sess
            .call("analyze", &json!({ "cmd": "cardinal" }), Some(1))
            .unwrap()["efl"]
            .as_f64()
            .unwrap();
        // R1=80, R2=-60, nd=1.75 -> EFL ≈ 46.5 mm（古い 1.5168 の約 67.3 mm より明らかに短い）
        assert!(
            efl < 52.0,
            "expected updated MIDT glass EFL < 52, got {efl}"
        );

        let prev = sess.preview_layout(&load_params, &json!({})).unwrap();
        let load_layout = sess.call("layout", &json!({}), Some(1)).unwrap();
        assert_eq!(prev["surfaces"], load_layout["surfaces"]);
    });
}

/// 依存ファイルを読み終わった直後・read_file_notes が返る前にその依存ファイルが書き換わっても次の load/preview で新しい中身を返す
#[test]
fn mid_load_overwrite_after_dep_read_before_load_completes_is_not_cached() {
    use lensbench_core::vfs::Fs as _;
    use std::sync::atomic::{AtomicBool, Ordering};

    let mem = Arc::new(vfs::MemFs::default());
    mem.write(
        std::path::Path::new("/mid_after/glass/MIDL.agf"),
        agf_entry("MIDL", 1.51680).as_bytes(),
    )
    .unwrap();
    mem.write(
        std::path::Path::new("/mid_after/sub1.zmx"),
        simple_zmx(40.0, "MIDL").as_bytes(),
    )
    .unwrap();
    mem.write(
        std::path::Path::new("/mid_after/sub2.zmx"),
        simple_zmx(60.0, "MIDL").as_bytes(),
    )
    .unwrap();
    mem.write(
        std::path::Path::new("/mid_after/main.json"),
        json!({
            "glass_catalogs": ["MIDL"],
            "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 4.0 },
            "blocks": [
                { "type": "import", "id": "I1", "source": { "file": { "path": "sub1.zmx" } }, "stop": 0 },
                { "type": "air", "t": 10.0 },
                { "type": "import", "id": "I2", "source": { "file": { "path": "sub2.zmx" } } }
            ]
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();

    let triggered = Arc::new(AtomicBool::new(false));
    let fs = Arc::new(InterceptFs {
        inner: mem,
        on_read: {
            let t = triggered.clone();
            Box::new(move |m, p, _| {
                // sub1.zmx と MIDL.agf を読み終わった後・2 個目の sub2.zmx を読む間に sub1.zmx と MIDL.agf を上書きする
                if p.ends_with("sub2.zmx") && !t.swap(true, Ordering::AcqRel) {
                    m.write(
                        std::path::Path::new("/mid_after/sub1.zmx"),
                        simple_zmx(100.0, "MIDL").as_bytes(),
                    )
                    .unwrap();
                    m.write(
                        std::path::Path::new("/mid_after/glass/MIDL.agf"),
                        agf_entry("MIDL", 1.80000).as_bytes(),
                    )
                    .unwrap();
                }
            })
        },
    });

    let sess = Arc::new(Session::with_files(Files::Any));
    let load_params = json!({
        "file": "/mid_after/main.json",
        "glass_dirs": ["/mid_after/glass"],
    });
    vfs::with(fs, || {
        let _ = sess.call("load", &load_params, Some(1)).unwrap();
        assert!(triggered.load(Ordering::Acquire));

        let _ = sess.call("load", &load_params, Some(1)).unwrap();
        let c = sess
            .call("get", &json!({ "param": "2.c" }), Some(1))
            .unwrap();
        assert!((c["value"].as_f64().unwrap() - 1.0 / 100.0).abs() < 1e-12);
        let prev = sess.preview_layout(&load_params, &json!({})).unwrap();
        let load_layout = sess.call("layout", &json!({}), Some(1)).unwrap();
        assert_eq!(prev["surfaces"], load_layout["surfaces"]);
        let efl = sess
            .call("analyze", &json!({ "cmd": "cardinal" }), Some(1))
            .unwrap()["efl"]
            .as_f64()
            .unwrap();
        // R1=100, R2=-60 と R1=60, R2=-60（間隔 65 mm）の 2 群: 古い nd=1.5168 では EFL ≈ 64.5 mm、更新後の nd=1.80 では EFL ≈ 97.6 mm
        assert!(
            efl > 80.0,
            "expected updated MIDL glass EFL > 80, got {efl}"
        );
    });
}
