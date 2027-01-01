//! serve の文書の表（`doc_open`・`doc_close`・`doc_list` と params の `doc`）: 2 つの系を同じプロセスで開き、
//! 片方の変更・元に戻す・中断・長い要求がもう片方に効かないこと。`doc` を省けば既定の文書

use lensbench_engine::serve::docs::{Docs, DEFAULT_DOC};
use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn path(f: &str) -> String {
    Path::new(ROOT).join(f).display().to_string()
}

fn call(d: &Docs, m: &str, p: Value) -> Value {
    d.handle(m, &p, Vec::new(), Some(1))
        .unwrap_or_else(|e| panic!("{m}: {}", e.message))
        .0
}

fn load_args(file: &str) -> Value {
    json!({ "file": path(file), "glass_dirs": [path("tests/glass")] })
}

fn get(d: &Docs, doc: Option<&str>, k: &str) -> f64 {
    call(d, "get", json!({ "doc": doc, "param": k }))["value"]
        .as_f64()
        .unwrap()
}

#[test]
fn two_documents_are_separate() {
    let d = Docs::new(Arc::new(Session::new()));
    call(&d, "load", load_args("tests/refs/A0/system.zmx"));
    // doc_open に load の引数を与えると読み込む
    let o = call(&d, "doc_open", load_args("tests/refs/A0/system.zmx"));
    let id = o["doc"].as_str().unwrap().to_string();
    assert!(o["loaded"]["surfaces"].as_u64().unwrap() > 3, "{o}");
    let b = Some(id.as_str());
    let t0 = get(&d, None, "3.t");
    assert_eq!(get(&d, b, "3.t"), t0);
    // 片方の set・元に戻すはもう片方に効かない
    call(
        &d,
        "set",
        json!({ "doc": b, "values": { "3.t": t0 + 1.0 } }),
    );
    assert_eq!(get(&d, b, "3.t"), t0 + 1.0);
    assert_eq!(get(&d, None, "3.t"), t0);
    call(&d, "set", json!({ "values": { "3.t": t0 + 2.0 } }));
    call(&d, "undo", json!({ "doc": b }));
    assert_eq!(get(&d, b, "3.t"), t0);
    assert_eq!(get(&d, None, "3.t"), t0 + 2.0);
    assert!(d
        .handle("undo", &json!({ "doc": b }), Vec::new(), None)
        .is_err());
    // doc を省いた要求と既定の文書の id は同じ文書
    assert_eq!(get(&d, Some(DEFAULT_DOC), "3.t"), t0 + 2.0);
    // 一覧
    let l = call(&d, "doc_list", json!({}));
    let docs = l["docs"].as_array().unwrap();
    assert_eq!(docs.len(), 2);
    assert_eq!(docs[0]["default"], json!(true));
    assert_eq!(docs[1]["doc"], json!(id));
    assert!(docs[1]["file"].as_str().unwrap().ends_with("system.zmx"));
    // 片方で最適化を回している間に、もう片方の解析が返り、中断はもう片方に効かない
    let opt = json!({
        "doc": b,
        "vars": ["8.t", {"name": "6.c", "lo": 0.0, "hi": 0.05}],
        "merit": "spot",
        "terms": [{"type": "ray", "field": 1, "py": 0.7, "q": "y"}],
    });
    let r = std::thread::scope(|s| {
        let h = s.spawn(|| call(&d, "optimize", opt.clone()));
        let a = call(&d, "analyze", json!({ "cmd": "spot" }));
        assert!(a.is_object());
        // 既定の文書には走っている要求が無い（b の最適化を倒さない）
        assert_eq!(call(&d, "cancel", json!({})), json!(false));
        h.join().unwrap()
    });
    assert!(
        r["merit"].as_f64().unwrap() < r["merit0"].as_f64().unwrap(),
        "{r}"
    );
}

#[test]
fn closing_a_document_removes_its_work_files() {
    let d = Docs::new(Arc::new(Session::new()));
    let id = call(&d, "doc_open", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_string();
    let project = json!({
        "name": "doc",
        "wavelengths": [{ "um": 0.5875618 }],
        "aperture": { "type": "epd", "value": 8 },
        "fields": { "type": "angle", "points": [[0, 0]] },
        "blocks": [{ "type": "stop", "semi": 4 }, { "type": "air", "t": 20 }]
    });
    let set = json!({ "doc": id, "project": project, "glass_dirs": [path("tests/glass")] });
    call(&d, "doc_set", set.clone());
    let old = d.get(Some(&id)).unwrap().work_dir().unwrap();
    // 一時フォルダの掃除で消えても、次の文書のときに作り直す
    std::fs::remove_dir_all(&old).unwrap();
    call(&d, "doc_set", set);
    let dir = d.get(Some(&id)).unwrap().work_dir().unwrap();
    assert!(dir.is_dir(), "{}", dir.display());
    // 一時フォルダを使うほかの利用者には見えない
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
    // 既定の文書には場の文書が無い
    assert_eq!(call(&d, "doc_get", json!({}))["project"], Value::Null);
    // 回っている要求（場を持っている者）があれば、作業のファイルはそれが抜けてから消える
    let running = d.get(Some(&id)).unwrap();
    assert_eq!(
        call(&d, "doc_close", json!({ "doc": id }))["closed"],
        json!(id)
    );
    assert!(dir.is_dir());
    drop(running);
    assert!(!dir.exists());
    // 閉じた id への要求は誤り
    let e = d
        .handle("system", &json!({ "doc": id }), Vec::new(), None)
        .unwrap_err();
    assert_eq!(e.code, -32602, "{}", e.message);
    // 読めない系の doc_open は文書を作らない
    assert!(d
        .handle("doc_open", &load_args("no/such.zmx"), Vec::new(), None)
        .is_err());
    assert_eq!(
        call(&d, "doc_list", json!({}))["docs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

/// `doc_set` の `state`: 名前ならその状態、省けば前と同じ状態、null なら基本のシステム
#[test]
fn doc_set_opens_the_base_system_when_the_state_is_null() {
    let d = Docs::new(Arc::new(Session::new()));
    let project = json!({
        "name": "doc",
        "wavelengths": [{ "um": 0.5875618 }],
        "aperture": { "type": "epd", "value": 8 },
        "fields": { "type": "angle", "points": [[0, 0]] },
        "blocks": [{ "type": "stop", "semi": 4 }, { "type": "air", "id": "gap", "t": 20 }],
        "states": [{ "name": "far", "set": { "gap": { "t": 50 } } }]
    });
    let p = |more: Value| {
        let mut p = json!({ "project": project });
        let more = more.as_object().unwrap().clone();
        p.as_object_mut().unwrap().extend(more);
        p
    };
    let gap = || get(&d, None, "1.t");
    call(&d, "doc_set", p(json!({ "state": "far" })));
    assert_eq!(gap(), 50.0);
    call(&d, "doc_set", p(json!({})));
    assert_eq!(gap(), 50.0);
    call(&d, "doc_set", p(json!({ "state": null })));
    assert_eq!(gap(), 20.0);
    let e = d
        .handle("doc_set", &p(json!({ "state": 1 })), Vec::new(), None)
        .unwrap_err();
    assert_eq!(e.code, -32602, "{}", e.message);
    assert_eq!(gap(), 20.0);
}
