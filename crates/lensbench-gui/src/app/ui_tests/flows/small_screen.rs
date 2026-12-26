//! 小さい画面: ノート（論理 1366×768）では図と結果を切り替えるか半分ずつ、半分の窓（1097×1234）と携帯（400×800）では
//! 1 区画ずつ。どちらでも、足す・選ぶ・値を変える・結果を見る、が一通りできる

use super::*;
use crate::app::settings_ui::Shown as Shown2;
use crate::layout::Area;
use lensbench_gui_base::frame::{Shown, Tier, View};

const NOTE: egui::Vec2 = egui::vec2(1366.0, 768.0);
const HALF: egui::Vec2 = egui::vec2(1097.0, 1234.0);
const PHONE: egui::Vec2 = egui::vec2(400.0, 800.0);

impl Drive {
    fn sized(flow: &'static str, args: Args, size: egui::Vec2) -> Drive {
        let mut d = Drive::quiet(flow, args);
        d.h.set_size(size);
        d.settle();
        d
    }

    pub(super) fn doc_text(&self) -> String {
        self.app().c.d.doc.project_now().to_string()
    }

    fn center(&self) -> Option<Area> {
        self.app().areas_ui.placed.as_ref().expect("placed").center
    }

    fn results(&self) -> Shown {
        self.app().areas_ui.placed.as_ref().expect("placed").results
    }

    /// ボードの最後のカードの結果
    fn card_value(&self) -> Option<Value> {
        let c = &self.app().c.d;
        let id = c.lay.areas.cards.last()?.id;
        c.results.get(&id)?.value.clone()
    }

    /// 部品の全部が窓の中にあるか
    fn inside(&self, label: &str, size: egui::Vec2) {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let v = self.rects(&named(label, None));
        assert!(!v.is_empty(), "[{}] no {label}", self.flow);
        for r in v {
            assert!(
                screen.expand(0.5).contains_rect(r),
                "[{}] {label}: {r:?}",
                self.flow
            );
        }
    }
}

/// ノート: 図と結果が半分ずつ並ぶ → F8 で結果だけ → 図だけ（結果は帯）→ 解析を足すと帯に印 → 帯を押すと並ぶ。見出しの
/// 切り替えでも同じ。境を引きずると分ける割合だけが変わる。広い窓に戻すと全部並び、たたんだことになっていない
#[test]
fn flow_notebook_swaps_figure_and_results() {
    let mut d = Drive::sized("notebook", open("tests/refs/A0/system.zmx"), NOTE);
    assert_eq!(d.app().areas_ui.tier, Tier::Mid);
    assert_eq!(d.center(), Some(Area::Figure));
    let Shown::Open(w0) = d.results() else {
        panic!("{:?}", d.results())
    };
    let grip = d.find("Resize Results", None).center();
    d.drag(grip, grip - egui::vec2(56.0, 0.0));
    let Shown::Open(w1) = d.results() else {
        panic!("{:?}", d.results())
    };
    assert!((w1 - w0 - 56.0).abs() < 2.0, "{w0} → {w1}");
    assert!(d.app().c.s.frame.size.is_empty());
    d.double_click("Resize Results");
    assert_eq!(d.results(), Shown::Open(w0));
    // F8 で巡る
    d.hit(egui::Key::F8);
    assert_eq!(d.center(), Some(Area::Results));
    d.hit(egui::Key::F8);
    assert_eq!(d.center(), Some(Area::Figure));
    assert_eq!(d.results(), Shown::Strip { auto: true });
    d.add_analysis("Spot");
    assert!(d.app().areas_ui.marks.contains(&Area::Results));
    d.press("Open Results");
    assert!(d.results().is_open());
    assert!(d.app().areas_ui.marks.is_empty());
    // 見出しの切り替え。結果だけのときは結果の見出しに出る
    d.press("Results only");
    assert_eq!(d.center(), Some(Area::Results));
    d.press("Layout and results");
    assert!(d.results().is_open());
    d.press("Collapse Results");
    assert_eq!(d.app().c.s.frame.mid_view(), View::Figure);
    // 広い窓では見せ方に依らず全部並ぶ
    d.h.set_size(super::SIZE);
    d.settle();
    assert_eq!(d.app().areas_ui.tier, Tier::Wide);
    assert!(d.results().is_open());
    assert!(d.app().c.s.frame.folded.is_empty());
}

