//! 状態の表（多重構成の表）の試験

use super::*;
use lensbench_combo::sys_parts::SysParts;

impl Item {
    /// 状態 n で値を変えているか（組合せから読む）
    fn own(&self, c: &Combo, n: &str) -> bool {
        McRead::own(c, self, n)
    }
}

/// 場所 l の要素の id（表の行の鍵）
fn at(c: &Combo, l: &[usize]) -> String {
    c.id_at(l).expect("要素")
}

/// 状態で変えた値の行だけを出し、状態の列のセルを変えるとその状態の値、基本に戻すと外れる
#[test]
fn rows_follow_state_values() {
    let mut c = Combo::default();
    c.push_elem(Pick::new_zmx_range("a.zmx"));
    c.push_elem(Pick::new(ElemKind::Plate));
    c.set_state_names(&["Config 1", "Config 2"]);
    assert!(items(&c, false, &[]).is_empty());
    c.set_state_config(&[0], "Config 2", Some(2));
    let rows = items(&c, false, &[]);
    assert_eq!(rows, vec![Item::Config(at(&c, &[0]))]);
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &none,
        cache: &cache,
    };
    rows[0].set(&mut c, Some("Config 1"), Val::Int(1), &cx);
    assert!(rows[0].own(&c, "Config 1"));
    assert_eq!(c.config_in(&[0], Some("Config 2")), 2);
    rows[0].clear(&mut c, "Config 2");
    assert_eq!(c.config_in(&[0], Some("Config 2")), 1);
    // 全部: 要素の ON/OFF・後の空気・構成
    let all = items(&c, true, &[]);
    assert!(all.contains(&Item::On(at(&c, &[1]))) && all.contains(&Item::Air(at(&c, &[1]))));
    Item::Air(at(&c, &[1])).set(&mut c, Some("Config 2"), Val::Num(7.0), &cx);
    assert_eq!(c.air_at(&[1], Some("Config 2")), 7.0);
    assert_eq!(c.air_at(&[1], None), c.air_after(1));
}

/// 系の値の行: 状態の列を変えるとその状態の系の値になり、基本に戻すと（ほかに違いが無ければ）状態の系の値は外れる
#[test]
fn system_rows() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A", "B"]);
        c0
    };
    assert!(!items(&c, false, &[])
        .iter()
        .any(|i| matches!(i, Item::Sys(_))));
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &none,
        cache: &cache,
    };
    let w2 = Item::Sys(SysQ::Wave(1));
    w2.set(&mut c, Some("A"), Val::Num(0.55), &cx);
    assert_eq!(c.state_snap("A").unwrap().waves[1].um, 0.55);
    assert!(w2.own(&c, "A") && !w2.own(&c, "B"));
    assert!(items(&c, false, &[]).contains(&w2));
    assert_eq!(
        w2.get(&c, Some("B"), &cx),
        Some(Val::Num(c.sys.wavelengths[1].um))
    );
    // 開口の種類を F 値にすると初めの値
    let at = Item::Sys(SysQ::ApType);
    at.set(&mut c, Some("B"), Val::Choice(1, &AP_KEYS), &cx);
    assert_eq!(c.state_snap("B").unwrap().aperture.kind, ApertureKind::FNum);
    assert_eq!(
        Item::Sys(SysQ::ApValue).get(&c, Some("B"), &cx),
        Some(Val::Num(5.0))
    );
    // 物体距離
    let od = Item::Sys(SysQ::ObjDist);
    od.set(&mut c, Some("A"), Val::Text("100".into()), &cx);
    assert_eq!(c.state_snap("A").unwrap().object_distance, Some(100.0));
    w2.clear(&mut c, "A");
    od.clear(&mut c, "A");
    assert!(!c.state_has_sys("A"));
    // 基本を変える
    w2.set(&mut c, None, Val::Num(0.6), &cx);
    assert_eq!(c.sys.wavelengths[1].um, 0.6);
}

/// 面の行: 足すと全部の状態に今の値が入り、状態の列を変えるとその状態だけ、行を消すと上書きが外れる
#[test]
fn face_rows() {
    let mut c = Combo::default();
    c.push_elem(Pick::new(ElemKind::Plate));
    let mut view = View::default();
    let now = |f: &Face| match f.field.as_str() {
        "t" => Some(json!(3.0)),
        "asph" => Some(json!([])),
        _ => None,
    };
    let f = Face {
        id: at(&c, &[0]),
        surf: 0,
        field: "t".into(),
        idx: None,
    };
    // 状態が無ければ構成 2 つを足す
    add_row(&mut c, &mut view, Item::Face(f.clone()), &now);
    assert_eq!(c.state_list(), ["Config 1", "Config 2"]);
    assert_eq!(c.state_edit(&[0], "Config 2", 0, "t"), Some(json!(3.0)));
    let it = Item::Face(f.clone());
    assert!(items(&c, false, &view.pinned).contains(&it));
    let cache = HashMap::new();
    let cx = Cx {
        now: &now,
        cache: &cache,
    };
    it.set(&mut c, Some("Config 2"), Val::Num(5.0), &cx);
    assert_eq!(it.get(&c, Some("Config 2"), &cx), Some(Val::Num(5.0)));
    assert_eq!(it.get(&c, Some("Config 1"), &cx), Some(Val::Num(3.0)));
    assert_eq!(c.edits_in(&[0], "Config 2").unwrap()[0].value, json!(5.0));
    // 並びの値（非球面）は番号の所だけ変える
    let a = Item::Face(Face {
        field: "asph".into(),
        idx: Some(1),
        ..f.clone()
    });
    a.set(&mut c, Some("Config 1"), Val::Num(-2e-5), &cx);
    assert_eq!(
        c.state_edit(&[0], "Config 1", 0, "asph"),
        Some(json!([0.0, -2e-5]))
    );
    assert!(items(&c, false, &[]).contains(&a));
    // 1 つの番号の行を基本に戻す・消すと、ほかの番号の状態の値は残る
    let a2 = Item::Face(Face {
        field: "asph".into(),
        idx: Some(2),
        ..f.clone()
    });
    a2.set(&mut c, Some("Config 1"), Val::Num(3e-7), &cx);
    a2.clear_cx(&mut c, "Config 1", &cx);
    assert_eq!(
        c.state_edit(&[0], "Config 1", 0, "asph"),
        Some(json!([0.0, -2e-5, 0.0]))
    );
    remove_row(&mut c, &mut view, &a2, &now);
    assert!(c.state_edit(&[0], "Config 1", 0, "asph").is_some());
    remove_row(&mut c, &mut view, &it, &now);
    assert!(c.state_edit(&[0], "Config 2", 0, "t").is_none());
    assert!(!items(&c, false, &view.pinned).contains(&it));
    // 面の並びが変わると状態の上書きも外れる
    {
        let v = !c.elems()[0].reversed();
        c.elem_mut(0).set_reversed(v);
    }
    assert!(c.drop_stale_edits() > 0);
    assert!(c.state_edits(&[0]).is_empty());
}

