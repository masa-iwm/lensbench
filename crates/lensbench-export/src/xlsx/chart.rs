//! シートの上のグラフ（Excel の本物のグラフ。xl/charts/chartN.xml）: 散布図（線・点）と棒。値はシートのセルか、
//! グラフに直に書いた数（目盛りの線など）を参照する

use super::{escape, num, XML};

/// グラフの種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartKind {
    /// 散布図（x と y の数の組。線か点）
    #[default]
    Scatter,
    /// 縦の棒（x は項目の名前か数）
    Bar,
}

/// 線の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dash {
    #[default]
    Solid,
    Dashed,
    Dotted,
    DashDot,
}

/// 値の並び: 同じシートの列 col の行 rows[0]〜rows[1]（0 始まり、両端を含む）か、直に書いた数
#[derive(Debug, Clone, PartialEq)]
pub enum Range {
    Cells { col: usize, rows: [usize; 2] },
    Lit(Vec<f64>),
}

/// 系列 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct ChartSeries {
    pub name: String,
    pub x: Range,
    pub y: Range,
    /// 色 [r, g, b]
    pub color: [u8; 3],
    pub dash: Dash,
    /// 線で結ばず点の印で描く
    pub dots: bool,
    /// 凡例に出す
    pub legend: bool,
}

/// 軸
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartAxis {
    pub title: String,
    /// 決まった範囲（None なら Excel が決める）
    pub range: Option<[f64; 2]>,
}

/// グラフ 1 つ。左上をセル (row, col) から右へ dx 点の所に置き、幅・高さは画面の点（px）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chart {
    pub row: usize,
    pub col: usize,
    pub dx: u32,
    pub width: u32,
    pub height: u32,
    pub kind: ChartKind,
    pub title: String,
    pub x: ChartAxis,
    pub y: ChartAxis,
    pub series: Vec<ChartSeries>,
    /// 凡例を出す
    pub legend: bool,
    /// 縦横の縮尺をそろえる（1:1。x・y の範囲が両方あるときだけ、描く枠の大きさを範囲の比に合わせる）
    pub equal: bool,
}

const C_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// 字の飾り（大きさは 1/100 pt）
fn rich(t: &str, sz: u32, bold: bool) -> String {
    let b = u8::from(bold);
    format!(
        r#"<c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="{sz}" b="{b}"/></a:pPr><a:r><a:rPr lang="en-US" sz="{sz}" b="{b}"/><a:t>{}</a:t></a:r></a:p></c:rich></c:tx>"#,
        escape(t)
    )
}

fn title(t: &str, sz: u32) -> String {
    if t.is_empty() {
        return String::new();
    }
    format!(
        r#"<c:title>{}<c:overlay val="0"/></c:title>"#,
        rich(t, sz, sz >= 1200)
    )
}

/// 参照の式（シートの名前は ' で囲み、中の ' は重ねる）
fn cells(sheet: &str, col: usize, rows: [usize; 2]) -> String {
    let c = super::cell_ref(0, col);
    let c = c.trim_end_matches('1');
    format!(
        "'{}'!${c}${}:${c}${}",
        sheet.replace('\'', "''"),
        rows[0] + 1,
        rows[1] + 1
    )
}

/// 数の並び（xVal・yVal・val の中身）
fn num_src(sheet: &str, r: &Range) -> String {
    match r {
        Range::Cells { col, rows } => format!(
            "<c:numRef><c:f>{}</c:f></c:numRef>",
            escape(&cells(sheet, *col, *rows))
        ),
        Range::Lit(v) => {
            let mut s = format!(
                r#"<c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>"#,
                v.len()
            );
            for (i, x) in v.iter().enumerate().filter(|(_, x)| x.is_finite()) {
                s.push_str(&format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, num(*x)));
            }
            s.push_str("</c:numLit>");
            s
        }
    }
}

