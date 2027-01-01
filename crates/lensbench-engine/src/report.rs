//! 系のレポート（HTML）と系のまとめの Excel のブック（xlsx）: 処方・玉・カタログ品・基点・レイアウトと主な解析を
//! 1 つの文書にまとめる。中身は 1 つ（build）で、HTML は桁を整えた字、xlsx は値を全桁で書く。
//!
//! HTML は 1 つのファイルで完結する（図は中に書いた SVG、外の CSS・スクリプトなし）。ブラウザーの印刷で PDF にできる
//! （A4 縦の印刷の CSS）。xlsx は節ごとのシート（概要に系のデータ・視野・波長とレイアウトの図、状態が 2 つ以上なら
//! 状態ごとの値）。見出し・表の名前は文言の言語（[`lensbench_core::i18n`]）で書く。
//! CLI の `report`・serve の `report`・GUI のメニューから使う

pub mod drawing;
pub mod plot;

mod book;
mod figsheet;
mod folders;
mod states;
pub use book::{is_xlsx, state_label, states_of, states_sel, xlsx, Book, States};
#[doc(hidden)]
pub use figsheet::figure as figure_sheet;

use std::fmt::Write as _;

use lensbench_analysis::defs::{PrescriptionOut, SpotOut};
use lensbench_analysis::figure::FigureCx;
use lensbench_analysis::Cx;
use lensbench_core::i18n::tr;
use lensbench_core::{Result, System};
use lensbench_export::xlsx::Val;
use lensbench_export::{d2, scene};
use serde_json::{json, Value};

use plot::esc;

/// プロジェクトのカタログの玉 1 つ（ブロック）
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogPart {
    /// ブロックの id（無ければ空）
    pub id: String,
    pub vendor: String,
    pub part: String,
    /// 裏返して置いた
    pub reversed: bool,
    /// 系の面の範囲 [最初, 最後]（id の無いブロックは空）
    pub spans: Vec<[usize; 2]>,
}