/// 今の状態が上書きしている値は基本の値として読まない
#[test]
fn current_state_value_is_not_base() {
    // 今の状態 A が t を 5 に上書きし、今の系の t は 5（基本は 3 だが覚えていない）
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A", "B"]);
        c0.state = Some("A".into());
        c0
    };
    c.push_elem(Pick::new(ElemKind::Plate));
    c.set_state_edit(&[0], "A", 0, "t", json!(5.0));
    let now = |f: &Face| (f.field == "t").then(|| json!(5.0));
    let f = Face {
        id: at(&c, &[0]),
        surf: 0,
        field: "t".into(),
        idx: None,
    };
    let mut view = View::default();
    add_row(&mut c, &mut view, Item::Face(f.clone()), &now);
    // 基本が分からないので B には値を入れない
    assert_eq!(c.state_edit(&[0], "B", 0, "t"), None);
    let cache = HashMap::new();
    let cx = Cx {
        now: &now,
        cache: &cache,
    };
    assert_eq!(
        Item::Face(f.clone()).get(&c, Some("B"), &cx),
        Some(Val::Unknown)
    );
    // 覚えた基本の値があればそれを入れる
    view.base_cache.insert(f.clone(), json!(3.0));
    add_row(&mut c, &mut view, Item::Face(f.clone()), &now);
    assert_eq!(c.state_edit(&[0], "B", 0, "t"), Some(json!(3.0)));
    // ロックした要素の面の値は変えない
    c.elem_mut(0).set_locked(true);
    let k = Face {
        field: "k".into(),
        ..f
    };
    add_row(&mut c, &mut view, Item::Face(k.clone()), &now);
    Item::Face(k).set(&mut c, Some("B"), Val::Num(-1.0), &cx);
    assert_eq!(c.state_edit(&[0], "B", 0, "k"), None);
}

/// 絞りの面・テレセントリックの行
#[test]
fn stop_tele_rows() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A"]);
        c0
    };
    c.push_elem(Pick::new(ElemKind::Plate));
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &none,
        cache: &cache,
    };
    let stop = Some((at(&c, &[0]), 1));
    Item::Stop.set(&mut c, Some("A"), Val::Stop(stop.clone()), &cx);
    assert!(Item::Stop.own(&c, "A"));
    assert_eq!(Item::Stop.get(&c, Some("A"), &cx), Some(Val::Stop(stop)));
    assert!(items(&c, false, &[]).contains(&Item::Stop));
    // 基本と同じ絞りにすると状態の値は外れる
    let base = c.base_stop().map(|(l, i)| (at(&c, &l), i));
    Item::Stop.set(&mut c, Some("A"), Val::Stop(base), &cx);
    assert!(!Item::Stop.own(&c, "A"));
    let tele = Item::Sys(SysQ::Telecentric);
    tele.set(&mut c, Some("A"), Val::Bool(true), &cx);
    assert!(c.state_snap("A").unwrap().telecentric && !c.sys.telecentric);
}

/// ピックアップ: 状態 B の値を A の値 × 倍率 ＋ オフセットに保ち、状態の名前を変える・消すと付いていく
#[test]
fn config_pickups() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A", "B"]);
        c0
    };
    c.push_elem(Pick::new(ElemKind::Plate));
    let now = |f: &Face| (f.field == "t").then(|| json!(3.0));
    let cache = HashMap::new();
    let cx = Cx {
        now: &now,
        cache: &cache,
    };
    let air = Item::Air(at(&c, &[0]));
    picks::set_pick(&mut c, &air, "B", &picks::Src::conf("A"), 2.0, 1.0);
    air.set(&mut c, Some("A"), Val::Num(3.0), &cx);
    assert!(picks::apply(&mut c, &cx));
    assert_eq!(c.air_at(&[0], Some("B")), 7.0);
    assert!(!picks::apply(&mut c, &cx), "変わらなければ書かない");
    // 面の値・システムの値も（基本から）
    let t = Item::Face(Face {
        id: at(&c, &[0]),
        surf: 0,
        field: "t".into(),
        idx: None,
    });
    picks::set_pick(&mut c, &t, "A", &picks::Src::conf(""), 1.0, 0.5);
    let w = Item::Sys(SysQ::Wave(0));
    picks::set_pick(&mut c, &w, "B", &picks::Src::conf("A"), 1.0, 0.0);
    w.set(&mut c, Some("A"), Val::Num(0.6), &cx);
    picks::apply(&mut c, &cx);
    assert_eq!(c.state_edit(&[0], "A", 0, "t"), Some(json!(3.5)));
    assert_eq!(w.get(&c, Some("B"), &cx), Some(Val::Num(0.6)));
    // ピックアップのある行は値が基本と同じでも出す
    assert!(items(&c, false, &[]).contains(&w));
    // 行の名前と行は行き来できる
    for it in [&air, &t, &w, &Item::Stop, &Item::Place(at(&c, &[0]), 3)] {
        let (loc, key) = picks::key_of(it);
        assert_eq!(picks::item_of(loc.as_deref(), &key).as_ref(), Some(it));
    }
    // 保存の形: 状態のピックアップは状態の picks に（状態の値を持つ空気は id を固めてあるので、空気の行も書ける）
    let mut v = c.project();
    picks::to_states(&c, &mut v);
    let id = c.ids_all()[0].1.clone();
    let air_id = format!("{id}_air");
    let sts = v["states"].as_array().unwrap();
    let picks_of = |n: &str| sts.iter().find(|s| s["name"] == n).unwrap()["picks"].clone();
    assert_eq!(
        picks_of("B"),
        json!([{"to": {"system": "wavelengths/0/um"}, "from": "A"},
            {"to": {"block": air_id, "item": "t"}, "from": "A", "scale": 2.0, "offset": 1.0}])
    );
    assert_eq!(
        picks_of("A"),
        json!([{"to": {"block": id, "surface": 0, "field": "t"}, "offset": 0.5}])
    );
    let mut d = c.clone();
    d.mc_picks.clear();
    d.elem_mut(0).mc_picks_mut().clear();
    for s in sts {
        if let Some(a) = s.get("picks") {
            d.set_state_picks(
                s["name"].as_str().unwrap(),
                serde_json::from_value(a.clone()).unwrap(),
            );
        }
    }
    picks::from_states(&mut d);
    let sorted = |c: &Combo| {
        let mut a: Vec<String> = c
            .mc_picks
            .iter()
            .chain(c.elems()[0].mc_picks())
            .map(|m| format!("{m:?}"))
            .collect();
        a.sort();
        a
    };
    assert_eq!(sorted(&d), sorted(&c));
    assert!(d.state_names().all(|n| d.state_picks(n).is_empty()));
    // 名前を変える・消す
    c.rename_state("A", "C").unwrap();
    assert_eq!(picks::pick_of(&c, &air, "B").unwrap().from, "C");
    assert_eq!(picks::pick_of(&c, &t, "C").unwrap().from, "");
    c.remove_state("C");
    assert!(picks::pick_of(&c, &air, "B").is_none());
    assert!(c.mc_picks.is_empty());
}

/// 構成をピックアップで足す・基本の値で足す・入れ替える
#[test]
fn insert_and_move_configs() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A", "B"]);
        c0
    };
    c.push_elem(Pick::new(ElemKind::Plate));
    c.set_state_air(&[0], "A", Some(9.0));
    let air = Item::Air(at(&c, &[0]));
    let n = picks::add_state_with_picks(&mut c, "A", std::slice::from_ref(&air)).unwrap();
    assert_eq!(c.state_list(), ["A", n.as_str(), "B"]);
    assert_eq!(c.air_at(&[0], Some(&n)), 9.0);
    assert_eq!(picks::pick_of(&c, &air, &n).unwrap().from, "A");
    let m = c.next_config_name();
    c.add_state(&m, None);
    c.place_state_after(&m, "A");
    assert_eq!(c.state_list()[1], m);
    assert!(c.move_state("B", -1));
    assert!(!c.move_state("A", -1));
    assert_eq!(c.state_names().last(), Some(n.as_str()));
}

