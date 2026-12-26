//! 品の STEP の欄と、置き場の設定（[`lensbench_gui_model::catalog::cad`]）

use lensbench_gui_model::catalog::cad::{key_of, lines, links, path_line, CadStore};
use lensbench_gui_model::catalog::parse_lenses;
use serde_json::json;

/// STEP・図面の URL のある品と、置き場があるときの機構部品だけに出す
#[test]
fn only_parts_with_a_drawing_have_links() {
    let row = |rest: serde_json::Value, mech: bool| {
        let mut r = json!({"vendor": "V", "part": "A", "kind": "lens", "rest": rest.to_string()});
        if mech {
            r["mech"] = json!({});
        }
        let mut all = parse_lenses(json!({"catalogs": [], "lenses": [r]}));
        all.remove(0)
    };
    let plain = row(json!({}), false);
    assert_eq!((links(&plain, true), key_of(&plain)), (None, None));
    let step =
        json!({"cad": {"step": "https://x/a.stp"}, "source": {"catalog": "/c.json", "item": "A"}});
    let step = row(step, false);
    assert_eq!(links(&step, false).unwrap().step, "https://x/a.stp");
    assert_eq!(key_of(&step), Some(("/c.json".into(), "A".into())));
    let mech = row(json!({}), true);
    assert_eq!(links(&mech, false), None);
    assert!(links(&mech, true).unwrap().from_store);
}

/// 食い違いが無ければそう書き、あれば置き場の断りの後に並べる
#[test]
fn the_result_says_what_differs() {
    let same = lines(&json!({"path": "/a.stp", "source": "store", "notes": []}));
    assert_eq!(same.len(), 1);
    assert!(!same[0].warn);
    let v = json!({"path": "/a.stp", "store_notes": ["x"], "notes": ["y", "z"]});
    let all = lines(&v);
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|l| l.warn) && all[0].text.contains('x'));
    assert!(path_line(&v).ends_with("/a.stp"));
}

/// 置き場の Client Secret は、設定にも、中身を出した字にも出ない
#[test]
fn the_secret_is_not_written() {
    let st = CadStore {
        url: " https://x/cad ".into(),
        id: "cid".into(),
        secret: "s3cret".into(),
    };
    assert_eq!(st.used(), ["https://x/cad", "cid", "s3cret"]);
    let t = serde_json::to_string(&st).unwrap();
    assert!(t.contains("cid") && !t.contains("s3cret"), "{t}");
    assert!(!format!("{st:?}").contains("s3cret"));
    let old = r#"{"url": "u", "id": "i", "secret": "old"}"#;
    let old: CadStore = serde_json::from_str(old).unwrap();
    assert!(old.secret.is_empty() && old.id == "i");
}
