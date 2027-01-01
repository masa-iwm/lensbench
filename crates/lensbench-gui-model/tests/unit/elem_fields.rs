//! 右の設定の要素の欄（どの欄を出すかと値の読み書き）の試験

use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::{ApShape, BsForm, BsSplit, ElemKind, SurfKind, SurfRow};
use lensbench_docedit::elem_doc::ElemDoc;
use lensbench_docedit::gui_view::GuiView;
use lensbench_gui_model::elem_fields::*;
use lensbench_gui_model::fields::{Kind, Row};
use lensbench_project::prism::PrismKind;
use lensbench_project::{Block, Project};
use serde_json::json;

/// 要素 E1 が b の文書（後ろに空気と BS。状態 A では E1 が OFF）
fn doc(mut b: Block) -> Project {
    *b.id_mut() = "E1".into();
    let v = json!({ "wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 4},
        "blocks": [{"type": "stop", "id": "E1", "semi": 1}, {"type": "air", "t": 5},
            {"type": "splitter", "id": "BS2"}, {"type": "air", "t": 9}],
        "states": [{"name": "A", "set": {"E1": {"on": false}}}, {"name": "B"}] });
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut p = lensbench_docedit::doc_open::open(&v, &root).unwrap();
    p.blocks[0] = b;
    p
}

fn elem(b: Block) -> ElemDoc {
    draft(&doc(b), &GuiView::default(), "E1").unwrap()
}

fn new(k: ElemKind) -> ElemDoc {
    elem(Block::new(k))
}

/// まとめた欄をばらした、書ける欄
fn flat<T>(rows: Vec<Row<T>>) -> Vec<Row<T>> {
    let one = |r: Row<T>| match r.kind {
        Kind::Many(_, all) => all,
        _ => vec![r],
    };
    rows.into_iter().flat_map(one).collect()
}

fn names<T>(rows: Vec<Row<T>>) -> Vec<String> {
    let rows = flat(rows).into_iter();
    rows.map(|r| r.full_name().to_string()).collect()
}

fn row(rows: Vec<Row<ElemDoc>>, name: &str) -> Row<ElemDoc> {
    let mut rows = flat(rows).into_iter();
    rows.find(|r| r.full_name() == name)
        .unwrap_or_else(|| panic!("{name}"))
}

/// 欄 r に今と違う値を書いて、読むとその値になる
fn write_and_read<T: Clone>(v: &T, r: &Row<T>, what: &str) {
    let (mut v, name) = (v.clone(), format!("{what}: {}", r.full_name()));
    match &r.kind {
        Kind::Num(n) => {
            let was = (n.get)(&v, r.i);
            let x = if n.max == 1.0 {
                was / 2.0 + 0.125
            } else {
                was + 1.0
            };
            (n.set)(&mut v, r.i, x);
            assert_eq!((n.get)(&v, r.i), x, "{name}");
        }
        Kind::Check { get, set } => {
            let was = get(&v, r.i);
            set(&mut v, r.i, !was);
            assert_eq!(get(&v, r.i), !was, "{name}");
        }
        Kind::Pick { all, get, set } => {
            for k in 0..all.len() {
                set(&mut v, r.i, k);
                assert_eq!(get(&v, r.i), Some(k), "{name}");
            }
        }
        Kind::Word { get, set, .. } => {
            set(&mut v, r.i, "abc".into());
            assert_eq!(get(&v, r.i), "abc", "{name}");
        }
        Kind::Note | Kind::Text | Kind::Button { .. } | Kind::Many(..) => {}
    }
}