/// 開口の最大の半径: 基本の開口が分かるときだけ、無いか円形・遮蔽の最大の半径を変える
#[test]
fn aperture_max_radius() {
    assert_eq!(
        face_json("aperture", &Val::Num(0.0), None, Some(&Value::Null)),
        Some(Value::Null)
    );
    assert_eq!(face_json("aperture", &Val::Num(4.0), None, None), None);
    let ring = json!({ "type": "circular", "min": 1.0, "max": 5.0, "dx": 0.0, "dy": 0.0 });
    assert_eq!(
        face_json("aperture", &Val::Num(4.0), None, Some(&ring)),
        Some(json!({ "type": "circular", "min": 1.0, "max": 4.0, "dx": 0.0, "dy": 0.0 }))
    );
    let rect = json!({ "type": "rect", "hx": 1.0, "hy": 2.0 });
    assert_eq!(
        face_json("aperture", &Val::Num(4.0), None, Some(&rect)),
        None
    );
    assert_eq!(
        face_json("aperture", &Val::Num(0.0), None, Some(&rect)),
        None
    );
    assert_eq!(face_val("aperture", None, Some(&rect)), Val::Unknown);
    assert_eq!(face_val("aperture", None, Some(&ring)), Val::Num(5.0));
    assert_eq!(
        face_val("aperture", None, Some(&Value::Null)),
        Val::Num(0.0)
    );
    assert_eq!(
        face_json("aperture", &Val::Num(3.0), None, Some(&Value::Null)),
        Some(json!({ "type": "circular", "min": 0.0, "max": 3.0 }))
    );
}

/// 書けないピックアップ（主波長の範囲の外など）は当てても変えたことにしない
#[test]
fn unwritable_pickup_is_not_a_change() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A"]);
        c0
    };
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &none,
        cache: &cache,
    };
    let w = Item::Sys(SysQ::Wave(0));
    picks::set_pick(&mut c, &w, "A", &picks::Src::conf(""), 0.0, 0.0);
    let p = Item::Sys(SysQ::Primary);
    picks::set_pick(&mut c, &p, "A", &picks::Src::conf(""), 0.0, 50.0);
    picks::apply(&mut c, &cx);
    assert!(!picks::apply(&mut c, &cx));
    // 書けない主波長のピックアップでシステムの値の写しを作らない
    let mut d = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A"]);
        c0
    };
    picks::set_pick(&mut d, &p, "A", &picks::Src::conf(""), 0.0, 50.0);
    picks::apply(&mut d, &cx);
    assert!(!d.any_state_sys());
}

/// 表の部品で描く状態の表: セルの種類・打った文字の読み方・空にすると基本へ・ピックアップは書けない・行の入れ替え
#[test]
fn sheet_cells_and_set() {
    use crate::widgets::sheet::{Kind, Sheet};
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A", "B"]);
        c0
    };
    c.push_elem(Pick::new(ElemKind::Plate));
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let air = Item::Air(at(&c, &[0]));
    let tele = Item::Sys(SysQ::Telecentric);
    let ap = Item::Sys(SysQ::ApType);
    picks::set_pick(&mut c, &air, "B", &picks::Src::conf("A"), 2.0, 0.0);
    let rows: Vec<sheet_view::Row> = [&air, &tele, &ap]
        .into_iter()
        .cloned()
        .map(sheet_view::Row::It)
        .collect();
    let cols = vec![None, Some("A".into()), Some("B".into())];
    macro_rules! mk {
        ($c:expr) => {
            sheet_view::McSheet {
                read: None,
                c: $c,
                rows: rows.clone(),
                cols: cols.clone(),
                now: &none,
                cache: &cache,
                stops: &[],
                surf_no: &|_, _, _| None,
                ranges: &[],
                acts: Default::default(),
            }
        };
    }
    // 書いた値（Set・Clear）を組合せに当てる（表を描いた後に当てる側がすることの代わり）
    let flush = |c: &mut Combo, acts: Vec<sheet_view::Act>| {
        sheet_view::flush(c, &rows, acts, &none, &cache);
    };
    let sh = mk!(&c);
    assert_eq!(sh.cols(), 4);
    assert!(sh.cell(0, 0).ro.is_some());
    assert!(matches!(sh.cell(0, 2).kind, Kind::Num { .. }));
    assert_eq!(sh.cell(1, 2).kind, Kind::Bool);
    assert!(matches!(sh.cell(2, 2).kind, Kind::List { .. }));
    let mut sh = mk!(&c);
    sh.set(0, 2, "4").unwrap();
    let a = sh.acts.take();
    flush(&mut c, a);
    let mut sh = mk!(&c);
    assert!(sh.cell(0, 2).mark);
    assert!(sh.set(0, 2, "x").is_err());
    assert!(sh.set(2, 2, "nope").is_err());
    sh.set(2, 2, "fnum").unwrap();
    let a = sh.acts.take();
    flush(&mut c, a);
    let mut sh = mk!(&c);
    // 受け付けない値は理由を返す（黙って捨てない）
    assert!(sh.set(1, 2, "maybe").is_err());
    sh.set(1, 2, "0").unwrap();
    let a = sh.acts.take();
    flush(&mut c, a);
    let mut sh = mk!(&c);
    // inf は読めるが、無限大は面の曲率半径だけ（空気の厚みは誤り）
    assert!(sh.set(0, 2, "inf").is_err());
    assert!(sh.set(0, 2, "-1").is_err());
    // ピックアップのセルは書けない
    assert!(sh.cell(0, 3).ro.is_some());
    // 空にすると基本の値
    sh.set(0, 2, "").unwrap();
    let a = sh.acts.take();
    flush(&mut c, a);
    let mut sh = mk!(&c);
    assert!(!sh.cell(0, 2).mark);
    assert!(sh.swap(0));
    assert!(matches!(sh.acts.borrow()[0], sheet_view::Act::Swap(0)));
    assert!(c.state_snap("A").unwrap().aperture.kind == ApertureKind::FNum);
}

/// 構成の列だけを見出しのドラッグで動かせ、最後の空の行に書いた名前の行を足す（表にある行・知らない名前は足さない）
#[test]
fn sheet_move_cols_and_add_rows() {
    use crate::widgets::sheet::Sheet;
    let c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A", "B"]);
        c0
    };
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let tele = Item::Sys(SysQ::Telecentric);
    let mut sh = sheet_view::McSheet {
        read: None,
        c: &c,
        rows: vec![sheet_view::Row::It(tele.clone())],
        cols: vec![None, Some("A".into()), Some("B".into())],
        now: &none,
        cache: &cache,
        stops: &[],
        surf_no: &|_, _, _| None,
        ranges: &[],
        acts: Default::default(),
    };
    assert!(!sh.can_move_col(0) && !sh.can_move_col(1));
    assert!(sh.can_move_col(2) && sh.can_move_col(3));
    assert!(!sh.move_col(1, 2));
    assert!(sh.move_col(3, 2));
    assert!(matches!(
        &sh.acts.borrow()[0],
        sheet_view::Act::Head(HeadAct::Move(n, -1)) if n == "B"
    ));
    let items = sh.addable();
    assert!(items.iter().all(|(_, it)| it.as_ref() != Some(&tele)));
    let stop = Item::Stop.label(sh.c);
    sh.add_row(&stop).unwrap();
    assert!(sh.add_row(&tele.label(sh.c)).is_err());
    assert!(sh.add_row("nope").is_err());
    sh.add_row(tr("Comment row")).unwrap();
    let mut labels: Vec<&String> = items.iter().map(|(l, _)| l).collect();
    labels.sort();
    labels.dedup();
    assert_eq!(labels.len(), items.len());
    let acts = sh.acts.borrow();
    assert!(matches!(&acts[1], sheet_view::Act::Add(Some(Item::Stop))));
    assert!(matches!(&acts[2], sheet_view::Act::Add(None)));
}

