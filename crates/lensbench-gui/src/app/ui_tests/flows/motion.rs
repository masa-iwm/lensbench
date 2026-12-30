//! 動きのスライダー: 動かすと図・要約・開いている解析が位置の値になり、文書は変わらない。印・再生・状態に足す・しまう

use super::iris::{engine_at, near, p17};
use super::*;
use crate::combo::FigAct;
use lensbench_docedit::fig_edit::FigEdit;

/// ズーム（10・20・40 mm）と、フォーカス（∞〜500 mm）のある P17
pub(super) fn zoom(name: &'static str) -> Drive {
    p17(name, |p| {
        p["motions"] = json!([
            { "name": "zoom", "role": "zoom", "axis": "efl", "at": [10.0, 20.0, 40.0],
              "values": { "G2.shift": [0.0, 2.0, 5.0], "G3.shift": [0.0, 6.0, 14.0] },
              "marks": [{ "at": 10.0, "state": "wide" }, { "at": 20.0, "state": "mid" },
                        { "at": 40.0, "state": "tele" }] },
            { "name": "focus", "role": "focus", "axis": "object_distance", "at": [null, 500.0],
              "values": { "bfl.t": [27.0, 28.0] } }
        ]);
    })
}

impl Drive {
    /// つまみ name の、割合 t の所
    fn on_rail(&mut self, name: &str, t: f32) -> egui::Pos2 {
        let r = self.find(name, None);
        egui::pos2(r.left() + 12.0 + (r.width() - 24.0) * t, r.top() + 8.0)
    }

    fn chosen_at(&self) -> Value {
        self.app().c.d.pos.at.at()
    }
}

/// 位置を打つ → 解析と要約がその位置の値、文書・元に戻すの段は変わらない → 組み直しても残る → 印に吸い付く → 位置の値は
/// 欄で直せない → 状態を選ぶと外れる
#[test]
fn flow_motion_slider() {
    let mut d = zoom("motion");
    d.add_analysis("Spot");
    accept_cards(&mut d.h);
    let wide = d.image_fno();
    let before = d.value_of("spot");
    let doc = d.doc();
    d.type_into("Zoom: Focal length", 0, "15");
    let mid = d.image_fno();
    assert_eq!(
        (d.chosen_at(), engine_at()),
        (json!({ "zoom": 15.0 }), json!({ "zoom": 15.0 }))
    );
    assert_ne!(d.value_of("spot"), before);
    assert!((mid - wide).abs() > 1e-3);
    assert!(d.doc() == doc, "the document changed");
    assert!(!d.app().c.d.dirty());
    let print = d.app().c.print_doc(&crate::layout::AnaCfg::new("spot"));
    assert!(
        print.lines.contains(&("Zoom".into(), "15 mm".into())),
        "{:?}",
        print.lines
    );
    // 両端の位置の外形が、図に薄く重なる
    let ends = |d: &Drive| d.app().c.d.layout_data.as_ref().unwrap().data.ends.len();
    assert_eq!(ends(&d), 6);
    // 動きが決めている量は、見る値が位置の値で、直せない
    assert!(d
        .app()
        .c
        .moved_param("G3.shift")
        .is_some_and(|x| x > 0.0 && x < 6.0));
    assert_eq!(d.app().c.moved_param("bfl.t"), None);
    // ほかの値を直しても位置は残る
    d.h.state_mut().c.set_param("d1.t".into(), 40.5);
    d.settle_rest();
    assert_eq!(engine_at(), json!({ "zoom": 15.0 }));
    d.press("Undo");
    d.settle_rest();
    // 印の近くを押すと、その状態の位置に止まり、結果は状態の結果と同じ
    let p = d.on_rail("Zoom slider", 1.0 - 0.005);
    d.click_at(p);
    let _ = d.image_fno();
    assert_eq!(d.chosen_at(), json!({ "zoom": 40.0 }));
    let slid = d.value_of("spot");
    d.choose("State", 0, "tele");
    d.settle_rest();
    assert_eq!((d.chosen_at(), engine_at()), (json!({}), json!({})));
    near(&d.value_of("spot"), &slid, "tele");
    assert_eq!(ends(&d), 0);
    // つまみは選んだ状態の印にある。← で 1 % 戻る
    let p = d.on_rail("Zoom slider", 1.0);
    d.click_at(p);
    d.key(egui::Key::ArrowLeft);
    d.settle_rest();
    let at = d.chosen_at()["zoom"].as_f64().unwrap();
    assert!((38.0..40.0).contains(&at), "{at}");
    // しまうと状態の値に戻る
    d.press_role("Motion", egui::accesskit::Role::Button);
    d.settle_rest();
    assert_eq!(engine_at(), json!({}));
    assert!(!d.app().c.motions_shown());
}

