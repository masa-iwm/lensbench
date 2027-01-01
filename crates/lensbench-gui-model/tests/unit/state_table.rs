//! 状態の表（マルチコンフィグの表）の試験。系は文書（[`lensbench_docedit::doc_open::open`]）で作り、表の編集は窓と同じく
//! [`McEdit`] を文書の操作と見え方にして当て、表の読み口 [`McDoc`] で読む

use lensbench_docedit::face_items::CB_FIELD;
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::selection::Pick;
use lensbench_docedit::sysset::ApertureKind;
use lensbench_gui_base::i18n::tr;
use lensbench_gui_model::state_table::*;
use lensbench_project::Project;
use serde_json::{json, Value};
use std::collections::HashMap;

/// 平行平板の要素（厚さ 3 mm）
fn plate(id: &str) -> Value {
    json!({"type": "lens", "id": id, "source": {"surfaces": [{"t": 3, "medium": "N-BK7"}, {}]}})
}

/// 両凸の玉
fn lens(id: &str) -> Value {
    json!({"type": "lens", "id": id, "source": {"surfaces": [
        {"radius": 50, "t": 4, "medium": "N-BK7"}, {"radius": -50}]}})
}

/// 1 面の面の並び
fn plane(id: &str) -> Value {
    json!({"type": "surfaces", "id": id, "surfaces": [{}]})
}

fn air(id: &str, t: f64) -> Value {
    json!({"type": "air", "id": id, "t": t})
}

/// 値の無い面の今の値
pub(super) fn none(_: &Face) -> Option<Value> {
    None
}

/// 試験の文書: 正と見え方と表の窓の状態
pub(super) struct Doc {
    pub(super) p: Project,
    gv: GuiView,
    view: View,
}

impl Doc {
    /// ブロック blocks（波長 2 つ・EPD 10 mm）に状態 states を足した、開いた文書
    fn new(blocks: Vec<Value>, states: &[&str]) -> Doc {
        let v = json!({
            "wavelengths": [{"um": 0.55}, {"um": 0.65}],
            "aperture": {"type": "epd", "value": 10},
            "fields": {"type": "angle", "points": [[0, 0]]},
            "blocks": blocks,
        });
        Doc::open(&v, states)
    }

    /// 文書の JSON v（相対パスは見本のフォルダから）を開き、状態 states を足す
    pub(super) fn open(v: &Value, states: &[&str]) -> Doc {
        let dir = super::expect::root().join("examples/projects");
        let p = lensbench_docedit::doc_open::open(v, &dir).unwrap_or_else(|e| panic!("{e}"));
        let mut d = Doc {
            p,
            gv: GuiView::default(),
            view: View::default(),
        };
        let ops: Vec<_> = states
            .iter()
            .map(|n| lensbench_project::doc_ops::DocOp::AddState {
                state: n.to_string(),
                from: None,
                after: None,
            })
            .collect();
        d.p = lensbench_project::doc_ops::apply(&d.p, &ops).unwrap();
        d
    }

    /// 表の読み口（窓が読むのと同じ）
    pub(super) fn read(&self) -> McDoc {
        McDoc::of(&self.p, self.gv.state.as_deref(), &self.gv.sys_own).with_view(&self.gv)
    }

    /// 表の編集を当てる（窓の当てる側 `apply_mc_edits` と同じ順: 見え方の編集、文書の操作と返った見え方、
    /// 状態の列の編集の後の見え方）
    fn edit_now(&mut self, e: McEdit, now: FaceNow) -> Result<(), String> {
        let d = self.read();
        if let Some((ops, v)) = e.view_edit(&self.gv, &d) {
            return self.put(&ops, Some(v));
        }
        match e.ops(&self.p, &d, &self.gv, &self.view, now) {
            Some(Ok((ops, v))) => {
                let v = v.or_else(|| e.view_after(&self.gv, &d));
                self.put(&ops, v)
            }
            Some(Err(x)) => Err(x),
            None => Err(format!("{e:?} is not a document operation")),
        }
    }

    /// 面の今の値の無い表の編集（当たらなければ落とす）
    pub(super) fn edit(&mut self, e: McEdit) {
        let s = format!("{e:?}");
        self.edit_now(e, &none)
            .unwrap_or_else(|x| panic!("{s}: {x}"));
    }

    /// 行 it の、状態 st（None は基本）の値を v に
    pub(super) fn set(&mut self, it: &Item, st: Option<&str>, v: Val) {
        self.edit(McEdit::Set(it.clone(), st.map(str::to_string), v));
    }

    /// 状態 to の行 it を、元 src × scale ＋ offset のピックアップに
    fn pick(&mut self, it: &Item, to: &str, src: picks::Src, scale: f64, offset: f64) {
        self.edit(McEdit::Pick(
            it.clone(),
            to.into(),
            Some((src, scale, offset)),
        ));
    }

    fn put(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
        v: Option<GuiView>,
    ) -> Result<(), String> {
        let (q, v) = match v {
            Some(v) => v.apply_with(self.p.clone(), ops, false)?,
            None => self.gv.apply_with(self.p.clone(), ops, true)?,
        };
        self.p = q;
        self.gv = v;
        Ok(())
    }

    /// 状態 n の名前の並び
    fn states(&self) -> Vec<String> {
        self.p.states.iter().map(|s| s.name.clone()).collect()
    }

    /// 状態 n の
    pub(super) fn state(&self, n: &str) -> &lensbench_project::State {
        self.p.states.iter().find(|s| s.name == n).expect("state")
    }

    /// 状態 n が書いた、要素 id の面 surf の値 field（状態の面の上書きの並びの最後の値。基本と同じ値も）
    fn state_face(&self, n: &str, id: &str, surf: usize, field: &str) -> Option<Value> {
        let list = self
            .state(n)
            .set
            .get(id)?
            .get("surface_edits")?
            .as_array()?;
        list.iter()
            .flat_map(|x| lensbench_docedit::face_items::edit_items(x).unwrap_or_default())
            .rfind(|(s, f, _)| *s == surf && f == field)
            .map(|x| x.2)
    }
}

/// 文書の試験の行の読み
pub(super) trait InDoc {
    /// 状態 n で値を変えているか
    fn own_in(&self, d: &Doc, n: &str) -> bool;
    /// 状態 st の表に出す値（ピックアップは元の行の今の値から）
    fn val(&self, d: &Doc, st: Option<&str>, now: FaceNow) -> Option<Val>;
}

impl InDoc for Item {
    fn own_in(&self, d: &Doc, n: &str) -> bool {
        McRead::own(&d.read(), self, n)
    }

    fn val(&self, d: &Doc, st: Option<&str>, now: FaceNow) -> Option<Val> {
        shown_value(&d.read(), self, st, &d.view, now)
    }
}

fn face(id: &str, surf: usize, field: &str) -> Item {
    Item::Face(Face {
        id: id.into(),
        surf,
        field: field.into(),
        idx: None,
    })
}

/// 状態で変えた値の行だけを出し、状態の列のセルを変えるとその状態の値、基本に戻すと外れる
#[test]
fn rows_follow_state_values() {
    let z = json!({"type": "import", "id": "Z",
        "source": {"file": {"path": "../../tests/refs/A0/system.zmx"}}});
    let mut d = Doc::new(
        vec![z, air("Za", 5.0), plate("P"), air("Pa", 10.0)],
        &["State 1", "State 2"],
    );
    assert!(items(&d.read(), false, &[]).is_empty());
    let cf = Item::Config("Z".into());
    d.set(&cf, Some("State 2"), Val::Int(2));
    assert_eq!(items(&d.read(), false, &[]), vec![cf.clone()]);
    d.set(&cf, Some("State 1"), Val::Int(1));
    // 基本と同じ値は状態の値として書かない（文書の状態は基本との差だけを持つ）。基本と違う値なら状態の値
    assert!(!cf.own_in(&d, "State 1") && cf.own_in(&d, "State 2"));
    assert_eq!(d.read().config("Z", Some("State 2")), Some(2));
    d.edit(McEdit::Clear(cf.clone(), "State 2".into()));
    assert_eq!(d.read().config("Z", Some("State 2")), Some(1));
    // 全部: 要素の ON/OFF・後の空気・構成
    let all = items(&d.read(), true, &[]);
    assert!(all.contains(&Item::On("P".into())) && all.contains(&Item::Air("P".into())));
    d.set(&Item::Air("P".into()), Some("State 2"), Val::Num(7.0));
    assert_eq!(d.read().air("P", Some("State 2")), Some(7.0));
    assert_eq!(d.read().air("P", None), Some(10.0));
    // 負の間隔も状態の値になる（0 に切り上げない）
    d.set(&Item::Air("P".into()), Some("State 2"), Val::Num(-3.5));
    assert_eq!(d.read().air("P", Some("State 2")), Some(-3.5));
}

