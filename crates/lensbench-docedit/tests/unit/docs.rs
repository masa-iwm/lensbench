//! 開いている文書の並び（タブ）の決まり

use lensbench_docedit::docs::{ask_many, ask_one, beside, place, remember, tab_text, window_title};

#[test]
fn tabs_go_after_the_current_one_and_cycle() {
    let l = [3, 7, 5];
    assert_eq!((place(&l, 7), place(&l, 5), place(&l, 9)), (2, 3, 3));
    assert_eq!(
        (beside(&l, 5, false), beside(&l, 3, true)),
        (Some(3), Some(5))
    );
    assert_eq!(
        (beside(&l, 7, true), beside(&l, 7, false)),
        (Some(3), Some(5))
    );
    // 1 つだけ・並びに無い
    assert_eq!((beside(&[4], 4, true), beside(&l, 9, true)), (None, None));
}

#[test]
fn recent_files_are_unique_and_limited() {
    let mut l: Vec<String> = Vec::new();
    (0..12).for_each(|k| remember(&mut l, &format!("/d/{k}.json")));
    assert_eq!(
        (l.len(), l[0].as_str(), l[9].as_str()),
        (10, "/d/11.json", "/d/2.json")
    );
    remember(&mut l, "/d/5.json");
    assert_eq!((l.len(), l[0].as_str()), (10, "/d/5.json"));
    // Web 版の仮のファイル
    remember(&mut l, "/downloads/a.json");
    assert_eq!(l[0], "/d/5.json");
}

#[test]
fn titles_and_marks() {
    assert_eq!(tab_text("a.json", true), "● a.json");
    assert_eq!(window_title(Some("a.json"), false), "lensbench — a.json");
    assert_eq!(window_title(Some("a.json"), true), "lensbench — ● a.json");
    assert_eq!(window_title(None, true), "lensbench — ● (unsaved)");
    assert_eq!(window_title(None, false), "lensbench");
}

/// 1 枚なら文に名前を入れ、まとめてなら名前を並べる。ボタンは保存する枚数で
#[test]
fn the_question_before_closing() {
    let one = ask_one("a.json");
    assert!(one.text.starts_with("a.json ") && one.names.is_empty());
    let many = |n: &[&str]| ask_many(n.iter().map(|s| s.to_string()).collect());
    assert_eq!(many(&["a"]).save, one.save);
    assert_ne!(many(&["a", "b"]).save, one.save);
    assert_eq!(many(&["a", "b"]).names, ["a", "b"]);
}
