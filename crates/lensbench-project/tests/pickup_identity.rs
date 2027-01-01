//! 値をそのまま写す状態のピックアップは、系を変えないか、エラーになる（写せる欄と要素の種類の総当たり）

use lensbench_project::{expand, BlockSpans, Env, ExpandOpts, Expansion, Project};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

/// ピックアップで写せる面の欄
const FIELDS: [&str; 15] = [
    "radius", "c", "conic", "asph", "t", "medium", "semi", "mech", "dn", "disp", "chip", "coating",
    "comment", "ignore", "aperture",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 面の値を、数は丸めの違いを除いて比べる
fn same(a: &str, b: &str) -> bool {
    let cut = |c: char| !(c.is_ascii_alphanumeric() || "+-._".contains(c));
    let (mut x, mut y) = (a.split(cut), b.split(cut));
    loop {
        match (x.next(), y.next()) {
            (None, None) => return true,
            (Some(p), Some(q)) if p == q => {}
            (Some(p), Some(q)) => match (p.parse::<f64>(), q.parse::<f64>()) {
                (Ok(p), Ok(q)) if (p - q).abs() <= 1e-9 * (1.0 + p.abs()) => {}
                _ => return false,
            },
            _ => return false,
        }
    }
}

fn run(doc: &Value, env: &Env, path: Option<&str>) -> Result<Expansion, String> {
    let p = Project::from_json(&doc.to_string()).map_err(|e| e.to_string())?;
    let o = ExpandOpts {
        state: Some("s"),
        path,
        ..Default::default()
    };
    expand(&p, env, &o).map_err(|e| e.to_string())
}

/// 系の面ごとの値（復路の絞りの名前は往路と同じに）
fn faces(x: &Expansion) -> Vec<String> {
    let text = |s| format!("{s:?}").replace("STOP (return)", "STOP");
    x.system.surfaces.iter().map(text).collect()
}

/// 違う面の番号（面の数が違えば全部）
fn differ(a: &[String], b: &[String]) -> Vec<usize> {
    let n = a.len().max(b.len());
    (0..n)
        .filter(|&j| !matches!((a.get(j), b.get(j)), (Some(p), Some(q)) if same(p, q)))
        .collect()
}

/// 往路の最初の範囲の、要素の面（座標ブレークを除く）の系の面
fn own(x: &Expansion, b: &BlockSpans) -> Vec<usize> {
    let Some(&[p, q]) = b.forward.first() else {
        return Vec::new();
    };
    let cb = |j: &usize| x.system.surfaces[*j].is_coord_break();
    (p..=q).filter(|j| !cb(j)).collect()
}

/// 状態 s のピックアップ 1 つで組む
fn pick(
    doc: &Value,
    env: &Env,
    path: Option<&str>,
    to: Value,
    set: Option<f64>,
) -> Result<Vec<String>, String> {
    let mut doc = doc.clone();
    let mut p = json!({ "to": to });
    if let Some(v) = set {
        p["scale"] = json!(0);
        p["offset"] = json!(v);
    }
    doc["states"][0]["picks"] = json!([p]);
    run(&doc, env, path).map(|x| faces(&x))
}

/// 文書 doc（光路 path）の全部の要素・面・欄を試し、合わないものを bad に。組めた数を返す
///
/// - 値をそのまま写すと、系は変わらない
/// - 群 `W` の面の値を変えたものは、中の要素の同じ面の値を変えたものと同じ
fn sweep(name: &str, doc: &Value, env: &Env, path: Option<&str>, bad: &mut Vec<String>) -> usize {
    let mut doc = doc.clone();
    doc["states"] = json!([{ "name": "s" }]);
    let Ok(base) = run(&doc, env, path) else {
        return 0;
    };
    let was = faces(&base);
    let spans = base.block_spans();
    let mut n = 0;
    for b in &spans {
        for (surface, j) in own(&base, b).into_iter().enumerate() {
            let at = |field: &str| json!({"block": b.id, "surface": surface, "field": field});
            let label = format!("{name} {path:?} {}:{surface}", b.id);
            for field in FIELDS {
                let Ok(now) = pick(&doc, env, path, at(field), None) else {
                    continue;
                };
                n += 1;
                let d = differ(&was, &now);
                if !d.is_empty() {
                    bad.push(format!("{label} {field}: 面 {d:?}"));
                }
            }
            if !b.id.starts_with('W') {
                continue;
            }
            let inner = (spans.iter().filter(|x| x.id != b.id)).find_map(|x| {
                let v = own(&base, x);
                let i = v.iter().position(|&k| k == j)?;
                Some((&x.id, i, i + 1 == v.len()))
            });
            let Some((id, i, last)) = inner else { continue };
            for (field, v) in [("radius", 41.0), ("semi", 6.0), ("conic", 0.3), ("t", 7.0)] {
                // 中の要素の最後の面の厚さは、要素の後ろの空気を含まない
                if field == "t" && last {
                    continue;
                }
                let to = json!({"block": id, "surface": i, "field": field});
                let a = pick(&doc, env, path, at(field), Some(v));
                let b = pick(&doc, env, path, to, Some(v));
                let (Ok(a), Ok(b)) = (a, b) else { continue };
                n += 1;
                let d = differ(&a, &b);
                if !d.is_empty() {
                    bad.push(format!("{label} {field} と {id}:{i}: 面 {d:?}"));
                }
            }
        }
    }
    n
}

/// 見本と、BS を 1 つずつ群に入れたもの・先頭の絞りの後ろを全部群に入れたもの・取り込みにしたもの
fn variants(name: &str, doc: &Value, dir: &Path) -> Vec<(String, Value)> {
    let mut out = vec![(name.to_string(), doc.clone())];
    let blocks = doc["blocks"].as_array().unwrap();
    let mut each = blocks.clone();
    for (k, b) in each.iter_mut().enumerate() {
        if b["type"] == "splitter" {
            *b = json!({"type": "group", "id": format!("W{k}"), "blocks": [b.take()]});
        }
    }
    let with = |blocks: Value| {
        let mut d = doc.clone();
        d["blocks"] = blocks;
        d
    };
    if each != *blocks {
        out.push((format!("{name}（BS を群に）"), with(json!(each))));
    }
    let (head, rest) = blocks.split_at(2.min(blocks.len()));
    let after = |b: Value| with(json!([head, &[b]].concat()));
    let whole = json!({"type": "group", "id": "W", "blocks": rest});
    out.push((format!("{name}（全部を群に）"), after(whole)));
    let mut inner = with(json!(blocks));
    lensbench_project::doc_ops::absolutize(&mut inner, &root().join("examples/projects"));
    for k in ["states", "beams", "gui", "design", "mechanics"] {
        inner.as_object_mut().unwrap().remove(k);
    }
    let file = dir.join(format!("{name}.json"));
    std::fs::write(&file, inner.to_string()).unwrap();
    let file = json!({"path": file, "from": 2});
    let import = json!({"type": "import", "id": "T", "source": {"file": file}});
    let mut d = after(import);
    for k in ["beams", "mechanics"] {
        d.as_object_mut().unwrap().remove(k);
    }
    out.push((format!("{name}（取り込みに）"), d.clone()));
    // 取り込みの範囲の最後が群
    let file = dir.join(format!("{name}.group.json"));
    let mut grouped = inner.clone();
    grouped["blocks"] =
        json!([head, &[json!({"type": "group", "id": "G", "blocks": rest})]].concat());
    std::fs::write(&file, grouped.to_string()).unwrap();
    let last = d["blocks"].as_array().unwrap().len() - 1;
    d["blocks"][last]["source"]["file"]["path"] = json!(file);
    d["blocks"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "air", "t": 20}));
    out.push((format!("{name}（群を取り込みに）"), d));
    let glasses = doc.get("glass_catalogs").cloned().unwrap_or(json!([]));
    // ユーザーカタログの品（BS は 1 つずつの品も）
    let cat = dir.join(format!("{name}.cat.json"));
    let mut items = json!({"all": {"glass_catalogs": glasses, "blocks": inner["blocks"].as_array().unwrap()[2.min(blocks.len())..]}});
    let mut each = blocks.clone();
    for (k, b) in each.iter_mut().enumerate() {
        if b["type"] == "splitter" {
            let item = format!("i{k}");
            items[&item] = json!({"glass_catalogs": glasses, "blocks": [b.take()]});
            *b = json!({"type": "import", "id": format!("X{k}"), "source": {"user": {"path": cat, "item": item}}});
        }
    }
    items["file"] = json!({"glass_catalogs": glasses, "blocks": [
        {"type": "import", "id": "T", "source": {"file": {"path": dir.join(format!("{name}.json")), "from": 2}}}
    ]});
    std::fs::write(&cat, json!({ "items": items }).to_string()).unwrap();
    if each != *blocks {
        out.push((format!("{name}（BS を品に）"), with(json!(each))));
    }
    let import =
        json!({"type": "import", "id": "X", "source": {"user": {"path": cat, "item": "all"}}});
    out.push((format!("{name}（品に）"), after(import)));
    // 品の中のファイルの取り込み
    let import =
        json!({"type": "import", "id": "X", "source": {"user": {"path": cat, "item": "file"}}});
    out.push((format!("{name}（品の中の取り込みに）"), after(import)));
    out
}