/// ズームとフォーカスを一緒に動かして足した状態は、スライダーの結果と同じ
#[test]
fn an_added_state_gives_the_results_of_the_motions() {
    let mut d = zoom("motion_state");
    d.add_analysis("Spot");
    d.type_into("Zoom: Focal length", 0, "30");
    d.type_into("Focus: Object distance", 0, "800");
    d.settle_rest();
    assert_eq!(engine_at(), json!({ "zoom": 30.0, "focus": 800.0 }));
    let slid = d.value_of("spot");
    d.press("Add as a state");
    d.settle_rest();
    assert_eq!((d.chosen_at(), engine_at()), (json!({}), json!({})));
    let s = d.doc().states.last().cloned().unwrap();
    assert_eq!(d.app().c.d.doc.gui_view().shown(), Some(s.name.as_str()));
    assert_eq!(s.system["object_distance"], 800.0);
    near(&d.value_of("spot"), &slid, "state");
    // 元に戻すと基本のシステム。どの位置でもないので、欄は動かした位置の数を見せない。同じ数を打てば、そこへ動く
    d.press("Undo");
    d.settle_rest();
    assert_eq!(engine_at(), json!({}));
    let field = "Zoom: Focal length";
    assert_eq!(d.cell_value(field), "–");
    d.type_into(field, 0, "30");
    d.settle_rest();
    assert_eq!(engine_at(), json!({ "zoom": 30.0 }));
    assert_eq!(d.cell_value(field), "30 mm");
    // 無限遠は ∞ と打てる
    d.type_into("Focus: Object distance", 0, "∞");
    d.settle_rest();
    assert_eq!(engine_at()["focus"], Value::Null);
}

/// 再生は位置を行って戻し、止めた所に残る。つまみを動かすと再生は止まる
#[test]
fn playing_moves_the_position_until_it_is_stopped() {
    let mut d = zoom("motion_play");
    let doc = d.doc();
    d.press_play("Zoom: Play back and forth");
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..40 {
        d.h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
        seen.insert(engine_at().to_string());
    }
    assert!(seen.len() > 3, "{seen:?}");
    assert!(d.app().c.d.pos.play.is_some());
    // 両端の外形は、止まるのを待たずに出る
    let ends = d.app().c.d.layout_data.as_ref().unwrap().data.ends.len();
    assert_eq!(ends, 6);
    d.press_play("Zoom: Stop");
    assert!(d.app().c.d.pos.play.is_none());
    d.settle_rest();
    assert_eq!(d.chosen_at(), engine_at());
    assert!(d.doc() == doc && !d.app().c.d.dirty());
}

impl Drive {
    /// 再生のボタンを押す。再生の間は画面が落ち着かないので、待たずに数コマだけ進める
    fn press_play(&mut self, label: &str) {
        let p = {
            let r = self.h.get_by_label(label).rect();
            r.center()
        };
        for e in [
            egui::Event::PointerMoved(p),
            press_event(p, true),
            press_event(p, false),
        ] {
            self.h.event(e);
            self.h.step();
        }
    }
}

fn press_event(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}

