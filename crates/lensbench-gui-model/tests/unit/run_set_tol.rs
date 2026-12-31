//! 公差の設定と計算に渡す JSON・公差の表

use std::collections::BTreeMap;

use lensbench_gui_base::sheet::Sheet;
use lensbench_gui_model::run_set::opt::VarRow;
use lensbench_gui_model::run_set::tol::catalog::{from_json, to_json, VendorTol};
use lensbench_gui_model::run_set::tol::sheets::TolSheet;
use lensbench_gui_model::run_set::tol::{
    GroupRow, GroupSheet, LensRow, LensSheet, TolRow, TolSet, DESC,
};
use serde_json::{json, Value};

/// 個別の公差の数は丸めずに欄に出す（表を通して保存しても細かい値が変わらない）
#[test]
fn tolerance_numbers_are_not_rounded() {
    let t = json!({"param": "3.t", "lo": -0.0123456789, "hi": 1.000000001, "pm": 0.1,
        "scale": [1.23456789e-7, 2.0]});
    let r = TolRow::from_json(&t).unwrap();
    assert_eq!(r.lo, "-0.0123456789");
    assert_eq!(r.hi, "1.000000001");
    assert_eq!(r.pm, "0.1");
    assert_eq!(r.scale, "0.000000123456789, 2");
}

/// 設定の欄に値を入れたパネル
fn with(kv: &[(&str, &str)]) -> TolSet {
    TolSet {
        set: kv
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        ..Default::default()
    }
}

/// 欄は TolSpec のスキーマにみなあり、既定は型の Default から取る（GUI に既定値を書かない）
#[test]
fn fields_take_defaults_from_the_type() {
    let d = &DESC;
    let t = lensbench_design::tol_spec::TolSpec::default();
    assert_eq!(d.val(&BTreeMap::new(), "trials"), json!(t.trials));
    assert_eq!(d.val(&BTreeMap::new(), "dist"), json!("normal"));
    assert_eq!(d.val(&BTreeMap::new(), "radial.dist"), json!("uniform"));
    assert_eq!(
        d.val(&BTreeMap::new(), "surrogate_tol"),
        json!(t.surrogate_tol)
    );
    assert_eq!(d.val(&BTreeMap::new(), "percentiles"), json!(t.percentiles));
    assert!(d.on(&BTreeMap::new(), "catalog") && !d.on(&BTreeMap::new(), "radial"));
    // 既定のパネルは設定に何も書かない（読む側の既定と同じ）
    assert_eq!(TolSet::default().spec().unwrap(), json!({"terms": []}));
}

/// 評価関数の欄の既定は公差の型の既定で、選んだものは書かれて読み戻しても残る（最適化の既定と違う）
#[test]
fn the_chosen_merit_is_written_and_read_back() {
    let read = |v: &Value| {
        let p = lensbench_design::tolerance::read_spec(v).unwrap();
        (json!(p.merit), p.rings, json!(p.reference))
    };
    let d = read(&TolSet::default().spec().unwrap());
    assert_eq!(d, (json!("wavefront"), 3, json!("centroid")));
    for (merit, rings, reference) in [
        ("spot", "3", "centroid"),
        ("spot", "5", "chief"),
        ("wavefront", "4", "chief"),
        ("none", "3", "centroid"),
    ] {
        let p = with(&[("merit", merit), ("rings", rings), ("reference", reference)]);
        let v = p.spec().unwrap();
        let want = (json!(merit), rings.parse().unwrap(), json!(reference));
        assert_eq!(read(&v), want);
        let mut q = TolSet::default();
        q.set_spec(&v).unwrap();
        assert_eq!(read(&q.spec().unwrap()), want);
        assert_eq!(q.has_merit(), merit != "none");
        assert_eq!(DESC.val(&q.set, "merit"), json!(merit));
        assert!(q.extra.is_empty(), "{:?}", q.extra);
    }
}

