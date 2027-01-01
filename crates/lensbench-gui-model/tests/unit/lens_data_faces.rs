//! 要素で組んだ系の面の表の試験: 変えられない理由・面の上書きの印・文書の操作・組み直しを待つ間の値

use lensbench_core::system::ApertureKind;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::SurfEdit;
use lensbench_docedit::gui_view::GuiView;
use lensbench_gui_model::lens_data::*;
use lensbench_project::{doc_ops, Project};
use serde_json::{json, Map, Value};

#[test]
fn override_marks_skip_cb_rows() {
    let row = |t: &str| Row {
        typ: t.into(),
        ..Default::default()
    };
    // 物体・要素（面・CB・面）・像
    let rows = vec![
        row("STANDARD"),
        row("STANDARD"),
        row("COORDBRK"),
        row("STANDARD"),
        row("STANDARD"),
    ];
    let spans = vec![Some([1, 3])];
    let all = [SurfEdit {
        surface: 1,
        field: "semi".into(),
        value: json!("auto"),
    }];
    let edits = |k: usize| (if k == 0 { &all[..] } else { &[] }, false);
    assert_eq!(face_of(&rows, &spans, 3), Some((0, 1)));
    assert_eq!(face_of(&rows, &spans, 2), None);
    assert!(overridden(&rows, &spans, &edits, 3, Col::Semi));
    assert!(!overridden(&rows, &spans, &edits, 3, Col::R));
    assert!(!overridden(&rows, &spans, &edits, 1, Col::Semi));
    assert!(!overridden(&rows, &spans, &edits, 2, Col::Semi));
}

/// ソルブ・ピックアップで決まる値は変えない（A0 の面 7 の厚さ）
#[test]
fn solved_values_are_refused() {
    let r = Row {
        solves: vec![("t".into(), "marginal_height 0".into())],
        pickups: vec![("k".into(), "from 1".into())],
        ..Default::default()
    };
    assert!(solved_reason(&r, "t").is_some());
    assert!(solved_reason(&r, "k").is_some());
    assert!(solved_reason(&r, "r").is_none());
    assert!(solved_reason(&r, "comment").is_none());
}

/// 自作のレンズ 2 つの系と、組んだ系の行（物体 0、L1 = 1・2、L2 = 3・4、像 5）
struct Two {
    doc: Project,
    gui: GuiView,
    rows: Vec<Row>,
}

const SPANS: [Option<[usize; 2]>; 2] = [Some([1, 2]), Some([3, 4])];

impl Two {
    fn new() -> Two {
        let lens = |id: &str| {
            json!({ "type": "lens", "id": id, "source": { "surfaces": [
                { "radius": 50.0, "t": 3.0, "medium": "N-BK7", "semi": 5.0 },
                { "radius": -50.0, "semi": 5.0 }] } })
        };
        let doc = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 5 },
            "blocks": [lens("L1"), { "type": "air", "t": 7.0 }, lens("L2"), { "type": "air", "t": 40.0 }] });
        let face = |r: f64, t: f64| Row {
            typ: "STANDARD".into(),
            r,
            t,
            semi: 5.0,
            ..Default::default()
        };
        let flat = f64::INFINITY;
        Two {
            doc: Project::from_json(&doc.to_string()).unwrap(),
            gui: GuiView::default(),
            rows: vec![
                face(flat, flat),
                face(50.0, 3.0),
                face(-50.0, 7.0),
                face(50.0, 3.0),
                face(-50.0, 40.0),
                face(flat, 0.0),
            ],
        }
    }

    fn lock(&mut self, id: &str) {
        self.gui.locked.push(id.into());
        self.gui.lock_place.push(id.into());
    }

    fn view(&self) -> DocView {
        DocView::build(&self.doc, None, &self.gui)
    }

    fn map(&self) -> lensbench_docedit::face_edit::FaceMap {
        let spans = |id: &str, s| (id.to_string(), vec![s]);
        let fwd = vec![spans("L1", [1, 2]), spans("L2", [3, 4])];
        let built = Built {
            fwd: &fwd,
            back: &Vec::new(),
            turned: &Vec::new(),
        };
        let ids = self.view().span_ids();
        face_map(&self.rows, &SPANS, ids, built, &self.doc)
    }

    /// 面の操作 f を当てた文書
    fn sys<T>(&self, f: impl FnOnce(&SysOps) -> T) -> T {
        let view = self.view();
        f(&SysOps {
            doc: &self.doc,
            gui: &self.gui,
            view: &view,
            rows: &self.rows,
            spans: &SPANS,
            ids: &view.span_ids(),
        })
    }

    fn after(&self, ops: &[doc_ops::DocOp]) -> Value {
        serde_json::to_value(doc_ops::apply(&self.doc, ops).unwrap()).unwrap()
    }
}