/// 表を描いて、セルを選んで Alt+↑ で 1 増やす（表の部品のキーが状態の値に届く）
#[test]
fn sheet_keys_reach_state_values() {
    let _g = crate::serve_lock();
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A"]);
        c0
    };
    c.push_elem(Pick::new(ElemKind::Plate));
    c.set_state_air(&[0], "A", Some(7.0));
    let mut view = View::default();
    let none = |_: &Face| None;
    let ctx = egui::Context::default();
    let mut t = 0.0;
    let mut frame =
        |c: &mut Combo, view: &mut View, events: Vec<egui::Event>, mods: egui::Modifiers| {
            t += 0.05;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 500.0),
                )),
                time: Some(t),
                // egui 0.37 から修飾キーは RawInput の欄でなく出来事で渡す
                events: std::iter::once(egui::Event::ModifiersChanged(mods))
                    .chain(events)
                    .collect(),
                ..Default::default()
            };
            let _ = ctx.run_ui(raw, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    super::ui(ui, c, view, &none, &[], &|_, _, _| None, &[], None);
                });
            });
            // 当てる側の代わりに、表の編集を組合せに当てる
            for e in std::mem::take(&mut view.pending) {
                e.apply_combo(c, view, &none);
            }
        };
    frame(&mut c, &mut view, vec![], Default::default());
    frame(&mut c, &mut view, vec![], Default::default());
    // 空気の行の A の列（行 1、列 3: 値の名前・基本・A）のセルを選ぶ
    view.sheet.select(0, 2);
    let key = |k: egui::Key, m: egui::Modifiers| egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: m,
    };
    frame(
        &mut c,
        &mut view,
        vec![key(egui::Key::ArrowUp, egui::Modifiers::ALT)],
        egui::Modifiers::ALT,
    );
    frame(&mut c, &mut view, vec![], Default::default());
    assert_eq!(c.air_at(&[0], Some("A")), 7.1);
}

/// 別の行からのピックアップ（OpticStudio の構成のピックアップの行）: 同じ構成の同じ要素の行・組合せの行（系の値）を元にでき、
/// 面の番号を付け替えると元の面の行も付いていく。ほかの要素の行は元にできない
#[test]
fn pickups_from_another_row() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A", "B"]);
        c0
    };
    c.push_elem(Pick::new(ElemKind::Plate));
    c.push_elem(Pick::new(ElemKind::Plate));
    let now = |f: &Face| (f.field == "t").then(|| json!(3.0));
    let cache = HashMap::new();
    let cx = Cx {
        now: &now,
        cache: &cache,
    };
    let id0 = at(&c, &[0]);
    let face = |surf: usize, field: &str| {
        Item::Face(Face {
            id: id0.clone(),
            surf,
            field: field.into(),
            idx: None,
        })
    };
    let (t0, air) = (face(0, "t"), Item::Air(at(&c, &[0])));
    let w = Item::Sys(SysQ::Wave(0));
    assert_eq!(picks::row_key(&c, &t0, &air).as_deref(), Some("air"));
    assert_eq!(picks::row_key(&c, &t0, &w).as_deref(), Some("sys:wave:0"));
    assert_eq!(picks::row_key(&c, &t0, &t0).as_deref(), Some(""));
    assert_eq!(picks::row_key(&c, &t0, &Item::Air(at(&c, &[1]))), None);
    // 構成 A の厚さ = 構成 A の後の空気 × 0.5
    air.set(&mut c, Some("A"), Val::Num(4.0), &cx);
    let src = picks::Src {
        from: "A".into(),
        row: "air".into(),
    };
    picks::set_pick(&mut c, &t0, "A", &src, 0.5, 0.0);
    // 構成 B の後の空気 = 構成 B の波長 1 × 10
    let wb = w.get(&c, Some("B"), &cx);
    let Some(Val::Num(um)) = wb else {
        panic!("{wb:?}")
    };
    let src = picks::Src {
        from: "B".into(),
        row: "sys:wave:0".into(),
    };
    picks::set_pick(&mut c, &air, "B", &src, 10.0, 0.0);
    assert!(picks::apply(&mut c, &cx));
    assert_eq!(c.state_edit(&[0], "A", 0, "t"), Some(json!(2.0)));
    assert_eq!(c.air_at(&[0], Some("B")), um * 10.0);
    // 保存して戻しても同じ（状態の値を持つ空気は id があるので、状態の picks に書いて読む）
    let mut v = c.project();
    picks::to_states(&c, &mut v);
    let mut d = c.clone();
    d.mc_picks.clear();
    d.elem_mut(0).mc_picks_mut().clear();
    for s in v["states"].as_array().unwrap() {
        if let Some(a) = s.get("picks") {
            d.set_state_picks(
                s["name"].as_str().unwrap(),
                serde_json::from_value(a.clone()).unwrap(),
            );
        }
    }
    picks::from_states(&mut d);
    assert_eq!(d, c);
    // 面の番号の付け替え: 先も元も付いていき、元の面が無くなればピックアップを外す
    let k1 = face(1, "k");
    let src = picks::Src {
        from: "A".into(),
        row: "face:0:t".into(),
    };
    picks::set_pick(&mut c, &k1, "B", &src, 1.0, 0.0);
    c.elem_mut(0).shift_face_picks(&|i| Some(i + 1));
    let m = picks::pick_of(&c, &face(2, "k"), "B").unwrap();
    assert_eq!(m.row, "face:1:t");
    assert!(picks::pick_of(&c, &face(1, "t"), "A").is_some());
    c.elem_mut(0).shift_face_picks(&|i| (i != 1).then_some(i));
    assert!(picks::pick_of(&c, &face(2, "k"), "B").is_none());
    assert_eq!(
        c.elems()[0].mc_picks().len(),
        1,
        "{:?}",
        c.elems()[0].mc_picks()
    );
}

/// 行・「+ 行」の欄の要素の名前はプロジェクトの id を頭に付けて見分けられる
#[test]
fn element_names_have_ids() {
    let mut c = Combo::default();
    c.push_elem(Pick::new(ElemKind::Lens));
    c.push_elem(Pick::new(ElemKind::Lens));
    let (a, b) = (el_name(&c, &at(&c, &[0])), el_name(&c, &at(&c, &[1])));
    assert_ne!(a, b);
    let ids = c.ids_all();
    assert!(
        a.starts_with(&ids[0].1) && b.starts_with(&ids[1].1),
        "{a} {b}"
    );
}

