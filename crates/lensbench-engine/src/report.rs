//! 系のレポート（HTML）: 処方・玉・カタログ品・基点・レイアウトと主な解析の図を 1 つの文書にまとめる。
//!
//! 1 つのファイルで完結する HTML（図は中に書いた SVG、外の CSS・スクリプトなし）。ブラウザーの印刷で PDF にできる
//! （A4 縦の印刷の CSS）。見出し・表の名前は文言の言語（[`lensbench_core::i18n`]）で書く。
//! CLI の `report`・serve の `report`・GUI のメニューから使う

pub mod drawing;
pub mod plot;

use std::fmt::Write as _;

use lensbench_analysis::defs::{PrescriptionOut, SpotOut};
use lensbench_analysis::figure::FigureCx;
use lensbench_analysis::Cx;
use lensbench_core::i18n::tr;
use lensbench_core::system::FieldSel;
use lensbench_core::{Result, System};
use lensbench_export::{d2, palette, scene};
use serde_json::{json, Value};

use plot::{esc, SpotPanel};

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
    /// 系のファイル（表紙に書く）
    pub source: String,
    /// 作った日（表紙に書く。空なら書かない）
    pub date: String,
    /// 解析の図を省く
    pub no_analyses: bool,
    /// 載せる解析の図（解析の名前の順、`spot` も。拡張の解析も図の記述があれば）。空なら [`DEFAULT_ANALYSES`]
    pub analyses: Vec<String>,
}

/// レポートに既定で載せる解析の図
pub const DEFAULT_ANALYSES: [&str; 3] = ["spot", "mtf", "field-curvature"];

impl Options {
    /// 載せる解析の名前（no_analyses なら空）。同じ名前を重ねても 1 つ（最初の位置）だけ（節の id が重ならないように）
    pub fn analysis_names(&self) -> Vec<String> {
        if self.no_analyses {
            Vec::new()
        } else if self.analyses.is_empty() {
            DEFAULT_ANALYSES.iter().map(|s| s.to_string()).collect()
        } else {
            let mut v: Vec<String> = Vec::new();
            for a in &self.analyses {
                if !v.contains(a) {
                    v.push(a.clone());
                }
            }
            v
        }
    }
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

/// 今日の日付（UTC、YYYY-MM-DD）
pub fn today() -> String {
    let secs = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, m, d) = civil(secs / 86400);
    format!("{y:04}-{m:02}-{d:02}")
}