/// 半分の窓: 下のタブで 1 区画ずつ。レンズデータの値を変えると結果が変わり、構造は左から重ねて出て、外を押すと閉じる。
/// メニューは「☰」の 1 つ。解析を足すと結果に移る。Ctrl+Z で値が戻る
#[test]
fn flow_half_window_works_one_area_at_a_time() {
    let mut d = Drive::sized("half window", open("tests/refs/A0/system.zmx"), HALF);
    assert_eq!(d.app().areas_ui.tier, Tier::One);
    assert_eq!(d.center(), Some(Area::Figure));
    for a in Area::ALL {
        d.inside(&format!("Show {}", a.name()), HALF);
    }
    // メニューから解析を足すと、結果の区画に替わる
    d.menu(&["Analyses"]);
    d.expect("Aberrations", "the menu did not open");
    d.hit(egui::Key::Escape);
    d.add_analysis("Spot");
    assert_eq!(d.center(), Some(Area::Results));
    d.settle_rest();
    d.expect_result("spot");
    let before = d.card_value();
    assert!(before.is_some());
    // 表で厚みを変える
    d.press("Show Tables");
    assert_eq!(d.center(), Some(Area::Table));
    let doc = d.app().c.d.doc.project_now();
    d.press("Surface 2 Thickness");
    d.type_cell("3.21");
    d.settle_rest();
    assert_ne!(d.app().c.d.doc.project_now(), doc);
    d.press("Show Results");
    assert_ne!(d.card_value(), before);
    // 構造は重ねて出る。もう一度押すと閉じ、外を押しても閉じる
    d.press("Show Tree");
    assert_eq!(d.app().areas_ui.drawer, Some(Area::Structure));
    assert_eq!(d.center(), Some(Area::Results));
    d.press("Show Tree");
    assert_eq!(d.app().areas_ui.drawer, None);
    d.press("Show Tree");
    d.click_at(egui::pos2(HALF.x - 60.0, HALF.y - 200.0));
    assert_eq!(d.app().areas_ui.drawer, None);
    d.press("Show Properties");
    assert_eq!(d.center(), Some(Area::Settings));
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle_rest();
    assert_eq!(d.app().c.d.doc.project_now(), doc);
    // 書きかけの値は、キーで区画を替えても・下のタブを押しても入る
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    for (k, x) in [12.5, 13.5].into_iter().enumerate() {
        d.press("Go to Fields");
        d.press("Row 2 y [°]");
        d.h.event(egui::Event::Text(x.to_string()));
        d.h.run_steps(2);
        if k == 0 {
            d.hit(egui::Key::F8);
        } else {
            d.press("Show Results");
        }
        assert_eq!(d.center(), Some(Area::Results));
        let v = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
        assert_eq!(v["fields"]["points"][1][1], x, "{k}");
        d.press("Show Properties");
    }
    // キーで区画を回る・図と結果を行き来する
    d.hit(egui::Key::F6);
    assert_eq!(d.center(), Some(Area::Results));
    d.hit(egui::Key::F8);
    assert_eq!(d.center(), Some(Area::Figure));
    // 別の窓に出した区画のタブは、その窓を前に出すだけ
    d.press("Show Properties");
    d.press("Open Properties in a separate window");
    assert_eq!(d.center(), Some(Area::Figure));
    d.press("Show Properties");
    assert_eq!(d.center(), Some(Area::Figure));
    d.press("Close window");
    d.press("Show Properties");
    assert_eq!(d.center(), Some(Area::Settings));
}

/// 半分の窓で実行を始めると、進みと結果の出る区画に替わる。広い窓で結果をたたんでいれば帯に印
#[test]
fn flow_half_window_shows_the_run() {
    let args = || open("examples/projects/P6_states_focus_group.json");
    let mut d = Drive::sized("half window run", args(), HALF);
    // 変数が無くて回せなければ、設定が出る
    d.hit(egui::Key::F9);
    assert_eq!(d.center(), Some(Area::Settings));
    d.optimize_panel();
    assert_eq!(d.center(), Some(Area::Settings));
    d.hit(egui::Key::F9);
    assert_eq!(d.center(), Some(Area::Results));
    d.expect("Optimize #1", "no result");
    d.h.set_size(super::SIZE);
    d.settle();
    d.press("Collapse Results");
    d.hit(egui::Key::F9);
    assert!(d.app().areas_ui.marks.contains(&Area::Results));
}