#[test]
fn identity_pickups_keep_the_system() {
    let dir = root().join("examples/projects");
    let tmp = std::env::temp_dir().join(format!("lb-pick-identity-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut docs: Vec<(String, Value)> = Vec::new();
    for f in std::fs::read_dir(&dir).unwrap() {
        let f = f.unwrap().path();
        if f.extension().is_some_and(|x| x == "json") {
            let doc: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
            docs.extend(variants(
                &f.file_stem().unwrap().to_string_lossy(),
                &doc,
                &tmp,
            ));
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    // ここから先はファイルが変わらないので、調べたことを覚えて使い回す（同じカタログ・ガラスを数十万回も調べる。
    // Windows では調べるのが重く、この試験だけで 2 分を超えていた）
    let files = lensbench_core::vfs::Snapshot::of_current();
    let sweep_all = || {
        let env = Env {
            step_files: None,
            base: dir.clone(),
            glass_dirs: vec![root().join("tests/glass")],
            catalog: None,
        };
        let (mut n, mut bad) = (BTreeMap::new(), Vec::new());
        while let Some((name, doc)) = docs.get(next.fetch_add(1, Relaxed)) {
            let beams =
                (doc["beams"].as_array().into_iter().flatten()).filter_map(|b| b["name"].as_str());
            for path in [None, Some("R"), Some("TR"), Some("RR")]
                .into_iter()
                .chain(beams.map(Some))
            {
                *n.entry(name.clone()).or_insert(0) += sweep(name, doc, &env, path, &mut bad);
            }
        }
        (n, bad)
    };
    let work = || lensbench_core::vfs::with(files.clone(), sweep_all);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let done: Vec<_> = std::thread::scope(|s| {
        let all: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    std::fs::remove_dir_all(&tmp).ok();
    let bad: Vec<String> = done.iter().flat_map(|x| x.1.clone()).collect();
    // どの入れ方も、見本の減り・組めない入れ方で試す範囲が狭くなっていない（カタログの要る見本などは組めない）
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for (name, n) in done.iter().flat_map(|x| &x.0) {
        let kind = name.find('（').map_or("", |i| &name[i..]);
        *kinds.entry(kind).or_default() += usize::from(*n > 0);
    }
    for (kind, least) in [
        ("", 17),
        ("（BS を群に）", 5),
        ("（全部を群に）", 15),
        ("（取り込みに）", 12),
        ("（群を取り込みに）", 10),
        ("（BS を品に）", 4),
        ("（品に）", 13),
        ("（品の中の取り込みに）", 12),
    ] {
        let n = kinds.get(kind).copied().unwrap_or(0);
        assert!(n >= least, "{kind}: {n}, {kinds:?}");
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// 品・取り込み・群の中の傾けた玉の値をピックアップで変えると、中身にその値を書いたものと同じ。品の中のファイルの取り込みの
/// 中のブロックは、外から指せない（黙って違う所を変えない）
#[test]
fn pickups_inside_items_match_the_written_values() {
    let tmp = std::env::temp_dir().join(format!("lb-pick-items-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let env = Env {
        step_files: None,
        base: tmp.clone(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let head = json!({"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 2}, "fields": {"type": "angle", "points": [[0, 0]]}});
    let doc = |blocks: Value| {
        let mut d = head.clone();
        d["blocks"] = blocks;
        d
    };
    let stop = json!([{"type": "stop", "semi": 1}, {"type": "air", "t": 2}]);
    let stop = stop.as_array().unwrap();
    // 玉 L の厚さ・半径を書いた系。kind は L の入れ方
    let build = |kind: &str, tag: &str, t: f64, radius: f64| {
        let lens = json!({"type": "lens", "id": "L", "decenter": [0.3, 0], "tilt": [5, 2, 0], "source": {"surfaces": [
            {"radius": radius, "t": t, "medium": "N-BK7", "semi": 10}, {"radius": -30, "semi": 9}]}});
        let group = json!({"type": "group", "id": "G", "tilt": [0, 4, 0], "blocks": [lens, {"type": "air", "t": 3}]});
        let inner = if kind.contains('G') { group } else { lens };
        let file = tmp.join(format!("{kind}-{tag}.json"));
        let content = if kind.starts_with("XT") {
            std::fs::write(
                &file,
                doc(json!(
                    [stop.as_slice(), std::slice::from_ref(&inner)].concat()
                ))
                .to_string(),
            )
            .unwrap();
            json!({"type": "import", "id": "T", "source": {"file": {"path": file, "from": 2}}})
        } else {
            inner
        };
        let cat = tmp.join(format!("{kind}-{tag}.cat.json"));
        let items = json!({"items": {"i": {"glass_catalogs": ["SCHOTT"], "blocks": [content]}}});
        std::fs::write(&cat, items.to_string()).unwrap();
        let x = json!({"type": "import", "id": "X", "tilt": [0, 0, 7], "source": {"user": {"path": cat, "item": "i"}}});
        let end = json!([{"type": "air", "t": 10}, {"type": "lens", "id": "K", "source": {"surfaces": [
            {"radius": 60, "t": 2, "medium": "F2"}, {"radius": -60}]}}, {"type": "air", "t": 20}]);
        let mut d = doc(json!(
            [stop.as_slice(), &[x], end.as_array().unwrap()].concat()
        ));
        d["states"] = json!([{ "name": "s" }]);
        d
    };
    for kind in ["XL", "XGL", "XTL", "XTGL"] {
        let base = build(kind, "a", 4.0, 50.0);
        for (field, v, t, radius) in [("t", 7.0, 7.0, 50.0), ("radius", 41.0, 4.0, 41.0)] {
            let want = faces(&run(&build(kind, "b", t, radius), &env, None).unwrap());
            let got = |block: &str| {
                let to = json!({"block": block, "surface": 0, "field": field});
                pick(&base, &env, None, to, Some(v))
            };
            if kind.starts_with("XT") {
                assert!(got("T/L").unwrap_err().contains("catalog item"), "{kind}");
            } else {
                for block in ["X/L", "L"] {
                    let d = differ(&want, &got(block).unwrap());
                    assert!(d.is_empty(), "{kind} {block} {field}: {d:?}");
                }
            }
        }
    }
    std::fs::remove_dir_all(&tmp).ok();
}

/// BS を持つ群の面の番号は経路で変わるので、写す元の状態が写す先の経路で組めなければ誤り（ほかの経路の面から読まない）
#[test]
fn pickups_from_a_state_without_the_path_are_refused() {
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let bs = |id: &str| json!({"type": "splitter", "id": id, "form": "cube", "size": 10, "glass": "N-BK7", "ratio": 0.5});
    let mut doc = json!({"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 2}, "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [{"type": "stop", "semi": 1}, {"type": "air", "t": 2},
            {"type": "group", "id": "W", "blocks": [bs("B1"), {"type": "air", "t": 3},
                {"type": "lens", "id": "L", "source": {"surfaces": [{"radius": 40, "t": 2, "medium": "N-BK7"}, {"radius": -40}]}}]},
            {"type": "air", "t": 5}, bs("B2"), {"type": "air", "t": 20}],
        "states": [{"name": "off", "set": {"B2": {"on": false}}},
            {"name": "s", "picks": [{"to": {"block": "W", "surface": 2, "field": "semi"}, "from": "off"}]}]});
    let e = run(&doc, &env, Some("TT")).unwrap_err();
    assert!(e.contains("can't be expanded along path TT"), "{e}");
    // 番号が経路で変わらない玉は、組める経路で読む
    doc["states"][1]["picks"][0]["to"]["block"] = json!("L");
    doc["states"][1]["picks"][0]["to"]["surface"] = json!(0);
    run(&doc, &env, Some("TT")).unwrap();
}

/// ファイルの取り込みの面を外から変えると、中身にその値を書いたものと同じか、エラー（中の置き方の戻りを置き直せない、中で
/// 2 回以上通る面の片方だけが変わるなど）
#[test]
fn edits_of_imported_faces_match_the_written_values_or_are_refused() {
    let dir = std::env::temp_dir().join(format!("lb-import-faces-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env = Env {
        step_files: None,
        base: dir.clone(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let head = json!([{"type": "stop", "semi": 1}, {"type": "air", "t": 2}]);
    let doc = |blocks: &[Value]| {
        json!({"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "epd", "value": 1}, "blocks": ([head.as_array().unwrap().as_slice(), blocks].concat())})
    };
    let lens = |tilt: f64, key: &str, v: Value| {
        let mut l = json!({"type": "lens", "id": "L", "tilt": [tilt, 0, 0], "source": {"surfaces": [
            {"radius": 50, "t": 4, "medium": "N-BK7", "semi": 9}, {"radius": -60, "semi": 9}]}});
        if !key.is_empty() {
            l["source"]["surfaces"][0][key] = v;
        }
        l
    };
    let air = |t: f64| json!({"type": "air", "t": t});
    let mirror = json!({"type": "mirror", "id": "M", "back": true, "surface": {"semi": 20}});
    // 中身 inner を取り込んで状態を当てた系
    let open = |inner: &[Value], state: Value| {
        std::fs::write(dir.join("in.json"), doc(inner).to_string()).unwrap();
        let import = json!({"type": "import", "id": "T", "source": {"file": {"path": "in.json", "from": 2}}});
        let group = json!({"type": "group", "id": "W", "blocks": [import, air(10.0)]});
        let mut d = doc(&[group, lens(0.0, "", Value::Null), air(20.0)]);
        d["blocks"][3]["id"] = json!("K");
        d["states"] = json!([state]);
        run(&d, &env, None).map(|x| (faces(&x), x))
    };
    let plain = json!({"name": "s"});
    let pick = |block: &str, surface: usize, field: &str, v: f64| json!({"name": "s", "picks": [{"to": {"block": block, "surface": surface, "field": field}, "scale": 0, "offset": v}]});
    let edit = |block: &str, key: &str, v: Value| json!({"name": "s", "set": {block: {"surface_edits": [{"surface": 0, "set": {key: v}}]}}});
    let same = |a: &[String], b: &[String]| assert_eq!(differ(a, b), Vec::<usize>::new());
    // 取り込みの範囲の最後の群: 後ろの空気（群の中 3、取り込みの中 5、外 10）のうち、群の中の分だけを読み書きする
    let grouped = |t: f64| {
        let g = json!({"type": "group", "id": "G", "blocks": [lens(0.0, "", Value::Null), air(t)]});
        [g, air(5.0)]
    };
    let mut copy = pick("T/G", 1, "t", 0.0);
    copy["picks"][0]["scale"] = json!(1);
    same(
        &open(&grouped(3.0), copy).unwrap().0,
        &open(&grouped(3.0), plain.clone()).unwrap().0,
    );
    same(
        &open(&grouped(3.0), pick("T/G", 1, "t", 7.0)).unwrap().0,
        &open(&grouped(7.0), plain.clone()).unwrap().0,
    );
    // 取り込みの面: 中の玉がまっすぐなら書いたのと同じ、傾いていれば厚さは変えられない
    for (key, v) in [
        ("t", json!(7.0)),
        ("semi", json!(7.0)),
        ("radius", json!(41.0)),
    ] {
        for tilt in [0.0, 5.0] {
            let want = open(&[lens(tilt, key, v.clone())], plain.clone()).unwrap();
            for block in ["T", "W"] {
                let got = [
                    open(&[lens(tilt, "", Value::Null)], edit(block, key, v.clone())),
                    open(
                        &[lens(tilt, "", Value::Null)],
                        pick(block, 0, key, v.as_f64().unwrap()),
                    ),
                ];
                for got in got {
                    if key == "t" && tilt != 0.0 {
                        let e = got.unwrap_err();
                        assert!(e.contains("inside a decentered or tilted block"), "{e}");
                        continue;
                    }
                    let (got, x) = got.unwrap();
                    same(&got, &want.0);
                    // 縁の外でける浮動開口も新しい半直径で
                    let ap =
                        |x: &Expansion| x.system.surfaces.iter().map(|d| d.ap).collect::<Vec<_>>();
                    assert_eq!(ap(&x), ap(&want.1), "{key}");
                }
            }
        }
    }
    // 中で戻る鏡: つながっている値は往路・復路の両方に、ほかは変えられない
    let fold = |key: &str, v: Value| [lens(0.0, key, v), air(3.0), mirror.clone()];
    let alone = |inner: &[Value], state: Value| {
        std::fs::write(dir.join("in.json"), doc(inner).to_string()).unwrap();
        let mut d = doc(&[
            json!({"type": "import", "id": "T", "source": {"file": {"path": "in.json", "from": 2}}}),
        ]);
        d["states"] = json!([state]);
        run(&d, &env, None).map(|x| faces(&x))
    };
    let start = fold("", Value::Null);
    for (key, v) in [
        ("radius", json!(41.0)),
        ("conic", json!(0.3)),
        ("t", json!(7.0)),
        ("medium", json!("F2")),
    ] {
        same(
            &alone(&start, edit("T", key, v.clone())).unwrap(),
            &alone(&fold(key, v), plain.clone()).unwrap(),
        );
    }
    for (key, v) in [
        ("semi", json!(7)),
        ("mech", json!(12)),
        ("chip", json!(1)),
        ("coating", json!("I.s=0.5,p=0.5")),
        ("comment", json!("x")),
        ("ignore", json!(true)),
        ("asph", json!([0.0, 1e-6])),
        ("aperture", json!({"type": "circular", "max": 5})),
    ] {
        let e = alone(&start, edit("T", key, v)).unwrap_err();
        assert!(
            e.contains("more than once inside the imported"),
            "{key}: {e}"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}