/// 1970-01-01 からの日数を年月日に（H. Hinnant の civil_from_days）
fn civil(days: u64) -> (i64, u32, u32) {
    let z = days as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 数の表の文字（有効数字 sig 桁、無限・NaN は印）
fn num(v: f64, sig: usize) -> String {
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
fn len(v: f64) -> String {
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

/// 表を 1 つ書く
fn table(o: &mut String, head: &[String], rows: &[Vec<String>]) {
    o.push_str("<table><thead><tr>");
    for h in head {
        let _ = write!(o, "<th>{}</th>", esc(h));
    }
    o.push_str("</tr></thead><tbody>");
    for r in rows {
        o.push_str("<tr>");
        for c in r {
            let _ = write!(o, "<td>{}</td>", esc(c));
        }
        o.push_str("</tr>");
    }
    o.push_str("</tbody></table>\n");
}

/// 名前と値の 2 列の表
fn kv_table(o: &mut String, rows: &[(String, String)]) {
    o.push_str(r#"<table class="kv"><tbody>"#);
    for (k, v) in rows {
        let _ = write!(o, "<tr><th>{}</th><td>{}</td></tr>", esc(k), esc(v));
    }
    o.push_str("</tbody></table>\n");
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

/// 系のレポートの HTML。parts はプロジェクトのカタログの玉（[`catalog_parts`]。.zmx などは空）
pub fn html(s: &System, parts: &[CatalogPart], o: &Options) -> Result<Report> {
    let names = o.analysis_names();
    for n in &names {
        check_analysis(n)?;
    }
    let mut notes: Vec<String> = Vec::new();
    let a = crate::analyses();
    let cx = Cx::new(s);
    let run = |name: &str, p: Value| -> Result<lensbench_analysis::Typed> {
        let d = a.get(name).ok_or_else(|| format!("no analysis {name}"))?;
        d.run_typed(&cx, &p)
    };
    let pr = run("prescription", json!({}))?;
    let pr: &PrescriptionOut = pr.get().ok_or("the prescription result has another type")?;
    let title = if !o.title.is_empty() {
        o.title.clone()
    } else if !s.name.is_empty() {
        s.name.clone()
    } else {
        std::path::Path::new(&o.source)
            .file_stem()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr("System report"))
    };

    let mut body = String::new();
    let _ = writeln!(body, "<h1>{}</h1>", esc(&title));
    let mut meta = Vec::new();
    if !o.source.is_empty() {
        meta.push(format!("{}: {}", tr("File"), o.source));
    }
    if !o.date.is_empty() {
        meta.push(format!("{}: {}", tr("Date"), o.date));
    }
    meta.push(format!("lensbench {}", lensbench_core::VERSION));
    let _ = writeln!(
        body,
        r#"<div class="meta">{}</div>"#,
        esc(&meta.join(" · "))
    );

    // 目次
    let mut toc: Vec<(&str, String)> = vec![
        ("summary", tr("System summary")),
        ("general", tr("System data")),
        ("fields", tr("Fields and wavelengths")),
        ("surfaces", tr("Surfaces")),
        ("lenses", tr("Lenses")),
    ];
    if !parts.is_empty() {
        toc.push(("parts", tr("Catalog parts")));
    }
    toc.push(("cardinal", tr("Cardinal points")));
    // 解析の図（目次に題が要るので先に作る）
    let sections: Vec<(String, String, String)> = names
        .iter()
        .map(|n| analysis_section(&mut notes, s, &run, n))
        .collect();
    for (id, t, _) in &sections {
        toc.push((id.as_str(), t.clone()));
    }
    body.push_str("<nav><ol>");
    for (id, t) in &toc {
        let _ = write!(body, r##"<li><a href="#{id}">{}</a></li>"##, esc(t));
    }
    body.push_str("</ol></nav>\n");

    // 系の要約（要点の数とレイアウト。図が作れなければレイアウトだけ）
    h2(&mut body, "summary", &tr("System summary"));
    match figure_of(s, &run, "system-summary") {
        Ok((svg, ws, _)) => {
            let _ = writeln!(body, "<figure>{svg}</figure>");
            // 処方の注意（密度の無い硝材など）は下の注意の節に出すので重ねない
            notes.extend(
                ws.into_iter()
                    .filter(|w| !pr.warnings.contains(w))
                    .map(|w| format!("system-summary: {w}")),
            );
        }
        Err(e) => {
            notes.push(format!("system-summary: {e}"));
            match layout_svg(s) {
                Ok(svg) => {
                    let _ = writeln!(body, "<figure>{svg}</figure>");
                }
                Err(e) => notes.push(format!("layout: {e}")),
            }
        }
    }

    // 系のデータ
    h2(&mut body, "general", &tr("System data"));
    let g = &pr.general;
    let unit = &pr.unit;
    let mut kv: Vec<(String, String)> = vec![
        (tr("Surfaces"), g.surfaces.to_string()),
        (tr("Stop surface"), g.stop.to_string()),
        (
            format!("{} [{unit}]", tr("Effective focal length")),
            num(g.effl, 7),
        ),
        (
            format!("{} [{unit}]", tr("Back focal length")),
            num(g.bfl, 7),
        ),
        (
            format!("{} [{unit}]", tr("Total track")),
            num(g.total_track, 7),
        ),
        (tr("Image space F/#"), num(g.image_fno, 5)),
        (tr("Working F/#"), num(g.wfno, 5)),
        (tr("Image space NA"), num(g.image_na, 5)),
        (tr("Object space NA"), num(g.object_na, 5)),
        (
            format!("{} [{unit}]", tr("Entrance pupil diameter")),
            num(g.epd, 6),
        ),
        (
            format!("{} [{unit}]", tr("Entrance pupil position")),
            num(g.enpp, 6),
        ),
        (
            format!("{} [{unit}]", tr("Exit pupil diameter")),
            num(g.expd, 6),
        ),
        (
            format!("{} [{unit}]", tr("Exit pupil position")),
            num(g.expp, 6),
        ),
        (
            format!("{} [{unit}]", tr("Paraxial image height")),
            num(g.paraxial_image_height, 6),
        ),
        (tr("Paraxial magnification"), num(g.paraxial_mag, 6)),
        (tr("Angular magnification"), num(g.angular_mag, 6)),
        (
            format!("{} [µm]", tr("Primary wavelength")),
            num(g.primary_wavelength, 7),
        ),
        (tr("Field type"), field_type_text(&g.field_type)),
        (tr("Maximum field"), num(g.max_field, 6)),
        (format!("{} [°C]", tr("Temperature")), num(g.temperature, 4)),
        (format!("{} [atm]", tr("Pressure")), num(g.pressure, 4)),
    ];
    if pr.total_mass.is_finite() && pr.total_mass > 0.0 {
        kv.push((
            format!("{} [g]", tr("Total mass of the lenses")),
            num(pr.total_mass, 4),
        ));
    }
    kv_table(&mut body, &kv);

    // 視野と波長
    h2(&mut body, "fields", &tr("Fields and wavelengths"));
    let rows: Vec<Vec<String>> = pr
        .fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            vec![
                (i + 1).to_string(),
                num(f.x, 6),
                num(f.y, 6),
                num(f.weight, 4),
                num(f.vdx, 4),
                num(f.vdy, 4),
                num(f.vcx, 4),
                num(f.vcy, 4),
            ]
        })
        .collect();
    table(
        &mut body,
        &[tr("Field"), "X".into(), "Y".into(), tr("Weight")]
            .into_iter()
            .chain(["VDX", "VDY", "VCX", "VCY"].map(String::from))
            .collect::<Vec<_>>(),
        &rows,
    );
    let rows: Vec<Vec<String>> = pr
        .wavelengths
        .iter()
        .enumerate()
        .map(|(i, w)| {
            vec![
                format!("{}{}", i + 1, if i + 1 == pr.primary { " *" } else { "" }),
                num(w.wavelength, 7),
                num(w.weight, 4),
            ]
        })
        .collect();
    table(
        &mut body,
        &[tr("Wavelength"), "λ [µm]".into(), tr("Weight")],
        &rows,
    );

    // 面
    h2(&mut body, "surfaces", &tr("Surfaces"));
    let prim = pr.primary.saturating_sub(1);
    let rows: Vec<Vec<String>> = pr
        .surfaces
        .iter()
        .map(|x| {
            let name = if x.stop {
                format!("{} STO", x.surf)
            } else {
                x.surf.to_string()
            };
            vec![
                name,
                x.kind.clone(),
                x.comment.clone(),
                num(x.radius, 7),
                len(x.thickness),
                x.glass.clone(),
                x.index.get(prim).map_or("—".into(), |n| num(*n, 7)),
                len(x.clear_diameter),
                len(x.mech_diameter),
                num(x.conic, 6),
                len(x.edge[1]),
            ]
        })
        .collect();
    body.push_str(r#"<div class="wrap">"#);
    table(
        &mut body,
        &[
            tr("Surface"),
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
        &rows,
    );
    body.push_str("</div>");
    // 非球面などの係数は面の種類ごとに違うので、ここでは書かない（要素の図面に書く）

    // 玉
    h2(&mut body, "lenses", &tr("Lenses"));
    let part_of = |a: usize, b: usize| -> String {
        parts
            .iter()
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
                format!("{a}–{b}"),
                e.materials().join(" / "),
                num(e.efl(w), 7),
                len(e.length()),
                len(2.0 * s.lens_radius(a)),
                if p.is_empty() { tr("custom") } else { p },
            ]);
        }
    }
    table(
        &mut body,
        &[
            tr("Surfaces"),
            tr("Glass"),
            format!("{} [{unit}]", tr("Focal length")),
            format!("{} [{unit}]", tr("Center thickness")),
            format!("{} [{unit}]", tr("Diameter")),
            tr("Source"),
        ],
        &rows,
    );
    let rows: Vec<Vec<String>> = pr
        .elements
        .iter()
        .map(|e| {
            vec![
                format!("{}–{}", e.first, e.last),
                e.glass.clone(),
                num(e.volume, 5),
                num(e.density, 4),
                num(e.mass, 5),
            ]
        })
        .collect();
    if !rows.is_empty() {
        table(
            &mut body,
            &[
                tr("Element"),
                tr("Glass"),
                format!("{} [cm³]", tr("Volume")),
                format!("{} [g/cm³]", tr("Density")),
                format!("{} [g]", tr("Mass")),
            ],
            &rows,
        );
    }

    // カタログ品
    if !parts.is_empty() {
        h2(&mut body, "parts", &tr("Catalog parts"));
        let rows: Vec<Vec<String>> = parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                vec![
                    (i + 1).to_string(),
                    p.id.clone(),
                    p.vendor.clone(),
                    p.part.clone(),
                    if p.reversed { tr("yes") } else { String::new() },
                    p.spans
                        .iter()
                        .map(|r| format!("{}–{}", r[0], r[1]))
                        .collect::<Vec<_>>()
                        .join(", "),
                ]
            })
            .collect();
        table(
            &mut body,
            &[
                "#".to_string(),
                tr("Block"),
                tr("Maker"),
                tr("Part number"),
                tr("Reversed"),
                tr("Surfaces"),
            ],
            &rows,
        );
    }

    // 基点
    h2(&mut body, "cardinal", &tr("Cardinal points"));
    if let Some(c) = pr.cardinal.get(prim) {
        let _ = writeln!(
            body,
            "<p>{}</p>",
            esc(&format!(
                "{} {} ({} µm), {} {}–{}. {}",
                tr("Wavelength"),
                c.wave,
                num(c.wavelength, 6),
                tr("surfaces"),
                c.first,
                c.last,
                tr("Object space from the first surface, image space from the last surface.")
            ))
        );
        let row = |k: &str, p: &lensbench_analysis::defs::CardinalPair| {
            vec![tr(k), num(p.object, 7), num(p.image, 7)]
        };
        let rows = vec![
            row("Focal length", &c.focal_length),
            row("Focal point", &c.focal),
            row("Principal plane", &c.principal),
            row("Anti-principal plane", &c.anti_principal),
            row("Nodal plane", &c.nodal),
            row("Anti-nodal plane", &c.anti_nodal),
        ];
        table(
            &mut body,
            &[format!("[{unit}]"), tr("Object space"), tr("Image space")],
            &rows,
        );
        kv_table(
            &mut body,
            &[
                (
                    format!("{} [{unit}]", tr("Front focal length")),
                    num(c.ffl, 7),
                ),
                (
                    format!("{} [{unit}]", tr("Back focal length")),
                    num(c.bfl, 7),
                ),
            ],
        );
    }

    for (id, t, html) in &sections {
        h2(&mut body, id, t);
        body.push_str(html);
    }

    let mut warn: Vec<String> = pr.warnings.clone();
    warn.extend(notes.iter().cloned());
    if !warn.is_empty() {
        h2(&mut body, "notes", &tr("Notes"));
        body.push_str(r#"<ul class="notes">"#);
        for w in &warn {
            let _ = write!(body, "<li>{}</li>", esc(&tr(w)));
        }
        body.push_str("</ul>\n");
    }

    let lang = if lensbench_core::i18n::is_ja() {
        "ja"
    } else {
        "en"
    };
    let html = format!(
        "<!doctype html>\n<html lang=\"{lang}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"generator\" content=\"lensbench {}\">\n<title>{}</title>\n<style>{CSS}</style>\n</head>\n<body>\n{body}</body>\n</html>\n",
        lensbench_core::VERSION,
        esc(&title)
    );
    Ok(Report { html, notes })
}

/// 視野の種類の表の文字
fn field_type_text(k: &str) -> String {
    match k {
        "angle" => tr("Angle"),
        "object_height" => tr("Object height"),
        "paraxial_image_height" => tr("Paraxial image height"),
        "real_image_height" => tr("Real image height"),
        "solve" => tr("Solve"),
        x => x.to_string(),
    }
}

/// レイアウト（YZ の断面、視野ごとの光線）の SVG（XML の宣言を除き、幅は CSS で）
fn layout_svg(s: &System) -> Result<String> {
    let so = crate::layout::RaySel::default().options(s, crate::layout::View::YZ)?;
    let sc = scene::build(s, &so)?;
    let (o2, _) = crate::layout::Draw::default().options(false)?;
    let mut buf = Vec::new();
    d2::write_svg(&mut buf, &sc, &o2).map_err(|e| e.to_string())?;
    let t = String::from_utf8(buf).map_err(|e| e.to_string())?;
    let t = match t.find("<svg") {
        Some(i) => t[i..].to_string(),
        None => t,
    };
    Ok(t)
}

/// 正規化瞳の六角の点（環 rings、中心を含む）
fn hexapolar(rings: usize) -> (Vec<f64>, Vec<f64>) {
    let (mut px, mut py) = (vec![0.0], vec![0.0]);
    for k in 1..=rings {
        let r = k as f64 / rings as f64;
        let n = 6 * k;
        for i in 0..n {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            px.push(r * t.cos());
            py.push(r * t.sin());
        }
    }
    (px, py)
}

/// スポットの図（視野ごと、全波長、主波長の主光線から）と RMS の表
fn spot_section(
    s: &System,
    run: &dyn Fn(&str, Value) -> Result<lensbench_analysis::Typed>,
) -> Result<String> {
    let t = run("spot", json!({}))?;
    let sp: &SpotOut = t.get().ok_or("the spot result has another type")?;
    let (px, py) = hexapolar(8);
    let mut panels = Vec::new();
    let mut scale: f64 = 0.0;
    for f in 0..s.fields.len() {
        let Ok(c) = s.try_trace(FieldSel::Index(f), &[0.0], &[0.0], None, None, false) else {
            continue;
        };
        let c = c.rays[0].xyz;
        if !(c[0].is_finite() && c[1].is_finite()) {
            continue;
        }
        let mut waves = Vec::new();
        for w in 0..s.wavelengths.len() {
            let Ok(r) = s.try_trace(FieldSel::Index(f), &px, &py, Some(w), None, false) else {
                continue;
            };
            let pts: Vec<[f64; 2]> = r
                .rays
                .iter()
                .filter(|x| x.status.is_ok() && x.vig == 0)
                .map(|x| [x.xyz[0] - c[0], x.xyz[1] - c[1]])
                .collect();
            for q in &pts {
                scale = scale.max(q[0].abs()).max(q[1].abs());
            }
            waves.push((palette(w), pts));
        }
        let row = sp.spot.iter().find(|x| x.field == f + 1);
        let fl = &s.fields[f];
        panels.push(SpotPanel {
            title: format!(
                "{} {} ({}, {})",
                tr("Field"),
                f + 1,
                num(fl.x, 4),
                num(fl.y, 4)
            ),
            waves,
            note: row.map_or(String::new(), |r| {
                format!(
                    "RMS {} · GEO {} {}",
                    num(r.rms_chief * 1000.0, 4),
                    num(r.geo * 1000.0, 4),
                    "µm"
                )
            }),
        });
    }
    let scale = if scale > 0.0 {
        plot::tick_step(scale * 1.1, 1)
    } else {
        1.0
    };
    let mut o = String::new();
    let _ = writeln!(
        o,
        "<figure>{}</figure>",
        plot::spot_chart(&tr("Spot diagram"), &sp.unit, &panels, scale)
    );
    let mut legend = Vec::new();
    for (w, l) in s.wavelengths.iter().enumerate() {
        legend.push(format!(
            r#"<span style="color:{}">■</span> {} µm"#,
            palette(w).hex(),
            num(*l, 6)
        ));
    }
    let _ = writeln!(o, "<p>{}</p>", legend.join(" &nbsp; "));
    let rows: Vec<Vec<String>> = sp
        .spot
        .iter()
        .map(|r| {
            vec![
                r.field.to_string(),
                num(r.rms_chief * 1000.0, 5),
                num(r.rms_centroid * 1000.0, 5),
                num(r.geo * 1000.0, 5),
                format!("{}, {}", num(r.chief[0], 6), num(r.chief[1], 6)),
            ]
        })
        .collect();
    table(
        &mut o,
        &[
            tr("Field"),
            format!("{} [µm]", tr("RMS radius (chief)")),
            format!("{} [µm]", tr("RMS radius (centroid)")),
            format!("{} [µm]", tr("GEO radius")),
            format!("{} [{}]", tr("Chief ray x, y"), sp.unit),
        ],
        &rows,
    );
    Ok(o)
}

/// 解析 cmd（既定の設定）の節: (目次の鍵, 見出し, 図の HTML)。解析の注意は図から外して notes に（`cmd: 注意`）。
/// 歪曲を求められない系（回転対称でないなど）は歪曲のグラフを出さず、理由を注意に
fn analysis_section(
    notes: &mut Vec<String>,
    s: &System,
    run: &dyn Fn(&str, Value) -> Result<lensbench_analysis::Typed>,
    cmd: &str,
) -> (String, String, String) {
    // 前からの見出しと目次の鍵（リンクを変えない）
    let (id, head) = match cmd {
        "spot" => ("spot", Some(tr("Spot diagram"))),
        "mtf" => ("mtf", Some(tr("MTF"))),
        "field-curvature" => ("curvature", Some(tr("Field curvature and distortion"))),
        _ => (cmd, None),
    };
    let fallback = || head.clone().unwrap_or_else(|| cmd.to_string());
    if cmd == "spot" {
        return match spot_section(s, run) {
            Ok(x) => (id.into(), fallback(), x),
            Err(e) => {
                notes.push(format!("spot: {e}"));
                (id.into(), fallback(), String::new())
            }
        };
    }
    match figure_of(s, run, cmd) {
        Ok((svg, ws, title)) => {
            for w in ws {
                let w = format!("{cmd}: {w}");
                if !notes.contains(&w) {
                    notes.push(w);
                }
            }
            let t = head.clone().unwrap_or(title);
            (id.into(), t, format!("<figure>{svg}</figure>\n"))
        }
        Err(e) => {
            notes.push(format!("{cmd}: {e}"));
            (id.into(), fallback(), String::new())
        }
    }
}

/// 解析 cmd（既定の設定）の図の SVG（[`figure_svg`]）と解析の注意（図の上の文からは外す）と図の題（今の言語）
fn figure_of(
    s: &System,
    run: &dyn Fn(&str, Value) -> Result<lensbench_analysis::Typed>,
    cmd: &str,
) -> Result<(String, Vec<String>, String)> {
    let reg = crate::analyses();
    let def = reg.get(cmd).ok_or_else(|| format!("no analysis {cmd}"))?;
    let mut params = serde_json::Map::new();
    def.figure_params(&mut params);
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
    f.notes.retain(|n| !ws.contains(&n.key));
    Ok((figure_svg(&f), ws, f.title.localize(&|k| tr(k))))
}

/// 図の記述の SVG（文字は今の言語）。CLI の `--plot`・レポートが使う
pub fn figure_svg(f: &lensbench_analysis::figure::Figure) -> String {
    plot::figure_svg(f, &|k| tr(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_numbers() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_788), (2026, 12, 1));
        assert_eq!(civil(11_016), (2000, 2, 29));
        assert_eq!(num(f64::INFINITY, 6), "∞");
        assert_eq!(num(f64::NAN, 6), "—");
        assert_eq!(num(-45.01872193800704, 7), "-45.01872");
        assert_eq!(num(1.5e-6, 4), "1.500e-6");
        assert_eq!(num(5.8e-15, 7), "0");
        assert_eq!(len(3.0), "3");
        assert_eq!(len(51.50000000000001), "51.5");
        assert_eq!(hexapolar(2).0.len(), 1 + 6 + 12);
    }

    fn a0() -> System {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let opt = lensbench_formats::zmx::LoadOptions {
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        };
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap()
    }

    #[test]
    fn report_has_every_section() {
        let s = a0();
        let r = html(
            &s,
            &[],
            &Options {
                source: "tests/refs/A0/system.zmx".into(),
                date: "2026-12-01".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(r.notes.is_empty(), "{:?}", r.notes);
        let h = &r.html;
        for id in [
            "summary",
            "general",
            "fields",
            "surfaces",
            "lenses",
            "cardinal",
            "spot",
            "mtf",
            "curvature",
        ] {
            assert!(h.contains(&format!(r#"<h2 id="{id}">"#)), "{id}");
        }
        // カタログ品の無い系には節が無い
        assert!(!h.contains(r#"id="parts""#));
        // 図は中に書いた SVG（XML の宣言は除く）
        assert_eq!(
            h.matches("<svg").count(),
            4,
            "summary, spot, mtf, curvature and distortion"
        );
        assert!(h.contains("Distortion [%]"));
        assert!(!h.contains("<?xml"));
        assert!(h.contains("2026-12-01") && h.starts_with("<!doctype html>"));
        let r = html(
            &s,
            &[],
            &Options {
                no_analyses: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(r.html.matches("<svg").count(), 1);
        assert!(!r.html.contains(r#"id="mtf""#));
    }

    /// 載せる図を選ぶ: 並べた順に、題は図の題（前からの 3 つは前の見出し）
    #[test]
    fn chosen_analyses_in_order() {
        let s = a0();
        let o = Options {
            analyses: vec!["wavefront".into(), "seidel".into(), "mtf".into()],
            ..Default::default()
        };
        let h = html(&s, &[], &o).unwrap().html;
        let at = |id: &str| h.find(&format!(r#"<h2 id="{id}">"#)).unwrap();
        // 同じ名前を重ねても節は 1 つ
        let twice = Options {
            analyses: vec!["mtf".into(), "seidel".into(), "mtf".into()],
            ..Default::default()
        };
        assert_eq!(twice.analysis_names(), ["mtf", "seidel"]);
        assert!(at("wavefront") < at("seidel") && at("seidel") < at("mtf"));
        assert!(!h.contains(r#"id="spot""#) && !h.contains(r#"id="curvature""#));
        assert!(h.contains(r##"<a href="#seidel">"##));
        // 色の図は PNG で中に
        assert!(h.contains("data:image/png;base64,"));
        assert_eq!(h.matches("<svg").count(), 4, "summary and three figures");
        for bad in ["nope", "info"] {
            let o = Options {
                analyses: vec![bad.into()],
                ..Default::default()
            };
            let e = html(&s, &[], &o).unwrap_err().to_string();
            assert!(e.contains(bad), "{e}");
        }
    }

    #[test]
    fn catalog_parts_mark_the_lens_table() {
        let s = a0();
        let parts = vec![CatalogPart {
            id: "L1".into(),
            vendor: "LB".into(),
            part: "X-1".into(),
            reversed: true,
            spans: vec![[1, 2]],
        }];
        let r = html(&s, &parts, &Options::default()).unwrap();
        assert!(r.html.contains(r#"<h2 id="parts">"#));
        assert!(
            r.html.contains("<td>LB X-1</td>"),
            "the lens of surfaces 1–2"
        );
    }

    /// 回転対称でない系: 歪曲の図は出さず、求められない理由を Notes に
    #[test]
    fn tilted_system_has_no_distortion_chart() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let opt = lensbench_formats::zmx::LoadOptions {
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        };
        let s =
            lensbench_formats::zmx::load_with(&root.join("tests/huygens_refs/A0_tilt10.zmx"), &opt)
                .unwrap();
        let r = html(&s, &[], &Options::default()).unwrap();
        assert!(
            r.notes
                .iter()
                .any(|n| n.starts_with("field-curvature:") && n.contains("rotationally symmetric")),
            "{:?}",
            r.notes
        );
        assert!(r.html.contains(r#"<h2 id="notes">"#));
        assert_eq!(
            r.html.matches("<svg").count(),
            4,
            "summary, spot, mtf, curvature"
        );
        assert!(!r.html.contains("Distortion [%]"));
    }
}
