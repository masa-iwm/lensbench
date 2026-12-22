//! 結果のボードの画面: カードの大きさ・並べ替え・ボードいっぱいに広げる・閉じる、カードを選ぶと右の設定に設定が出る、
//! 比べる相手はボード全体で 1 つ

use super::*;
use crate::layout::Conds;
use lensbench_docedit::board::{CardSize, Compare};
use lensbench_docedit::selection::Pick;

const A0: &str = "tests/refs/A0/system.zmx";

impl Drive {
    /// ボードのカードの解析の種類（並びの順）
    fn cards(&self) -> Vec<String> {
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

    fn card_id(&self, cmd: &str) -> u64 {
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
        .lay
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

/// 2 つの文書を開いて、ボードの「比べる相手」を選ぶ → どのカードも相手の文書でも計算する → 「なし」で外れる
#[test]
fn flow_board_compare() {
    let mut d = Drive::new("board compare", open(A0));
    assert!(!d.shown("Compare with"), "nothing to compare with yet");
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
    // 重ねるスポット図は点が要る
    assert_eq!(d.expect_result("spot")["points"], true);
    d.choose("Compare with", 0, "None");
    assert_eq!(d.app().c.d.p.board.compare, None);
    assert_ne!(d.expect_result("spot")["points"], true);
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
    d.h.state_mut().c.msgs.push(Msg::ToWindow(set));
    d.settle();
    d.press("Spot");
    let l = &d.app().c.d.lay;
    assert!(l.windows.iter().any(|w| w.pane.id == set));
    assert!(!l.areas.tabs().any(|p| matches!(p.kind, Kind::Settings)));
    d.type_into("Rings", 0, "3");
    assert_eq!(
        d.card(spot).args.get("rings").map(String::as_str),
        Some("3")
    );
    assert_eq!(d.expect_result("spot")["rings"], 3);
}
