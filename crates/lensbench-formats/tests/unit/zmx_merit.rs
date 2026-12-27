//! `lensbench_formats::zmx::merit` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_formats::zmx::*;

use lensbench_formats::zmx::merit::*;

/// 面の後に評価関数（OpticStudio 26.1 の書き方）
const ZMX: &[&str] = &[
    "VERS 260327 42",
    "MODE SEQ",
    "UNIT MM X W X CM MR CPMM",
    "ENPD 10",
    "FTYP 0 0 1 1 0 0 0",
    "XFLN 0",
    "YFLN 0",
    "FWGN 1",
    "WAVM 1 0.55 1",
    "PWAV 1",
    "SURF 0",
    "  TYPE STANDARD",
    "  CURV 0.0",
    "  DISZ INFINITY",
    "SURF 1",
    "  STOP",
    "  TYPE STANDARD",
    "  CURV 0.02",
    "  DISZ 5",
    "  GLAS N-BK7 0 0 1.5 40 0 0 0 0 0 0",
    "SURF 2",
    "  TYPE STANDARD",
    "  CURV 0.0",
    "  DISZ 45",
    "SURF 3",
    "  TYPE STANDARD",
    "  CURV 0.0",
    "  DISZ 0",
    "DMFS 0 0 0 0 0 0 0 0 0 0",
    "BLNK hello  merit ",
    "EFFL 0 1 0 0 0 0 100 1 0 0",
    "ZERN 4 1 3 1 2 0.29999999999999999 0.20000000000000001 1.5 1 0",
    "CONF 2 0 0 0 0 0 0 0 0 0",
    "TOL TOFF   0   0 0.0000000000000000E+00 0.0000000000000000E+00   0 0 0 0 0",
    "MNUM 1 1",
];

fn zmx() -> String {
    ZMX.join("\n")
}

#[test]
fn rows_after_the_surfaces() {
    let raw = parse_text(&zmx()).unwrap();
    let ops: Vec<&str> = raw.merit.iter().map(|r| r.op.as_str()).collect();
    assert_eq!(ops, ["DMFS", "BLNK", "EFFL", "ZERN", "CONF"]);
    // 系の行（読まずに飛ばした注意）には入らない
    assert!(!raw.sysl.contains_key("EFFL") && raw.sysl.contains_key("TOL"));
    let r = &raw.merit;
    assert_eq!((r[0].row, r[1].row, r[4].row), (1, 2, 5));
    assert_eq!(r[1].comment, "hello  merit");
    assert_eq!(
        r[2].line,
        zmx().lines().position(|l| l.starts_with("EFFL")).unwrap() + 1
    );
    // ZERN: Term 4, Wave 1, Samp 3, Field 1, Type 2, Epsilon 0.3, 目標 0.2, 重み 1.5, Vertex 1
    assert_eq!((r[3].int(0).unwrap(), r[3].int(4).unwrap()), (4, 2));
    assert_eq!(
        (
            r[3].num(6).unwrap(),
            r[3].num(7).unwrap(),
            r[3].int(8).unwrap()
        ),
        (0.2, 1.5, 1)
    );
    assert!(r[3].int(5).is_err());
    let mf = merit_function_text(&zmx().replace("UNIT MM", "UNIT IN")).unwrap();
    assert_eq!((mf.rows.len(), mf.lens_unit_mm), (5, 25.4));
    // 系は評価関数があっても同じに読める
    let s = build(
        &raw,
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        &[],
        None,
    )
    .unwrap();
    assert!(
        s.import_notes.iter().all(|n| !n.contains("EFFL")),
        "{:?}",
        s.import_notes
    );
    // 読めない行も番号を保って残す（項に写すときに注意にする）
    let raw = parse_text(&zmx().replace("CONF 2", "conf 2")).unwrap();
    let r = raw.merit.last().unwrap();
    assert_eq!((r.row, r.op.as_str(), r.readable()), (5, "conf", false));
}

/// 行の頭と末尾の空白は、行の読みを変えない（以前は頭に空白があると、次の数の列が 1 つずつずれた）
#[test]
fn leading_spaces_do_not_shift_the_columns() {
    let row = "EFFL 0 1 0 0 0 0 100 1 0 0";
    let want = parse_text(&zmx()).unwrap().merit;
    for space in [" ", "\t"] {
        let t = zmx().replace(row, &format!("{space}{row}  "));
        assert_eq!(parse_text(&t).unwrap().merit, want, "{space:?}");
    }
}

/// 面の範囲の無視（IGNM）は、終わりの番号がどれだけ大きくても、面の数までの行にしかならない
#[test]
fn ignore_range_stops_at_the_last_surface() {
    let t = zmx().replace(
        "MNUM 1 1",
        "MNUM 1 1\nIGNM   1   1 1.0 0 999999999 0 1 1 1.0 0.0 0 \"\" 0",
    );
    let raw = parse_text(&t).unwrap();
    let k: Vec<i64> = raw.mce.iter().map(|m| m.1).collect();
    assert_eq!(k, [1, 2, 3, 4]);
}

/// COFN の膜ファイルは、探すフォルダの中の名前だけ（外を指すパスは、在っても使わない）
#[test]
fn coating_file_stays_in_the_searched_folders() {
    let dir = std::env::temp_dir().join(format!("lb-cofn-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("in")).unwrap();
    std::fs::write(dir.join("OUT.DAT"), "").unwrap();
    std::fs::write(dir.join("in/IN.DAT"), "").unwrap();
    let load = |name: &str| {
        let f = dir.join("in/a.zmx");
        let t = zmx().replace("SURF 0", &format!("COFN QF \"{name}\"\nSURF 0"));
        std::fs::write(&f, t).unwrap();
        let opt = LoadOptions {
            cfg: 1,
            ..Default::default()
        };
        load_with(&f, &opt).unwrap().coating_file.clone()
    };
    assert!(load("IN.DAT").is_some());
    assert_eq!(load("../OUT.DAT"), None);
    assert_eq!(load(&dir.join("OUT.DAT").display().to_string()), None);
    std::fs::remove_dir_all(&dir).ok();
}
