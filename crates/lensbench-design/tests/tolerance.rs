//! モンテカルロ公差の設定の JSON: 簡易設定の名前（ブロックの id）、カタログの玉の既定、上書き、誤りの検出

use lensbench_core::param::{Kind, Param};
use lensbench_core::System;
use lensbench_design::montecarlo::Dist;
use lensbench_design::tolerance::{
    catalog_vendors, compensators_csv, out_opts, result_json, reversed_lenses, spec_from_json,
    spec_from_json_with, tilt_pairs,
};
use lensbench_project::{expand, Env, ExpandOpts, Project};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const P: &str = r#"{"glass_catalogs": ["SCHOTT"],
  "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 10},
  "fields": {"type": "angle", "points": [[0, 0], [0, 3]]},
  "blocks": [
    {"type": "lens", "id": "L1", "source": {"surfaces": [{ "radius": 40, "t": 4, "medium": "N-BK7" }, {"radius": -60}]}},
    {"type": "air", "id": "d1", "t": 2},
    {"type": "stop"},
    {"type": "air", "t": 3},
    {"type": "group", "id": "G", "blocks": [
      {"type": "lens", "id": "L2", "source": {"surfaces": [{ "radius": 50, "t": 3, "medium": "N-BK7" }, {"radius": 0}]}}]},
    {"type": "air", "t": 40}
  ]}"#;

fn sys() -> (Project, System) {
    let p = Project::from_json(P).unwrap();
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let s = expand(&p, &env, &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap();
    (p, s)
}

fn labels(v: &serde_json::Value, s: &System, vendors: &HashMap<String, String>) -> Vec<String> {
    let m = spec_from_json(v, vec![s.clone()], vendors).unwrap();
    m.tols.iter().map(|t| t.label.clone()).collect()
}

#[test]
fn names_and_catalog_defaults() {
    let (p, s) = sys();
    // ブロックの id が玉の名前になる。群 G は玉 L2 と同じ範囲なので玉として扱う
    let l = labels(&json!({}), &s, &HashMap::new());
    for k in [
        "L1 R1",
        "L1 R2",
        "L1 thickness 1",
        "L1 decenter x",
        "L1 wedge y",
        "L1 space after",
        "L2 R1",
        "L2 tilt y",
    ] {
        assert!(l.iter().any(|x| x == k), "{k} が {l:?} にない");
    }
    // 平面（R=0）の曲率半径の公差は作らない、最後の玉の後の間隔（ピント）も作らない
    assert!(!l.iter().any(|x| x == "L2 R2" || x == "L2 space after"));
    // カタログの玉: 曲率半径ごとではなく焦点距離（メーカーによらない既定 ±2%・中心厚 ±0.1）
    let mut vd = HashMap::new();
    vd.insert("L1".to_string(), "Acme Optics".to_string());
    let m = spec_from_json(&json!({}), vec![s.clone()], &vd).unwrap();
    let f = m
        .tols
        .iter()
        .find(|t| t.label == "L1 focal length")
        .unwrap();
    assert_eq!(f.params.len(), 2);
    assert!((f.hi - 0.02).abs() < 1e-15 && f.relative);
    assert!(!m.tols.iter().any(|t| t.label == "L1 R1"));
    let ct = m.tols.iter().find(|t| t.label == "L1 thickness 1").unwrap();
    assert_eq!(ct.hi, 0.1);
    // メーカーの公差（名前の一部・大文字小文字によらない）と、外径・焦点距離の規則。L1 は外径 = 既定の semi から
    let g = |v: serde_json::Value| {
        let m = spec_from_json(&v, vec![s.clone()], &vd).unwrap();
        let h = |l: &str| m.tols.iter().find(|t| t.label == l).map(|t| t.hi);
        (h("L1 thickness 1"), h("L1 focal length"), h("L1 wedge x"))
    };
    let (ct, fr, _) = g(
        json!({"catalog_tols": {"acme": {"thickness": 0.15, "focal_rel": 0.01}}, "lenses": {"L2": null}}),
    );
    assert_eq!((ct, fr), (Some(0.15), Some(0.01)));
    let (ct, fr, w) = g(
        json!({"catalog_tols": {"ACME": {"thickness": 0.15, "focal_rel": 0.01,
        "rules": [{"dia_lt": 1000, "focal_rel": 0.03}, {"dia_gt": 1000, "thickness": 0.5}, {"efl_gt": 10, "efl_lt": 1000, "wedge": 0.02}]}}}),
    );
    assert_eq!((ct, fr, w), (Some(0.15), Some(0.03), Some(0.02)));
    // 単レンズ（L1 は 1 枚）か貼り合わせか
    let (ct, _, _) = g(
        json!({"catalog_tols": {"ACME": {"rules": [{"cemented": true, "thickness": 0.2}, {"cemented": false, "thickness": 0.12}]}}}),
    );
    assert_eq!(ct, Some(0.12));
    // "*" はほかのメーカー
    let (ct, _, _) =
        g(json!({"catalog_tols": {"OTHER": {"thickness": 0.3}, "*": {"thickness": 0.2}}}));
    assert_eq!(ct, Some(0.2));
    // 規則の項目の誤り
    assert!(spec_from_json(
        &json!({"catalog_tols": {"ACME": {"rules": [{"dia_lt": 5, "thick": 1}]}}}),
        vec![s.clone()],
        &vd
    )
    .is_err());
    let m = spec_from_json(&json!({"lenses": {"L2": null}}), vec![s.clone()], &vd).unwrap();
    assert!(!m.tols.iter().any(|t| t.label.starts_with("L2")));
    // catalog_vendors はプロジェクトのカタログのブロックだけ
    assert!(catalog_vendors(&p).is_empty());
    let q = Project::from_json(&P.replace(
        r#"{"surfaces": [{ "radius": 40, "t": 4, "medium": "N-BK7" }, {"radius": -60}]}"#,
        r#"{"catalog": {"vendor": "Acme Optics", "part": "P-1"}}"#,
    ))
    .unwrap();
    assert_eq!(
        catalog_vendors(&q).get("L1").map(|x| x.as_str()),
        Some("Acme Optics")
    );
}

#[test]
fn explicit_tols_compensators_and_result() {
    let (_, s) = sys();
    let v = json!({
        "preset": "none", "trials": 6, "seed": 3, "dist": "uniform",
        "tols": [{"param": "L1.dy", "pm": 0.05, "dist": "end"}, {"params": ["1.r", "2.r"], "lo": -0.01, "hi": 0.01, "relative": true, "label": "f"}],
        "groups": {"G": {"decenter": 0.0}},
        "compensators": ["G.shift=-2:2"],
        "terms": [{"type": "paraxial", "q": "efl", "target": 0}],
        "percentiles": [50],
    });
    let m = spec_from_json(&v, vec![s.clone()], &HashMap::new()).unwrap();
    assert_eq!(m.tols.len(), 2);
    assert_eq!(m.tols[1].label, "f");
    assert_eq!(m.problem.vars.len(), 1);
    // 既定の評価関数（視野 2 つ）＋ 足した項
    assert_eq!(m.problem.terms.len(), 3);
    let r = lensbench_design::montecarlo::run(&m).unwrap();
    let out = result_json(&m, &r, &out_opts(&v).unwrap());
    assert_eq!(out["trials"], 6);
    assert_eq!(out["sensitivity"].as_array().unwrap().len(), 2);
    assert_eq!(out["merit"]["percentiles"].as_array().unwrap().len(), 1);
    // end の分布: ずれは ±0.05 のどちらか
    for t in &r.trials {
        assert!(t.deltas[0].abs() == 0.05);
    }
    // 誤り
    for bad in [
        json!({"trails": 1}),
        json!({"lenses": {"X9": null}}),
        json!({"tols": [{"param": "1.t"}]}),
        json!({"preset": "best"}),
        json!({"lenses": {"L1": {"wedgee": 1}}}),
    ] {
        assert!(
            spec_from_json(&bad, vec![s.clone()], &HashMap::new()).is_err(),
            "{bad}"
        );
    }
}

/// 個別の公差 `tols` を書いて組 `preset` を書かなければ、玉の既定の公差（カタログの玉の公差も）は足さない
#[test]
fn listed_tols_alone_add_no_lens_set() {
    let (_, s) = sys();
    let vendors = HashMap::from([("L1".to_string(), "ACME".to_string())]);
    let count = |v: serde_json::Value| {
        let m = spec_from_json(&v, vec![s.clone()], &vendors).unwrap();
        m.tols.len()
    };
    let tols = json!([{"param": "1.t", "pm": 0.05}]);
    let all = count(json!({}));
    assert!(all > 10);
    assert_eq!(count(json!({"tols": tols})), 1);
    assert_eq!(count(json!({"tols": []})), all);
    assert_eq!(
        count(json!({"tols": tols, "preset": "commercial"})),
        all + 1
    );
    // 玉ごとに書いた公差はそのまま足す
    let one = json!({"L2": {"thickness": 0.1}});
    assert_eq!(count(json!({"tols": tols, "lenses": one})), 2);
    let acme = json!({"ACME": {"thickness": 0.1}});
    assert!(count(json!({"tols": tols, "catalog_tols": acme})) > 1);
    // 書いた catalog には従う
    assert!(count(json!({"tols": tols, "catalog": true})) > 1);
    assert_eq!(
        count(json!({"tols": tols, "catalog": false, "catalog_tols": acme})),
        1
    );
}

#[test]
fn compensator_per_config() {
    // 構成ごとの補償子: configs を書いた補償子はその構成だけに効く。構成ごとに別の値になる
    let (_, s) = sys();
    let s2 = s.clone();
    let v = json!({
        "preset": "none", "trials": 3, "seed": 5, "dist": "uniform", "sensitivity": false,
        "tols": [{"param": "L1.dy", "pm": 0.05}],
        "groups": {"G": {"decenter": 0.0}},
        "compensators": [{"param": "G.shift", "lo": -2, "hi": 2, "configs": [1]},
                         {"param": "G.shift", "lo": -2, "hi": 2, "configs": [2]}],
    });
    let m = spec_from_json(&v, vec![s.clone(), s2.clone()], &HashMap::new()).unwrap();
    assert_eq!(m.problem.vars[0].configs, Some(vec![0]));
    assert_eq!(m.problem.vars[1].configs, Some(vec![1]));
    let r = lensbench_design::montecarlo::run(&m).unwrap();
    let out = result_json(&m, &r, &out_opts(&v).unwrap());
    assert_eq!(out["compensators"][1]["configs"], json!([2]));
    assert!(out["compensators"][0]["configs"] == json!([1]));
    for bad in [
        json!({"compensators": [{"param": "G.shift", "configs": [0]}]}),
        json!({"compensators": [{"param": "G.shift", "configs": 1}]}),
        json!({"compensators": [{"param": "G.shift", "config": [1]}]}),
        json!({"compensators": [{"param": "G.shift", "configs": [3]}], "trials": 1}),
    ] {
        let e = spec_from_json(&bad, vec![s.clone(), s2.clone()], &HashMap::new())
            .and_then(|m| lensbench_design::montecarlo::run(&m).map(|_| ()));
        assert!(e.is_err(), "{bad}");
    }
}

#[test]
fn radial_pairs() {
    let (_, s) = sys();
    let v = json!({"preset": "commercial", "trials": 4, "dist": "normal", "radial": {}, "sensitivity": false,
                   "tols": [{"param": "L1.dx", "pm": 0.1}, {"param": "L1.dy", "pm": 0.1}]});
    let m = spec_from_json(&v, vec![s.clone()], &HashMap::new()).unwrap();
    let d: Vec<Dist> = m.tols.iter().map(|t| t.dist).collect();
    assert!(d.contains(&Dist::DiscX { normal: None }) && d.contains(&Dist::Normal { cut: 2.0 }));
    let n = m.tols.len();
    assert_eq!(
        (m.tols[n - 2].dist, m.tols[n - 1].dist),
        (Dist::DiscX { normal: None }, Dist::DiscY { normal: None })
    );
    let r = lensbench_design::montecarlo::run(&m).unwrap();
    let out = result_json(&m, &r, &out_opts(&v).unwrap());
    assert!(out["tolerances"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["dist"] == "disc_x"));
    for t in &r.trials {
        let (x, y) = (t.deltas[n - 2], t.deltas[n - 1]);
        assert!(x.hypot(y) <= 0.1 + 1e-12);
    }
    let v = json!({"radial": true});
    assert!(spec_from_json(&v, vec![s.clone()], &HashMap::new()).is_err());
    let v = json!({"radial": {"dist": "end"}});
    assert!(spec_from_json(&v, vec![s.clone()], &HashMap::new()).is_err());
    // 円の中の 2 次元正規分布
    let v = json!({"trials": 4, "radial": {"dist": "normal:3"}, "sensitivity": false,
                   "tols": [{"param": "L1.dx", "pm": 0.1}, {"param": "L1.dy", "pm": 0.1}]});
    let m = spec_from_json(&v, vec![s.clone()], &HashMap::new()).unwrap();
    let n = m.tols.len();
    assert_eq!(
        (m.tols[n - 2].dist, m.tols[n - 1].dist),
        (
            Dist::DiscX { normal: Some(3.0) },
            Dist::DiscY { normal: Some(3.0) }
        )
    );
    let r = lensbench_design::montecarlo::run(&m).unwrap();
    let out = result_json(&m, &r, &out_opts(&v).unwrap());
    assert!(out["tolerances"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["dist"] == "disc_y:normal:3"));
    // 公差ごとの分布でも書ける
    let v = json!({"preset": "none", "catalog": false, "trials": 2, "sensitivity": false,
                   "tols": [{"param": "L1.dx", "pm": 0.1, "dist": "disc_x:normal"},
                            {"param": "L1.dy", "pm": 0.1, "dist": "disc_y:normal"}]});
    let m = spec_from_json(&v, vec![s.clone()], &HashMap::new()).unwrap();
    assert!(lensbench_design::montecarlo::run(&m).is_ok());
    // 既定は組にしない
    let m = spec_from_json(&json!({}), vec![s], &HashMap::new()).unwrap();
    assert!(m
        .tols
        .iter()
        .all(|t| !matches!(t.dist, Dist::DiscX { .. } | Dist::DiscY { .. })));
}

/// 鏡の back で往復する系（貼り合わせ L1・単レンズ L2 を通って平面鏡で戻る）
const DP: &str = r#"{"glass_catalogs": ["SCHOTT"],
  "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "na", "value": 0.05},
  "fields": {"type": "object_height", "points": [[0, 0]]},
  "object_distance": 0,
  "blocks": [
    {"type": "air", "t": 50},
    {"type": "lens", "id": "L1", "source": {"surfaces": [
      { "radius": 60, "t": 5, "medium": "N-BK7" }, { "radius": -40, "t": 2, "medium": "F2" }, {"radius": -120}]},
     "stop": 0},
    {"type": "air", "t": 10},
    {"type": "lens", "id": "L2", "source": {"surfaces": [{ "radius": 80, "t": 3, "medium": "N-BK7" }, {"radius": 0}]}},
    {"type": "air", "t": 20},
    {"type": "mirror", "id": "M", "back": true, "surface": { "semi": 20 } }
  ]}"#;