/// どの種類・形の要素でも、欄は書いた値を読み返し、1 つの画面に出る欄の名前は重ならない（欄の id に使う）
#[test]
fn every_field_reads_back_what_it_writes() {
    let mut all: Vec<(String, ElemDoc)> = [
        ElemKind::Lens,
        ElemKind::Plate,
        ElemKind::Mirror,
        ElemKind::Stop,
    ]
    .into_iter()
    .map(|k| (format!("{k:?}"), new(k)))
    .collect();
    for (i, shape) in ["Circle", "Rectangle", "Ellipse", "Obscuration", "Spider"]
        .into_iter()
        .enumerate()
    {
        let mut e = new(ElemKind::Aperture);
        let Kind::Pick { set, .. } = row(kind_rows(&e), "Aperture shape").kind else {
            panic!("{shape}")
        };
        set(&mut e, 0, i);
        all.push((shape.into(), e));
    }
    for form in [BsForm::Cube, BsForm::Plate, BsForm::Ideal, BsForm::Hex] {
        for split in [BsSplit::Ratio, BsSplit::Coat, BsSplit::Pbs] {
            let mut e = new(ElemKind::Splitter);
            let mut b = e.pick.bs();
            (b.form, b.split) = (form, Some(split));
            b.coat = "X".into();
            e.pick.set_bs(&b);
            all.push((format!("{form:?} {split:?}"), e));
        }
    }
    for i in 0..5 {
        let mut e = new(ElemKind::Prism);
        let Kind::Pick { set, .. } = row(kind_rows(&e), "Prism kind").kind else {
            panic!("prism")
        };
        set(&mut e, 0, i);
        all.push((format!("prism {i}"), e));
    }
    for (what, e) in all {
        let rows: Vec<_> = [place_rows(&e), mount_rows(&e), kind_rows(&e)]
            .into_iter()
            .flatten()
            .chain(medium_row(&e))
            .collect();
        let rows = flat(rows);
        assert!(rows.len() > 5 || e.kind() == ElemKind::Stop, "{what}");
        for r in &rows {
            write_and_read(&e, r, &what);
        }
        let mut n = names(rows);
        n.sort();
        let len = n.len();
        n.dedup();
        assert_eq!(n.len(), len, "{what}: {n:?}");
    }
}

/// 面の並びの面の欄も同じ。レンズデータの表で変える面（ふつうの面）には出さない
#[test]
fn surface_fields_read_back_what_they_write() {
    for (kind, n) in SURF_KINDS.into_iter().zip([0, 3, 8, 8, 7]) {
        let r = SurfRow {
            kind,
            ..Default::default()
        };
        let rows = flat(surf_rows(&r));
        assert_eq!(rows.len(), n, "{kind:?}");
        for x in &rows {
            write_and_read(&r, x, &format!("{kind:?}"));
        }
    }
}

/// 種類・形を変えると、その形に無い値を落とし、初めの値を入れる
#[test]
fn changing_the_form_fits_the_other_values() {
    let mut e = new(ElemKind::Splitter);
    let pick = |e: &mut ElemDoc, name: &str, k: usize| {
        let Kind::Pick { set, .. } = row(kind_rows(e), name).kind else {
            panic!("{name}")
        };
        set(e, 0, k);
    };
    pick(&mut e, "Beam splitter form", 3);
    let b = e.pick.bs();
    assert_eq!(
        (b.form, b.size, b.bs_angle),
        (BsForm::Hex, 12.7, [56.25, 0.0])
    );
    pick(&mut e, "Beam splitter form", 1);
    let b = e.pick.bs();
    assert_eq!(
        (b.form, b.size, b.bs_angle),
        (BsForm::Plate, 1.0, [45.0, 0.0])
    );

    let mut e = new(ElemKind::Prism);
    pick(&mut e, "Prism use", 1);
    let mut s = e.pick.prism().unwrap();
    (s.order, s.clip) = ("ab".into(), true);
    e.pick.set_prism(&s);
    // 折り返しの直角プリズムは反射の順を持てない
    pick(&mut e, "Prism use", 0);
    let s = e.pick.prism().unwrap();
    assert_eq!((s.order.as_str(), s.clip), ("", false));
    pick(&mut e, "Prism kind", 1);
    let s = e.pick.prism().unwrap();
    assert_eq!((s.kind, s.glass.as_str()), (PrismKind::Roof, ""));
    pick(&mut e, "Prism kind", 0);
    assert_eq!(e.pick.prism().unwrap().glass, "N-BK7");

    // 外の半径を持たない形から移ると、前の外の縁が半径になる
    let mut e = new(ElemKind::Aperture);
    let mut ap = e.pick.ap();
    (ap.shape, ap.half) = (ApShape::Rect, [3.0, 4.0]);
    e.pick.set_ap(ap, 0.0, [0.0; 2]);
    let edge = e.pick.ap_extent();
    pick(&mut e, "Aperture shape", 0);
    assert_eq!(
        (e.pick.ap().shape, e.pick.ap_semi()),
        (ApShape::Circle, edge)
    );
}