/// 携帯の幅: 下のタブが幅に収まり、最後に触った区画から始まる。広げると枠に戻る
#[test]
fn flow_phone_shows_one_area() {
    let mut d = Drive::quiet("phone", open("tests/refs/A0/system.zmx"));
    d.press("Surface 2 Thickness");
    d.h.set_size(PHONE);
    d.settle();
    assert_eq!(d.center(), Some(Area::Table));
    let st = d.app().test_state();
    assert_eq!(st["narrow"], true, "{st}");
    for a in Area::ALL {
        d.inside(&format!("Show {}", a.name()), PHONE);
    }
    for a in [Area::Table, Area::Results, Area::Settings, Area::Figure] {
        d.press(&format!("Show {}", a.name()));
        assert_eq!(d.center(), Some(a));
    }
    d.h.set_size(super::SIZE);
    d.settle();
    let st = d.app().test_state();
    assert_eq!(st["narrow"], false, "{st}");
    assert!(st["tabs"].as_array().unwrap().is_empty(), "{st}");
}

/// 書きかけの値は、並べ方を替えて欄が隠れても入る（F11 で図だけ・F8 で結果だけ・区画をたたむ・見出しで別の区画を広げる・
/// 半分のウィンドウに縮める）。表のセルでも設定の欄でも
#[test]
fn flow_half_typed_value_is_kept_when_its_area_hides() {
    type Hide = (&'static str, egui::Vec2, bool, fn(&mut Drive));
    let cases: [Hide; 8] = [
        ("F11, table", super::SIZE, true, |d| d.hit(egui::Key::F11)),
        ("F11, field", super::SIZE, false, |d| d.hit(egui::Key::F11)),
        ("F11, note", NOTE, true, |d| d.hit(egui::Key::F11)),
        ("fold, table", super::SIZE, true, |d| {
            d.h.state_mut().update(Msg::FoldArea(Area::Table, true));
            d.settle();
        }),
        ("fold, field", NOTE, false, |d| {
            d.h.state_mut().update(Msg::FoldArea(Area::Settings, true));
            d.settle();
        }),
        ("half, table", super::SIZE, true, |d| {
            d.h.state_mut().areas_ui.last = Some(Area::Figure);
            d.h.set_size(HALF);
            d.settle();
        }),
        ("half, field", NOTE, false, |d| {
            d.h.state_mut().areas_ui.last = Some(Area::Figure);
            d.h.set_size(HALF);
            d.settle();
        }),
        ("F8, half", HALF, true, |d| d.hit(egui::Key::F8)),
    ];
    for (what, size, table, hide) in cases {
        let mut d = Drive::sized("half typed", open("tests/refs/A0/system.zmx"), size);
        let one = d.app().areas_ui.tier == Tier::One;
        if one {
            d.press("Show Tables");
        }
        let before = d.app().c.d.doc.project_now();
        if table {
            d.press("Surface 2 Thickness");
        } else {
            d.press("Go to Fields");
            d.press("Row 2 y [°]");
        }
        d.h.event(egui::Event::Text("6.25".into()));
        d.h.run_steps(2);
        assert_eq!(d.app().c.d.doc.project_now(), before, "{what}");
        hide(&mut d);
        let area = if table { Area::Table } else { Area::Settings };
        let placed = d.app().areas_ui.placed.clone().unwrap();
        assert!(!placed.in_main(area), "{what}: {placed:?}");
        let now = d.app().c.d.doc.project_now();
        assert_ne!(now, before, "{what}");
        assert!(now.to_string().contains("6.25"), "{what}");
    }
}

/// 候補から選ぶ欄（ガラス）でも、打った名前で決まってから隠れる
#[test]
fn flow_half_typed_glass_is_kept_when_its_area_hides() {
    for (size, key) in [
        (super::SIZE, egui::Key::F11),
        (NOTE, egui::Key::F11),
        (HALF, egui::Key::F8),
    ] {
        let mut d = Drive::sized("half typed glass", open("tests/refs/A0/system.zmx"), size);
        d.press("Surface 1 Material");
        d.h.event(egui::Event::Text("N-BK7".into()));
        d.h.run_steps(2);
        assert!(!d.doc_text().contains("N-BK7"));
        d.hit(key);
        let placed = d.app().areas_ui.placed.clone().unwrap();
        assert!(!placed.in_main(Area::Table), "{size:?}: {placed:?}");
        assert!(d.doc_text().contains("N-BK7"), "{size:?}");
    }
}

/// 書きかけの値は、欄の行が見える所の外へ送られたら決まる（行が描かれなくなって消えない）
#[test]
fn flow_half_typed_value_survives_scrolling_away() {
    for table in [true, false] {
        let mut d = Drive::sized("scrolled away", open("tests/refs/A0/system.zmx"), NOTE);
        let before = d.app().c.d.doc.project_now();
        let row = if table {
            "Surface 2 Thickness"
        } else {
            d.press("Go to Fields");
            "Row 3 y [°]"
        };
        let at = d.find(row, None).center();
        d.click_at(at);
        d.h.event(egui::Event::Text("6.25".into()));
        d.h.run_steps(2);
        assert_eq!(d.app().c.d.doc.project_now(), before, "{table}");
        let dy = if table { -4000.0 } else { 4000.0 };
        d.wheel(at, egui::vec2(0.0, dy));
        d.settle();
        let now = d.app().c.d.doc.project_now();
        assert!(now.to_string().contains("6.25"), "{table}");
    }
}

/// 半分の窓から広げると、視野の表の列は細くなったプロパティの幅に合わせ直す（右へはみ出さない）
#[test]
fn flow_sheet_columns_refit_when_the_window_grows() {
    let mut d = Drive::sized("columns refit", open("tests/refs/A0/system.zmx"), HALF);
    d.press("Go to Fields");
    let cell = d.find("Row 2 y [°]", None).width();
    d.wide();
    let wide = d.find("Row 2 y [°]", None);
    assert!(
        wide.width() < cell && wide.right() < super::SIZE.x,
        "{wide:?}"
    );
    let weight = d.find("Row 2 Weight", None);
    assert!(weight.right() < super::SIZE.x, "{weight:?}");
}

/// 打ってすぐ（欄がまだ字を受けていないフレームでも）行が隠れる・送られても、別の値にならない: 打った値か元の値
#[test]
fn flow_value_hidden_right_after_typing_is_not_changed_to_another() {
    for row in ["Surface 2 Radius", "Surface 2 Thickness", "Row 2 y [°]"] {
        for (enter, steps) in (0..10).map(|k| (k % 2 == 1, k / 2)) {
            for how in ["F11", "low window", "wheel"] {
                let mut d = Drive::sized("hidden at once", open("tests/refs/A0/system.zmx"), NOTE);
                let field = row.starts_with("Row");
                if field {
                    d.press("Go to Fields");
                }
                let at = d.find(row, None).center();
                d.click_at(at);
                let before = d.doc_text();
                if enter {
                    // 今の値を全部選んで開いてから打つ
                    d.h.key_press(egui::Key::F2);
                    d.h.step();
                }
                for c in ["6", ".", "25"] {
                    d.h.input_mut().events.push(egui::Event::Text(c.into()));
                }
                for _ in 0..steps {
                    d.h.step();
                }
                match how {
                    "F11" => d.h.key_press(egui::Key::F11),
                    "low window" => {
                        d.h.set_size(egui::vec2(1366.0, 300.0));
                    }
                    _ => d.wheel(at, egui::vec2(0.0, if field { 4000.0 } else { -4000.0 })),
                }
                d.settle();
                let now = d.doc_text();
                let what = format!("{row} enter {enter} {steps} {how}");
                assert!(now == before || now.contains("6.25"), "{what}: {now}");
                // 欄が字を受けた後は、打った値で決まるか、欄が開いたまま字が残る
                let open = |d: &Drive| {
                    let typed = by().predicate(|n| n.value().is_some_and(|v| v == "6.25"));
                    d.h.query_all(typed).count() > 0 && d.h.ctx.text_edit_focused()
                };
                assert!(
                    steps < 2 || now.contains("6.25") || open(&d),
                    "{what}: lost"
                );
            }
        }
    }
}

/// ノート: 端の切れたカードでも題のダブルクリックで広がる。表は数行が見える高さで始まり、割ると左右に並ぶ
#[test]
fn flow_notebook_cards_and_tables() {
    let mut d = Drive::new("notebook cards", open("tests/refs/A0/system.zmx"));
    d.h.set_size(NOTE);
    d.settle();
    let spot = d.card_id("spot");
    d.press_near("More actions", "Spot");
    d.press("2×2");
    d.press_near("More actions", "Spot");
    d.press("Move later");
    d.double_click("Spot");
    assert_eq!(d.app().c.d.p.board_ui.big, Some(spot));
    for k in 1..=3 {
        assert!(d.shown(&format!("Surface {k} Radius")), "row {k}");
    }
    d.press("Split the tables in two");
    let role = Some(egui::accesskit::Role::Tab);
    let (l, m) = (d.find("Lens Data", role), d.find("States", role));
    assert!((l.top() - m.top()).abs() < 1.0 && m.left() > l.right());
}

impl Drive {
    /// 図の上の見張る数の名前 `name` と、図の矩形
    fn value_rects(&self, name: &str) -> (egui::Rect, egui::Rect) {
        let at = (self.h.query_all(by().role(egui::accesskit::Role::Label)))
            .find(|n| n.accesskit_node().value().as_deref() == Some(name))
            .and_then(|n| rect_of(&n));
        let fig = self.app().c.d.p.combo_view.fig_rect.expect("the figure");
        (at.expect("the value"), fig)
    }
}

/// 結果の区画が見えていない間は、レイアウトの上（図に重ねない）に焦点距離・F 数・スポットの RMS と変更前との差が出る。見えていれば出ない
#[test]
fn flow_key_values_above_the_layout() {
    let mut d = Drive::new("key values", open("tests/refs/A0/system.zmx"));
    d.wide();
    const RMS: &str = "RMS, field 2";
    let has = |d: &Drive| d.texts().iter().any(|t| t == RMS);
    assert!(!has(&d), "the results are shown");
    d.hit(egui::Key::F11);
    assert!(has(&d), "{:?}", d.texts());
    d.hit(egui::Key::Escape);
    d.h.set_size(NOTE);
    d.settle();
    assert!(!has(&d));
    d.h.state_mut().update(Msg::View(View::Figure));
    d.settle_rest();
    assert!(has(&d));
    let (seen, fig) = d.value_rects(RMS);
    assert!(seen.bottom() <= fig.top(), "{seen:?} over {fig:?}");
    let value = |d: &Drive| {
        let t = d.texts();
        let at = t.iter().position(|t| t == RMS).expect("the RMS");
        (t[at + 1].clone(), t[at + 2].clone())
    };
    let was = value(&d);
    assert!(was.0.ends_with(" µm"), "{was:?}");
    d.press("Surface 2 Thickness");
    d.type_cell("6.5");
    d.settle_rest();
    let now = value(&d);
    assert_ne!(now.0, was.0);
    assert!(now.1.starts_with(['+', '-']), "no change: {now:?}");
    // 差が出ても図は動かない
    assert_eq!(d.value_rects(RMS).1, fig);
    // スポットが誤りの間は、前の結果の RMS を今の値のように出さない
    let id = d.card_id("spot");
    d.h.state_mut().c.d.results.get_mut(&id).unwrap().error = Some("failed".into());
    d.h.run_steps(2);
    assert!(!has(&d) && d.texts().iter().any(|t| t == "Focal length"));
    d.h.state_mut().c.d.results.get_mut(&id).unwrap().error = None;
    // 1 エリアずつの画面でも出る
    d.h.set_size(HALF);
    d.settle();
    d.press("Show Layout");
    assert!(has(&d));
}

/// 「自動で更新」が切で系を変えると、図の上の焦点距離は今の値になる。古いままのスポットの RMS を並べず、古いと書く
/// （前は変える前の RMS が印なしで残った）。F5 で今の値になる
#[test]
fn flow_an_old_rms_is_not_shown_over_the_layout() {
    let mut d = Drive::new("old rms", open("tests/refs/A0/system.zmx"));
    d.h.set_size(NOTE);
    d.settle();
    d.h.state_mut().update(Msg::View(View::Figure));
    d.settle_rest();
    d.h.state_mut().c.s.auto_update = false;
    const OLD: &str = "out of date (F5 computes it)";
    // 名前の隣の値（同じ名前はほかの所にも出る）
    let after = |d: &Drive, k: &str| {
        let t = d.texts();
        let value = |v: &str| v == OLD || v.starts_with(|c: char| c.is_ascii_digit());
        let mut two = t.windows(2);
        two.find(|w| w[0] == k && value(&w[1]))
            .map(|w| w[1].clone())
    };
    let was = (after(&d, "Focal length"), after(&d, "RMS, field 2"));
    assert!(
        was.0.is_some() && was.1.is_some(),
        "{was:?} {:?}",
        d.texts()
    );
    assert_eq!(after(&d, "RMS"), None);
    d.press("Surface 2 Thickness");
    d.type_cell("6.5");
    d.settle_rest();
    assert_ne!(after(&d, "Focal length"), was.0);
    assert_eq!(after(&d, "RMS, field 2"), None);
    assert_eq!(after(&d, "RMS").as_deref(), Some(OLD));
    d.key(egui::Key::F5);
    d.settle_rest();
    let now = after(&d, "RMS, field 2");
    assert!(now.is_some() && now != was.1, "{now:?}");
    assert_eq!(after(&d, "RMS"), None);
}

/// Alt+Enter: 選んだ物のプロパティへ。半分の窓では区画が替わり、もう一度で戻る。広い窓ではたたんでいても開く
#[test]
fn flow_properties_by_key() {
    let mut d = Drive::sized("properties key", open("tests/refs/A0/system.zmx"), HALF);
    let alt = |d: &mut Drive| {
        d.h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::Enter);
        d.settle();
    };
    d.press("Show Tables");
    d.press("Surface 2 Thickness");
    let doc = d.app().c.d.doc.project_now();
    alt(&mut d);
    assert_eq!(d.center(), Some(Area::Settings));
    assert_eq!(d.app().c.settings_shown(), Shown2::Surface(2));
    assert_eq!(d.app().areas_ui.keyed, Some(Area::Settings));
    alt(&mut d);
    assert_eq!(d.center(), Some(Area::Table));
    assert_eq!(d.app().c.d.doc.project_now(), doc);
    // 間にタブで区画を替えたら、前の戻り先は使わない
    alt(&mut d);
    d.press("Show Layout");
    d.press("Show Properties");
    alt(&mut d);
    assert_eq!(d.center(), Some(Area::Figure));
    d.press("Show Tables");
    // 書きかけの値は決めてから移る
    d.press("Surface 2 Thickness");
    d.h.event(egui::Event::Text("6.25".into()));
    d.h.run_steps(2);
    alt(&mut d);
    assert_eq!(d.center(), Some(Area::Settings));
    assert!(d.app().c.d.doc.project_now().to_string().contains("6.25"));
    d.wide();
    d.press("Collapse Properties");
    alt(&mut d);
    let placed = d.app().areas_ui.placed.as_ref().unwrap();
    assert!(placed.settings.is_open());
}

