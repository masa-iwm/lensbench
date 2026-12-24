//! ズーム軌跡・熱の構成の設定と計算に渡す JSON

use lensbench_gui_model::run_set::thermal::ThermalSet;
use lensbench_gui_model::run_set::zoom::sheets::{StateSheet, VarSheet};
use lensbench_gui_model::run_set::zoom::{params, saved, Cand};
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
    };
    let p = set(" -20, 60 ", "");
    let v = p.params().unwrap();
    assert_eq!(v, json!({ "temps": [-20.0, 60.0] }));
    let mut q = ThermalSet::default();
    assert!(q.is_empty());
    q.set_params(&v).unwrap();
    assert_eq!((q.temps.as_str(), q.pressures.as_str()), ("-20, 60", ""));
    assert_eq!(q.params().unwrap(), v);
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