/// 物体・像の行に書けない列、位置もロックした要素の後の間隔は変えられない。要素の中と、間隔は変えられる
#[test]
fn faces_answer_what_can_be_changed() {
    let mut s = Two::new();
    s.lock("L2");
    let view = s.view();
    let f = Faces::new(&s.rows, &view, &s.doc, s.map());
    assert_eq!(f.read_only(1, Col::R), None);
    assert_eq!(f.read_only(2, Col::T), None);
    assert_eq!(f.read_only(0, Col::T), None);
    assert!(f.read_only(5, Col::T).is_some());
    assert!(f.read_only(0, Col::Coating).is_some());
    assert!(f.read_only(4, Col::T).is_some());
    assert!(!f.overridden(1, Col::R));
    assert!(!f.derived(1, Col::R, ""));
    // ロックと、その面タイプに無いパラメータは cell_ro
    let blocks = [Block {
        name: "L2".into(),
        surfs: vec![3, 4],
        parent: None,
    }];
    let locked = ["L2".to_string()].into();
    let ro = |j, col| cell_ro(&s.rows, &blocks, &locked, &|j, c| f.read_only(j, c), j, col);
    assert_eq!(ro(1, Col::R), None);
    assert!(ro(3, Col::R).unwrap().contains("L2"));
    assert!(ro(1, Col::Par(1)).unwrap().contains("STANDARD"));
}

/// 面の挿入・削除・写しは要素の中の面の数を変え、要素の外には平面を足す。ロックした要素は変えない
#[test]
fn surface_operations_become_document_operations() {
    let mut s = Two::new();
    let faces = |v: &Value, k: usize| {
        let b = &v["blocks"][k]["source"]["surfaces"];
        b.as_array().map_or(0, Vec::len)
    };
    let (ops, row) = s.sys(|o| o.insert(2, false)).unwrap();
    assert_eq!((faces(&s.after(&ops), 0), row), (3, None));
    let ops = s.sys(|o| o.duplicate(1)).unwrap();
    assert_eq!(faces(&s.after(&ops), 0), 3);
    // 像面の前: 新しい面の並びが後ろに付き、面は像面だった行に入る
    let (ops, row) = s.sys(|o| o.insert(5, false)).unwrap();
    let v = s.after(&ops);
    assert_eq!(row, Some(5));
    let types: Vec<&str> = (v["blocks"].as_array().unwrap().iter())
        .filter_map(|b| b["type"].as_str())
        .collect();
    assert_eq!(types.iter().filter(|t| **t == "surfaces").count(), 1);
    // 物体の行の前・要素の外の面は断る
    assert!(s.sys(|o| o.insert(0, false)).is_err());
    assert!(s.sys(|o| o.delete(&[5])).is_err());
    assert!(s.sys(|o| o.set_stop(5)).is_err());
    assert!(s.sys(|o| o.set_stop(3)).is_ok());
    s.lock("L2");
    assert!(s.sys(|o| o.duplicate(3)).is_err());
    assert!(s.sys(|o| o.insert(4, false)).is_err());
}

/// 開口を絞りの大きさで決める系だけ、クリア半径が自動の面を絞りにすると見えている半径を固定の値で書く
#[test]
fn an_automatic_surface_becomes_a_stop_with_its_size() {
    let mut s = Two::new();
    for f in s.rows.iter_mut() {
        f.semi_auto = true;
    }
    s.rows[1].semi = 4.5;
    let ops = s.sys(|o| o.set_stop(1)).unwrap();
    assert_eq!(
        s.after(&ops)["blocks"][0]["source"]["surfaces"][0]["semi"],
        5.0
    );
    s.doc.aperture.kind = ApertureKind::Float;
    let v = s.after(&s.sys(|o| o.set_stop(1)).unwrap());
    let b = &v["blocks"][0];
    assert_eq!(b["stop"], 0, "{b}");
    assert_eq!(b["source"]["surfaces"][0]["semi"], 4.5, "{b}");
    assert_eq!(b["source"]["surfaces"][1]["semi"], 5.0, "{b}");
    // 固定の面はそのまま
    s.rows[1].semi_auto = false;
    let v = s.after(&s.sys(|o| o.set_stop(1)).unwrap());
    assert_eq!(v["blocks"][0]["source"]["surfaces"][0]["semi"], 5.0);
}

