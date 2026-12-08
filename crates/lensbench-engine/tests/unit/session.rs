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