/// 往路を戻る鏡には軸外の欄を出さない（値が残っていれば消せるように出す）。鏡の後の媒質は書いてあるときだけ
#[test]
fn mirror_fields_follow_its_values() {
    let mut e = new(ElemKind::Mirror);
    let has = |e: &ElemDoc| names(kind_rows(e)).contains(&"Off-axis x".to_string());
    assert!(has(&e));
    let mut m = e.pick.mirror();
    m.back = true;
    e.pick.set_mirror(m);
    assert!(!has(&e));
    assert!(medium_row(&e).is_none());
    e.medium = "WATER".into();
    e.air_gap = true;
    assert!(medium_row(&e).is_some());
}

/// 半直径の書いていない鏡には 0 mm の欄を出さず、自動（カタログの鏡は品の径）のチェックだけを出す。外すと図の径から始まる
#[test]
fn an_automatic_mirror_has_no_zero_radius() {
    let shown = |e: &ElemDoc| names(kind_rows(e)).contains(&"Semi-diameter".to_string());
    let part = || json!({"type": "mirror", "fold": [45, 0], "source": {"catalog": {"vendor": "V", "part": "M"}}});
    let plain = || json!({"type": "mirror", "fold": [45, 0], "surface": {"radius": -100}});
    for (b, name) in [
        (plain(), "Auto semi-diameter"),
        (part(), "Semi-diameter of the catalog item"),
    ] {
        let mut e = elem(serde_json::from_value(b).unwrap());
        assert!(!shown(&e), "{name}");
        let auto = |e: &ElemDoc| row(kind_rows(e), name);
        let Kind::Check { get, set } = auto(&e).kind else {
            panic!("{name}")
        };
        assert!(get(&e, 0));
        set(&mut e, 0, false);
        assert!(shown(&e) && e.pick.semi() == 12.7, "{name}");
        set(&mut e, 0, true);
        assert!(!shown(&e), "{name}");
    }
}

/// 欄の並びは、値だけが変わっても同じで、出す欄が変わると違う
#[test]
fn rows_compare_by_layout() {
    let mut e = new(ElemKind::Lens);
    let was = kind_rows(&e);
    let mut c = e.pick.custom();
    c.r1 = 77.0;
    e.pick.set_custom(&c);
    assert!(kind_rows(&e) == was);
    let Kind::Button { run, .. } = row(was.clone(), "").kind else {
        panic!("+ Surface")
    };
    run(&mut e).unwrap();
    // 3 面からはレンズデータの表で変える
    assert!(kind_rows(&e) != was);
    assert_eq!(e.pick.lens_rows().len(), 3);
    assert!(matches!(kind_rows(&e)[0].kind, Kind::Note));
}

/// ロックは中身を止め、「位置も」で位置を止める。ON/OFF は止めない
#[test]
fn locks_hold_their_part() {
    let p = doc(Block::new(ElemKind::Lens));
    let mut v = GuiView::default();
    let held = |v: &GuiView| {
        let e = draft(&p, v, "E1").unwrap();
        [Part::Inside, Part::Place, Part::Free].map(|x| x.held(&e))
    };
    assert_eq!(held(&v), [false; 3]);
    v.set_lock("E1", true, false);
    assert_eq!(held(&v), [true, false, false]);
    v.set_lock("E1", true, true);
    assert_eq!(held(&v), [true, true, false]);
}

