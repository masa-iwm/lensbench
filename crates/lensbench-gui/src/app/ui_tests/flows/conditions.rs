//! 条件の帯: 帯の視野を変えると従う解析のパネルが計算し直し、📌 で留めたパネルは自分の視野のまま

use super::*;
use crate::layout::Conds;

const A0: &str = "tests/refs/A0/system.zmx";

impl Drive {
    /// 解析 cmd のパネルの設定（最初の 1 枚）
    fn ana_cfg(&self, cmd: &str) -> AnaCfg {
        self.app()
            .c
            .d
            .lay
            .areas
            .tabs()
            .find_map(|p| match &p.kind {
                Kind::Analysis(a) if a.cmd == cmd => Some(a.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("[{}] no {cmd} panel", self.flow))
    }
}

/// スポットと RMS を開き、片方を「…」で留める → 帯の視野を 2 にする → 従うパネルは視野 2 で計算し直し、留めたパネルは
/// 留めたときの視野（全視野）のまま。保存の形を通しても留めた値は残る
#[test]
fn flow_conditions_bar() {
    let mut d = Drive::new("conditions", open(A0));
    assert!(d.app().c.n_fields() >= 2, "A0 has fields");
    d.add_analysis("Spot");
    d.add_analysis("RMS");
    // RMS のカードの「…」で留める（RMS の「視野ごと」は視野を 1 つに絞ると計算できないので、従う側はスポット）
    d.press_near("More actions", "RMS");
    d.press_role(
        "Pin the field and wavelength",
        egui::accesskit::Role::CheckBox,
    );
    let (spot, rms) = (d.ana_cfg("spot"), d.ana_cfg("rms"));
    let (pinned, follow) = match (spot.pin, rms.pin) {
        (Some(_), None) => ("spot", "rms"),
        (None, Some(_)) => ("rms", "spot"),
        x => panic!("[conditions] one panel should be pinned: {x:?}"),
    };
    assert_eq!(d.ana_cfg(pinned).pin, Some(Conds::default()));
    // 帯の視野を 2 に
    let label = format!("Field 2 {}", d.app().c.field_labels()[1]);
    d.choose("Field", 0, &label);
    assert_eq!(d.app().c.d.ses.conds.field, 2);
    let field_of = |d: &Drive, cmd: &str| {
        let p = d.expect_result(cmd);
        p["field"].as_u64()
    };
    assert_eq!(
        field_of(&d, follow),
        Some(2),
        "[conditions] {follow} follows the bar"
    );
    assert_eq!(
        field_of(&d, pinned),
        None,
        "[conditions] {pinned} keeps all fields"
    );
    // 印刷の見出しの視野・波長は、従うパネルは帯の値、留めたパネルは留めた値
    let head = |d: &Drive, cmd: &str| {
        let doc = d.app().c.print_doc(&d.ana_cfg(cmd));
        doc.lines
            .into_iter()
            .find(|(k, _)| k == "Field / wavelength")
            .map(|(_, v)| v)
    };
    assert_eq!(head(&d, follow).as_deref(), Some("Field 2 · Polychromatic"));
    assert_eq!(
        head(&d, pinned).as_deref(),
        Some("All fields · Polychromatic")
    );
    // 留めた値は保存の形（作業の保存）を通しても残り、帯の値も残る
    let ses = serde_json::to_value(d.app().c.doc_session()).expect("session");
    let back: crate::app::Session = serde_json::from_value(ses).expect("session");
    assert_eq!(back.conds.field, 2);
    let cfgs: Vec<AnaCfg> = back
        .area_panes
        .expect("layout")
        .areas
        .tabs()
        .filter_map(|p| match &p.kind {
            Kind::Analysis(a) => Some(a.clone()),
            _ => None,
        })
        .collect();
    assert!(cfgs
        .iter()
        .any(|a| a.cmd == pinned && a.pin == Some(Conds::default())));
    assert!(cfgs.iter().any(|a| a.cmd == follow && a.pin.is_none()));
}

/// 光束を帯で選ぶ: 見本 P20（既定の経路 TT）で「arm R」にすると、図・要素の札・解析が反射の腕（RR）になる。その腕の
/// 図の寸法を変えるとその腕の間隔が変わり、「Base」に戻すと外れる。右の設定の「この光束で計算」でも選べる
#[test]
fn flow_conditions_beam() {
    use crate::combo::FigAct;
    use lensbench_docedit::fig_edit::FigEdit;
    use lensbench_docedit::selection::Pick;
    let mut d = Drive::new(
        "beam condition",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    d.add_analysis("Spot");
    // この系は平行光が平行光のまま出て、MTF はどの経路でも誤りになる。干渉計の組で開くので MTF のカードは無い
    assert!(!d.cards().iter().any(|c| c == "mtf"));
    let ids = |d: &Drive| d.app().c.d.doc.view().ids();
    let on_axis = |d: &Drive| -> Vec<String> {
        let c = &d.app().c;
        c.d.sys.elem_blocks.iter().map(|b| b.0.clone()).collect()
    };
    let (base, base_sys) = (ids(&d), on_axis(&d));
    d.choose("State or beam", 0, "arm R");
    // 下の行と解析の結果を見るので、後回しの解析まで回し切る
    d.settle_rest();
    let v = d.app().c.d.doc.gui_view().clone();
    assert_eq!((v.shown(), v.state.as_deref()), (Some("arm R"), None));
    let (arm, arm_sys) = (ids(&d), on_axis(&d));
    assert_ne!(
        arm, base,
        "[beam condition] the elements stayed on the path"
    );
    assert_ne!(arm_sys, base_sys, "[beam condition] the system stayed");
    // 要素の並びと読み込んだ系は同じ経路
    for id in arm.iter().filter(|x| !base.contains(x)) {
        assert!(arm_sys.contains(id), "{id}: {arm_sys:?}");
    }
    assert_eq!(d.app().test_state()["status_error"], false);
    d.expect_result("spot");
    // 反射の腕だけにある要素の後の間隔（番号は画面の並び）
    let k = (0..arm.len())
        .find(|&k| {
            !base.contains(&arm[k]) && d.app().c.d.doc.view().gap_after(k).is_some_and(|t| t > 1.0)
        })
        .expect("a gap in the arm");
    let t = d.app().c.d.doc.view().gap_after(k).unwrap() + 0.5;
    d.h.state_mut()
        .c
        .apply_fig(FigAct::Edit(FigEdit::Gap { k: Some(k), t }));
    d.settle();
    let now = d.app().c.d.doc.view().gap_after(k).unwrap();
    assert!((now - t).abs() < 1e-12, "{now} {t}");
    assert_eq!(d.app().c.d.doc.truth_ref().path.as_deref(), None);
    d.choose("State or beam", 0, "Base");
    assert_eq!(d.app().c.d.doc.gui_view().shown(), None);
    assert_eq!(ids(&d), base);
    // 右の設定から
    d.press_row("Beam arm R");
    assert_eq!(d.app().c.d.p.sel.pick(), &Pick::Beam("arm R".into()));
    d.press("Compute with this beam");
    assert_eq!(d.app().c.d.doc.gui_view().beam.as_deref(), Some("arm R"));
    // 名前を変えても選んだまま
    d.type_into("Beam name", 0, "reflected");
    assert_eq!(
        d.app().c.d.doc.gui_view().beam.as_deref(),
        Some("reflected")
    );
    d.settle_rest();
    assert_eq!(ids(&d), arm);
    // 干渉のカードの光束も新しい名前で計算する
    assert_eq!(d.expect_result("interference")["beam2"], "reflected");
    assert_eq!(d.app().test_state()["status_error"], false);
}
