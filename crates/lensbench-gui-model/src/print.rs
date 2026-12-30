//! カードの印刷の中身: 図（SVG か画像。無ければ結果の表）と設定の見出しの HTML。画面がブラウザで開くと、印刷の窓が出る（プリンタを
//! 選べ、PDF にも保存できる）。アプリ版は一時フォルダに書いて（[`write`]）既定のブラウザで開く

use lensbench_docedit::conditions::{Conds, Takes};
use lensbench_gui_base::i18n::tr;
use serde_json::Value;

use crate::ext::{analysis_label, cond_text, image_text, takes};
use crate::notices::result_notes;
use crate::results::sheet::Sheets;

/// 印刷する中身
#[derive(Default)]
pub struct PrintDoc {
    /// 題（解析の名前）
    pub title: String,
    /// 見出しの行（名前, 値）: 系・視野・波長・設定など
    pub lines: Vec<(String, String)>,
    /// 図（SVG。明るいテーマの色で描いたもの）
    pub svg: Option<String>,
    /// 画面の写しで刷る図の画像（PNG）
    pub png: Option<Vec<u8>>,
    /// 図か表に付く注意（図の下、表の上に並べる）
    pub notes: Vec<String>,
    /// 図が無いときの結果の表（[`PrintDoc::set_tables`]）
    pub tables: Option<Sheets>,
}

/// HTML の文字の書き換え
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            _ => o.push(c),
        }
    }
    o
}

/// Base64（画像を HTML に埋める）
fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for (k, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if k <= c.len() {
                o.push(T[((n >> shift) & 63) as usize] as char);
            } else {
                o.push('=');
            }
        }
    }
    o
}

/// 見出しに書く、カードの外の事
pub struct Of<'a> {
    /// 系の名前（無ければ空）とファイルの名前
    pub name: &'a str,
    pub file: Option<String>,
    /// 計算した視野・波長と、像面を置いた所
    pub conds: Conds,
    /// 動き・絞りのスライダーで当てている位置（名前と値。[`crate::position::Positions::lines`]）
    pub positions: Vec<(String, String)>,
}

impl PrintDoc {
    /// 解析 `cmd` の見出し: 系・視野と波長・変えた設定 `set`（「名前 = 値」）
    pub fn new(cmd: &str, of: Of, set: &[String]) -> PrintDoc {
        let mut lines = Vec::new();
        let sys = match (of.name, of.file) {
            (n, Some(f)) if !n.is_empty() => format!("{n} ({f})"),
            (n, f) => f.unwrap_or_else(|| n.to_owned()),
        };
        if !sys.is_empty() {
            lines.push((tr("System").to_owned(), sys));
        }
        let t = takes(cmd);
        if t.sel {
            let sel = Takes { image: false, ..t };
            lines.push((
                tr("Field / wavelength").to_owned(),
                cond_text(&of.conds, sel),
            ));
        }
        if let Some(a) = of.conds.image.as_ref().filter(|_| t.image) {
            lines.push((tr("Image plane").to_owned(), image_text(a)));
        }
        lines.extend(of.positions.iter().cloned());
        let set = match set.is_empty() {
            true => tr("(default)").to_owned(),
            false => set.join(", "),
        };
        lines.push((tr("Settings").to_owned(), set));
        lines.push(("lensbench".into(), lensbench_core::VERSION.to_owned()));
        PrintDoc {
            title: analysis_label(cmd),
            lines,
            ..PrintDoc::default()
        }
    }

    /// 解析 `cmd` の結果 `v` を、画面と同じ表（名前・単位・丸め）で刷る。画面と違い、表も列も全部を入れる
    pub fn set_tables(&mut self, cmd: &str, v: &Value) {
        let notes = result_notes(v, &[]).into_iter();
        self.notes = notes.map(lensbench_core::i18n::tr).collect();
        self.tables = Some(Sheets::all(cmd, v));
    }

