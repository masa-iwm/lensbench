//! 結果のボードの画面: カードの大きさ・並べ替え・ボードいっぱいに広げる・閉じる、カードを選ぶと右の設定に設定が出る、
//! 比べる相手はボード全体で 1 つ

use super::*;
use crate::app::board_sets::BoardCmd;
use crate::layout::Conds;
use lensbench_docedit::board::{CardSize, Compare};
use lensbench_docedit::selection::Pick;

const A0: &str = "tests/refs/A0/system.zmx";

impl Drive {
    /// ボードのカードの解析の種類（並びの順）
    pub(super) fn cards(&self) -> Vec<String> {
        let cards = &self.app().c.d.lay.areas.cards;
        cards.iter().map(|p| self.card(p.id).cmd).collect()
    }

    pub(super) fn card(&self, id: u64) -> AnaCfg {
        let cards = &self.app().c.d.lay.areas.cards;
        match cards.iter().find(|p| p.id == id).map(|p| &p.kind) {
            Some(Kind::Analysis(a)) => a.clone(),
            _ => panic!("[{}] no card {id}", self.flow),
        }
    }

    /// 画面の字だけの部品（ラベル）の文字（並びの順）
    pub(super) fn texts(&self) -> Vec<String> {
        let label = egui::accesskit::Role::Label;
        self.h
            .query_all(by().role(label))
            .filter_map(|n| n.accesskit_node().value())
            .collect()
    }

    /// カード title の題の行で、図の見方 item を選ぶ
    pub(super) fn figure_view(&mut self, title: &str, item: &str) {
        self.press_near("Figure view", title);
        self.press(item);
    }

    pub(super) fn card_id(&self, cmd: &str) -> u64 {
        self.app()
            .pane_of(|k| matches!(k, Kind::Analysis(a) if a.cmd == cmd))
            .unwrap_or_else(|| panic!("[{}] no {cmd} card", self.flow))
    }
}

/// カードを 2×2 にする → ☰ で後ろへ → 題をダブルクリックで広げ、もう一度で戻す → 題を別のカードの上へ引いて並べ替え →
/// 閉じる。大きさと並びは作業の保存と文書のボードに残る
#[test]
fn flow_board_arrange_cards() {
    let mut d = Drive::new("board cards", open(A0));
    // 1 区画ずつの画面では、題を押すと設定の区画に替わる（広げるのは「…」から）
    d.side_by_side();
    assert_eq!(d.cards(), ["spot", "mtf", "wavefront"]);
    let spot = d.card_id("spot");
    d.press_near("More actions", "Spot");
    d.press("2×2");
    assert_eq!(d.card(spot).size, CardSize::Large);
    d.press_near("More actions", "Spot");
    d.press("Move later");
    assert_eq!(d.cards(), ["mtf", "spot", "wavefront"]);
    d.double_click("Spot");
    assert_eq!(d.app().c.d.p.board_ui.big, Some(spot));
    assert!(
        !d.shown("Close Wavefront Map"),
        "the other cards are hidden"
    );
    d.double_click("Spot");
    assert_eq!(d.app().c.d.p.board_ui.big, None);
    d.expect("Wavefront Map", "the other cards are back");
    // 題をつまんで、すぐ上のカードの上半分で離す
    d.find("Diffraction MTF", None);
    let [from, to] = ["Spot", "Diffraction MTF"].map(|t| d.rects(&named(t, None))[0].center());
    d.drag(from, to);
    assert_eq!(d.cards(), ["spot", "mtf", "wavefront"], "[drag]");
    d.find("Diffraction MTF", None);
    d.press("Close Diffraction MTF");
    assert_eq!(d.cards(), ["spot", "wavefront"]);
    let ses = ron::to_string(&d.app().c.doc_session()).expect("session");
    let back: crate::app::Session = ron::from_str(&ses).expect("session");
    let kept: Vec<CardSize> = back
        .area_tabs
        .expect("layout")
        .areas
        .cards
        .iter()
        .filter_map(|p| match &p.kind {
            Kind::Analysis(a) => Some(a.size),
            _ => None,
        })
        .collect();
    assert_eq!(kept, [CardSize::Large, CardSize::One]);
    let board = d.app().c.board_now().0;
    assert_eq!(board.cards[0].size, CardSize::Large);
}

/// カードの題を押すと右の設定にその解析の設定が出る → 輪の数・留める・自動を変えるとカードに入り計算し直す →
/// 「システムの設定に戻る」で選びが外れる。カードを閉じると選びも外れる
#[test]
fn flow_board_card_settings() {
    let mut d = Drive::new("card settings", open(A0));
    let spot = d.card_id("spot");
    assert!(!d.shown("Rings"));
    d.press("Spot");
    assert_eq!(d.app().c.d.p.sel.pick(), &Pick::Card(spot));
    d.type_into("Rings", 0, "3");
    let p = d.expect_result("spot");
    assert_eq!(p["rings"], 3, "{p}");
    assert_eq!(
        d.card(spot).args.get("rings").map(String::as_str),
        Some("3")
    );
    // 図の点も 3 リングの光線（1 波長で 3 × 14 本まで）
    let v = d.app().c.d.results[&spot].value.clone().unwrap();
    let pts = v["spot"][0]["points"][0]["points"].as_array().unwrap();
    assert!((1..=42).contains(&pts.len()), "{} points", pts.len());
    let combos = |d: &Drive| d.rects(&named("Field", Some(egui::accesskit::Role::ComboBox)));
    let before = combos(&d).len();
    d.press("Auto");
    assert!(!d.card(spot).live);
    d.press_near("More actions", "Spot");
    d.press_role(
        "Pin the field, wavelength and image plane",
        egui::accesskit::Role::CheckBox,
    );
    assert_eq!(d.card(spot).pin, Some(Conds::default()));
    d.go_to(crate::layout::Area::Settings);
    assert_eq!(
        combos(&d).len(),
        before + 1,
        "the pinned card has its own field"
    );
    // 留めたカードだけ題の行に札が出て、押すと帯に従う
    d.press("Follow the conditions bar");
    assert_eq!(d.card(spot).pin, None);
    assert!(!d.shown("Follow the conditions bar"));
    // カードを替えると右の設定も替わる
    d.press("Diffraction MTF");
    assert!(!d.shown("Rings"));
    d.press("Back to the system properties");
    assert_eq!(d.app().c.d.p.sel.card(), None);
    d.press("Spot");
    d.expect("Rings", "the settings of the spot card");
    d.press("Close Spot");
    assert_eq!(d.app().c.d.p.sel.card(), None);
    assert!(!d.shown("Rings"));
}

/// スポットのカードの「写す」→ CSV を押して、写した文字を返す
fn copy_spot_csv(d: &mut Drive) -> String {
    d.press_near("Copy the result", "Spot");
    let at = d.rects(&named("CSV", None))[0].center();
    d.h.hover_at(at);
    d.h.run_steps(1);
    // 写した文字は押したフレームの出力にだけある
    let mut copied = None;
    for pressed in [true, false] {
        d.h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
        d.h.step();
        let out = &d.h.output().platform_output.commands;
        copied = copied.or_else(|| {
            out.iter().find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t.clone()),
                _ => None,
            })
        });
    }
    copied.expect("nothing copied")
}

/// スポットの図のまま「写す」→ CSV: 視野ごとの値だけが入り、図のために足した点は入らない
#[test]
fn flow_board_copy_spot_values() {
    let mut d = Drive::new("copy spot values", open(A0));
    let spot = d.card_id("spot");
    let v = d.app().c.d.results[&spot].value.clone().unwrap();
    assert!(v["spot"][0]["points"].is_array(), "the figure has points");
    let t = copy_spot_csv(&mut d);
    assert!(t.contains("rms_centroid"), "{t}");
    assert!(!t.contains("points"), "{t}");
}