/// 半分の窓の木: 光束の行を押しても木は閉じず、ダブルクリックで計算する光束になる。キーで開いた欄の Esc は欄だけを閉じる
#[test]
fn flow_half_window_tree() {
    let p20 = open("examples/projects/P20_mach_zehnder.json");
    let mut d = Drive::sized("half window tree", p20, HALF);
    d.press("Show Tree");
    d.press_row("Beam arm R");
    assert_eq!(d.app().areas_ui.drawer, Some(Area::Structure));
    d.open_row("Beam arm R");
    assert_eq!(d.app().c.d.doc.gui_view().beam.as_deref(), Some("arm R"));
    d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    d.settle();
    d.hit(egui::Key::Escape);
    assert_eq!(d.app().areas_ui.drawer, Some(Area::Structure));
    // 選択を外す Esc、重ねた木を閉じる Esc
    d.hit(egui::Key::Escape);
    assert!(d.app().c.d.p.sel.is_empty());
    assert_eq!(d.app().areas_ui.drawer, Some(Area::Structure));
    d.hit(egui::Key::Escape);
    assert_eq!(d.app().areas_ui.drawer, None);
}

/// どの幅でも、上の帯と文書のタブの行をつかんで窓を動かせ、上の帯に空きが残る（OS のタイトルバーを使わないとき）
#[test]
fn flow_window_moves_by_the_top_bar_at_every_width() {
    fn asks(d: &mut Drive, events: Vec<egui::Event>) -> Vec<egui::ViewportCommand> {
        let mut out = Vec::new();
        for e in events {
            d.h.event(e);
            d.h.step();
            let root = &d.h.output().viewport_output[&egui::ViewportId::ROOT];
            out.extend(root.commands.iter().cloned());
        }
        out
    }
    let press = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for lang in [i18n::Lang::En, i18n::Lang::Ja] {
        let mut d = Drive::quiet("top bar", open("tests/refs/A0/system.zmx"));
        i18n::set(lang);
        d.h.ctx
            .data_mut(|m| m.insert_temp(crate::app::narrow::desktop_id(), true));
        for w in [640.0, 720.0, 900.0, 1024.0, 1100.0, 1366.0, 1600.0, 1920.0] {
            d.h.set_size(egui::vec2(w, 700.0));
            d.settle();
            // 帯のまん中の高さで、最初のボタンより右の、部品の無い所の一番広い幅（ロゴと字は数えない）
            let y = 24.0;
            let mut taken: Vec<egui::Rangef> =
                (d.h.query_all(by().predicate(|n| n.role() == egui::accesskit::Role::Button)))
                    .map(|n| n.rect())
                    .filter(|r| r.y_range().contains(y) && r.width() < 0.9 * w)
                    .map(|r| r.x_range())
                    .collect();
            taken.sort_by(|a, b| a.min.total_cmp(&b.min));
            let (mut x, mut free) = (taken[0].max, egui::Rangef::new(0.0, 0.0));
            for r in &taken[1..] {
                assert!(r.min >= x - 0.5, "{lang:?} {w}: overlapping {taken:?}");
                if r.min - x > free.span() {
                    free = egui::Rangef::new(x, r.min);
                }
                x = x.max(r.max);
            }
            assert!(x <= w, "{lang:?} {w}: the bar runs out of the window");
            assert!(
                free.span() >= crate::chrome::GRAB,
                "{lang:?} {w}: {taken:?}"
            );
            let at = egui::pos2(free.center(), y);
            let mv = egui::Event::PointerMoved;
            // 空き・ロゴ・メニューのボタンの上・文書のタブの行の「+」の右
            let tabs = d.find("+", None);
            for (what, from) in [
                ("gap", at),
                ("logo", egui::pos2(20.0, y)),
                ("button", egui::pos2(taken[0].center(), y)),
                ("tab row", tabs.right_center() + egui::vec2(8.0, 0.0)),
            ] {
                let to = from + egui::vec2(30.0, 10.0);
                let out = asks(
                    &mut d,
                    vec![mv(from), press(from, true), mv(to), press(to, false)],
                );
                assert!(
                    out.contains(&egui::ViewportCommand::StartDrag),
                    "{lang:?} {w} {what}"
                );
            }
            // ダブルクリックは 1 フレームにまとめる（試験の 1 フレームは長く、別のクリックになる）
            for p in [true, false, true, false] {
                d.h.input_mut().events.push(press(at, p));
            }
            let out = asks(&mut d, vec![mv(at)]);
            assert!(
                out.contains(&egui::ViewportCommand::Maximized(true)),
                "{lang:?} {w}"
            );
        }
        i18n::set(i18n::Lang::En);
    }
}

