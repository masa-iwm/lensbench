//! 選択（`selection`）の試験: id で持つので並べ替え・消すの後も同じ物を指し、消えた物は外れる

use lensbench_docedit::selection::{Face, Gap, Pick, Selection, FRONT_GAP};

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn element_follows_reorder_and_drops_when_removed() {
    let a = ids(&["L1", "L2", "L3"]);
    let mut s = Selection::default();
    assert!(s.set_elem_index(Some(1), &a));
    assert_eq!(s.elem(), Some("L2"));
    // 並べ替えた後も同じ要素
    let b = ids(&["L2", "L3", "L1"]);
    assert_eq!(s.elem_index(&b), Some(0));
    // 同じ物を選び直しても変わらない
    let rev = s.rev();
    assert!(!s.set_elem_index(Some(0), &b));
    assert_eq!(s.rev(), rev);
    // 消えたら外れる
    assert!(s.resolve(&ids(&["L1", "L3"]), &[]));
    assert_eq!(s.pick(), &Pick::None);
    assert!(!s.resolve(&ids(&["L1", "L3"]), &[]));
}

#[test]
fn gap_and_lead() {
    let a = ids(&["L1", "L2"]);
    let mut s = Selection::default();
    s.set_gap_index(FRONT_GAP, &a);
    assert_eq!(s.pick(), &Pick::Gap(Gap::Front));
    assert_eq!(s.gap_index(&a), Some(FRONT_GAP));
    s.set_gap_index(1, &a);
    assert_eq!(s.gap_index(&ids(&["L2", "L1"])), Some(0));
    assert_eq!(s.elem_index(&a), None);
    // 範囲の外の寸法は選ばない
    s.set_gap_index(5, &a);
    assert_eq!(s.pick(), &Pick::None);
    s.set_pick(Pick::Lead);
    assert!(s.lead());
    // 寸法の要素が消えたら外れる
    s.set_gap_index(0, &a);
    assert!(s.resolve(&ids(&["L2"]), &[]));
}

#[test]
fn face_is_kept_inside_its_element() {
    let a = ids(&["L1", "L2"]);
    let spans = [Some([1, 2]), Some([3, 5])];
    let mut s = Selection::default();
    s.set_face_row(Some(4), &a, &spans);
    assert_eq!(
        s.face(),
        Some(&Face {
            elem: Some("L2".into()),
            k: 1
        })
    );
    assert_eq!(s.face_row(&a, &spans), Some(4));
    // L1 に面を 1 枚足して L2 の範囲がずれても、L2 の 2 枚目のまま
    let spans2 = [Some([1, 3]), Some([4, 6])];
    assert_eq!(s.face_row(&a, &spans2), Some(5));
    // 要素の外の面（物体）は系の番号
    s.set_face_row(Some(0), &a, &spans);
    assert_eq!(s.face(), Some(&Face { elem: None, k: 0 }));
    assert_eq!(s.face_row(&a, &spans), Some(0));
    // 要素の面が系に無ければ（読み込み中・OFF）番号は無いが、選択は残す
    s.set_face_row(Some(2), &a, &spans);
    assert_eq!(s.face_row(&a, &[None, Some([3, 5])]), None);
    assert!(s.face().is_some());
    // 要素が消えたら外れる
    s.resolve(&ids(&["L2"]), &[]);
    assert!(s.face().is_none());
    // OFF の要素（span の id が空）は面の持ち主にしない
    s.set_face_row(Some(1), &ids(&["", "L2"]), &spans);
    assert_eq!(s.face(), Some(&Face { elem: None, k: 1 }));
}

#[test]
fn clear_drops_both() {
    let a = ids(&["L1"]);
    let mut s = Selection::default();
    s.set_elem_index(Some(0), &a);
    s.set_face_row(Some(1), &a, &[Some([1, 2])]);
    s.clear();
    assert_eq!((s.pick(), s.face()), (&Pick::None, None));
}

#[test]
fn mech_sits_beside_the_element_and_drops_when_removed() {
    let a = ids(&["L1"]);
    let mut s = Selection::default();
    s.set_elem_index(Some(0), &a);
    assert!(s.set_mech(Some("tube")));
    assert_eq!((s.elem(), s.mech()), (Some("L1"), Some("tube")));
    assert!(!s.resolve(&a, &ids(&["tube"])));
    assert!(s.resolve(&a, &ids(&["plate"])));
    assert_eq!((s.elem(), s.mech()), (Some("L1"), None));
}

#[test]
fn settings_show_what_was_chosen_last() {
    let a = ids(&["L1", "L2"]);
    let spans = [Some([1, 2]), Some([3, 4])];
    let mut s = Selection::default();
    assert!(s.is_empty());
    // 面を選ぶと面の詳細
    s.set_face_row(Some(3), &a, &spans);
    assert_eq!(s.shown_face(), s.face());
    assert!(!s.is_empty());
    // その後に要素を選ぶと（面の選びは残っても）要素の欄
    s.set_elem_index(Some(1), &a);
    assert!(s.face().is_some());
    assert_eq!(s.shown_face(), None);
    // 同じ要素の中の別の面を選ぶとまた面
    s.set_face_row(Some(4), &a, &spans);
    assert_eq!(
        s.shown_face(),
        Some(&Face {
            elem: Some("L2".into()),
            k: 1
        })
    );
    // 同じ物を選び直しても変わらない
    s.set_elem_index(Some(1), &a);
    assert!(s.shown_face().is_some());
    s.clear();
    assert!(s.is_empty());
    assert_eq!(s.shown_face(), None);
}
