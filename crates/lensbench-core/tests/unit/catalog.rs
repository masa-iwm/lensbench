//! `lensbench_core::catalog` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::catalog::*;

/// .lbcat は書いたとおりに読み戻せる（焦点距離のビット・数でない値・複数行と非 ASCII の .zmx・空の束）
#[test]
fn lbcat_round_trips() {
    let lenses = vec![
        CatalogLens {
            vendor: "V".into(),
            part: "A-1".into(),
            efl: 0.1 + 0.2,
            zmx: "VERS 1\nNAME A-1\r\nGLAS N-BK7 µ\n".into(),
        },
        CatalogLens {
            vendor: "V".into(),
            part: "B 2".into(),
            efl: f64::NAN,
            zmx: String::new(),
        },
    ];
    let b = encode_lbcat("ACME", "ACME.ZMF", &lenses).unwrap();
    let r = decode_lbcat(&b, "fallback").unwrap();
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].vendor, "ACME");
    assert_eq!(r[0].part, "A-1");
    assert_eq!(r[0].efl.to_bits(), (0.1f64 + 0.2).to_bits());
    assert_eq!(r[0].zmx, lenses[0].zmx);
    assert!(r[1].efl.is_nan() && r[1].zmx.is_empty() && r[1].part == "B 2");
    let e = decode_lbcat(&encode_lbcat("", "x", &[]).unwrap(), "STEM").unwrap();
    assert!(e.is_empty());
    let one = encode_lbcat("", "x", &lenses[..1]).unwrap();
    assert_eq!(decode_lbcat(&one, "STEM").unwrap()[0].vendor, "STEM");
    assert!(encode_lbcat("A\tB", "x", &[]).is_err());
    assert!(decode_lbcat(b"not zlib", "x").is_err());
    // 展開した大きさの上限
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&b)
        .unwrap()
        .len();
    assert_eq!(decode_lbcat_max(&b, "x", raw).unwrap().len(), 2);
    let e = decode_lbcat_max(&b, "x", raw - 1).unwrap_err().to_string();
    assert!(e.contains("when inflated"), "{e}");
    // 壊れた束（.zmx のバイト数が巨大）は誤りで返す（桁あふれで落ちない）
    let bad = format!("LBCAT 1\tV\tS\nA\t1\t{}\n", usize::MAX);
    let z = miniz_oxide::deflate::compress_to_vec_zlib(bad.as_bytes(), 6);
    assert!(decode_lbcat(&z, "x").is_err());
}

#[test]
fn vendor_key_ignores_case_spaces_and_symbols() {
    let k = VendorKey::new("Edmund_Optics");
    assert_eq!(k, VendorKey::new("EDMUND OPTICS"));
    assert_eq!(k.as_str(), "EDMUNDOPTICS");
    assert!(k.matches(&VendorKey::new("edmund")));
    assert!(k.matches(&VendorKey::new("")));
    assert!(!k.matches(&VendorKey::new("Thorlabs")));
    let mut c = LensCatalog::default();
    c.add(CatalogLens {
        vendor: "Edmund Optics".into(),
        part: " 32-317 ".into(),
        efl: 1.0,
        zmx: String::new(),
    });
    assert!(c.get("EDMUND-OPTICS", "32-317").is_some());
}

/// 覚えたカタログは、ファイルを書き換える・足すと読み直す
#[test]
fn load_registered_rereads_changed_files() {
    let fs = std::sync::Arc::new(lensbench_core::vfs::MemFs::new());
    lensbench_core::vfs::with(fs, || {
        let d = std::path::PathBuf::from("/cat/ACME");
        lensbench_core::vfs::write(d.join("A.zmx"), "VERS 1\n").unwrap();
        let a = LensCatalog::load_registered(std::slice::from_ref(&d)).unwrap();
        let b = LensCatalog::load_registered(std::slice::from_ref(&d)).unwrap();
        assert!(std::sync::Arc::ptr_eq(&a, &b));
        assert_eq!(a.len(), 1);
        lensbench_core::vfs::write(d.join("B.zmx"), "VERS 1\n").unwrap();
        let c = LensCatalog::load_registered(std::slice::from_ref(&d)).unwrap();
        assert_eq!(c.len(), 2);
        lensbench_core::vfs::write(d.join("A.zmx"), "VERS 1\nNAME longer\n").unwrap();
        let e = LensCatalog::load_registered(std::slice::from_ref(&d)).unwrap();
        assert!(!std::sync::Arc::ptr_eq(&c, &e));
        assert!(e.zmx("acme", "a").unwrap().contains("longer"));
    });
}
