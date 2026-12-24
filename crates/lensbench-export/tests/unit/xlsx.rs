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
        dx: 0,
        width: 400,
        height: 200,
        png: vec![0x89, b'P', b'N', b'G'],
        caption: String::new(),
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

/// 切った名前の末尾の ' と空白は、重なりの番号の前に残さない
#[test]
fn sheet_name_tail_has_no_quote() {
    let a = format!("{}xy'abc", "a".repeat(25));
    let n = sheet_names(&[&a, &a]);
    assert_eq!(n[0].chars().count(), 31);
    // 2 つ目は 27 字に切る: 「…xy'」の ' を残さない
    assert_eq!(n[1], format!("{}xy (2)", "a".repeat(25)));
}

/// セルの字は 32,767 字まで
#[test]
fn long_text_is_cut_at_the_cell_limit() {
    let mut a = Sheet::new("S");
    a.table(&["T".into()], vec![vec![Val::from("x".repeat(40_000))]]);
    let b = write(&[a]);
    let mut z = parts(&b);
    let xml = read(&mut z, "xl/worksheets/sheet1.xml");
    let c = cell(&xml, "A2");
    let text = c
        .split_once("preserve\">")
        .unwrap()
        .1
        .split("</t>")
        .next()
        .unwrap();
    assert_eq!(text.chars().count(), 32_767);
}

/// グラフ: xl/charts/chartN.xml と種類の登録、置き場の graphicFrame（図の後の rId）、セルの参照はシートの名前を ' で
/// 囲み（中の ' は重ねる）、直に書いた数の線、凡例から外す系列、点の印、棒の項目が字なら strRef。図の見出しは字の枠
#[test]
fn charts_refer_to_cells() {
    let mut a = Sheet::new("Field's MTF");
    a.table(
        &["f".into(), "T".into()],
        vec![
            vec![Val::from(0.0), Val::from(1.0)],
            vec![Val::from(10.0), Val::from(0.5)],
        ],
    );
    a.pictures.push(Picture {
        row: 0,
        col: 3,
        dx: 0,
        width: 100,
        height: 100,
        png: vec![0x89, b'P', b'N', b'G'],
        caption: "Wavefront <waves>".into(),
    });
    let rows = [1, 2];
    a.charts.push(Chart {
        row: 5,
        col: 0,
        dx: 600,
        width: 480,
        height: 300,
        title: "MTF".into(),
        x: ChartAxis {
            title: "Frequency".into(),
            range: Some([0.0, 10.0]),
        },
        legend: true,
        series: vec![
            ChartSeries {
                name: "T".into(),
                x: Range::Cells { col: 0, rows },
                y: Range::Cells { col: 1, rows },
                color: [0x12, 0x34, 0x56],
                dash: Dash::Dashed,
                dots: false,
                legend: true,
            },
            ChartSeries {
                name: String::new(),
                x: Range::Lit(vec![5.0, 5.0]),
                y: Range::Lit(vec![0.0, f64::NAN]),
                color: [0, 0, 0],
                dash: Dash::Solid,
                dots: true,
                legend: false,
            },
        ],
        ..Default::default()
    });
    // 縦横 1:1: x の幅 10・y の高さ 1 の枠は横長に
    a.charts.push(Chart {
        width: 480,
        height: 300,
        equal: true,
        x: ChartAxis {
            title: String::new(),
            range: Some([0.0, 10.0]),
        },
        y: ChartAxis {
            title: String::new(),
            range: Some([0.0, 2.0]),
        },
        series: vec![ChartSeries {
            name: "p".into(),
            x: Range::Lit(vec![1.0]),
            y: Range::Lit(vec![1.0]),
            color: [0, 0, 0],
            dash: Dash::Solid,
            dots: true,
            legend: true,
        }],
        ..Default::default()
    });
    let mut b = Sheet::new("Bars");
    b.table(
        &["k".into(), "v".into()],
        vec![vec![Val::from("a"), Val::from(1.0)]],
    );
    b.charts.push(Chart {
        kind: ChartKind::Bar,
        series: vec![ChartSeries {
            name: "v".into(),
            x: Range::Cells {
                col: 0,
                rows: [1, 1],
            },
            y: Range::Cells {
                col: 1,
                rows: [1, 1],
            },
            color: [1, 2, 3],
            dash: Dash::Solid,
            dots: false,
            legend: true,
        }],
        ..Default::default()
    });
    let bytes = write(&[a, b]);
    let mut z = parts(&bytes);
    let ct = read(&mut z, "[Content_Types].xml");
    assert!(ct.contains("/xl/charts/chart1.xml") && ct.contains("/xl/charts/chart3.xml"));
    let rels = read(&mut z, "xl/drawings/_rels/drawing1.xml.rels");
    assert!(rels.contains(r#"Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image""#));
    assert!(rels.contains(r#"Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml""#));
    let d = read(&mut z, "xl/drawings/drawing1.xml");
    assert!(
        d.contains("<c:chart ") && d.contains(r#"r:id="rId2""#),
        "{d}"
    );
    // 見出しの枠は置き場の行、図は次の行
    assert!(
        d.contains("Wavefront &lt;waves&gt;") && d.contains("<xdr:row>1</xdr:row>"),
        "{d}"
    );
    // 600 点は A（幅 8 字 = 61 点）… を越えた先の列（列の幅は 2 列とも 8 字、3 列目からは 64 点）
    assert!(d.contains("<xdr:col>9</xdr:col><xdr:colOff>"), "{d}");
    let c = read(&mut z, "xl/charts/chart1.xml");
    for t in [
        "<c:scatterChart>",
        "<c:f>'Field''s MTF'!$A$2:$A$3</c:f>",
        "<c:f>'Field''s MTF'!$B$2:$B$3</c:f>",
        r#"<a:srgbClr val="123456"/></a:solidFill><a:prstDash val="dash"/>"#,
        r#"<c:ptCount val="2"/><c:pt idx="0"><c:v>0</c:v></c:pt></c:numLit>"#,
        r#"<c:symbol val="circle"/>"#,
        r#"<c:legendEntry><c:idx val="1"/><c:delete val="1"/></c:legendEntry>"#,
        r#"<c:max val="10"/><c:min val="0"/>"#,
        "<a:t>Frequency</a:t>",
    ] {
        assert!(c.contains(t), "{t}: {c}");
    }
    assert!(c.contains("<c:plotArea><c:layout/>"));
    // 2 つ目（1:1）: 使える枠 393.6 × 254.4 点に x:y = 5:1 → 幅 393.6・高さ 78.72 点
    let e = read(&mut z, "xl/charts/chart2.xml");
    assert!(e.contains(r#"<c:layoutTarget val="inner"/>"#), "{e}");
    assert!(
        e.contains(r#"<c:w val="0.8200"/><c:h val="0.2624"/>"#),
        "{e}"
    );
    let c2 = read(&mut z, "xl/charts/chart3.xml");
    assert!(
        c2.contains("<c:barChart>") && c2.contains("<c:cat><c:strRef><c:f>'Bars'!$A$2:$A$2</c:f>"),
        "{c2}"
    );
    assert!(c2.contains("<c:catAx>") && c2.contains(r#"<c:autoTitleDeleted val="1"/>"#));
}
