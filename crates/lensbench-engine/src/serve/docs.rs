//! serve の文書の表: 1 つのプロセスで複数の系を開く（id → 場 [`Session`]）。
//!
//! - 要求の params の `doc` で文書を選ぶ。省けば既定の文書（プロセスで共通の場。`doc` の無い今までの使い方・書式は同じ）
//! - `doc_open` で空の文書を作って id を返す（`load` と同じ params を与えれば読み込む）。`doc_close` で閉じ、
//!   `doc_list` で一覧
//! - 場ごとの物: 系・元に戻す段・版 `rev`・長い要求の順番待ち・進み具合と中断・作業のファイル。全体で分け合う物:
//!   スレッドのプールとメモリの予算（同時に回る長い要求は予算を割って使う。[`Session`] の dispatch）

use super::{Bin, CallError, Session};
use crate::session::Files;
use lensbench_core::LockExt;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// 既定の文書の id（`doc` を省いた要求の文書。閉じられない）
pub const DEFAULT_DOC: &str = "default";

/// 文書の表
pub struct Docs {
    /// 既定の文書（プロセスで共通の場。同じプロセスの GUI・--http の窓も見る）
    default: Arc<Session>,
    /// `doc_open` で開いた文書
    open: Mutex<BTreeMap<String, Arc<Session>>>,
    /// 次の id の番号
    next: AtomicU64,
    /// 表の版（文書を開く・閉じるたびに 1 上がる。同じプロセスの GUI がタブを追う）
    rev: AtomicU64,
}

/// プロセスの文書の表（[`install`]。serve が作り、同じプロセスの GUI（serve --gui）も見る）
static TABLE: std::sync::OnceLock<Docs> = std::sync::OnceLock::new();

/// プロセスの文書の表を、既定の文書 default で作る（2 度目からは前に作った表を返す）
pub fn install(default: Arc<Session>) -> &'static Docs {
    TABLE.get_or_init(|| Docs::new(default))
}

/// プロセスの文書の表（まだ作っていなければ None）
pub fn table() -> Option<&'static Docs> {
    TABLE.get()
}

/// params の誤り（-32602）
fn bad(msg: impl Into<String>) -> CallError {
    CallError {
        code: -32602,
        message: msg.into(),
        kind: None,
        data_code: None,
    }
}

impl Docs {
    /// 既定の文書だけの表。`doc_open` の文書は既定の文書と同じパスの扱い・計算の既定で作る
    pub fn new(default: Arc<Session>) -> Docs {
        Docs {
            default,
            open: Mutex::new(BTreeMap::new()),
            next: AtomicU64::new(1),
            rev: AtomicU64::new(0),
        }
    }

    /// 表の版（文書を開く・閉じるたびに 1 上がる）
    pub fn rev(&self) -> u64 {
        self.rev.load(Ordering::Relaxed)
    }

    /// `doc_open` で開いた文書（id の順）
    pub fn list(&self) -> Vec<(String, Arc<Session>)> {
        self.open
            .lock_ok()
            .iter()
            .map(|(id, s)| (id.clone(), s.clone()))
            .collect()
    }

    /// 既定の文書
    pub fn default_doc(&self) -> &Arc<Session> {
        &self.default
    }

    /// id の文書（None・`"default"` は既定の文書）。閉じた・無い id は誤り
    pub fn get(&self, doc: Option<&str>) -> Result<Arc<Session>, CallError> {
        match doc {
            None | Some(DEFAULT_DOC) => Ok(self.default.clone()),
            Some(id) => self.open.lock_ok().get(id).cloned().ok_or_else(|| {
                bad(format!(
                    "no document {id:?} (closed, or not opened with doc_open)"
                ))
            }),
        }
    }

    /// 要求を 1 つ処理する: params の `doc` で文書を選び、その場に渡す（`doc_open`・`doc_close`・`doc_list` は表が答える）
    pub fn handle(
        &self,
        method: &str,
        params: &Value,
        bins: Vec<Bin>,
        threads: Option<usize>,
    ) -> Result<(Value, Vec<Bin>), CallError> {
        let (doc, rest) = split_doc(params)?;
        let p = rest.as_ref().unwrap_or(params);
        match method {
            "doc_open" => self.doc_open(doc.as_deref(), p, threads),
            "doc_close" => self.doc_close(doc.as_deref()),
            "doc_list" => Ok(self.doc_list()),
            _ => {
                let sess = self.get(doc.as_deref())?;
                // gui_open は同じプロセスの GUI に頼む（GUI はその文書のタブを出す。doc はそのまま渡す）
                if method == "gui_open" {
                    return self.default.handle(method, params, bins, threads);
                }
                sess.handle(method, p, bins, threads)
            }
        }
    }

