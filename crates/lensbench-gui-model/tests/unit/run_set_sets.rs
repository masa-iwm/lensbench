//! 実行の設定の組: 保存する形との往復と、回せない理由

use lensbench_docedit::runs::RunKind;
use lensbench_gui_model::run_set::sets::{Sets, KINDS};
use lensbench_gui_model::run_set::unread::{not_saved, Unread};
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

/// 読めない設定は種類ごとに知らせ、設定し直すまで元の値を保存に残す。知らない鍵・違う型を黙って落とさない
#[test]
fn unread_settings_are_told_and_kept() {
    let d = json!({
        "optimize": {"variables": ["1.t"], "iters": 7},
        "tolerance": {"trials": 3},
        "swap": {"slots": [{"block": "L1", "choices": []}]},
        "zoom": {"targets": {"a": 1}},
        "thermal": {"temps": "x"},
        "analyses": {"nsc": {"rays": 9}, "pst": 3},
        "report": {"items": 5},
    });
    let u = Unread::of(&d);
    let t = u.texts();
    let names = [
        "optimize",
        "swap",
        "zoom",
        "thermal",
        "analyses.pst",
        "report",
    ];
    assert_eq!(t.len(), names.len(), "{t:#?}");
    for (t, n) in t.iter().zip(names) {
        assert!(t.contains(&format!("design.{n} ")), "{t}");
    }
    assert!(
        t[0].contains("variables") && t[1].contains("choices"),
        "{t:#?}"
    );
    let mut s = Sets::of_design(&d);
    let mut v = s.view().design();
    assert_eq!(v.keys().collect::<Vec<_>>(), ["tolerance"]);
    v.insert("analyses".into(), json!({"nsc": {"rays": 9}}));
    u.fill(&mut v, |_| false);
    let mut all = Value::Object(v);
    let trials = all["tolerance"]["trials"].take();
    assert_eq!(trials, 3);
    for k in ["optimize", "swap", "zoom", "thermal", "analyses", "report"] {
        assert_eq!(all[k], d[k], "{k}");
    }
    // 設定し直した種類は画面の値
    s.thermal.temps = "60".into();
    let mut v = s.view().design();
    u.fill(&mut v, |_| false);
    assert_eq!(v["thermal"]["temps"], json!([60.0]));
    let v = Value::Object(v);
    assert_eq!(Unread::of(&v).texts().len(), names.len() - 1);
}

/// 欄に出る誤り（数でない範囲・無い項の値）は、欄で直せるように読む。直すまでは知らせて、元の値を保存に残す。変数の無い
/// 最適化の設定も残る
#[test]
fn settings_that_can_be_corrected_in_the_fields_are_read() {
    let d = json!({"optimize": {"iters": 7}});
    assert!(Unread::of(&d).is_empty());
    let s = Sets::of_design(&d);
    assert_eq!(s.view().design()["optimize"]["iters"], 7);
    let d = json!({"optimize": {"vars": ["1.t"], "rings": "many"}});
    let u = Unread::of(&d);
    assert!(u.texts().len() == 1 && u.texts()[0].contains("design.optimize has"));
    let mut s = Sets::of_design(&d);
    assert!(s.opt.has_vars());
    assert_eq!(save(&u, &s), d);
    // 直せば画面の値、消せば残さない
    s.opt.set.insert("rings".into(), "5".into());
    assert_eq!(save(&u, &s)["optimize"]["rings"], 5);
    s.opt = lensbench_gui_model::run_set::opt::OptSet::new();
    assert_eq!(save(&u, &s), json!({}));
}

/// 画面の設定 s の、保存する `design`
fn save(u: &Unread, s: &Sets) -> Value {
    let mut v = s.view().design();
    u.fill(&mut v, |k| s.view().saved(k).is_err());
    Value::Object(v)
}