#[test]
fn method_and_surrogate_tol_round_trip() {
    let v = with(&[("surrogate_tol", "0.05")]).spec().unwrap();
    assert!(v.get("method").is_none());
    assert_eq!(v["surrogate_tol"], json!(0.05));
    let mut q = TolSet::default();
    q.set_spec(&v).unwrap();
    assert_eq!(q.set.get("surrogate_tol").map(String::as_str), Some("0.05"));
    assert!(q.extra.is_empty(), "{:?}", q.extra);
    let v = with(&[("method", "full")]).spec().unwrap();
    assert_eq!(v["method"], json!("full"));
    let mut q = TolSet::default();
    q.set_spec(&v).unwrap();
    assert_eq!(q.spec().unwrap(), v);
}

/// 動きに沿った評価: カムの誤差は数でも量ごとのオブジェクトでも戻り、状態の並びは送らない。補償子の「無し」は残る
#[test]
fn along_round_trips_and_replaces_the_states() {
    for cam in ["0.02", r#"{"G2.shift":0.02,"G3.shift":0.01}"#] {
        let mut p = with(&[
            ("along", "true"),
            ("along.points", "5"),
            ("along.cam", cam),
            ("along.focus", "each"),
            ("stopped_as_vignetted", "true"),
        ]);
        p.opt.set.insert("configs".into(), "1, 2".into());
        let v = p.spec().unwrap();
        let cam: Value = serde_json::from_str(cam).unwrap();
        assert_eq!(
            v["along"],
            json!({"points": 5, "cam": cam, "focus": "each"})
        );
        assert_eq!(v["stopped_as_vignetted"], json!(true));
        assert!(v.get("configs").is_none() && p.state_fields().is_empty());
        let mut q = TolSet::default();
        q.set_spec(&v).unwrap();
        assert!(q.extra.is_empty(), "{:?}", q.extra);
        assert_eq!(q.spec().unwrap(), v);
        q.set.remove("along");
        assert!(q.spec().unwrap().get("along").is_none());
    }
    let v = json!({"along": {}, "compensators": []});
    let mut q = TolSet::default();
    q.set_spec(&v).unwrap();
    assert_eq!(
        q.spec().unwrap(),
        json!({"along": {}, "compensators": [], "terms": []})
    );
}

#[test]
fn inverse_and_comp_mode_round_trip() {
    let p = with(&[
        ("comp_mode", "paraxial"),
        ("inverse", "true"),
        ("inverse.increment", "0.003"),
        ("inverse.skip", "lens1 dx, 3.t"),
    ]);
    let v = p.spec().unwrap();
    assert_eq!(v["comp_mode"], json!("paraxial"));
    assert_eq!(
        v["inverse"],
        json!({"increment": 0.003, "skip": ["lens1 dx", "3.t"]})
    );
    let mut q = TolSet::default();
    q.set_spec(&v).unwrap();
    assert_eq!(q.set, p.set);
    assert_eq!(q.spec().unwrap(), v);
    // 上限と増分はどちらか一方。値が数でなければ誤り
    assert!(with(&[("inverse", "true")]).spec().is_err());
    assert!(with(&[
        ("inverse", "true"),
        ("inverse.limit", "1"),
        ("inverse.increment", "1")
    ])
    .spec()
    .is_err());
    assert!(with(&[("inverse", "true"), ("inverse.limit", "x")])
        .spec()
        .is_err());
    // 切った組の欄は書かない
    let v = with(&[("inverse.limit", "0.02")]).spec().unwrap();
    assert!(v.get("inverse").is_none());
    // rtol も欄に
    let w = json!({"inverse": {"limit": 0.02, "rtol": 1e-6}, "trials": 0});
    let mut r = TolSet::default();
    r.set_spec(&w).unwrap();
    assert!(r.extra.is_empty(), "{:?}", r.extra);
    assert_eq!(r.spec().unwrap()["inverse"], w["inverse"]);
}