/// カードの結果の道具は題の行だけ: 印で表に → 「…」から JSON → 印で図に → 「…」から CSV を保存（スポットの点は入らない）。
/// 図の無い解析（基点）は初めから表で、図の印は出ない。見方が 2 つ以上の図は題の行で見方を選ぶ
#[test]
fn flow_board_card_head() {
    let mut d = Drive::new("card head", open(A0));
    let spot = d.card_id("spot");
    d.press_near("Show as a table", "Spot");
    assert_eq!(d.card(spot).view, View::Table);
    assert!(d.texts().iter().any(|t| t == "GEO radius [µm]"));
    d.press_near("More actions", "Spot");
    d.press_role("JSON", egui::accesskit::Role::Button);
    assert_eq!(d.card(spot).view, View::Json);
    d.press_near("Show as a figure", "Spot");
    assert_eq!(d.card(spot).view, View::Figure);
    let file = std::env::temp_dir().join(format!("lb-card-head-{}.csv", std::process::id()));
    crate::files::answer_next(Some(file.clone()));
    d.press_near("More actions", "Spot");
    d.press("Save the result");
    d.press("CSV…");
    let t = std::fs::read_to_string(&file).expect("the saved csv");
    std::fs::remove_file(&file).ok();
    assert!(t.contains("rms_centroid") && !t.contains("points"), "{t}");
    // 図の見せ方の欄は設定に
    d.press("Spot");
    d.type_into("Box width", 0, "40");
    assert_eq!(d.card(spot).fig.spot_bar, 40.0);
    // 見方の選び
    let wave = d.card_id("wavefront");
    d.figure_view("Wavefront Map", "Field 2 (0, 14)");
    assert_eq!(d.card(wave).fig.view, 1);
    // 解析の種類を替えると、見方は先頭から
    d.press("Wavefront Map");
    d.choose("Analysis", 0, "MTF / PSF");
    d.press("Huygens MTF");
    assert_eq!(d.card(wave).cmd, "huygens-mtf");
    assert_eq!(d.card(wave).fig.view, 0);
    // 図の無い解析
    let mut cfg = AnaCfg::new("cardinal");
    cfg.size = CardSize::Large;
    d.h.state_mut().c.msgs.push(Msg::Add(Kind::Analysis(cfg)));
    d.settle();
    d.press("Cardinal points");
    d.go_to(crate::layout::Area::Results);
    let at = d.find_last("Cardinal points").center() + egui::vec2(0.0, 40.0);
    for want in [
        "Effective focal length [mm]",
        "Object side",
        "Focal point [mm]",
    ] {
        // 低い画面では、ボードとカードの中の表を送る
        for _ in 0..16 {
            if d.texts().iter().any(|x| x == want) {
                break;
            }
            d.wheel(at, egui::vec2(0.0, -50.0));
        }
        let t = d.texts();
        assert!(t.iter().any(|x| x == want), "no {want}: {t:?}");
    }
}

/// 留めたカードでも、題を押す・引く所が残る（留めた札と図の見方の選びを先に縮める）
#[test]
fn flow_board_pinned_title_has_room() {
    let mut d = Drive::new("pinned title", open(A0));
    let wave = d.card_id("wavefront");
    for w in [1600.0, 1100.0] {
        d.h.set_size(egui::vec2(w, 800.0));
        for p in d.h.state_mut().c.d.lay.areas.cards.iter_mut() {
            if let Kind::Analysis(a) = &mut p.kind {
                if p.id == wave {
                    a.pin = Some(Default::default());
                }
            }
        }
        d.settle();
        let title = d.find("Wavefront Map", None);
        assert!(title.width() >= 60.0, "{w}: {title:?}");
        // 題・札・見方の選びは、閉じるボタンと同じ高さに並ぶ
        let y = d.find("Close Wavefront Map", None).center().y;
        for name in ["Wavefront Map", "Follow the conditions bar", "Figure view"] {
            let r = d.find(name, None);
            assert!((r.center().y - y).abs() < 2.0, "{w}: {name} {r:?}, {y}");
        }
    }
}

