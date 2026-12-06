//! `lensbench_engine::serve::docs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_engine::Session;
use serde_json::{json, Value};
use std::sync::Arc;

use lensbench_engine::serve::docs::*;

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
