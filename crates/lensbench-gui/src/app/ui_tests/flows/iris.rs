//! 絞りのスライダー: 絞ると開いている解析と要約が計算し直り、文書は変わらない。状態に足す・しまう

use super::*;

const A0: &str = "tests/refs/A0/system.zmx";

impl Drive {
    /// 要約（info）の像側 F 値
    pub(super) fn image_fno(&mut self) -> f64 {
        self.settle_rest();
        let v = self.app().c.d.sys.info.as_ref().expect("info");
        v["image_fno"].as_f64().expect("image_fno")
    }

    /// 解析 cmd の結果の値
    pub(super) fn value_of(&self, cmd: &str) -> Value {
        self.expect_result(cmd);
        let v = self.result(cmd).and_then(|r| r.1.cloned());
        v.expect("value")
    }
}

/// 帯の「絞り」を出す → F 値を打つ → スポットと要約がその F 値になり、文書・元に戻すの段は変わらない → 値を変えても F 値は
/// 残る → つまみを ← で開ける → 状態に足すとその状態が F 値を持ち、スライダーは開放に戻る → しまう
#[test]
fn flow_iris_slider() {
    let mut d = Drive::new("iris", open(A0));
    d.add_analysis("Spot");
    accept_cards(&mut d.h);
    let open_f = d.image_fno();
    let before = d.value_of("spot");
    let doc = d.app().c.d.doc.truth_ref().clone();
    assert!(!d.app().c.iris_shown());
    d.press("Iris");
    assert!(d.app().c.iris_shown());
    assert_eq!(d.app().c.d.pos.at.stopped(), None);
    let f = (open_f * 4.0).round();
    d.type_into("F-number", 0, &f.to_string());
    assert!((d.image_fno() / f - 1.0).abs() < 1e-9);
    assert_eq!(d.app().c.d.pos.at.stopped(), Some(f));
    let small = d.value_of("spot");
    assert_ne!(small, before);
    assert!(*d.app().c.d.doc.truth_ref() == doc, "the document changed");
    assert!(!d.app().c.d.dirty());
    let print = d.app().c.print_doc(&crate::layout::AnaCfg::new("spot"));
    assert!(print.lines.contains(&("Iris".into(), format!("F/{f}"))));
    // 文書を組み直しても、選んだ F 値のまま
    d.h.state_mut().c.set_param("1.t".into(), 5.0);
    assert!((d.image_fno() / f - 1.0).abs() < 1e-9);
    d.press("Undo");
    // つまみ: 押すと目盛りに吸い付き、← で 1/3 段開く
    let r = d.find("Iris slider", None);
    d.click_at(egui::pos2(r.center().x, r.top() + 8.0));
    let a = d.image_fno();
    d.key(egui::Key::ArrowLeft);
    let b = d.image_fno();
    assert!(open_f < b && b < a && a / b < 1.3, "{open_f} < {b} < {a}");
    // 状態に足す
    d.press("Add as a state");
    assert!((d.image_fno() / b - 1.0).abs() < 1e-6);
    assert_eq!(d.app().c.d.pos.at.stopped(), None);
    let p = d.app().c.d.doc.truth_ref();
    let s = p.states.last().expect("a state");
    assert!(s.system.contains_key("aperture"), "{s:?}");
    // 絞ってからしまうと、開放に戻る
    d.type_into("F-number", 0, &(4.0 * f).to_string());
    assert!((d.image_fno() / (4.0 * f) - 1.0).abs() < 1e-9);
    d.press_role("Iris", egui::accesskit::Role::Button);
    assert!(!d.app().c.iris_shown());
    assert!((d.image_fno() / b - 1.0).abs() < 1e-6);
}

/// P17 を f で変えて開く
pub(super) fn p17(name: &'static str, f: impl FnOnce(&mut Value)) -> Drive {
    let path = root().join("examples/projects/P17_zoom_three_groups.json");
    let mut p: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    f(&mut p);
    let to = std::env::temp_dir().join(format!("lb_{name}_{}.json", std::process::id()));
    std::fs::write(&to, p.to_string()).unwrap();
    let args = Args {
        open: Some(to),
        glass_dirs: vec![root().join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    };
    Drive::new(name, args)
}

/// 計算の側が当てている位置
pub(super) fn engine_at() -> Value {
    let v = lensbench_engine::global().call("system", &json!({}), None);
    v.unwrap_or_else(|e| panic!("{}", e.message))["at"].clone()
}

/// 数を全部比べる
pub(super) fn near(a: &Value, b: &Value, at: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            assert!((x - y).abs() <= 1e-9 * (1.0 + y.abs()), "{at}: {x} と {y}");
        }
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{at}");
            for (i, (x, y)) in x.iter().zip(y).enumerate() {
                near(x, y, &format!("{at}/{i}"));
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x.iter().filter(|(k, _)| !k.ends_with("ms")) {
                near(v, &y[k], &format!("{at}/{k}"));
            }
        }
        _ => assert_eq!(a, b, "{at}"),
    }
}

