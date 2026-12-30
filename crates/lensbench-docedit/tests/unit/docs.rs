//! 開いている文書の並び（タブ）の決まり

use lensbench_docedit::docs::{
    self, ask_close, beside, place, remember, tab_label, tab_text, window_title, Losing,
};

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
    assert_eq!(tab_label("a.json", true, true), "▶ ● a.json");
    assert_eq!(tab_label("a.json", false, false), "a.json");
    assert_eq!(window_title(Some("a.json"), false), "lensbench — a.json");
    assert_eq!(window_title(Some("a.json"), true), "lensbench — ● a.json");
    assert_eq!(window_title(None, true), "lensbench — ● (unsaved)");
    assert_eq!(window_title(None, false), "lensbench");
}

/// 1 枚なら文に名前を入れ、まとめてなら名前を並べる。ボタンは保存する枚数で。計算中だけなら保存のボタンは無い
#[test]
fn the_question_before_closing() {
    let doc = |n: &str, dirty, running| Losing {
        name: n.into(),
        dirty,
        running,
    };
    let one = ask_close(&[doc("a.json", true, false)], true);
    assert!(one.text.starts_with("a.json has unsaved") && one.names.is_empty());
    let many = |d: &[Losing]| ask_close(d, false);
    assert_eq!(many(&[doc("a", true, false)]).save, one.save);
    let two = many(&[doc("a", true, false), doc("b", true, false)]);
    assert_ne!(two.save, one.save);
    assert_eq!(two.names, ["● a", "● b"]);

    let run = ask_close(&[doc("a.json", false, true)], true);
    assert!(run.text.starts_with("a.json is still calculating"));
    assert_eq!((run.save, run.discard), (None, "Stop and close"));
    let both = ask_close(&[doc("a.json", true, true)], true);
    assert!(both.text.starts_with(&one.text) && both.text.len() > one.text.len());
    assert_eq!((both.save, both.discard), (one.save, one.discard));
    let mixed = many(&[doc("a", true, false), doc("b", false, true)]);
    assert_eq!(mixed.names, ["● a", "b (calculating)"]);
    assert_eq!(mixed.save, one.save);
}

/// 長い名前は頭と終わりを残して縮め、続きの番号の違いは残る。全角の字は 2 と数える。全部が並ぶなら縮めない
#[test]
fn long_tab_names_keep_their_ends() {
    let name = |f: &str| format!("canon-rf-7-14mm-f28-35-l-fisheye-stm-{f}mm-inf.zmx");
    let all = ["7.2", "9.58", "13.6"].map(name).to_vec();
    let width = |t: &str| t.chars().count() as f32;
    let short = docs::tab_names(all.clone(), 100.0, width);
    assert_eq!(short[1], "canon-rf-7…-stm-9.58mm-inf.zmx");
    assert!(short.iter().all(|n| n.chars().count() == 30), "{short:?}");
    assert!(short[0] != short[1] && short[1] != short[2]);
    assert_eq!(docs::tab_names(all.clone(), 1000.0, width), all);
    assert_eq!(docs::short_name("A0/system.zmx"), "A0/system.zmx");
    let wide = docs::short_name(&format!("{}終.zmx", "対物レンズの設計".repeat(4)));
    assert!(
        wide.starts_with("対物レンズ…") && wide.ends_with("終.zmx"),
        "{wide}"
    );
    assert!(wide.chars().count() < 20);
}

/// 真ん中だけが違う長い名前は、縮めても違う所が残る（頭と終わりだけでは同じ字になる）
#[test]
fn long_tab_names_that_differ_in_the_middle_stay_apart() {
    let width = |t: &str| t.chars().count() as f32;
    let short = |l: &[String]| docs::tab_names(l.to_vec(), 10.0, width);
    let l = [1, 2, 3]
        .map(|k| format!("対物レンズの設計の見直しその{k}の計算の結果の控えの最終の版.json"));
    let s = short(&l);
    for (k, t) in s.iter().enumerate() {
        assert!(t.contains(&format!("その{}の", k + 1)), "{s:?}");
        assert!(t.starts_with("対物") && t.chars().count() < 30, "{s:?}");
    }
    // 頭の近くが違えば、頭から続ける
    let l =
        ["a", "b"].map(|k| format!("lens-long-{k}-with-a-rather-long-name-that-does-not-fit.zmx"));
    let s = short(&l);
    assert!(
        s[0].starts_with("lens-long-a-with") && s[1].starts_with("lens-long-b-with"),
        "{s:?}"
    );
    // 同じ名前は同じまま、ほかの名前は変わらない
    let other = "canon-rf-7-14mm-f28-35-l-fisheye-stm-7.2mm-inf.zmx".to_string();
    let l = [l[0].clone(), l[0].clone(), other.clone()];
    let s = short(&l);
    assert_eq!((&s[0], &s[2]), (&s[1], &docs::short_name(&other)));
}

/// 開いた後に書き換わったファイルを見分ける。印の無い文書・無くなったファイル・同じ中身は、上書きしてよい
#[test]
fn a_file_changed_after_it_was_opened_is_noticed() {
    use lensbench_docedit::doc_save::{changed_on_disk, file_mark, mark_of};
    let dir = std::env::temp_dir().join(format!("lb-file-mark-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let p = dir.join("a.json");
    std::fs::write(&p, "one").unwrap();
    let m = mark_of(&p);
    assert_eq!(m, Some(file_mark(b"one")));
    assert!(!changed_on_disk(&p, m.as_deref()));
    std::fs::write(&p, "two").unwrap();
    assert!(changed_on_disk(&p, m.as_deref()) && !changed_on_disk(&p, None));
    std::fs::write(&p, "one").unwrap();
    assert!(!changed_on_disk(&p, m.as_deref()));
    // 書き方の違うパスも同じファイル
    assert!(docs::same_file(&p, &dir.join("sub/../a.json")));
    assert!(!docs::same_file(&p, &dir.join("b.json")));
    std::fs::remove_file(&p).unwrap();
    assert!(!changed_on_disk(&p, m.as_deref()));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 連番の画像が前の画像の上に書かれるかを、書く枚数の中だけで見る。選んだ名前そのものは書かないので数えない
#[test]
fn numbered_images_that_would_be_replaced_are_counted() {
    let dir = std::env::temp_dir().join(format!("lb-frames-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join("a.v2.png");
    for f in ["a.v2.png", "a.v2_002.png", "a.v2_003.png", "a.v2_0002.png"] {
        std::fs::write(dir.join(f), "old").unwrap();
    }
    let of = |n: usize| docs::frames_taken(&to, n);
    assert_eq!(of(1), Vec::<std::path::PathBuf>::new());
    assert_eq!(of(2), [dir.join("a.v2_002.png")]);
    assert_eq!(of(999).len(), 2);
    // 1000 枚からは 4 桁
    assert_eq!(of(1000), [dir.join("a.v2_0002.png")]);
    let text = docs::ask_frames(&of(3)).1;
    assert!(
        text.starts_with("2 of ") && text.contains("a.v2_002.png"),
        "{text}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