/// 上の帯が狭くなると、🔍 が消えるより先に実行のボタンが縮む（🔍 はメニューに無い）
#[test]
fn flow_run_button_shrinks_before_the_search_goes() {
    for lang in [i18n::Lang::En, i18n::Lang::Ja] {
        let mut d = Drive::quiet("search stays", open("tests/refs/A0/system.zmx"));
        i18n::set(lang);
        d.h.ctx
            .data_mut(|m| m.insert_temp(crate::app::narrow::desktop_id(), true));
        for kind in [RunKind::Optimize, RunKind::Tolerance, RunKind::Pst] {
            d.h.state_mut().c.d.p.run_kind = kind;
            let (mut long, mut short) = (0, 0);
            for w in (640..=1400).step_by(20) {
                d.h.set_size(egui::vec2(w as f32, 700.0));
                d.h.run_steps(3);
                let run = (d.h.query_all(by().predicate(|n| {
                    n.role() == egui::accesskit::Role::Button
                        && n.label().is_some_and(|l| l.contains("F9"))
                })))
                .map(|n| n.rect())
                .find(|r| r.max.y < 50.0)
                .expect("the run button in the top bar");
                // 縮んだ「▶ F9」は 70 px より狭い
                if run.width() < 70.0 {
                    short += 1;
                    continue;
                }
                long += 1;
                assert!(
                    d.app().palette.anchor.is_some(),
                    "{lang:?} {kind:?} {w}: no search button"
                );
            }
            assert!(long > 0 && short > 0, "{lang:?} {kind:?}: {long} {short}");
        }
        i18n::set(i18n::Lang::En);
    }
}

