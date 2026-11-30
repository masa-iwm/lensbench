//! 系のレポートを書き出す（serve の report。GUI のメニュー）

use super::*;

/// `report` の params: 書き出すファイル（.html）と題・日付・解析の図を省くか
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportReq {
    pub file: String,
    /// 題（省略は系の名前）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// 作った日（省略は今日、UTC）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// 解析の図を省く
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_analyses: bool,
}

impl ReportReq {
    pub(crate) fn parse(p: &Value) -> Result<ReportReq, RpcErr> {
        known_keys(p, &["file", "title", "date", "no_analyses"])?;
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
        Ok(ReportReq {
            file,
            title: s("title")?.unwrap_or_default(),
            date: s("date")?,
            no_analyses,
        })
    }
}

/// report: 読み込んだ系（読み込んだ後の変更の入ったもの）のレポートを HTML で書く。プロジェクトならカタログの玉の表も
pub(super) fn report(sess: &Session, r: &ReportReq) -> Result<Value, RpcErr> {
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
    let o = crate::report::Options {
        title: r.title.clone(),
        source: c.src.path().display().to_string(),
        date: r.date.clone().unwrap_or_else(crate::report::today),
        no_analyses: r.no_analyses,
    };
    let rep = crate::report::html(&c.sys, &parts, &o)?;
    lensbench_core::vfs::write(&path, rep.html.as_bytes())
        .map_err(|e| RpcErr::app(format!("{}: {e}", path.display())))?;
    Ok(json!({
        "written": path.display().to_string(),
        "catalog_parts": parts.len(),
        "notes": rep.notes,
    }))
}