/// 輪になるピックアップ（構成 A の厚さ ← A の空気 × 2、A の空気 ← A の厚さ × 2 など）は元に選べず、前の版で作った輪は
/// 当てない（当てるたびに値が増えない）
#[test]
fn looped_pickups_are_not_applied() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A", "B"]);
        c0
    };
    c.push_elem(Pick::new(ElemKind::Plate));
    let now = |f: &Face| (f.field == "t").then(|| json!(3.0));
    let cache = HashMap::new();
    let cx = Cx {
        now: &now,
        cache: &cache,
    };
    let t0 = Item::Face(Face {
        id: at(&c, &[0]),
        surf: 0,
        field: "t".into(),
        idx: None,
    });
    let air = Item::Air(at(&c, &[0]));
    air.set(&mut c, Some("A"), Val::Num(4.0), &cx);
    let src = picks::Src {
        from: "A".into(),
        row: "air".into(),
    };
    picks::set_pick(&mut c, &t0, "A", &src, 2.0, 0.0);
    // 自分自身・逆向きは輪
    assert!(picks::would_loop(&c, &t0, "A", &t0, "A"));
    assert!(picks::would_loop(&c, &air, "A", &t0, "A"));
    assert!(!picks::would_loop(&c, &air, "B", &t0, "A"));
    assert!(!picks::would_loop(&c, &air, "A", &t0, ""));
    // 前の版で作った輪（直に書く）は当てない
    let src = picks::Src {
        from: "A".into(),
        row: "face:0:t".into(),
    };
    picks::set_pick(&mut c, &air, "A", &src, 2.0, 0.0);
    picks::apply(&mut c, &cx);
    let a = c.air_at(&[0], Some("A"));
    picks::apply(&mut c, &cx);
    assert_eq!(c.air_at(&[0], Some("A")), a);
    assert_eq!(a, 4.0);
}

/// コメント行（MCOM）: 構成ごとに文を持ち、基本と同じ文は状態の値にしない。構成の名前を変える・写す・消すと付いていき、
/// 行を消すと後ろのコメント行の番号を詰める。コメント行はピックアップを持たない
#[test]
fn comment_rows() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A", "B"]);
        c0
    };
    c.mc_comments.push(Default::default());
    c.mc_comments.push(Default::default());
    let now = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &now,
        cache: &cache,
    };
    let (a, b) = (Item::Comment(0), Item::Comment(1));
    assert!(items(&c, false, &[]).contains(&a) && items(&c, false, &[]).contains(&b));
    b.set(&mut c, None, Val::Text("note".into()), &cx);
    b.set(&mut c, Some("A"), Val::Text("wide".into()), &cx);
    b.set(&mut c, Some("B"), Val::Text("note".into()), &cx);
    assert_eq!(b.get(&c, Some("A"), &cx), Some(Val::Text("wide".into())));
    assert_eq!(b.get(&c, Some("B"), &cx), Some(Val::Text("note".into())));
    assert!(b.own(&c, "A") && !b.own(&c, "B"));
    c.rename_state("A", "W").unwrap();
    assert_eq!(c.mc_comments[1].values["W"], "wide");
    c.add_state("W2", Some("W"));
    assert_eq!(c.mc_comments[1].values["W2"], "wide");
    c.remove_state("W2");
    assert!(!c.mc_comments[1].values.contains_key("W2"));
    // コメント行・絞りの面の行はピックアップを持たず、元にもならない（プロジェクトの値の住所で書けない）
    assert!(!picks::pickable(&c, &a) && !picks::pickable(&c, &Item::Stop));
    assert_eq!(picks::row_key(&c, &a, &a), None);
    assert_eq!(
        picks::row_key(&c, &Item::Air("P1".into()), &Item::Stop),
        None
    );
    // 行を消すと詰まる
    let mut view = View::default();
    remove_row(&mut c, &mut view, &a, &now);
    assert_eq!(c.mc_comments.len(), 1);
    assert_eq!(c.mc_comments[0].values["W"], "wide");
    let (loc, key) = picks::key_of(&Item::Comment(0));
    assert_eq!(picks::item_of(loc.as_deref(), &key), Some(Item::Comment(0)));
}

/// コメント行を 2 行まとめて消すと、選んだ 2 行が消える（番号が詰まっても別の行を消さない）
#[test]
fn remove_several_comment_rows() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A"]);
        c0
    };
    let now = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &now,
        cache: &cache,
    };
    for t in ["c0", "c1", "c2"] {
        c.mc_comments.push(Default::default());
        let k = c.mc_comments.len() - 1;
        Item::Comment(k).set(&mut c, None, Val::Text(t.into()), &cx);
    }
    let view = View::default();
    // 表の 0・1 行目を消す（窓が作る編集）
    McEdit::RemoveComments(vec![0, 1]).apply_combo(&mut c, &view, &now);
    assert_eq!(c.mc_comments.len(), 1);
    assert_eq!(
        Item::Comment(0).get(&c, None, &cx),
        Some(Val::Text("c2".into()))
    );
}

/// 群の番号で指すピックアップと並びは、番号の付け替えで追い、消えた番号は外す
#[test]
fn remap_group_rows() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A"]);
        c0
    };
    let pk = |k: &str, r: &str| crate::combo::McPick {
        key: k.into(),
        to: "A".into(),
        from: "A".into(),
        row: r.into(),
        scale: 1.0,
        offset: 0.0,
    };
    c.mc_picks = vec![
        pk("shift:0", "shift:2"),
        pk("shift:2", "shift:1"),
        pk("shift:1", "stop"),
    ];
    c.mc_rank = [
        ("shift:2".to_string(), 0),
        ("shift:1".to_string(), 1),
        ("stop".to_string(), 2),
    ]
    .into();
    // 群 1 を消した（0→0、1→なし、2→1）
    let map = |i: usize| match i {
        0 => Some(0),
        1 => None,
        n => Some(n - 1),
    };
    remap_index_picks(&mut c.mc_picks, "shift", &map);
    remap_index_rank(&mut c.mc_rank, "shift", &map);
    let got: Vec<(&str, &str)> = c
        .mc_picks
        .iter()
        .map(|m| (m.key.as_str(), m.row.as_str()))
        .collect();
    assert_eq!(got, [("shift:0", "shift:1")]);
    assert_eq!(
        c.mc_rank,
        [("shift:1".to_string(), 0), ("stop".to_string(), 2)].into()
    );
}

/// 入れ替えた行の並びは組合せに残り、コメント行を消すと後ろの番号が詰まる
#[test]
fn row_order_is_kept_in_combo() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A"]);
        c0
    };
    let now = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &now,
        cache: &cache,
    };
    for t in ["c0", "c1", "c2"] {
        c.mc_comments.push(Default::default());
        let k = c.mc_comments.len() - 1;
        Item::Comment(k).set(&mut c, None, Val::Text(t.into()), &cx);
    }
    let rows: Vec<Item> = vec![Item::Comment(2), Item::Comment(0), Item::Comment(1)];
    picks::set_order(&mut c, &rows);
    let mut r: Vec<Item> = (0..3).map(Item::Comment).collect();
    picks::sort_rows(&picks::order_json(&c), &mut r);
    assert_eq!(r, rows);
    let mut view = View::default();
    remove_row(&mut c, &mut view, &Item::Comment(0), &now);
    let mut r: Vec<Item> = (0..2).map(Item::Comment).collect();
    picks::sort_rows(&picks::order_json(&c), &mut r);
    assert_eq!(r, [Item::Comment(1), Item::Comment(0)]);
}