/// 正しい設定のどこか 1 つを違う型・知らない鍵に替えても、開いて保存するだけで黙って消えない（知らせて元の値が残るか、
/// 書いた値がそのまま残る）。知らない解析の名前も残る
#[test]
fn no_wrong_value_is_lost_without_a_word() {
    let term = json!([{"type": "paraxial", "q": "efl", "target": 50.0, "weight": 2.0}]);
    let base = json!({
        "optimize": {"vars": [{"name": "1.t", "lo": 1.0, "hi": 9.0, "configs": [1]}, "2.c"], "terms": term,
            "iters": 7, "rings": 4, "merit": "wavefront", "reference": "chief"},
        "tolerance": {"trials": 30, "compensators": [{"param": "3.t", "lo": -1.0, "hi": 1.0}],
            "lenses": {"L1": {"thickness": 0.1}}, "groups": {"G": {"decenter": 0.1, "tilt": 0.2}},
            "tols": [{"param": "1.c", "pm": 0.01}], "terms": term, "seed": 3},
        "swap": {"slots": [{"block": "L1", "filter": {"efl": [40.0, 60.0]}}], "vars": ["2.t=1:3"],
            "states": ["a"], "state_vars": ["1.t"], "terms": term, "starts": []},
        "zoom": {"states": {"a": {"on": true, "target": "5"}}, "vars": [{"name": "1.t", "lo": "1", "hi": "2"}]},
        "thermal": {"temps": [20.0, 60.0], "pressures": [1.0, 0.5]},
        "analyses": {"foo": {"a": 1}},
    });
    assert!(holds(
        &save(&Unread::of(&base), &Sets::of_design(&base)),
        &base
    ));
    assert_eq!(
        Unread::of(&base).texts().len(),
        1,
        "{:#?}",
        Unread::of(&base).texts()
    );
    let mut paths = Vec::new();
    walk(&base, String::new(), &mut paths);
    let mut lost = Vec::new();
    for p in paths.iter().filter(|p| !p.is_empty()) {
        let at = base.pointer(p).unwrap();
        let mut bad = vec![
            json!({"zz": 1}),
            json!("zzq"),
            json!(77.5),
            json!([{"zz": 2}]),
            json!(true),
        ];
        if let Some(o) = at.as_object() {
            let mut o = o.clone();
            o.insert("zzkey".into(), 5.into());
            bad.push(o.into());
        }
        for b in bad {
            let mut d = base.clone();
            *d.pointer_mut(p).unwrap() = b;
            let v = save(&Unread::of(&d), &Sets::of_design(&d));
            if !holds(&v, &d) {
                let kind = p.split('/').nth(1).unwrap();
                lost.push(format!("{p} = {}: {}", d.pointer(p).unwrap(), v[kind]));
            }
        }
    }
    assert!(
        paths.len() > 50 && lost.is_empty(),
        "{} lost:\n{}",
        lost.len(),
        lost.join("\n")
    );
}

/// 書いた値 was が全部 now にあるか（名前だけの変数は {"name"} か {"param"}、1 つの値は 1 つの並びに書き直してよい）
fn holds(now: &Value, was: &Value) -> bool {
    match (now, was) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| holds(a, b))
        }
        (Value::Array(a), b) => a.len() == 1 && holds(&a[0], b),
        (Value::Object(a), Value::Object(b)) => (b.iter()).all(|(k, b)| {
            b.as_array().is_some_and(Vec::is_empty) || a.get(k).is_some_and(|a| holds(a, b))
        }),
        (Value::Object(a), Value::String(_)) => {
            a.len() == 1 && (a.get("name").or(a.get("param"))) == Some(was)
        }
        _ => now == was || (now.is_number() && now.as_f64() == was.as_f64()),
    }
}

/// v の中の全部の場所
fn walk(v: &Value, p: String, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => m.iter().for_each(|(k, x)| walk(x, format!("{p}/{k}"), out)),
        Value::Array(a) => {
            (a.iter().enumerate()).for_each(|(i, x)| walk(x, format!("{p}/{i}"), out));
        }
        _ => {}
    }
    out.push(p);
}

/// 欄で表せずにそのまま残す誤り（知らない鍵の公差）があっても、ほかの鍵を黙って落とさない
#[test]
fn a_kept_mistake_does_not_hide_a_lost_one() {
    let mut d = json!({"tolerance": {"tols": [{"param": "1.c", "tol": 0.01}], "trials": 30}});
    let kept = Unread::of(&d);
    assert!(kept.is_empty(), "{:?}", kept.texts());
    d["tolerance"]["seed"] = json!({"zz": 1});
    let u = Unread::of(&d);
    assert!(u.texts().len() == 1 && u.texts()[0].contains("design.tolerance"));
    assert_eq!(save(&u, &Sets::of_design(&d)), d);
}

/// 保存できない設定の知らせは、書いたファイルに前の設定が残っているかで分ける
#[test]
fn a_setting_that_is_not_saved_says_what_the_file_has() {
    let old = json!({ "zoom": {}, "analyses": { "nsc": {} } });
    let nsc = RunKind::ALL
        .into_iter()
        .find(|k| k.name() == "nsc")
        .unwrap();
    for k in [RunKind::Zoom, nsc] {
        assert!(not_saved(k, "x", &old).contains("keeps the settings it had"));
        for new in [Value::Null, json!({ "swap": {}, "analyses": {} })] {
            assert!(not_saved(k, "x", &new).contains("has no settings for it"));
        }
    }
}