/// 動きが動かす群を消すと、表から外れた量を下の行に知らせる（前は黙って外れた）
#[test]
fn flow_removing_a_moved_group_tells_the_motion() {
    let mut d = zoom("motion_dropped");
    // 後ろの群 G3 の中身はレンズ 1 枚なので、消すと群もなくなる
    let k = d.ids().len() - 1;
    let c = &mut d.h.state_mut().c;
    c.apply_fig(FigAct::Edit(FigEdit::Remove(k)));
    d.settle();
    let want = "Removed from the zoom and focus motions: zoom (G3.shift)";
    let texts = d.texts();
    assert!(texts.iter().any(|t| t.contains(want)), "{texts:?}");
}

/// 位置を当てたまま最適化を始めると、使わない位置と計算する状態をカードに出す。適用の断りは下の行にも出る。
/// ほかの窓では、当てている位置が読める
#[test]
fn flow_running_at_a_position_says_what_it_leaves_out() {
    use lensbench_docedit::runs::RunKind;
    let mut d = zoom("motion_run");
    d.type_into("Zoom: Focal length", 0, "15");
    d.settle_rest();
    let c = &d.app().c;
    let t = c.d.doc.truth_ref();
    let v = json!({});
    let at = &c.d.pos.at;
    let says = |k| at.left_out(t, k, &v, None);
    let text = says(RunKind::Optimize).unwrap();
    assert!(
        text.contains("Zoom 15 mm") && text.contains("Base"),
        "{text}"
    );
    assert!(says(RunKind::Zoom).is_some() && says(RunKind::Nsc).is_none());
    assert_eq!(at.summary(t).as_deref(), Some("Zoom 15 mm"));
    // 変数の無い最適化でも、始めた位置を実行に残す
    d.h.state_mut().c.start_run(
        RunKind::Optimize,
        Ok(json!({ "terms": ["efl=30"], "vars": [] })),
        false,
    );
    d.settle_rest();
    let runs = &d.app().c.d.p.runs;
    assert_eq!(
        runs.shown(RunKind::Optimize).unwrap().left_out,
        Some(text.clone())
    );
    d.go_to(lensbench_gui_base::frame::Area::Results);
    d.settle();
    assert!(d.texts().contains(&text), "{:?}", d.texts());
    // 状態の値に戻して始めれば出さない
    d.press("State values");
    d.settle_rest();
    d.h.state_mut().c.start_run(
        RunKind::Optimize,
        Ok(json!({ "terms": ["efl=30"], "vars": [] })),
        false,
    );
    d.settle_rest();
    let runs = &d.app().c.d.p.runs;
    assert_eq!(runs.shown(RunKind::Optimize).unwrap().left_out, None);
}

/// 再生の間に元に戻すと、再生が止まって戻した文書が画面に出る
#[test]
fn undo_stops_the_playback() {
    let mut d = zoom("motion_undo");
    let doc = d.doc();
    d.h.state_mut().c.set_param("d1.t".into(), 40.5);
    d.settle_rest();
    assert!(d.doc() != doc);
    d.press_play("Zoom: Play back and forth");
    assert!(d.app().c.d.pos.play.is_some());
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.h.step();
    d.h.step();
    assert!(d.app().c.d.pos.play.is_none());
    d.settle_rest();
    assert!(d.doc() == doc, "not undone");
}

/// 動きを作った後でレンズが変わっていれば、足す状態の名前は位置の数でなく実際の焦点距離
#[test]
fn a_state_from_an_outdated_motion_is_named_by_its_focal_length() {
    let mut d = zoom("motion_outdated");
    d.type_into("Zoom: Focal length", 0, "15");
    d.settle_rest();
    // 見本の表の焦点距離は作り物で、レンズの焦点距離と違う
    let notes = d.app().c.d.pos.at.notes.join(" ");
    assert!(notes.contains("the focal length is"), "{notes}");
    d.press("Add as a state");
    d.settle_rest();
    let name = d.doc().states.last().unwrap().name.clone();
    assert!(name.ends_with("mm") && name != "15mm", "{name}");
}

