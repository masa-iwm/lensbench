//! Excel のブック（.xlsx）を書く（読み込みは持たない）。系のまとめの書き出しの入れ物。
//!
//! [`Sheet`] にセルの値（数・真偽・文字）と書式（見出し・題）、固定する行と列、PNG の図、セルを参照するグラフ（[`Chart`]）を
//! 置き、[`write`] で 1 冊にする。
//! 数は値として全桁で書き、列の幅は中身の字の数から決める。入れ物は無圧縮の zip（[`lensbench_core::zip`]）

use lensbench_core::zip::{Zip, ZIP_LIMITS};

mod chart;
pub use chart::{Chart, ChartAxis, ChartKind, ChartSeries, Dash, Range};

/// セルの値
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Empty,
    Num(f64),
    Bool(bool),
    Text(String),
}

impl From<f64> for Val {
    /// 無限・NaN は表計算に無いので文字（∞・NaN）に
    fn from(x: f64) -> Val {
        if x.is_finite() {
            Val::Num(x)
        } else if x.is_nan() {
            Val::Text("NaN".into())
        } else if x > 0.0 {
            Val::Text("∞".into())
        } else {
            Val::Text("-∞".into())
        }
    }
}

impl From<usize> for Val {
    fn from(x: usize) -> Val {
        Val::Num(x as f64)
    }
}

impl From<bool> for Val {
    fn from(b: bool) -> Val {
        Val::Bool(b)
    }
}

impl From<&str> for Val {
    fn from(t: &str) -> Val {
        if t.is_empty() {
            Val::Empty
        } else {
            Val::Text(t.into())
        }
    }
}

impl From<String> for Val {
    fn from(t: String) -> Val {
        if t.is_empty() {
            Val::Empty
        } else {
            Val::Text(t)
        }
    }
}

/// セルの書式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Plain,
    /// 表の見出し（太字、薄い地）
    Head,
    /// 節の題（太字、大きめ）
    Title,
    /// 太字（名前と値の表の名前など）
    Bold,
}

impl Style {
    fn id(self) -> u8 {
        match self {
            Style::Plain => 0,
            Style::Head => 1,
            Style::Title => 2,
            Style::Bold => 3,
        }
    }
}

/// 図（PNG）。左上をセル (row, col) から右へ dx 点の所に置き、幅・高さは画面の点（px）。caption があれば
/// 置き場の行に字の枠（高さ [`CAPTION`] 点）を置き、図は次の行から
#[derive(Debug, Clone)]
pub struct Picture {
    pub row: usize,
    pub col: usize,
    pub dx: u32,
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
    pub caption: String,
}

/// 図の見出しの字の枠の高さ（点）
pub const CAPTION: u32 = 22;

/// シート 1 枚
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    /// シートの名前（Excel の決まりに合わせて [`write`] が直す）
    pub name: String,
    cells: Vec<Vec<(Val, Style)>>,
    /// 固定する上の行の数・左の列の数
    pub freeze: (usize, usize),
    /// 列の幅の上限（字の数）
    pub max_width: usize,
    pub pictures: Vec<Picture>,
    pub charts: Vec<Chart>,
}

impl Sheet {
    pub fn new(name: impl Into<String>) -> Sheet {
        Sheet {
            name: name.into(),
            max_width: 50,
            ..Sheet::default()
        }
    }

    /// 行の数
    pub fn rows(&self) -> usize {
        self.cells.len()
    }

    /// セル (row, col) に値を置く（0 始まり）
    pub fn set(&mut self, row: usize, col: usize, v: impl Into<Val>, style: Style) {
        if self.cells.len() <= row {
            self.cells.resize(row + 1, Vec::new());
        }
        let r = &mut self.cells[row];
        if r.len() <= col {
            r.resize(col + 1, (Val::Empty, Style::Plain));
        }
        r[col] = (v.into(), style);
    }

    /// 下に 1 行足す
    pub fn push(&mut self, row: Vec<(Val, Style)>) {
        self.cells.push(row);
    }

    /// 下に節の題を足す
    pub fn title(&mut self, t: impl Into<String>) {
        self.push(vec![(Val::from(t.into()), Style::Title)]);
    }

