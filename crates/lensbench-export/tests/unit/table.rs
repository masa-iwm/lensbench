//! `lensbench_export::table` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use serde_json::json;

use lensbench_core::zip::*;
use lensbench_export::table::*;

/// 上限を小さくして zip64 の欄（大きさ・位置・数）を書かせ、npz の読み手で読み直す
#[test]
fn npz_over_limits_is_zip64() {
    let cols = [
        ("a", Col::F64((0..40).map(f64::from).collect())),
        ("b", Col::I64(vec![1, 2, 3])),
        ("c", Col::F64(vec![0.5])),
    ];
    let write = |lim: ZipLimits| {
        let mut z = Zip::new(lim);
        let mut out = Vec::new();
        for (n, c) in &cols {
            z.add(&mut out, &format!("{n}.npy"), &[&npy(c, false)])
                .unwrap();
        }
        z.finish(&mut out).unwrap();
        out
    };
    let small = write(ZIP_LIMITS);
    let big = write(ZipLimits { u32: 200, u16: 2 });
    assert!(big.windows(4).any(|w| w == 0x0606_4b50u32.to_le_bytes()));
    assert!(!small.windows(4).any(|w| w == 0x0606_4b50u32.to_le_bytes()));
    for b in [small, big] {
        let mut r = ndarray_npy::NpzReader::new(std::io::Cursor::new(b)).unwrap();
        let a: ndarray::Array1<f64> = r.by_name("a.npy").unwrap();
        assert_eq!(a.len(), 40);
        assert_eq!(a[39], 39.0);
        let b: ndarray::Array1<i64> = r.by_name("b.npy").unwrap();
        assert_eq!(b.to_vec(), [1, 2, 3]);
        let c: ndarray::Array1<f64> = r.by_name("c.npy").unwrap();
        assert_eq!(c.to_vec(), [0.5]);
    }
}

#[test]
fn crc32_known_value() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
}

#[test]
fn npy_header_is_aligned() {
    let b = npy(&Col::F64(vec![1.0, 2.0]), false);
    let hl = u16::from_le_bytes([b[8], b[9]]) as usize;
    assert_eq!((10 + hl) % 64, 0);
    assert_eq!(b.len(), 10 + hl + 16);
    assert!(std::str::from_utf8(&b[10..10 + hl])
        .unwrap()
        .contains("'shape': (2,)"));
}

#[test]
fn json_records_are_flattened() {
    let v = json!({"unit": "waves", "zernike": [
        {"field": 1, "coef": [0.1, 0.2], "pv": 0.5},
        {"field": 2, "coef": [0.3, 0.4], "pv": 0.25}]});
    let t = from_json(&v);
    let names: Vec<&str> = t.cols.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(names, ["field", "coef_1", "coef_2", "pv"]);
    assert_eq!(t.get("field"), Some(&Col::I64(vec![1, 2])));
    assert_eq!(t.get("coef_2"), Some(&Col::F64(vec![0.2, 0.4])));
    assert_eq!(t.meta["unit"], "waves");
    let mut b = Vec::new();
    t.write_csv(&mut b).unwrap();
    assert_eq!(
        String::from_utf8(b).unwrap(),
        "field,coef_1,coef_2,pv\n1,0.1,0.2,0.5\n2,0.3,0.4,0.25\n"
    );
}

/// 行によって無い列は空（数の列は NaN、文字の列は空の文字）。列の順は最初に出てきた順
#[test]
fn json_records_with_missing_columns() {
    let v = json!({"rows": [
        {"a": 1, "b": 0.5},
        {"a": 2, "c": "x"},
        {"b": 1.5}]});
    let t = from_json(&v);
    let names: Vec<&str> = t.cols.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(names, ["a", "b", "c"]);
    assert_eq!(t.rows(), 3);
    match t.get("a") {
        Some(Col::F64(a)) => assert!(a[0] == 1.0 && a[1] == 2.0 && a[2].is_nan()),
        c => panic!("{c:?}"),
    }
    match t.get("b") {
        Some(Col::F64(b)) => assert!(b[0] == 0.5 && b[1].is_nan() && b[2] == 1.5),
        c => panic!("{c:?}"),
    }
    assert_eq!(
        t.get("c"),
        Some(&Col::Str(vec![String::new(), "x".into(), String::new()]))
    );
}