/// 視野の種類を替えると、ほかの状態と動きの表の値も同じ主光線になるように換算され、1 段で戻る。換算できない表（名前の無い
/// 先頭の絞りの半径）は残っていると知らせ、ボタンで表から外せる
#[test]
fn flow_the_field_type_converts_the_states_and_the_motions() {
    let angle = |y: f64| json!({ "type": "angle", "points": [[0, 0], [0, y / 2.0], [0, y]] });
    let mut d = p17("types", |p| {
        p["fields"] = angle(3.0);
        p["aperture"] = json!({ "type": "fnum", "value": 25.0 });
        p["states"][2]["system"] = json!({ "fields": angle(2.0) });
        p["motions"] = json!([{ "name": "zoom", "role": "zoom", "axis": "efl", "at": [10.0, 20.0, 40.0],
            "values": { "G2.shift": [0.0, 2.0, 5.0], "G3.shift": [0.0, 6.0, 14.0],
                "fields/points/1/1": [1.5, 1.25, 1.0], "fields/points/2/1": [3.0, 2.5, 2.0],
                "aperture/value": [25.0, 30.0, 40.0] },
            "marks": [{ "at": 10.0, "state": "wide" }, { "at": 40.0, "state": "tele" }] }]);
    });
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle_rest();
    let said = |d: &Drive, what: &str| d.texts().iter().any(|t| t.contains(what));
    let first = d.doc();
    // 視野 3 の角度と、その実像高
    let real = |d: &Drive| {
        let v = &d.app().c.d.sys.info.as_ref().unwrap()["field_values"][2];
        v["real_image_height"][1].as_f64().unwrap()
    };
    let was = real(&d);
    d.press("Go to Fields");
    d.choose("Field type", 0, "Real image height");
    d.settle_rest();
    assert!(
        said(&d, "The field values were converted"),
        "{:?}",
        d.texts()
    );
    let p = d.app().c.d.doc.truth_ref().clone();
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v["fields"]["type"], "real_image_height");
    assert_eq!(
        v["states"][2]["system"]["fields"]["type"],
        "real_image_height"
    );
    let table = v["motions"][0]["values"]["fields/points/2/1"].clone();
    assert!(
        (table[0].as_f64().unwrap() - was).abs() < 1e-4 * was.abs(),
        "{table} {was}"
    );
    assert!((real(&d) - was).abs() < 1e-4 * was.abs());
    d.press("Undo");
    d.settle_rest();
    assert!(d.doc() == first, "one step takes the change back");
    assert!(!said(&d, "The field values were converted"));

    d.choose("Aperture type", 0, "Float by stop size");
    d.settle_rest();
    let left = "still hold values of the previous type";
    assert!(said(&d, left), "{:?}", d.texts());
    d.press("Remove them from the tables");
    d.settle_rest();
    assert!(!said(&d, left));
    let v = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
    let t = v["motions"][0]["values"].as_object().unwrap();
    assert!(
        t.contains_key("G2.shift") && !t.contains_key("aperture/value"),
        "{t:?}"
    );
}

/// 解析「動きに沿った性能」: 足すと位置ごとの値が出る。動きを替えると選んだ動きの横軸になり、位置の数も変わる
#[test]
fn flow_motion_curve() {
    let mut d = zoom("motion curve");
    d.add_analysis("Performance along a motion");
    d.expect_result("motion-curve");
    let get = |d: &Drive| (d.result("motion-curve").and_then(|r| r.1).cloned()).unwrap_or_default();
    let v = get(&d);
    assert_eq!(
        (&v["motion"], &v["axis"]),
        (&json!("zoom"), &json!("efl")),
        "{v}"
    );
    let at = v["at"].as_array().unwrap();
    assert_eq!(at.len(), v["rms_spot"][0].as_array().unwrap().len());
    assert!(v["state"].as_array().unwrap().contains(&json!("mid")));
    assert!(!v["worst"].as_array().unwrap().is_empty());

    d.press("Performance along a motion");
    d.type_into("Motion", 0, "focus");
    d.expect_result("motion-curve");
    let v = get(&d);
    assert_eq!(v["axis"], json!("object_distance"), "{v}");
    assert_eq!(v["at"][0], Value::Null, "{v}");
}

