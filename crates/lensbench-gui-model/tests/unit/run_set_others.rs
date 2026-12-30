//! ズーム軌跡・熱の構成の設定と計算に渡す JSON

use lensbench_gui_model::run_set::thermal::ThermalSet;
use lensbench_gui_model::run_set::zoom::sheets::{StateSheet, VarSheet};
use lensbench_gui_model::run_set::zoom::{fill, params, saved, starts, Cand};
use lensbench_project::{ZoomSaved, ZoomStateRow as StateRow, ZoomVarRow as VarRow};
use serde_json::json;
use std::collections::BTreeMap;

/// ズームの設定は設定・プロジェクトに残る（既定のままなら残さない、結果は残さない）
#[test]
fn gpn14_zoom_settings_round_trip() {
    assert!(saved(&ZoomSaved::default()).is_none());
    let mut p = ZoomSaved::default();
    p.vars.push(VarRow {
        name: "G2.shift".into(),
        lo: "-1".into(),
        ..Default::default()
    });
    p.states.insert(
        "tele".into(),
        StateRow {
            on: false,
            target: "50".into(),
        },
    );
    p.pmag = true;
    let v = saved(&p).unwrap();
    let q: ZoomSaved = serde_json::from_value(v).unwrap();
    assert_eq!(
        (q.vars.clone(), q.states.clone(), q.pmag),
        (p.vars, p.states, true)
    );
}

#[test]
fn params_follow_rows() {
    let cands: Vec<Cand> = ["wide", "mid", "tele"]
        .map(|x| (false, x.to_string()))
        .to_vec();
    let mut p = ZoomSaved::default();
    assert!(params(&p, &cands).is_err());
    p.vars.push(VarRow {
        name: "G2.shift".into(),
        ..Default::default()
    });
    p.vars.push(VarRow {
        name: "G3.shift".into(),
        lo: "-10".into(),
        hi: "30".into(),
    });
    // 目標がすべて空なら efl を送らない
    let v = params(&p, &cands).unwrap();
    assert_eq!(v["configs"], json!(["wide", "mid", "tele"]));
    assert!(v.get("efl").is_none());
    assert_eq!(
        v["vars"],
        json!([{ "name": "G2.shift" }, { "name": "G3.shift", "lo": -10.0, "hi": 30.0 }])
    );
    p.states.insert(
        "wide".into(),
        StateRow {
            on: true,
            target: "140".into(),
        },
    );
    p.states.insert(
        "mid".into(),
        StateRow {
            on: false,
            target: "160".into(),
        },
    );
    p.pmag = true;
    let v = params(&p, &cands).unwrap();
    assert_eq!(v["configs"], json!(["wide", "tele"]));
    assert_eq!(v["pmag"], json!([140.0, null]));
    // .zmx の構成は番号で
    let v = params(&p, &[(true, "2".into())]).unwrap();
    assert_eq!(v["configs"], json!([2]));
    p.states.insert(
        "2".into(),
        StateRow {
            on: true,
            target: "x".into(),
        },
    );
    assert!(params(&p, &[(true, "2".into())]).is_err());
}

#[test]
fn fields_make_the_request_and_come_back() {
    let set = |t: &str, p: &str| ThermalSet {
        temps: t.into(),
        pressures: p.into(),
        ..Default::default()
    };
    let p = set(" -20, 60 ", "");
    let v = p.params().unwrap();
    assert_eq!(v, json!({ "temps": [-20.0, 60.0] }));
    let mut q = ThermalSet::default();
    assert!(q.is_empty());
    q.set_params(&v).unwrap();
    assert_eq!((q.temps.as_str(), q.pressures.as_str()), ("-20, 60", ""));
    assert_eq!(q.params().unwrap(), v);
    let al = ThermalSet {
        housing_tce: "23.6".into(),
        ..p.clone()
    };
    let v = al.params().unwrap();
    assert_eq!(v, json!({ "temps": [-20.0, 60.0], "housing_tce": 23.6 }));
    q.set_params(&v).unwrap();
    assert_eq!(q.housing_tce, "23.6");
    for bad in [
        set("", ""),
        set("20, x", ""),
        set("20, inf", ""),
        set("20, 30", "1"),
    ] {
        assert!(bad.params().is_err(), "{} / {}", bad.temps, bad.pressures);
    }
    assert!(q.set_params(&json!({ "temp": [1] })).is_err());
}