/// 往復するレンズ 2 つを、どう書いても（1 つずつのブロック・id なし・群・面の並び・カタログの
/// 組レンズ・取り込んだ .zmx・置き方つき）公差は 1 つずつで、端を与えた系は同じ。偏心・傾きも往きと戻りの両方が動く
#[test]
fn lenses_passed_twice_move_as_one_however_they_are_written() {
    let dir = std::env::temp_dir().join(format!("lb-passes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env {
        step_files: None,
        base: dir.clone(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let a = json!([{"radius": 60, "t": 5, "medium": "N-BK7"}, {"radius": -40, "t": 2, "medium": "F2"}, {"radius": -120}]);
    let b = json!([{"radius": 80, "t": 3, "medium": "N-BK7"}, {"radius": 0}]);
    let lens = |id: &str, s: &Value| match id {
        "" => json!({"type": "lens", "source": {"surfaces": s}}),
        _ => json!({"type": "lens", "id": id, "source": {"surfaces": s}}),
    };
    let air = json!({"type": "air", "t": 10});
    let mut all: Vec<Value> = [&a, &b]
        .iter()
        .flat_map(|v| v.as_array().unwrap().clone())
        .collect();
    all[2]["t"] = json!(10);
    let item = json!({"items": {"PAIR": {"glass_catalogs": ["SCHOTT"], "blocks": [lens("", &a), air, lens("", &b)]}}});
    std::fs::write(dir.join("cat.json"), item.to_string()).unwrap();
    let mut zmx = String::from("VERS 130910\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 5\nGCAT SCHOTT\nFTYP 0 0 1 1 0 0 0\nXFLN 0\nYFLN 0\nWAVM 1 0.5875618 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  DISZ INFINITY\n");
    for (k, (r, t, g)) in [
        (60.0, 5.0, "N-BK7"),
        (-40.0, 2.0, "F2"),
        (-120.0, 10.0, ""),
        (80.0, 3.0, "N-BK7"),
        (0.0, 5.0, ""),
        (0.0, 0.0, ""),
    ]
    .into_iter()
    .enumerate()
    {
        let c = if r == 0.0 { 0.0 } else { 1.0 / r };
        zmx += &format!("SURF {}\n", k + 1);
        if k == 0 {
            zmx += "  STOP\n";
        }
        zmx += &format!("  TYPE STANDARD\n  CURV {c:.17} 0 0 0 0\n  DISZ {t}\n");
        if !g.is_empty() {
            zmx += &format!("  GLAS {g} 0 0 1.5 60 0\n");
        }
    }
    std::fs::write(dir.join("pair.zmx"), zmx).unwrap();
    // blocks: 往復する所のブロック。鏡の前の空気は after
    let sys = |blocks: Vec<Value>, after: f64| {
        let mut v = vec![
            json!({"type": "air", "t": 45}),
            json!({"type": "stop"}),
            json!({"type": "air", "t": 5}),
        ];
        v.extend(blocks);
        v.push(json!({"type": "air", "t": after}));
        v.push(json!({"type": "mirror", "id": "M", "back": true, "surface": {"semi": 20}}));
        let p = json!({"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "na", "value": 0.05}, "object_distance": 0,
            "fields": {"type": "object_height", "points": [[0, 0]]}, "blocks": v});
        let p = Project::from_json(&p.to_string()).unwrap();
        expand(&p, &env, &ExpandOpts::default()).unwrap().system
    };
    // 公差ごとに、端を与えた系の（座標ブレークでない）面の位置・向きと曲率
    let ends = |s: &System| {
        let m = spec_from_json(&json!({}), vec![s.clone()], &HashMap::new()).unwrap();
        (0..m.tols.len())
            .map(|i| {
                let mut d = vec![0.0; m.tols.len()];
                d[i] = m.tols[i].hi;
                let q = lensbench_design::montecarlo::perturbed(&m, &d)
                    .unwrap()
                    .remove(0);
                let f = q.frames().surf.clone();
                let v: Vec<f64> = (1..q.image())
                    .filter(|&j| !q.surfaces[j].is_coord_break() && !q.surfaces[j].stop)
                    .flat_map(|j| {
                        let f = f[j].unwrap();
                        f.o.into_iter()
                            .chain(f.r.into_iter().flatten())
                            .chain([q.surfaces[j].c, q.surfaces[j].dn])
                    })
                    .collect();
                (m.tols[i].label.clone(), v)
            })
            .collect::<Vec<_>>()
    };
    let same = |what: &str,
                blocks: Vec<Value>,
                after: f64,
                want: &[(String, Vec<f64>)],
                names: [&str; 2]| {
        let got = ends(&sys(blocks, after));
        let labels: Vec<&String> = got.iter().map(|t| &t.0).collect();
        assert_eq!(got.len(), want.len(), "{what}: {labels:?}");
        for ((l, x), (w, y)) in got.iter().zip(want) {
            assert_eq!(
                *l,
                w.replace("L1", names[0]).replace("L2", names[1]),
                "{what}"
            );
            assert_eq!(x.len(), y.len(), "{what}: {l}");
            let e = x
                .iter()
                .zip(y)
                .map(|(p, q)| (p - q).abs())
                .fold(0.0, f64::max);
            assert!(e < 1e-11, "{what}: {l} {e}");
        }
    };
    let want = ends(&sys(
        vec![lens("L1", &a), air.clone(), lens("L2", &b)],
        20.0,
    ));
    // 公差の並び。L2 の後ろの間隔は、鏡までの空気（戻りの L2 がまた通る）
    let one = |id: &str, names: &str| -> Vec<String> {
        let rigid = "wedge x,wedge y,decenter x,decenter y,tilt x,tilt y,space after";
        let all = names.split(',').chain(rigid.split(','));
        all.map(|n| format!("{id} {n}")).collect()
    };
    let glued = "R1,R2,R3,thickness 1,thickness 2,index 1,dispersion 1,index 2,dispersion 2";
    let mut names = one("L1", glued);
    names.extend(one("L2", "R1,thickness 1,index 1,dispersion 1"));
    let got: Vec<&String> = want.iter().map(|t| &t.0).collect();
    assert_eq!(got, names.iter().collect::<Vec<_>>());
    let auto = ["lens1", "lens2"];
    same(
        "no id",
        vec![lens("", &a), air.clone(), lens("", &b)],
        20.0,
        &want,
        auto,
    );
    let group = json!({"type": "group", "id": "G", "blocks": [lens("", &a), air, lens("", &b)]});
    same("group", vec![group], 20.0, &want, auto);
    let list = json!({"type": "surfaces", "id": "S", "surfaces": all});
    same("surface list", vec![list.clone()], 20.0, &want, auto);
    let cat = json!({"type": "import", "id": "T", "source": {"user": {"path": "cat.json", "item": "PAIR"}}});
    same("catalog item", vec![cat.clone()], 20.0, &want, auto);
    let file = json!({"type": "import", "id": "Z", "source": {"file": {"path": "pair.zmx"}}});
    same("imported .zmx", vec![file], 15.0, &want, auto);
    // 置き方つき: 面の並びとカタログの品で同じ（中のレンズは、傾けた座標で動く）
    let placed = |mut x: Value| {
        x["decenter"] = json!([0.2, -0.1]);
        x["tilt"] = json!([1.5, -0.7, 3.0]);
        vec![x]
    };
    let tilted = ends(&sys(placed(cat), 20.0));
    assert_eq!(tilted.len(), want.len());
    same("placed", placed(list), 20.0, &tilted, auto);
    // 偏心は往きと戻りの同じ面を同じだけ動かす
    let n = want[0].1.len() / 14;
    let d = want.iter().find(|t| t.0 == "L2 decenter x").unwrap();
    let x: Vec<f64> = (0..n).map(|k| d.1[14 * k]).collect();
    assert_eq!(
        x,
        [0.0, 0.0, 0.0, 0.1, 0.1, 0.0, 0.1, 0.1, 0.0, 0.0, 0.0, 0.0]
    );
}

#[test]
fn double_pass_lens_errors_on_both_passes() {
    let p = Project::from_json(DP).unwrap();
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let s = expand(&p, &env, &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap();
    let m = spec_from_json(&json!({"seed": 3}), vec![s.clone()], &HashMap::new()).unwrap();
    // 玉は往復で 1 つ（L1・L2）。戻りの範囲を別の玉（lens3 …）にしない
    let names: Vec<&str> = m.tols.iter().map(|t| t.label.as_str()).collect();
    assert!(
        names
            .iter()
            .all(|l| l.starts_with("L1 ") || l.starts_with("L2 ")),
        "{names:?}"
    );
    for k in [
        "L1 thickness 1",
        "L1 thickness 2",
        "L1 index 2",
        "L1 wedge x",
        "L1 decenter y",
        "L1 space after",
        "L2 R1",
    ] {
        assert!(names.contains(&k), "{k} が {names:?} にない");
    }
    // 往きの面と戻りの同じ面の組（往き j ↔ 戻り j'）を名前から作る
    let mut pairs = Vec::new(); // (往きの面, 戻りの面)
    let n = s.image();
    let mirror = (1..n).find(|&j| s.surfaces[j].is_mirror()).unwrap();
    for j in 1..mirror {
        pairs.push((j, 2 * mirror - j));
    }
    // 1 つずつ公差の端を与え、往きと戻りが同じ玉として変わったかを見る
    for (i, t) in m.tols.iter().enumerate() {
        let mut d = vec![0.0; m.tols.len()];
        d[i] = t.hi;
        let q = &lensbench_design::montecarlo::perturbed(&m, &d).unwrap()[0];
        for &(a, b) in &pairs {
            let (sa, sb, qa, qb) = (
                &s.surfaces[a],
                &s.surfaces[b],
                &q.surfaces[a],
                &q.surfaces[b],
            );
            // 曲率は同じ比（面の向きで符号は同じ）
            if sa.c != 0.0 {
                assert!(
                    (qa.c / sa.c - qb.c / sb.c).abs() < 1e-12,
                    "{}: 面 {a}・{b} の曲率",
                    t.label
                );
            }
            // くさび（面の傾き）は同じ値
            for k in [Kind::Tx, Kind::Ty] {
                let g = |x: &System, j| x.get_param(Param::new(j, k)).unwrap();
                assert!(
                    (g(q, a) - g(q, b)).abs() < 1e-15,
                    "{}: 面 {a}・{b} の傾き",
                    t.label
                );
            }
            // 面 a の後の媒質 ↔ 面 b−1 の後の媒質: 厚さは逆の符号で同じだけ、屈折率のずれは同じ
            let (ta, tb) = (qa.t - sa.t, q.surfaces[b - 1].t - s.surfaces[b - 1].t);
            assert!(
                (ta + tb).abs() < 1e-12,
                "{}: 面 {a}・{} の厚さ {ta} {tb}",
                t.label,
                b - 1
            );
            assert!(
                (qa.dn - q.surfaces[b - 1].dn).abs() < 1e-15,
                "{}: 面 {a} の屈折率",
                t.label
            );
            assert!(
                (qa.disp - q.surfaces[b - 1].disp).abs() < 1e-15,
                "{}: 面 {a} の分散",
                t.label
            );
        }
    }
    // 偏心・傾きは往復の範囲を持つブロックの動き
    let u = m.tols.iter().find(|t| t.label == "L2 decenter x").unwrap();
    assert_eq!(s.param_name(u.params[0]), "L2.dx");
    // 結果の JSON: 戻りの面は展開が往きの面のピックアップにつなぐので、公差は往きの面だけ（倍率なし）
    let r = lensbench_design::montecarlo::run(&lensbench_design::montecarlo::McSpec {
        trials: 2,
        ..m.clone()
    })
    .unwrap();
    let out = result_json(&m, &r, &out_opts(&json!({})).unwrap());
    let th = out["tolerances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["label"] == "L2 thickness 1")
        .unwrap();
    assert_eq!(th["params"].as_array().map(Vec::len), Some(1), "{th}");
    assert!(th["scale"].is_null(), "{th}");
}

/// 往復の分からない系（.zmx を直接読んだ系など、自動の玉が通るたびに別）でも、レンズごとに往復の範囲を持つ玉を
/// 定義すれば、公差は往復で 1 つ
#[test]
fn units_defined_on_both_passes_tie_a_system_without_blocks() {
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let p = Project::from_json(DP).unwrap();
    let s = expand(&p, &env, &ExpandOpts::default()).unwrap().system;
    let blocks: Vec<_> = (s.units.iter().filter(|u| !u.auto && u.spans.len() > 1))
        .map(|u| (u.name.clone(), u.spans.clone()))
        .collect();
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    let mut rx = s.prescription().clone();
    rx.units = s.lens_units();
    assert_eq!(rx.units.len(), 4);
    let mut t = rx.build_raw().unwrap();
    for (n, spans) in &blocks {
        t.define_unit(n, spans, [0.0; 3]).unwrap();
    }
    let none = HashMap::new();
    assert_eq!(labels(&json!({}), &t, &none), labels(&json!({}), &s, &none));
}

/// くさびの面は玉のもとの向きの後ろ（wedge_face "front" なら前）。裏返して置いた玉・往復する玉でも同じ面
#[test]
fn wedge_face_follows_lens_orientation() {
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    // L2（R80 と平面）。後ろの面は平面
    for rev in [false, true] {
        let src = if rev {
            DP.replace(
                r#"{"type": "lens", "id": "L2","#,
                r#"{"type": "lens", "id": "L2", "reversed": true,"#,
            )
        } else {
            DP.to_string()
        };
        let p = Project::from_json(&src).unwrap();
        let s = expand(&p, &env, &ExpandOpts::default())
            .map(|x| x.system)
            .unwrap();
        let r = reversed_lenses(&p);
        assert_eq!(r.contains("L2"), rev);
        // くさびの面が平面（front なら曲面）
        let flat = |v: serde_json::Value, r: &HashSet<String>| -> Vec<bool> {
            let m = spec_from_json_with(&v, vec![s.clone()], &HashMap::new(), r).unwrap();
            let t = m.tols.iter().find(|t| t.label == "L2 wedge x").unwrap();
            // 戻りの面は往きの面のピックアップ（展開がつなぐ）なので、公差は往きの面だけ
            assert_eq!(t.params.len(), 1, "往き");
            let j = t.params[0].index();
            assert!(s
                .pickups
                .iter()
                .any(|q| q.src == j && q.what == Kind::Before(2)));
            t.params
                .iter()
                .map(|q| s.surfaces[q.index()].c == 0.0)
                .collect()
        };
        assert_eq!(flat(json!({}), &r), [true], "rev {rev}");
        assert_eq!(flat(json!({"wedge_face": "back"}), &r), [true]);
        assert_eq!(flat(json!({"wedge_face": "front"}), &r), [false]);
        // 玉ごとの上書き（組の名前で上書きしても全体の wedge_face は残る）
        assert_eq!(
            flat(json!({"lenses": {"L2": {"wedge_face": "front"}}}), &r),
            [false]
        );
        assert_eq!(
            flat(
                json!({"wedge_face": "front", "lenses": {"L2": "precision"}}),
                &r
            ),
            [false]
        );
        // 系の玉・群に裏返しの印があるので、名前を渡さなくても同じ
        assert_eq!(flat(json!({}), &HashSet::new()), [true]);
        // 印の無い系（Python で作った系など）: 名前で渡せば同じ、渡さなければ系の中の面の順の最後の面
        let mut s1 = s.clone();
        s1.edit_raw(|rx| {
            rx.units.iter_mut().for_each(|u| u.flipped = false);
            Ok(())
        })
        .unwrap();
        let flat1 = |r: &HashSet<String>| -> Vec<bool> {
            let m = spec_from_json_with(&json!({}), vec![s1.clone()], &HashMap::new(), r).unwrap();
            let t = m.tols.iter().find(|t| t.label == "L2 wedge x").unwrap();
            t.params
                .iter()
                .map(|q| s1.surfaces[q.index()].c == 0.0)
                .collect()
        };
        assert_eq!(flat1(&r), [true]);
        assert_eq!(flat1(&HashSet::new()), [!rev]);
        // id の無い裏返した玉（lens2 …）も同じ
        let src2 = src.replace(r#""id": "L2", "#, "");
        let p2 = Project::from_json(&src2).unwrap();
        let s2 = expand(&p2, &env, &ExpandOpts::default())
            .map(|x| x.system)
            .unwrap();
        assert!(reversed_lenses(&p2).is_empty());
        let m = spec_from_json(&json!({}), vec![s2.clone()], &HashMap::new()).unwrap();
        let t = m
            .tols
            .iter()
            .find(|t| t.label.ends_with(" wedge x") && !t.label.starts_with("L1"))
            .unwrap();
        let f: Vec<bool> = t
            .params
            .iter()
            .map(|q| s2.surfaces[q.index()].c == 0.0)
            .collect();
        // id の無い玉は往きと戻りが別の玉（lens2・lens3）になるので、往きの玉の面だけ見る
        assert_eq!(f, [true], "{} rev {rev}", t.label);
    }
    let (_, s) = sys();
    for bad in [
        json!({"wedge_face": "rear"}),
        json!({"lenses": {"L1": {"wedge_face": 1}}}),
    ] {
        assert!(spec_from_json(&bad, vec![s.clone()], &HashMap::new()).is_err());
    }
}

/// ユーザーカタログの品の玉も、くさびの面は玉のもとの向きの後ろ。品の中の玉と取り込みの両方が裏返っていても同じ面
#[test]
fn wedge_face_follows_the_lens_in_a_catalog_item() {
    let dir = std::env::temp_dir().join(format!("lb-wedge-item-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env {
        step_files: None,
        base: dir.clone(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let lens = |rev: bool| {
        json!({"glass_catalogs": ["SCHOTT"], "blocks": [{"type": "lens", "reversed": rev, "source": {"surfaces": [
            {"radius": 80, "t": 3, "medium": "N-BK7"}, {"radius": 0}]}}]})
    };
    let cat = json!({"items": {"PLAIN": lens(false), "BACK": lens(true)}});
    std::fs::write(dir.join("cat.json"), cat.to_string()).unwrap();
    for (item, inner) in [("PLAIN", false), ("BACK", true)] {
        for outer in [false, true] {
            let p = json!({"wavelengths": [{"um": 0.5875618}], "aperture": {"type": "na", "value": 0.05},
                "fields": {"type": "object_height", "points": [[0, 0]]}, "object_distance": 50,
                "blocks": [{"type": "stop", "semi": 5}, {"type": "air", "t": 5},
                    {"type": "import", "id": "T", "reversed": outer,
                     "source": {"user": {"path": "cat.json", "item": item}}},
                    {"type": "air", "t": 60}]});
            let p = Project::from_json(&p.to_string()).unwrap();
            let s = expand(&p, &env, &ExpandOpts::default())
                .map(|x| x.system)
                .unwrap();
            for face in ["front", "back"] {
                let v = json!({"wedge_face": face});
                let r = reversed_lenses(&p);
                let m = spec_from_json_with(&v, vec![s.clone()], &HashMap::new(), &r).unwrap();
                let t = m.tols.iter().find(|t| t.label == "T wedge x").unwrap();
                let flat = s.surfaces[t.params[0].index()].c == 0.0;
                assert_eq!(flat, face == "back", "{item} {inner} {outer} {face}");
            }
        }
    }
}

#[test]
fn groups_on_lens_blocks() {
    // 玉 1 つのブロック（往復する玉も）に groups を書くと、玉の公差と別に組立の偏心・傾き・移動を足す
    let p = Project::from_json(DP).unwrap();
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let s = expand(&p, &env, &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap();
    let v = json!({"preset": "none", "groups": {"L1": {"decenter": 0.2, "tilt": 0.1}, "L2": {"shift": 0.05}}});
    let m = spec_from_json(&v, vec![s.clone()], &HashMap::new()).unwrap();
    let names: Vec<&str> = m.tols.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(
        names,
        [
            "L1 group decenter x",
            "L1 group decenter y",
            "L1 group tilt x",
            "L1 group tilt y",
            "L2 group shift"
        ]
    );
    assert_eq!(s.param_name(m.tols[0].params[0]), "L1.dx");
    assert_eq!(s.param_name(m.tols[4].params[0]), "L2.shift");
    // 玉の公差（preset）とは名前を分けて両方入る
    let v = json!({"preset": "commercial", "groups": {"L1": {"decenter": 0.2}}});
    let names = labels(&v, &s, &HashMap::new());
    assert!(
        names.iter().any(|l| l == "L1 decenter x")
            && names.iter().any(|l| l == "L1 group decenter x")
    );
    // 片道の系の玉 1 つのブロックでも
    let (_, s1) = sys();
    let names = labels(
        &json!({"preset": "none", "groups": {"L1": {"tilt": 0.1}}}),
        &s1,
        &HashMap::new(),
    );
    assert_eq!(names, ["L1 group tilt x", "L1 group tilt y"]);
}

#[test]
fn explicit_tol_scale() {
    let (_, s) = sys();
    let v = json!({"preset": "none", "tols": [{"params": ["1.t", "2.t"], "pm": 0.1, "scale": [1, -1]}]});
    let m = spec_from_json(&v, vec![s.clone()], &HashMap::new()).unwrap();
    assert_eq!(m.tols[0].scale, vec![1.0, -1.0]);
    let q = &lensbench_design::montecarlo::perturbed(&m, &[0.1]).unwrap()[0];
    assert!((q.surfaces[1].t - s.surfaces[1].t - 0.1).abs() < 1e-12);
    assert!((q.surfaces[2].t - s.surfaces[2].t + 0.1).abs() < 1e-12);
    let bad =
        json!({"preset": "none", "tols": [{"params": ["1.t", "2.t"], "pm": 0.1, "scale": [1]}]});
    assert!(spec_from_json(&bad, vec![s], &HashMap::new()).is_err());
}

#[test]
fn compensator_values_tilt_magnitude_and_csv() {
    // 補償子の試行ごとの値（試行の順）・傾き tx・ty の組の大きさ（分）・試行ごとの CSV
    let (_, s) = sys();
    let v = json!({
        "preset": "none", "trials": 5, "seed": 2, "dist": "uniform", "sensitivity": false,
        "tols": [{"param": "L1.dy", "pm": 0.05}, {"param": "L1.dx", "pm": 0.05}],
        "compensators": ["G.tx=-1:1", "G.ty=-1:1", "G.shift=-2:2"],
        "percentiles": [50, 95],
    });
    let m = spec_from_json(&v, vec![s.clone()], &HashMap::new()).unwrap();
    let r = lensbench_design::montecarlo::run(&m).unwrap();
    let out = result_json(&m, &r, &out_opts(&v).unwrap());
    let comps = out["compensators"].as_array().unwrap();
    assert_eq!(comps.len(), 3);
    for (q, c) in comps.iter().enumerate() {
        let vals = c["values"].as_array().unwrap();
        assert_eq!(vals.len(), 5);
        for (t, x) in r.trials.iter().zip(vals) {
            assert_eq!(x.as_f64(), t.eval.as_ref().map(|e| e.comp[q]));
        }
    }
    let tm = out["tilt_magnitudes"].as_array().unwrap();
    assert_eq!(tm.len(), 1);
    assert_eq!(tm[0]["name"], "G.tilt");
    assert_eq!(tm[0]["x"], "G.tx");
    assert_eq!(tm[0]["y"], "G.ty");
    assert_eq!(tm[0]["unit"], "arcmin");
    assert_eq!(tm[0]["stats"]["percentiles"].as_array().unwrap().len(), 2);
    for (i, t) in r.trials.iter().enumerate() {
        let e = t.eval.as_ref().unwrap();
        let want = 60.0 * e.comp[0].hypot(e.comp[1]);
        assert!((tm[0]["values"][i].as_f64().unwrap() - want).abs() < 1e-12);
    }
    let merits = out["merit_values"].as_array().unwrap();
    assert_eq!(merits.len(), 5);
    let csv = compensators_csv(&out).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "trial,merit,G.tx,G.ty,G.shift,G.tilt [arcmin]");
    assert_eq!(lines.len(), 6);
    let row: Vec<f64> = lines[3].split(',').map(|x| x.parse().unwrap()).collect();
    assert_eq!(row[0], 3.0);
    assert_eq!(row[1], merits[2].as_f64().unwrap());
    assert_eq!(row[4], comps[2]["values"][2].as_f64().unwrap());
    // 構成の違う tx・ty は組にしない。CSV は結果に試行の値がないと誤り
    let names = vec!["5.tx".to_string(), "5.ty".to_string(), "G.tx".to_string()];
    let p = s.param("5.tx").unwrap();
    let vars = vec![
        lensbench_optim::Var::new(p),
        lensbench_optim::Var::new(p).in_configs(vec![0]),
        lensbench_optim::Var::new(p),
    ];
    assert!(tilt_pairs(&vars, &names).is_empty());
    assert_eq!(tilt_pairs(&vars[..1], &names[..1]).len(), 0);
    assert!(compensators_csv(&json!({"compensators": []})).is_err());
}

/// 光源の波長のずれ: "wave" はすべての波長、"wave1" は 1 つ
#[test]
fn wavelength_tolerance_param() {
    let (_, s) = sys();
    let v = json!({"preset": "none", "tols": [
        {"param": "wave", "pm": 0.01},
        {"param": "wave1", "pm": 0.005, "label": "λ1"}
    ]});
    let m = spec_from_json(&v, vec![s.clone()], &HashMap::new()).unwrap();
    assert_eq!(m.tols.len(), 2);
    assert_eq!(m.tols[0].params.len(), s.wavelengths.len());
    assert_eq!(m.tols[0].label, "wave");
    assert_eq!((m.tols[0].lo, m.tols[0].hi), (-0.01, 0.01));
    assert_eq!(m.tols[1].params.len(), 1);
    assert!(spec_from_json(
        &json!({"preset": "none", "tols": [{"param": "wave2", "pm": 0.01}]}),
        vec![s.clone()],
        &HashMap::new()
    )
    .is_err());
}

#[test]
fn results_are_written_and_resumed_with_more_trials() {
    // 評価を 1 つずつ JSONL に書き、続きから回す。途中で切れたファイル・試行を足したときも、通しで回した結果と同じ
    use lensbench_design::montecarlo::{run, run_to};
    let (_, s) = sys();
    let v = |n: usize| {
        json!({
            "preset": "none", "trials": n, "seed": 11, "dist": "normal", "method": "full",
            "tols": [{"param": "L1.dy", "pm": 0.05}, {"params": ["1.r", "2.r"], "pm": 0.01, "relative": true}],
            "groups": {"G": {"decenter": 0.0}},
            "compensators": ["G.shift=-2:2"],
        })
    };
    let spec = |n| spec_from_json(&v(n), vec![s.clone()], &HashMap::new()).unwrap();
    let header = |n| {
        lensbench_design::tolerance::runs_header(
            &v(n),
            std::slice::from_ref(&s),
            &HashMap::new(),
            &Default::default(),
        )
        .unwrap()
    };
    // 試行の数は頭に入らない
    assert_eq!(header(4), header(7));
    let dir = std::env::temp_dir().join(format!("lb_tol_runs_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("r.jsonl");
    let o = |resume| lensbench_runs::RunOpts {
        out: Some(&path),
        header: header(4),
        resume,
        ..Default::default()
    };
    let full4 = run(&spec(4)).unwrap();
    assert_eq!(run_to(&spec(4), &o(false)).unwrap(), full4);
    // 頭＋感度 4 つ＋試行 4 つ
    let txt = std::fs::read_to_string(&path).unwrap();
    assert_eq!(txt.lines().count(), 1 + 4 + 4);
    // 途中で切れた（最後の行が半分）ファイルの続き
    let lines: Vec<&str> = txt.lines().collect();
    let cut = format!(
        "{}\n{}",
        lines[..5].join("\n"),
        &lines[5][..lines[5].len() / 2]
    );
    std::fs::write(&path, cut).unwrap();
    assert_eq!(run_to(&spec(4), &o(true)).unwrap(), full4);
    // 試行を足して続きから
    let full7 = run(&spec(7)).unwrap();
    assert_eq!(run_to(&spec(7), &o(true)).unwrap(), full7);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap().lines().count(),
        1 + 4 + 7
    );
    // 別の計算（seed を変えた）のファイルは続きから回さない
    let mut v2 = v(4);
    v2["seed"] = json!(12);
    let o2 = lensbench_runs::RunOpts {
        out: Some(&path),
        header: lensbench_design::tolerance::runs_header(
            &v2,
            std::slice::from_ref(&s),
            &HashMap::new(),
            &Default::default(),
        )
        .unwrap(),
        resume: true,
        ..Default::default()
    };
    let e = run_to(
        &spec_from_json(&v2, vec![s.clone()], &HashMap::new()).unwrap(),
        &o2,
    )
    .unwrap_err();
    assert!(e.to_string().contains("header differs"), "{e}");
    std::fs::remove_dir_all(&dir).ok();
}

/// 置き方（偏心・傾き）つきの玉を鏡の back で往復する系も、玉は往復で 1 つで、往きと戻りに同じ誤差が入る
/// （ブロックの範囲は前後の座標ブレークを含むが、玉の面の範囲で往復を結ぶ）
#[test]
fn a_placed_double_pass_lens_errors_on_both_passes() {
    let mut v: serde_json::Value = serde_json::from_str(DP).unwrap();
    v["blocks"][3]["decenter"] = json!([0.2, -0.1]);
    v["blocks"][3]["tilt"] = json!([1.5, -0.7, 3.0]);
    let p = Project::from_json(&v.to_string()).unwrap();
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let s = expand(&p, &env, &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap();
    let m = spec_from_json(&json!({"seed": 3}), vec![s.clone()], &HashMap::new()).unwrap();
    let names: Vec<&str> = m.tols.iter().map(|t| t.label.as_str()).collect();
    assert!(
        names
            .iter()
            .all(|l| l.starts_with("L1 ") || l.starts_with("L2 ")),
        "{names:?}"
    );
    let u = m.tols.iter().find(|t| t.label == "L2 decenter x").unwrap();
    assert_eq!(s.param_name(u.params[0]), "L2.dx");
    let changed = |label: &str| {
        let i = m.tols.iter().position(|t| t.label == label).unwrap();
        let mut d = vec![0.0; m.tols.len()];
        d[i] = m.tols[i].hi;
        let q = lensbench_design::montecarlo::perturbed(&m, &d)
            .unwrap()
            .remove(0);
        (0..s.surfaces.len())
            .filter_map(|j| {
                let (a, b) = (&s.surfaces[j], &q.surfaces[j]);
                (a.c != b.c || a.t != b.t).then_some((j, b.c / a.c, b.t - a.t))
            })
            .collect::<Vec<_>>()
    };
    // 曲率: 往きと戻りの 2 面が同じ比で
    let r = changed("L2 R1");
    assert_eq!(r.len(), 2, "{r:?}");
    assert!((r[0].1 - r[1].1).abs() < 1e-12, "{r:?}");
    // 厚さ: 往きと戻りの 2 面が逆の符号で同じだけ。傾けた玉の後ろの戻り（元の光軸の、玉の長さだけ進んだ点）も往復で
    let t = changed("L2 thickness 1");
    assert_eq!(t.len(), 4, "{t:?}");
    assert!((t[0].2 + t[3].2).abs() < 1e-12 && t[0].2 != 0.0, "{t:?}");
    let back = t[0].2 * (1.0 - (1.5f64.to_radians().cos() * 0.7f64.to_radians().cos()));
    assert!(
        (t[1].2 - back).abs() < 1e-12 && (t[2].2 + back).abs() < 1e-12,
        "{t:?} {back}"
    );
}

/// `lenses` の "*"（全部の玉）・組つきの項目・lens1 … の名前で書いた上書き
#[test]
fn all_lenses_override_and_set_with_items() {
    let (_, s) = sys();
    let mut vd = HashMap::new();
    let hi = |v: serde_json::Value, vd: &HashMap<String, String>, l: &str| {
        let m = spec_from_json(&v, vec![s.clone()], vd).unwrap();
        m.tols.iter().find(|t| t.label == l).map(|t| t.hi)
    };
    // 書いた項目だけ全部の玉の組を替える。玉ごとの上書きはその上、組の名前を書いた玉には当たらない
    let v =
        json!({"lenses": {"*": {"radius_rel": 0.01, "decenter": 0.3}, "L2": {"decenter": 0.4}}});
    assert_eq!(hi(v.clone(), &vd, "L1 R1"), Some(0.01));
    assert_eq!(hi(v.clone(), &vd, "L2 R1"), Some(0.01));
    assert_eq!(hi(v.clone(), &vd, "L1 decenter x"), Some(0.3));
    assert_eq!(hi(v.clone(), &vd, "L2 decenter x"), Some(0.4));
    assert_eq!(hi(v.clone(), &vd, "L1 thickness 1"), Some(0.15));
    let w = json!({"lenses": {"*": {"radius_rel": 0.01}, "L2": "high"}});
    assert_eq!(hi(w, &vd, "L2 R1"), Some(0.0005));
    // 組を選んで一部の項目だけ替える
    let w = json!({"lenses": {"L2": {"preset": "high", "thickness": 0.07}}});
    assert_eq!(hi(w.clone(), &vd, "L2 thickness 1"), Some(0.07));
    assert_eq!(hi(w, &vd, "L2 R1"), Some(0.0005));
    // カタログの玉: 面の形はカタログの玉の公差のまま、組立の項目（偏心など）には当たる。catalog を切れば全部に当たる
    vd.insert("L1".to_string(), "Acme Optics".to_string());
    assert_eq!(hi(v.clone(), &vd, "L1 R1"), None);
    assert_eq!(hi(v.clone(), &vd, "L1 focal length"), Some(0.02));
    assert_eq!(hi(v.clone(), &vd, "L1 decenter x"), Some(0.3));
    let mut off = v;
    off["catalog"] = json!(false);
    assert_eq!(hi(off, &vd, "L1 R1"), Some(0.01));
    // null は全部の玉に公差なし
    assert_eq!(
        labels(
            &json!({"lenses": {"*": null, "L2": "high"}}),
            &s,
            &HashMap::new()
        )
        .iter()
        .filter(|l| l.starts_with("L1"))
        .count(),
        0
    );
    // ブロックのある玉を lens1 と書いても当たる（id で書いたものが先）
    let none = HashMap::new();
    let one = json!({"lenses": {"lens1": {"thickness": 0.5}}});
    assert_eq!(hi(one, &none, "L1 thickness 1"), Some(0.5));
    let two = json!({"lenses": {"L1": {"thickness": 0.6}, "lens1": {"thickness": 0.5}}});
    assert_eq!(hi(two, &none, "L1 thickness 1"), Some(0.6));
    // 知らない組の名前は誤り（どの玉かが分かる）
    let e = spec_from_json(
        &json!({"lenses": {"*": {"preset": "best"}}}),
        vec![s.clone()],
        &none,
    )
    .map(|_| ())
    .unwrap_err();
    assert!(e.to_string().contains("lenses.*"), "{e}");
}

/// ブロックの id が読込の玉の名前（lens1 …）と同じでも、どの玉の公差も消えず、id で書いた上書きはその id の玉に当たる
#[test]
fn block_ids_like_lens1_keep_their_tolerances() {
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let tols = |a: &str, b: &str, v: serde_json::Value| {
        let text = P.replace("\"L1\"", &format!("{a:?}"));
        let p = Project::from_json(&text.replace("\"L2\"", &format!("{b:?}"))).unwrap();
        let s = expand(&p, &env, &ExpandOpts::default()).unwrap().system;
        let m = spec_from_json(&v, vec![s], &HashMap::new()).unwrap();
        (m.tols.into_iter())
            .map(|t| (t.label, t.hi))
            .collect::<Vec<_>>()
    };
    let want = tols("front", "rear", json!({}));
    assert!(want.iter().any(|t| t.0 == "front thickness 1"));
    assert!(want.iter().any(|t| t.0 == "rear thickness 1"));
    for (a, b) in [("lens1", "lens2"), ("lens2", "lens1"), ("front", "lens1")] {
        // 名前のほかは、普通の id のときと同じ公差
        let named = |l: &str| l.replace("front", a).replace("rear", b);
        let w: Vec<_> = want.iter().map(|(l, x)| (named(l), *x)).collect();
        assert_eq!(tols(a, b, json!({})), w, "{a}, {b}");
        // 上書きは id の玉だけに
        let t = tols(a, b, json!({"lenses": {b: {"thickness": 0.5}}}));
        let hi = |l: String| t.iter().find(|x| x.0 == l).map(|x| x.1);
        assert_eq!(hi(format!("{b} thickness 1")), Some(0.5), "{a}, {b}");
        assert_eq!(hi(format!("{a} thickness 1")), Some(0.15), "{a}, {b}");
    }
}

/// 往復する玉の自動の名前は最初に通る範囲のもの（lens1・lens2）だけで、上書きは往復の両方に当たる。戻りの範囲だけの名前は無い
#[test]
fn a_lens_passed_twice_has_one_auto_name() {
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let p = Project::from_json(DP).unwrap();
    let s = expand(&p, &env, &ExpandOpts::default()).unwrap().system;
    let spec = |v| spec_from_json(&v, vec![s.clone()], &HashMap::new());
    for (k, on, off) in [("lens1", "L1", "L2"), ("lens2", "L2", "L1")] {
        let m = spec(json!({"lenses": {k: {"thickness": 0.5}}})).unwrap();
        let hi = |l: &str| {
            let l = format!("{l} thickness 1");
            m.tols.iter().find(|t| t.label == l).map(|t| t.hi)
        };
        assert_eq!((hi(on), hi(off)), (Some(0.5), Some(0.15)), "{k}");
    }
    let e = spec(json!({"lenses": {"lens4": "precision"}})).map(|_| ());
    let e = e.unwrap_err().to_string();
    assert!(e.contains("no lens or group lens4"), "{e}");
}

/// メーカー・裏返しは、群の中と BS の枝の中（枝の中の群も）の玉でも読む
#[test]
fn vendors_and_reversed_lenses_are_found_in_splitter_arms() {
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "reversed": true,
            "source": {"catalog": {"vendor": format!("V{id}"), "part": "P"}}})
    };
    let mut v: serde_json::Value = serde_json::from_str(P).unwrap();
    v["blocks"] = json!([
        lens("A"),
        {"type": "splitter", "id": "BS", "form": "cube", "size": 10, "glass": "N-BK7", "ports": {
            "b": [lens("B")],
            "c": [{"type": "group", "id": "G", "blocks": [lens("C")]}],
            "d": [{"type": "splitter", "id": "BS2", "form": "cube", "size": 10, "glass": "N-BK7",
                "ports": {"b": [lens("D")]}}]}},
        lens(""),
        {"type": "air", "t": 40}
    ]);
    let p = Project::from_json(&v.to_string()).unwrap();
    let want = ["A", "B", "C", "D"].map(String::from);
    assert_eq!(reversed_lenses(&p), HashSet::from(want.clone()));
    assert_eq!(
        catalog_vendors(&p),
        want.into_iter()
            .map(|k| (k.clone(), format!("V{k}")))
            .collect()
    );
}

/// 2 回通る BS は 1 つの部品: 形・分ける面・透過と反射の組み合わせ・書き方（口の先のブロックか、BS の後ろの並び）に
/// よらず、公差は面・間隔・ガラスごとに 1 つずつで、端を与えた系では同じ面が同じ所に、同じガラスが同じ屈折率になる
/// BS を通る系（口 b・c の先は戻りミラー。ports が偽なら続きのブロックで往復する）
fn splitter_system(mut bs: Value, ports: bool, path: &str) -> System {
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let arm = |id: &str, t: f64| {
        json!([{"type": "air", "t": t},
            {"type": "lens", "id": id, "source": {"surfaces": [{"radius": 200, "t": 3, "medium": "N-BK7"}, {"radius": 0}]}},
            {"type": "air", "t": 5}, {"type": "mirror", "back": true, "surface": {"semi": 12}}])
    };
    let mut v = vec![
        json!({"type": "stop", "semi": 1}),
        json!({"type": "air", "t": 20}),
    ];
    for (k, x) in json!({"type": "splitter", "id": "BS", "glass": "N-BK7", "semi": 12})
        .as_object()
        .unwrap()
    {
        bs[k] = x.clone();
    }
    if ports {
        bs["ports"] =
            json!({"b": arm("B", 30.0), "c": arm("C", 40.0), "d": [{"type": "air", "t": 25}]});
        v.push(bs);
    } else {
        v.push(bs);
        v.extend(arm("B", 30.0).as_array().unwrap().iter().cloned());
    }
    let p = json!({"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 1}, "blocks": v});
    let p = Project::from_json(&p.to_string()).unwrap();
    let opts = ExpandOpts {
        path: Some(path),
        ..Default::default()
    };
    expand(&p, &env, &opts).unwrap().system
}

/// BS の形と、ガラスの数（キューブ・六角柱は貼り合わせた 2 つ）
fn splitter_forms() -> [(&'static str, Value, usize); 4] {
    [
        ("cube", json!({"form": "cube", "size": 20}), 2),
        (
            "hex",
            json!({"form": "hex", "size": 20, "angle": [60, 0]}),
            2,
        ),
        (
            "plate",
            json!({"form": "plate", "thickness": 3, "wedge": [0.4, 0.2]}),
            1,
        ),
        (
            "plate back",
            json!({"form": "plate", "thickness": 3, "wedge": [0.4, 0.2], "split_face": "back"}),
            1,
        ),
    ]
}

/// 反射で出る BS・往復する BS の軸方向の移動は、BS だけを入口の軸に沿って動かす。ほかの面は動かない
#[test]
fn a_shifted_splitter_moves_alone_along_the_entrance_axis() {
    for (form, bs, _) in splitter_forms() {
        for (ports, path) in [
            (true, "T"),
            (true, "R"),
            (true, "TT"),
            (true, "TR"),
            (true, "RT"),
            (true, "RR"),
            (false, "TT"),
            (false, "TR"),
        ] {
            let mut s = splitter_system(bs.clone(), ports, path);
            let what = format!("{form} {path} ports {ports}");
            let u = match s.units.iter().position(|u| u.splitter) {
                Some(u) => u,
                // 表の反射だけの平板には自動のレンズが無い
                None => {
                    let m: Vec<[usize; 2]> = (1..s.image())
                        .filter(|&j| s.surfaces[j].is_mirror())
                        .map(|j| [j, j])
                        .collect();
                    let spans = if path == "RR" {
                        vec![m[0], m[2]]
                    } else {
                        vec![m[0]]
                    };
                    s.define_unit("BS1", &spans, [0.0; 3]).unwrap()
                }
            };
            let p = Param::unit(u, lensbench_core::units::UnitKind::Shift);
            let q = s.with_params(&[(p, 0.3)]).unwrap();
            assert!((q.get_param(p).unwrap() - 0.3).abs() < 1e-14, "{what}");
            let (f, g) = (s.frames(), q.frames());
            // 入口の軸: 範囲の前の面の z（平板の範囲は 45° の座標ブレークの後から始まるので、板の法線）
            let axis = f.surf[s.units[u].spans[0][0] - 1].unwrap().r;
            for j in (1..s.surfaces.len()).filter(|&j| !s.surfaces[j].is_coord_break()) {
                let (a, b) = (f.surf[j].unwrap(), g.surf[j].unwrap());
                let d = if s.units[u].contains(j) { 0.3 } else { 0.0 };
                for i in 0..3 {
                    let d = d * axis[i][2];
                    assert!(
                        (b.o[i] - a.o[i] - d).abs() < 1e-12,
                        "{what}: {j} {:?} {:?}",
                        a.o,
                        b.o
                    );
                    for k in 0..3 {
                        assert!((a.r[i][k] - b.r[i][k]).abs() < 1e-13, "{what}: {j}");
                    }
                }
            }
            // 重ねて動かしても、戻しても同じ
            let r = q.with_params(&[(p, -0.2)]).unwrap();
            assert!((r.get_param(p).unwrap() + 0.2).abs() < 1e-14, "{what}");
            let r = r.with_params(&[(p, 0.0)]).unwrap();
            for (a, b) in f.surf.iter().zip(r.frames().surf.iter()).skip(1) {
                let (a, b) = (a.unwrap(), b.unwrap());
                assert!((0..3).all(|i| (a.o[i] - b.o[i]).abs() < 1e-12), "{what}");
            }
        }
    }
}

#[test]
fn a_splitter_passed_twice_moves_as_one_body() {
    let mut cases = 0;
    for (form, bs, glasses) in splitter_forms() {
        for (ports, path) in [
            (true, "TT"),
            (true, "TR"),
            (true, "RT"),
            (true, "RR"),
            (false, "TT"),
            (false, "TR"),
        ] {
            let what = format!("{form} {path} ports {ports}");
            let s = splitter_system(bs.clone(), ports, path);
            let u = s.units.iter().find(|u| u.splitter);
            // ガラスを通らず表の反射だけなら、ミラーと同じで既定の公差は無い
            if (form, path) == ("plate", "RR") {
                assert!(u.is_none(), "{what}");
                continue;
            }
            let u = u.unwrap_or_else(|| panic!("{what}: {:?}", s.units)).clone();
            let n = u.spans.len();
            assert_eq!(n, 2, "{what}: {:?}", u.spans);
            let faces: Vec<Vec<usize>> = (u.spans.iter())
                .map(|&[a, b]| {
                    (a..=b)
                        .filter(|&j| !s.surfaces[j].is_coord_break())
                        .collect()
                })
                .collect();
            let near = |a: &System, i: usize, j: usize| {
                let f = &a.frames().surf;
                let (f, g) = (f[i].unwrap(), f[j].unwrap());
                let o = f.o.iter().zip(&g.o).map(|(x, y)| (x - y).abs());
                let r = f.r.iter().flatten().zip(g.r.iter().flatten());
                o.chain(r.map(|(x, y)| (x - y).abs())).fold(0.0, f64::max) < 1e-10
            };
            // 2 回目の面が 1 回目のどの面か（置き方が同じ面）
            let all: Vec<usize> = faces.iter().flatten().copied().collect();
            let same: Vec<(usize, usize)> = (all.iter())
                .flat_map(|&i| all.iter().map(move |&j| (i, j)))
                .filter(|&(i, j)| i < j && near(&s, i, j))
                .collect();
            let distinct = all.len()
                - (all.iter())
                    .filter(|&&j| same.iter().any(|p| p.1 == j))
                    .count();
            assert!(!same.is_empty(), "{what}");
            // 面の間のガラス: 両端の面が同じなら同じガラス
            let first = |j: usize| same.iter().find(|p| p.1 == j).map_or(j, |p| p.0);
            let gap = |w: &[usize]| {
                let (a, b) = (first(w[0]), first(w[1]));
                [a.min(b), a.max(b)]
            };
            let m = spec_from_json(&json!({}), vec![s.clone()], &HashMap::new()).unwrap();
            let name = match s.units.iter().find(|v| v.name == "BS") {
                Some(_) => "BS".to_string(),
                None => u.name.clone(),
            };
            let mine: Vec<usize> = (0..m.tols.len())
                .filter(|&i| m.tols[i].label.starts_with(&format!("{name} ")))
                .collect();
            let count = |k: &str| {
                let k = format!("{name} {k}");
                mine.iter()
                    .filter(|&&i| m.tols[i].label.starts_with(&k))
                    .count()
            };
            // 外の面: キューブは分ける面を除く。間隔は、キューブは外の面ごと、平板は 1 つ
            let cube = glasses == 2;
            let outer = distinct - usize::from(cube);
            let gaps = if cube { outer } else { 1 };
            let glasses = match path {
                // 入口の側のプリズムだけを通る
                "RR" if cube => 1,
                _ => glasses,
            };
            let got = [
                "thickness",
                "index",
                "wedge x",
                "decenter x",
                "decenter y",
                "tilt x",
                "tilt y",
            ]
            .map(count);
            assert_eq!(got, [gaps, glasses, outer - 1, 1, 1, 1, 1], "{what}");
            for &i in &mine {
                let t = &m.tols[i];
                let mut d = vec![0.0; m.tols.len()];
                d[i] = t.hi;
                let q = lensbench_design::montecarlo::perturbed(&m, &d)
                    .unwrap()
                    .remove(0);
                assert!(
                    q.surfaces != s.surfaces || q.units != s.units,
                    "{what}: {} changes nothing",
                    t.label
                );
                for &(a, b) in &same {
                    assert!(near(&q, a, b), "{what}: {}: surfaces {a} {b}", t.label);
                }
                // 書き出しの座標ブレークにした系（2 回目は別の口から入るので、向きが違う）
                if q.units != s.units {
                    let flat = q.flatten_units().unwrap();
                    let seen = |x: &System| -> Vec<f64> {
                        let f = &x.frames().surf;
                        (1..x.surfaces.len())
                            .filter(|&j| !x.surfaces[j].is_coord_break())
                            .filter_map(|j| f[j])
                            .flat_map(|f| f.o.into_iter().chain(f.r.into_iter().flatten()))
                            .collect()
                    };
                    let (x, y) = (seen(&q), seen(&flat));
                    assert_eq!(x.len(), y.len(), "{what}");
                    let e = x.iter().zip(&y).map(|(x, y)| (x - y).abs());
                    let e = e.fold(0.0, f64::max);
                    assert!(e < 1e-10, "{what}: {} {e}", t.label);
                }
                let glass: Vec<([usize; 2], f64)> = (faces.iter())
                    .flat_map(|f| f.windows(2))
                    .map(|w| {
                        // 鏡は前のガラスを引き継ぐ
                        let j = (0..=w[0]).rev().find(|&j| !q.surfaces[j].is_mirror());
                        let j = j.filter(|&j| !q.surfaces[j].is_coord_break());
                        let j = j.unwrap_or(w[0] - 2);
                        (gap(w), q.surfaces[j].dn)
                    })
                    .collect();
                for x in &glass {
                    for y in glass.iter().filter(|y| y.0 == x.0) {
                        assert_eq!(x.1, y.1, "{what}: {}: {glass:?}", t.label);
                    }
                }
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 23);
}

/// 輪になる光路（サニャック）の公差: 輪の中の間隔の公差は 2 回目の BS を 1 回目と違う所へ動かすので、結果の注意に
/// 名前を出す。BS 全体の動き・輪の前の間隔・ただの往復には出さない
#[test]
fn tolerances_that_open_a_ring_are_reported() {
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let notes = |p: &Project, path: &str, tols: Value| -> Vec<String> {
        let opts = ExpandOpts {
            path: Some(path),
            ..Default::default()
        };
        let s = expand(p, &env, &opts).unwrap().system;
        let m = spec_from_json(
            &json!({"trials": 0, "preset": "none", "tols": tols}),
            vec![s],
            &HashMap::new(),
        )
        .unwrap();
        lensbench_design::montecarlo::pass_notes(&m)
    };
    let mirror =
        |id: &str| json!({"type": "mirror", "id": id, "fold": [45, 0], "surface": {"semi": 15}});
    let air = |id: &str, t: f64| json!({"type": "air", "id": id, "t": t});
    let p = json!({"wavelengths": [{"um": 0.6328}], "glass_catalogs": ["SCHOTT"],
        "aperture": {"type": "epd", "value": 4},
        "blocks": [{"type": "stop", "semi": 2}, air("d0", 20.0),
            {"type": "splitter", "id": "BS", "form": "cube", "size": 10, "thickness": 3, "glass": "N-BK7", "semi": 12,
             "ports": {
                "b": [air("d1", 45.0), mirror("M1"), air("d2", 50.0), mirror("M2"), air("d3", 50.0), mirror("M3"),
                      air("d4", 45.0), {"type": "join", "splitter": "BS", "port": "c"}],
                "c": [air("e", 20.0)], "d": [air("f", 20.0)]}}]});
    let p = Project::from_json(&p.to_string()).unwrap();
    let tol = |name: &str| json!({"param": name, "pm": 0.05, "label": name});
    let got = notes(
        &p,
        "TT",
        json!([
            tol("d0.t"),
            tol("d2.t"),
            tol("lens1.dy"),
            tol("lens1.tx"),
            tol("d4.t")
        ]),
    );
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(
        got[0].starts_with("2 tolerances move the later pass of "),
        "{got:?}"
    );
    assert!(got[0].contains("(d2.t, d4.t)"), "{got:?}");
    // 往復は、間隔の公差が往きと戻りに同じに効くので閉じたまま
    let s = splitter_system(json!({"form": "cube", "size": 20}), true, "TT");
    let m = spec_from_json(&json!({}), vec![s], &HashMap::new()).unwrap();
    assert!(m.tols.len() > 10);
    let got = lensbench_design::montecarlo::pass_notes(&m);
    assert!(got.is_empty(), "{got:?}");
}