/// プロジェクトのカタログの玉（ブロックの並び、群の中も）と、その系の面の範囲（`blocks` は展開の
/// [`lensbench_project::BlockSpans`]）
pub fn catalog_parts(
    p: &lensbench_project::Project,
    blocks: &[lensbench_project::BlockSpans],
) -> Vec<CatalogPart> {
    use lensbench_project::{Block, LensSource};
    fn walk(v: &[Block], blocks: &[lensbench_project::BlockSpans], out: &mut Vec<CatalogPart>) {
        for b in v {
            match b {
                Block::Lens {
                    id,
                    source: LensSource::Catalog { vendor, part },
                    reversed,
                    ..
                } => out.push(CatalogPart {
                    id: id.clone(),
                    vendor: vendor.clone(),
                    part: part.clone(),
                    reversed: *reversed,
                    spans: blocks
                        .iter()
                        .find(|x| !id.is_empty() && x.id == *id)
                        .map(|x| x.forward.clone())
                        .unwrap_or_default(),
                }),
                Block::Group { blocks: inner, .. } => walk(inner, blocks, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.blocks, blocks, &mut out);
    out
}

/// レポートの設定
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// 題（空なら系の名前、それも無ければファイルの名前）
    pub title: String,
    /// 系のファイル（表紙には名前だけを書く。フォルダには PC の利用者の名前が入りうる）
    pub source: String,
    /// 作った日（表紙に書く。空なら書かない）
    pub date: String,
    /// 解析の図を省く（並びの解析の項目も外す）
    pub no_analyses: bool,
    /// 載せる解析の図（解析の名前の順、`spot` も。拡張の解析も図の記述があれば）。空なら [`DEFAULT_ANALYSES`]。
    /// 並び（layout）があれば使わない
    pub analyses: Vec<String>,
    /// 節（xlsx のシート）の並び。None なら既定の並びに analyses の解析
    pub layout: Option<ReportLayout>,
    /// レイアウトの断面図の注記（CLI の `layout --notes` と同じ）
    pub layout_notes: crate::layout::NoteSel,
    /// 書き出す系の状態・構成の名前（xlsx の要約に書く。[`state_label`]）
    pub state: String,
}

pub use lensbench_project::report_layout::{ReportItem, ReportLayout, DEFAULT_ANALYSES};

impl Options {
    /// 使う並び（layout、無ければ既定の並びに analyses。no_analyses なら解析を外す）
    pub fn layout(&self) -> ReportLayout {
        let l = self
            .layout
            .clone()
            .unwrap_or_else(|| ReportLayout::with_analyses(&self.analyses));
        if self.no_analyses {
            l.without_analyses()
        } else {
            l
        }
    }
}

/// プロジェクトの `design.report` の並び（無ければ None、読めなければ理由）
pub fn project_layout(
    p: Option<&lensbench_project::Project>,
) -> std::result::Result<Option<ReportLayout>, String> {
    match p.and_then(|p| p.design.report.as_ref()) {
        Some(v) => ReportLayout::from_value(v)
            .map(Some)
            .map_err(|e| format!("design.report: {e}")),
        None => Ok(None),
    }
}

/// 並びの解析をどれもレポートに載せられるか（[`check_analysis`]）。載せられなければ理由
pub fn check_layout(l: &ReportLayout) -> std::result::Result<(), String> {
    for it in &l.items {
        if let ReportItem::Analysis(a) = it {
            check_analysis(&a.name)?;
        }
    }
    Ok(())
}

/// 解析 name をレポートに載せられるか（スポットか、図の記述を作る解析）。載せられなければ理由
pub fn check_analysis(name: &str) -> std::result::Result<(), String> {
    if name == "spot" {
        return Ok(());
    }
    match crate::analyses().get(name) {
        Some(d) if d.has_figure() => Ok(()),
        Some(_) => Err(format!("{name} has no figure for the report")),
        None => Err(format!("no analysis {name} (see plugins for the list)")),
    }
}

/// できたレポート
#[derive(Debug, Clone)]
pub struct Report {
    pub html: String,
    /// 書けなかった節など（レポートの中にも書く）
    pub notes: Vec<String>,
}

/// 今日の日付（利用者の時間帯、YYYY-MM-DD）
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// 数の表の文字（有効数字 sig 桁、無限・NaN は印）
#[doc(hidden)]
pub fn num(v: f64, sig: usize) -> String {
    if v.is_nan() {
        return "—".into();
    }
    if v.is_infinite() {
        return if v > 0.0 {
            "∞".into()
        } else {
            "−∞".into()
        };
    }
    // 丸め誤差の 0（像面にある焦点など）は 0 と書く
    if v.abs() < 1e-10 {
        return "0".into();
    }
    let mag = v.abs().log10().floor() as i32;
    if !(-4..=7).contains(&mag) {
        return format!("{v:.*e}", sig.saturating_sub(1));
    }
    let d = (sig as i32 - 1 - mag).max(0) as usize;
    let s = format!("{v:.d$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// 長さの文字（小数 4 桁まで）
#[doc(hidden)]
pub fn len(v: f64) -> String {
    if !v.is_finite() {
        return num(v, 6);
    }
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}

/// 表のセル: 見せる字（HTML、桁を整えたもの）と値（xlsx、全桁）
#[derive(Debug, Clone)]
struct C {
    shown: String,
    val: Val,
}

/// 数（有効数字 sig 桁で見せる）。無限・NaN は値も見せる字（∞・—）
fn cn(v: f64, sig: usize) -> C {
    num_cell(v, num(v, sig))
}

/// 長さ（小数 4 桁まで見せる）
fn cl(v: f64) -> C {
    num_cell(v, len(v))
}

fn num_cell(v: f64, shown: String) -> C {
    C {
        val: if v.is_finite() {
            Val::Num(v)
        } else {
            Val::from(shown.as_str())
        },
        shown,
    }
}

/// 文字
fn ct(t: impl Into<String>) -> C {
    let shown = t.into();
    C {
        val: Val::from(shown.as_str()),
        shown,
    }
}

/// 番号・個数
fn ci(k: usize) -> C {
    C {
        shown: k.to_string(),
        val: Val::from(k),
    }
}

/// 節の中身 1 つ
#[derive(Debug, Clone)]
enum Item {
    /// 名前と値の 2 列の表
    Kv(Vec<(String, C)>),
    /// 表（wrap なら横に流れる枠に入れる）
    Table {
        head: Vec<String>,
        rows: Vec<Vec<C>>,
        wrap: bool,
    },
    /// 文 1 段
    Para(String),
    /// 図など HTML にだけ書くもの（そのまま）
    Html(String),
    /// レイアウトの断面図: HTML には svg を、xlsx には同じ注記の PNG を
    Layout {
        svg: String,
        notes: crate::layout::NoteSel,
    },
    /// 解析の図: HTML には html をそのまま、xlsx には図の記述からグラフと値の表を
    Figure {
        html: String,
        fig: Box<lensbench_analysis::figure::Figure>,
    },
    /// 注意の並び
    Notes(Vec<String>),
}

fn table(head: Vec<String>, rows: Vec<Vec<C>>) -> Item {
    Item::Table {
        head,
        rows,
        wrap: false,
    }
}

/// 節（HTML の見出し 1 つ、xlsx のシート）
#[derive(Debug, Clone)]
struct Section {
    id: String,
    title: String,
    items: Vec<Item>,
}

impl Section {
    fn new(id: &str, title: String) -> Section {
        Section {
            id: id.into(),
            title,
            items: Vec::new(),
        }
    }
}

/// レポートの中身（HTML と xlsx が同じものを書く）
struct Doc {
    title: String,
    /// ファイル・日付・版（名前と値）
    meta: Vec<(String, String)>,
    sections: Vec<Section>,
    /// 書けなかった節など
    notes: Vec<String>,
}

fn html_table(o: &mut String, head: &[String], rows: &[Vec<C>]) {
    o.push_str("<table><thead><tr>");
    for h in head {
        let _ = write!(o, "<th>{}</th>", esc(h));
    }
    o.push_str("</tr></thead><tbody>");
    for r in rows {
        o.push_str("<tr>");
        for c in r {
            let _ = write!(o, "<td>{}</td>", esc(&c.shown));
        }
        o.push_str("</tr>");
    }
    o.push_str("</tbody></table>\n");
}

fn html_item(o: &mut String, it: &Item) {
    match it {
        Item::Kv(rows) => {
            o.push_str(r#"<table class="kv"><tbody>"#);
            for (k, v) in rows {
                let _ = write!(o, "<tr><th>{}</th><td>{}</td></tr>", esc(k), esc(&v.shown));
            }
            o.push_str("</tbody></table>\n");
        }
        Item::Table { head, rows, wrap } => {
            if *wrap {
                o.push_str(r#"<div class="wrap">"#);
            }
            html_table(o, head, rows);
            if *wrap {
                o.push_str("</div>");
            }
        }
        Item::Para(t) => {
            let _ = writeln!(o, "<p>{}</p>", esc(t));
        }
        Item::Html(h) | Item::Figure { html: h, .. } => o.push_str(h),
        Item::Layout { svg, .. } => {
            let _ = writeln!(o, "<figure class=\"layout\">{svg}</figure>");
        }
        Item::Notes(v) => {
            o.push_str(r#"<ul class="notes">"#);
            for w in v {
                let _ = write!(o, "<li>{}</li>", esc(&folders::strip(w)));
            }
            o.push_str("</ul>\n");
        }
    }
}

fn h2(o: &mut String, id: &str, t: &str) {
    let _ = writeln!(o, r#"<h2 id="{id}">{}</h2>"#, esc(t));
}
const CSS: &str = r#"
:root { color-scheme: light; }
body { font-family: "Segoe UI", "Hiragino Sans", "Noto Sans JP", sans-serif; font-size: 13px; color: #111;
  background: #fff; max-width: 1000px; margin: 0 auto; padding: 16px; }
h1 { font-size: 22px; margin: 0 0 4px; }
h2 { font-size: 16px; border-bottom: 1px solid #999; margin: 24px 0 8px; padding-bottom: 2px; }
.meta { color: #555; margin-bottom: 12px; }
table { border-collapse: collapse; margin: 4px 0 12px; font-variant-numeric: tabular-nums; }
th, td { border: 1px solid #bbb; padding: 2px 6px; text-align: right; white-space: nowrap; }
th { background: #f0f0f0; }
td:first-child, th:first-child { text-align: left; }
table.kv th { text-align: left; font-weight: normal; }
.wrap { overflow-x: auto; }
figure { margin: 8px 0 16px; }
figure svg { width: 100%; height: auto; }
.notes { color: #8a5a00; }
.pair { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
@media (max-width: 640px) { .pair { grid-template-columns: 1fr; } }
nav ol { columns: 2; margin: 4px 0; }
@page { size: A4 portrait; margin: 12mm; }
@media print {
  body { max-width: none; padding: 0; font-size: 10px; }
  nav { display: none; }
  h2 { break-after: avoid; }
  figure, table { break-inside: avoid; }
  .wrap { overflow: visible; }
}
"#;

/// 部品表の種類の名前（訳す元の英語）
fn kind_label(kind: &str) -> &str {
    match kind {
        "lens" => "Lens",
        "mirror" => "Mirror",
        "splitter" => "Beam splitter",
        "polarizer" => "Polarizer",
        "waveplate" => "Waveplate",
        "window" => "Window",
        "filter" => "Filter",
        "prism" => "Prism",
        "detector" => "Detector",
        "camera" => "Camera",
        "source" => "Light source",
        "paraxial" => "Paraxial lens",
        "assembly" => "Imported system",
        "tube" => "Lens tube",
        "cage_plate" => "Cage plate",
        "mount" => "Mount",
        "rod" => "Rod",
        "spacer" => "Spacer",
        "retaining_ring" => "Retaining ring",
        "adapter" => "Adapter",
        _ => "Other",
    }
}

/// 系 cx のレポートの HTML（cx の系の読み方は、状態・光束を別に読む解析が使う）。placed はプロジェクトの部品表の置いた品ごとの行（[`crate::defs::bom::placements`]。.zmx などは空）。
/// states は状態（.zmx は構成）ごとの系と名前（[`states_of`]）で、2 つ以上なら状態の節を書く
pub fn html(
    cx: &Cx<'_>,
    placed: &[crate::defs::bom::BomRow],
    o: &Options,
    states: &States,
) -> Result<Report> {
    let d = build(cx, placed, o, states)?;
    let mut body = String::new();
    let _ = writeln!(body, "<h1>{}</h1>", esc(&d.title));
    let meta: Vec<String> = d
        .meta
        .iter()
        .map(|(k, v)| {
            if k.is_empty() {
                v.clone()
            } else {
                format!("{k}: {v}")
            }
        })
        .collect();
    let _ = writeln!(
        body,
        r#"<div class="meta">{}</div>"#,
        esc(&meta.join(" · "))
    );
    // 目次（注意の節は除く）
    body.push_str("<nav><ol>");
    for x in d.sections.iter().filter(|x| x.id != "notes") {
        let _ = write!(
            body,
            r##"<li><a href="#{}">{}</a></li>"##,
            x.id,
            esc(&x.title)
        );
    }
    body.push_str("</ol></nav>\n");
    for x in &d.sections {
        h2(&mut body, &x.id, &x.title);
        let paged = (x.id == "states").then(|| states::paged(&x.items));
        for it in paged.as_ref().unwrap_or(&x.items) {
            html_item(&mut body, it);
        }
    }
    let lang = if lensbench_core::i18n::is_ja() {
        "ja"
    } else {
        "en"
    };
    let html = format!(
        "<!doctype html>\n<html lang=\"{lang}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"generator\" content=\"lensbench {}\">\n<title>{}</title>\n<style>{CSS}</style>\n</head>\n<body>\n{body}</body>\n</html>\n",
        lensbench_core::VERSION,
        esc(&d.title)
    );
    Ok(Report {
        html,
        notes: d.notes,
    })
}

/// レポートの中身を作る
fn build(
    cx: &Cx<'_>,
    placed: &[crate::defs::bom::BomRow],
    o: &Options,
    states: &States,
) -> Result<Doc> {
    let parts = crate::defs::bom::parts(placed);
    let lay = o.layout();
    check_layout(&lay)?;
    let mut notes: Vec<String> = Vec::new();
    let a = crate::analyses();
    let s = cx.system;
    let run = |name: &str, p: Value| -> Result<lensbench_analysis::Typed> {
        let d = a.get(name).ok_or_else(|| format!("no analysis {name}"))?;
        d.run_typed(cx, &p)
    };
    let pr = run("prescription", json!({}))?;
    let pr: &PrescriptionOut = pr.get().ok_or("the prescription result has another type")?;
    let title = if !o.title.is_empty() {
        o.title.clone()
    } else if !s.name.is_empty() {
        s.name.clone()
    } else {
        std::path::Path::new(folders::name(&o.source))
            .file_stem()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr("System report"))
    };
    let mut meta = Vec::new();
    let file = folders::name(&o.source);
    if !file.is_empty() {
        meta.push((tr("File"), file.to_owned()));
    }
    if !o.date.is_empty() {
        meta.push((tr("Date"), o.date.clone()));
    }
    meta.push((
        String::new(),
        format!("lensbench {}", lensbench_core::VERSION),
    ));
    // 状態が 2 つ以上（か読めなかった）なら、状態の節のほかがどの状態の系か
    if states.as_ref().map_or(true, |(v, _)| v.len() > 1) {
        let st = if o.state.is_empty() {
            tr("none")
        } else {
            o.state.clone()
        };
        meta.push((tr("State"), st));
    }

    // 解析の図（目次に題が要るので先に作る）
    let mut analysis: Vec<Section> = Vec::new();
    for it in &lay.items {
        if let ReportItem::Analysis(lensbench_project::report_layout::AnalysisItem {
            name,
            params,
            title,
        }) = it
        {
            let mut sec = analysis_section(&mut notes, s, &run, name, params);
            // 途中の面での値を、系の像面の値と読まれないようにする。題を付けた節では図の上の 1 行
            let at = image_plane_text(params);
            if !title.is_empty() {
                sec.title = title.clone();
                if let Some(t) = at {
                    let line = format!("{}: {t}", tr("Image plane"));
                    sec.items.insert(0, Item::Para(line));
                }
            } else if let Some(t) = at {
                sec.title = format!("{} @ {t}", sec.title);
            }
            // 同じ解析を重ねたら目次の鍵に -2、-3 …
            let base = sec.id.clone();
            let mut k = 2;
            while analysis.iter().any(|x| x.id == sec.id) {
                sec.id = format!("{base}-{k}");
                k += 1;
            }
            analysis.push(sec);
        }
    }
    let mut secs: Vec<Section> = Vec::new();

    // 系の要約（要点の数とレイアウト。図が作れなければレイアウトだけ）
    let mut sec = Section::new("summary", tr("System summary"));
    match figure_of(s, &run, "system-summary", &Default::default()) {
        Ok((svg, ws, ..)) => {
            sec.items
                .push(Item::Html(format!("<figure>{svg}</figure>\n")));
            // 処方の注意（密度の無いガラスなど）は下の注意の節に出すので重ねない
            notes.extend(
                ws.into_iter()
                    .filter(|w| !pr.warnings.contains(w))
                    .map(|w| format!("system-summary: {w}")),
            );
        }
        Err(e) => {
            notes.push(format!("system-summary: {e}"));
            if !o.layout_notes.any() {
                match layout_svg(s, placed, o.layout_notes) {
                    Ok(svg) => sec
                        .items
                        .push(Item::Html(format!("<figure>{svg}</figure>\n"))),
                    Err(e) => notes.push(format!("layout: {e}")),
                }
            }
        }
    }
    // 注記つきの断面図（品の名前・型番、間隔の寸法）
    if o.layout_notes.any() {
        match layout_svg(s, placed, o.layout_notes) {
            Ok(svg) => sec.items.push(Item::Html(format!(
                "<figure class=\"layout\">{svg}</figure>\n"
            ))),
            Err(e) => notes.push(format!("layout: {e}")),
        }
    }
    secs.push(sec);

    // 系のデータ
    let g = &pr.general;
    let unit = &pr.unit;
    let mut kv: Vec<(String, C)> = vec![
        (tr("Surfaces"), ci(g.surfaces)),
        (tr("Stop surface"), ci(g.stop)),
        (
            format!("{} [{unit}]", tr("Effective focal length")),
            cn(g.effl, 7),
        ),
        (
            format!("{} [{unit}]", tr("Back focal length")),
            cn(g.bfl, 7),
        ),
        (
            format!("{} [{unit}]", tr("Total track")),
            cn(g.total_track, 7),
        ),
        (tr("Image space F/#"), cn(g.image_fno, 5)),
        (tr("Working F/#"), cn(g.wfno, 5)),
        (tr("Image space NA"), cn(g.image_na, 5)),
        (tr("Object space NA"), cn(g.object_na, 5)),
        (
            format!("{} [{unit}]", tr("Entrance pupil diameter")),
            cn(g.epd, 6),
        ),
        (
            format!("{} [{unit}]", tr("Entrance pupil position")),
            cn(g.enpp, 6),
        ),
        (
            format!("{} [{unit}]", tr("Exit pupil diameter")),
            cn(g.expd, 6),
        ),
        (
            format!("{} [{unit}]", tr("Exit pupil position")),
            cn(g.expp, 6),
        ),
        (
            format!("{} [{unit}]", tr(g.projection.image_height_name())),
            cn(g.paraxial_image_height, 6),
        ),
        (tr("Paraxial magnification"), cn(g.paraxial_mag, 6)),
        (tr("Angular magnification"), cn(g.angular_mag, 6)),
        (
            format!("{} [µm]", tr("Primary wavelength")),
            cn(g.primary_wavelength, 7),
        ),
        (
            tr("Field type"),
            ct(field_type_text(&g.field_type, &g.projection)),
        ),
        (tr("Maximum field"), cn(g.max_field, 6)),
        (format!("{} [°C]", tr("Temperature")), cn(g.temperature, 4)),
        (format!("{} [atm]", tr("Pressure")), cn(g.pressure, 4)),
    ];
    // 円筒・アナモルフィックの系（上の行は Y-Z 面）
    if let Some(f) = g.effl_x {
        let name = tr("Effective focal length (X-Z plane)");
        kv.insert(3, (format!("{name} [{unit}]"), cn(f, 7)));
    }
    if pr.total_mass.is_finite() && pr.total_mass > 0.0 {
        kv.push((
            format!("{} [g]", tr("Total mass of the lenses")),
            cn(pr.total_mass, 4),
        ));
    }
    let mut sec = Section::new("general", tr("System data"));
    sec.items.push(Item::Kv(kv));
    secs.push(sec);

    // 視野と波長
    let mut sec = Section::new("fields", tr("Fields and wavelengths"));
    let rows: Vec<Vec<C>> = pr
        .fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            vec![
                ci(i + 1),
                cn(f.x, 6),
                cn(f.y, 6),
                cn(f.weight, 4),
                cn(f.vdx, 4),
                cn(f.vdy, 4),
                cn(f.vcx, 4),
                cn(f.vcy, 4),
            ]
        })
        .collect();
    sec.items.push(table(
        [tr("Field"), "X".into(), "Y".into(), tr("Weight")]
            .into_iter()
            .chain(["VDX", "VDY", "VCX", "VCY"].map(String::from))
            .collect(),
        rows,
    ));
    let rows: Vec<Vec<C>> = pr
        .wavelengths
        .iter()
        .enumerate()
        .map(|(i, w)| {
            // 番号は数のまま、主波長の印は別の列（xlsx でも消えない）
            let mark = if i + 1 == pr.primary { "*" } else { "" };
            vec![ci(i + 1), cn(w.wavelength, 7), cn(w.weight, 4), ct(mark)]
        })
        .collect();
    sec.items.push(table(
        vec![
            tr("Wavelength"),
            "λ [µm]".into(),
            tr("Weight"),
            tr("Primary"),
        ],
        rows,
    ));
    secs.push(sec);

    // 面
    let prim = pr.primary.saturating_sub(1);
    let rows: Vec<Vec<C>> = pr
        .surfaces
        .iter()
        .map(|x| {
            vec![
                ci(x.surf),
                ct(if x.stop { "STO" } else { "" }),
                ct(x.kind.clone()),
                ct(x.comment.clone()),
                cn(x.radius, 7),
                cl(x.thickness),
                ct(x.glass.clone()),
                x.index.get(prim).map_or(ct("—"), |n| cn(*n, 7)),
                cl(x.clear_diameter),
                cl(x.mech_diameter),
                cn(x.conic, 6),
                cl(x.edge[1]),
            ]
        })
        .collect();
    let mut sec = Section::new("surfaces", tr("Surfaces"));
    sec.items.push(Item::Table {
        head: vec![
            tr("Surface"),
            tr("Stop"),
            tr("Type"),
            tr("Comment"),
            tr("Radius"),
            tr("Thickness"),
            tr("Glass"),
            format!("n ({})", num(g.primary_wavelength, 6)),
            tr("Clear diameter"),
            tr("Mech diameter"),
            tr("Conic"),
            tr("Edge thickness"),
        ],
        rows,
        wrap: true,
    });
    // 非球面などの係数は面の種類ごとに違うので、ここでは書かない（要素の図面に書く）
    secs.push(sec);

    // 玉
    let mut sec = Section::new("lenses", tr("Lenses"));
    let part_of = |a: usize, b: usize| -> String {
        placed
            .iter()
            .filter(|p| p.origin == lensbench_project::bom::Origin::Catalog)
            .find(|p| p.spans.iter().any(|r| r[0] <= b && a <= r[1]))
            .map(|p| format!("{} {}", p.vendor, p.part))
            .unwrap_or_default()
    };
    let mut rows = Vec::new();
    if let Ok(els) = lensbench_core::elements::split(s) {
        let w = s.primary;
        for e in els
            .iter()
            .filter(|e| e.kind == lensbench_core::elements::Kind::Lens)
        {
            let (a, b) = (e.from, e.from + e.surfaces.len().saturating_sub(1));
            let p = part_of(a, b);
            rows.push(vec![
                ct(format!("{a}–{b}")),
                ct(e.materials().join(" / ")),
                match e.efl_x(w) {
                    Some(x) => ct(format!("{} (Y), {} (X)", num(e.efl(w), 7), num(x, 7))),
                    None => cn(e.efl(w), 7),
                },
                cl(e.length()),
                cl(2.0 * s.lens_radius(a)),
                ct(if p.is_empty() { tr("custom") } else { p }),
            ]);
        }
    }
    sec.items.push(table(
        vec![
            tr("Surfaces"),
            tr("Glass"),
            format!("{} [{unit}]", tr("Focal length")),
            format!("{} [{unit}]", tr("Center thickness")),
            format!("{} [{unit}]", tr("Diameter")),
            tr("Source"),
        ],
        rows,
    ));
    let rows: Vec<Vec<C>> = pr
        .elements
        .iter()
        .map(|e| {
            vec![
                ct(format!("{}–{}", e.first, e.last)),
                ct(e.glass.clone()),
                cn(e.volume, 5),
                cn(e.density, 4),
                cn(e.mass, 5),
            ]
        })
        .collect();
    if !rows.is_empty() {
        sec.items.push(table(
            vec![
                tr("Element"),
                tr("Glass"),
                format!("{} [cm³]", tr("Volume")),
                format!("{} [g/cm³]", tr("Density")),
                format!("{} [g]", tr("Mass")),
            ],
            rows,
        ));
    }
    secs.push(sec);

    // 部品表（置いた品を品ごとにまとめたもの）
    if !parts.is_empty() {
        let mut sec = Section::new("parts", tr("Parts list"));
        let mut rows: Vec<Vec<C>> = parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                vec![
                    ci(i + 1),
                    ct(tr(kind_label(&p.kind))),
                    ct(p.vendor.clone()),
                    ct(if p.origin == lensbench_project::bom::Origin::Custom {
                        tr("custom")
                    } else {
                        p.part.clone()
                    }),
                    ct(p.title.clone()),
                    ci(p.count),
                    ct(p.at.clone()),
                    p.mass_g.map(|m| cn(m, 4)).unwrap_or_else(|| ct("")),
                ]
            })
            .collect();
        let mut head = vec![
            "#".to_string(),
            tr("Kind"),
            tr("Maker"),
            tr("Part number"),
            tr("Description"),
            tr("Count"),
            tr("Place"),
            format!("{} [g]", tr("Mass")),
        ];
        // 利用者の欄（プロジェクトの parts）を書いた品があれば、価格・金額・納期・メモの列
        let user = parts
            .iter()
            .any(|p| p.price.is_some() || !p.lead_time.is_empty() || !p.note.is_empty());
        if user {
            head.extend([tr("Price"), tr("Amount"), tr("Lead time"), tr("Note")]);
            for (r, p) in rows.iter_mut().zip(parts.iter()) {
                // 値は数（通貨は見せる字だけ）
                let money = |x: Option<f64>| {
                    x.map(|x| C {
                        shown: format!("{} {}", money_text(x), p.currency)
                            .trim()
                            .to_string(),
                        val: Val::from(x),
                    })
                    .unwrap_or_else(|| ct(""))
                };
                r.extend([
                    money(p.price),
                    money(p.amount),
                    ct(p.lead_time.clone()),
                    ct(p.note.clone()),
                ]);
            }
        }
        sec.items.push(table(head, rows));
        let n: usize = parts.iter().map(|p| p.count).sum();
        sec.items
            .push(Item::Para(format!("{}: {n}", tr("Total parts"))));
        // 価格の和（通貨ごと。品ごとの行は状態が 1 つの表）
        let mut totals: Vec<(String, f64)> = Vec::new();
        for p in parts.iter() {
            let Some(a) = p.amount else { continue };
            match totals.iter_mut().find(|t| t.0 == p.currency) {
                Some(t) => t.1 += a,
                None => totals.push((p.currency.clone(), a)),
            }
        }
        if !totals.is_empty() {
            let t: Vec<String> = totals
                .iter()
                .map(|(c, a)| format!("{} {c}", money_text(*a)).trim().to_string())
                .collect();
            sec.items.push(Item::Para(format!(
                "{}: {}",
                tr("Total price"),
                t.join(", ")
            )));
        }
        secs.push(sec);
    }

    // 基点
    let mut sec = Section::new("cardinal", tr("Cardinal points"));
    if let Some(c) = pr.cardinal.get(prim) {
        sec.items.push(Item::Para(format!(
            "{} {} ({} µm), {} {}–{}. {}",
            tr("Wavelength"),
            c.wave,
            num(c.wavelength, 6),
            tr("surfaces"),
            c.first,
            c.last,
            tr("Object space from the first surface, image space from the last surface.")
        )));
        let row = |k: &str, p: &lensbench_analysis::defs::CardinalPair| {
            vec![ct(tr(k)), cn(p.object, 7), cn(p.image, 7)]
        };
        let rows = vec![
            row("Focal length", &c.focal_length),
            row("Focal point", &c.focal),
            row("Principal plane", &c.principal),
            row("Anti-principal plane", &c.anti_principal),
            row("Nodal plane", &c.nodal),
            row("Anti-nodal plane", &c.anti_nodal),
        ];
        sec.items.push(table(
            vec![format!("[{unit}]"), tr("Object space"), tr("Image space")],
            rows,
        ));
        sec.items.push(Item::Kv(vec![
            (
                format!("{} [{unit}]", tr("Front focal length")),
                cn(c.ffl, 7),
            ),
            (
                format!("{} [{unit}]", tr("Back focal length")),
                cn(c.bfl, 7),
            ),
        ]));
    }
    secs.push(sec);

    let mut secs = arrange(s, placed, &lay, secs, analysis, states, &mut notes);

    let mut warn: Vec<String> = pr.warnings.clone();
    warn.extend(notes.iter().cloned());
    if !warn.is_empty() {
        let mut sec = Section::new("notes", tr("Notes"));
        sec.items
            .push(Item::Notes(warn.iter().map(|w| tr(w)).collect()));
        secs.push(sec);
    }
    Ok(Doc {
        title,
        meta,
        sections: secs,
        notes,
    })
}
/// 作った節を並び lay の順に（要約は要約・システムデータ・視野と波長の 3 節、レイアウトは断面図の節）。
/// 同じ節を 2 度書いた項目と、作らなかった節（品の無い部品表、1 つ以下の状態）は飛ばす。注意の節は呼ぶ側が最後に
fn arrange(
    s: &System,
    placed: &[crate::defs::bom::BomRow],
    lay: &ReportLayout,
    mut made: Vec<Section>,
    analysis: Vec<Section>,
    states: &States,
    notes: &mut Vec<String>,
) -> Vec<Section> {
    let mut out = Vec::new();
    let mut states = Some(states);
    let mut take = |out: &mut Vec<Section>, id: &str| {
        if let Some(i) = made.iter().position(|x| x.id == id) {
            out.push(made.remove(i));
        }
    };
    let mut ana = analysis.into_iter();
    let mut layouts = 0;
    for it in &lay.items {
        match it {
            ReportItem::Summary => {
                for id in ["summary", "general", "fields"] {
                    take(&mut out, id);
                }
            }
            ReportItem::States => match states.take() {
                Some(Ok((v, n))) => {
                    notes.extend(n.iter().cloned());
                    if v.len() > 1 {
                        match states::items(v) {
                            Ok(items) => {
                                let mut sec = Section::new("states", tr("States"));
                                sec.items = items;
                                out.push(sec);
                            }
                            Err(e) => notes.push(format!("states: {e}")),
                        }
                    }
                }
                Some(Err(e)) => notes.push(format!("states: {e}")),
                None => {}
            },
            ReportItem::Layout { labels, dims } => {
                let sel = crate::layout::NoteSel {
                    labels: *labels,
                    dims: *dims,
                };
                match layout_svg(s, placed, sel) {
                    Ok(svg) => {
                        layouts += 1;
                        let id = if layouts == 1 {
                            "layout".to_string()
                        } else {
                            format!("layout-{layouts}")
                        };
                        let mut sec = Section::new(&id, tr("Layout"));
                        sec.items.push(Item::Layout { svg, notes: sel });
                        out.push(sec);
                    }
                    Err(e) => notes.push(format!("layout: {e}")),
                }
            }
            ReportItem::Surfaces => take(&mut out, "surfaces"),
            ReportItem::Lenses => take(&mut out, "lenses"),
            ReportItem::Parts => take(&mut out, "parts"),
            ReportItem::Cardinal => take(&mut out, "cardinal"),
            ReportItem::Analysis(_) => out.extend(ana.next()),
        }
    }
    out
}

/// 視野の種類の表の文字
fn field_type_text(k: &str, p: &lensbench_core::projection::Projection) -> String {
    match k {
        "angle" => tr("Angle"),
        "object_height" => tr("Object height"),
        "paraxial_image_height" => tr(p.image_height_name()),
        "real_image_height" => tr("Real image height"),
        "solve" => tr("Solve"),
        x => x.to_string(),
    }
}

/// レイアウト（YZ の断面、視野ごとの光線）の場面と描き方
fn layout_scene(
    s: &System,
    placed: &[crate::defs::bom::BomRow],
    notes: crate::layout::NoteSel,
) -> Result<(scene::Scene, d2::Options2D)> {
    let so = crate::layout::RaySel::default().options(s, crate::layout::View::YZ)?;
    let sc = scene::build(s, &so)?;
    let (mut o2, _) = crate::layout::Draw {
        notes,
        ..Default::default()
    }
    .options(false)?;
    if let Some(n) = o2.notes.as_mut().filter(|_| notes.labels) {
        n.labels = crate::layout::note_labels(placed);
    }
    Ok((sc, o2))
}

/// レイアウトの SVG（XML の宣言を除き、幅は CSS で）
fn layout_svg(
    s: &System,
    placed: &[crate::defs::bom::BomRow],
    notes: crate::layout::NoteSel,
) -> Result<String> {
    let (sc, o2) = layout_scene(s, placed, notes)?;
    let mut buf = Vec::new();
    d2::write_svg(&mut buf, &sc, &o2).map_err(|e| e.to_string())?;
    let t = String::from_utf8(buf).map_err(|e| e.to_string())?;
    let t = match t.find("<svg") {
        Some(i) => t[i..].to_string(),
        None => t,
    };
    Ok(t)
}

/// スポットの RMS の表（視野ごと）
fn spot_table(sp: &SpotOut) -> Item {
    let rows = sp.spot.iter().map(|r| {
        vec![
            ci(r.field),
            cn(r.rms_chief * 1000.0, 5),
            cn(r.rms_centroid * 1000.0, 5),
            cn(r.geo * 1000.0, 5),
            ct(format!("{}, {}", num(r.chief[0], 6), num(r.chief[1], 6))),
        ]
    });
    table(
        vec![
            tr("Field"),
            format!("{} [µm]", tr("RMS radius (chief)")),
            format!("{} [µm]", tr("RMS radius (centroid)")),
            format!("{} [µm]", tr("GEO radius")),
            format!("{} [{}]", tr("Chief ray x, y"), sp.unit),
        ],
        rows.collect(),
    )
}

/// 解析の設定が像面を途中の面に置いているなら、その短い字
fn image_plane_text(params: &serde_json::Map<String, Value>) -> Option<String> {
    let v = params.get(lensbench_analysis::image_at::KEY)?;
    let at: lensbench_core::system::ImageAt = serde_json::from_value(v.clone()).ok()?;
    Some(at.text(&tr("focus"), &tr("afocal")))
}

/// 解析 cmd（既定の設定に params を重ねた設定）の節（目次の鍵、見出し、図と表）。解析の注意は図から外して notes に（`cmd: 注意`）。
/// 歪曲を求められない系（回転対称でないなど）は歪曲のグラフを出さず、理由を注意に
fn analysis_section(
    notes: &mut Vec<String>,
    s: &System,
    run: &dyn Fn(&str, Value) -> Result<lensbench_analysis::Typed>,
    cmd: &str,
    params: &serde_json::Map<String, Value>,
) -> Section {
    // 前からの見出しと目次の鍵（リンクを変えない）
    let (id, head) = match cmd {
        "spot" => ("spot", Some(tr("Spot diagram"))),
        "mtf" => ("mtf", Some(tr("MTF"))),
        "field-curvature" => ("curvature", Some(tr("Field curvature and distortion"))),
        _ => (cmd, None),
    };
    let fallback = || head.clone().unwrap_or_else(|| cmd.to_string());
    match figure_of(s, run, cmd, params) {
        Ok((svg, ws, title, fig, t)) => {
            for w in ws {
                let w = format!("{cmd}: {w}");
                if !notes.contains(&w) {
                    notes.push(w);
                }
            }
            let mut sec = Section::new(id, head.clone().unwrap_or(title));
            sec.items.push(Item::Figure {
                html: format!("<figure>{svg}</figure>\n"),
                fig: Box::new(fig),
            });
            sec.items.extend(t.get().map(spot_table));
            sec
        }
        Err(e) => {
            notes.push(format!("{cmd}: {e}"));
            Section::new(id, fallback())
        }
    }
}

/// 解析 cmd（既定の設定に over を重ねた設定）の図の SVG（[`figure_svg`]）と解析の注意（図の上の文からは外す）と図の題（今の言語）と図の記述と結果
fn figure_of(
    s: &System,
    run: &dyn Fn(&str, Value) -> Result<lensbench_analysis::Typed>,
    cmd: &str,
    over: &serde_json::Map<String, Value>,
) -> Result<(
    String,
    Vec<String>,
    String,
    lensbench_analysis::figure::Figure,
    lensbench_analysis::Typed,
)> {
    let reg = crate::analyses();
    let def = reg.get(cmd).ok_or_else(|| format!("no analysis {cmd}"))?;
    let mut params = serde_json::Map::new();
    def.figure_params(&mut params);
    params.extend(over.iter().map(|(k, v)| (k.clone(), v.clone())));
    let t = run(cmd, Value::Object(params))?;
    let mut f = def
        .figure(&t, &FigureCx::of(s))
        .ok_or_else(|| format!("the {cmd} result has no figure"))?;
    let ws: Vec<String> = t
        .to_json()?
        .get("warnings")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|w| w.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    f.warnings.retain(|n| !ws.contains(&n.key));
    let title = f.title.localize(&|k| tr(k));
    Ok((figure_svg(&f), ws, title, f, t))
}

/// 図の記述の SVG（文字は今の言語）。CLI の `--plot`・レポートが使う
pub fn figure_svg(f: &lensbench_analysis::figure::Figure) -> String {
    plot::figure_svg(f, &|k| tr(k))
}

/// 価格の文字（整数なら小数なし、ほかは小数 2 桁）
fn money_text(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{x:.0}")
    } else {
        format!("{x:.2}")
    }
}