#[test]
fn spec_round_trip() {
    let mut p = with(&[
        ("trials", "50"),
        ("preset", "precision"),
        ("radial", "true"),
    ]);
    p.lenses.push(LensRow {
        name: "L1".into(),
        preset: "none".into(),
        ..Default::default()
    });
    p.lenses.push(LensRow {
        name: "L2".into(),
        preset: "high".into(),
        ..Default::default()
    });
    p.groups.push(GroupRow {
        name: "G1".into(),
        decenter: "0.05".into(),
        ..Default::default()
    });
    p.tols.push(TolRow {
        param: "3.t".into(),
        pm: "0.02".into(),
        dist: "end".into(),
        ..Default::default()
    });
    p.opt.vars.push(VarRow {
        name: "9.t".into(),
        lo: "-1".into(),
        ..Default::default()
    });
    let v = p.spec().unwrap();
    assert_eq!(v["trials"], json!(50));
    assert_eq!(v["preset"], json!("precision"));
    assert_eq!(v["lenses"], json!({"L1": null, "L2": "high"}));
    assert_eq!(v["groups"], json!({"G1": {"decenter": 0.05}}));
    assert_eq!(
        v["tols"],
        json!([{"param": "3.t", "pm": 0.02, "dist": "end"}])
    );
    assert_eq!(v["compensators"], json!([{"param": "9.t", "lo": -1.0}]));
    assert_eq!(v["radial"], json!({}));
    // 計算の側が読める
    lensbench_design::tolerance::read_spec(&v).unwrap();
    let mut q = TolSet::default();
    q.set_spec(&v).unwrap();
    assert_eq!(q.spec().unwrap(), v);
    // 保存するファイル（先頭に $schema）を読み戻しても同じ。$schema は計算の設定に入れない
    let saved = lensbench_project::schema::pretty_with_schema(&v, "tolerance");
    let file: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(
        file["$schema"],
        lensbench_project::schema::url("tolerance").as_str()
    );
    let mut q = TolSet::default();
    q.set_spec(&file).unwrap();
    assert_eq!(q.spec().unwrap(), v);
    // 円の中の正規分布（σ の数つきは選択肢に無くてもそのまま）
    let mut r = v.clone();
    r["radial"] = json!({"dist": "normal:3"});
    let mut q = TolSet::default();
    q.set_spec(&r).unwrap();
    assert!(DESC.on(&q.set, "radial"));
    assert_eq!(q.spec().unwrap(), r);
    // 欄のない項目は残す
    let mut w = v.clone();
    w["percentiles"] = json!([50, 99]);
    w["tols"]
        .as_array_mut()
        .unwrap()
        .push(json!({"params": ["1.r", "2.r"], "pm": 0.01, "relative": true}));
    q.set_spec(&w).unwrap();
    let back = q.spec().unwrap();
    assert_eq!(back["percentiles"], json!([50, 99]));
    // 複数のパラメータの公差も欄に出す（並びの順のまま）
    assert_eq!(back["tols"], w["tols"]);
    assert!(!q.extra.contains_key("tols"));
    assert_eq!(q.set.get("percentiles").map(String::as_str), Some("50, 99"));
    // catalog_tols・samples・threads は欄に。欄で書けない catalog_tols はそのまま残す
    let mut w = v.clone();
    w["catalog_tols"] = json!({"Edmund": {"thickness": 0.05}, "*": "precision"});
    w["samples"] = json!(true);
    w["threads"] = json!(4);
    q.set_spec(&w).unwrap();
    assert_eq!(q.catalog_tols.len(), 2);
    assert!(DESC.on(&q.set, "samples"));
    assert_eq!(DESC.val(&q.set, "threads"), json!(4));
    assert_eq!(q.spec().unwrap(), w);
    w["catalog_tols"] = json!({"A": {"rules": [{"dia_lt": 5, "dia_le": 6}]}});
    q.set_spec(&w).unwrap();
    assert!(q.catalog_tols.is_empty());
    assert_eq!(q.spec().unwrap()["catalog_tols"], w["catalog_tols"]);
}

/// 個別の公差を足しても、表に出している既定の組は変わらない。個別の公差だけのファイルは「組なし」で開く
#[test]
fn listed_tols_keep_the_shown_set() {
    let mut t = with(&[]);
    assert!(t.spec().unwrap().get("preset").is_none());
    t.set_spec(&json!({"preset": "commercial", "tols": [{"param": "1.t", "pm": 0.05}]}))
        .unwrap();
    t.set.remove("preset");
    assert_eq!(t.spec().unwrap()["preset"], "commercial");
    t.set_spec(&json!({"tols": [{"param": "1.t", "pm": 0.05}]}))
        .unwrap();
    let v = t.spec().unwrap();
    assert_eq!(
        (&v["preset"], &v["catalog"]),
        (&json!("none"), &json!(false))
    );
}