/// 状態は変えた系の値だけを持ち、あとから基本のほかの値を変えると状態にも届く
#[test]
fn state_keeps_only_changed_system_values() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A"]);
        c0
    };
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &none,
        cache: &cache,
    };
    let w1 = Item::Sys(SysQ::Wave(0));
    w1.set(&mut c, Some("A"), Val::Num(0.7), &cx);
    // 基本の開口の値と 2 番目の波長を変える
    Item::Sys(SysQ::ApValue).set(&mut c, None, Val::Num(3.0), &cx);
    Item::Sys(SysQ::Wave(1)).set(&mut c, None, Val::Num(0.6), &cx);
    let s = c.state_snap("A").unwrap();
    assert_eq!(
        (s.waves[0].um, s.waves[1].um, s.aperture.value),
        (0.7, 0.6, 3.0)
    );
    // 状態で変えた値として出るのは波長 1 だけ
    let own: Vec<Item> = items(&c, false, &[])
        .into_iter()
        .filter(|i| matches!(i, Item::Sys(_)) && i.own(&c, "A"))
        .collect();
    assert_eq!(own, std::slice::from_ref(&w1));
    // 状態で波長を減らし、基本で足しても状態の数はそのまま
    let mut s = c.state_snap("A").unwrap();
    s.waves.truncate(1);
    c.set_state_snap("A", &s);
    c.sys.wavelengths.push(crate::sysset::Wave::um(0.8));
    assert_eq!(c.state_snap("A").unwrap().waves.len(), 1);
    // 状態で足した波長は、基本で減らしても残る
    let mut s = c.state_snap("A").unwrap();
    s.waves = vec![crate::sysset::Wave::um(0.7), crate::sysset::Wave::um(0.9)];
    c.set_state_snap("A", &s);
    c.sys.wavelengths.truncate(1);
    let w: Vec<f64> = c
        .state_snap("A")
        .unwrap()
        .waves
        .iter()
        .map(|w| w.um)
        .collect();
    assert_eq!(w, [0.7, 0.9]);
}

/// 無限大を受けるのは面の曲率半径だけ（厚み・円錐係数などは誤り）
#[test]
fn infinite_only_for_radius() {
    let face = |field: &str| {
        Item::Face(Face {
            id: "P1".into(),
            surf: 0,
            field: field.into(),
            idx: None,
        })
    };
    let inf = Val::Num(f64::INFINITY);
    assert!(sheet_view::check(&face("r"), &inf, "r").is_ok());
    assert!(sheet_view::check(&face("r"), &Val::Num(f64::NEG_INFINITY), "r").is_ok());
    for f in ["t", "k", "semi"] {
        assert!(sheet_view::check(&face(f), &inf, f).is_err(), "{f}");
    }
}

/// 要素の行の順位は要素が持ち、面を足す・消すと面の番号に付いていく
#[test]
fn row_rank_follows_face_numbers() {
    let mut c = {
        let mut c0 = Combo::with_elems(vec![Pick::new(ElemKind::Lens)]);
        c0.set_state_names(&["A"]);
        c0
    };
    let id0 = at(&c, &[0]);
    let face = |surf: usize| {
        Item::Face(Face {
            id: id0.clone(),
            surf,
            field: "r".into(),
            idx: None,
        })
    };
    picks::set_order(&mut c, &[face(1), Item::Stop, face(0)]);
    c.elem_mut(0).shift_faces(&|i| Some(i + 1));
    let mut r = vec![Item::Stop, face(1), face(2)];
    picks::sort_rows(&picks::order_json(&c), &mut r);
    assert_eq!(r, [face(2), Item::Stop, face(1)]);
    // 消した面の行の順位は外れる
    c.elem_mut(0).shift_faces(&|i| (i != 2).then_some(i));
    assert_eq!(c.elems()[0].mc_rank().len(), 1);
}

/// 入れ替えた並びのコメント行をまとめて消しても、選んだ行が消える（番号の大きい順に消す）
#[test]
fn remove_reordered_comment_rows() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A"]);
        c0
    };
    let now = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &now,
        cache: &cache,
    };
    for t in ["c0", "c1", "c2"] {
        c.mc_comments.push(Default::default());
        let k = c.mc_comments.len() - 1;
        Item::Comment(k).set(&mut c, None, Val::Text(t.into()), &cx);
    }
    let rows = vec![Item::Comment(1), Item::Comment(0), Item::Comment(2)];
    picks::set_order(&mut c, &rows);
    let view = View::default();
    // 表の 0・1 行目（コメント行 1・0）を消す（窓が作る編集。番号の大きい順に消す）
    McEdit::RemoveComments(vec![1, 0]).apply_combo(&mut c, &view, &now);
    assert_eq!(c.mc_comments.len(), 1);
    assert_eq!(
        Item::Comment(0).get(&c, None, &cx),
        Some(Val::Text("c2".into()))
    );
}

/// 行の OpticStudio の演算子: 系の値は番号つき、面は系の通しの面番号、座標ブレークは PRAM 1〜5、対応の無い行・面番号の
/// 分からない面は無し。最後の空の行は演算子名でも絞り込め、演算子と番号を打って足せる
#[test]
fn zmx_ops_filter_and_add() {
    use crate::widgets::sheet::Sheet;
    let l = "L2".to_string();
    // 要素 L2 の面 0・1 は系の面 3・4、座標ブレークの 0 番は系の面 2
    let surf_no = |id: &str, i: usize, cb: bool| -> Option<usize> {
        (id == "L2").then_some(())?;
        match (cb, i) {
            (false, 0) => Some(3),
            (false, 1) => Some(4),
            (true, 0) => Some(2),
            _ => None,
        }
    };
    let face = |surf: usize, field: &str, idx: Option<usize>| {
        Item::Face(Face {
            id: l.clone(),
            surf,
            field: field.into(),
            idx,
        })
    };
    let op = |it: &Item| it.zmx_op(&surf_no);
    assert_eq!(op(&Item::Sys(SysQ::Wave(1))).as_deref(), Some("WAVE 2"));
    assert_eq!(op(&Item::Sys(SysQ::FieldY(0))).as_deref(), Some("YFIE 1"));
    assert_eq!(op(&Item::Sys(SysQ::ApValue)).as_deref(), Some("APER"));
    assert_eq!(op(&Item::Sys(SysQ::ObjDist)).as_deref(), Some("THIC 0"));
    assert_eq!(op(&Item::Sys(SysQ::Telecentric)), None);
    assert_eq!(op(&Item::Stop).as_deref(), Some("STPS"));
    assert_eq!(op(&face(0, "t", None)).as_deref(), Some("THIC 3"));
    assert_eq!(op(&face(1, "r", None)).as_deref(), Some("CRVT 4"));
    assert_eq!(op(&face(1, "material", None)).as_deref(), Some("GLSS 4"));
    assert_eq!(op(&face(0, "asph", Some(1))).as_deref(), Some("PRAM 3 2"));
    assert_eq!(op(&face(0, "aperture", None)).as_deref(), Some("APMX 3"));
    let cb = format!("{CB_FIELD}cb");
    assert_eq!(op(&face(0, &cb, Some(3))).as_deref(), Some("PRAM 2 4"));
    assert_eq!(
        op(&face(0, &format!("{CB_FIELD}ignore"), None)).as_deref(),
        Some("IGNR 2")
    );
    assert_eq!(op(&face(5, "t", None)), None, "今の系に無い面");
    assert_eq!(op(&Item::Air(l.clone())).as_deref(), Some("THIC 4"));
    assert_eq!(op(&Item::Place(l.clone(), 0)), None);

    // 最後の空の行: 演算子名（大小を問わない）で絞り、演算子と番号で足す
    let c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A", "B"]);
        c0
    };
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let mut sh = sheet_view::McSheet {
        read: None,
        c: &c,
        rows: Vec::new(),
        cols: vec![None, Some("A".into()), Some("B".into())],
        now: &none,
        cache: &cache,
        stops: &[],
        surf_no: &surf_no,
        ranges: &[],
        acts: Default::default(),
    };
    let Some(crate::widgets::sheet::Cell {
        kind: crate::widgets::sheet::Kind::List { items, .. },
        ..
    }) = sh.new_row(true)
    else {
        panic!("候補の一覧");
    };
    let wave1 = Item::Sys(SysQ::Wave(0)).label(sh.c);
    assert!(items.iter().any(|(l, d)| *l == wave1 && d == "WAVE 1"));
    let f = crate::widgets::sheet::filter_items(&items, "wave");
    assert_eq!(f.first().map(|x| x.1.as_str()), Some("WAVE 1"), "{f:?}");
    let f = crate::widgets::sheet::filter_items(&items, "APER");
    assert_eq!(f.first().map(|x| x.1.as_str()), Some("APER"), "{f:?}");
    sh.add_row("wave 1").unwrap();
    sh.add_row("STPS").unwrap();
    assert!(sh.add_row("THIC 99").is_err());
    let acts = sh.acts.borrow();
    assert!(matches!(
        &acts[0],
        sheet_view::Act::Add(Some(Item::Sys(SysQ::Wave(0))))
    ));
    assert!(matches!(&acts[1], sheet_view::Act::Add(Some(Item::Stop))));
}

