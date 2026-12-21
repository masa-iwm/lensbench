//! `lensbench_export::xlsx` の試験

use std::io::Read as _;

use lensbench_export::xlsx::testing::*;
use lensbench_export::xlsx::*;

fn parts(b: &[u8]) -> zip::ZipArchive<std::io::Cursor<Vec<u8>>> {
    zip::ZipArchive::new(std::io::Cursor::new(b.to_vec())).unwrap()
}

fn read(z: &mut zip::ZipArchive<std::io::Cursor<Vec<u8>>>, n: &str) -> String {
    let mut s = String::new();
    z.by_name(n).unwrap().read_to_string(&mut s).unwrap();
    s
}

fn cell(s: &str, r: &str) -> String {
    let k = s
        .find(&format!("<c r=\"{r}\""))
        .unwrap_or_else(|| panic!("{r}: {s}"));
    let e = s[k..].find("</c>").map_or(s.len(), |e| k + e);
    s[k..e].to_string()
}

/// 2 枚のシート（表と図）が zip として読め、数は全桁の値、文字は逃がし、見出しは書式つき、固定と図の置き場がある
#[test]
fn book_with_tables_and_picture() {
    let mut a = Sheet::new("Lens data");
    a.table(
        &["Surface".into(), "Radius".into(), "Glass".into()],
        vec![
            vec![Val::from(0usize), Val::from(f64::INFINITY), Val::from("")],
            vec![
                Val::from(1usize),
                Val::from(-12345.678901234567),
                Val::from("N-BK7 <a&b>"),
            ],
        ],
    );
    a.freeze = (1, 1);
    let mut b = Sheet::new("Layout");
    b.title("Layout");
    b.key_values(vec![("EFL [mm]".into(), Val::from(97.3187))]);
    b.pictures.push(Picture {
        row: 3,
        col: 0,
        width: 400,
        height: 200,
        png: vec![0x89, b'P', b'N', b'G'],
    });
    let bytes = write(&[a, b]);
    let mut z = parts(&bytes);
    for n in [
        "[Content_Types].xml",
        "xl/workbook.xml",
        "xl/styles.xml",
        "xl/worksheets/sheet1.xml",
        "xl/worksheets/sheet2.xml",
        "xl/worksheets/_rels/sheet2.xml.rels",
        "xl/drawings/drawing2.xml",
        "xl/drawings/_rels/drawing2.xml.rels",
        "xl/media/image1.png",
    ] {
        assert!(z.by_name(n).is_ok(), "{n}");
    }
    assert!(z.by_name("xl/drawings/drawing1.xml").is_err());
    let wb = read(&mut z, "xl/workbook.xml");
    assert!(wb.contains(r#"name="Lens data""#) && wb.contains(r#"name="Layout""#));
    let s1 = read(&mut z, "xl/worksheets/sheet1.xml");
    assert!(cell(&s1, "A1").contains(r#"s="1""#) && cell(&s1, "A1").contains(">Surface<"));
    assert_eq!(cell(&s1, "B3"), r#"<c r="B3"><v>-12345.678901234567</v>"#);
    assert!(cell(&s1, "B2").contains(">∞<"));
    assert!(cell(&s1, "C3").contains(">N-BK7 &lt;a&amp;b&gt;<"));
    assert!(!s1.contains(r#"<c r="C2""#));
    assert!(s1.contains(r#"xSplit="1" ySplit="1" topLeftCell="B2""#));
    assert!(!s1.contains("<drawing"));
    let s2 = read(&mut z, "xl/worksheets/sheet2.xml");
    assert!(cell(&s2, "A1").contains(r#"s="2""#));
    assert!(cell(&s2, "A2").contains(r#"s="3""#));
    assert_eq!(cell(&s2, "B2"), r#"<c r="B2"><v>97.3187</v>"#);
    assert!(s2.contains(r#"<drawing r:id="rId1"/>"#));
    let d = read(&mut z, "xl/drawings/drawing2.xml");
    assert!(d.contains("<xdr:row>3</xdr:row>") && d.contains(r#"cx="3810000" cy="1905000""#));
    let ct = read(&mut z, "[Content_Types].xml");
    assert!(ct.contains("/xl/drawings/drawing2.xml") && !ct.contains("/xl/drawings/drawing1.xml"));
}

#[test]
fn cell_names() {
    assert_eq!(cell_ref(0, 0), "A1");
    assert_eq!(cell_ref(1, 25), "Z2");
    assert_eq!(cell_ref(0, 26), "AA1");
    assert_eq!(cell_ref(9, 701), "ZZ10");
    assert_eq!(cell_ref(0, 702), "AAA1");
}

#[test]
fn numbers_round_trip() {
    for x in [
        0.1,
        -1.0 / 3.0,
        1e-300,
        6.02e23,
        123456.789,
        0.0,
        1e-5,
        1e15,
    ] {
        assert_eq!(num(x).parse::<f64>().unwrap(), x, "{}", num(x));
    }
    assert_eq!(num(1e-7), "1e-7");
    assert_eq!(num(25.4), "25.4");
}

#[test]
fn escapes_xml() {
    assert_eq!(escape("a<b & \"c\"\u{1}"), "a&lt;b &amp; &quot;c&quot;");
    assert_eq!(escape("x\r\ny"), "x&#13;\ny");
}

/// シートの名前は Excel の決まりに（使えない字を除く・31 字・重なりは番号・空は Sheet N）
#[test]
fn sheet_names_follow_excel_rules() {
    let long = "a".repeat(40);
    let n = sheet_names(&["MTF [1/2]", "mtf 1/2", "", &long, &long]);
    assert_eq!(n[0], "MTF 12");
    assert_eq!(n[1], "mtf 12 (2)");
    assert_eq!(n[2], "Sheet3");
    assert_eq!(n[3].chars().count(), 31);
    assert_eq!(n[4], format!("{} (2)", "a".repeat(27)));
}
