//! 系のレポートを書き出す（serve の report。GUI のメニュー）

use super::*;

/// `report` の params: 書き出すファイル（.html か .xlsx）と題・日付・解析の図を省くか・載せる解析の図
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportReq {
    pub file: String,
    /// 題（省略は系の名前）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// 表紙に書く、開いている文書の名前（省略は読んだファイルの名前、空なら書かない）。読んだファイルが画面の一時ファイルの
    /// ときに渡す
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// 作った日（省略は今日、端末の時間帯）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// 解析の図を省く
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_analyses: bool,
    /// 載せる解析の図（解析の名前の順。省略は spot・mtf・field-curvature）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub analyses: Vec<String>,
    /// 注記つきの断面図（`labels`・`dims` のカンマ区切りか `all`。空なら注記なし、layout の `notes` と同じ）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub layout_notes: String,
    /// 節（シート）の並び（`{"items": [...]}`）。省略はプロジェクトの `design.report`、それも無ければ既定の並びに analyses
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<crate::report::ReportLayout>,
}

impl ReportReq {
    pub(crate) fn parse(p: &Value) -> Result<ReportReq, RpcErr> {
        known_keys(
            p,
            &[
                "file",
                "title",
                "source",
                "date",
                "no_analyses",
                "analyses",
                "layout_notes",
                "layout",
            ],
        )?;
        let file = p["file"]
            .as_str()
            .ok_or_else(|| RpcErr::params("report needs file"))?
            .to_string();
        let s = |k: &str| -> Result<Option<String>, RpcErr> {
            match &p[k] {
                Value::Null => Ok(None),
                Value::String(t) => Ok(Some(t.clone())),
                _ => Err(RpcErr::params(format!("report {k} must be a string"))),
            }
        };
        let no_analyses = match &p["no_analyses"] {
            Value::Null => false,
            Value::Bool(b) => *b,
            _ => return Err(RpcErr::params("report no_analyses must be true or false")),
        };
        let analyses = match &p["analyses"] {
            Value::Null => Vec::new(),
            Value::Array(a) => a
                .iter()
                .map(|x| x.as_str().map(String::from))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| {
                    RpcErr::params("report analyses must be a list of analysis names")
                })?,
            _ => {
                return Err(RpcErr::params(
                    "report analyses must be a list of analysis names",
                ))
            }
        };
        for n in &analyses {
            crate::report::check_analysis(n).map_err(RpcErr::params)?;
        }
        let layout = match &p["layout"] {
            Value::Null => None,
            v => {
                if !analyses.is_empty() {
                    return Err(RpcErr::params(
                        "report takes either layout or analyses, not both",
                    ));
                }
                let l = crate::report::ReportLayout::from_value(v).map_err(RpcErr::params)?;
                crate::report::check_layout(&l).map_err(RpcErr::params)?;
                Some(l)
            }
        };
        let layout_notes = s("layout_notes")?.unwrap_or_default();
        layout_notes
            .parse::<crate::layout::NoteSel>()
            .map_err(RpcErr::params)?;
        Ok(ReportReq {
            file,
            title: s("title")?.unwrap_or_default(),
            source: s("source")?,
            date: s("date")?,
            no_analyses,
            analyses,
            layout_notes,
            layout,
        })
    }
}

