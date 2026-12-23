//! 解析の窓の印刷: 図の画像（か結果の表）と設定の見出しを HTML にしてブラウザで開き、ブラウザの印刷の窓を出す
//! （プリンタを選べ、PDF にも保存できる。アプリ版は一時フォルダに書いて既定のブラウザで、Web 版は新しいタブで開く）

use lensbench_gui_model::results::tables::Table;

/// 印刷する中身
#[derive(Default)]
pub(crate) struct PrintDoc {
    /// 題（解析の名前）
    pub title: String,
    /// 見出しの行（名前, 値）: 系・視野・波長・設定など
    pub lines: Vec<(String, String)>,
    /// 図の画像（PNG）
    pub png: Option<Vec<u8>>,
    /// 図に付く注意（図の下に並べる。表で刷るときは表に入っている）
    pub notes: Vec<String>,
    /// 図が無いときの結果の表
    pub tables: Vec<Table>,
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

impl PrintDoc {
    /// 印刷の HTML（開くと印刷の窓を出す。日時は開いたときのもの）
    pub(crate) fn html(&self, printed: &str) -> String {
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
             img{max-width:100%;height:auto;margin-top:8px}\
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
            esc(printed)
        ));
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
        for t in &self.tables {
            if !t.name.is_empty() {
                h.push_str(&format!("<h2>{}</h2>\n", esc(&t.name)));
            }
            h.push_str("<table><tr>");
            for c in &t.cols {
                h.push_str(&format!("<th>{}</th>", esc(c)));
            }
            h.push_str("</tr>\n");
            for r in &t.rows {
                h.push_str("<tr>");
                for c in r {
                    h.push_str(&format!("<td>{}</td>", esc(c.as_str())));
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

/// Web 版の印刷の blob URL を放すまでの時間 [ms]
#[cfg(target_arch = "wasm32")]
const REVOKE_MS: i32 = 60_000;

/// 一時フォルダの印刷の HTML を残す時間（新しく書くときにこれより古い物を消す）
#[cfg(not(target_arch = "wasm32"))]
const KEEP: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// フォルダ d の印刷の HTML（*.html）のうち、時刻 now より [`KEEP`] より前に書いた物を消す（消せない物はそのまま）
#[cfg(not(target_arch = "wasm32"))]
fn prune(d: &std::path::Path, now: std::time::SystemTime) {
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
fn file_url(p: &std::path::Path) -> String {
    let s = p.display().to_string().replace('\\', "/");
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}

/// 印刷の HTML をブラウザで開く（アプリ版は一時フォルダに書く）。開いたファイル（Web 版は None）
pub(crate) fn open(
    ctx: &egui::Context,
    cmd: &str,
    html: String,
) -> Result<Option<std::path::PathBuf>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let p = temp_path(cmd);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            prune(d, std::time::SystemTime::now());
        }
        std::fs::write(&p, html).map_err(|e| format!("{}: {e}", p.display()))?;
        ctx.open_url(egui::OpenUrl::new_tab(file_url(&p)));
        Ok(Some(p))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (ctx, cmd);
        let run = || -> Option<()> {
            let parts = js_sys::Array::of1(&wasm_bindgen::JsValue::from_str(&html));
            let opts = web_sys::BlobPropertyBag::new();
            opts.set_type("text/html");
            let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts).ok()?;
            let url = web_sys::Url::create_object_url_with_blob(&blob).ok()?;
            let Some(win) = web_sys::window() else {
                let _ = web_sys::Url::revoke_object_url(&url);
                return None;
            };
            let opened = win.open_with_url_and_target(&url, "_blank").ok().flatten();
            if opened.is_none() {
                let _ = web_sys::Url::revoke_object_url(&url);
                return None;
            }
            // 開いた窓が読み終えた後に URL を放す（すぐ放すと読み込みが間に合わないことがある）
            use wasm_bindgen::JsCast;
            let u = url.clone();
            let f = wasm_bindgen::closure::Closure::once_into_js(move || {
                let _ = web_sys::Url::revoke_object_url(&u);
            });
            let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                f.unchecked_ref(),
                REVOKE_MS,
            );
            Some(())
        };
        run().map(|_| None).ok_or_else(|| {
            lensbench_gui_base::i18n::tr(
                "The browser did not open the print page (pop-ups blocked?)",
            )
            .to_string()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    /// 見出し・画像・表が入り、文字は書き換える。開くと印刷の窓を出す
    #[test]
    fn html_has_the_parts() {
        let d = PrintDoc {
            title: "Spot <1>".into(),
            lines: vec![("System".into(), "a&b".into())],
            png: Some(vec![1, 2, 3]),
            notes: vec!["capped at n<max".into()],
            tables: vec![Table {
                name: "rows".into(),
                cols: vec!["x".into()],
                rows: vec![vec![lensbench_gui_model::results::tables::Cell::Num(
                    "1".into(),
                )]],
                kind: lensbench_gui_model::results::tables::Kind::Rows,
            }],
        };
        let h = d.html("Printed");
        assert!(h.contains("<title>Spot &lt;1&gt;</title>"));
        assert!(h.contains("<td>a&amp;b</td>"));
        assert!(h.contains("data:image/png;base64,AQID"));
        assert!(h.contains("<p>⚠ capped at n&lt;max</p>"));
        assert!(h.contains("<th>x</th>") && h.contains("<td>1</td>"));
        assert!(h.contains("window.print()"));
    }

    /// 1 日より前に書いた印刷の HTML だけを消す
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn prune_removes_old_html_only() {
        let d = std::env::temp_dir().join(format!("lb-print-prune-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (h, t) = (d.join("spot-1.html"), d.join("note.txt"));
        std::fs::write(&h, "x").unwrap();
        std::fs::write(&t, "x").unwrap();
        let now = std::time::SystemTime::now();
        prune(&d, now);
        assert!(h.exists() && t.exists());
        prune(&d, now + KEEP + std::time::Duration::from_secs(60));
        assert!(!h.exists() && t.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn file_urls() {
        assert_eq!(
            file_url(std::path::Path::new("/tmp/a.html")),
            "file:///tmp/a.html"
        );
    }
}