/// 低い窓の図（名前は選んだ要素だけ）でも、見本 P6 の玉の真ん中を押すとその玉が選ばれる
#[test]
fn flow_low_figure_picks_the_pressed_lens() {
    let p6 = open("examples/projects/P6_states_focus_group.json");
    let mut d = Drive::sized("low figure", p6, egui::vec2(1366.0, 300.0));
    assert!(d.app().c.d.p.combo_view.low(), "[low figure] not low");
    for id in ["L1", "L2", "L3", "L1"] {
        d.select_element(id);
    }
}

/// 測定のワークスペースの光束・光源は、ノートでも半分の窓でも、一覧の行（右クリック）とプロパティの「…」から消せる。
/// Ctrl+Z で戻る。押す先はその窓の中に見えている（[`Drive::inside`]）
#[test]
fn flow_measure_list_removes_in_small_windows() {
    for (name, size) in [("note", NOTE), ("half", HALF)] {
        let mut d = Drive::sized(
            "small measure remove",
            open("examples/projects/P5_triplet_blocks.json"),
            size,
        );
        d.space_key(egui::Key::Num5);
        d.press("+ Beam");
        d.press("+ Light source");
        d.settle_rest();
        let count = |d: &Drive| {
            let p = d.app().c.d.doc.truth_ref();
            (p.beams.len(), p.sources.len())
        };
        assert_eq!(count(&d), (1, 1), "[{name}] added");
        let source = d.app().c.d.doc.truth_ref().sources[0].id.clone();
        // 光源の行（左の一覧）。1 区画ずつの窓では先に一覧の区画（測定）を出す
        if d.app().areas_ui.tier == Tier::One {
            d.press("Show Measure");
        }
        d.inside(&source, size);
        d.right_click(&source);
        d.press_role("Remove", egui::accesskit::Role::Button);
        d.settle_rest();
        assert_eq!(count(&d), (1, 0), "[{name}] the right-click menu");
        d.space_key(egui::Key::Z);
        d.settle_rest();
        assert_eq!(count(&d), (1, 1), "[{name}] undo");
        // プロパティの「…」から
        d.press(&source);
        if d.app().areas_ui.tier == Tier::One {
            d.press("Show Properties");
        }
        d.inside("More for the selected item", size);
        d.press("More for the selected item");
        d.press_role("Remove", egui::accesskit::Role::Button);
        d.settle_rest();
        assert_eq!(count(&d), (1, 0), "[{name}] the menu of the properties");
    }
}