/// 要素の面を全部選んで消すと、木で外すのと同じく要素ごと外れる。一部だけなら面を消し、2 面を切るなら全部やめる。
/// 絞りの面とロックした面は、要素ごと外すときだけ一緒に消える
#[test]
fn deleting_every_surface_removes_the_element() {
    let mut s = Two::new();
    let ids = |v: &Value| -> Vec<String> {
        (v["blocks"].as_array().unwrap().iter())
            .filter_map(|b| Some(b["id"].as_str()?.to_string()))
            .collect()
    };
    let ops = s.sys(|o| o.delete(&[1, 2])).unwrap();
    assert_eq!(ids(&s.after(&ops)), ["L2"]);
    let tree = lensbench_docedit::doc_edit::remove_elem_ops(&s.doc, "L1")
        .unwrap()
        .unwrap();
    assert_eq!(s.after(&ops), s.after(&tree));
    // 物体・像の行、何個もの要素にまたがる選び
    let ops = s.sys(|o| o.delete(&[0, 1, 2, 3, 4, 5])).unwrap();
    assert!(ids(&s.after(&ops)).is_empty());
    // L1 は全部、L2 は 1 面だけ: 1 つでも消せなければ全部やめ、どうすれば消せるかを言う
    let why = s.sys(|o| o.delete(&[1, 2, 3])).unwrap_err();
    assert!(why.contains("select all its surfaces"), "{why}");
    // 要素の外の行（復路・偏心）だけ
    s.rows.insert(5, s.rows[1].clone());
    let why = s.sys(|o| o.delete(&[5])).unwrap_err();
    assert!(why.contains("first pass"), "{why}");
    s.rows.remove(5);
    // 絞りの面
    s.rows[1].stop = true;
    let why = s.sys(|o| o.delete(&[1])).unwrap_err();
    assert!(why.contains("stop"), "{why}");
    assert_eq!(
        ids(&s.after(&s.sys(|o| o.delete(&[1, 2])).unwrap())),
        ["L2"]
    );
    // 中身だけのロックなら要素ごと外せる。位置もロックした要素は残す
    s.gui.locked.push("L2".into());
    assert!(s.sys(|o| o.delete(&[3])).unwrap_err().contains("locked"));
    assert_eq!(
        ids(&s.after(&s.sys(|o| o.delete(&[3, 4])).unwrap())),
        ["L1"]
    );
    s.gui.lock_place.push("L2".into());
    assert!(s.sys(|o| o.delete(&[3, 4])).unwrap_err().contains("locked"));
    let ops = s.sys(|o| o.delete(&[1, 2, 3, 4])).unwrap();
    assert_eq!(ids(&s.after(&ops)), ["L2"]);
}

/// 前の絞りが出入りすると、要素の外の面の番号がずれる
#[test]
fn outside_faces_follow_the_leading_stop() {
    assert_eq!(outside_face_after((false, false), 4), Some(4));
    assert_eq!(outside_face_after((false, true), 0), Some(0));
    assert_eq!(outside_face_after((false, true), 4), Some(5));
    assert_eq!(outside_face_after((true, false), 4), Some(3));
    assert_eq!(outside_face_after((true, false), 1), None);
    assert_eq!(outside_face_after((true, false), 0), Some(0));
}

/// 負のガラスの厚みは、空気の間隔と同じように断る。ガラスの中の境でない面は、ガラスの一部の長さなので断らない
#[test]
fn a_negative_glass_thickness_is_refused() {
    let mut s = Two::new();
    s.rows[1].material = "N-BK7".into();
    let put = |s: &Two, x: f64| {
        let t = Map::from_iter([("t".to_string(), json!(x))]);
        route(&s.doc, &s.map(), &s.rows, 1, t).map(|r| r.0)
    };
    assert!(put(&s, 3.0).is_ok() && put(&s, 0.0).is_ok());
    assert!(put(&s, -50.0).unwrap_err().contains("0 or more"));
    s.rows[2].material = s.rows[1].material.clone();
    assert!(put(&s, -50.0).is_ok());
    // 要素の後ろの空気は負でもよい（仮の面・虚像）
    let t = Map::from_iter([("t".to_string(), json!(-4.0))]);
    let w = route(&s.doc, &s.map(), &s.rows, 2, t).unwrap().0;
    let w = (s.map().to_air(2, s.rows[2].t, w, &s.doc, None)).unwrap();
    let gap = write_ops(&s.doc, &s.gui, &s.map(), &s.rows, &w).unwrap();
    assert_eq!(s.after(&gap.ops)["blocks"][1]["t"], json!(-4.0));
}