/// 軸外の鏡の傾きは置き方の tilt（取り付けのずれ）: 状態の列で変えると状態の値は tilt に書かれ、表は fold でなく tilt を読む
#[test]
fn off_axis_mirror_tilts_in_states() {
    let m = json!({"type": "mirror", "id": "M", "off_axis": [0, 50.8],
        "surface": {"radius": -50.8, "conic": -1, "semi": 12.7}});
    let mut d = Doc::new(
        vec![json!({"type": "stop"}), air("Sa", 20.0), m, air("Ma", 50.8)],
        &["State 1", "State 2"],
    );
    let it = Item::Place("M".into(), 2);
    d.set(&it, Some("State 2"), Val::Num(0.1));
    assert_eq!(d.read().place("M", Some("State 2"), 2), Some(0.1));
    assert_eq!(d.read().place("M", None, 2), Some(0.0));
    assert!(it.own_in(&d, "State 2") && !it.own_in(&d, "State 1"));
    let st = &d.p.states.iter().find(|s| s.name == "State 2").unwrap().set["M"];
    assert!(
        st.contains_key("tilt") && !st.contains_key("fold"),
        "{st:?}"
    );
}

/// 物体までの距離は、見せる字だけ短い。書き換えの字は全桁なので、変えずに決めても値は変わらない
#[test]
fn object_distance_keeps_every_digit() {
    let mut d = Doc::new(Vec::new(), &["A"]);
    let od = Item::Sys(SysQ::ObjDist);
    let x = 1234567.891234567;
    d.set(&od, None, Val::Text(x.to_string()));
    let v = od.val(&d, None, &none).unwrap();
    d.set(&od, Some("A"), v);
    assert_eq!(d.read().sys_at(Some("A")).object_distance, Some(x));
}

/// 系の値の行: 状態の列を変えるとその状態の系の値になり、基本に戻すと（ほかに違いが無ければ）状態の系の値は外れる
#[test]
fn system_rows() {
    let mut d = Doc::new(Vec::new(), &["A", "B"]);
    assert!(!items(&d.read(), false, &[])
        .iter()
        .any(|i| matches!(i, Item::Sys(_))));
    let w2 = Item::Sys(SysQ::Wave(1));
    d.set(&w2, Some("A"), Val::Num(0.55));
    assert_eq!(d.read().sys_at(Some("A")).waves[1].um, 0.55);
    assert!(w2.own_in(&d, "A") && !w2.own_in(&d, "B"));
    assert!(items(&d.read(), false, &[]).contains(&w2));
    assert_eq!(w2.val(&d, Some("B"), &none), Some(Val::Num(0.65)));
    // 開口の種類を F 値にすると初めの値
    let at = Item::Sys(SysQ::ApType);
    d.set(&at, Some("B"), Val::Choice(1, &AP_KEYS));
    assert_eq!(d.read().sys_at(Some("B")).aperture.kind, ApertureKind::FNum);
    assert_eq!(
        Item::Sys(SysQ::ApValue).val(&d, Some("B"), &none),
        Some(Val::Num(5.0))
    );
    // 物体距離
    let od = Item::Sys(SysQ::ObjDist);
    d.set(&od, Some("A"), Val::Text("100".into()));
    assert_eq!(d.read().sys_at(Some("A")).object_distance, Some(100.0));
    d.edit(McEdit::Clear(w2.clone(), "A".into()));
    d.edit(McEdit::Clear(od, "A".into()));
    assert!(d.state("A").system.is_empty(), "{:?}", d.state("A").system);
    // 基本を変える
    d.set(&w2, None, Val::Num(0.6));
    assert_eq!(d.p.wavelengths[1].um, 0.6);
}

/// 面の行: 足すと全部の状態に今の値が入り、状態の列を変えるとその状態だけ、行を消すと上書きが外れる
#[test]
fn face_rows() {
    let mut d = Doc::new(vec![plate("P"), air("Pa", 10.0)], &[]);
    let now = |f: &Face| match f.field.as_str() {
        "t" => Some(json!(3.0)),
        "asph" => Some(json!([])),
        _ => None,
    };
    let it = face("P", 0, "t");
    // 状態が無ければ構成 2 つを足す
    d.edit_now(McEdit::AddRow(it.clone()), &now).unwrap();
    d.view.pinned.push(it.clone());
    assert_eq!(d.states(), ["State 1", "State 2"]);
    assert_eq!(d.state_face("State 2", "P", 0, "t"), Some(json!(3.0)));
    assert!(items(&d.read(), false, &d.view.pinned).contains(&it));
    let set = |d: &mut Doc, it: &Item, st: &str, v: f64| {
        let e = McEdit::Set(it.clone(), Some(st.into()), Val::Num(v));
        d.edit_now(e, &now).unwrap();
    };
    set(&mut d, &it, "State 2", 5.0);
    assert_eq!(it.val(&d, Some("State 2"), &now), Some(Val::Num(5.0)));
    assert_eq!(it.val(&d, Some("State 1"), &now), Some(Val::Num(3.0)));
    assert_eq!(d.state_face("State 2", "P", 0, "t"), Some(json!(5.0)));
    // 並びの値（非球面）は番号の所だけ変える
    let asph = |k| {
        Item::Face(Face {
            id: "P".into(),
            surf: 0,
            field: "asph".into(),
            idx: Some(k),
        })
    };
    let a = asph(1);
    set(&mut d, &a, "State 1", -2e-5);
    assert_eq!(
        d.state_face("State 1", "P", 0, "asph"),
        Some(json!([0.0, -2e-5]))
    );
    assert!(items(&d.read(), false, &[]).contains(&a));
    // 1 つの番号の行を基本に戻す・消すと、ほかの番号の状態の値は残る
    let a2 = asph(2);
    set(&mut d, &a2, "State 1", 3e-7);
    d.edit_now(McEdit::Clear(a2.clone(), "State 1".into()), &now)
        .unwrap();
    assert_eq!(
        d.state_face("State 1", "P", 0, "asph"),
        Some(json!([0.0, -2e-5, 0.0]))
    );
    d.edit_now(McEdit::RemoveRows(vec![a2]), &now).unwrap();
    assert!(d.state_face("State 1", "P", 0, "asph").is_some());
    d.edit_now(McEdit::RemoveRows(vec![it.clone()]), &now)
        .unwrap();
    d.view.pinned.clear();
    assert!(d.state_face("State 2", "P", 0, "t").is_none());
    assert!(!items(&d.read(), false, &d.view.pinned).contains(&it));
}

/// 今の状態が上書きしている値は基本の値として読まない
#[test]
fn current_state_value_is_not_base() {
    // 今の状態 A が t を 5 に上書きし、今の系の t は 5（基本は 3 だが覚えていない）
    let mut d = Doc::new(vec![plate("P"), air("Pa", 10.0)], &["A", "B"]);
    d.edit(McEdit::Current(Some("A".into())));
    let now = |f: &Face| (f.field == "t").then(|| json!(5.0));
    let t = face("P", 0, "t");
    d.edit_now(
        McEdit::Set(t.clone(), Some("A".into()), Val::Num(5.0)),
        &now,
    )
    .unwrap();
    d.edit_now(McEdit::AddRow(t.clone()), &now).unwrap();
    // 基本が分からないので B には値を入れない
    assert_eq!(d.state_face("B", "P", 0, "t"), None);
    assert_eq!(t.val(&d, Some("B"), &now), Some(Val::Unknown));
    // 覚えた基本の値があればそれを入れる
    let Item::Face(f) = &t else { unreachable!() };
    d.view.base_cache.insert(f.clone(), json!(3.0));
    d.edit_now(McEdit::AddRow(t.clone()), &now).unwrap();
    assert_eq!(d.state_face("B", "P", 0, "t"), Some(json!(3.0)));
    // ロックした要素の面の値は変えない
    d.gv.set_lock("P", true, false);
    let k = face("P", 0, "k");
    assert!(!row_addable(&d.read(), &k));
    let r = d.edit_now(McEdit::Set(k, Some("B".into()), Val::Num(-1.0)), &now);
    assert!(
        r.is_err() || d.state_face("B", "P", 0, "k").is_none(),
        "{r:?}"
    );
    assert_eq!(d.state_face("B", "P", 0, "k"), None);
}

/// 絞りの面・テレセントリックの行
#[test]
fn stop_tele_rows() {
    let mut d = Doc::new(vec![plate("P"), air("Pa", 10.0)], &["A"]);
    let stop = Some(("P".to_string(), 1));
    d.set(&Item::Stop, Some("A"), Val::Stop(stop.clone()));
    assert!(Item::Stop.own_in(&d, "A"));
    assert_eq!(Item::Stop.val(&d, Some("A"), &none), Some(Val::Stop(stop)));
    assert!(items(&d.read(), false, &[]).contains(&Item::Stop));
    // 基本と同じ絞りにすると状態の値は外れる
    let base = d.read().stop(None);
    d.set(&Item::Stop, Some("A"), Val::Stop(base));
    assert!(!Item::Stop.own_in(&d, "A"));
    // テレセントリックは物体が有限の距離のときだけ書く
    d.set(&Item::Sys(SysQ::ObjDist), None, Val::Text("1000".into()));
    let tele = Item::Sys(SysQ::Telecentric);
    d.set(&tele, Some("A"), Val::Bool(true));
    assert!(d.read().sys_at(Some("A")).telecentric && !d.read().sys_at(None).telecentric);
}