/// 設定をファイルから読む: 答えはメニューを閉じた後に届く（直す前は捨てていた）
#[test]
fn flow_card_loads_settings_after_the_menu_closes() {
    let mut d = Drive::new("load settings", open(A0));
    let spot = d.card_id("spot");
    let file = std::env::temp_dir().join(format!("lb-card-load-{}.json", std::process::id()));
    std::fs::write(&file, r#"{"rings": 5}"#).unwrap();
    crate::files::answer_after(Some(file.clone()), Duration::from_millis(300));
    d.press_near("More actions", "Spot");
    d.press("Load the settings from a file…");
    let t0 = Instant::now();
    while d.card(spot).args.get("rings").map(String::as_str) != Some("5") {
        assert!(t0.elapsed() < Duration::from_secs(20), "not loaded");
        d.settle();
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::remove_file(&file).ok();
}

/// 比較の基準: 最初は変更前（値を変えると前の結果を図に重ねる）。「なし」にすると重ねず、保存にも残る
#[test]
fn flow_board_baseline_before() {
    let mut d = Drive::new("baseline", open(A0));
    let spot = d.card_id("spot");
    assert_eq!(d.app().c.d.p.board.compare, Compare::Before);
    d.h.state_mut()
        .c
        .d
        .doc
        .edit_truth(|p| p.aperture.value *= 0.7);
    let t0 = Instant::now();
    while d.app().c.d.results[&spot].prev.is_none() {
        assert!(t0.elapsed() < Duration::from_secs(20), "no new result");
        d.settle();
        std::thread::sleep(Duration::from_millis(20));
    }
    d.go_to(crate::layout::Area::Results);
    // RMS の横の、変える前との差（狭いカードでは「RMS」の字が付かない）
    let hint = |d: &Drive| {
        let t = d.texts();
        let v =
            d.app().c.d.results[&spot].value.as_ref().unwrap()["spot"][0]["rms_centroid"].clone();
        let r = lensbench_core::text::fmt_sig(v.as_f64().unwrap() * 1e3, 3);
        let rms = |t: &String| *t == format!("{r} µm") || t.ends_with(&format!(" {r} µm"));
        let at = t.iter().position(rms).expect("the RMS");
        t.get(at + 1).is_some_and(|x| x.starts_with('-'))
    };
    assert!(hint(&d), "no change of the RMS");
    d.choose("Baseline", 0, "None");
    assert_eq!(d.app().c.d.p.board.compare, Compare::Off);
    assert!(!hint(&d), "still compared");
    assert_eq!(d.app().c.board_now().0.to_value()["compare"], false);
}

/// 2 つの文書を開いて、ボードの「比べる相手」を選ぶ → どのカードも相手の文書でも計算する → 「なし」で外れる
#[test]
fn flow_board_compare() {
    let mut d = Drive::new("board compare", open(A0));
    let first = d.app().c.d.id;
    let p5 = root().join("examples/projects/P5_triplet_blocks.json");
    crate::files::answer_next(Some(p5));
    d.menu(&["File", "Open… (Ctrl+O)"]);
    assert_ne!(d.app().c.d.id, first, "a new tab");
    d.choose("Baseline", 0, "system.zmx");
    assert_eq!(d.app().c.d.p.board.compare, Compare::Doc(first));
    let t0 = Instant::now();
    loop {
        d.settle();
        let r = &d.app().c.d.results;
        let done = ["spot", "mtf", "wavefront"].iter().all(|c| {
            let r = r.get(&d.card_id(c)).and_then(|r| r.cmp.as_ref());
            r.is_some_and(|c| c.value.is_some() || c.error.is_some())
        });
        if done {
            break;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(30),
            "no compared results"
        );
    }
    // 相手の点（`points_other`）と差も、写した表には入らない
    let t = copy_spot_csv(&mut d);
    assert!(t.contains("rms_centroid_other"), "{t}");
    assert!(!t.contains("points"), "{t}");
    d.choose("Baseline", 0, "None");
    assert_eq!(d.app().c.d.p.board.compare, Compare::Off);
}

/// 「設定」のパネルを別の窓に出してからカードの題を押す → その窓に設定が出て（本体に 2 枚目を足さない）、変えるとカードに入る
#[test]
fn flow_board_settings_in_a_window() {
    let mut d = Drive::new("card settings window", open(A0));
    // 試験の別の窓は本体の中に出るので、狭い画面ではカードにかぶる
    d.wide();
    let spot = d.card_id("spot");
    let set = d
        .app()
        .pane_of(|k| matches!(k, Kind::Settings))
        .expect("the settings panel");
    d.h.state_mut().c.msgs.push(Msg::ToWindow(set, None));
    d.settle();
    d.press("Spot");
    let l = &d.app().c.d.lay;
    assert!(l.away().any(|p| p.id == set));
    assert!(!l.areas.tabs().any(|p| matches!(p.kind, Kind::Settings)));
    d.type_into("Rings", 0, "3");
    assert_eq!(
        d.card(spot).args.get("rings").map(String::as_str),
        Some("3")
    );
    assert_eq!(d.expect_result("spot")["rings"], 3);
}

impl Drive {
    /// 今のシステムを名前 name の控えに残す
    pub(super) fn keep_as(&mut self, name: &str) {
        self.press("Baseline");
        self.press("Keep the current system…");
        self.type_into("Name to save", 0, name);
    }

    /// 解析 cmd の結果が、相手の結果と同じになるまで待つ（同じ系どうし）。その結果
    fn compared_same(&mut self, cmd: &str) -> Value {
        let t0 = Instant::now();
        loop {
            // 組み直しと頼み直しが終わってから
            for _ in 0..5 {
                self.settle();
                std::thread::sleep(Duration::from_millis(20));
            }
            let (mine, theirs) = self.compared(cmd);
            if mine == theirs {
                return mine;
            }
            let late = t0.elapsed() > Duration::from_secs(20);
            assert!(!late, "[{}] the same system differs", self.flow);
        }
    }

    /// カード cmd の、今の系と比べた相手の結果が届くまで回す
    pub(super) fn compared(&mut self, cmd: &str) -> (Value, Value) {
        let t0 = Instant::now();
        loop {
            self.settle();
            let r = self.app().c.d.results.get(&self.card_id(cmd));
            let idle = r.filter(|r| r.inflight == 0);
            let cmp = idle.and_then(|r| r.cmp.as_ref()).filter(|c| !c.inflight);
            if let Some(v) = cmp.and_then(|c| c.value.clone()) {
                return (idle.and_then(|r| r.value.clone()).unwrap(), v);
            }
            assert!(
                t0.elapsed() < Duration::from_secs(30),
                "no compared {cmd}: {}; kept: {:?}",
                self.app().test_state(),
                (self.app().c.others.iter())
                    .map(|d| (&d.status.text, &d.status_err, d.sys_gen))
                    .collect::<Vec<_>>()
            );
        }
    }
}

/// カードの組: 設定を変えたカードを ☰ から組に残す → 最初の組に替える → 残した組のカードを後ろに足すと設定も戻る →
/// 今のカードを組に残して呼び出す → 組を消す。文書を替えても使える
#[test]
fn flow_board_card_sets() {
    let mut d = Drive::new("card sets", open(A0));
    assert_eq!(d.cards(), ["spot", "mtf", "wavefront"]);
    d.press("Spot");
    d.type_into("Rings", 0, "2");
    d.press_near("More actions", "Spot");
    d.press("Save as a card set…");
    d.type_into("Name to save", 0, "two rings");
    assert_eq!(d.app().c.s.board_sets.len(), 1);
    d.press("Card sets");
    d.press("Afocal");
    assert_eq!(d.cards(), ["wavefront", "zernike", "footprint"]);
    d.press("Card sets");
    d.press("Add the cards of two rings");
    assert_eq!(d.cards(), ["wavefront", "zernike", "footprint", "spot"]);
    let spot = d.card_id("spot");
    assert_eq!(
        d.card(spot).args.get("rings").map(String::as_str),
        Some("2")
    );
    assert_eq!(d.expect_result("spot")["rings"], 2);
    d.press("Card sets");
    d.press("Save these cards as a set…");
    d.type_into("Name to save", 0, "all four");
    d.press("Card sets");
    d.press("Imaging ●");
    assert_eq!(d.cards(), ["spot", "mtf", "wavefront"]);
    d.press("Card sets");
    d.press("all four");
    assert_eq!(d.cards(), ["wavefront", "zernike", "footprint", "spot"]);
    d.press("Card sets");
    d.press("Delete two rings");
    let names: Vec<&str> = (d.app().c.s.board_sets.iter())
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["all four"]);
}

/// 控え: 今のシステムを控えに残す（比べる相手になる）→ 面の厚さを変えると、変える前の値と比べる → 保存していない変更の印が付く →
/// 控えはタブにならない → 別のタブに替えて戻っても比べる → 控えを消すと「なし」に戻る
#[test]
fn flow_board_keep_and_compare() {
    let mut d = Drive::new("keep", open(A0));
    let tabs = d.app().c.doc_count();
    d.keep_as("start");
    let kept = Compare::Keep("start".into());
    assert_eq!(d.app().c.d.p.board.compare, kept);
    let (mine, before) = d.compared("spot");
    assert_eq!(mine, before, "the same system");
    assert_eq!(d.app().c.doc_count(), tabs, "a kept system is not a tab");
    let id = d.app().c.d.id;
    assert!(d.app().c.doc_label(id).unwrap().1, "not marked as changed");
    // 絞りを変える: 自分の結果だけが変わる
    d.h.state_mut().c.d.doc.edit_truth(|p| {
        p.aperture.value *= 0.7;
    });
    let t0 = Instant::now();
    loop {
        let (mine, theirs) = d.compared("spot");
        assert_eq!(theirs, before, "the kept system moved");
        if mine != before {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(30), "no new result");
    }
    // スポットのカードに、控えの値と差が並ぶ
    d.settle();
    for t in ["This document", "Difference", "Field 1 (0, 0) · RMS radius"] {
        assert!(d.texts().iter().any(|x| x == t), "{t}: {:?}", d.texts());
    }
    // 控えと比べている文書を裏に回しても、戻っても、そのまま比べる。作業の保存にも残る
    d.menu(&["File", "New tab (Ctrl+T)"]);
    d.settle();
    assert_ne!(d.app().c.d.id, id);
    assert_eq!(d.app().c.doc_count(), tabs + 1);
    d.h.state_mut().c.switch_doc(id);
    assert_eq!(d.compared("spot").1, before);
    let ses = d.h.state_mut().c.all_sessions();
    assert_eq!(
        ses.others.len(),
        1,
        "the kept system must not be saved as a tab"
    );
    d.press("Baseline");
    d.press("Delete start");
    d.settle();
    assert_eq!(d.app().c.d.p.board.compare, Compare::Before);
    assert!(d.app().c.d.p.board.keeps.is_empty());
    let kept = d.app().c.others.iter().any(|d| d.kept.is_some());
    assert!(!kept, "the kept system still runs");
}

/// 「自動で更新」を切って状態を替えても、カードと比べる控えの結果は替える前の状態のまま（同じ系なので差が出ない）。
/// 控えに無い状態で比べるときは、カードに断りを出す
#[test]
fn flow_board_keep_follows_the_built_state() {
    let mut d = Drive::quiet(
        "keep state",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    d.add_analysis("Spot");
    d.keep_as("start");
    let state = |d: &mut Drive, s: &str| {
        d.h.state_mut()
            .c
            .apply_fig(crate::combo::FigAct::State(Some(s.into())));
        d.settle();
    };
    state(&mut d, "tele");
    let tele = d.compared_same("spot");
    d.h.state_mut().c.s.auto_update = false;
    state(&mut d, "wide");
    assert_eq!(d.compared_same("spot"), tele, "[keep state] auto off");
    d.h.state_mut().c.s.auto_update = true;
    state(&mut d, "mid");
    assert_ne!(d.compared_same("spot"), tele, "[keep state] auto on");
    assert_eq!(d.app().c.kept_note(), None);

    d.h.state_mut()
        .c
        .apply_fig(crate::combo::FigAct::Doc(Ok(vec![
            lensbench_project::doc_ops::DocOp::AddState {
                state: "new".into(),
                from: None,
                after: None,
            },
        ])));
    d.settle();
    state(&mut d, "new");
    d.compared("spot");
    d.settle();
    let note = d.app().c.kept_note().expect("a note on the missing state");
    assert!(note.contains("start") && note.contains("new"), "{note}");
    let f = by().predicate(move |n| n.value().is_some_and(|v| v == note));
    assert!(
        d.h.query_all(f).next().is_some(),
        "the note is not on the card"
    );
}

/// 自分の系だけを変えたとき、変わっていない控えは計算し直さず手元の結果で重ねる。横軸（MTF の周波数）が変わったときは、
/// 値を変えるのが止まってから今の横軸で計算し直す
#[test]
fn flow_board_keep_reuses_its_result() {
    let mut d = Drive::new("keep reuse", open(A0));
    d.keep_as("start");
    let gen = |d: &Drive, cmd: &str| {
        let r = &d.app().c.d.results[&d.card_id(cmd)];
        (r.gen, r.cmp.as_ref().map(|c| c.gen))
    };
    d.compared("spot");
    d.compared("mtf");
    let before = gen(&d, "spot");
    d.h.state_mut().c.d.doc.edit_truth(|p| {
        p.aperture.value *= 0.7;
    });
    // 今の周波数のどれにも、相手の同じ周波数の点がある
    let on_axis = |mine: &Value, theirs: &Value| {
        let f = |v: &Value| -> Vec<f64> {
            serde_json::from_value(v["mtf"][1]["freqs"].clone()).unwrap()
        };
        let (a, b) = (f(mine), f(theirs));
        let near = lensbench_analysis::compare::NEAR * a.last().unwrap();
        (a.iter()).all(|x| b.iter().any(|y| (x - y).abs() <= near))
    };
    let t0 = Instant::now();
    loop {
        d.compared("spot");
        let (mine, theirs) = d.compared("mtf");
        let moved = gen(&d, "spot").0 != before.0;
        if moved && mine != theirs && on_axis(&mine, &theirs) {
            break;
        }
        let late = t0.elapsed() > Duration::from_secs(30);
        assert!(!late, "the kept MTF is not on the axis of the document");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(gen(&d, "spot").1, before.1, "the kept spot ran again");
}

/// 横軸を合わせる計算（重い）は、値を変えた直後には頼まない。頼んで待つ間に自分の結果が変わっても、届いてすぐ次を頼まない
#[test]
fn flow_board_keep_waits_to_align() {
    let mut d = Drive::new("keep wait", open(A0));
    d.keep_as("start");
    d.compared("mtf");
    d.settle_rest();
    let id = d.card_id("mtf");
    let step_until = |d: &mut Drive, what: &str, f: &dyn Fn(&CardRes) -> bool| {
        let t0 = Instant::now();
        while !f(&d.app().c.d.results[&id]) {
            assert!(t0.elapsed() < Duration::from_secs(30), "no {what}");
            d.h.step();
        }
    };
    let gens = |d: &Drive| {
        let r = &d.app().c.d.results[&id];
        (r.gen, r.cmp.as_ref().unwrap().gen)
    };
    let before = gens(&d);
    d.h.state_mut().c.d.doc.edit_truth(|p| {
        p.aperture.value *= 0.7;
    });
    step_until(&mut d, "new result", &|r| {
        r.gen != before.0 && r.inflight == 0
    });
    let c = d.app().c.d.results[&id].cmp.as_ref().unwrap();
    assert!(!c.inflight, "aligned at once");
    assert_eq!(c.gen, before.1);
    // 止まったので頼んだ: 待つ間に自分の結果が（横軸も）変わったことにする
    step_until(&mut d, "request on the new axis", &|r| {
        r.cmp.as_ref().is_some_and(|c| c.inflight)
    });
    let r = d.h.state_mut().c.d.results.get_mut(&id).unwrap();
    let asked = r.gen;
    r.gen += 1;
    for m in r.value.as_mut().unwrap()["mtf"].as_array_mut().unwrap() {
        for x in m["freqs"].as_array_mut().unwrap() {
            *x = json!(x.as_f64().unwrap() * 1.1);
        }
    }
    step_until(&mut d, "reply", &|r| {
        r.cmp.as_ref().is_some_and(|c| !c.inflight)
    });
    let c = d.app().c.d.results[&id].cmp.as_ref().unwrap();
    assert_eq!(c.extra.as_ref().unwrap().0, asked, "aligned again at once");
    // 止まるとそろう。その後、横軸の動かない変更では頼み直さない
    let done = |r: &CardRes| {
        let c = r.cmp.as_ref().unwrap();
        !c.inflight && c.key.is_some_and(|k| k.1 == r.gen) && c.aligned.is_some()
    };
    step_until(&mut d, "aligned result", &done);
    let theirs = gens(&d).1;
    let c = &mut d.h.state_mut().c;
    c.d.results.get_mut(&id).unwrap().gen += 1;
    step_until(&mut d, "settled comparison", &done);
    assert_eq!(gens(&d).1, theirs, "computed again on the same axis");
}

/// 横軸を合わせる計算を待つ間に自分の系を変えると、その計算は取り下げ、手元の結果で比べたまま新しい横軸にそろえ直す。
/// 比べるのをやめても取り下げ、また比べると結果が出る
#[test]
fn flow_board_keep_withdraws_an_old_alignment() {
    let mut d = Drive::new("keep withdraw", open(A0));
    d.keep_as("start");
    d.compared("mtf");
    d.settle_rest();
    let id = d.card_id("mtf");
    let step_until = |d: &mut Drive, what: &str, f: &dyn Fn(&Drive) -> bool| {
        let t0 = Instant::now();
        while !f(d) {
            assert!(t0.elapsed() < Duration::from_secs(30), "no {what}");
            d.h.step();
        }
    };
    let cmp = |d: &Drive, f: &dyn Fn(&lensbench_gui_model::doc_core::CmpRes) -> bool| {
        (d.app().c.d.results[&id].cmp.as_ref()).is_some_and(f)
    };
    let close = |d: &mut Drive, k: f64| {
        d.h.state_mut().c.d.doc.edit_truth(|p| {
            p.aperture.value *= k;
        });
    };
    let asked = |d: &Drive| cmp(d, &|c| c.inflight && c.aligned.is_some());
    // 待っている頼みは、取り下げたか、今の系で頼んだもの
    let not_old = |d: &Drive| {
        let now = d.app().c.d.lanes.main.gen();
        cmp(d, &|c| !c.inflight || c.withdrawn || c.asked == now)
    };
    close(&mut d, 0.7);
    step_until(&mut d, "request on the new axis", &asked);
    let gen = d.app().c.d.lanes.main.gen();
    close(&mut d, 0.8);
    step_until(&mut d, "change of the system", &|d| {
        d.app().c.d.lanes.main.gen() != gen
    });
    d.h.step();
    assert!(not_old(&d), "the old alignment still runs");
    assert!(cmp(&d, &|c| c.value.is_some()), "the held result is gone");
    step_until(&mut d, "aligned result", &|d| {
        assert!(not_old(d), "the old alignment still runs");
        let r = &d.app().c.d.results[&id];
        r.inflight == 0
            && !d.app().c.d.rerun_waits()
            && cmp(d, &|c| {
                !c.inflight && c.key.is_some_and(|k| k.1 == r.gen) && c.aligned.is_some()
            })
    });
    // 比べるのをやめた
    close(&mut d, 0.8);
    step_until(&mut d, "request on the new axis", &asked);
    let kept = d.app().c.d.p.board.compare.clone();
    d.h.state_mut().c.msgs.push(Msg::SetCompare(Compare::Off));
    d.h.run_steps(2);
    assert!(
        cmp(&d, &|c| !c.inflight || c.withdrawn),
        "still runs with no baseline"
    );
    d.h.state_mut().c.msgs.push(Msg::SetCompare(kept));
    d.settle_rest();
    d.compared("mtf");
}

/// 控えの既定の名前は、途中の控えを消した後も残っている控えと重ならない
#[test]
fn flow_board_keep_names_do_not_collide() {
    let mut d = Drive::quiet("keep names", open(A0));
    let names = |d: &Drive| -> Vec<String> {
        let keeps = &d.app().c.d.p.board.keeps;
        keeps.iter().map(|k| k.name.clone()).collect()
    };
    let keep = |d: &mut Drive| {
        d.press("Baseline");
        d.press("Keep the current system…");
        d.h.key_press(egui::Key::Enter);
        d.settle();
    };
    keep(&mut d);
    keep(&mut d);
    assert_eq!(names(&d), ["Kept 1", "Kept 2"]);
    let drop = BoardCmd::DropKeep("Kept 1".into());
    d.h.state_mut().c.msgs.push(Msg::Board(drop));
    d.settle();
    keep(&mut d);
    let mut now = names(&d);
    now.sort();
    assert_eq!(now, ["Kept 1", "Kept 2"]);
}

/// 「このタブに開く」・新規で替えた文書を元に戻すと、保存していない控えと比べる相手も戻る
#[test]
fn flow_board_keeps_come_back_with_undo() {
    let mut d = Drive::quiet("keep undo", open(A0));
    d.add_analysis("Spot");
    d.keep_as("start");
    let (_, before) = d.compared("spot");
    let kept = Compare::Keep("start".into());
    for new in [true, false] {
        if new {
            d.h.state_mut().c.msgs.push(Msg::New);
        } else {
            let p5 = root().join("examples/projects/P5_triplet_blocks.json");
            crate::files::answer_next(Some(p5));
            d.menu(&["File", "Open in this tab…"]);
        }
        d.settle();
        let p = &d.app().c.d.p;
        assert!(p.board.keeps.is_empty() && !p.keeps_unsaved, "{new}");
        d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
        d.settle();
        let p = &d.app().c.d.p;
        assert_eq!((&p.board.compare, p.keeps_unsaved), (&kept, true), "{new}");
        assert_eq!(p.board.keeps.len(), 1);
        assert_eq!(d.compared("spot").1, before, "{new}");
    }
}

/// ボードとレポートの並び: カードを文書の並びの解析にする（ほかの節はそのまま）→ 組を替えてから、並びの解析をカードに戻す
#[test]
fn flow_board_and_the_report_order() {
    let mut d = Drive::new("board report", open(A0));
    d.press("Card sets");
    d.press("Use the cards in the system report");
    let l = d.app().c.d.p.report.clone().expect("a report order");
    let v = l.to_value().to_string();
    for c in ["spot", "mtf", "wavefront"] {
        assert!(v.contains(&format!("\"{c}\"")), "{v}");
    }
    d.press("Card sets");
    d.press("Afocal");
    d.press("Card sets");
    d.press("Show the report analyses as cards");
    assert_eq!(d.cards(), ["spot", "mtf", "wavefront"]);
}

/// ファイルを開くと、最初の組のままのボードは系の種類に合う組になる（干渉計は光束の名前も入る）。自分で並べたボードはそのまま
#[test]
fn flow_board_fits_the_kind_of_system() {
    let p20 = root().join("examples/projects/P20_mach_zehnder.json");
    let mut d = Drive::new("fitting set", open(A0));
    crate::files::answer_next(Some(p20.clone()));
    d.menu(&["File", "Open in this tab…"]);
    assert_eq!(d.cards(), ["interference", "wavefront", "zernike"]);
    let v = d.result("interference").and_then(|r| r.1).cloned();
    assert!(v.is_some(), "{}", d.app().test_state());
    d.press("Close Wavefront Map");
    crate::files::answer_next(Some(root().join(A0)));
    d.menu(&["File", "Open in this tab…"]);
    assert_eq!(d.cards(), ["interference", "zernike"]);
}

/// 図の凡例を押すと、その系列が隠れて凡例には残り、もう一度で戻る。カーソルの値は図の上だけに出る
#[test]
fn flow_figure_legend_hides_a_curve() {
    use egui::accesskit::{Role, Toggled};
    let mut d = Drive::new("figure legend", open(A0));
    d.add_analysis("MTF vs field");
    let names = |d: &Drive| -> Vec<(String, bool)> {
        let is = by().predicate(|n| {
            n.role() == Role::CheckBox && n.label().is_some_and(|l| l.contains("cycles/mm"))
        });
        let one = |n: egui_kittest::Node<'_>| {
            let node = n.accesskit_node();
            let on = node.toggled() == Some(Toggled::True);
            (node.label().unwrap_or_default(), on)
        };
        d.h.query_all(is).map(one).collect()
    };
    let all = names(&d);
    assert!(all.len() > 1 && all.iter().all(|n| n.1), "{all:?}");
    d.press(&all[0].0);
    let now = names(&d);
    assert_eq!(now.len(), all.len());
    assert!(!now[0].1 && now[1..].iter().all(|n| n.1), "{now:?}");
    d.press(&all[0].0);
    assert_eq!(names(&d), all);
}

/// 控えに戻す: 比較の基準の欄の「戻す」で、控えたときのシステムになる。元に戻す 1 段で、控えも比べる相手も残る
#[test]
fn flow_go_back_to_a_kept_system() {
    let p5 = "examples/projects/P5_triplet_blocks.json";
    let mut d = Drive::new("go back to keep", open(p5));
    d.add_analysis("Spot");
    d.keep_as("start");
    let doc = |d: &Drive| d.app().c.d.doc.truth_ref().clone();
    let start = doc(&d);
    for id in d.view_ids().iter().take(2) {
        d.select_element(id);
        d.type_into("Gap after", 0, "7");
    }
    let changed = doc(&d);
    assert!(changed != start);
    let steps = d.app().c.undo_list(true).len();
    d.press("Baseline");
    d.press("Go back to start");
    assert!(doc(&d) == start, "[go back] not the kept system");
    assert_eq!(d.app().c.undo_list(true).len(), steps + 1);
    let board = &d.app().c.d.p.board;
    assert_eq!(board.compare, Compare::Keep("start".into()));
    assert_eq!(board.keeps.len(), 1);
    // 結果も戻ったシステムの物
    d.compared_same("spot");
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(
        doc(&d) == changed,
        "[go back] one undo does not bring it back"
    );
    // メニューからも。同じシステムのときに戻しても段は増えない
    for _ in 0..2 {
        let back = d
            .app()
            .c
            .menu_msg(lensbench_gui_model::menu::Cmd::RestoreKeep("start".into()));
        d.h.state_mut().c.msgs.push(back);
        d.settle();
        assert!(doc(&d) == start);
        assert_eq!(d.app().c.undo_list(true).len(), steps + 1);
    }
}

/// 組んでいない変更が残っていても（組み直しを待っている）、系が組めなくなっていても、控えに戻る。書き終えていない値と
/// 続きの像面合わせは、戻した後の文書に入らない
#[test]
fn flow_go_back_from_an_unbuilt_system() {
    let p5 = "examples/projects/P5_triplet_blocks.json";
    let air = json!([{"op": "set_air", "after": "L2", "fields": {"t": 9.0}}]);
    let glass = json!([{"op": "set_block", "block": "L2", "fields": {"source": {"surfaces": [
        {"radius": 20.0, "t": 3.0, "medium": "NO-SUCH-GLASS"}, {"radius": -20.0}]}}}]);
    for (auto, op) in [(false, &air), (false, &glass), (true, &glass)] {
        let at = format!("auto {auto}, {op}");
        let mut d = Drive::quiet("go back unbuilt", open(p5));
        d.settle_rest();
        d.keep_as("start");
        let doc = |d: &Drive| d.app().c.d.doc.truth_ref().clone();
        let start = doc(&d);
        let c = &mut d.h.state_mut().c;
        c.d.hold_build = !auto;
        let ops: Vec<lensbench_project::doc_ops::DocOp> =
            serde_json::from_value(op.clone()).unwrap();
        c.apply_doc_ops(&ops).unwrap();
        d.settle();
        d.settle_rest();
        let changed = doc(&d);
        assert!(changed != start, "{at}");
        let steps = d.app().c.undo_list(true).len();
        let c = &mut d.h.state_mut().c;
        assert!(!c.d.rows_current(), "{at}");
        c.d.pending_set.insert("L2_air.t".into(), 3.0);
        // 面の表・状態の表で打って、組み直しを待つ値
        let held = lens_data::Act::Edit {
            j: 1,
            col: lens_data::Col::R,
            value: json!(33.0),
        };
        assert!(c.hold_rows(&held), "{at}");
        let late = lensbench_gui_model::state_table::McEdit::AddState {
            name: "late".into(),
            from: None,
            after: None,
        };
        c.d.p.states.pending.push(late);
        c.d.doc.refocus = Some(lensbench_gui_model::refocus::Refocus::Asked);
        c.msgs
            .push(Msg::Board(BoardCmd::RestoreKeep("start".into())));
        d.settle();
        d.settle_rest();
        assert!(doc(&d) == start, "{at}: {}", d.app().c.d.status.text);
        assert_eq!(d.app().c.undo_list(true).len(), steps + 1, "{at}");
        let c = &mut d.h.state_mut().c;
        assert!(
            c.d.rows_current() && !c.setting(),
            "{at}: {}",
            c.d.status.text
        );
        // 待つのは控えに戻すところまで。元に戻した後は組み、組めなければ次の段へ
        c.d.hold_build = false;
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
        d.settle_rest();
        // 組めないと分かっている段は、元に戻すで飛ばす（壊す前に着く）。まだ組んでいない段では止まり、理由を出す
        let known = op == &glass && auto;
        let want = if known { &start } else { &changed };
        assert_eq!(d.app().c.d.status.error, op == &glass && !auto, "{at}");
        assert!(doc(&d) == *want, "{at}: undo {}", d.app().c.d.status.text);
    }
}

/// スポットの枠の下は「RMS radius」（狭ければ「RMS」）と書き、乗せると半径の意味と回折の話が出る
#[test]
fn flow_spot_radius_says_what_it_is() {
    let mut d = Drive::new("spot radius", open(A0));
    d.add_analysis("Spot");
    d.settle();
    let label = (d.texts().into_iter())
        .find(|t| t.starts_with("RMS ") && t.ends_with(" µm"))
        .expect("no RMS radius below the spot");
    let at = d.h.get_all_by_label(&label).next().unwrap().rect().center();
    d.h.hover_at(at);
    d.h.run_steps(60);
    assert!(d
        .texts()
        .iter()
        .any(|t| t.contains("a radius, not a diameter")));
}

/// 視野が 4 つのスポットでも、枠の下の RMS は折り返さず、数までカードの中に見える（直す前は「RMS radius」が枠
/// より広く、数が次の行に折り返してカードの下で切れた）
#[test]
fn flow_spot_radius_is_readable_in_every_box() {
    let mut d = Drive::new("spot radius width", open(A0));
    d.add_analysis("Spot");
    d.settle_rest();
    let spot = d.card_id("spot");
    let mut bad = Vec::new();
    for lang in [i18n::Lang::En, i18n::Lang::Ja] {
        i18n::set(lang);
        for (w, h) in [(1600.0, 860.0), (1200.0, 860.0), (1024.0, 600.0)] {
            d.h.set_size(egui::vec2(w, h));
            // 大きさを変えるとカードの並びが変わり、送った所が別のカードになる
            d.h.state_mut().c.msgs.push(Msg::Focus(spot));
            d.settle_rest();
            let v = d.result("spot").and_then(|r| r.1).expect("the spot");
            // どの書き方でも最後は「数 単位」
            let ends: Vec<String> = (v["spot"].as_array().unwrap().iter())
                .map(|f| {
                    let r = f["rms_centroid"].as_f64().unwrap() * 1e3;
                    format!("{} µm", lensbench_core::text::fmt_sig(r, 3))
                })
                .collect();
            assert_eq!(ends.len(), 4);
            let mut seen = Vec::new();
            for c in &d.h.output().shapes {
                each_text(&c.shape, &mut |t| {
                    let text = t.galley.text();
                    if ends
                        .iter()
                        .any(|e| text == e || text.ends_with(&format!(" {e}")))
                    {
                        let r = t.galley.rect.translate(t.pos.to_vec2());
                        let whole =
                            t.galley.rows.len() == 1 && c.clip_rect.expand(1.0).contains_rect(r);
                        seen.push((text.to_string(), whole, r, c.clip_rect));
                    }
                });
            }
            for e in &ends {
                if !seen.iter().any(|s| s.1 && s.0.ends_with(e.as_str())) {
                    bad.push(format!("{lang:?} {w}x{h}: {e}: {seen:?}"));
                }
            }
            // 「RMS 半径」と書けない幅では、何の数かを枠の並びの上に
            let tr = lensbench_gui_base::i18n::tr;
            let named = seen.iter().any(|s| s.0.starts_with(tr("RMS radius")));
            let legend = tr("Numbers under the boxes: RMS radius");
            let legend = d.texts().iter().any(|t| t == legend);
            if named == legend {
                bad.push(format!(
                    "{lang:?} {w}x{h}: named {named}, legend {legend}: {seen:?}"
                ));
            }
        }
    }
    i18n::set(i18n::Lang::En);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 状態で 2 本の腕を書いた干渉計（P16）で「干渉計」のセットを選ぶと、2 つの状態を検出面の上で重ねた縞がすぐ出る。
/// 光束は一覧から選べる
#[test]
fn flow_interferometer_set_takes_the_two_states() {
    let mut d = Drive::new(
        "interferometer set",
        open("examples/projects/P16_twyman_green.json"),
    );
    d.press("Card sets");
    d.press("Interferometer");
    d.settle_rest();
    let v = d.expect_result("interference");
    assert_eq!(v["mode"], "detector", "{}", v["mode"]);
    let (_, r, _) = d.result("interference").expect("the fringes");
    let r = r.expect("a value").clone();
    assert_eq!(r["beam1"], "test arm");
    assert_eq!(r["beam2"], "reference arm");
    assert!(r["path_difference_mm"].as_f64().unwrap() > 1.0);
    d.press("Two-beam fringes");
    d.choose("Beam 1 (sample)", 0, "reference arm");
    d.settle_rest();
    let (_, r, _) = d.result("interference").expect("the fringes");
    let r = r.expect("a value");
    assert_eq!([&r["beam1"], &r["beam2"]], ["reference arm", "test arm"]);
}

/// 状態も光束も無い文書でも、「2 光束の干渉縞」の光束 2 に参照球を選ぶと、波面の縞が出る
#[test]
fn flow_fringes_with_the_reference_sphere_without_beams() {
    let mut d = Drive::new("reference sphere", open("examples/projects/P1_tilted.json"));
    d.add_analysis("Two-beam fringes");
    d.settle_rest();
    d.press("Two-beam fringes");
    d.choose("Beam 2 (reference)", 0, "Reference sphere (on the pupil)");
    d.settle_rest();
    d.expect_result("interference");
    let (_, r, _) = d.result("interference").expect("the fringes");
    let r = r.expect("a value");
    assert_eq!(r["mode"], "pupil");
    assert!(r["rms_waves"].as_f64().unwrap() > 0.0);
}

/// 計算できなかったカードを閉じると、下の行の誤りも消える（ほかの誤りは残る）
#[test]
fn flow_closing_a_card_clears_its_error() {
    let mut d = Drive::new("close a failed card", open(A0));
    d.settle();
    let id = d.card_id("spot");
    for (line, left) in [("Spot: no rays", false), ("something else", true)] {
        let c = &mut d.h.state_mut().c;
        c.d.results.entry(id).or_default().error = Some("no rays".into());
        c.d.status = Said::error(line);
        c.forget_card(id);
        assert_eq!(c.d.status.error, left, "{line}");
    }
}

/// 結果のカードの上でホイールを回すと、中に送る物が無ければ、回した分だけボードが動く。カードの高さに端数があると、
/// 中の欄が画素に合わせた 1 画素未満のはみ出しを送って、回した分の大半を取っていた
#[test]
fn flow_the_wheel_over_a_card_moves_the_board() {
    let mut d = Drive::new("wheel over a card", open(A0));
    let mut cfg = AnaCfg::new("cardinal");
    cfg.size = CardSize::Large;
    d.h.state_mut().c.msgs.push(Msg::Add(Kind::Analysis(cfg)));
    d.settle();
    // カードの高さに端数の出る幅（1366 は高さ 2 段のカード、1380 は 1 段のカード）
    for w in [1366.0, 1380.0] {
        d.h.set_size(egui::vec2(w, 768.0));
        d.settle();
        d.go_to(crate::layout::Area::Results);
        for card in ["Spot", "Cardinal points"] {
            d.press(card);
            // 同じ名前が設定にも出るので、カードの位置は閉じるボタンで見る
            // （探す手順は見える所まで送るので、送った後は今の位置を読むだけにする）
            let name = format!("Close {card}");
            let close: Match = std::rc::Rc::new(move |l, _| l == name);
            let from = d.rects(&close)[0].center();
            // 高さ 768 のボードの中ほど。どちらのカードの題の下にも当たる
            let at = egui::pos2(from.x - 60.0, 330.0);
            assert!((from.y + 30.0..from.y + 270.0).contains(&at.y), "{from}");
            d.wheel(at, egui::vec2(0.0, -60.0));
            let moved = d.rects(&close)[0].center().y - from.y;
            assert!((moved + 60.0).abs() < 1.5, "{w} {card}: moved {moved}");
        }
    }
}

/// イメージシミュレーションの元画像を組み込みの点の並びに替え、いちばん明るい所を白にして見る。値は変わらない
#[test]
fn flow_image_simulation_of_the_points_chart() {
    let mut d = Drive::new("image simulation chart", open(A0));
    d.add_analysis("Image simulation");
    d.expect_result("image-sim");
    d.press("Image simulation");
    d.choose("Built-in chart", 0, "points");
    d.settle_rest();
    let id = d.card_id("image-sim");
    let value = |d: &Drive| d.app().c.d.results[&id].value.clone().unwrap();
    let one = value(&d);
    assert_eq!(one["source"]["chart"], "points");
    assert_eq!(one["channels"], 3);
    d.choose("White level", 0, "max");
    d.settle_rest();
    let max = value(&d);
    assert_eq!(max["max"], one["max"]);
    assert_eq!(max["display"]["white"], max["max"]);
    d.go_to(crate::layout::Area::Results);
    assert!(d.labels().iter().any(|t| t.contains("Shown with ")));
}

/// 色つきの点像と断面: 足す → 計算される → 断面の向きを変える → 計算し直す
#[test]
fn flow_point_images_in_color() {
    let mut d = Drive::new("point images in color", open(A0));
    d.add_analysis("Point images in color");
    d.expect_result("color-psf");
    d.add_analysis("Through-focus section in color");
    let before = d.expect_result("color-focus");
    d.press("Through-focus section in color");
    d.choose("Section direction", 0, "x");
    let after = d.expect_result("color-focus");
    assert_ne!(before, after, "[color-focus] not recomputed");
}

/// ボケ: 足す → 像面のずらしで計算される → 無限遠の点に替える → 計算し直す
#[test]
fn flow_bokeh() {
    let mut d = Drive::new("bokeh", open(A0));
    d.add_analysis("Bokeh");
    d.expect_result("bokeh");
    let places = |d: &Drive| {
        let (_, v, _) = d.result("bokeh").unwrap();
        v.unwrap()["places"].as_array().unwrap().clone()
    };
    assert_eq!(places(&d).len(), 4);
    d.press("Bokeh");
    d.press("Point at infinity");
    let after = places(&d);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0]["infinity"], true);
}

/// カメラ内補正の後の性能: 足す → 計算される → 歪曲の補正を外す → 計算し直して、像高が元のままになる
#[test]
fn flow_camera_correction() {
    let mut d = Drive::new("camera correction", open(A0));
    d.add_analysis("After in-camera correction");
    d.expect_result("camera-correction");
    let heights = |d: &Drive| {
        let (_, v, _) = d.result("camera-correction").unwrap();
        let h = &v.unwrap()["height"];
        (h["before"].clone(), h["after"].clone())
    };
    let (a, b) = heights(&d);
    assert_ne!(a, b);
    d.press("After in-camera correction");
    d.press("Correct distortion");
    let (a, b) = heights(&d);
    assert_eq!(a, b);
}

/// カードの題の右の空いた所も題と同じ: 押すと選び、引くと並べ替える。中身を押しても選び、図を引いた・ホイールを
/// 回しただけでは選ばない。素のホイールの案内は、小さいスポットの枠でも切れずにカードの中に出る
#[test]
fn flow_the_whole_card_answers_the_mouse() {
    let mut d = Drive::new("the whole card", open(A0));
    d.side_by_side();
    let close = |t: &str| named(&format!("Close {t}"), None);
    let row = |d: &Drive, t: &str| d.rects(&named(t, None))[0];
    assert_eq!(d.cards()[0], "spot");
    // 題の行の空いた所（ボタンのすぐ手前）
    let free = |d: &Drive, t: &str| row(d, t).right_center() - egui::vec2(6.0, 0.0);
    let at = free(&d, "Spot");
    d.click_at(at);
    let spot = d.card_id("spot");
    assert_eq!(d.app().c.d.p.sel.card(), Some(spot));
    let to = free(&d, "Diffraction MTF");
    d.drag(to, at);
    assert_eq!(d.cards()[0], "mtf", "[drag]");
    // 中身: MTF の図
    let mtf = d.card_id("mtf");
    let r = row(&d, "Diffraction MTF");
    let on = r.left_top() + egui::vec2(120.0, 130.0);
    d.drag(on, on + egui::vec2(40.0, 10.0));
    assert_eq!(d.app().c.d.p.sel.card(), Some(spot), "a drag selects");
    d.wheel(on, egui::vec2(0.0, -2.0));
    assert_eq!(d.app().c.d.p.sel.card(), Some(spot), "the wheel selects");
    d.click_at(on);
    assert_eq!(d.app().c.d.p.sel.card(), Some(mtf));

    // 低い画面では、次の段に回ったカードを題の行の上のホイールでボードの上へ送る
    let top = row(&d, "Diffraction MTF").top();
    for _ in 0..20 {
        let r = row(&d, "Spot");
        if r.top() <= top + 1.0 {
            break;
        }
        d.wheel(r.center(), egui::vec2(0.0, -30.0));
    }
    let x = d.rects(&close("Spot"))[0];
    let r = row(&d, "Spot");
    let card = egui::Rect::from_min_max(r.left_top(), egui::pos2(x.right(), r.top() + 250.0));
    let legend = d.painted("Half width of a box")[0];
    d.wheel(
        egui::pos2(r.left() + 30.0, legend.bottom() + 60.0),
        egui::vec2(0.0, -2.0),
    );
    let hint = d.painted("Ctrl+wheel");
    assert_eq!(hint.len(), 1, "{hint:?} {r} {legend}");
    assert!(card.expand(8.0).contains_rect(hint[0]), "{hint:?} {card}");
}

impl Drive {
    /// 描いた字のうち、`t` を含む物の見えている場所
    fn painted(&self, t: &str) -> Vec<egui::Rect> {
        let mut out = Vec::new();
        for s in &self.h.output().shapes {
            each_text(&s.shape, &mut |x| {
                if x.galley.text().contains(t) {
                    out.push(x.visual_bounding_rect().intersect(s.clip_rect));
                }
            });
        }
        out
    }
}

/// 色の図のカードを足しては閉じても、図のテクスチャが残らない。ほかの場に隠れただけの図は作り直さない
#[test]
fn flow_closed_cards_leave_no_textures() {
    let mut d = Drive::new("closed figures", open(A0));
    d.settle_rest();
    let figs = |d: &Drive| {
        let tex = d.h.ctx.tex_manager();
        let tex = tex.read();
        let figs = tex.allocated().filter(|(_, m)| m.name.starts_with("fig-"));
        let ids: Vec<_> = figs.map(|(id, m)| (*id, m.bytes_used())).collect();
        ids
    };
    // 小さい画面では、図のカードがボードの下に隠れている
    let show = |d: &mut Drive, cmd: &str| {
        d.go_to(crate::layout::Area::Results);
        let id = d.card_id(cmd);
        d.h.state_mut().c.d.p.board_ui.goto = Some(id);
        d.settle_rest();
    };
    show(&mut d, "wavefront");
    let first = figs(&d);
    assert!(!first.is_empty(), "the wavefront card has a color figure");
    for _ in 0..3 {
        d.h.state_mut()
            .c
            .msgs
            .push(Msg::Add(Kind::Analysis(AnaCfg::new("psf"))));
        d.settle_rest();
        show(&mut d, "psf");
        assert!(figs(&d).len() > first.len(), "{:?}", figs(&d));
        d.press("Close Diffraction PSF");
        d.settle_rest();
        d.h.run_steps(3);
        assert_eq!(figs(&d), first);
    }
}

/// 値を変えた後の、スポットの枠の下の「変更前との差」が、カードの中に全部見える（直す前は枠の幅で折って 3 行目に回り、
/// カードの下で切れた。）
#[test]
fn flow_card_words_are_not_cut_at_the_bottom() {
    let mut d = Drive::new(
        "card bottom",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    d.h.set_size(egui::vec2(1600.0, 900.0));
    d.settle_rest();
    let id = d.view_ids()[0].clone();
    d.select_element(&id);
    d.type_into("Gap after", 0, "9.3");
    d.settle_rest();
    let seen = |d: &Drive, want: &dyn Fn(&str) -> bool| {
        let mut l = Vec::new();
        for c in &d.h.output().shapes {
            each_text(&c.shape, &mut |t| {
                let r = t.galley.rect.translate(t.pos.to_vec2());
                if want(t.galley.text()) {
                    let whole = c.clip_rect.expand(1.0).contains_rect(r);
                    l.push((t.galley.text().to_string(), whole, r, c.clip_rect));
                }
            });
        }
        l
    };
    let number = |t: &str| t.starts_with(['+', '-']) && t[1..].parse::<f64>().is_ok();
    for lang in [i18n::Lang::En, i18n::Lang::Ja] {
        i18n::set(lang);
        let spot = d.card_id("spot");
        d.h.state_mut().c.msgs.push(Msg::Focus(spot));
        d.settle_rest();
        let l = seen(&d, &number);
        assert!(l.len() >= 3 && l.iter().all(|x| x.1), "{lang:?}: {l:?}");
    }
    i18n::set(i18n::Lang::En);
}

/// 2 光束の干渉縞のカードの下の端に、送らないと見えない文の字の上だけが覗かない。続きのあることは見える所に書く
#[test]
fn flow_notes_below_the_fold_are_told() {
    let p = "examples/projects/P16_twyman_green.json";
    let mut d = Drive::new("notes below", open(p));
    d.h.set_size(egui::vec2(1600.0, 900.0));
    d.press("Card sets");
    d.press("Interferometer");
    d.settle_rest();
    let card = d.card_id("interference");
    d.h.state_mut().c.msgs.push(Msg::Focus(card));
    d.settle_rest();
    let (mut told, mut cut) = (0, Vec::new());
    for c in &d.h.output().shapes {
        each_text(&c.shape, &mut |t| {
            let r = t.galley.rect.translate(t.pos.to_vec2());
            let text = t.galley.text();
            let notes = ["Tilt fringes", "path difference", "mean visibility"];
            if text.starts_with("▼ Scroll down for") && c.clip_rect.contains_rect(r) {
                told += 1;
            }
            let part = c.clip_rect.y_range().contains(r.top()) && c.clip_rect.bottom() < r.bottom();
            if notes.iter().any(|n| text.contains(n)) && part {
                cut.push((text.to_string(), r, c.clip_rect));
            }
        });
    }
    assert_eq!(told, 1);
    assert!(cut.is_empty(), "{cut:?}");
}

/// 視野を 32 点にした P17 に解析 name（コマンド cmd）のカードを足し、カードの大きさと、コピーした図の画像を返す
fn many_fields_picture(name: &str, cmd: &str) -> (egui::Rect, egui::ColorImage) {
    let r = root();
    let p17 = "examples/projects/P17_zoom_three_groups.json";
    let mut v: Value =
        serde_json::from_str(&std::fs::read_to_string(r.join(p17)).unwrap()).unwrap();
    let points: Vec<[f64; 2]> = (0..32).map(|k| [0.0, 0.1 * k as f64]).collect();
    v["fields"] = json!({ "type": "angle", "points": points });
    let f = std::env::temp_dir().join(format!("lb-many-{cmd}-{}.json", std::process::id()));
    std::fs::write(&f, v.to_string()).unwrap();
    let mut d = Drive::new("card picture", open(&f.display().to_string()));
    let _ = std::fs::remove_file(&f);
    d.add_analysis(name);
    d.settle_rest();
    let id = d.card_id(cmd);
    let card = d.app().c.fig_rects[&id];
    let ctx = d.h.ctx.clone();
    d.h.state_mut().c.ask_card_shot(&ctx, id, true, cmd);
    let mut got = None;
    for _ in 0..4 {
        d.h.step();
        for c in &d.h.output().platform_output.commands {
            if let egui::OutputCommand::CopyImage(i) = c {
                got = Some(i.clone());
            }
        }
    }
    (card, got.expect("[card picture] no image"))
}

/// カードの図の画像: 視野が多くてスクロールするスポットダイアグラムも、全部の視野が入る
#[test]
fn flow_the_card_picture_has_every_field() {
    let (card, img) = many_fields_picture("Spot", "spot");
    let [w, h] = img.resolution();
    let tall = h as f32 / w as f32 * card.width();
    assert!(
        tall > 1.5 * card.height(),
        "{w} × {h} for a card of {card:?}"
    );
    // 下の端まで図がある
    let last = &img.pixels()[w * (h - h / 8)..];
    assert!(last.iter().any(|p| *p != last[0]), "the bottom is empty");
    // 最後の字が切れていない（下の端は余白）
    let edge = &img.pixels()[w * (h - 2)..];
    assert!(edge.iter().all(|p| *p == edge[0]), "cut at the bottom");
}

/// カードの図の画像: 画面では「+N」に省く凡例も全部入り、その分だけ下へ伸びる
#[test]
fn flow_the_card_picture_has_the_whole_legend() {
    let (card, img) = many_fields_picture("Diffraction MTF", "mtf");
    let [w, h] = img.resolution();
    let tall = h as f32 / w as f32 * card.width();
    assert!(
        tall > card.height() + 40.0,
        "{w} × {h} for a card of {card:?}"
    );
}
