//! ユーザーカタログに保存する欄と頼み、カタログのフォルダの並び

use lensbench_gui_model::catalog::save::SaveDraft;
use lensbench_gui_model::catalog::{add_dir, tidy_dirs};
use serde_json::{json, Value};

fn listed() -> SaveDraft {
    let mut c = SaveDraft {
        catalog: " a.json ".into(),
        ..Default::default()
    };
    c.take(&json!({ "catalog": "a.json", "vendor": "MY", "items": [
        { "name": "L1", "description": "d", "blocks": 1 }] }));
    c
}

#[test]
fn listing_is_taken() {
    let c = listed();
    assert!(c.is_listed() && c.unread().is_none());
    assert_eq!(c.vendor, "MY");
    assert_eq!((c.items[0].new_name.as_str(), c.items[0].blocks), ("L1", 1));
    assert!(!c.items[0].changed());
}

/// 同じ名前の項目があるときは、置き換えると決めるまで頼めない
#[test]
fn same_name_needs_replace() {
    let ids = ["a", "b", "c"].map(String::from);
    let mut c = listed();
    c.name = "L1".into();
    assert!(c.exists() && c.request(&ids).is_none());
    c.replace = true;
    c.to = 2;
    assert_eq!(c.request(&ids).unwrap()["blocks"], json!(["a", "c"]));
    c.clamp(2);
    assert_eq!(c.request(&ids).unwrap()["blocks"], json!(["a", "b"]));
}

/// 機構部品の保存は要素を送らず、要素の保存は種類を送らない
#[test]
fn part_and_elements() {
    let ids = ["a".to_string()];
    let mut c = listed();
    c.part("T1", None);
    let v = c.request(&ids).unwrap();
    assert_eq!((&v["mech"], &v["blocks"]), (&json!("T1"), &json!([])));
    c.kind = lensbench_project::catalog_spec::ItemKind::ALL
        .first()
        .copied();
    c.mech = None;
    assert_eq!(c.request(&ids).unwrap()["kind"], Value::Null);
}

/// 同じフォルダは、書き方が違っても 2 つ足さない
#[test]
fn same_folder_is_added_once() {
    let mut v = Vec::new();
    assert!(add_dir(&mut v, "/s/samples/tests/glass"));
    assert!(!add_dir(&mut v, "/s/samples/tests/glass/"));
    assert!(!add_dir(&mut v, "/s/samples/./tests//glass"));
    assert!(add_dir(&mut v, "/s/samples/tests"));
    assert_eq!(v.len(), 2);
}

/// 重なって保存された設定は、読むときに 1 つにする
#[test]
fn repeated_folders_are_dropped() {
    let mut v: Vec<String> = ["/a", "/b", "/a/", "/b"].map(String::from).to_vec();
    tidy_dirs(&mut v);
    let one = |d: &str| {
        let mut v = Vec::new();
        add_dir(&mut v, d);
        v.remove(0)
    };
    assert_eq!(v, [one("/a"), one("/b")]);
}