/// 棒の項目（cat の中身）: 字のセルは strRef、数は numRef
fn cat_src(sheet: &str, r: &Range, text: bool) -> String {
    match r {
        Range::Cells { col, rows } if text => format!(
            "<c:strRef><c:f>{}</c:f></c:strRef>",
            escape(&cells(sheet, *col, *rows))
        ),
        _ => num_src(sheet, r),
    }
}

fn line(color: [u8; 3], dash: Dash, w: u32) -> String {
    let d = match dash {
        Dash::Solid => "solid",
        Dash::Dashed => "dash",
        Dash::Dotted => "sysDot",
        Dash::DashDot => "dashDot",
    };
    format!(
        r#"<a:ln w="{w}" cap="rnd"><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:prstDash val="{d}"/><a:round/></a:ln>"#,
        hex(color)
    )
}

fn hex(c: [u8; 3]) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// 軸 1 本（id、位置 b・l、相手の軸の id）
fn axis(tag: &str, id: u32, pos: &str, cross: u32, a: &ChartAxis, grid: bool) -> String {
    let mut s = format!(r#"<c:{tag}><c:axId val="{id}"/><c:scaling><c:orientation val="minMax"/>"#);
    if let Some([lo, hi]) = a
        .range
        .filter(|r| r[0].is_finite() && r[1].is_finite() && r[0] < r[1])
    {
        s.push_str(&format!(
            r#"<c:max val="{}"/><c:min val="{}"/>"#,
            num(hi),
            num(lo)
        ));
    }
    s.push_str(&format!(
        r#"</c:scaling><c:delete val="0"/><c:axPos val="{pos}"/>"#
    ));
    if grid {
        s.push_str(r#"<c:majorGridlines><c:spPr><a:ln w="6350"><a:solidFill><a:srgbClr val="E0E0E0"/></a:solidFill></a:ln></c:spPr></c:majorGridlines>"#);
    }
    s.push_str(&title(&a.title, 1000));
    if tag == "valAx" {
        s.push_str(r#"<c:numFmt formatCode="General" sourceLinked="0"/>"#);
    }
    s.push_str(&format!(
        r#"<c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="low"/><c:spPr><a:ln w="9525"><a:solidFill><a:srgbClr val="808080"/></a:solidFill></a:ln></c:spPr><c:crossAx val="{cross}"/><c:crosses val="autoZero"/>"#
    ));
    if tag == "valAx" {
        s.push_str(r#"<c:crossBetween val="midCat"/>"#);
    } else {
        s.push_str(r#"<c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/>"#);
    }
    s.push_str(&format!("</c:{tag}>"));
    s
}

/// 描く枠の置き場: equal なら x・y の範囲の比に合わせた枠（題・軸の名前・凡例の分を空けた中に最も大きく）。
/// ほかは読み手に任せる
fn plot_layout(ch: &Chart) -> String {
    let ok =
        |r: Option<[f64; 2]>| r.filter(|r| r[0].is_finite() && r[1].is_finite() && r[0] < r[1]);
    let (Some(x), Some(y), true) = (ok(ch.x.range), ok(ch.y.range), ch.equal) else {
        return "<c:layout/>".into();
    };
    let (w, h) = (f64::from(ch.width.max(1)), f64::from(ch.height.max(1)));
    let left = 0.14;
    let right = if ch.legend && ch.series.iter().any(|s| s.legend) {
        0.28
    } else {
        0.04
    };
    let top = if ch.title.is_empty() { 0.05 } else { 0.12 };
    let bottom = if ch.x.title.is_empty() { 0.10 } else { 0.17 };
    // 使える大きさ（点）と、x の幅 / y の高さの比
    let (aw, ah) = ((1.0 - left - right) * w, (1.0 - top - bottom) * h);
    let k = (x[1] - x[0]) / (y[1] - y[0]);
    let (pw, ph) = if aw / ah > k {
        (ah * k, ah)
    } else {
        (aw, aw / k)
    };
    // 余った分は左右・上下に半分ずつ
    let fx = left + ((aw - pw) / 2.0) / w;
    let fy = top + ((ah - ph) / 2.0) / h;
    format!(
        r#"<c:layout><c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="{fx:.4}"/><c:y val="{fy:.4}"/><c:w val="{:.4}"/><c:h val="{:.4}"/></c:manualLayout></c:layout>"#,
        pw / w,
        ph / h
    )
}

/// グラフの XML（sheet は値を参照するシートの名前。cat_text は棒の項目が字か）
pub(super) fn chart_xml(ch: &Chart, sheet: &str, cat_text: bool) -> String {
    let mut s = format!(
        r#"{XML}<c:chartSpace xmlns:c="{C_NS}" xmlns:a="{A_NS}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:roundedCorners val="0"/><c:chart>"#
    );
    if ch.title.is_empty() {
        s.push_str(r#"<c:autoTitleDeleted val="1"/>"#);
    } else {
        s.push_str(&title(&ch.title, 1200));
        s.push_str(r#"<c:autoTitleDeleted val="0"/>"#);
    }
    s.push_str(&format!("<c:plotArea>{}", plot_layout(ch)));
    match ch.kind {
        ChartKind::Scatter => {
            s.push_str(r#"<c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/>"#)
        }
        ChartKind::Bar => s.push_str(
            r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>"#,
        ),
    }
    for (i, x) in ch.series.iter().enumerate() {
        s.push_str(&format!(
            r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:v>{}</c:v></c:tx>"#,
            escape(&x.name)
        ));
        let c = hex(x.color);
        match ch.kind {
            ChartKind::Scatter if x.dots => s.push_str(&format!(
                r#"<c:spPr><a:ln w="19050"><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val="circle"/><c:size val="3"/><c:spPr><a:solidFill><a:srgbClr val="{c}"/></a:solidFill><a:ln><a:noFill/></a:ln></c:spPr></c:marker>"#
            )),
            ChartKind::Scatter => s.push_str(&format!(
                r#"<c:spPr>{}</c:spPr><c:marker><c:symbol val="none"/></c:marker>"#,
                line(x.color, x.dash, 19050)
            )),
            ChartKind::Bar => s.push_str(&format!(
                r#"<c:spPr><a:solidFill><a:srgbClr val="{c}"/></a:solidFill></c:spPr><c:invertIfNegative val="0"/>"#
            )),
        }
        match ch.kind {
            ChartKind::Scatter => s.push_str(&format!(
                r#"<c:xVal>{}</c:xVal><c:yVal>{}</c:yVal><c:smooth val="0"/>"#,
                num_src(sheet, &x.x),
                num_src(sheet, &x.y)
            )),
            ChartKind::Bar => s.push_str(&format!(
                r#"<c:cat>{}</c:cat><c:val>{}</c:val>"#,
                cat_src(sheet, &x.x, cat_text),
                num_src(sheet, &x.y)
            )),
        }
        s.push_str("</c:ser>");
    }
    match ch.kind {
        ChartKind::Scatter => s.push_str(r#"<c:axId val="1"/><c:axId val="2"/></c:scatterChart>"#),
        ChartKind::Bar => {
            s.push_str(r#"<c:gapWidth val="50"/><c:axId val="1"/><c:axId val="2"/></c:barChart>"#)
        }
    }
    let xtag = if ch.kind == ChartKind::Bar {
        "catAx"
    } else {
        "valAx"
    };
    s.push_str(&axis(xtag, 1, "b", 2, &ch.x, false));
    s.push_str(&axis("valAx", 2, "l", 1, &ch.y, true));
    s.push_str("</c:plotArea>");
    if ch.legend && ch.series.iter().any(|x| x.legend) {
        s.push_str(r#"<c:legend><c:legendPos val="r"/>"#);
        for (i, _) in ch.series.iter().enumerate().filter(|(_, x)| !x.legend) {
            s.push_str(&format!(
                r#"<c:legendEntry><c:idx val="{i}"/><c:delete val="1"/></c:legendEntry>"#
            ));
        }
        s.push_str(r#"<c:overlay val="0"/></c:legend>"#);
    }
    s.push_str(r#"<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart><c:spPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:ln><a:noFill/></a:ln></c:spPr></c:chartSpace>"#);
    s
}