/// 開いて組み直した設定は、読んだ設定と同じ組・同じカタログの公差になる（null・書いた true も）
#[test]
fn an_opened_set_means_the_same_as_the_file() {
    use lensbench_design::tol_spec::TolSpec;
    let tols = json!([{"param": "1.t", "pm": 0.05}]);
    let read = |v: &serde_json::Value| -> (String, bool) {
        let t: TolSpec = serde_json::from_value(v.clone()).unwrap();
        (t.lens_set().to_string(), t.catalog_lenses())
    };
    for extra in [
        json!({}),
        json!({"preset": null}),
        json!({"preset": null, "catalog_tols": null}),
        json!({"catalog_tols": null}),
        json!({"catalog_tols": {"ACME": {"thickness": 0.1}}}),
        json!({"catalog": true}),
        json!({"catalog": false}),
        json!({"catalog": null}),
        json!({"preset": "none"}),
        json!({"preset": "precision", "catalog": false}),
    ] {
        for listed in [false, true] {
            let mut v = extra.clone();
            if listed {
                v["tols"] = tols.clone();
            }
            let mut t = with(&[]);
            t.set_spec(&v).unwrap();
            assert_eq!(read(&t.spec().unwrap()), read(&v), "{v}");
        }
    }
}

#[test]
fn tol_rows_cover_items() {
    // 個別の公差の項目（lo・hi・params・scale・label・分布の書き方）は欄で読み書きして元に戻る
    let items = [
        json!({"param": "3.t", "lo": -0.01, "hi": 0.03}),
        json!({"params": ["1.r", "2.r"], "pm": 0.01, "relative": true, "scale": [1.0, -1.0], "label": "R pair"}),
        json!({"params": ["5.t"], "pm": 0.02, "dist": "normal:3"}),
        json!({"param": "4.tx", "pm": 0.1, "dist": "disc_x"}),
        json!({"param": "3.irr", "lo": -0.3, "hi": 0.3, "label": "TEXI 3 9",
            "zernike": {"order": "fringe", "from": 4, "to": 9}}),
    ];
    for t in &items {
        let r = TolRow::from_json(t).unwrap();
        assert_eq!(r.to_json().unwrap().as_ref(), Some(t), "{t}");
    }
    // 欄で表せない書き方は None（そのまま残す）
    assert!(TolRow::from_json(&json!({"param": "3.t", "pm": "x"})).is_none());
    assert!(TolRow::from_json(&json!({"param": "3.t", "pm": 1, "other": 1})).is_none());
    // ± と範囲の両方、範囲の片方だけは誤り
    let mut r = TolRow::from_json(&items[0]).unwrap();
    r.pm = "0.1".into();
    assert!(r.to_json().is_err());
    r.pm.clear();
    r.hi.clear();
    assert!(r.to_json().is_err());
    assert_eq!(TolRow::default().to_json(), Ok(None));
}

/// レンズ L1（カタログの玉）・L2 と群 G の系
fn units() -> Vec<lensbench_gui_model::lens_data::Unit> {
    use lensbench_project::surface_view::LensView;
    let u = |name: &str, lens| lensbench_gui_model::lens_data::Unit {
        name: name.into(),
        lens,
        ..Default::default()
    };
    let lens = |vendor: Option<&str>| LensView {
        dia: Some(20.0),
        efl: Some(50.0),
        glasses: 1,
        vendor: vendor.map(Into::into),
        aliases: vec![if vendor.is_some() { "lens1" } else { "lens2" }.into()],
    };
    vec![
        u("L1", Some(lens(Some("Acme Optics")))),
        u("L2", Some(lens(None))),
        u("G", None),
    ]
}