/// ケラレ係数・ガウスのアポダイゼーションのある系でも、足した状態の結果はスライダーの結果と同じ
#[test]
fn an_added_state_gives_the_results_of_the_slider() {
    let vig = json!([[0, 0, 0, 0, 0], [0, 0, 0.1, 0.2, 0], [0, 0.1, 0.2, 0.4, 0]]);
    for (name, key) in [("iris_vig", "vignetting"), ("iris_gauss", "apodization")] {
        let mut d = p17(name, |p| match key {
            "vignetting" => p["fields"]["vignetting"] = vig.clone(),
            _ => p["apodization"] = json!({ "gaussian": 2.0 }),
        });
        d.add_analysis("Spot");
        d.press("Iris");
        d.type_into("F-number", 0, "60");
        d.settle_rest();
        let slider = d.value_of("spot");
        d.press("Add as a state");
        d.settle_rest();
        assert_eq!(d.app().c.d.pos.at.stopped(), None);
        assert_eq!(d.app().c.d.doc.gui_view().shown(), Some("F60"));
        near(&d.value_of("spot"), &slider, name);
        let s = d.app().c.d.doc.truth_ref().states.last().cloned().unwrap();
        assert_eq!(s.system.contains_key("fields"), key == "vignetting");
        assert_eq!(s.system.contains_key("apodization"), key == "apodization");
    }
}

/// 開放で止まっているときの「開放」は、頼んだ値を外す
#[test]
fn fully_open_works_while_the_iris_is_clamped() {
    let mut d = Drive::new("iris_clamp", open(A0));
    let open_f = d.image_fno();
    d.press("Iris");
    d.type_into("F-number", 0, "8");
    d.settle_rest();
    d.h.state_mut().c.d.pos.at.iris = Some(open_f / 2.0);
    d.settle_rest();
    assert_ne!(engine_at(), json!({}));
    d.press("Fully open");
    d.settle_rest();
    assert_eq!(d.app().c.d.pos.at.iris, None);
    assert_eq!(engine_at(), json!({}));
}

/// ほかのプログラムが当てた、画面に出ない動きの位置は、組み直すと外れる
#[test]
fn a_position_the_window_does_not_show_is_removed_after_an_edit() {
    let mut d = p17("iris_foreign", |p| {
        p["motions"] = json!([{ "name": "zoom", "role": "zoom", "axis": "efl", "at": [10.0, 20.0, 40.0],
            "values": { "G2.shift": [0.0, 2.0, 5.0], "G3.shift": [0.0, 6.0, 14.0] },
            "marks": [{ "at": 10.0, "state": "wide" }, { "at": 40.0, "state": "tele" }] }]);
    });
    d.settle_rest();
    let at = json!({ "at": { "zoom": 20.0 } });
    let r = lensbench_engine::global().call("motion_at", &at, None);
    r.unwrap_or_else(|e| panic!("{}", e.message));
    let mut fields = serde_json::Map::new();
    fields.insert("aperture".into(), json!({ "type": "epd", "value": 3.0 }));
    let op = lensbench_project::doc_ops::DocOp::SetProject { fields, rows: None };
    d.h.state_mut().c.d.doc.apply_ops(&[op], None).unwrap();
    d.settle_rest();
    let v = lensbench_engine::global().call("system", &json!({}), None);
    let v = v.unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(v["iris"]["aperture"]["value"], 3.0);
    assert_eq!(engine_at(), json!({}));
}

/// 当てられなかったら、計算の側に残る前の位置に戻る。写しの別の窓は、元のタブの位置を印刷の見出しに出す
#[test]
fn the_window_follows_the_position_the_engine_keeps() {
    let mut d = Drive::new("iris_refused", open(A0));
    d.press("Iris");
    d.type_into("F-number", 0, "8");
    d.settle_rest();
    let c = &mut d.h.state_mut().c;
    c.d.pos.at.iris = Some(11.0);
    c.d.pos.at.sent = json!({ "iris": 11.0 });
    c.d.pos.at.refused();
    assert_eq!(c.d.pos.at.stopped(), Some(8.0));
    assert_eq!(c.d.pos.at.sent, engine_at());
    let v = lensbench_engine::global().call("system", &json!({}), None);
    let v = v.unwrap_or_else(|e| panic!("{}", e.message));
    c.d.pos = Default::default();
    c.d.popup_doc.copies.follower = true;
    c.pos_loaded(&v, false);
    let print = c.print_doc(&crate::layout::AnaCfg::new("spot"));
    assert!(print.lines.contains(&("Iris".into(), "F/8".into())));
}

/// 開放の F 値を丸めて打っても（欄の字のままでも）開放になる。開放より明るい値は断る
#[test]
fn flow_iris_takes_a_rounded_open_value() {
    let mut d = p17("iris_open", |_| {});
    let open_f = d.image_fno();
    d.press("Iris");
    let now = d.app().c.d.pos.at.now.as_ref().expect("iris").open;
    let low = (now * 10.0).floor() / 10.0;
    assert!(low < now && now - low < 5e-3 * now, "{now}");
    d.type_into("F-number", 0, "64");
    assert_eq!(d.app().c.d.pos.at.stopped(), Some(64.0));
    d.type_into("F-number", 0, &low.to_string());
    assert_eq!(d.app().c.d.pos.at.stopped(), None);
    assert!((d.image_fno() / open_f - 1.0).abs() < 1e-9);
    d.type_into("F-number", 0, "64");
    d.type_into("F-number", 0, "20");
    assert_eq!(d.app().c.d.pos.at.stopped(), Some(64.0));
}