/// 状態ごとの値: 状態 A では OFF と、基本の値に戻すボタン。値の無い状態 B にはボタンを出さない
#[test]
fn state_rows_show_the_values_of_the_state() {
    let p = doc(Block::new(ElemKind::Lens));
    let of = |s: &str| {
        let v = GuiView {
            state: Some(s.into()),
            ..Default::default()
        };
        let e = draft(&p, &v, "E1").unwrap();
        let rows = state_rows(&e, Some(s));
        (e, rows)
    };
    let (mut e, a) = of("A");
    let (part, per, r) = &a[0];
    assert_eq!((*part, *per), (Part::Free, Per::On));
    let Kind::Check { get, .. } = r.kind else {
        panic!("on")
    };
    assert!(!get(&e, 0));
    let Kind::Button { run, .. } = a.last().unwrap().2.kind else {
        panic!("clear")
    };
    run(&mut e).unwrap();
    assert!(e.es.clear);
    let (e, b) = of("B");
    assert!(get(&e, 0) && b.len() + 1 == a.len());
}

/// 面の並びに足した面のクリア半径は自動。座標ブレークに変えると、面の番号の付け替えを下書きに残す
#[test]
fn surface_rows_are_inserted_and_renumbered() {
    let mut e = new(ElemKind::Surfaces);
    let mut rows = e.pick.surf_rows();
    (rows[0].semi, rows[0].semi_auto) = (3.5, false);
    let at = insert_row(&mut rows, 0);
    assert!(at == 1 && rows[1].semi_auto && !rows[0].semi_auto);
    write_rows(&mut e, &rows, Some(at), None);
    assert_eq!(e.pick.surf_rows(), rows);
    // 後ろに足しただけでは番号は動かない
    assert!(e.remap.is_none());
    let at = insert_row(&mut rows, 0);
    write_rows(&mut e, &rows, Some(at), None);
    assert!(e.remap.take().is_some());
    rows[0].kind = SurfKind::Coordbrk;
    write_rows(&mut e, &rows, None, None);
    assert!(e.remap.is_some());
}

