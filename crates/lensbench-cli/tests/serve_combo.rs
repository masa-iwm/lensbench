//! serve の場の組合せ（`combo_set`・`combo_get`・`combo_edit`）: 組合せを置くと組合せのプロジェクトを読み、
//! 書き換えると読み直す。元に戻す段に組合せも載り、組合せを置いている間の set・edit は断る

use lensbench_combo::combo::Combo;
use lensbench_engine::Session;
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

/// 平板 2 枚の組合せ
fn sample() -> Combo {
    let mut c = Combo::default();
    c.insert_plane(0);
    c.insert_plane(1);
    c
}

#[test]
fn combo_is_the_session_document() {
    let sv = Session::new();
    assert_eq!(call(&sv, "combo_get", json!({}))["combo"], Value::Null);
    // 組合せが無ければ combo_edit は誤り
    assert!(sv.call("combo_edit", &json!({ "ops": [] }), None).is_err());
    let c = sample();
    let r0 = sv.rev();
    let v = call(
        &sv,
        "combo_set",
        json!({ "combo": c, "glass_dirs": [path("tests/glass")] }),
    );
    assert!(v["surfaces"].as_u64().unwrap() >= 5, "{v}");
    assert!(sv.rev() > r0);
    let got: Combo =
        serde_json::from_value(call(&sv, "combo_get", json!({}))["combo"].clone()).unwrap();
    assert_eq!(got, c);
    // 組合せを置いている間は set・edit を断る
    for (m, p) in [
        ("set", json!({ "values": { "1.t": 3.0 } })),
        (
            "edit",
            json!({ "ops": [{ "op": "set_param", "param": "1.t", "value": 3.0 }] }),
        ),
    ] {
        let e = sv.call(m, &p, None).unwrap_err();
        assert!(e.message.contains("combo_edit"), "{m}: {}", e.message);
    }
    // 書き換え: 絞りから最初の要素までを変えると系も変わる
    let t0 = c.stop_gap;
    // 絞り（面 1）の後の間隔
    let gap = |sv: &Session| {
        call(sv, "get", json!({ "param": "1.t" }))["value"]
            .as_f64()
            .unwrap()
    };
    assert_eq!(gap(&sv), t0);
    let r1 = sv.rev();
    call(
        &sv,
        "combo_edit",
        json!({ "ops": [{ "path": ["stop_gap"], "value": t0 + 5.0 }] }),
    );
    assert!(sv.rev() > r1);
    let combo = |sv: &Session| call(sv, "combo_get", json!({}))["combo"].clone();
    assert_eq!(combo(&sv)["stop_gap"], json!(t0 + 5.0));
    assert_eq!(gap(&sv), t0 + 5.0);
    // 同じ値への書き換えは読み直さない
    let r2 = sv.rev();
    let v = call(
        &sv,
        "combo_edit",
        json!({ "ops": [{ "path": ["stop_gap"], "value": t0 + 5.0 }] }),
    );
    assert_eq!(v["changed"], json!(false));
    assert_eq!(sv.rev(), r2);
    // 場所の無い書き換えは引数の誤りで、何も変えない
    let e = sv
        .call(
            "combo_edit",
            &json!({ "ops": [{ "path": ["picks", 99, "air"], "value": 1.0 }] }),
            None,
        )
        .unwrap_err();
    assert_eq!(e.code, -32602, "{}", e.message);
    assert_eq!(sv.rev(), r2);
    // 元に戻すと組合せも戻り、やり直すと進む
    call(&sv, "undo", json!({}));
    assert_eq!(combo(&sv)["stop_gap"], json!(t0));
    assert_eq!(gap(&sv), t0);
    call(&sv, "redo", json!({}));
    assert_eq!(combo(&sv)["stop_gap"], json!(t0 + 5.0));
    // 読み直しは今の組合せを組み直す（段を戻した後でも）
    call(&sv, "undo", json!({}));
    call(&sv, "reload", json!({ "history": "keep" }));
    assert_eq!(combo(&sv)["stop_gap"], json!(t0));
    assert_eq!(gap(&sv), t0);
    // ふつうの load は組合せを外す（set が通る）
    call(
        &sv,
        "load",
        json!({ "file": path("tests/refs/A0/system.zmx"), "glass_dirs": [path("tests/glass")] }),
    );
    assert_eq!(combo(&sv), Value::Null);
    call(&sv, "set", json!({ "values": { "3.t": 5.0 } }));
}

#[test]
fn combo_set_checks_its_input() {
    let sv = Session::new();
    let e = sv.call("combo_set", &json!({}), None).unwrap_err();
    assert_eq!(e.code, -32602);
    let e = sv
        .call("combo_set", &json!({ "combo": { "picks": 3 } }), None)
        .unwrap_err();
    assert_eq!(e.code, -32602, "{}", e.message);
    // ファイルを読み書きしない場（--allow-remote）では使えない
    let sv = Session::with_files(lensbench_engine::Files::Deny);
    let e = sv
        .call("combo_set", &json!({ "combo": sample() }), None)
        .unwrap_err();
    assert!(e.message.contains("--allow-remote"), "{}", e.message);
}

/// --root の場では、組合せの中のパス（.zmx の玉など）も root の下だけ（外なら読まずに誤り）
#[test]
fn combo_paths_stay_under_root() {
    use lensbench_combo::combo::{ElemKind, Pick};
    let canon = |f: &str| Path::new(&path(f)).canonicalize().unwrap();
    let mut c = Combo::default();
    c.picks.push(Pick {
        kind: ElemKind::Zmx,
        path: canon("examples/lenses/LB/BCX-50.zmx").display().to_string(),
        ..Default::default()
    });
    let glass = json!([canon("tests/glass").display().to_string()]);
    // root の下なら読める
    let sv = Session::with_files(lensbench_engine::Files::Root(canon(".")));
    let v = call(&sv, "combo_set", json!({ "combo": c, "glass_dirs": glass }));
    assert!(v["surfaces"].as_u64().unwrap() >= 4, "{v}");
    // root の外の .zmx・ファイルは読まない。作業のファイルのパスは誤りの文に出さない
    let sv = Session::with_files(lensbench_engine::Files::Root(canon("tests/glass")));
    let e = sv
        .call(
            "combo_set",
            &json!({ "combo": c, "glass_dirs": glass }),
            None,
        )
        .unwrap_err();
    assert!(e.message.contains("outside --root"), "{}", e.message);
    assert!(!e.message.contains("combo.json"), "{}", e.message);
    // 置いた組合せを書き換えて外を指すのも同じ
    let ok = sample();
    call(
        &sv,
        "combo_set",
        json!({ "combo": ok, "glass_dirs": glass }),
    );
    let r = sv.rev();
    let e = sv
        .call(
            "combo_edit",
            &json!({ "ops": [{ "path": ["picks", 0], "value": c.picks[0] }] }),
            None,
        )
        .unwrap_err();
    assert!(e.message.contains("outside --root"), "{}", e.message);
    assert_eq!(sv.rev(), r);
}
