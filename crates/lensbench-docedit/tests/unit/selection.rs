//! 選択（`selection`）の試験: id で持つので並べ替え・消すの後も同じ物を指し、消えた物は外れる

use lensbench_docedit::selection::{
    Face, Gap, Names, Pick, Place, Selection, FRONT_GAP, OBJECT_GAP,
};

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn mechs(v: &[&str]) -> Names {
    Names {
        mechs: ids(v),
        ..Default::default()
    }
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
    assert!(s.resolve(&ids(&["L1", "L3"]), &Names::default()));
    assert_eq!(s.pick(), &Pick::None);
    assert!(!s.resolve(&ids(&["L1", "L3"]), &Names::default()));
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
    assert!(s.resolve(&ids(&["L2"]), &Names::default()));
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
    s.resolve(&ids(&["L2"]), &Names::default());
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
    assert!(!s.resolve(&a, &mechs(&["tube"])));
    assert!(s.resolve(&a, &mechs(&["plate"])));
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

/// 光束・光源の選び: 名前だけを変えたら新しい名前で指し、消えたら外れる。同じ物を選び直すと面の詳細から戻る
#[test]
fn beams_and_sources_follow_their_names() {
    let n = |beams: &[&str], sources: &[&str]| Names {
        beams: ids(beams),
        sources: ids(sources),
        ..Default::default()
    };
    let mut s = Selection::default();
    s.choose(Pick::Beam("b".into()));
    let (a, b) = (n(&["a", "b"], &[]), n(&["a", "test"], &[]));
    s.follow(&a, &b);
    assert_eq!(s.pick(), &Pick::Beam("test".into()));
    assert!(!s.resolve(&[], &b));
    // 前の光束を消すと場所はずれるが、同じ名前の光束を指す
    let c = n(&["test"], &[]);
    s.follow(&b, &c);
    assert!(!s.resolve(&[], &c));
    assert_eq!(s.pick(), &Pick::Beam("test".into()));
    // 面を選んだ後で同じ光束を選び直す
    s.set_face(Some(Face { elem: None, k: 1 }));
    assert!(s.shown_face().is_some());
    assert!(s.choose(Pick::Beam("test".into())));
    assert!(s.shown_face().is_none());
    // 消えたら外れる
    s.follow(&c, &n(&[], &[]));
    assert!(s.resolve(&[], &n(&[], &[])));
    assert_eq!(s.pick(), &Pick::None);
    // 光源
    s.choose(Pick::Source("S1".into()));
    s.follow(&n(&[], &["S1"]), &n(&[], &["laser"]));
    assert_eq!(s.pick(), &Pick::Source("laser".into()));
}

/// 差し替えで id が変わった要素・要素の面・要素の後ろの寸法・名前を変えた群は、選んだまま。要素を足し引きしたときは追わない
#[test]
fn elements_follow_their_new_ids() {
    let n = |elems: &[&str], groups: &[&str]| Names {
        elems: ids(elems),
        groups: ids(groups),
        ..Default::default()
    };
    let (a, b) = (n(&["L1", "P50"], &["G1"]), n(&["L1", "P100"], &["front"]));
    let face = |id: &str| Face {
        elem: Some(id.into()),
        k: 1,
    };
    let mut s = Selection::default();
    s.set_pick(Pick::Element("P50".into()));
    s.set_face(Some(face("P50")));
    s.follow(&a, &b);
    assert!(!s.resolve(&ids(&["L1", "P100"]), &b));
    assert_eq!(s.elem(), Some("P100"));
    assert_eq!(s.shown_face(), Some(&face("P100")));
    // 元に戻した後も
    s.follow(&b, &a);
    assert_eq!(s.elem(), Some("P50"));
    for (from, to) in [
        (
            Pick::Gap(Gap::After("P50".into())),
            Pick::Gap(Gap::After("P100".into())),
        ),
        (Pick::Group("G1".into()), Pick::Group("front".into())),
    ] {
        let mut s = Selection::default();
        s.set_pick(from);
        s.follow(&a, &b);
        assert_eq!(s.pick(), &to);
    }
    // 消した要素の所に来た別の要素は選ばない
    let mut s = Selection::default();
    s.set_pick(Pick::Element("L1".into()));
    let c = n(&["P50"], &["G1"]);
    s.follow(&a, &c);
    assert!(s.resolve(&ids(&["P50"]), &c));
    assert_eq!(s.pick(), &Pick::None);
}

/// 群の選択: BS の口の先の群も名前に入り、群が無くなると外れる
#[test]
fn group_is_dropped_with_its_block() {
    let p: lensbench_project::Project =
        serde_json::from_str(include_str!("../data/bs_in_group.json")).unwrap();
    let names = Names::of(&p);
    assert!(!names.groups.is_empty());
    let mut s = Selection::default();
    let g = names.groups[0].clone();
    s.choose(Pick::Group(g.clone()));
    assert_eq!(s.group(), Some(g.as_str()));
    assert_eq!(s.elem(), None);
    assert!(!s.resolve(&[], &names));
    assert!(s.resolve(&[], &Names::default()));
    assert_eq!(s.pick(), &Pick::None);
}

/// 機構部品を選ぶと右の設定はその部品に、要素・面を選び直すとそちらに替わる。名前を変えても選んだまま
#[test]
fn mech_is_shown_until_another_pick() {
    let mut s = Selection::default();
    s.set_pick(Pick::Element("L1".into()));
    s.set_mech(Some("tube"));
    assert_eq!(s.shown_mech(), Some("tube"));
    s.follow(&mechs(&["tube", "cage"]), &mechs(&["barrel", "cage"]));
    assert_eq!(s.shown_mech(), Some("barrel"));
    // 同じ要素の選び直しでも要素に戻る
    assert!(s.choose(Pick::Element("L1".into())));
    assert_eq!((s.shown_mech(), s.mech()), (None, Some("barrel")));
    s.set_mech(None);
    s.set_mech(Some("cage"));
    s.set_face(Some(Face { elem: None, k: 0 }));
    assert!(s.shown_mech().is_none() && s.shown_face().is_some());
}

/// カタログから足す所: 要素・寸法・面の後ろ、群はその最後の要素の後ろ、先頭の絞りは最初の要素の前
#[test]
fn parts_go_after_the_selection() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let read = |f: &str| {
        let t = std::fs::read_to_string(root.join(f)).unwrap();
        lensbench_project::Project::from_json(&t).unwrap()
    };
    let view = |p: &lensbench_project::Project| {
        lensbench_docedit::doc_view::DocView::build(p, None, &Default::default())
    };
    let p = read("P17_zoom_three_groups.json");
    let v = view(&p);
    let ids = v.ids();
    let mut s = Selection::default();
    assert_eq!(s.place(&v, &p), Place::End);
    s.set_pick(Pick::Group("G2".into()));
    let last = (v.rows.iter())
        .rposition(|r| r.groups.iter().any(|g| g == "G2"))
        .unwrap();
    assert!(last + 1 < v.len());
    assert_eq!(s.place(&v, &p), Place::After(last));
    s.set_pick(Pick::Gap(Gap::After(ids[0].clone())));
    assert_eq!(s.place(&v, &p), Place::After(0));
    s.set_pick(Pick::Lead);
    assert_eq!(s.place(&v, &p), Place::Front);
    s.set_pick(Pick::None);
    s.set_face(Some(Face {
        elem: Some(ids[0].clone()),
        k: 0,
    }));
    assert_eq!(s.place(&v, &p), Place::After(0));
    // 機構部品だけを選んでいれば、置いた要素の後ろ
    let p = read("P19_tube_cage.json");
    let v = view(&p);
    s.clear();
    s.set_mech(Some("tube"));
    let at = v.ids().iter().position(|i| i == "stop").unwrap();
    assert_eq!(s.place(&v, &p), Place::After(at));
}

/// 図の寸法の番号と、覚える場所は行き来できる。物体までの寸法は、要素が消えても選んだまま
#[test]
fn gaps_and_their_numbers() {
    let a = ids(&["L1", "L2"]);
    for (g, want) in [
        (OBJECT_GAP, Some(Gap::Object)),
        (FRONT_GAP, Some(Gap::Front)),
        (1, Some(Gap::After("L2".into()))),
        (2, None),
    ] {
        assert_eq!(Gap::at(g, &a), want);
        if let Some(w) = want {
            assert_eq!(w.index(&a), Some(g));
        }
    }
    let mut s = Selection::default();
    assert!(s.set_gap_index(OBJECT_GAP, &a));
    s.resolve(&[], &Names::default());
    assert_eq!(s.pick(), &Pick::Gap(Gap::Object));
}