/// 打った JSON: ブロックでない物・分岐のある BS は断り、id は読まない
#[test]
fn raw_json_is_read_as_a_block() {
    assert!(read_raw("{").is_none() && read_raw("{\"semi\": 1}").is_none());
    let b = read_raw(r#"{"type": "stop", "semi": 2, "id": "X"}"#).unwrap();
    assert_eq!((b.kind(), b.id()), (ElemKind::Stop, ""));
    let branch = r#"{"type": "splitter", "ports": {"b": [{"type": "stop", "semi": 1}]}}"#;
    assert!(read_raw(branch).is_none());
}

/// 口の先: 空気・要素の札・往路を戻る鏡で終わるか
#[test]
fn ports_list_their_elements() {
    let mirror = arm_end(ElemKind::Mirror);
    let (mut lens, air) = (Block::new(ElemKind::Lens), |t: f64| {
        read_raw(&json!({"type": "air", "t": t}).to_string())
    });
    *lens.id_mut() = "L".into();
    let list: Vec<Block> = [air(3.0), Some(lens), air(2.0), Some(mirror)]
        .into_iter()
        .flatten()
        .collect();
    let p = port_of(&list);
    assert_eq!((p.items.len(), p.back), (2, true));
    assert_eq!(p.items[0].1, "L");
    assert!(p.items[1].0.ends_with("(returns)"), "{:?}", p.items);
    assert_eq!(splitters(&doc(Block::new(ElemKind::Stop))), ["BS2"]);
}

/// 群の ON/OFF・残し方の編集と、間隔の内訳・群が OFF の注記
#[test]
fn a_group_goes_off_and_the_gap_tells_what_it_is_made_of() {
    use lensbench_docedit::bar_edit::{bar_ops, BarEdit};
    use lensbench_docedit::doc_view::DocView;
    let lens = |id: &str| json!({"type": "lens", "id": id, "source": {"surfaces": [{"radius": 60, "t": 4, "medium": 1.5}, {"radius": -60}]}});
    let v = json!({ "wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 4},
        "blocks": [lens("L1"), {"type": "air", "t": 5},
            {"type": "group", "id": "G", "shift": 2, "blocks": [{"type": "air", "t": 1}, lens("L2"), {"type": "air", "t": 3}]},
            {"type": "air", "t": 7}, lens("L3"), {"type": "air", "t": 9}],
        "states": [{"name": "A", "set": {}}] });
    let mut p = lensbench_docedit::doc_open::open(&v, std::path::Path::new(".")).unwrap();
    fn view(p: &Project, st: Option<&str>) -> DocView {
        DocView::build(p, st, &GuiView::default())
    }
    let edit = |p: &mut Project, e: BarEdit| {
        *p = lensbench_project::doc_ops::apply(p, &bar_ops(p, &e)).unwrap();
    };
    let r = view(&p, None);
    assert_eq!(
        gap_lines(&r, 0),
        [
            "To the next surface: 8 mm",
            "• Gap after: 5 mm",
            "• Shift of group G: 2 mm",
            "• Other air after L1: 1 mm"
        ]
    );
    // 群から出る所では移動を引く
    assert_eq!(gap_lines(&r, 1)[0], "To the next surface: 8 mm");
    // 後ろの間隔と同じなら出さない
    assert!(gap_lines(&r, 2).is_empty());
    // 状態 A だけ OFF
    let on = |state: Option<&str>, on| BarEdit::GroupOn {
        group: "G".into(),
        state: state.map(Into::into),
        on,
    };
    edit(&mut p, on(Some("A"), false));
    let (b, a) = (view(&p, None), view(&p, Some("A")));
    let g = |v: &DocView, st| group_on(&v.groups()[0], st);
    assert!(g(&b, None) && !g(&a, Some("A")));
    assert_eq!(off_group_note(&b, 1), None);
    assert_eq!(
        off_group_note(&a, 1).unwrap(),
        "Not in the system: group G is OFF"
    );
    assert_eq!(off_group_note(&a, 0), None);
    assert_eq!(
        gap_lines(&a, 0),
        [
            "To the next surface: 12 mm",
            "• Gap after: 5 mm",
            "• Other air after L2: 7 mm"
        ]
    );
    // 基本も OFF・空気で残す
    edit(&mut p, on(None, false));
    let off = |air| BarEdit::GroupOff {
        group: "G".into(),
        air,
    };
    edit(&mut p, off(true));
    let b = view(&p, None);
    assert!(!g(&b, None) && group_off_air(&b.groups()[0]));
    let lines = gap_lines(&b, 0);
    assert_eq!(lines[0], "To the next surface:");
    assert!(
        lines.contains(&"• L2 is OFF and leaves air".to_string()),
        "{lines:?}"
    );
    // すぐ後ろの空気が、詰めて OFF にした群の頭にある
    let v = json!({ "wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 4},
        "blocks": [lens("L1"), {"type": "group", "id": "G", "on": false, "blocks": [
            {"type": "air", "t": 17.5}, lens("L2"), {"type": "air", "t": 7}]},
            lens("L3"), {"type": "air", "t": 9}] });
    let q = Project::from_json(&v.to_string()).unwrap();
    assert_eq!(
        gap_lines(&view(&q, None), 0),
        [
            "To the next surface: 0 mm",
            "• The gap after it is in a group that is OFF, so it is not in the system"
        ]
    );
    // 元に戻すと、書かれた値は残らない
    edit(&mut p, off(false));
    edit(&mut p, on(None, true));
    let v = serde_json::to_value(&p.blocks[2]).unwrap();
    assert!(v.get("on").is_none() && v.get("off").is_none(), "{v}");
}