/// 状態の温度・気圧は表の行になり、既定の値のまま省かれた値もピックアップで写せる
#[test]
fn environment_rows() {
    let mut d = Doc::new(vec![plate("P"), air("Pa", 10.0)], &["A", "B"]);
    let (t, p) = (Item::Sys(SysQ::Temperature), Item::Sys(SysQ::Pressure));
    let adjust = Item::Sys(SysQ::AdjustIndex);
    d.set(&t, Some("A"), Val::Num(60.0));
    assert_eq!(
        d.state("A").system["environment"],
        json!({"temperature_c": 60.0})
    );
    let rows = items(&d.read(), false, &[]);
    assert!(rows.contains(&t) && !rows.contains(&p) && !rows.contains(&adjust));
    assert!(t.own_in(&d, "A") && !p.own_in(&d, "A"));
    // 真空は 0、温度は絶対零度まで
    d.set(&p, Some("A"), Val::Num(0.0));
    d.set(&t, Some("A"), Val::Num(-300.0));
    let e = d.read().sys_at(Some("A")).environment;
    assert_eq!((e.temperature_c, e.pressure_atm), (60.0, 0.0));
    d.pick(&t, "B", picks::Src::conf("A"), 1.0, 5.0);
    d.pick(&adjust, "B", picks::Src::conf(""), 1.0, 0.0);
    let e = d.read().sys_at(Some("B")).environment;
    assert_eq!((e.temperature_c, e.adjust_index), (65.0, true));
    // 基本の既定の値（ファイルでは省く）から写しても、計算に使う系は画面の値と同じ
    d.pick(&t, "B", picks::Src::conf(""), 1.0, 5.0);
    d.pick(&p, "B", picks::Src::conf(""), 1.0, -0.5);
    let e = d.read().sys_at(Some("B")).environment;
    assert_eq!((e.temperature_c, e.pressure_atm), (25.0, 0.5));
    assert_eq!(d.p.with_state("B").unwrap().environment, e);
    assert_eq!(t.zmx_op(None).as_deref(), Some("TEMP"));
}

/// ピックアップ: 状態 B の値を A の値 × 倍率 ＋ オフセットに保ち、状態の名前を変える・消すと付いていく
#[test]
fn config_pickups() {
    let mut d = Doc::new(vec![plate("P"), air("Pa", 10.0)], &["A", "B"]);
    let air = Item::Air("P".into());
    d.pick(&air, "B", picks::Src::conf("A"), 2.0, 1.0);
    d.set(&air, Some("A"), Val::Num(3.0));
    assert_eq!(d.read().air("P", Some("B")), Some(7.0));
    // 面の値・システムの値も（基本から）
    let t = face("P", 0, "t");
    d.pick(&t, "A", picks::Src::conf(""), 1.0, 0.5);
    let now = |f: &Face| (f.field == "t").then(|| json!(3.0));
    let w = Item::Sys(SysQ::Wave(0));
    d.pick(&w, "B", picks::Src::conf("A"), 1.0, 0.0);
    d.set(&w, Some("A"), Val::Num(0.6));
    assert_eq!(t.val(&d, Some("A"), &now), Some(Val::Num(3.5)));
    assert_eq!(w.val(&d, Some("B"), &none), Some(Val::Num(0.6)));
    // ピックアップのある行は値が基本と同じでも出す
    assert!(items(&d.read(), false, &[]).contains(&w));
    // 行の名前と行は行き来できる
    for it in [&air, &t, &w, &Item::Stop, &Item::Place("P".into(), 3)] {
        let (loc, key) = picks::key_of(it);
        assert_eq!(picks::item_of(loc.as_deref(), &key).as_ref(), Some(it));
    }
    // 文書の形: 状態のピックアップは状態の picks に（空気の行は空気のブロックの t）
    let picks_of = |d: &Doc, n: &str| serde_json::to_value(&d.state(n).picks).unwrap();
    assert_eq!(
        picks_of(&d, "B"),
        json!([{"to": {"block": "Pa", "item": "t"}, "from": "A", "scale": 2.0, "offset": 1.0},
            {"to": {"system": "wavelengths/0/um"}, "from": "A"}])
    );
    assert_eq!(
        picks_of(&d, "A"),
        json!([{"to": {"block": "P", "surface": 0, "field": "t"}, "offset": 0.5}])
    );
    // 名前を変える・消す
    d.edit(McEdit::RenameState("A".into(), "C".into()));
    assert_eq!(d.read().pick(&air, "B").unwrap().from, "C");
    assert_eq!(d.read().pick(&t, "C").unwrap().from, "");
    d.edit(McEdit::RemoveState("C".into()));
    assert!(d.read().pick(&air, "B").is_none());
    assert!(d.p.states.iter().all(|s| s.picks.is_empty()));
}