/// 「動きに沿った検査」と「カムの表」: 足すと結果が出て、設定を変えると計算し直す
#[test]
fn flow_motion_check_and_cam_table() {
    let mut d = zoom("motion check");
    let get = |d: &Drive, cmd| (d.result(cmd).and_then(|r| r.1).cloned()).unwrap_or_default();
    d.add_analysis("Check along a motion");
    d.expect_result("motion-check");
    assert_eq!(get(&d, "motion-check")["ok"], json!(true));
    d.press("Check along a motion");
    d.type_into("Min clearance", 0, "14");
    d.expect_result("motion-check");
    assert_eq!(get(&d, "motion-check")["ok"], json!(false));

    d.add_analysis("Cam table");
    d.expect_result("cam-table");
    d.press("Cam table");
    d.type_into("Cam rotation", 0, "120");
    d.expect_result("cam-table");
    let v = get(&d, "cam-table");
    assert_eq!(
        v["table"][v["angle"].as_str().unwrap()]
            .as_array()
            .unwrap()
            .last(),
        Some(&json!(120.0)),
        "{v}"
    );
    assert_eq!(v["groups"].as_array().unwrap().len(), 3, "{v}");
}

/// 公差を動きに沿って回す: 入れると位置の数・カムの誤差・ピントの合わせ方の欄が出て、状態の欄は消える。結果に位置ごとの
/// 表と、感度にカムの誤差が出る
#[test]
fn flow_tolerance_along_the_zoom() {
    use lensbench_docedit::runs::RunKind;
    let mut d = zoom("tolerance along");
    d.menu(&["Run", "Tolerance"]);
    let cam = "Cam error ± [mm]";
    assert!(d.h.query_by_label(cam).is_none());
    d.press("Along a zoom or focus motion");
    d.type_into("Trials", 0, "10");
    d.type_into("Positions", 0, "3");
    d.type_into(cam, 0, "0.02");
    d.press_run();
    let run = d.run(RunKind::Tolerance);
    assert_eq!(run.error(), None);
    assert_eq!(run.params["along"], json!({ "points": 3, "cam": 0.02 }));
    let texts = d.texts();
    for t in [
        "Merit function at each position of zoom (compensators adjusted once)",
        "zoom=20",
        "cam G2.shift (zoom=40)",
    ] {
        assert!(texts.iter().any(|x| x == t), "no {t:?} in {texts:?}");
    }
}

impl Drive {
    /// 開いている解析 cmd のカードの番号
    fn card_of(&self, cmd: &str) -> u64 {
        let mut r = self.app().c.d.results.iter();
        *r.find(|r| r.1.cmd == cmd).expect("card").0
    }

    /// 前回の計算が ms かかったことにして数コマ進める。カード id の結果が届いた回数（3 回で終わる）を返す
    fn slide_on(&mut self, id: u64, ms: f64, mut each: impl FnMut(&mut Drive, usize)) -> usize {
        let mut seen = self.app().c.d.results[&id].gen;
        let mut n = 0;
        let t0 = Instant::now();
        for k in 0.. {
            if n >= 3 || t0.elapsed() > Duration::from_secs(10) {
                break;
            }
            each(self, k);
            let c = &mut self.h.state_mut().c;
            // 1 つの位置の計算が、止まったと見る時間より長くかかる系: 返事が届いたとき、頼んでから時間がたっていて、
            // 次の位置が待っている
            let next = c.d.pos.play.is_some() || c.d.pos.at.pending();
            if next {
                // 起動して間もない Windows では、起動より前の時刻を作れない
                let then = Instant::now().checked_sub(2 * crate::app::timing::SETTLE);
                then.into_iter().for_each(|t| c.d.moved(t));
            }
            c.d.results.get_mut(&id).unwrap().ms = ms;
            self.h.step();
            let d = &self.app().c.d;
            assert!(
                d.rerun_waits() || !next || d.pos.at.held_list().is_empty(),
                "took a moving slider for a resting one"
            );
            let gen = d.results[&id].gen;
            n += usize::from(std::mem::replace(&mut seen, gen) != gen);
            std::thread::sleep(Duration::from_millis(5));
        }
        n
    }
}