    /// 下に表を足す（見出しの行と値の行）
    pub fn table(&mut self, head: &[String], rows: Vec<Vec<Val>>) {
        self.push(
            head.iter()
                .map(|h| (Val::from(h.as_str()), Style::Head))
                .collect(),
        );
        for r in rows {
            self.push(r.into_iter().map(|v| (v, Style::Plain)).collect());
        }
    }

    /// 下に名前と値の 2 列の表を足す
    pub fn key_values(&mut self, rows: Vec<(String, Val)>) {
        for (k, v) in rows {
            self.push(vec![(Val::from(k), Style::Bold), (v, Style::Plain)]);
        }
    }

    /// セル (row, col) の値（無ければ空）
    pub fn get(&self, row: usize, col: usize) -> &Val {
        self.cells
            .get(row)
            .and_then(|r| r.get(col))
            .map_or(&Val::Empty, |c| &c.0)
    }

    /// 空の行を足す
    pub fn gap(&mut self) {
        self.push(Vec::new());
    }
}

/// シートの並びを 1 冊の .xlsx の中身に
pub fn write(sheets: &[Sheet]) -> Vec<u8> {
    let names = sheet_names(sheets);
    let mut parts: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), content_types(sheets).into()),
        ("_rels/.rels".into(), ROOT_RELS.into()),
        ("xl/workbook.xml".into(), workbook(&names).into()),
        (
            "xl/_rels/workbook.xml.rels".into(),
            workbook_rels(sheets.len()).into(),
        ),
        ("xl/styles.xml".into(), STYLES.into()),
    ];
    let (mut img, mut cht) = (0, 0);
    for (k, s) in sheets.iter().enumerate() {
        let n = k + 1;
        parts.push((format!("xl/worksheets/sheet{n}.xml"), sheet_xml(s).into()));
        if s.pictures.is_empty() && s.charts.is_empty() {
            continue;
        }
        parts.push((
            format!("xl/worksheets/_rels/sheet{n}.xml.rels"),
            format!(
                r#"{XML}<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{DOC_REL}/drawing" Target="../drawings/drawing{n}.xml"/></Relationships>"#
            )
            .into(),
        ));
        // 図は rId1 …、グラフはその後
        let mut rels = String::new();
        for (j, p) in s.pictures.iter().enumerate() {
            img += 1;
            rels.push_str(&format!(
                r#"<Relationship Id="rId{}" Type="{DOC_REL}/image" Target="../media/image{img}.png"/>"#,
                j + 1
            ));
            parts.push((format!("xl/media/image{img}.png"), p.png.clone()));
        }
        for (j, c) in s.charts.iter().enumerate() {
            cht += 1;
            rels.push_str(&format!(
                r#"<Relationship Id="rId{}" Type="{DOC_REL}/chart" Target="../charts/chart{cht}.xml"/>"#,
                s.pictures.len() + j + 1
            ));
            let text = match &c.series.first().map(|x| &x.x) {
                Some(Range::Cells { col, rows }) => {
                    (rows[0]..=rows[1]).any(|r| matches!(s.get(r, *col), Val::Text(_)))
                }
                _ => false,
            };
            parts.push((
                format!("xl/charts/chart{cht}.xml"),
                chart::chart_xml(c, &names[k], text).into(),
            ));
        }
        parts.push((
            format!("xl/drawings/_rels/drawing{n}.xml.rels"),
            format!(r#"{XML}<Relationships xmlns="{PKG_REL}">{rels}</Relationships>"#).into(),
        ));
        parts.push((format!("xl/drawings/drawing{n}.xml"), drawing(s).into()));
    }
    let mut out = Vec::new();
    let mut z = Zip::new(ZIP_LIMITS);
    for (name, body) in &parts {
        // Vec への書き込みは失敗しない
        z.add(&mut out, name, &[body]).expect("write to memory");
    }
    z.finish(&mut out).expect("write to memory");
    out
}

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const DOC_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// シートの名前を Excel の決まりに（31 字まで、`[]:*?/\` を除く、空なら Sheet N、重なれば (2) …）
fn sheet_names(sheets: &[Sheet]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (k, s) in sheets.iter().enumerate() {
        let base: String = s
            .name
            .chars()
            .filter(|c| !"[]:*?/\\".contains(*c))
            .collect::<String>()
            .trim_matches(['\'', ' '])
            .chars()
            .take(31)
            .collect::<String>()
            .trim_end_matches(['\'', ' '])
            .to_string();
        let base = if base.is_empty() {
            format!("Sheet{}", k + 1)
        } else {
            base
        };
        let mut name = base.clone();
        let mut i = 2;
        while out.iter().any(|n| n.to_lowercase() == name.to_lowercase()) {
            let tail = format!(" ({i})");
            let keep = 31 - tail.chars().count();
            // 切った末尾の ' と空白は残さない（シート名の端に置けない）
            name = base
                .chars()
                .take(keep)
                .collect::<String>()
                .trim_end_matches(['\'', ' '])
                .to_string()
                + &tail;
            i += 1;
        }
        out.push(name);
    }
    out
}