/// 要素を置いた表: 最後の面の厚さと要素の後の空気は同じ THIC j。打って足すと空気の行になり、途中の面の厚さはその面の行
#[test]
fn zmx_op_thic_of_last_surface_adds_air() {
    use crate::widgets::sheet::Sheet;
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_state_names(&["A"]);
        c0
    };
    c.insert_plane(0);
    let l = at(&c, &[0]);
    // 要素の面 0・1 は系の面 1・2
    let now = |f: &Face| (f.surf < 2 && !f.field.starts_with(CB_FIELD)).then(|| json!(1.0));
    let l2 = l.clone();
    let surf_no = move |id: &str, i: usize, cb: bool| -> Option<usize> {
        (id == l2 && !cb && i < 2).then_some(i + 1)
    };
    let cache = HashMap::new();
    let mut sh = sheet_view::McSheet {
        read: None,
        c: &c,
        rows: Vec::new(),
        cols: vec![None, Some("A".into())],
        now: &now,
        cache: &cache,
        stops: &[],
        surf_no: &surf_no,
        ranges: &[],
        acts: Default::default(),
    };
    let ops = sh.addable_ops();
    let thic2 = ops.iter().filter(|(_, op, _)| op == "THIC 2").count();
    assert!(thic2 >= 2, "{ops:?}");
    sh.add_row("THIC 2").unwrap();
    sh.add_row("thic 1").unwrap();
    let acts = sh.acts.borrow();
    assert!(
        matches!(&acts[0], sheet_view::Act::Add(Some(Item::Air(x))) if *x == l),
        "{acts:?}"
    );
    assert!(
        matches!(&acts[1], sheet_view::Act::Add(Some(Item::Face(f))) if f.surf == 0 && f.field == "t"),
        "{acts:?}"
    );
}

/// 群の移動と視野の重みのピックアップもプロジェクトの状態のピックアップに書け（群のブロックの `shift`・系の
/// `fields/weights/i`）、プロジェクトで状態を当てても同じ値になる。保存して開き直すと行のピックアップに戻る
#[test]
fn group_shift_and_field_weight_picks_go_to_states() {
    let mut c = Combo::with_elems((0..3).map(|_| Pick::new(ElemKind::Plate)).collect());
    c.make_group(&[vec![1], vec![2]], "G1").unwrap();
    c.set_state_names(&["A", "B"]);
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &none,
        cache: &cache,
    };
    let (sh, fw) = (Item::Shift(0), Item::Sys(SysQ::FieldW(0)));
    sh.set(&mut c, Some("A"), Val::Num(2.0), &cx);
    fw.set(&mut c, Some("A"), Val::Num(4.0), &cx);
    picks::set_pick(&mut c, &sh, "B", &picks::Src::conf("A"), 1.0, 0.5);
    picks::set_pick(&mut c, &fw, "B", &picks::Src::conf("A"), 0.5, 0.0);
    assert!(picks::apply(&mut c, &cx));
    assert_eq!(sh.get(&c, Some("B"), &cx), Some(Val::Num(2.5)));
    assert_eq!(fw.get(&c, Some("B"), &cx), Some(Val::Num(2.0)));
    let mut v = c.project();
    picks::to_states(&c, &mut v);
    let st = v["states"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "B")
        .unwrap()
        .clone();
    let mut got: Vec<String> = st["picks"]
        .as_array()
        .unwrap()
        .iter()
        .map(Value::to_string)
        .collect();
    got.sort();
    let mut want: Vec<String> = [
        json!({"to": {"block": "G1", "item": "shift"}, "from": "A", "offset": 0.5}),
        json!({"to": {"system": "fields/weights/0"}, "from": "A", "scale": 0.5}),
    ]
    .iter()
    .map(Value::to_string)
    .collect();
    want.sort();
    assert_eq!(got, want);
    // プロジェクトで状態 B を当てる: 状態の値を消しても、ピックアップが状態 A から同じ値を作る
    let mut bare = v.clone();
    let sb = bare["states"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["name"] == "B")
        .unwrap();
    sb.as_object_mut().unwrap().remove("set");
    sb.as_object_mut().unwrap().remove("system");
    let p = lensbench_project::Project::from_json(&bare.to_string()).unwrap();
    let q = serde_json::to_value(p.with_state("B").unwrap()).unwrap();
    assert_eq!(q["fields"]["weights"][0], json!(2.0), "{}", q["fields"]);
    fn find<'a>(v: &'a Value, id: &str) -> Option<&'a Value> {
        v.as_array()?.iter().find_map(|b| {
            if b["id"] == id {
                Some(b)
            } else {
                find(&b["blocks"], id)
            }
        })
    }
    assert_eq!(find(&q["blocks"], "G1").unwrap()["shift"], json!(2.5));
    // 開き直すと行のピックアップに戻る
    let mut d = c.clone();
    d.mc_picks.clear();
    d.set_state_picks("B", serde_json::from_value(st["picks"].clone()).unwrap());
    picks::from_states(&mut d);
    assert!(picks::pick_of(&d, &sh, "B").is_some());
    assert!(picks::pick_of(&d, &fw, "B").is_some());
    assert!(d.state_picks("B").is_empty());
}