/// report: 読み込んだ系（読み込んだ後の変更の入ったもの）のレポートを HTML か Excel のブック（.xlsx）で書く。プロジェクトならカタログの玉の表も
#[doc(hidden)]
pub fn report(sess: &Session, r: &ReportReq) -> Result<Value, RpcErr> {
    let path = sess.files.check_path(Path::new(&r.file), true)?;
    let c = sess.shown_full()?;
    let at = sess
        .served()
        .as_ref()
        .map(|x| x.at.clone())
        .unwrap_or_default();
    let placed = crate::session::with_source(sess, crate::defs::bom::placements)??;
    let o = crate::report::Options {
        title: r.title.clone(),
        source: (r.source.clone()).unwrap_or_else(|| c.src.path().display().to_string()),
        date: r.date.clone().unwrap_or_else(crate::report::today),
        no_analyses: r.no_analyses,
        analyses: r.analyses.clone(),
        layout: match &r.layout {
            Some(l) => Some(l.clone()),
            None if r.analyses.is_empty() => {
                crate::report::project_layout(c.src.project()).map_err(RpcErr::params)?
            }
            None => None,
        },
        layout_notes: r.layout_notes.parse().map_err(RpcErr::params)?,
        state: crate::report::state_label(&c.sys, &c.spec, &at),
    };
    // 状態ごとの系にも読み込んだ後の変更を当てる（当てられなければ注意、読めなければ状態の節を省いて注意）
    let states = match crate::report::states_sel(&c.spec) {
        Some(l) => super::layout::overlaid(&c.spec, &l, Some(&c)).map_err(|e| e.msg),
        None => Ok((Vec::new(), Vec::new())),
    };
    let (bytes, notes) = crate::session::with_source(sess, |src| {
        let cx = lensbench_analysis::Cx {
            system: &c.sys,
            source: Some(src),
        };
        Ok::<_, RpcErr>(if crate::report::is_xlsx(&path) {
            let b = crate::report::xlsx(&cx, &placed, &o, &states)?;
            (b.bytes, b.notes)
        } else {
            let rep = crate::report::html(&cx, &placed, &o, &states)?;
            (rep.html.into_bytes(), rep.notes)
        })
    })??;
    lensbench_core::vfs::write(&path, &bytes)
        .map_err(|e| RpcErr::app(format!("{}: {e}", path.display())))?;
    Ok(json!({
        "written": path.display().to_string(),
        "parts": placed.len(),
        "notes": notes,
    }))
}

/// `drawing` の params: 書き出すファイル（.html か .svg）、題・日付、公差の設定（tolerance の JSON のオブジェクトか
/// そのファイル）、カタログ品も描くか、描く要素の名前
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawingReq {
    pub file: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<Value>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub catalog: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<String>,
}

impl DrawingReq {
    pub(crate) fn parse(p: &Value) -> Result<DrawingReq, RpcErr> {
        known_keys(
            p,
            &["file", "title", "date", "tolerance", "catalog", "elements"],
        )?;
        serde_json::from_value(p.clone()).map_err(|e| RpcErr::params(format!("drawing: {e}")))
    }
}

/// drawing: 読み込んだ系の要素の図面（ISO 10110）を書く
#[doc(hidden)]
pub fn drawing(sess: &Session, r: &DrawingReq) -> Result<Value, RpcErr> {
    use crate::report::drawing as dr;
    let path = sess.files.check_path(Path::new(&r.file), true)?;
    let c = sess.current_full()?;
    let blocks = sess
        .served()
        .as_ref()
        .map(|x| x.blocks.clone())
        .unwrap_or_default();
    let parts = c
        .src
        .project()
        .map(|p| crate::report::catalog_parts(p, &blocks))
        .unwrap_or_default();
    // 公差の設定はオブジェクトか、その JSON のファイル
    let tolerance =
        match &r.tolerance {
            Some(Value::String(f)) => {
                let p = sess.files.check_path(Path::new(f), false)?;
                let t = lensbench_core::vfs::read_to_string(&p)
                    .map_err(|e| RpcErr::app(format!("{}: {e}", p.display())))?;
                Some(serde_json::from_str::<Value>(&t).map_err(|e| {
                    RpcErr::params(format!("{} JSON can't be read: {e}", p.display()))
                })?)
            }
            x => x.clone(),
        };
    let (vendors, reversed) = crate::load::tolerance_vendors_in(&c.src);
    let o = dr::DrawingOptions {
        title: r.title.clone(),
        date: r.date.clone().unwrap_or_else(crate::report::today),
        tolerance,
        vendors,
        reversed,
        catalog: r.catalog,
        only: r.elements.clone(),
    };
    let (v, notes) = dr::drawings(&c.sys, &parts, &o)?;
    if v.is_empty() {
        let none = "no elements to draw (catalog elements are left out: draw them with --catalog on the command line, or catalog: true in serve)";
        return Err(RpcErr::app(dr::nothing_drawn(&notes, none)));
    }
    let title = if o.title.is_empty() {
        c.sys.name.clone()
    } else {
        o.title.clone()
    };
    let written = dr::write_drawings(&path, &title, &v)?;
    Ok(json!({
        "written": written.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "elements": v.iter().map(|d| json!({ "name": d.name, "surfaces": [d.first, d.last], "part": d.part })).collect::<Vec<_>>(),
        "notes": notes,
    }))
}