fn content_types(sheets: &[Sheet]) -> String {
    let mut s = format!(
        r#"{XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#
    );
    for (k, sh) in sheets.iter().enumerate() {
        let n = k + 1;
        s.push_str(&format!(r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
        if !sh.pictures.is_empty() || !sh.charts.is_empty() {
            s.push_str(&format!(r#"<Override PartName="/xl/drawings/drawing{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>"#));
        }
    }
    for k in 1..=sheets.iter().map(|x| x.charts.len()).sum::<usize>() {
        s.push_str(&format!(r#"<Override PartName="/xl/charts/chart{k}.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>"#));
    }
    s.push_str("</Types>");
    s
}

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;

fn workbook(names: &[String]) -> String {
    let mut s = format!(r#"{XML}<workbook xmlns="{MAIN}" xmlns:r="{DOC_REL}"><sheets>"#);
    for (k, n) in names.iter().enumerate() {
        s.push_str(&format!(
            r#"<sheet name="{}" sheetId="{}" r:id="rId{}"/>"#,
            escape(n),
            k + 1,
            k + 1
        ));
    }
    s.push_str("</sheets></workbook>");
    s
}

fn workbook_rels(n: usize) -> String {
    let mut s = format!(r#"{XML}<Relationships xmlns="{PKG_REL}">"#);
    for k in 1..=n {
        s.push_str(&format!(
            r#"<Relationship Id="rId{k}" Type="{DOC_REL}/worksheet" Target="worksheets/sheet{k}.xml"/>"#
        ));
    }
    s.push_str(&format!(
        r#"<Relationship Id="rId{}" Type="{DOC_REL}/styles" Target="styles.xml"/></Relationships>"#,
        n + 1
    ));
    s
}

/// 書式: 0 ふつう、1 見出し（太字・薄い地）、2 題（太字・大きめ）、3 太字（[`Style::id`]）
const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="3"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font><font><b/><sz val="11"/><name val="Calibri"/><family val="2"/></font><font><b/><sz val="13"/><name val="Calibri"/><family val="2"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFDDEBF7"/><bgColor indexed="64"/></patternFill></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="2" borderId="0" xfId="0" applyFont="1" applyFill="1"/><xf numFmtId="0" fontId="2" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#;

/// シートの XML
fn sheet_xml(sh: &Sheet) -> String {
    let cols = sh.cells.iter().map(Vec::len).max().unwrap_or(0);
    let mut s = format!(r#"{XML}<worksheet xmlns="{MAIN}" xmlns:r="{DOC_REL}">"#);
    if cols > 0 {
        s.push_str(&format!(
            "<dimension ref=\"A1:{}\"/>",
            cell_ref(sh.cells.len().saturating_sub(1), cols - 1)
        ));
    }
    let (fr, fc) = sh.freeze;
    if fr > 0 || fc > 0 {
        let pane = match (fr > 0, fc > 0) {
            (true, true) => "bottomRight",
            (true, false) => "bottomLeft",
            _ => "topRight",
        };
        let split = match (fr > 0, fc > 0) {
            (true, true) => format!("xSplit=\"{fc}\" ySplit=\"{fr}\""),
            (true, false) => format!("ySplit=\"{fr}\""),
            _ => format!("xSplit=\"{fc}\""),
        };
        s.push_str(&format!(
            r#"<sheetViews><sheetView workbookViewId="0"><pane {split} topLeftCell="{}" activePane="{pane}" state="frozen"/></sheetView></sheetViews>"#,
            cell_ref(fr, fc)
        ));
    }
    if cols > 0 {
        s.push_str("<cols>");
        for (c, w) in col_widths(sh).into_iter().enumerate() {
            s.push_str(&format!(
                "<col min=\"{n}\" max=\"{n}\" width=\"{w}\" customWidth=\"1\"/>",
                n = c + 1
            ));
        }
        s.push_str("</cols>");
    }
    s.push_str("<sheetData>");
    for (r, row) in sh.cells.iter().enumerate() {
        if row.iter().all(|(v, _)| *v == Val::Empty) {
            continue;
        }
        s.push_str(&format!("<row r=\"{}\">", r + 1));
        for (c, (v, st)) in row.iter().enumerate() {
            let at = cell_ref(r, c);
            let style = match st.id() {
                0 => String::new(),
                k => format!(" s=\"{k}\""),
            };
            match v {
                Val::Empty if style.is_empty() => {}
                Val::Empty => s.push_str(&format!("<c r=\"{at}\"{style}/>")),
                Val::Num(x) => s.push_str(&format!("<c r=\"{at}\"{style}><v>{}</v></c>", num(*x))),
                Val::Bool(b) => s.push_str(&format!(
                    "<c r=\"{at}\"{style} t=\"b\"><v>{}</v></c>",
                    u8::from(*b)
                )),
                Val::Text(t) => s.push_str(&format!(
                    "<c r=\"{at}\"{style} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                    // セルの字は 32,767 字まで（超えるとブックが開けない）
                    escape(&t.chars().take(MAX_CELL_CHARS).collect::<String>())
                )),
            }
        }
        s.push_str("</row>");
    }
    s.push_str("</sheetData>");
    if !sh.pictures.is_empty() || !sh.charts.is_empty() {
        s.push_str(r#"<drawing r:id="rId1"/>"#);
    }
    s.push_str("</worksheet>");
    s
}

/// 列の幅（字の数）。中身の字の数から、上限は [`Sheet::max_width`]
fn col_widths(sh: &Sheet) -> Vec<usize> {
    let cols = sh.cells.iter().map(Vec::len).max().unwrap_or(0);
    (0..cols)
        .map(|c| {
            // 題は隣の列へはみ出して見えるので幅に数えない
            let w = sh
                .cells
                .iter()
                .filter_map(|r| r.get(c))
                .filter(|(_, st)| *st != Style::Title)
                .map(|(v, _)| width(v))
                .max()
                .unwrap_or(0);
            (w + 2).clamp(8, sh.max_width.max(8))
        })
        .collect()
}

/// セル (row, col) から右へ dx 点の所の置き場の左上（列は幅の字の数 w を 7w + 5 点と見る。幅の無い列は 64 点）
fn from(widths: &[usize], row: usize, col: usize, dx: u32) -> String {
    let (mut c, mut dx) = (col, u64::from(dx));
    loop {
        let px = widths.get(c).map_or(64, |w| *w as u64 * 7 + 5);
        if dx < px {
            break;
        }
        dx -= px;
        c += 1;
    }
    format!(
        "<xdr:from><xdr:col>{c}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>",
        dx * 9525
    )
}

/// 図とグラフの置き場（左上のセルと大きさ）
fn drawing(sh: &Sheet) -> String {
    let widths = col_widths(sh);
    let mut s = format!(
        r#"{XML}<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{DOC_REL}">"#
    );
    // 1 px = 9525 EMU
    // 見出しの字の枠の id はグラフの後から
    let mut shape = sh.pictures.len() + sh.charts.len();
    for (j, p) in sh.pictures.iter().enumerate() {
        let id = j + 1;
        let cx = u64::from(p.width) * 9525;
        let cy = u64::from(p.height) * 9525;
        // 見出しは置き場の行に、図は次の行から
        let mut down = 0;
        if !p.caption.is_empty() {
            shape += 1;
            down = 1;
            let off = u64::from(CAPTION) * 9525;
            s.push_str(&format!(
                r#"<xdr:oneCellAnchor>{}<xdr:ext cx="{cx}" cy="{off}"/><xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="{shape}" name="Caption {shape}"/><xdr:cNvSpPr txBox="1"/></xdr:nvSpPr><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{off}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></xdr:spPr><xdr:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1100" b="1"><a:latin typeface="Calibri"/></a:rPr><a:t>{}</a:t></a:r></a:p></xdr:txBody></xdr:sp><xdr:clientData/></xdr:oneCellAnchor>"#,
                from(&widths, p.row, p.col, p.dx),
                escape(&p.caption)
            ));
        }
        s.push_str(&format!(
            r#"<xdr:oneCellAnchor>{}<xdr:ext cx="{cx}" cy="{cy}"/><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{id}" name="Picture {id}"/><xdr:cNvPicPr><a:picLocks noChangeAspect="1"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId{id}"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic><xdr:clientData/></xdr:oneCellAnchor>"#,
            from(&widths, p.row + down, p.col, p.dx),
        ));
    }
    for (j, c) in sh.charts.iter().enumerate() {
        let id = sh.pictures.len() + j + 1;
        s.push_str(&format!(
            r#"<xdr:oneCellAnchor>{}<xdr:ext cx="{cx}" cy="{cy}"/><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="{id}" name="Chart {id}"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId{id}"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:oneCellAnchor>"#,
            from(&widths, c.row, c.col, c.dx),
            cx = u64::from(c.width) * 9525,
            cy = u64::from(c.height) * 9525,
        ));
    }
    s.push_str("</xdr:wsDr>");
    s
}

/// 数を読み戻すと同じ値になる最短の字に（とても小さい・大きい数は指数で）
fn num(x: f64) -> String {
    let a = x.abs();
    if a != 0.0 && !(1e-5..1e15).contains(&a) {
        format!("{x:e}")
    } else {
        format!("{x}")
    }
}

/// 0 始まりの行・列のセルの名前（A1、B2、…、AA1）
fn cell_ref(r: usize, c: usize) -> String {
    let mut n = c + 1;
    let mut col = Vec::new();
    while n > 0 {
        n -= 1;
        col.push(b'A' + (n % 26) as u8);
        n /= 26;
    }
    col.reverse();
    format!("{}{}", String::from_utf8(col).unwrap_or_default(), r + 1)
}

/// 列の幅で数える字の数（全角は 2、数は 12 桁まで）
fn width(v: &Val) -> usize {
    match v {
        Val::Empty => 0,
        Val::Bool(_) => 5,
        Val::Num(x) => num(*x).len().min(12),
        Val::Text(t) => t
            .lines()
            .map(|l| {
                l.chars()
                    .map(|c| if (c as u32) < 0x1100 { 1 } else { 2 })
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(0),
    }
}

/// Excel のセル 1 つの字の数の上限
const MAX_CELL_CHARS: usize = 32_767;

/// XML の字に（`&<>"` と CR を逃がし、XML に置けない制御文字は除く）
fn escape(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    for ch in t.chars() {
        match ch {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            // CR は読み手が LF に揃えるので文字の参照で残す
            '\r' => s.push_str("&#13;"),
            '\t' | '\n' => s.push(ch),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => s.push(c),
        }
    }
    s
}

#[doc(hidden)]
pub mod testing {
    //! 試験から内側の決まりを確かめる口
    pub fn cell_ref(r: usize, c: usize) -> String {
        super::cell_ref(r, c)
    }
    pub fn num(x: f64) -> String {
        super::num(x)
    }
    pub fn escape(t: &str) -> String {
        super::escape(t)
    }
    pub fn sheet_names(names: &[&str]) -> Vec<String> {
        let s: Vec<super::Sheet> = names.iter().map(|n| super::Sheet::new(*n)).collect();
        super::sheet_names(&s)
    }
}