/// 空気の中の座標ブレーク・折りミラーの後のガラスは、ガラスの厚み。ガラスの中で折った後は、ガラスの一部
#[test]
fn a_glass_after_a_break_in_air_has_a_thickness() {
    use lensbench_gui_model::lens_data::glass_thickness;
    let base = Two::new().rows[1].clone();
    let of = |list: &[&str], j: usize| {
        let row = |m: &&str| {
            let mut r = base.clone();
            match *m {
                "CB" => r.typ = "COORDBRK".into(),
                m => r.material = m.into(),
            }
            r
        };
        glass_thickness(&list.iter().map(row).collect::<Vec<_>>(), j)
    };
    assert!(of(&["", "CB", "N-BK7", ""], 2));
    assert!(of(&["", "CB", "MIRROR", "CB", "n-bk7", ""], 4));
    assert!(of(&["", "F2", "CB", "N-BK7", ""], 3));
    assert!(!of(&["", "N-BK7", "CB", "MIRROR", "CB", "N-BK7", ""], 5));
    assert!(!of(&["", "N-BK7", "CB", "MIRROR", "CB", ""], 1));
    assert!(!of(&["", "CB", "MIRROR", ""], 2) && !of(&["", ""], 1));
}

/// 打った値は文書の操作になり、組み直すまで行に重なる。元に戻した文書では重ならず、前の値を覚えていればそれが出る
#[test]
fn typed_values_show_until_the_rows_catch_up() {
    let s = Two::new();
    let map = s.map();
    let one = |x: f64| Map::from_iter([("r".to_string(), json!(x))]);
    let writes = |x: f64| route(&s.doc, &map, &s.rows, 1, one(x)).unwrap().0;
    let e = write_ops(&s.doc, &s.gui, &map, &s.rows, &writes(30.0)).unwrap();
    assert!(e.same_rows && e.sys_own.is_none());
    let new = doc_ops::apply(&s.doc, &e.ops).unwrap();
    assert_ne!(new, s.doc);
    // 要素の後の間隔は空気に、ソルブで決まる値は断る
    let t = Map::from_iter([("t".to_string(), json!(9.0))]);
    let w = route(&s.doc, &map, &s.rows, 2, t.clone()).unwrap().0;
    let w = map.to_air(2, s.rows[2].t, w, &s.doc, None).unwrap();
    let gap = write_ops(&s.doc, &s.gui, &map, &s.rows, &w).unwrap();
    assert_eq!(s.after(&gap.ops)["blocks"][1]["t"], json!(9.0));
    let mut solved = s.rows.clone();
    solved[2].solves = vec![("t".into(), "marginal_height 0".into())];
    assert!(route(&s.doc, &map, &solved, 2, t).is_err());

    let ids = s.view().span_ids();
    let mut typed = TypedRows::default();
    let old = typed_before(&s.rows[1], &one(30.0));
    assert_eq!(old, [("r".to_string(), json!(50.0))]);
    let over = |typed: &mut TypedRows, rev: u64, doc: &Project| {
        let rows = typed.over(&s.rows, rev, doc, &s.gui, || ids.clone());
        rows.map(|r| r[1].r)
    };
    assert_eq!(over(&mut typed, 1, &new), None);
    typed.push(
        1,
        (&ids, &[]),
        6,
        vec![("r".into(), json!(30.0), writes(30.0))],
    );
    assert_eq!(over(&mut typed, 1, &new), Some(30.0));
    assert_eq!(over(&mut typed, 2, &s.doc), None);
    typed.push(
        1,
        (&ids, &[]),
        6,
        vec![("r".into(), json!(50.0), writes(50.0))],
    );
    assert_eq!(over(&mut typed, 3, &s.doc), Some(50.0));
    // 要素の並びが変わっていれば行の番号が合わないので、重ねない
    let rows = typed.over(&s.rows, 4, &new, &s.gui, || vec!["L2".into()]);
    assert!(rows.is_none());
}