    /// 印刷の HTML（開くと印刷の窓を出す。日時は開いたときのもの）
    pub fn html(&self) -> String {
        let mut h = String::new();
        h.push_str("<!doctype html>\n<html><head><meta charset=\"utf-8\">\n");
        h.push_str(&format!("<title>{}</title>\n", esc(&self.title)));
        h.push_str(
            "<style>\
             body{font-family:system-ui,'Segoe UI','Yu Gothic UI',sans-serif;margin:16px;color:#000;background:#fff}\
             h1{font-size:16pt;margin:0 0 6px}\
             table{border-collapse:collapse;font-size:9pt;margin:6px 0}\
             td,th{border:1px solid #999;padding:1px 6px;text-align:left}\
             table.head td{border:none;padding:0 12px 0 0}\
             img,svg{max-width:100%;height:auto;margin-top:8px}\
             h2{font-size:11pt;margin:10px 0 2px}\
             @page{margin:12mm}\
             </style>\n",
        );
        h.push_str("</head><body>\n");
        h.push_str(&format!(
            "<h1>{}</h1>\n<table class=\"head\">\n",
            esc(&self.title)
        ));
        for (k, v) in &self.lines {
            h.push_str(&format!(
                "<tr><td>{}</td><td>{}</td></tr>\n",
                esc(k),
                esc(v)
            ));
        }
        h.push_str(&format!(
            "<tr><td>{}</td><td id=\"printed\"></td></tr>\n</table>\n",
            esc(tr("Printed"))
        ));
        if let Some(s) = &self.svg {
            h.push_str(s);
            h.push('\n');
        }
        if let Some(p) = &self.png {
            h.push_str(&format!(
                "<img alt=\"{}\" src=\"data:image/png;base64,{}\">\n",
                esc(&self.title),
                base64(p)
            ));
        }
        for n in &self.notes {
            h.push_str(&format!("<p>⚠ {}</p>\n", esc(n)));
        }
        let sheets = self.tables.iter().flat_map(|t| &t.sheets);
        for t in sheets {
            if !t.title.is_empty() {
                h.push_str(&format!("<h2>{}</h2>\n", esc(&t.title)));
            }
            h.push_str("<table>");
            if !t.pairs {
                h.push_str("<tr>");
                for c in &t.cols {
                    h.push_str(&format!("<th>{}</th>", esc(&c.name)));
                }
                h.push_str("</tr>\n");
            }
            for (r, row) in t.rows.iter().enumerate() {
                h.push_str("<tr>");
                // 項目と値の表の 3 列目は元の鍵なので刷らない
                let cols = if t.pairs { 2 } else { row.len() };
                for c in 0..cols {
                    h.push_str(&format!("<td>{}</td>", esc(&t.text(r, c))));
                }
                h.push_str("</tr>\n");
            }
            h.push_str("</table>\n");
        }
        // 画像を読み終えてから印刷の窓を出す
        h.push_str(
            "<script>document.getElementById('printed').textContent=new Date().toLocaleString();\
             window.addEventListener('load',function(){setTimeout(function(){window.print()},200)});</script>\n",
        );
        h.push_str("</body></html>\n");
        h
    }
}

/// 一時フォルダの印刷の HTML のパス（名前に解析の名前と時刻）
#[cfg(not(target_arch = "wasm32"))]
fn temp_path(cmd: &str) -> std::path::PathBuf {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let safe: String = cmd
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    std::env::temp_dir()
        .join("lensbench-print")
        .join(format!("{safe}-{t}.html"))
}

/// 一時フォルダの印刷の HTML を残す時間（新しく書くときにこれより古い物を消す）
#[cfg(not(target_arch = "wasm32"))]
pub const KEEP: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// フォルダ d の印刷の HTML（*.html）のうち、時刻 now より [`KEEP`] より前に書いた物を消す（消せない物はそのまま）
#[cfg(not(target_arch = "wasm32"))]
pub fn prune(d: &std::path::Path, now: std::time::SystemTime) {
    let Ok(rd) = std::fs::read_dir(d) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "html") {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age > KEEP);
        if old {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// パスを file: の URL に（Windows の C:\ も）
#[cfg(not(target_arch = "wasm32"))]
pub fn file_url(p: &std::path::Path) -> String {
    let s = p.display().to_string().replace('\\', "/");
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}

/// 印刷の HTML を一時フォルダに書く。書いたファイル（開く URL は [`file_url`]）
#[cfg(not(target_arch = "wasm32"))]
pub fn write(cmd: &str, html: &str) -> Result<std::path::PathBuf, String> {
    let p = temp_path(cmd);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        prune(d, std::time::SystemTime::now());
    }
    std::fs::write(&p, html).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(p)
}
