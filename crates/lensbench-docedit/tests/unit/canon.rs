//! 開いた文書（[`lensbench_docedit::doc_open::open`]）が元のプロジェクトを落とさないかの確かめ。比べる形は型（`Project`）を通して既定を埋め、
//! 意味の同じ書き方をそろえたもの

use lensbench_project::Project;
use serde_json::{json, Value};
use std::collections::BTreeMap;

type R<T> = Result<T, String>;

fn no_id(b: &Value) -> bool {
    b["id"].as_str().is_none_or(str::is_empty)
}

fn f(v: &Value, d: f64) -> f64 {
    v.as_f64().unwrap_or(d)
}

/// 比べる形: 型（[`Project`]）を通して既定を埋め、意味の同じ書き方をそろえる。要素のブロックの id は比べない（元の id を
/// 要素に残すので同じになる。元で重なった id は組合せが付け直す）。状態・面の上書きなどが指す id は残る
pub(super) fn canon(v: &Value) -> R<Value> {
    let mut v = v.clone();
    // ブロックの基本の面の上書き（id を外す前に集める）
    fn base_edits(bs: &Value, out: &mut BTreeMap<String, Vec<Value>>) {
        for b in bs.as_array().into_iter().flatten() {
            if let (Some(id), Some(es)) = (b["id"].as_str(), b["surface_edits"].as_array()) {
                out.insert(id.to_string(), es.clone());
            }
            for k in lensbench_project::BLOCK_LISTS {
                if let Some(x) = b.pointer(k) {
                    base_edits(x, out);
                }
            }
        }
    }
    let mut base = BTreeMap::new();
    base_edits(&v["blocks"], &mut base);
    // 形式の印と版は読むときに確かめ済みで、書くときはいつも付ける
    if let Some(o) = v.as_object_mut() {
        for k in ["gui", "design", "format", "format_version"] {
            o.remove(k);
        }
    }
    fn strip_ids(bs: &mut Value) {
        for b in bs.as_array_mut().into_iter().flatten() {
            // 空気・群の id は空なら書かないのと同じ（型で読み直したプロジェクトは空の id も書く）
            if !matches!(b["type"].as_str(), Some("air" | "group")) || no_id(b) {
                b.as_object_mut().map(|o| o.remove("id"));
            }
            for k in lensbench_project::BLOCK_LISTS {
                if let Some(x) = b.pointer_mut(k).filter(|x| x.is_array()) {
                    strip_ids(x);
                }
            }
        }
    }
    if let Some(bs) = v.get_mut("blocks") {
        strip_ids(bs);
    }
    // 空気 0（id 無し・置き方なし）は書かないのと同じ（前の面の厚さに 0 を足す）
    fn drop_zero_air(bs: &mut Value) {
        let Some(a) = bs.as_array_mut() else { return };
        a.retain(|b| {
            !(b["type"] == "air"
                && no_id(b)
                && f(&b["t"], 1.0) == 0.0
                && b.as_object().is_some_and(|o| o.len() == 2))
        });
        for b in a.iter_mut() {
            for k in lensbench_project::BLOCK_LISTS {
                if let Some(x) = b.pointer_mut(k).filter(|x| x.is_array()) {
                    drop_zero_air(x);
                }
            }
        }
    }
    if let Some(bs) = v.get_mut("blocks") {
        drop_zero_air(bs);
    }
    // 最初の要素の前に続く空気（頭の id の無い絞りの後）は、媒質が同じで id が 1 つまでなら 1 つの空気と同じ
    if let Some(a) = v.get_mut("blocks").and_then(Value::as_array_mut) {
        let s = usize::from(a.first().is_some_and(|b| b["type"] == "stop" && no_id(b)));
        let n = a.iter().skip(s).take_while(|b| b["type"] == "air").count();
        let run = &a[s.min(a.len())..s + n];
        let same = run.iter().all(|b| b.get("medium") == run[0].get("medium"));
        if n >= 2 && same && run.iter().filter(|b| !no_id(b)).count() <= 1 {
            let t: f64 = run.iter().map(|b| f(&b["t"], 0.0)).sum();
            let mut air = run.iter().find(|b| !no_id(b)).unwrap_or(&run[0]).clone();
            air["t"] = json!(t);
            a.splice(s..s + n, [air]);
        }
    }
    let p: Project = serde_json::from_value(v).map_err(|e| e.to_string())?;
    let mut v = serde_json::to_value(&p).map_err(|e| e.to_string())?;
    // 状態の波長の重みは省くと 1（系の波長と同じ）。状態の視野の重みが全部 1 なら書かないのと同じ
    if let Some(sts) = v["states"].as_array_mut() {
        for st in sts {
            if let Some(f) = st["system"]["fields"].as_object_mut() {
                if f.get("weights").is_some_and(|w| {
                    w.is_null()
                        || w.as_array()
                            .is_some_and(|w| w.iter().all(|x| x.as_f64() == Some(1.0)))
                }) {
                    f.remove("weights");
                }
            }
            if let Some(ws) = st["system"]["wavelengths"].as_array_mut() {
                for w in ws {
                    if w.is_object() && w.get("weight").is_none_or(Value::is_null) {
                        w["weight"] = json!(1.0);
                    }
                }
            }
        }
    }
    // 視野の重みが全部 1 なら書かないのと同じ
    if v["fields"]["weights"]
        .as_array()
        .is_some_and(|w| w.iter().all(|x| x.as_f64() == Some(1.0)))
    {
        v["fields"].as_object_mut().map(|o| o.remove("weights"));
    }
    // ケラレ係数は書かない視野が 0、全部 0 なら書かないのと同じ
    let n = v["fields"]["points"].as_array().map_or(0, Vec::len);
    if let Some(vg) = v["fields"]["vignetting"].as_array_mut() {
        vg.resize(n.max(vg.len()), json!([0.0, 0.0, 0.0, 0.0, 0.0]));
        if vg
            .iter()
            .flat_map(|r| r.as_array().into_iter().flatten())
            .all(|x| x.as_f64() == Some(0.0))
        {
            vg.clear();
        }
    }
    // ブロックの面の上書きは 1 項目ずつ、面・項目の順に（同じ項目の順は残す）
    fn one_by_one(bs: &mut Value) {
        for b in bs.as_array_mut().into_iter().flatten() {
            if let Some(es) = b["surface_edits"].as_array() {
                // 座標ブレークの値は偏心・傾きと順序に分ける（組合せは別の項目で持つ）
                let mut one: Vec<Value> = es
                    .iter()
                    .flat_map(|e| {
                        let at = match e.get("coordinate_break") {
                            Some(i) => ("coordinate_break", i.clone()),
                            None => ("surface", e["surface"].clone()),
                        };
                        let mut items = Vec::new();
                        for (k, x) in e["set"].as_object().into_iter().flatten() {
                            if k == "coordinate_break" {
                                if x.get("decenter").is_some() || x.get("tilt").is_some() {
                                    let d = x.get("decenter").cloned().unwrap_or(json!([0.0, 0.0]));
                                    let t =
                                        x.get("tilt").cloned().unwrap_or(json!([0.0, 0.0, 0.0]));
                                    items.push((k.clone(), json!({ "decenter": d, "tilt": t })));
                                }
                                if let Some(o) = x.get("order") {
                                    items.push((k.clone(), json!({ "order": o })));
                                }
                            } else {
                                items.push((k.clone(), x.clone()));
                            }
                        }
                        items.into_iter().map(move |(k, x)| {
                            let mut o = json!({ "set": { k: x } });
                            o[at.0] = at.1.clone();
                            o
                        })
                    })
                    .collect();
                one.sort_by_key(|e| {
                    (
                        e.get("coordinate_break").is_some(),
                        e["surface"].as_u64().or(e["coordinate_break"].as_u64()),
                        e["set"].to_string(),
                    )
                });
                b["surface_edits"] = Value::Array(one);
            }
            for k in lensbench_project::BLOCK_LISTS {
                if let Some(x) = b.pointer_mut(k).filter(|x| x.is_array()) {
                    one_by_one(x);
                }
            }
        }
    }
    if let Some(bs) = v.get_mut("blocks") {
        one_by_one(bs);
    }
    // 状態の面の上書きも（状態の set のブロックの項目）
    for st in v["states"].as_array_mut().into_iter().flatten() {
        for x in st["set"]
            .as_object_mut()
            .into_iter()
            .flatten()
            .map(|(_, x)| x)
        {
            let mut one = Value::Array(vec![x.take()]);
            one_by_one(&mut one);
            *x = one[0].take();
        }
    }
    lensbench_docedit::combo_from::norm(&mut v);
    // 状態の面の上書きで、ブロックの基本の上書きと同じものは書かないのと同じ
    // 同じ形（1 項目ずつ・数は f64）にしてから比べる
    let base: BTreeMap<String, Vec<Value>> = base
        .into_iter()
        .map(|(id, es)| {
            let mut one = json!([{ "surface_edits": es }]);
            one_by_one(&mut one);
            lensbench_docedit::combo_from::norm(&mut one);
            let es = one[0]["surface_edits"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            (id, es)
        })
        .collect();
    for st in v["states"].as_array_mut().into_iter().flatten() {
        if let Some(set) = st.get_mut("set").and_then(Value::as_object_mut) {
            for (id, x) in set.iter_mut() {
                let Some(es) = x.get_mut("surface_edits").and_then(Value::as_array_mut) else {
                    continue;
                };
                es.retain(|e| !base.get(id).is_some_and(|b| b.contains(e)));
                if es.is_empty() {
                    x.as_object_mut().map(|o| o.remove("surface_edits"));
                }
            }
            set.retain(|_, x| x.as_object().is_none_or(|o| !o.is_empty()));
        }
    }
    // 状態の系の値で基本と同じものは書かないのと同じ
    let top = v.clone();
    for st in v["states"].as_array_mut().into_iter().flatten() {
        if let Some(m) = st.get_mut("system").and_then(Value::as_object_mut) {
            m.retain(|k, x| top.get(k).unwrap_or(&Value::Null) != x);
        }
    }
    Ok(v)
}

/// 読めるプロジェクトは全部開け、開いた文書は元と同じ（比べる形で）
#[test]
fn every_readable_project_opens_without_loss() {
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut n = 0;
    for dir in [
        "examples/projects",
        "examples/combos",
        "tests/splitter",
        "tests/filter_os",
        "tests/projects/P0",
        "tests/projects/A3",
    ] {
        let dir = root.join(dir);
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        files.sort();
        for p in files {
            let txt = std::fs::read_to_string(&p).unwrap();
            let v: Value = serde_json::from_str(&txt).unwrap();
            if v.get("blocks").is_none() || Project::from_json(&txt).is_err() {
                continue;
            }
            let d = lensbench_docedit::doc_open::open(&v, &dir)
                .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            let v = lensbench_docedit::combo_from::prepare(&v, &dir);
            let d = serde_json::to_value(&d).unwrap();
            let (a, b) = (canon(&v).unwrap(), canon(&d).unwrap());
            assert!(
                a == b,
                "{}: {}",
                p.display(),
                lensbench_docedit::combo_from::first_diff(&a, &b, "")
            );
            n += 1;
        }
    }
    assert!(n >= 25, "{n}");
}

/// 先頭に空気が続く形も、開いて書いたプロジェクトは元と同じ（前の絞りの後の 2 つ目の空気を落とさない）
#[test]
fn leading_runs_of_air_open_without_loss() {
    let stop = || json!({"type": "stop", "semi": 2});
    let air = |t: f64| json!({"type": "air", "t": t});
    let lens = json!({"type": "lens", "id": "L1", "source": {"surfaces": [
        {"radius": 20, "t": 3, "medium": "N-BK7", "semi": 5}, {"radius": -20, "semi": 5}]}});
    let mut water = air(2.0);
    water["medium"] = json!(1.33);
    let with_id = |mut b: Value, id: &str| {
        b["id"] = json!(id);
        b
    };
    let mirror = json!({"type": "mirror", "id": "M1", "surface": {"semi": 6}});
    let group = json!({"type": "group", "id": "G1", "blocks": [lens.clone()]});
    let cases = [
        vec![stop(), air(10.0), air(2.0), lens.clone()],
        vec![stop(), air(10.0), water, lens.clone()],
        vec![stop(), air(10.0), air(2.0), group],
        vec![stop(), air(10.0), air(2.0), mirror],
        vec![with_id(stop(), "S"), air(10.0), air(2.0), lens.clone()],
        vec![stop(), with_id(air(10.0), "A"), air(2.0), lens.clone()],
        vec![air(5.0), stop(), air(10.0), air(2.0), lens.clone()],
        vec![stop(), air(10.0), with_id(air(2.0), "A"), lens.clone()],
        vec![stop(), air(10.0), air(2.0), air(1.0), lens.clone()],
    ];
    let dir = std::env::temp_dir();
    for blocks in cases {
        let mut blocks = blocks;
        blocks.push(air(10.0));
        let v = json!({"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 4}, "blocks": blocks});
        let d = lensbench_docedit::doc_open::open(&v, &dir)
            .unwrap_or_else(|e| panic!("{}: {e}", v["blocks"]));
        let d = serde_json::to_value(&d).unwrap();
        let (a, b) = (canon(&v).unwrap(), canon(&d).unwrap());
        assert!(
            a == b,
            "{}: {}",
            v["blocks"],
            lensbench_docedit::combo_from::first_diff(&a, &b, "")
        );
    }
}

/// 前の絞りが無くても、最初の要素の前に続く空気は 1 つにまとめて開く。まとめられない並び（媒質の違う空気）は、
/// 絞りが無ければ断る（前の絞りを置くとき先頭の空気を外すので）。ブロックの外から指される空気はまとめない
#[test]
fn leading_runs_of_air_without_a_lead_stop_open() {
    let air = |t: f64| json!({"type": "air", "t": t});
    let lens = json!({"type": "lens", "id": "L1", "source": {"surfaces": [
        {"radius": 20, "t": 3, "medium": "N-BK7", "semi": 5}, {"radius": -20, "semi": 5}]}});
    let stop = json!({"type": "stop", "id": "S", "semi": 2});
    let mut water = air(2.0);
    water["medium"] = json!(1.33);
    let mut named = air(2.0);
    named["id"] = json!("A");
    let sys = |blocks: Vec<Value>| {
        json!({"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 4}, "blocks": blocks})
    };
    let dir = std::env::temp_dir();
    let open = |v: &Value| lensbench_docedit::doc_open::open(v, &dir);
    // 絞りが前にある並び: 開いた文書は元と同じ（比べる形で）
    for blocks in [
        vec![
            air(5.0),
            air(2.0),
            stop.clone(),
            air(10.0),
            lens.clone(),
            air(10.0),
        ],
        vec![
            air(5.0),
            named.clone(),
            stop.clone(),
            air(10.0),
            lens.clone(),
            air(10.0),
        ],
    ] {
        let v = sys(blocks);
        let d = open(&v).unwrap_or_else(|e| panic!("{}: {e}", v["blocks"]));
        let d = serde_json::to_value(&d).unwrap();
        let (a, b) = (canon(&v).unwrap(), canon(&d).unwrap());
        assert!(
            a == b,
            "{}: {}",
            v["blocks"],
            lensbench_docedit::combo_from::first_diff(&a, &b, "")
        );
        assert_eq!(d["blocks"][0]["t"], json!(7.0), "{d}");
    }
    // 絞りの無い並び: まとめてから前の絞りを置く
    let d = open(&sys(vec![air(5.0), air(2.0), lens.clone(), air(10.0)])).unwrap();
    assert_eq!(
        d.blocks
            .iter()
            .filter(|b| matches!(b, lensbench_project::Block::Air { .. }))
            .count(),
        2
    );
    // 媒質の違う空気は、絞りが無ければ断る。絞りがあれば変えずに開く
    let e = open(&sys(vec![air(5.0), water.clone(), lens.clone(), air(10.0)])).unwrap_err();
    assert!(e.contains("can't be joined"), "{e}");
    let v = sys(vec![
        air(5.0),
        water,
        stop.clone(),
        air(10.0),
        lens.clone(),
        air(10.0),
    ]);
    let d = serde_json::to_value(open(&v).unwrap()).unwrap();
    assert_eq!(d["blocks"][1]["medium"], json!(1.33), "{d}");
    // 状態・設計の変数が指す空気はまとめない
    let base = sys(vec![air(5.0), named, stop, air(10.0), lens, air(10.0)]);
    let mut v = base.clone();
    v["states"] = json!([{"name": "near", "set": {"A": {"t": 3}}}]);
    let mut w = base;
    w["design"] = json!({"swap": {"vars": ["A.t=1:3"]}});
    for v in [v, w] {
        let d = serde_json::to_value(open(&v).unwrap()).unwrap();
        assert_eq!(d["blocks"][1]["id"], json!("A"), "{d}");
    }
}

/// 絞りの無いプロジェクトを開いた文書は、展開した系が元（絞りを最初の面にしたもの）と同じ（物体から各面までの距離と
/// 絞りの位置。前は先頭の空気を外して絞りを 2 mm 前に置いていた）
#[test]
fn opening_without_a_stop_keeps_the_system() {
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let env = lensbench_project::Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let lens = |id: &str, r: f64| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": r, "t": 3, "medium": "N-BK7", "semi": 5}, {"radius": -r, "semi": 5}]}})
    };
    // 物体から: (面の頂点の z, 曲率) と、絞りの z
    let shape = |p: &Project| {
        let s = lensbench_project::expand(p, &env, &Default::default())
            .unwrap()
            .system;
        let mut z = 0.0;
        let mut faces = Vec::new();
        let mut stop = None;
        for f in &s.surfaces[1..] {
            let at = z + s.surfaces[0].t;
            if f.c != 0.0 {
                faces.push(((at * 1e9).round() as i64, (f.c * 1e12).round() as i64));
            }
            if f.stop {
                stop = Some((at * 1e9).round() as i64);
            }
            z += f.t;
        }
        (faces, stop)
    };
    for od in [json!(100.0), Value::Null] {
        let mut v = json!({"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 4},
            "blocks": [{"type": "air", "t": 7}, lens("A", 20.0), {"type": "air", "t": 4}, lens("B", 30.0),
                {"type": "air", "t": 50}]});
        if !od.is_null() {
            v["object_distance"] = od.clone();
        }
        // 元の系: 絞りの無い系は展開できないので、絞りを最初の面にしたもの（.zmx の取り込みなどの仮の絞りと同じ）
        let mut w = v.clone();
        w["blocks"][1]["stop"] = json!(0);
        let a = Project::from_json(&w.to_string()).unwrap();
        let b = lensbench_docedit::doc_open::open(&v, &root).unwrap();
        if od.is_null() {
            // 無限遠: 物体の面の厚さは比べられないので、最初の面からの距離で
            let (fa, sa) = shape(&a);
            let (fb, sb) = shape(&b);
            let rel = |f: &[(i64, i64)], s: Option<i64>| {
                let z0 = f[0].0;
                (
                    f.iter()
                        .map(|(z, c)| (z.saturating_sub(z0), *c))
                        .collect::<Vec<_>>(),
                    s.map(|s| s.saturating_sub(z0)),
                )
            };
            assert_eq!(rel(&fa, sa), rel(&fb, sb));
        } else {
            assert_eq!(
                shape(&a),
                shape(&b),
                "{}",
                serde_json::to_value(&b).unwrap()["blocks"]
            );
        }
    }
}
