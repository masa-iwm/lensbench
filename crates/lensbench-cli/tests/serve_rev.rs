//! serve の場の版（[`Session::rev`]）と `gui_open`: 系か段を変える要求だけで版が上がり、読むだけ・書き出しでは
//! 変わらない。同じプロセスの GUI（serve --gui）が外からの変更に追いつくのに使う

use lensbench_engine::{GuiErr, Session};
use serde_json::{json, Value};
use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn call(sv: &Session, m: &str, p: Value) -> Value {
    sv.call(m, &p, None)
        .unwrap_or_else(|e| panic!("{m}: {}", e.message))
}

fn path(f: &str) -> String {
    Path::new(ROOT).join(f).display().to_string()
}

#[test]
fn rev_follows_system_and_history_changes() {
    let sv = Session::new();
    let r0 = sv.rev();
    // 読めなかった load は系を変えない
    assert!(sv
        .call("load", &json!({ "file": path("no/such.zmx") }), None)
        .is_err());
    assert_eq!(sv.rev(), r0);
    call(
        &sv,
        "load",
        json!({ "file": path("tests/refs/A0/system.zmx"), "glass_dirs": [path("tests/glass")] }),
    );
    let r1 = sv.rev();
    assert!(r1 > r0);
    // 読むだけの要求・書き出しでは変わらない
    call(&sv, "system", json!({}));
    call(&sv, "surface", json!({ "surface": 1 }));
    call(&sv, "history", json!({}));
    call(&sv, "analyze", json!({ "cmd": "spot" }));
    let out = std::env::temp_dir().join(format!("lb-serve-rev-{}.zmx", std::process::id()));
    call(&sv, "write", json!({ "path": out.display().to_string() }));
    let _ = std::fs::remove_file(&out);
    assert_eq!(sv.rev(), r1);
    // set・edit・元に戻す・やり直す・読み直す
    let t = call(&sv, "get", json!({ "param": "3.t" }))["value"]
        .as_f64()
        .unwrap();
    call(&sv, "set", json!({ "values": { "3.t": t + 1.0 } }));
    let r2 = sv.rev();
    assert!(r2 > r1);
    call(
        &sv,
        "edit",
        json!({ "ops": [{ "op": "set_param", "param": "3.t", "value": t + 2.0 }] }),
    );
    let r3 = sv.rev();
    assert!(r3 > r2);
    call(&sv, "undo", json!({}));
    let r4 = sv.rev();
    assert!(r4 > r3);
    call(&sv, "redo", json!({}));
    assert!(sv.rev() > r4);
    // 戻す段が無い undo は変えない
    let r5 = sv.rev();
    assert!(sv.call("redo", &json!({}), None).is_err());
    assert_eq!(sv.rev(), r5);
    call(&sv, "reload", json!({}));
    assert!(sv.rev() > r5);
}

#[test]
fn gui_open_needs_a_gui() {
    let sv = Session::new();
    let e = sv.call("gui_open", &json!({}), None).unwrap_err();
    assert!(e.message.contains("serve --gui"), "{}", e.message);
    // GUI が受ければその答え（GUI の誤りは種類で code を分ける）
    sv.set_gui(Some(Box::new(|p: &Value| match p["panel"].as_str() {
        Some("bad") => Err(GuiErr::Params("no panel bad".into())),
        Some("closed") => Err(GuiErr::App("the window is closed".into())),
        p => Ok(json!({ "opened": p })),
    })));
    let v = call(&sv, "gui_open", json!({ "panel": "Layout" }));
    assert_eq!(v["opened"], "Layout");
    let e = sv
        .call("gui_open", &json!({ "panel": "bad" }), None)
        .unwrap_err();
    assert_eq!(e.code, -32602);
    let e = sv
        .call("gui_open", &json!({ "panel": "closed" }), None)
        .unwrap_err();
    assert_eq!(e.code, -32000);
    sv.set_gui(None);
    assert!(sv.call("gui_open", &json!({}), None).is_err());
}