/// 構成をピックアップで足す・基本の値で足す・入れ替える
#[test]
fn insert_and_move_configs() {
    let mut d = Doc::new(vec![plate("P"), air("Pa", 10.0)], &["A", "B"]);
    let air = Item::Air("P".into());
    d.set(&air, Some("A"), Val::Num(9.0));
    d.edit(McEdit::WithPicks("A".into(), vec![air.clone()]));
    let n = "A 2".to_string();
    assert_eq!(d.states(), ["A", n.as_str(), "B"]);
    assert_eq!(d.read().air("P", Some(&n)), Some(9.0));
    assert_eq!(d.read().pick(&air, &n).unwrap().from, "A");
    let m = next_config_name(&d.read());
    d.edit(McEdit::AddState {
        name: m.clone(),
        from: None,
        after: Some("A".into()),
    });
    assert_eq!(d.states()[1], m);
    d.edit(McEdit::MoveState("B".into(), -1));
    let before = d.states();
    d.edit(McEdit::MoveState("A".into(), -1));
    assert_eq!(d.states(), before, "the first column stays");
    assert_eq!(d.states().last(), Some(&n));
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

/// 書けないピックアップ（主波長の範囲の外）でも、状態に系の値の写しを作らず、表は元の値を読む
#[test]
fn unwritable_pickup_is_not_a_change() {
    let mut d = Doc::new(Vec::new(), &["A"]);
    let p = Item::Sys(SysQ::Primary);
    d.pick(&p, "A", picks::Src::conf(""), 0.0, 50.0);
    assert!(d.state("A").system.is_empty(), "{:?}", d.state("A").system);
    assert_eq!(
        d.read().sys_at(Some("A")).primary,
        d.read().sys_at(None).primary
    );
}

/// 表の部品で描く状態の表: セルの種類・打った文字の読み方・空にすると基本へ・ピックアップは書けない・行の入れ替え
#[test]
fn sheet_cells_and_set() {
    use lensbench_gui_base::sheet::{Kind, Sheet};
    let mut d = Doc::new(vec![plate("P"), air("Pa", 10.0)], &["A", "B"]);
    let cache = HashMap::new();
    let air = Item::Air("P".into());
    let tele = Item::Sys(SysQ::Telecentric);
    let ap = Item::Sys(SysQ::ApType);
    d.pick(&air, "B", picks::Src::conf("A"), 2.0, 0.0);
    let rows: Vec<Row> = [&air, &tele, &ap]
        .into_iter()
        .cloned()
        .map(Row::It)
        .collect();
    let cols = vec![None, Some("A".into()), Some("B".into())];
    macro_rules! mk {
        ($c:expr) => {
            McSheet {
                src: Source {
                    read: $c,
                    now: &none,
                    stops: &[],
                    surf_no: &|_, _, _| None,
                    sign: &|_| 1.0,
                    refused: &|_| None,
                    row_now: &|_| Default::default(),
                    ranges: &[],
                    sel: &Pick::None,
                },
                rows: rows.clone(),
                cols: cols.clone(),
                cache: &cache,
                parts: &|_| Vec::new(),
                acts: Default::default(),
                aim: None,
            }
        };
    }
    // 書いた値（Set・Clear）を文書に当てる（表を描いた後に当てる側がすることの代わり）
    let flush = |d: &mut Doc, acts: Vec<Act>| {
        for a in acts {
            match a {
                Act::Set(r, st, v) => {
                    let Row::It(it) = &rows[r] else {
                        continue;
                    };
                    d.edit(McEdit::Set(it.clone(), st, v));
                }
                Act::Clear(r, n) => {
                    let Row::It(it) = &rows[r] else {
                        continue;
                    };
                    d.edit(McEdit::Clear(it.clone(), n));
                }
                _ => {}
            }
        }
    };
    let r = d.read();
    let sh = mk!(&r);
    assert_eq!(sh.cols(), 4);
    // 文書で選んでいる要素の行だけが目立つ
    assert!(!sh.lit(0) && !sh.lit(1));
    let el = Pick::Element("P".into());
    let sh = McSheet {
        src: Source { sel: &el, ..sh.src },
        ..sh
    };
    assert!(sh.lit(0) && !sh.lit(1));
    assert!(sh.cell(0, 0).ro.is_some());
    assert!(matches!(sh.cell(0, 2).kind, Kind::Num { .. }));
    assert_eq!(sh.cell(1, 2).kind, Kind::Bool);
    assert!(matches!(sh.cell(2, 2).kind, Kind::List { .. }));
    let mut sh = mk!(&r);
    sh.set(0, 2, "4").unwrap();
    let a = sh.acts.take();
    flush(&mut d, a);
    let r = d.read();
    let mut sh = mk!(&r);
    assert!(sh.cell(0, 2).mark);
    assert!(sh.set(0, 2, "x").is_err());
    assert!(sh.set(2, 2, "nope").is_err());
    sh.set(2, 2, "fnum").unwrap();
    let a = sh.acts.take();
    flush(&mut d, a);
    let r = d.read();
    let mut sh = mk!(&r);
    // 受け付けない値は理由を返す（黙って捨てない）
    assert!(sh.set(1, 2, "maybe").is_err());
    sh.set(1, 2, "0").unwrap();
    let a = sh.acts.take();
    flush(&mut d, a);
    let r = d.read();
    let mut sh = mk!(&r);
    // inf は読めるが、無限大は面の曲率半径だけ（空気の厚みは誤り）
    assert!(sh.set(0, 2, "inf").is_err());
    sh.set(0, 2, "-1").unwrap();
    // ピックアップのセルは書けない
    assert!(sh.cell(0, 3).ro.is_some());
    // 空にすると基本の値
    sh.set(0, 2, "").unwrap();
    let a = sh.acts.take();
    flush(&mut d, a);
    let r = d.read();
    let mut sh = mk!(&r);
    assert!(!sh.cell(0, 2).mark);
    assert!(sh.swap(0));
    assert!(matches!(sh.acts.borrow()[0], Act::Swap(0)));
    assert_eq!(d.read().sys_at(Some("A")).aperture.kind, ApertureKind::FNum);
}

/// 構成の列だけを見出しのドラッグで動かせ、最後の空の行に書いた名前の行を足す（表にある行・知らない名前は足さない）
#[test]
fn sheet_move_cols_and_add_rows() {
    use lensbench_gui_base::sheet::Sheet;
    let d = Doc::new(Vec::new(), &["A", "B"]);
    let r = d.read();
    let cache = HashMap::new();
    let tele = Item::Sys(SysQ::Telecentric);
    let mut sh = McSheet {
        src: Source {
            read: &r,
            now: &none,
            stops: &[],
            surf_no: &|_, _, _| None,
            sign: &|_| 1.0,
            refused: &|_| None,
            row_now: &|_| Default::default(),
            ranges: &[],
            sel: &Pick::None,
        },
        rows: vec![Row::It(tele.clone())],
        cols: vec![None, Some("A".into()), Some("B".into())],
        cache: &cache,
        parts: &|_| Vec::new(),
        acts: Default::default(),
        aim: None,
    };
    assert!(!sh.can_move_col(0) && !sh.can_move_col(1));
    assert!(sh.can_move_col(2) && sh.can_move_col(3));
    assert!(!sh.move_col(1, 2));
    assert!(sh.move_col(3, 2));
    assert!(matches!(
        &sh.acts.borrow()[0],
        Act::Head(HeadAct::Move(n, -1)) if n == "B"
    ));
    let items = sh.addable();
    assert!(items.iter().all(|(_, it)| it.as_ref() != Some(&tele)));
    let stop = Item::Stop.label(sh.src.read);
    sh.add_row(&stop).unwrap();
    assert!(sh.add_row(&tele.label(sh.src.read)).is_err());
    assert!(sh.add_row("nope").is_err());
    sh.add_row(tr("Comment row")).unwrap();
    let mut labels: Vec<&String> = items.iter().map(|(l, _)| l).collect();
    labels.sort();
    labels.dedup();
    assert_eq!(labels.len(), items.len());
    let acts = sh.acts.borrow();
    assert!(matches!(&acts[1], Act::Add(Some(Item::Stop))));
    assert!(matches!(&acts[2], Act::Add(None)));
}

/// 別の行からのピックアップ（OpticStudio の構成のピックアップの行）: 同じ構成の同じ要素の行・組合せの行（系の値）を元にでき、
/// 面の番号を付け替えると元の面の行も付いていく。ほかの要素の行は元にできない
#[test]
fn pickups_from_another_row() {
    let mut d = Doc::new(
        vec![plate("P"), air("Pa", 10.0), plate("Q"), air("Qa", 10.0)],
        &["A", "B"],
    );
    let now = |f: &Face| (f.field == "t").then(|| json!(3.0));
    let (t0, air) = (face("P", 0, "t"), Item::Air("P".into()));
    let w = Item::Sys(SysQ::Wave(0));
    let r = d.read();
    assert_eq!(picks::row_key(&r, &t0, &air).as_deref(), Some("air"));
    assert_eq!(picks::row_key(&r, &t0, &w).as_deref(), Some("sys:wave:0"));
    assert_eq!(picks::row_key(&r, &t0, &t0).as_deref(), Some(""));
    assert_eq!(picks::row_key(&r, &t0, &Item::Air("Q".into())), None);
    // 構成 A の厚さ = 構成 A の後の空気 × 0.5
    d.set(&air, Some("A"), Val::Num(4.0));
    let src = |from: &str, row: &str| picks::Src {
        from: from.into(),
        row: row.into(),
    };
    d.pick(&t0, "A", src("A", "air"), 0.5, 0.0);
    // 構成 B の後の空気 = 構成 B の波長 1 × 10
    let um = d.read().sys_at(Some("B")).waves[0].um;
    d.pick(&air, "B", src("B", "sys:wave:0"), 10.0, 0.0);
    assert_eq!(t0.val(&d, Some("A"), &now), Some(Val::Num(2.0)));
    assert_eq!(d.read().air("P", Some("B")), Some(um * 10.0));
    // 文書の形: 元の行は src
    let b = serde_json::to_value(&d.state("B").picks).unwrap();
    assert_eq!(
        b,
        json!([{"to": {"block": "Pa", "item": "t"}, "from": "B",
            "src": {"system": "wavelengths/0/um"}, "scale": 10.0}])
    );
    // 面の番号の付け替え: 先も元も付いていき、元の面が無くなればピックアップを外す
    let k1 = face("P", 1, "k");
    d.pick(&k1, "B", src("A", "face:0:t"), 1.0, 0.0);
    let renumber = |d: &mut Doc, at: usize, remove: bool| {
        let op = lensbench_project::doc_ops::DocOp::RenumberSurfaces {
            block: "P".into(),
            at,
            remove,
            coordbrk: false,
        };
        d.put(&[op], None).unwrap();
    };
    renumber(&mut d, 0, false);
    let m = d.read().pick(&face("P", 2, "k"), "B").unwrap();
    assert_eq!(m.row, "face:1:t");
    assert!(d.read().pick(&face("P", 1, "t"), "A").is_some());
    renumber(&mut d, 1, true);
    assert!(d.read().pick(&face("P", 2, "k"), "B").is_none());
    let left: Vec<_> =
        d.p.states
            .iter()
            .flat_map(|s| s.picks.iter())
            .filter(|p| p.to.block() == Some("P"))
            .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// 行の全体を消す: 残る行がピックアップの元にしている行は、理由を出して残す（元が消えると、その行の値が黙って変わる）。
/// 両方の行を選んでいれば消す。「ほかの設定」だけの行も残す
#[test]
fn deleting_rows_keeps_pickup_sources() {
    use lensbench_gui_base::sheet::Sheet;
    let mut d = Doc::new(vec![plate("P"), air("Pa", 10.0)], &["A", "B"]);
    let (t, gap) = (face("P", 0, "t"), Item::Air("P".into()));
    d.set(&gap, Some("A"), Val::Num(4.0));
    let src = picks::Src {
        from: "A".into(),
        row: "air".into(),
    };
    d.pick(&t, "A", src, 0.5, 0.0);
    let cache = HashMap::new();
    let r = d.read();
    let remove = |rows: std::ops::RangeInclusive<usize>| {
        let mut sh = McSheet {
            src: Source {
                read: &r,
                now: &none,
                stops: &[],
                surf_no: &|_, _, _| None,
                sign: &|_| 1.0,
                refused: &|_| None,
                row_now: &|_| Default::default(),
                ranges: &[],
                sel: &Pick::None,
            },
            rows: vec![Row::It(gap.clone()), Row::It(t.clone()), Row::More],
            cols: vec![None, Some("A".into()), Some("B".into())],
            cache: &cache,
            parts: &|_| Vec::new(),
            acts: Default::default(),
            aim: None,
        };
        let got = sh.remove(rows);
        assert_eq!(got.is_ok(), !sh.acts.borrow().is_empty());
        got
    };
    let why = remove(0..=0).unwrap_err();
    assert!(why.contains("picks it up"), "{why}");
    assert!(remove(2..=2).is_err());
    remove(1..=1).unwrap();
    remove(0..=1).unwrap();
}

/// 行・「+ 行」の欄の要素の名前はプロジェクトの id を頭に付けて見分けられる
#[test]
fn element_names_have_ids() {
    let d = Doc::new(
        vec![lens("L1"), air("a1", 5.0), lens("L2"), air("a2", 5.0)],
        &[],
    );
    let r = d.read();
    let (a, b) = (el_name(&r, "L1"), el_name(&r, "L2"));
    assert_ne!(a, b);
    assert!(a.starts_with("L1") && b.starts_with("L2"), "{a} {b}");
}

/// 輪になるピックアップ（構成 A の厚さ ← A の空気 × 2、A の空気 ← A の厚さ × 2 など）は元に選べない。文書に直に
/// 書いた輪（空気の項目が面の欄を元にする）は、状態を当てるときに断る（当てるたびに値が増えない）
#[test]
fn looped_pickups_are_not_applied() {
    let mut d = Doc::new(vec![plate("P"), air("Pa", 10.0)], &["A", "B"]);
    let t0 = face("P", 0, "t");
    let air = Item::Air("P".into());
    d.set(&air, Some("A"), Val::Num(4.0));
    let src = |row: &str| picks::Src {
        from: "A".into(),
        row: row.into(),
    };
    d.pick(&t0, "A", src("air"), 2.0, 0.0);
    // 自分自身・逆向きは輪
    let r = d.read();
    assert!(picks::would_loop(&r, &t0, "A", &t0, "A"));
    assert!(picks::would_loop(&r, &air, "A", &t0, "A"));
    assert!(!picks::would_loop(&r, &air, "B", &t0, "A"));
    assert!(!picks::would_loop(&r, &air, "A", &t0, ""));
    // 文書に直に書いた輪は断る
    let mut p = d.p.clone();
    let a = p.states.iter_mut().find(|s| s.name == "A").unwrap();
    a.picks.push(
        serde_json::from_value(json!({"to": {"block": "Pa", "item": "t"}, "from": "A",
            "src": {"block": "P", "surface": 0, "field": "t"}, "scale": 2.0}))
        .unwrap(),
    );
    d.p = p;
    assert!(d.p.with_state("A").is_err());
}

/// コメント行（MCOM）: 構成ごとに文を持ち、基本と同じ文は状態の値にしない。構成の名前を変える・写す・消すと付いていき、
/// 行を消すと後ろのコメント行の番号を詰める。コメント行はピックアップを持たない
#[test]
fn comment_rows() {
    let mut d = Doc::new(Vec::new(), &["A", "B"]);
    d.edit(McEdit::AddComment);
    d.edit(McEdit::AddComment);
    let (a, b) = (Item::Comment(0), Item::Comment(1));
    let rows = items(&d.read(), false, &[]);
    assert!(rows.contains(&a) && rows.contains(&b));
    d.set(&b, None, Val::Text("note".into()));
    d.set(&b, Some("A"), Val::Text("wide".into()));
    d.set(&b, Some("B"), Val::Text("note".into()));
    assert_eq!(b.val(&d, Some("A"), &none), Some(Val::Text("wide".into())));
    assert_eq!(b.val(&d, Some("B"), &none), Some(Val::Text("note".into())));
    assert!(b.own_in(&d, "A") && !b.own_in(&d, "B"));
    d.edit(McEdit::RenameState("A".into(), "W".into()));
    assert_eq!(d.gv.mc_comments[1].values["W"], "wide");
    d.edit(McEdit::AddState {
        name: "W2".into(),
        from: Some("W".into()),
        after: None,
    });
    assert_eq!(d.gv.mc_comments[1].values["W2"], "wide");
    d.edit(McEdit::RemoveState("W2".into()));
    assert!(!d.gv.mc_comments[1].values.contains_key("W2"));
    // コメント行・絞りの面の行はピックアップを持たず、元にもならない（プロジェクトの値の住所で書けない）
    let r = d.read();
    assert!(!picks::pickable(&r, &a) && !picks::pickable(&r, &Item::Stop));
    assert_eq!(picks::row_key(&r, &a, &a), None);
    assert_eq!(
        picks::row_key(&r, &Item::Air("P1".into()), &Item::Stop),
        None
    );
    // 行を消すと詰まる
    d.edit(McEdit::RemoveComments(vec![0]));
    assert_eq!(d.gv.mc_comments.len(), 1);
    assert_eq!(d.gv.mc_comments[0].values["W"], "wide");
    let (loc, key) = picks::key_of(&Item::Comment(0));
    assert_eq!(picks::item_of(loc.as_deref(), &key), Some(Item::Comment(0)));
}

/// コメント行 c0・c1・c2 を足した文書
fn three_comments() -> Doc {
    let mut d = Doc::new(Vec::new(), &["A"]);
    for (k, t) in ["c0", "c1", "c2"].into_iter().enumerate() {
        d.edit(McEdit::AddComment);
        d.set(&Item::Comment(k), None, Val::Text(t.into()));
    }
    d
}

/// コメント行を 2 行まとめて消すと、選んだ 2 行が消える（番号が詰まっても別の行を消さない）
#[test]
fn remove_several_comment_rows() {
    let mut d = three_comments();
    // 表の 0・1 行目を消す（窓が作る編集）
    d.edit(McEdit::RemoveComments(vec![0, 1]));
    assert_eq!(d.gv.mc_comments.len(), 1);
    assert_eq!(
        Item::Comment(0).val(&d, None, &none),
        Some(Val::Text("c2".into()))
    );
}

/// 入れ替えた行の並びは見え方に残り、コメント行を消すと後ろの番号が詰まる
#[test]
fn row_order_is_kept_in_the_view() {
    let mut d = three_comments();
    let rows: Vec<Item> = vec![Item::Comment(2), Item::Comment(0), Item::Comment(1)];
    d.edit(McEdit::Order(rows.clone()));
    let mut r: Vec<Item> = (0..3).map(Item::Comment).collect();
    picks::sort_rows(&d.read().order(), &mut r);
    assert_eq!(r, rows);
    d.edit(McEdit::RemoveComments(vec![0]));
    let mut r: Vec<Item> = (0..2).map(Item::Comment).collect();
    picks::sort_rows(&d.read().order(), &mut r);
    assert_eq!(r, [Item::Comment(1), Item::Comment(0)]);
}

/// 状態は変えた系の値だけを持ち、あとから基本のほかの値を変えると状態にも届く
#[test]
fn state_keeps_only_changed_system_values() {
    let mut d = Doc::new(Vec::new(), &["A"]);
    let w1 = Item::Sys(SysQ::Wave(0));
    d.set(&w1, Some("A"), Val::Num(0.7));
    // 基本の開口の値と 2 番目の波長を変える
    d.set(&Item::Sys(SysQ::ApValue), None, Val::Num(3.0));
    d.set(&Item::Sys(SysQ::Wave(1)), None, Val::Num(0.6));
    let s = d.read().sys_at(Some("A"));
    assert_eq!(
        (s.waves[0].um, s.waves[1].um, s.aperture.value),
        (0.7, 0.6, 3.0)
    );
    // 状態で変えた値として出るのは波長 1 だけ
    let own: Vec<Item> = items(&d.read(), false, &[])
        .into_iter()
        .filter(|i| matches!(i, Item::Sys(_)) && i.own_in(&d, "A"))
        .collect();
    assert_eq!(own, std::slice::from_ref(&w1));
}

/// 無限大を受けるのは面の曲率半径だけ（厚み・円錐係数などは誤り）
#[test]
fn infinite_only_for_radius() {
    let inf = Val::Num(f64::INFINITY);
    assert!(check(&face("P1", 0, "r"), &inf, "r").is_ok());
    assert!(check(&face("P1", 0, "r"), &Val::Num(f64::NEG_INFINITY), "r").is_ok());
    for f in ["t", "k", "semi"] {
        assert!(check(&face("P1", 0, f), &inf, f).is_err(), "{f}");
    }
}

/// 要素の行の並びは見え方が持ち、面を足す・消すと面の番号に付いていく
#[test]
fn row_order_follows_face_numbers() {
    let mut d = Doc::new(vec![lens("L1"), air("a1", 5.0)], &["A"]);
    let f = |surf| face("L1", surf, "r");
    d.edit(McEdit::Order(vec![f(1), Item::Stop, f(0)]));
    let renumber = |d: &mut Doc, at: usize, remove: bool| {
        let op = lensbench_project::doc_ops::DocOp::RenumberSurfaces {
            block: "L1".into(),
            at,
            remove,
            coordbrk: false,
        };
        d.put(&[op], None).unwrap();
    };
    renumber(&mut d, 0, false);
    let mut r = vec![Item::Stop, f(1), f(2)];
    picks::sort_rows(&d.read().order(), &mut r);
    assert_eq!(r, [f(2), Item::Stop, f(1)]);
    // 消した面の行は並びから外れる
    renumber(&mut d, 2, true);
    let faces = d
        .read()
        .order()
        .into_iter()
        .filter(|(id, _)| id.as_deref() == Some("L1"))
        .count();
    assert_eq!(faces, 1, "{:?}", d.read().order());
}

/// 入れ替えた並びのコメント行をまとめて消しても、選んだ行が消える（番号の大きい順に消す）
#[test]
fn remove_reordered_comment_rows() {
    let mut d = three_comments();
    let rows = vec![Item::Comment(1), Item::Comment(0), Item::Comment(2)];
    d.edit(McEdit::Order(rows));
    // 表の 0・1 行目（コメント行 1・0）を消す（窓が作る編集。番号の大きい順に消す）
    d.edit(McEdit::RemoveComments(vec![1, 0]));
    assert_eq!(d.gv.mc_comments.len(), 1);
    assert_eq!(
        Item::Comment(0).val(&d, None, &none),
        Some(Val::Text("c2".into()))
    );
}

/// 行の OpticStudio の演算子: 系の値は番号つき、面は系の通しの面番号、座標ブレークは PRAM 1〜5、対応の無い行・面番号の
/// 分からない面は無し。最後の空の行は演算子名でも絞り込め、演算子と番号を打って足せる
#[test]
fn zmx_ops_filter_and_add() {
    use lensbench_gui_base::sheet::Sheet;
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
    let row_now = |it: &Item| RowNow {
        surf: match it {
            Item::Face(f) => surf_no(&f.id, f.surf, f.field.starts_with(CB_FIELD)),
            Item::Air(id) => surf_no(id, 1, false),
            _ => None,
        },
        ..RowNow::default()
    };
    let op = |it: &Item| it.zmx_op(row_now(it).surf);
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
    let d = Doc::new(Vec::new(), &["A", "B"]);
    let r = d.read();
    let cache = HashMap::new();
    let mut sh = McSheet {
        src: Source {
            read: &r,
            now: &none,
            stops: &[],
            surf_no: &surf_no,
            sign: &|_| 1.0,
            refused: &|_| None,
            row_now: &row_now,
            ranges: &[],
            sel: &Pick::None,
        },
        rows: Vec::new(),
        cols: vec![None, Some("A".into()), Some("B".into())],
        cache: &cache,
        parts: &|_| Vec::new(),
        acts: Default::default(),
        aim: None,
    };
    let Some(lensbench_gui_base::sheet::Cell {
        kind: lensbench_gui_base::sheet::Kind::List { items, .. },
        ..
    }) = sh.new_row(true)
    else {
        panic!("候補の一覧");
    };
    let wave1 = Item::Sys(SysQ::Wave(0)).label(sh.src.read);
    assert!(items.iter().any(|(l, d)| *l == wave1 && d == "WAVE 1"));
    let f = lensbench_gui_base::choices::filter_items(&items, "wave");
    assert_eq!(f.first().map(|x| x.1.as_str()), Some("WAVE 1"), "{f:?}");
    let f = lensbench_gui_base::choices::filter_items(&items, "APER");
    assert_eq!(f.first().map(|x| x.1.as_str()), Some("APER"), "{f:?}");
    sh.add_row("wave 1").unwrap();
    sh.add_row("STPS").unwrap();
    assert!(sh.add_row("THIC 99").is_err());
    let acts = sh.acts.borrow();
    assert!(matches!(&acts[0], Act::Add(Some(Item::Sys(SysQ::Wave(0))))));
    assert!(matches!(&acts[1], Act::Add(Some(Item::Stop))));
}

/// 要素を置いた表: 最後の面の厚さ THIC j は要素の後の空気の行だけ（面の行は足せない）。途中の面の厚さはその面の行
#[test]
fn zmx_op_thic_of_last_surface_adds_air() {
    use lensbench_gui_base::sheet::Sheet;
    let d = Doc::new(vec![plane("S"), air("Sa", 0.0)], &["A"]);
    let r = d.read();
    // 要素の面 0・1 は系の面 1・2
    let now = |f: &Face| (f.surf < 2 && !f.field.starts_with(CB_FIELD)).then(|| json!(1.0));
    let surf_no = |id: &str, i: usize, cb: bool| -> Option<usize> {
        (id == "S" && !cb && i < 2).then_some(i + 1)
    };
    let row_now = |it: &Item| RowNow {
        surf: match it {
            Item::Face(f) => surf_no(&f.id, f.surf, f.field.starts_with(CB_FIELD)),
            Item::Air(id) => surf_no(id, 1, false),
            _ => None,
        },
        ..RowNow::default()
    };
    let cache = HashMap::new();
    let mut sh = McSheet {
        src: Source {
            read: &r,
            now: &now,
            stops: &[],
            surf_no: &surf_no,
            sign: &|_| 1.0,
            refused: &|_| None,
            row_now: &row_now,
            ranges: &[],
            sel: &Pick::None,
        },
        rows: Vec::new(),
        cols: vec![None, Some("A".into())],
        cache: &cache,
        parts: &|_| Vec::new(),
        acts: Default::default(),
        aim: None,
    };
    let ops = sh.addable_ops();
    let thic2: Vec<_> = ops.iter().filter(|(_, op, _)| op == "THIC 2").collect();
    assert!(
        matches!(&thic2[..], [(_, _, Some(Item::Air(x)))] if x == "S"),
        "{ops:?}"
    );
    sh.add_row("THIC 2").unwrap();
    sh.add_row("thic 1").unwrap();
    let acts = sh.acts.borrow();
    assert!(
        matches!(&acts[0], Act::Add(Some(Item::Air(x))) if x == "S"),
        "{acts:?}"
    );
    assert!(
        matches!(&acts[1], Act::Add(Some(Item::Face(f))) if f.surf == 0 && f.field == "t"),
        "{acts:?}"
    );
}

/// 群の移動と視野の重みのピックアップもプロジェクトの状態のピックアップに書け（群のブロックの `shift`・系の
/// `fields/weights/i`）、プロジェクトで状態を当てても同じ値になる。表は行のピックアップとして読む
#[test]
fn group_shift_and_field_weight_picks_go_to_states() {
    let g = json!({"type": "group", "id": "G1", "name": "G1",
        "blocks": [plate("P2"), air("a2", 5.0), plate("P3")]});
    let mut d = Doc::new(
        vec![plate("P1"), air("a1", 5.0), g, air("a3", 5.0)],
        &["A", "B"],
    );
    let gi = d
        .read()
        .groups()
        .iter()
        .position(|g| g == "G1")
        .expect("G1");
    let (sh, fw) = (Item::Shift(gi), Item::Sys(SysQ::FieldW(0)));
    d.set(&sh, Some("A"), Val::Num(2.0));
    d.set(&fw, Some("A"), Val::Num(4.0));
    d.pick(&sh, "B", picks::Src::conf("A"), 1.0, 0.5);
    d.pick(&fw, "B", picks::Src::conf("A"), 0.5, 0.0);
    assert_eq!(sh.val(&d, Some("B"), &none), Some(Val::Num(2.5)));
    assert_eq!(fw.val(&d, Some("B"), &none), Some(Val::Num(2.0)));
    let mut got: Vec<String> = d
        .state("B")
        .picks
        .iter()
        .map(|p| serde_json::to_value(p).unwrap().to_string())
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
    let mut bare = d.p.clone();
    let b = bare.states.iter_mut().find(|s| s.name == "B").unwrap();
    b.set.clear();
    b.system.clear();
    let q = serde_json::to_value(bare.with_state("B").unwrap()).unwrap();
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
    // 表は行のピックアップとして読む
    let r = d.read();
    assert!(r.pick(&sh, "B").is_some() && r.pick(&fw, "B").is_some());
}

/// 動かす量の範囲（ranges）の外の値のセルに注意を出す: 見本 P6 の群 front の移動を −0.3〜0.5、物体距離を 1000 以上に
/// すると、状態 near の 2 つ（−0.4・500）だけが外。範囲を書いていない行・範囲の中の値には出さない
#[test]
fn out_of_range_cells_warn() {
    use lensbench_gui_base::sheet::Sheet;
    use lensbench_project::ranges::Range;
    let root = super::expect::root().join("examples/projects");
    let v: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("P6_states_focus_group.json")).unwrap(),
    )
    .unwrap();
    let d = Doc::open(&v, &[]);
    let r = d.read();
    let ranges = vec![
        Range {
            value: "front.shift".into(),
            min: Some(-0.3),
            max: Some(0.5),
            stage: None,
            center: None,
        },
        Range {
            value: "object_distance".into(),
            min: Some(1000.0),
            max: None,
            stage: None,
            center: None,
        },
    ];
    let g = r.groups().iter().position(|g| g == "front").expect("front");
    let rows = [
        Item::Shift(g),
        Item::Sys(SysQ::ObjDist),
        Item::Sys(SysQ::Telecentric),
    ];
    let cols: Vec<Option<String>> = std::iter::once(None)
        .chain(r.states().into_iter().map(Some))
        .collect();
    let col = |n: &str| 1 + cols.iter().position(|x| x.as_deref() == Some(n)).unwrap();
    let (near, far) = (col("near"), col("far"));
    let cache = HashMap::new();
    let sh = McSheet {
        src: Source {
            read: &r,
            now: &none,
            stops: &[],
            surf_no: &|_, _, _| None,
            sign: &|_| 1.0,
            refused: &|_| None,
            row_now: &|_| Default::default(),
            ranges: &ranges,
            sel: &Pick::None,
        },
        rows: rows.iter().cloned().map(Row::It).collect(),
        cols: cols.clone(),
        cache: &cache,
        parts: &|_| Vec::new(),
        acts: Default::default(),
        aim: None,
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
    let z = json!({"type": "import", "id": "Z",
        "source": {"file": {"path": "../../tests/refs/A0/system.zmx"}},
        "groups": [{"id": "G1", "from": 2, "to": 3, "shift": 1.5}]});
    let mut d = Doc::new(vec![z, air("Za", 5.0)], &["A"]);
    let it = Item::ZShift("Z".into(), 0);
    d.set(&it, None, Val::Num(2.5));
    assert_eq!(d.read().zshift("Z", 0, None), Some(2.5));
    assert_eq!(it.val(&d, None, &none), Some(Val::Num(2.5)));
    // 状態の列はその状態の値で、基本は変えない
    d.set(&it, Some("A"), Val::Num(4.0));
    assert_eq!(d.read().zshift("Z", 0, None), Some(2.5));
    assert_eq!(it.val(&d, Some("A"), &none), Some(Val::Num(4.0)));
}

/// 表の行は要素をブロックの id で指す: 前に要素を足しても、足した行・値は同じ要素のまま
#[test]
fn rows_follow_the_element_by_id() {
    let mut d = Doc::new(
        vec![plate("P1"), air("a1", 5.0), plate("P2"), air("a2", 5.0)],
        &["A"],
    );
    let air = Item::Air("P2".into());
    d.set(&air, Some("A"), Val::Num(7.0));
    let pinned = [Item::On("P2".into())];
    // 先頭に 1 面の面の並びを足す
    let op = lensbench_project::doc_ops::DocOp::InsertBlock {
        block: Box::new(serde_json::from_value(plane("S")).unwrap()),
        after: None,
        before: Some("P1".into()),
        into: None,
    };
    d.put(&[op], None).unwrap();
    assert_eq!(d.read().elems()[0].id, "S", "{:?}", d.read().elems());
    assert_eq!(air.val(&d, Some("A"), &none), Some(Val::Num(7.0)));
    assert!(air.own_in(&d, "A"));
    let rows = items(&d.read(), false, &pinned);
    assert!(rows.contains(&air) && rows.contains(&pinned[0]), "{rows:?}");
    assert!(air.label(&d.read()).starts_with("P2"));
}

/// マルチコンフィグの表まるごとを見出しつきで写して貼り戻すと何も変えない（数は全桁で写す）。表計算で直した値と
/// 読めない値は、行の名前と構成の名前で合わせて、書く前に分ける
#[test]
fn sheet_copy_paste_back_keeps_doc() {
    use lensbench_gui_base::sheet::{copy_all, paste_plan};
    let mut d = Doc::new(vec![plate("P"), air("Pa", 10.0)], &["A", "B"]);
    let third = 1.0 / 3.0;
    d.set(&Item::Air("P".into()), Some("A"), Val::Num(third));
    let r = d.read();
    let cache = HashMap::new();
    let air = Item::Air("P".into());
    let sh = McSheet {
        src: Source {
            read: &r,
            now: &none,
            stops: &[],
            surf_no: &|_, _, _| None,
            sign: &|_| 1.0,
            refused: &|_| None,
            row_now: &|_| Default::default(),
            ranges: &[],
            sel: &Pick::None,
        },
        rows: vec![Row::It(air.clone()), Row::It(Item::Sys(SysQ::Telecentric))],
        cols: vec![None, Some("A".into()), Some("B".into())],
        cache: &cache,
        parts: &|_| Vec::new(),
        acts: Default::default(),
        aim: None,
    };
    let t = copy_all(&sh);
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines[0], format!("{}\t{}\tA\tB", tr("Value"), tr("Base")));
    assert!(lines[1].contains(&format!("\t{third}\t")), "{t}");
    let p = paste_plan(&sh, &t, (0, 0), None);
    assert!(p.by_name);
    assert_eq!((p.writes.len(), p.problems.len()), (0, 0), "{p:?}");
    // 構成 B の列と空気の行だけを、並びを変えて貼る
    let label = air.label(sh.src.read);
    let p = paste_plan(
        &sh,
        &format!("B\t{}\n12.5\t{label}\n", tr("Value")),
        (0, 0),
        None,
    );
    assert_eq!(p.writes, vec![(0, 3, "12.5".to_string())], "{p:?}");
    let p = paste_plan(
        &sh,
        &format!("{}\tB\n{label}\tabc\n", tr("Value")),
        (0, 0),
        None,
    );
    assert!(p.writes.is_empty());
    assert_eq!(p.problems.len(), 1, "{p:?}");
    assert_eq!(p.problems[0].col, "B");
}