/// レンズの表: システムのレンズが足さなくても並び、当たっている値が薄く出る。書いた項目だけ設定に入る
#[test]
fn lens_sheet_lists_all_lenses_with_values_in_effect() {
    let us = units();
    let mut p = TolSet::default();
    let hint = |p: &mut TolSet, r, c| LensSheet::new(p, &us).cell(r, c).hint;
    let sh = LensSheet::new(&mut p, &us);
    assert_eq!((sh.rows(), sh.cols()), (3, 12));
    assert_eq!(sh.cell(1, 0).text, "L1");
    // 一般の組と、カタログの玉の公差（曲率半径 0・焦点距離 2 %）
    assert_eq!(hint(&mut p, 2, 2), "0.002");
    assert_eq!(hint(&mut p, 1, 2), "0");
    // 小さい値も指数にしない（列の幅で切れると違う値に見える）
    assert_eq!(hint(&mut p, 2, 6), "0.001");
    p.set.insert("preset".into(), "precision".into());
    assert_eq!(hint(&mut p, 2, 6), "0.0005");
    assert_eq!(hint(&mut p, 2, 5), "0.01667");
    p.set.clear();
    assert_eq!(hint(&mut p, 1, 3), "0.02");
    // 見るだけでは設定は変わらない
    assert_eq!(p.spec().unwrap(), TolSet::default().spec().unwrap());
    // 全部のレンズの行: 組と、項目
    LensSheet::new(&mut p, &us).set(0, 1, "high").unwrap();
    LensSheet::new(&mut p, &us).set(0, 8, "0.3").unwrap();
    LensSheet::new(&mut p, &us).set(2, 4, "0.07").unwrap();
    LensSheet::new(&mut p, &us).set(2, 1, "precision").unwrap();
    assert_eq!(hint(&mut p, 1, 8), "0.3");
    assert_eq!(hint(&mut p, 2, 2), "0.001");
    let v = p.spec().unwrap();
    assert_eq!(v["preset"], json!("high"));
    assert_eq!(
        v["lenses"],
        json!({"*": {"decenter": 0.3}, "L2": {"preset": "precision", "thickness": 0.07}})
    );
    lensbench_design::tolerance::read_spec(&v).unwrap();
    let mut q = TolSet::default();
    q.set_spec(&v).unwrap();
    assert_eq!(q.spec().unwrap(), v);
    // 全部のレンズの組を "*" に書いたファイルは、設定の組として読む
    q.set_spec(&json!({"lenses": {"*": {"preset": "high", "tilt": 0.1}}}))
        .unwrap();
    assert_eq!(
        LensSheet::new(&mut q, &us).cell(0, 1).text,
        "high",
        "{:?}",
        q.set
    );
    // 負の値は断る。行を消すと書いた値だけ消え、システムのレンズは残る
    assert!(LensSheet::new(&mut p, &us).set(2, 4, "-1").is_err());
    let mut sh = LensSheet::new(&mut p, &us);
    sh.remove(0..=2).unwrap();
    assert_eq!(sh.rows(), 3);
    assert_eq!(p.spec().unwrap(), TolSet::default().spec().unwrap());
    // システムに無い名前の行は注意つきで残り、消せる
    p.lenses.push(LensRow {
        name: "X".into(),
        preset: "high".into(),
        ..Default::default()
    });
    let mut sh = LensSheet::new(&mut p, &us);
    assert!(sh.cell(3, 0).warn && sh.can_remove(3) && !sh.can_remove(2));
    // 行の全体を選んだ Delete: 決まった行は値を空に、足した行があれば行ごと
    use lensbench_gui_base::sheet::{deleting, Deleting};
    assert!(matches!(
        deleting(&sh, (1..=2, 0..=11), true),
        Deleting::Cells(_)
    ));
    assert_eq!(deleting(&sh, (2..=3, 0..=11), true), Deleting::Rows(2..=3));
    sh.remove(3..=3).unwrap();
    assert!(p.lenses.is_empty());
}