/// 表の値は、ほかのスレッドへ渡して文書の操作にできる
#[test]
fn table_values_can_be_sent_to_another_thread() {
    fn send<T: Send + Sync + Clone + PartialEq>() {}
    send::<Row>();
    send::<Block>();
    send::<Col>();
    send::<Act>();
    send::<ValueOps>();
    send::<lensbench_gui_base::links::Clip>();
}

/// 面の並びを面の後で分ける: 続く 2 つの要素に。レンズ・要素の最後の面・ガラスの前・ロックした要素は断る
#[test]
fn a_surface_list_is_split_after_a_surface() {
    let mut s = Two::new();
    let why = s.sys(|o| o.split(1)).unwrap_err();
    assert!(why.contains("surface list"), "{why}");
    let was = s.doc.clone();
    s.doc = doc_ops::apply(
        &was,
        &[doc_ops::DocOp::MergeBlocks {
            first: "L1".into(),
            last: "L2".into(),
        }],
    )
    .unwrap();
    // まとめた後の要素の面は 1〜4
    let split = |s: &Two, j: usize| {
        let view = s.view();
        SysOps {
            doc: &s.doc,
            gui: &s.gui,
            view: &view,
            rows: &s.rows,
            spans: &[Some([1, 4])],
            ids: &view.span_ids(),
        }
        .split(j)
    };
    let v = s.after(&split(&s, 2).unwrap());
    let blocks = v["blocks"].as_array().unwrap();
    let lists: Vec<usize> = (blocks.iter())
        .filter_map(|b| Some(b["surfaces"].as_array()?.len()))
        .collect();
    assert_eq!(lists, [2, 2], "{v}");
    // 間は空気のブロックになる
    assert_eq!(blocks[1]["type"], "air");
    assert_eq!(blocks[1]["t"], 7.0);
    assert!(split(&s, 1).unwrap_err().contains("glass"));
    assert!(split(&s, 4).is_err());
    assert!(split(&s, 0).is_err());
    s.lock("L1");
    assert!(split(&s, 2).unwrap_err().contains("locked"));
}

/// 鏡の後の Irregular の面: 状態の表の値と符号・元に戻すの説明の符号・変数の範囲の符号は、傾きと Zs・Za・Zc だけ面の表と逆
#[test]
fn irregular_values_after_a_mirror_have_the_sign_of_each_term() {
    use lensbench_gui_model::run_set::{names::Sys, var_names::light};
    use lensbench_gui_model::state_table::{Face, SysFaces};
    let mut t = Two::new();
    t.rows[0].material = "MIRROR".into();
    t.rows[3].typ = "IRREGULA".into();
    t.rows[3].asph = vec![0.1, 0.2, 0.3, 0.4, 1e-3, 2e-3, 3e-3, 20.0];
    let fwd = vec![
        ("L1".to_string(), vec![[1, 2]]),
        ("L2".to_string(), vec![[3, 4]]),
    ];
    let built = Built {
        fwd: &fwd,
        back: &Vec::new(),
        turned: &Vec::new(),
    };
    let f = SysFaces::new(&t.rows, built, &t.view());
    let face = |idx| Face {
        id: "L2".into(),
        surf: 0,
        field: "asph".into(),
        idx,
    };
    let want = [1.0, 1.0, -1.0, -1.0, -1.0, -1.0, -1.0, 1.0];
    let signs = f.signs(&t.rows);
    let sys = Sys {
        surfs: (t.rows.iter())
            .map(|r| (r.typ.clone(), String::new(), r.material == "MIRROR"))
            .collect(),
        ..Sys::default()
    };
    for (i, s) in want.into_iter().enumerate() {
        assert_eq!(f.sign(&t.rows, &face(Some(i))), s, "{i}");
        assert_eq!(signs.of("L2", 0, ("asph", Some(i))), s, "{i}");
        assert_eq!(light(&sys, &format!("3.a{}", 2 * i + 2)), s, "{i}");
    }
    assert_eq!(signs.of("L2", 0, ("r", None)), -1.0);
    assert_eq!(
        f.now(&t.rows, &face(None)),
        Some(json!([0.1, 0.2, -0.3, -0.4, -1e-3, -2e-3, -3e-3, 20.0]))
    );
}
