//! 操作の記録のファイルの形と、流し直しを止める決まり

use lensbench_gui_model::lens_data;
use lensbench_gui_model::record::{Rec, Record, Recording, Replay, FORMAT, VERSION};
use serde_json::{json, Map};

/// 記録のファイルは書いて読むと同じ。面の表の編集も文字で残る
#[test]
fn record_round_trips_through_text() {
    let mut r = Record::new(None);
    r.ops = vec![
        Rec::AddParam {
            param: "1.t".into(),
        },
        Rec::LensData {
            act: lens_data::Act::Edit {
                j: 2,
                col: lens_data::Col::Par(3),
                value: json!(0.1),
            },
        },
        Rec::Undo {
            back: true,
            steps: 1,
        },
        Rec::Build,
    ];
    let text = r.text();
    assert!(text.contains("\"op\": \"add_param\""), "{text}");
    assert!(text.contains("\"par\": 3"), "{text}");
    assert_eq!(Record::read(&text).unwrap(), r);
}

/// 新しい版・ほかの種類のファイルは読まない
#[test]
fn newer_versions_and_other_files_are_refused() {
    let v = json!({"format": FORMAT, "version": VERSION + 1, "ops": []});
    let e = Record::read(&v.to_string()).unwrap_err();
    assert!(e.contains(&(VERSION + 1).to_string()), "{e}");
    assert!(Record::read(&json!({"ops": []}).to_string()).is_err());
    let v = json!({"format": FORMAT, "version": VERSION, "ops": [{"op": "build"}]});
    assert_eq!(Record::read(&v.to_string()).unwrap().ops, vec![Rec::Build]);
}

/// 今の版のファイルの形: 書いた文字のまま固定する（形を変えたら版を上げ、ここも書き直す）
#[test]
fn version_3_files_read() {
    let text = r#"{
  "format": "lensbench-gui-ops",
  "version": 4,
  "start": {"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4}, "blocks": []},
  "ops": [
{"op": "edit", "ops": [{"op": "set_air", "after": "L1", "fields": {"t": 12.5}}, {"op": "set_project", "fields": {"note": null}}]},
{"op": "undo", "back": true, "steps": 2},
{"op": "add_param", "param": "EFFL"},
{"op": "remove_param", "index": 0},
{"op": "cycle_config", "back": false},
{"op": "build"},
{"op": "lens_data", "act": {"edit": {"j": 2, "col": "r", "value": 50.0}}},
{"op": "lens_data", "act": {"edit": {"j": 2, "col": {"par": 3}, "value": 0.1}}},
{"op": "lens_data", "act": {"lock": ["L1", true]}},
{"op": "lens_data", "act": {"fields": {"j": 1, "fields": {"comment": "a"}}}},
{"op": "lens_data", "act": {"data": {"j": 1, "data": {"decenter_x": 0.1}}}},
{"op": "lens_data", "act": {"ops": [{"op": "set_stop", "surface": 3}]}},
{"op": "lens_data", "act": {"drop_override": {"j": 4, "col": "conic"}}}
  ]
}"#;
    let r = Record::read(text).expect("version 4");
    // 前の版（組合せの道の書き換え）は読まない
    let old = text.replace("\"version\": 4", "\"version\": 3");
    assert!(Record::read(&old).unwrap_err().contains('3'));
    let ld = |act| Rec::LensData { act };
    use lens_data::{Act, Col};
    let mut fields = Map::new();
    fields.insert("comment".into(), json!("a"));
    let mut data = Map::new();
    data.insert("decenter_x".into(), json!(0.1));
    assert_eq!(
        r.start,
        Some(
            json!({"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4}, "blocks": []})
        )
    );
    let ops: Vec<lensbench_project::doc_ops::DocOp> = serde_json::from_value(json!([
        {"op": "set_air", "after": "L1", "fields": {"t": 12.5}},
        {"op": "set_project", "fields": {"note": null}}
    ]))
    .unwrap();
    assert_eq!(
        r.ops,
        vec![
            Rec::Edit { ops },
            Rec::Undo {
                back: true,
                steps: 2
            },
            Rec::AddParam {
                param: "EFFL".into()
            },
            Rec::RemoveParam { index: 0 },
            Rec::CycleConfig { back: false },
            Rec::Build,
            ld(Act::Edit {
                j: 2,
                col: Col::R,
                value: json!(50.0)
            }),
            ld(Act::Edit {
                j: 2,
                col: Col::Par(3),
                value: json!(0.1)
            }),
            ld(Act::Lock("L1".into(), true)),
            ld(Act::Fields { j: 1, fields }),
            ld(Act::Data { j: 1, data }),
            ld(Act::Ops(vec![json!({"op": "set_stop", "surface": 3})])),
            ld(Act::DropOverride {
                j: 4,
                col: Col::Conic
            }),
        ]
    );
}

/// 文書に起きた変更だけが残り、始めの文書へ戻してから当てると同じ文書になる
#[test]
fn recorded_changes_lead_from_the_start_to_the_end() {
    use lensbench_docedit::doc_open;
    use lensbench_project::doc_ops;
    let doc = |t: f64| {
        let v = json!({"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
            "blocks": [{"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 20.0, "t": 2.0, "medium": "N-BK7"}, {"radius": -20.0}]}},
                {"type": "air", "t": t}]});
        doc_open::open(&v, "/".as_ref()).unwrap()
    };
    let mut r = Recording::new(Some(doc(5.0)));
    assert!(!r.note(Some(doc(5.0))));
    assert!(!r.note(None));
    assert!(r.note(Some(doc(6.5))));
    assert_eq!(r.file.ops.len(), 1);
    let file = Record::read(&r.file.text()).unwrap();
    let other = doc(9.0);
    let now = doc_ops::apply(&other, &file.start_ops(Some(&other)).unwrap()).unwrap();
    assert_eq!(now, doc(5.0));
    let Rec::Edit { ops } = &file.ops[0] else {
        panic!("{:?}", file.ops)
    };
    let now = doc_ops::apply(&now, ops).unwrap();
    assert_eq!(now, doc(6.5));
    // 始めたときの文書が無ければ、今の文書のまま
    assert_eq!(Record::new(None).start_ops(Some(&now)), Ok(Vec::new()));
}

/// 記録を始めた所より前へは戻さず、止めた後の操作は当てない
#[test]
fn a_replay_stops_at_the_first_failure() {
    let mut r = Replay::new(3);
    assert_eq!(r.may(1, None, 4), Ok(true));
    assert_eq!(r.done(1), None);
    // 1 つ当てた後は、その 1 段だけ戻せる
    assert_eq!(r.may(2, Some(1), 5), Ok(true));
    assert!(r.may(2, Some(2), 5).unwrap_err().contains('3'));
    assert_eq!(r.may(3, None, 5), Ok(false));
    let mut r = Replay::new(1);
    assert_eq!(r.may(1, None, 0), Ok(true));
    assert!(r.done(1).is_some());
    assert!(r.failed(1, "why").contains("why"));
    assert_eq!(r.may(1, None, 0), Ok(false));
}
