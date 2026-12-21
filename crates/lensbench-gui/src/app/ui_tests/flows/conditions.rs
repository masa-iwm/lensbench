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

/// スポットと RMS を開き、片方を 📌 で留める → 帯の視野を 2 にする → 従うパネルは視野 2 で計算し直し、留めたパネルは
/// 留めたときの視野（全視野）のまま。保存の形を通しても留めた値は残る
#[test]
fn flow_conditions_bar() {
    let mut d = Drive::new("conditions", open(A0));
    assert!(d.app().c.n_fields() >= 2, "A0 has fields");
    d.add_analysis("Spot");
    d.add_analysis("RMS");
    // RMS のパネルの 📌 を押す（RMS の「視野ごと」は視野を 1 つに絞ると計算できないので、従う側はスポット）
    d.press_near("Pin the field and wavelength", "RMS");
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
        .panes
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
