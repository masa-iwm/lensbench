//! 絞りのスライダーの目盛り

use lensbench_gui_model::iris::*;
use lensbench_gui_model::position::Positions;
use serde_json::json;

#[test]
fn marks_are_the_full_stops_below_fully_open() {
    let s = Scale::new(2.5);
    assert_eq!(s.end, 22.0);
    assert_eq!(s.marks(), [2.8, 4.0, 5.6, 8.0, 11.0, 16.0, 22.0]);
    // 暗い系は開放から 6 段先まで
    let s = Scale::new(24.3);
    assert_eq!(s.marks(), [32.0, 45.0, 64.0, 90.0, 128.0, 180.0, 256.0]);
    assert!(s.end >= 24.3 * 8.0 && s.end < 24.3 * 16.0, "{}", s.end);
    // 開放がちょうど目盛りなら、開放に重ねて印を付けない
    assert_eq!(Scale::new(4.0).marks()[0], 5.6);
}

#[test]
fn the_handle_goes_to_third_stops() {
    let s = Scale::new(2.5);
    assert_eq!((s.at(0.0), s.at(1.0)), (2.5, 22.0));
    for f in [2.5, 2.8, 3.2, 5.6, 13.0, 22.0] {
        assert_eq!(s.at(s.t(f)), f);
    }
    assert_eq!(s.t(1.0), 0.0);
}

#[test]
fn arrow_keys_step_by_a_third() {
    let s = Scale::new(2.6);
    assert_eq!(s.step(2.6, 1), 2.8);
    assert_eq!(s.step(2.8, -1), 2.6);
    assert_eq!(s.step(2.6, -1), 2.6);
    // 打った半端な値からは、隣の目盛りへ
    assert_eq!((s.step(5.8, 1), s.step(5.8, -1)), (6.3, 5.6));
    assert_eq!(s.step(5.6, 3), 8.0);
    assert_eq!(s.step(22.0, 1), 22.0);
    // 端より暗い値からは、絞る向きには動かず、開ける向きには端へ
    assert_eq!((s.step(100.0, 1), s.step(100.0, 3)), (100.0, 100.0));
    assert_eq!(s.step(100.0, -1), 22.0);
}

/// 開口と、変わったケラレ係数を書く。視野の点は元の状態のもの、書く値を上書きするピックアップは外す
#[test]
fn an_added_state_takes_the_values_of_the_iris() {
    let p: lensbench_project::Project = serde_json::from_value(json!({
        "wavelengths": [{ "um": 0.55, "weight": 1.0 }],
        "aperture": { "type": "epd", "value": 8.0 },
        "fields": { "points": [[0.0, 0.0]] },
        "blocks": [],
        "states": [
            { "name": "a" },
            { "name": "b", "system": { "fields": { "points": [[0.0, 3.0]], "weights": [2.0] } }, "picks": [
                { "to": { "system": "aperture/value" }, "from": "a", "src": { "system": "aperture/value" } },
                { "to": { "system": "fields/points/0/1" }, "from": "a", "src": { "system": "fields/points/0/1" } }
            ] }
        ]
    }))
    .unwrap();
    let mut at = Positions::default();
    at.iris = Some(8.0);
    at.read(&json!({ "at": { "iris": 8.0 }, "iris": {
        "f_number": 8.0, "open": 4.0, "clamped": false, "aperture": { "type": "epd", "value": 4.0 },
        "vignetting": [[0.0, 0.0, 0.1, 0.2, 0.0]]
    } }));
    let ops = at.state_ops(&p, Some("b"), "F8", &|_, _| None).unwrap();
    let ops = serde_json::to_value(ops).unwrap();
    assert_eq!(ops[1]["picks"].as_array().unwrap().len(), 1);
    assert_eq!(ops[1]["picks"][0]["to"]["system"], "fields/points/0/1");
    let f = &ops[2]["fields"];
    assert_eq!(f["aperture"]["value"], 4.0);
    assert_eq!(f["fields"]["weights"], json!([2.0]));
    assert_eq!(
        f["fields"]["vignetting"],
        json!([[0.0, 0.0, 0.1, 0.2, 0.0]])
    );
    assert!(f.get("apodization").is_none());
}

/// 開放を丸めた字は開放、開放より暗い値はそのまま。開放より明るい値は欄が断る
#[test]
fn a_rounded_open_value_is_read_as_open() {
    for (open, f, want) in [
        (24.32967, 24.3, 24.32967),
        (4.980006, 4.98, 4.980006),
        (4.980006, 5.0, 5.0),
        (4.980006, 4.0, 4.0),
        (1.814, 1.8, 1.8),
    ] {
        assert_eq!(typed(open, f), want, "{open} {f}");
    }
}

#[test]
fn reads_the_answer() {
    let v = json!({ "iris": { "f_number": 5.0, "open": 5.0, "clamped": true, "aperture": { "type": "na", "value": 0.1 } } });
    let i = Iris::read(&v).unwrap();
    assert_eq!(i.own_unit().as_deref(), Some("NA 0.1"));
    assert_eq!(
        clamped_note(&i, 2.0).as_deref(),
        Some("Fully open at F/5: this system does not reach F/2")
    );
    // 開放を丸めて頼んだときも、開放に寄せたことを出す。同じ字の値と、開放より暗い値には出さない
    let i = Iris {
        open: 4.98,
        f_number: 4.98,
        clamped: false,
        ..i
    };
    assert_eq!(
        clamped_note(&i, 5.0).as_deref(),
        Some("Fully open at F/4.98: F/5 is taken as fully open")
    );
    assert_eq!(
        (clamped_note(&i, 4.98), clamped_note(&i, 5.6)),
        (None, None)
    );
    assert_eq!(Iris::read(&json!({ "iris": null })), None);
}