/// 窓の様子から作った表と操作（egui 無し）: 「+ 行」の段・足した行を今のセルにして見せる・見出しとセルの右クリックの
/// 項目・貯めた操作が編集になる
#[test]
fn view_makes_the_sheet_and_turns_its_acts_into_edits() {
    let mut d = Doc::new(vec![plate("P"), air("Pa", 10.0)], &["A", "B"]);
    d.set(&Item::Air("P".into()), Some("A"), Val::Num(7.0));
    let now = |f: &Face| (f.surf < 2 && f.field == "r").then(|| json!(50.0));
    let r = d.read();
    // 「+ 行」: 面は今の系から読めた分、表にある行は shown_rows に
    let (id, _, rows) = add::elem_rows(&r, &|_| None).remove(0);
    let air = Item::Air("P".into());
    let on = Item::On("P".into());
    assert_eq!(id, "P");
    assert!([&on, &air].iter().all(|x| rows.iter().any(|y| y.0 == **x)));
    assert_eq!(
        add::faces(&r, "P", &now, &|_| 1.0),
        ["Surface 1  (r 50)", "Surface 2  (r 50)"]
    );
    assert_eq!(add::cb_count(&r, "P", &now), 0);
    assert_eq!(add::shown_rows(&r, &d.view), std::slice::from_ref(&air));
    d.view.add_row(&r, on.clone());
    d.view.add_row(
        &r,
        Item::Face(
            add::face_rows_of("Q", 0, &|_, _, _| None, &|_| None)[0]
                .0
                .clone(),
        ),
    );
    assert_eq!(d.view.pending, [McEdit::AddRow(on.clone())]);
    assert_eq!(d.view.pinned, std::slice::from_ref(&on));
    assert_eq!(row_mark(&r, &d.view.pinned, &on).map(|m| m.1), Some(true));
    assert_eq!(row_mark(&r, &[], &on).map(|m| m.1), Some(false));
    assert!(row_mark(&r, &[], &Item::On("Q".into())).is_none());
    d.view.pending.clear();
    let src = Source {
        read: &r,
        now: &now,
        stops: &[],
        surf_no: &|_, _, _| None,
        sign: &|_| 1.0,
        refused: &|_| None,
        row_now: &|_| Default::default(),
        ranges: &[],
        sel: &Pick::None,
    };
    d.view.show = Some(on.clone());
    let mut view = std::mem::take(&mut d.view);
    let sh = view.sheet(src, &|_| Vec::new());
    let at = |it: &Item| sh.rows.iter().position(|x| *x == Row::It(it.clone()));
    let (ka, ko) = (at(&air).unwrap(), at(&on).unwrap());
    assert_eq!(sh.aim(), Some((ko, 1)), "今の状態が無ければ基本の列");
    assert!(sh.cell_menu(ka, 1).is_none(), "基本の列に項目は無い");
    let m = sh.cell_menu(ka, 2).unwrap();
    assert!(m.can_clear && m.pickable && m.pick.is_none());
    let from: Vec<_> = m.sources("").into_iter().map(|x| x.0).collect();
    assert_eq!(from, [None, Some("B")], "自分自身は元にできない");
    m.clear();
    m.pick_from("", Some("B"));
    sh.make_current(3);
    sh.head(HeadAct::Copy("A".into()));
    let done = sh.done();
    assert_eq!(done.pick(ka, &r), Some(Pick::Element("P".into())));
    view.apply(&r, done);
    let src = picks::Src::conf("B");
    assert_eq!(
        view.pending,
        [
            McEdit::Clear(air.clone(), "A".into()),
            McEdit::Pick(air, "A".into(), Some((src, 1.0, 0.0))),
            McEdit::Current(Some("B".into())),
            McEdit::AddState {
                name: free_state_name(&r, "A"),
                from: Some("A".into()),
                after: Some("A".into())
            },
        ]
    );
    // 行の鍵は JSON で行き来できる（足した行を文書の外に持つ画面のため）
    for it in [on, Item::Sys(SysQ::Wave(1)), face("P", 0, "r")] {
        let v = serde_json::to_value(&it).unwrap();
        assert_eq!(serde_json::from_value::<Item>(v).unwrap(), it);
    }
    // 名前: 空・重なりは理由を出して編集にしない
    view.pending.clear();
    for (to, ok) in [("", false), ("B", false), ("A", true), (" C ", true)] {
        view.rename_err = None;
        view.renaming = Some(("A".into(), to.into()));
        view.rename(&r);
        assert_eq!(view.rename_err.is_none(), ok, "{to}");
    }
    assert_eq!(view.pending, [McEdit::RenameState("A".into(), "C".into())]);
}

