//! カードの計算を止める: 時間のかかる計算には「止める」が出る。設定を変えて頼み直すと、前に頼んだ分は捨てる

use super::opening::{hold, Release};
use super::*;
use crate::worker::Hold;

const P6: &str = "examples/projects/P6_states_focus_group.json";

impl Drive {
    /// 点像のカードを足し、その番号と設定を返す
    fn spot_card(&mut self) -> (u64, AnaCfg) {
        self.add_analysis("Spot");
        self.settle();
        let all = self.app().analyses();
        let one = all.into_iter().rfind(|(_, c)| c.cmd == "spot");
        one.expect("no spot card")
    }

    /// 計算を頼む（返事は待たない）
    fn ask(&mut self, id: u64, cfg: &AnaCfg) {
        self.h.state_mut().c.run(id, cfg);
        self.h.run_steps(2);
    }

    /// 返事を待たずに押す
    fn press_at_once(&mut self, label: &str) {
        let p = self.rects(&named(label, None))[0].center();
        self.h.hover_at(p);
        self.h.run_steps(1);
        for pressed in [true, false] {
            self.h.event(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        self.h.run_steps(2);
    }
}

#[test]
fn flow_stop_a_long_card() {
    let mut d = Drive::quiet("stop a card", open(P6));
    let (id, cfg) = d.spot_card();
    assert!(!d.shown("Stop"));
    let _r = Release;
    hold(Hold::Main);
    d.ask(id, &cfg);
    assert!(!d.shown("Stop"), "a quick run shows the stop button");
    std::thread::sleep(Duration::from_millis(1100));
    d.h.run_steps(2);
    d.press_at_once("Stop");
    hold(Hold::Nothing);
    d.settle();
    let why = |d: &Drive| d.app().c.d.results[&id].error.clone();
    assert_eq!(why(&d).as_deref(), Some("Stopped"));
    assert!(!d.app().c.d.results[&id].waits());
    assert!(!d.shown("Stop"));
    // もう一度頼めば結果が出る
    d.ask(id, &cfg);
    d.settle();
    assert_eq!(why(&d), None);
}

#[test]
fn flow_changed_settings_drop_the_run_before() {
    let mut d = Drive::quiet("rerun a card", open(P6));
    let (id, cfg) = d.spot_card();
    let gen = |d: &Drive| d.app().c.d.results[&id].params.clone();
    let _r = Release;
    hold(Hold::Main);
    let mut other = cfg.clone();
    other.args.insert("rings".into(), "9".into());
    d.ask(id, &cfg);
    d.ask(id, &other);
    assert_eq!(d.app().c.d.results[&id].inflight, 2);
    // 前に頼んだ分の返事は、出さずに捨てる
    let shown = gen(&d);
    hold(Hold::Nothing);
    let t0 = Instant::now();
    while d.app().c.d.results[&id].inflight > 0 {
        assert!(t0.elapsed() < Duration::from_secs(30));
        d.h.run_steps(1);
        let now = gen(&d);
        assert!(now == shown || now["rings"] == 9, "{now}");
    }
    assert_eq!(gen(&d)["rings"], 9);
    assert_eq!(d.app().c.d.results[&id].error, None);
}