    /// 空の文書を作る（params に `load` の引数があれば読み込む。読めなければ文書は作らない）
    fn doc_open(
        &self,
        doc: Option<&str>,
        p: &Value,
        threads: Option<usize>,
    ) -> Result<(Value, Vec<Bin>), CallError> {
        if doc.is_some() {
            return Err(bad(
                "doc_open makes a new document (the id is returned; don't give doc)",
            ));
        }
        let files: Files = self.default.files().clone();
        let sess = Arc::new(Session::with_scope(files, self.default.scope().clone()));
        let empty = p.as_object().is_none_or(|o| o.is_empty());
        let loaded = if empty {
            Value::Null
        } else {
            sess.handle("load", p, Vec::new(), threads)?.0
        };
        let id = format!("d{}", self.next.fetch_add(1, Ordering::Relaxed));
        self.open.lock_ok().insert(id.clone(), sess);
        self.rev.fetch_add(1, Ordering::Relaxed);
        Ok((json!({ "doc": id, "loaded": loaded }), Vec::new()))
    }

    /// 文書を閉じる: 処理している要求に中断を頼み、表から外す（既定の文書は閉じられない）。作業のファイルは場を捨てるとき
    /// （[`Session`] の Drop）に消える: 回っている要求が無ければすぐ、あれば最後の要求が抜けたとき（途中でファイルを消さない）
    fn doc_close(&self, doc: Option<&str>) -> Result<(Value, Vec<Bin>), CallError> {
        let id = match doc {
            None => return Err(bad("doc_close needs doc (the id from doc_open)")),
            Some(DEFAULT_DOC) => return Err(bad("the default document can't be closed")),
            Some(id) => id,
        };
        let sess = self.open.lock_ok().remove(id).ok_or_else(|| {
            bad(format!(
                "no document {id:?} (closed, or not opened with doc_open)"
            ))
        })?;
        self.rev.fetch_add(1, Ordering::Relaxed);
        sess.cancel_all();
        drop(sess);
        Ok((json!({ "closed": id }), Vec::new()))
    }

    /// 文書の一覧: `doc`・`default`・`file`（読み込んだ系のファイル、無ければ null）・`rev`・`running`
    fn doc_list(&self) -> (Value, Vec<Bin>) {
        let row = |id: &str, s: &Session| {
            json!({
                "doc": id,
                "default": id == DEFAULT_DOC,
                "file": s.file().map(|f| f.to_string_lossy().into_owned()),
                "rev": s.rev(),
                "running": s.busy(),
            })
        };
        let mut v = vec![row(DEFAULT_DOC, &self.default)];
        v.extend(self.open.lock_ok().iter().map(|(id, s)| row(id, s)));
        (json!({ "docs": v }), Vec::new())
    }

    /// 全部の文書の作業のファイルを消す（serve の `shutdown`）
    pub fn remove_work_files(&self) {
        self.default.remove_work_files();
        for s in self.open.lock_ok().values() {
            s.remove_work_files();
        }
    }
}

/// params から `doc` を外す（無ければ写さない）。`doc` は文字列か null
fn split_doc(params: &Value) -> Result<(Option<String>, Option<Value>), CallError> {
    let Some(d) = params.get("doc") else {
        return Ok((None, None));
    };
    let doc = match d {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        _ => return Err(bad("doc must be a string (the id from doc_open)")),
    };
    let mut rest = params.clone();
    if let Some(o) = rest.as_object_mut() {
        o.remove("doc");
    }
    Ok((doc, Some(rest)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docs_are_separate() {
        let d = Docs::new(Arc::new(Session::new()));
        let call = |m: &str, p: Value| d.handle(m, &p, Vec::new(), Some(1));
        let a = call("doc_open", json!({})).unwrap().0["doc"]
            .as_str()
            .unwrap()
            .to_string();
        let b = call("doc_open", json!({})).unwrap().0["doc"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(a, b);
        let list = call("doc_list", json!({})).unwrap().0;
        assert_eq!(list["docs"].as_array().unwrap().len(), 3);
        assert_eq!(list["docs"][0]["doc"], DEFAULT_DOC);
        // 空の文書の誤りは文書ごと
        assert!(call("system", json!({ "doc": a })).is_err());
        assert!(call("ping", json!({ "doc": a })).is_ok());
        // 閉じた id・無い id・既定の文書を閉じるのは誤り
        call("doc_close", json!({ "doc": a })).unwrap();
        let e = call("ping", json!({ "doc": a })).unwrap_err();
        assert_eq!(e.code, -32602);
        assert!(call("doc_close", json!({ "doc": a })).is_err());
        assert!(call("doc_close", json!({ "doc": DEFAULT_DOC })).is_err());
        assert!(call("doc_close", json!({})).is_err());
        assert!(call("ping", json!({ "doc": 3 })).is_err());
        assert!(call("ping", json!({ "doc": b })).is_ok());
        assert!(call("ping", json!({ "doc": DEFAULT_DOC })).is_ok());
    }
}