/// 初めの幅の区画で、波長の行を消すボタンが切れずに押せる
#[test]
fn flow_wavelength_rows_have_a_delete_button_in_view() {
    let mut d = Drive::sized(
        "delete a wavelength",
        open("examples/projects/P6_states_focus_group.json"),
        egui::vec2(1280.0, 820.0),
    );
    let n = |d: &Drive| d.app().c.d.doc.truth_ref().wavelengths.len();
    d.press("Go to Wavelengths");
    if n(&d) < 2 {
        d.press_near("+", "Wavelengths");
    }
    let was = n(&d);
    assert!(was > 1, "one wavelength");
    let cell = d.find("Row 1 Wavelengths [µm]", None);
    let marks = d.rects(&named("✖", None));
    let on_row =
        |r: &&egui::Rect| (r.center().y - cell.center().y).abs() < 8.0 && r.left() > cell.right();
    let b = *marks.iter().find(on_row).expect("no delete button");
    // 送らずに、今見えている所を押す
    d.click_at(b.center());
    d.settle();
    assert_eq!(n(&d), was - 1);
}

/// ノート: 部品のパネルの一覧は、横に送らなくても型番と焦点距離の列が全部見える
#[test]
fn flow_notebook_parts_show_the_focal_length() {
    let mut d = Drive::sized("notebook parts", open("tests/refs/A0/system.zmx"), NOTE);
    d.go_to(Area::Structure);
    let mut seen = Vec::new();
    for c in &d.h.output().shapes {
        each_text(&c.shape, &mut |t| {
            let at = t.galley.rect.translate(t.pos.to_vec2());
            seen.push((t.galley.text().to_string(), c.clip_rect.contains_rect(at)));
        });
    }
    for want in ["Part", "Focal length"] {
        let mut on = seen.iter().filter(|x| x.0.starts_with(want));
        assert!(on.any(|x| x.1), "{want}: {seen:?}");
    }
}

/// 物体を「有限」に替えても、下の欄の位置が変わらない（続けて押すと別の欄に当たっていた）
#[test]
fn flow_finite_object_keeps_the_fields_below_in_place() {
    let mut d = Drive::sized(
        "finite object",
        open("examples/projects/P18_swap_two.json"),
        NOTE,
    );
    d.menu(&["System", "Fields"]);
    let below = |d: &mut Drive| d.find("Field type", None).top();
    d.press("Infinity");
    let was = below(&mut d);
    d.press("Finite");
    assert!(d.app().c.d.doc.truth_ref().object_distance.is_some());
    assert_eq!(below(&mut d), was);
}