/// 面の値を書けない要素（プリズム・BS）の面と座標ブレークは、今の系から読めても「+ 行」に出さない。出す行はどれも足せる
#[test]
fn rows_that_cannot_be_added_are_not_offered() {
    let v = std::fs::read_to_string(
        super::expect::root().join("examples/projects/P25_delay_line.json"),
    )
    .unwrap();
    let mut v: Value = serde_json::from_str(&v).unwrap();
    v["blocks"].as_array_mut().unwrap().push(lens("L"));
    let mut d = Doc::open(&v, &[]);
    let now = |f: &Face| (f.surf < 2).then(|| json!(50.0));
    let r = d.read();
    for (id, n) in [("V1", 0), ("R1", 0), ("L", 2)] {
        assert_eq!(add::faces(&r, id, &now, &|_| 1.0).len(), n, "{id}");
        assert_eq!(add::cb_count(&r, id, &now), n, "{id}");
    }
    let src = Source {
        read: &r,
        now: &now,
        stops: &[],
        surf_no: &|_, _, _| None,
        sign: &|_| 1.0,
        refused: &|_| None,
        row_now: &|_| Default::default(),
        ranges: &[],
        sel: &Pick::None,
    };
    let mut view = std::mem::take(&mut d.view);
    let rows = view.sheet(src, &|_| Vec::new()).addable();
    let rows: Vec<Item> = rows.into_iter().filter_map(|x| x.1).collect();
    assert!(rows.contains(&face("L", 0, "r")));
    assert!(rows.contains(&Item::Air("R1".into())));
    for it in &rows {
        assert!(row_addable(&r, it), "{it:?}");
    }
}