/// 再生の間も、前回の計算が重かったカードが更新され続ける。位置 1 つの計算に時間がかかっても、動かしている間は
/// 「止まった」と見て本来の格子の解析を全部頼むことはしない
#[test]
fn cards_keep_updating_while_playing() {
    let mut d = zoom("motion_play_cards");
    d.add_analysis("Spot");
    accept_cards(&mut d.h);
    d.settle_rest();
    let id = d.card_of("spot");
    d.press_play("Zoom: Play back and forth");
    let n = d.slide_on(id, 100.0, |_, _| {});
    assert_eq!(n, 3, "the card stopped updating");
    // 前の位置のままのカードは、しばらくたつと薄くなる
    let cfg = crate::layout::AnaCfg::new("spot");
    let c = &mut d.h.state_mut().c;
    let gen = c.d.sys_gen;
    let r = c.d.results.get_mut(&id).unwrap();
    r.sys_gen = gen - 1;
    r.came = Some(Instant::now());
    assert!(!c.awaits(id, &cfg));
    c.d.results.get_mut(&id).unwrap().came = Instant::now().checked_sub(Duration::from_secs(2));
    assert!(c.awaits(id, &cfg));
    d.press_play("Zoom: Stop");
    d.settle_rest();
    assert_eq!(d.chosen_at(), engine_at());
    let c = &d.app().c;
    assert!(!c.awaits(id, &cfg) && c.d.results[&id].sys_gen == c.d.sys_gen);
}

/// つまみを引いている間もカードが更新され、離した位置の結果で終わる
#[test]
fn cards_keep_updating_while_dragging_the_slider() {
    let mut d = zoom("motion_drag_cards");
    d.add_analysis("Spot");
    accept_cards(&mut d.h);
    d.settle_rest();
    let id = d.card_of("spot");
    let [a, b] = [0.2, 0.8].map(|t| d.on_rail("Zoom slider", t));
    d.h.event(egui::Event::PointerMoved(a));
    d.h.event(press_event(a, true));
    d.h.step();
    assert!(d.app().c.sliding());
    let n = d.slide_on(id, 100.0, |d, k| {
        let t = (k % 50) as f32 / 50.0;
        d.h.event(egui::Event::PointerMoved(a + (b - a) * t));
    });
    assert_eq!(n, 3, "the card stopped updating");
    d.h.event(egui::Event::PointerMoved(b));
    d.h.step();
    d.h.event(press_event(b, false));
    d.settle_rest();
    assert!(!d.app().c.sliding());
    assert_eq!(d.chosen_at(), engine_at());
    let slid = d.value_of("spot");
    let at = d.chosen_at()["zoom"].as_f64().unwrap();
    d.press("State values");
    d.settle_rest();
    d.type_into("Zoom: Focal length", 0, &at.to_string());
    d.settle_rest();
    near(&d.value_of("spot"), &slid, "released");
}

/// 計算を待つ間に図だけが先の位置へ進んだ後、当ててある位置へつまみを戻すと、図もその位置に戻る
#[test]
fn the_figure_returns_with_the_slider() {
    let mut d = zoom("motion_back");
    d.type_into("Zoom: Focal length", 0, "15");
    d.settle_rest();
    let look = |d: &Drive| {
        let l = d.app().c.d.layout_data.as_ref().unwrap();
        format!("{:?}", l.data.vertices)
    };
    let here = look(&d);
    // 待っている間に図だけを先へ進めた所（計算の時間によらないように、直に作る）
    let c = &mut d.h.state_mut().c;
    c.put_motion("zoom", Some(34.0));
    c.d.pos.drawn = Some(c.d.pos.at.at());
    c.request_layout();
    c.put_motion("zoom", Some(15.0));
    assert!(!c.d.pos.at.pending());
    d.settle_rest();
    assert_eq!(d.chosen_at(), engine_at());
    assert_eq!(look(&d), here, "the figure stayed ahead");
    assert!(d.app().c.d.pos.drawn.is_none());
}