/// 表の編集（列の足す・写す・動かす・名前・消す、ON/OFF・後の空気・群の移動のセル）を文書の操作で当てた文書が、
/// 組合せに当てて書き出した文書と同じ（例題の全部、状態が無い例題は状態を 2 つ足して）
#[test]
fn table_edits_match_the_combination() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let none = |_: &Face| None;
    let view = View::default();
    let (mut same, mut skipped) = (0, 0);
    for f in names {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Ok(mut c) = Combo::from_project(&v, &dir) else {
            continue;
        };
        c.freeze_ids();
        if c.state_count() == 0 {
            c.add_state("Config 1", None);
            c.add_state("Config 2", Some("Config 1"));
        }
        let Ok(p) = c.to_project() else { continue };
        let states = c.state_list();
        let (s0, s1) = (states[0].clone(), states[states.len() - 1].clone());
        let mut edits = vec![
            McEdit::AddState {
                name: "copy".into(),
                from: Some(s0.clone()),
                after: Some(s0.clone()),
            },
            McEdit::AddState {
                name: "fresh".into(),
                from: None,
                after: Some(s0.clone()),
            },
            McEdit::MoveState(s0.clone(), 1),
            McEdit::MoveState(s1.clone(), -1),
            McEdit::RemoveState(s1.clone()),
            McEdit::RenameState(s0.clone(), "renamed".into()),
        ];
        for (l, id) in c.ids_all() {
            let Some(pk) = c.get(&l) else { continue };
            for st in [None, Some(s0.clone()), Some(s1.clone())] {
                if pk.kind().has_on() {
                    let on = !c.on_in(&l, st.as_deref());
                    edits.push(McEdit::Set(Item::On(id.clone()), st.clone(), Val::Bool(on)));
                }
                edits.push(McEdit::Set(
                    Item::Air(id.clone()),
                    st.clone(),
                    Val::Num(6.25),
                ));
            }
            edits.push(McEdit::Clear(Item::On(id.clone()), s1.clone()));
            edits.push(McEdit::Clear(Item::Air(id.clone()), s1.clone()));
        }
        // 状態の列のほかの行（系の値・面の値・絞り・置き方・構成・経路）: 今の値を少し変える・やめる
        let cx = Cx {
            now: &none,
            cache: &view.base_cache,
        };
        for it in items(&c, true, &[]) {
            if matches!(
                it,
                Item::On(_) | Item::Air(_) | Item::Shift(_) | Item::Comment(_)
            ) {
                continue;
            }
            let v = match it.get(&c, Some(&s0), &cx) {
                Some(Val::Num(x)) => Val::Num(x + 0.5),
                Some(Val::Bool(b)) => Val::Bool(!b),
                Some(Val::Int(k)) => Val::Int(k + 1),
                Some(Val::Choice(i, ks)) => Val::Choice((i + 1) % ks.len(), ks),
                Some(Val::Text(t)) => Val::Text(format!("{t}x")),
                _ => continue,
            };
            edits.push(McEdit::Set(it.clone(), Some(s0.clone()), v));
            edits.push(McEdit::Clear(it, s1.clone()));
        }
        for g in 0..c.groups().len() {
            edits.push(McEdit::Set(Item::Shift(g), Some(s0.clone()), Val::Num(1.5)));
            edits.push(McEdit::Clear(Item::Shift(g), s1.clone()));
        }
        for e in edits {
            let Some(ops) = e.ops(&p, &c, &view, &none) else {
                skipped += 1;
                continue;
            };
            let mut old = c.clone();
            e.apply_combo(&mut old, &view, &none);
            let x = old.to_project().map(|q| serde_json::to_value(q).unwrap());
            let y = ops
                .and_then(|(ops, _)| lensbench_project::doc_ops::apply(&p, &ops))
                .map(|q| serde_json::to_value(q).unwrap());
            match (x, y) {
                (Ok(x), Ok(y)) => {
                    assert_eq!(x, y, "{f} {e:?}");
                    same += 1;
                }
                (Err(_), Err(_)) => {}
                // 光束が当てる状態を消す・光束と同じ名前にするのは、組合せは通すが操作は断る
                (Ok(_), Err(e2)) if e2.contains("beam") => {}
                (x, y) => panic!("{f} {e:?}: {:?} / {:?}", x.err(), y.err()),
            }
        }
    }
    eprintln!("same {same} skipped {skipped}");
    assert!(same > 100, "{same} {skipped}");
}

/// 動かす量の範囲（ranges）の外の値のセルに注意を出す: 見本 P6 の群 front の移動を −0.3〜0.5、物体距離を 1000 以上に
/// すると、状態 near の 2 つ（−0.4・500）だけが外。範囲を書いていない行・範囲の中の値には出さない
#[test]
fn out_of_range_cells_warn() {
    use crate::widgets::sheet::Sheet;
    use lensbench_project::ranges::Range;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let v: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("P6_states_focus_group.json")).unwrap(),
    )
    .unwrap();
    let c = Combo::from_project(&v, &root).unwrap();
    let ranges = vec![
        Range {
            value: "front.shift".into(),
            min: Some(-0.3),
            max: Some(0.5),
        },
        Range {
            value: "object_distance".into(),
            min: Some(1000.0),
            max: None,
        },
    ];
    let g = c
        .groups()
        .iter()
        .position(|g| g.name == "front")
        .expect("front");
    let rows = [
        Item::Shift(g),
        Item::Sys(SysQ::ObjDist),
        Item::Sys(SysQ::Telecentric),
    ];
    let cols: Vec<Option<String>> = std::iter::once(None)
        .chain(c.state_list().into_iter().map(Some))
        .collect();
    let near = 1 + cols
        .iter()
        .position(|x| x.as_deref() == Some("near"))
        .unwrap();
    let far = 1 + cols
        .iter()
        .position(|x| x.as_deref() == Some("far"))
        .unwrap();
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let sh = sheet_view::McSheet {
        read: None,
        c: &c,
        rows: rows.iter().cloned().map(sheet_view::Row::It).collect(),
        cols,
        now: &none,
        cache: &cache,
        stops: &[],
        surf_no: &|_, _, _| None,
        ranges: &ranges,
        acts: Default::default(),
    };
    for r in 0..2 {
        let cell = sh.cell(r, near);
        assert!(cell.warn, "row {r}: {:?}", cell.text);
        assert!(
            cell.tip.contains("-0.3") || cell.tip.contains("1000"),
            "{}",
            cell.tip
        );
        assert!(!sh.cell(r, far).warn, "row {r} far");
    }
    assert!(!sh.cell(2, near).warn);
}

/// 取り込みの中の群の移動の行は、基本の列に打ち込むと群の基本の移動になる（前は黙って元に戻った）。状態の列は
/// 状態の値
#[test]
fn zgroup_shift_base_column_sets_the_group() {
    let mut c = Combo::default();
    let p = Pick::held(
        ElemKind::ZmxRange,
        &serde_json::json!({"type": "import", "id": "Z", "source": {"file": {"path": ""}},
            "groups": [{"id": "G1", "from": 2, "to": 3, "shift": 1.5}]}),
    )
    .unwrap();
    c.push_elem(p);
    c.set_state_names(&["A"]);
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &none,
        cache: &cache,
    };
    let it = Item::ZShift(at(&c, &[0]), 0);
    it.set(&mut c, None, Val::Num(2.5), &cx);
    assert_eq!(c.elems()[0].zgroup_shift(0), Some(2.5));
    assert_eq!(it.get(&c, None, &cx), Some(Val::Num(2.5)));
    // 状態の列はその状態の値で、基本は変えない
    it.set(&mut c, Some("A"), Val::Num(4.0), &cx);
    assert_eq!(c.elems()[0].zgroup_shift(0), Some(2.5));
    assert_eq!(it.get(&c, Some("A"), &cx), Some(Val::Num(4.0)));
}

/// 表の行は要素をブロックの id で指す: 前に要素を足しても、足した行・値は同じ要素のまま
#[test]
fn rows_follow_the_element_by_id() {
    let mut c = Combo::with_elems(vec![Pick::new(ElemKind::Plate), Pick::new(ElemKind::Plate)]);
    c.set_state_names(&["A"]);
    c.freeze_ids();
    let none = |_: &Face| None;
    let cache = HashMap::new();
    let cx = Cx {
        now: &none,
        cache: &cache,
    };
    let air = Item::Air(at(&c, &[1]));
    air.set(&mut c, Some("A"), Val::Num(7.0), &cx);
    let pinned = [Item::On(at(&c, &[1]))];
    c.insert_plane(0);
    assert_eq!(at(&c, &[2]), *air.id().unwrap(), "後ろへずれた要素の id");
    assert_eq!(air.get(&c, Some("A"), &cx), Some(Val::Num(7.0)));
    assert!(air.own(&c, "A"));
    let rows = items(&c, false, &pinned);
    assert!(rows.contains(&air) && rows.contains(&pinned[0]), "{rows:?}");
    assert!(air.label(&c).starts_with(air.id().unwrap()));
}