/// 元の行と先の行で系の符号が違うピックアップ（間に鏡）: 表の倍率とオフセットは表の値どうしの関係、文書には要素の向きの
/// 値どうしの関係を書く
#[test]
fn pickup_between_rows_of_opposite_signs() {
    let mut d = Doc::new(vec![lens("P"), air("Pa", 10.0)], &["A", "B"]);
    let now = |f: &Face| (f.field == "r").then(|| json!(50.0));
    let (r0, r1) = (face("P", 0, "r"), face("P", 1, "r"));
    d.edit_now(McEdit::AddRow(r0.clone()), &now).unwrap();
    d.edit_now(McEdit::AddRow(r1.clone()), &now).unwrap();
    let r = d.read();
    let (_, key) = picks::key_of(&r0);
    let mut view = std::mem::take(&mut d.view);
    // 面 neg だけ符号が逆
    for (neg, offset) in [(1, -0.5), (0, 0.5)] {
        let sign = |f: &Face| if f.surf == neg { -1.0 } else { 1.0 };
        let src = Source {
            read: &r,
            now: &now,
            stops: &[],
            surf_no: &|_, _, _| None,
            sign: &sign,
            refused: &|_| None,
            row_now: &|_| Default::default(),
            ranges: &[],
            sel: &Pick::None,
        };
        let sh = view.sheet(src, &|_| Vec::new());
        let k = (sh.rows.iter())
            .position(|x| *x == Row::It(r1.clone()))
            .unwrap();
        let mut m = sh.cell_menu(k, 2).unwrap();
        m.pick = Some(lensbench_docedit::elem::McPick {
            key: picks::key_of(&r1).1,
            to: "A".into(),
            from: String::new(),
            row: key.clone(),
            scale: 1.0,
            offset: 0.0,
        });
        m.scale(2.0, 0.5);
        let acts = sh.acts.borrow();
        let Some(Act::Pick(_, _, Some((_, s, o)))) = acts.last() else {
            panic!("no pickup")
        };
        assert_eq!((*s, *o), (-2.0, offset), "{neg}");
    }
}