/// lens1 … の名前で書いた設定は、そのレンズの行に出る。同じレンズを別の名前で 2 回書いた行は注意つきで並べる
#[test]
fn lens_sheet_shows_alias_rows_on_their_lens() {
    let us = units();
    let mut p = TolSet::default();
    let v = json!({"lenses": {"lens2": {"thickness": 0.07}}});
    p.set_spec(&v).unwrap();
    let mut sh = LensSheet::new(&mut p, &us);
    assert_eq!((sh.rows(), sh.cell(2, 4).text.as_str()), (3, "0.07"));
    sh.set(2, 5, "0.2").unwrap();
    assert_eq!(p.lenses.len(), 1);
    p.set_spec(&json!({"lenses": {"L2": "high", "lens2": "precision"}}))
        .unwrap();
    let sh = LensSheet::new(&mut p, &us);
    assert_eq!((sh.rows(), sh.cell(2, 1).text.as_str()), (4, "high"));
    assert!(sh.cell(3, 0).warn && sh.can_remove(3));
}

#[test]
fn tolerance_sheets_round_trip() {
    let us = units();
    let mut p = TolSet::default();
    LensSheet::new(&mut p, &us)
        .set(1, 4, "0.0123456789")
        .unwrap();
    LensSheet::new(&mut p, &us).set(1, 11, "front").unwrap();
    lensbench_gui_base::sheet::round_trip_check(&LensSheet::new(&mut p, &us)).unwrap();
    let mut groups = Vec::new();
    let mut gs = GroupSheet::new(&mut groups, &us);
    assert_eq!(gs.rows(), 1);
    gs.set(0, 1, "0.01").unwrap();
    lensbench_gui_base::sheet::round_trip_check(&gs).unwrap();
    assert_eq!(groups[0].name, "G");
    // 分布（見せる字は訳した名前、写す字は鍵）・相対・係数の入った行も
    let t = json!({"param": "3.t", "lo": -0.0123456789, "hi": 1.000000001});
    let u = json!({"param": "5.r", "pm": 0.01, "relative": true, "dist": "uniform",
        "scale": [1.23456789e-7, 2.0]});
    let mut tols = vec![
        TolRow::from_json(&t).unwrap(),
        TolRow::from_json(&u).unwrap(),
    ];
    assert_eq!(tols[1].dist, "uniform");
    lensbench_gui_base::sheet::round_trip_check(&TolSheet {
        tols: &mut tols,
        sys: &Default::default(),
        names: Vec::new(),
    })
    .unwrap();
}

#[test]
fn vendor_tolerances_round_trip_and_rules_apply() {
    let v = json!({
        "Edmund": { "thickness": 0.1, "focal_rel": 0.01,
            "rules": [{ "dia_lt": 10, "focal_rel": 0.02 }, { "dia_ge": 12, "dia_le": 25, "cemented": true, "wedge": 0.05 }] },
        "Thorlabs": "precision",
        "*": null,
    });
    let t = from_json(&v).unwrap();
    assert_eq!(t.len(), 3);
    assert_eq!(to_json(&t).unwrap().unwrap(), v);
    // 公差の計算が読める（条件が当たる）
    let base = lensbench_design::montecarlo::LensTol::preset("commercial").unwrap();
    let g = lensbench_design::tolerance::LensGeom {
        dia: 8.0,
        efl: 50.0,
        glasses: 1,
    };
    let r = lensbench_design::tolerance::catalog_rule(&v["Edmund"], base, g, "Edmund")
        .unwrap()
        .unwrap();
    assert_eq!((r.thickness, r.focal_rel), (0.1, 0.02));
    // 同じ量の同じ向きの条件が 2 つは欄で書けない
    assert!(from_json(&json!({ "A": { "rules": [{ "dia_lt": 5, "dia_le": 6 }] } })).is_err());
    // 数でない値は誤り
    let bad = vec![VendorTol {
        vendor: "X".into(),
        fields: std::array::from_fn(|i| if i == 0 { "abc".into() } else { String::new() }),
        ..Default::default()
    }];
    assert!(to_json(&bad).is_err());
}

/// カムの誤差の空の欄は「なし」と見せる（数の見本は、入っている値に見える）
#[test]
fn an_empty_cam_error_reads_as_none() {
    let of = |k: &str| {
        lensbench_gui_model::run_set::tol::FIELDS
            .iter()
            .find(|f| f.name == k)
    };
    assert_eq!(of("along.cam").unwrap().hint, Some("None"));
}
