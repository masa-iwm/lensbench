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

    fn card(&self, id: u64) -> AnaCfg {
        let cards = &self.app().c.d.lay.areas.cards;
        match cards.iter().find(|p| p.id == id).map(|p| &p.kind) {
            Some(Kind::Analysis(a)) => a.clone(),
            _ => panic!("[{}] no card {id}", self.flow),
        }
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
    assert_eq!(d.cards(), ["spot", "mtf", "wavefront"]);
    let spot = d.card_id("spot");
    d.press_near("☰", "Spot");
    d.press("2×2");
    assert_eq!(d.card(spot).size, CardSize::Large);
    d.press_near("☰", "Spot");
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
    let from = d.find("Spot", None).center();
    let to = d.rects(&named("Diffraction MTF", None))[0].center();
    d.drag(from, to);
    assert_eq!(d.cards(), ["spot", "mtf", "wavefront"], "[drag]");
    d.press("Close Diffraction MTF");
    assert_eq!(d.cards(), ["spot", "wavefront"]);
    let ses = ron::to_string(&d.app().c.doc_session()).expect("session");
    let back: crate::app::Session = ron::from_str(&ses).expect("session");
    let kept: Vec<CardSize> = back
        .area_panes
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
    d.press_near("Pin the field and wavelength", "Spot");
    assert_eq!(d.card(spot).pin, Some(Conds::default()));
    assert_eq!(
        combos(&d).len(),
        before + 1,
        "the pinned card has its own field"
    );
    // カードを替えると右の設定も替わる
    d.press("Diffraction MTF");
    assert!(!d.shown("Rings"));
    d.press("Back to the system settings");
    assert_eq!(d.app().c.d.p.sel.card(), None);
    d.press_near("⚙ Settings", "Spot");
    d.expect("Rings", "the settings of the spot card");
    d.press("Close Spot");
    assert_eq!(d.app().c.d.p.sel.card(), None);
    assert!(!d.shown("Rings"));
}

/// スポットのカードの「写す」→ CSV を押して、写した文字を返す
fn copy_spot_csv(d: &mut Drive) -> String {
    d.press_near("Copy ▼", "Spot");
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

/// 2 つの文書を開いて、ボードの「比べる相手」を選ぶ → どのカードも相手の文書でも計算する → 「なし」で外れる
#[test]
fn flow_board_compare() {
    let mut d = Drive::new("board compare", open(A0));
    let first = d.app().c.d.id;
    let p5 = root().join("examples/projects/P5_triplet_blocks.json");
    crate::files::answer_next(Some(p5));
    d.menu(&["File", "Open… (Ctrl+O)"]);
    assert_ne!(d.app().c.d.id, first, "a new tab");
    d.choose("Compare with", 0, "system.zmx");
    assert_eq!(d.app().c.d.p.board.compare, Some(Compare::Doc(first)));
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
    d.choose("Compare with", 0, "None");
    assert_eq!(d.app().c.d.p.board.compare, None);
}

/// 「設定」のパネルを別の窓に出してからカードの題を押す → その窓に設定が出て（本体に 2 枚目を足さない）、変えるとカードに入る
#[test]
fn flow_board_settings_in_a_window() {
    let mut d = Drive::new("card settings window", open(A0));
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
    fn keep_as(&mut self, name: &str) {
        self.press("Compare with");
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
    fn compared(&mut self, cmd: &str) -> (Value, Value) {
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
    d.press_near("☰", "Spot");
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
    let kept = Some(Compare::Keep("start".into()));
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
    d.press("Compare with");
    d.press("Delete start");
    d.settle();
    assert_eq!(d.app().c.d.p.board.compare, None);
    assert!(d.app().c.d.p.board.keeps.is_empty());
    let kept = d.app().c.others.iter().any(|d| d.kept.is_some());
    assert!(!kept, "the kept system still runs");
}

/// 「変えたらすぐ作り直す」を切って状態を替えても、控えは今の結果を作った状態のまま（同じ系なので差が出ない）。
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
    d.h.state_mut().c.s.auto_build = false;
    state(&mut d, "wide");
    assert_eq!(d.compared_same("spot"), tele, "[keep state] auto off");
    let id = d.app().c.compare_doc().unwrap();
    let kept = d.app().c.doc_by_id(id).unwrap().doc.gui_view().clone();
    assert_eq!(kept.state.as_deref(), Some("tele"));
    d.h.state_mut().c.s.auto_build = true;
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
    let step_until = |d: &mut Drive, what: &str, f: &dyn Fn(&AnaRes) -> bool| {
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
    let done = |r: &AnaRes| {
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

/// 控えの既定の名前は、途中の控えを消した後も残っている控えと重ならない
#[test]
fn flow_board_keep_names_do_not_collide() {
    let mut d = Drive::quiet("keep names", open(A0));
    let names = |d: &Drive| -> Vec<String> {
        let keeps = &d.app().c.d.p.board.keeps;
        keeps.iter().map(|k| k.name.clone()).collect()
    };
    let keep = |d: &mut Drive| {
        d.press("Compare with");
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
    let kept = Some(Compare::Keep("start".into()));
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