/// 平らな面の曲率半径を行にしても行は 1 つで（前は曲率「c」の行も出た）、基本と状態のどちらに打っても、状態を当てた
/// 文書を書いて読み直せる（前は状態に `radius` と `c` の両方が入り読めなかった）
#[test]
fn flat_radius_is_one_row() {
    let flat = |f: &Face| (f.field == "r").then(|| json!({"$f": "inf"}));
    for (st, x) in [
        (None, 100.0),
        (Some("A"), -40.0),
        (Some("A"), f64::INFINITY),
    ] {
        let mut d = Doc::new(vec![plane("S"), air("Sa", 5.0)], &["A", "B"]);
        let r = face("S", 0, "r");
        d.edit_now(McEdit::AddRow(r.clone()), &flat).unwrap();
        assert_eq!(items(&d.read(), false, &[]), std::slice::from_ref(&r));
        assert_eq!(r.val(&d, Some("B"), &flat), Some(Val::Num(f64::INFINITY)));
        let set = McEdit::Set(r.clone(), st.map(str::to_string), Val::Num(x));
        d.edit_now(set, &flat).unwrap();
        assert_eq!(
            items(&d.read(), false, &[]),
            std::slice::from_ref(&r),
            "{st:?} {x}"
        );
        match st {
            Some(_) => assert_eq!(r.val(&d, st, &flat), Some(Val::Num(x)), "{st:?} {x}"),
            // 基本の値は要素の面に入る（表の値は組み直した系から読む）
            None => {
                let b = serde_json::to_value(&d.p.blocks).unwrap().to_string();
                assert!(b.contains("\"radius\":100.0"), "{b}");
            }
        }
        let q = Project::from_json(&serde_json::to_string(&d.p).unwrap()).unwrap();
        for n in ["A", "B"] {
            q.with_state(n)
                .unwrap_or_else(|e| panic!("{st:?} {n}: {e:?}"));
        }
    }
    // ファイルに曲率で書いてある上書きも、曲率半径の 1 行として読む
    let mut d = Doc::new(vec![plane("S"), air("Sa", 5.0)], &["A"]);
    let v = json!([{"surface": 0, "set": {"c": 0.02}}]);
    d.p.states[0]
        .set
        .entry("S".into())
        .or_default()
        .insert("surface_edits".into(), v);
    let r = face("S", 0, "r");
    assert_eq!(items(&d.read(), false, &[]), std::slice::from_ref(&r));
    assert_eq!(r.val(&d, Some("A"), &flat), Some(Val::Num(50.0)));
}

/// 群の ON/OFF の行: 「+ 行」で足せて、値・ピックアップ・並びの保存・選択が群に付く
#[test]
fn a_group_has_an_on_off_row() {
    let g = json!({"type": "group", "id": "G1", "shift": 0.5, "off": "air",
        "blocks": [plate("P2"), air("a2", 5.0)]});
    let mut d = Doc::new(vec![plate("P1"), air("a1", 5.0), g], &["A", "B"]);
    let on = Item::On("G1".into());
    let rows = add::group_rows(&d.read());
    assert_eq!(
        rows,
        [
            (on.clone(), "G1 ON".to_string()),
            (Item::Shift(0), "G1 shift".into())
        ]
    );
    assert_eq!(on.pick(&d.read()), Some(Pick::Group("G1".into())));
    assert_eq!(row_mark(&d.read(), &[], &on), Some(("G1 ON".into(), false)));
    assert!(items(&d.read(), false, &[]).is_empty());
    let one = std::slice::from_ref(&on);
    assert_eq!(items(&d.read(), false, one), one);
    d.set(&on, Some("A"), Val::Bool(false));
    assert_eq!(items(&d.read(), false, &[]), one);
    assert_eq!(d.read().on("G1", Some("A")), Some(false));
    assert_eq!(d.read().on("G1", Some("B")), Some(true));
    // ピックアップ
    d.pick(&on, "B", picks::Src::conf("A"), 1.0, 0.0);
    assert_eq!(on.val(&d, Some("B"), &none), Some(Val::Bool(false)));
    let v = serde_json::to_value(&d.state("B").picks).unwrap();
    assert_eq!(v[0]["to"], json!({"block": "G1", "item": "on"}));
    d.edit(McEdit::RemoveRows(vec![on.clone()]));
    assert!(items(&d.read(), false, &[]).is_empty());
    assert_eq!(d.read().on("G1", Some("A")), Some(true));
    // 基本
    d.set(&on, None, Val::Bool(false));
    assert_eq!(d.read().on("G1", Some("B")), Some(false));
    d.set(&on, None, Val::Bool(true));
    let v = serde_json::to_value(&d.p.blocks[2]).unwrap();
    assert!(v.get("on").is_none(), "{v}");
}

/// 種類を替える編集は、1 度の編集の分をまとめて換算を頼む。条件で定める視野・今と同じ種類だけなら頼まない
#[test]
fn type_cells_ask_for_the_conversion() {
    let d = Doc::new(vec![lens("L1")], &["a", "b"]);
    let (f, a) = (Item::Sys(SysQ::FieldType), Item::Sys(SysQ::ApType));
    let set = |it: &Item, st: Option<&str>, i: usize| {
        McEdit::Set(it.clone(), st.map(Into::into), Val::Choice(i, &[]))
    };
    let asked = |e: &[McEdit]| TypeEdits::of(&d.p, e).map(|q| q.params["changes"].clone());
    assert_eq!(asked(&[set(&f, None, 0), set(&a, Some("a"), 0)]), None);
    assert_eq!(asked(&[set(&f, None, 4)]), None);
    let x = McEdit::Set(Item::Sys(SysQ::FieldX(0)), None, Val::Num(1.0));
    assert_eq!(asked(std::slice::from_ref(&x)), None);
    assert_eq!(
        asked(&[
            set(&f, None, 3),
            x,
            set(&f, Some("b"), 0),
            set(&a, Some("a"), 1)
        ]),
        Some(json!([
            {"state": null, "fields": "real_image_height"},
            {"state": "b", "fields": "angle"},
            {"state": "a", "aperture": "fnum"},
        ]))
    );
    // 基本の種類に戻すのも、同じ編集で替えた基本の種類への換算
    assert_eq!(
        asked(&[set(&f, None, 3), McEdit::Clear(f.clone(), "a".into())]).unwrap()[1],
        json!({"state": "a", "fields": "real_image_height"})
    );
    let src = picks::Src::conf("a");
    let d2 = {
        let mut d = Doc::new(vec![lens("L1")], &["a", "b"]);
        d.edit(set(&f, Some("a"), 3));
        d
    };
    let q = TypeEdits::of(&d2.p, &[McEdit::Pick(f, "b".into(), Some((src, 1.0, 0.0)))]).unwrap();
    assert_eq!(
        q.params["changes"],
        json!([{"state": "b", "fields": "real_image_height"}])
    );

    let q = TypeEdits::of(&d.p, &[set(&a, None, 1), set(&a, Some("b"), 2)]).unwrap();
    let one = json!({"was": "epd", "from": [10], "to": [5], "left": [], "notes": []});
    let (_, said) = q
        .done(&json!({"ops": [], "changes": [one, {"error": "no"}]}))
        .unwrap();
    assert!(
        said.bad && said.text().contains("(b): no"),
        "{}",
        said.text()
    );
    assert!(said.text().contains("F/# 5"), "{}", said.text());
    let (_, said) = q.done(&json!({"ops": [], "changes": [one, one]})).unwrap();
    assert!(
        !said.bad && said.text().ends_with("Base, b"),
        "{}",
        said.text()
    );
}