#[test]
fn zoom_sheets_round_trip() {
    let mut vars = vec![VarRow {
        name: "G2.shift".into(),
        lo: "-1".into(),
        ..Default::default()
    }];
    lensbench_gui_base::sheet::round_trip_check(&VarSheet {
        vars: &mut vars,
        sys: &Default::default(),
        doc: None,
        names: Vec::new(),
    })
    .unwrap();
    // 使う状態・目標・.zmx の構成（見せる字は「Config 2」）の行も
    let mut states = BTreeMap::new();
    states.insert(
        "W".to_string(),
        StateRow {
            on: true,
            target: "35.5".into(),
        },
    );
    let cands = vec![
        (false, "W".to_string()),
        (false, "T".to_string()),
        (true, "2".to_string()),
    ];
    lensbench_gui_base::sheet::round_trip_check(&StateSheet {
        states: &mut states,
        cands: &cands,
    })
    .unwrap();
}

/// 「状態から入れる」: 状態と目標は置き換え、同じ名前のパラメータの範囲は残す。違うパラメータが無ければ行はそのまま
#[test]
fn zoom_is_filled_in_from_the_states() {
    let row = |n: &str, lo: &str| VarRow {
        name: n.into(),
        lo: lo.into(),
        ..Default::default()
    };
    let mut z = ZoomSaved {
        vars: vec![row("G3.shift", "-1"), row("7.t", "2")],
        ..Default::default()
    };
    z.states.insert("gone".into(), StateRow::default());
    let mut v = json!({
        "quantity": "pmag",
        "states": [{ "name": "a", "value": -0.123456789012 }, { "name": "b", "value": null }],
        "vars": [{ "name": "G2.shift", "values": [0, 1] }, { "name": "G3.shift", "values": [0, 2] }],
        "notes": ["left out"],
    });
    let said = fill(&mut z, &v);
    assert!(said.contains('2') && said.ends_with("left out"), "{said}");
    assert!(z.pmag);
    let on = |t: &str| StateRow {
        on: true,
        target: t.into(),
    };
    let want = [("a".into(), on("-0.1234568")), ("b".into(), on(""))];
    assert_eq!(z.states, BTreeMap::from(want));
    assert_eq!(z.vars, [row("G2.shift", ""), row("G3.shift", "-1")]);
    v["vars"] = json!([]);
    let was = z.vars.clone();
    fill(&mut z, &v);
    assert_eq!(z.vars, was);
}

/// 解き始めの値: 状態の値、無ければ基本の値。文書で引けない名前には出さない
#[test]
fn zoom_parameters_tell_their_starting_values() {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/projects/P17_zoom_three_groups.json"
    );
    let t = lensbench_project::Project::from_json(&std::fs::read_to_string(p).unwrap()).unwrap();
    let s = starts(&t, "G3.shift").unwrap();
    assert!(s.ends_with("wide 0, mid 6, tele 14"), "{s}");
    let s = starts(&t, "d1.t").unwrap();
    assert!(s.ends_with("wide 40, mid 40, tele 40"), "{s}");
    for n in ["7.t", "G9.shift", "G2.decenter", ""] {
        assert_eq!(starts(&t, n), None, "{n}");
    }
}

/// 範囲の薄い字: 空欄のままなら 0 で止まる間隔は下限が 0（ミラーの後ろの面の番号の名前は、面の表の値が負なので上限が 0）。
/// 群の移動と、負の値の状態がある間隔は止まらない
#[test]
fn zoom_ranges_show_where_an_open_gap_stops() {
    use lensbench_gui_base::sheet::Sheet;
    let p = lensbench_project::Project::from_json(
        &json!({
            "format": "lensbench-project", "format_version": 2,
            "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4.0},
            "blocks": [
                {"type": "air", "id": "d1", "t": 40.0},
                {"type": "air", "id": "d2", "t": 5.0},
            ],
            "states": [{"name": "tele", "set": {"d2": {"t": -1.0}}}]
        })
        .to_string(),
    )
    .unwrap();
    let face = |mirror: bool| (String::new(), String::new(), mirror);
    let sys = lensbench_gui_model::run_set::names::Sys {
        surfs: vec![face(false), face(true), face(false)],
        airs: vec![None, Some("d1".into()), Some("d2".into())],
        ..Default::default()
    };
    let mut vars: Vec<VarRow> = ["d1.t", "1.t", "d2.t", "G2.shift"]
        .map(|name| VarRow {
            name: name.into(),
            ..Default::default()
        })
        .into();
    let sh = VarSheet {
        vars: &mut vars,
        sys: &sys,
        doc: Some(&p),
        names: Vec::new(),
    };
    let hints = [0, 1, 2, 3].map(|i| [1, 2].map(|c| sh.cell(i, c).hint));
    assert_eq!(
        hints,
        [["0", "∞"], ["−∞", "0"], ["−∞", "∞"], ["−∞", "∞"]].map(|h| h.map(String::from))
    );
}
