//! 実行の設定の組: 保存する形との往復と、回せない理由

use lensbench_docedit::runs::RunKind;
use lensbench_gui_model::run_set::sets::{Sets, KINDS};
use serde_json::{json, Value};

#[test]
fn only_changed_settings_are_kept_in_the_project() {
    let mut s = Sets::default();
    assert!(s.view().design().is_empty());
    s.thermal.temps = "-20, 60".into();
    s.tol.set.insert("trials".into(), "50".into());
    s.zoom.pmag = true;
    let d = Value::Object(s.view().design());
    assert_eq!(d["thermal"]["temps"], json!([-20.0, 60.0]));
    assert_eq!(d["tolerance"]["trials"], 50);
    assert_eq!(d.as_object().unwrap().len(), 3);
    assert_eq!(Value::Object(Sets::of_design(&d).view().design()), d);
    // 読めない種類は既定のまま、ほかは読む
    let s = Sets::of_design(&json!({"thermal": {"temps": "x"}, "zoom": {"pmag": true}}));
    assert!(s.thermal.is_empty() && s.zoom.pmag);
}

#[test]
fn a_copy_puts_back_what_was_typed() {
    let mut s = Sets::default();
    // 途中まで書いた字も
    s.thermal.temps = "20, x".into();
    s.tol.set.insert("trials".into(), "7".into());
    let copies = KINDS.map(|k| (k, s.copy(k)));
    let mut t = Sets::default();
    for (k, v) in &copies {
        t.put_back(*k, v).unwrap();
    }
    assert_eq!(s, t);
}

#[test]
fn a_run_says_what_is_missing() {
    let s = Sets::default();
    let v = s.view();
    assert!(
        v.lacks(RunKind::Optimize, &Default::default()).is_some()
            && v.lacks(RunKind::Swap, &Default::default()).is_some()
    );
    assert!(v.lacks(RunKind::Tolerance, &Default::default()).is_none());
    assert!(v.params(RunKind::Tolerance, &[]).is_ok());
    assert!(v.params(RunKind::Thermal, &[]).is_err());
    assert!(v.params(RunKind::Ghost, &[]).is_err());
}

/// .zmx に入らない設定の知らせ: 設定のある種類だけ、すでにある知らせは重ねない
#[test]
fn settings_left_out_of_the_zmx_are_added_once() {
    let mut v = serde_json::json!({ "notes": ["a"] });
    Sets::default().view().zmx_notes_into(&mut v);
    assert_eq!(v["notes"], serde_json::json!(["a"]));
    let s = Sets::of_design(&serde_json::json!({ "tolerance": { "trials": 3 } }));
    for _ in 0..2 {
        s.view().zmx_notes_into(&mut v);
        assert_eq!(v["notes"].as_array().unwrap().len(), 2, "{v}");
    }
}
