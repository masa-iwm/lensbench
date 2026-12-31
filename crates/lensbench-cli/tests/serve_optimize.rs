//! serve の optimize: CLI の optimize と同じ結果、apply で読み込んだ系に当たること、構成の並び。
//! 1 つの場でなので、別のテストの実行ファイルにしている（並列のテストと系を取り合わない）。

use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn call(sv: &Session, m: &str, p: Value) -> Value {
    sv.call(m, &p, None)
        .unwrap_or_else(|e| panic!("{m}: {}", e.message))
}

fn load(sv: &Session, file: &str, state: Option<&str>) {
    call(
        sv,
        "load",
        json!({
            "file": Path::new(ROOT).join(file).display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
            "state": state,
        }),
    );
}

#[test]
fn optimize_serve() {
    let sv = Session::new();
    // 1 つのテストの中で順に（1 つの場で）
    load(&sv, "tests/refs/A0/system.zmx", None);
    call(&sv, "set", json!({ "values": { "8.t": 0.3 } }));
    let t = json!({"type": "ray", "field": 1, "py": 0.7, "q": "y"});
    let p = json!({
        "vars": ["8.t", {"name": "6.c", "lo": 0.0, "hi": 0.05}],
        "merit": "spot",
        "terms": [t],
    });
    let r = call(&sv, "optimize", p.clone());
    assert!(r["merit"].as_f64().unwrap() < r["merit0"].as_f64().unwrap());
    assert_eq!(r["names"], json!(["8.t", "6.c"]));
    assert_eq!(r["applied"], json!(false));
    // 進み具合は終わると消える
    assert!(sv.optimize_progress().is_none());
    // 足した項の値（既定の項の後）
    let terms = r["terms"].as_array().unwrap();
    assert_eq!(terms.last().unwrap()["default"], json!(false));
    assert!(terms[0]["default"].as_bool().unwrap());
    // 系は変えていない
    assert_eq!(
        call(&sv, "get", json!({"param": "8.t"}))["value"],
        json!(0.3)
    );
    // DLS の設定: 余弦は 1 を超えないので gtol 1.1 は初めの点で止まる。qr・active_set でも同じ所に着く
    let mut pg = p.clone();
    pg["gtol"] = json!(1.1);
    let rg = call(&sv, "optimize", pg);
    assert_eq!(rg["stop"], json!("small_gradient"));
    assert_eq!(rg["x"], rg["x0"]);
    let mut pq = p.clone();
    pq["qr"] = json!(true);
    pq["active_set"] = json!(true);
    let rq = call(&sv, "optimize", pq);
    let m = r["merit"].as_f64().unwrap();
    assert!((rq["merit"].as_f64().unwrap() - m).abs() < 1e-6 * m, "{rq}");
    // apply で当てる
    let mut pa = p.clone();
    pa["apply"] = json!(true);
    let ra = call(&sv, "optimize", pa);
    assert_eq!(ra["applied"], json!(true));
    assert_eq!(ra["x"], r["x"]);
    assert_eq!(
        call(&sv, "get", json!({"param": "8.t"}))["value"],
        r["x"][0]
    );
    // 間違い
    for bad in [
        json!({"vars": ["8.t"], "terms": [{"type": "ray", "q": "y"}]}),
        json!({"vars": ["8.t"], "merit": "foo"}),
        json!({"vars": [{"name": "8.t", "configs": [3]}]}),
        json!({"vars": ["8.t"], "qr": "yes"}),
        json!({"vars": ["8.t"], "gtol": -1.0}),
    ] {
        assert!(
            lensbench_engine::Session::new()
                .call("optimize", &bad, None)
                .is_err(),
            "{bad}"
        );
    }
    // DLS の設定の誤りはほかの params の誤りと同じ要求の誤り（−32602）
    for bad in [
        json!({"vars": ["8.t"], "qr": "yes"}),
        json!({"vars": ["8.t"], "gtol": -1.0}),
        json!({"vars": ["8.t"], "gtol": "x"}),
    ] {
        let e = sv.call("optimize", &bad, None).unwrap_err();
        assert_eq!(e.code, -32602, "{bad}: {}", e.message);
    }

    // 構成の並び（プロジェクトの状態）: 2 つの状態の既定の項（視野 4 つずつ）。読み込んだ状態（far）に効かない変数は
    // 当てない
    load(
        &sv,
        "examples/projects/P6_states_focus_group.json",
        Some("far"),
    );
    let r = call(
        &sv,
        "optimize",
        json!({
            "vars": [{"name": "front.shift", "configs": [1]}, {"name": "front.shift", "configs": [2]}],
            "configs": ["far", "near"],
            "iters": 3,
            "apply": true,
        }),
    );
    assert_eq!(r["terms"].as_array().unwrap().len(), 8);
    assert_eq!(r["applicable"], json!([true, false]));
    assert_eq!(r["applied"], json!(true));
    assert_eq!(
        call(&sv, "get", json!({"param": "front.shift"}))["value"],
        r["x"][0]
    );
}

/// 読み込んだ状態で光の向きが逆・空気が合わさっている変数も、apply でその状態の系に当たる。own は状態によらない
#[test]
fn apply_reaches_a_state_with_other_light_direction_and_merged_air() {
    let lens = |id: &str, r: f64| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": r, "t": 3.0, "medium": {"n": 1.5, "v": 60}, "semi": 8}, {"radius": -r, "semi": 8}]}})
    };
    let air = |id: &str, t: f64| json!({"type": "air", "id": id, "t": t});
    let doc = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [{"type": "stop", "id": "S", "semi": 3}, air("G0", 1.0), lens("A", 60.0), air("G1", 20.0),
            {"type": "mirror", "id": "M", "surface": {"semi": 15}, "fold": [45, 0]},
            air("G2", 25.0), lens("C", 60.0), air("G3", 30.0)],
        "states": [{"name": "full"}, {"name": "less", "set": {"M": {"on": false, "off": "air"}}}],
    });
    let dir = std::env::temp_dir().join(format!("lb-serve-apply-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p.json");
    std::fs::write(&file, doc.to_string()).unwrap();
    let near = |a: &Value, b: f64| (a.as_f64().unwrap() - b).abs() < 1e-9 * (1.0 + b.abs());
    let mut owns = Vec::new();
    for state in ["full", "less"] {
        let sv = Session::new();
        load(&sv, file.to_str().unwrap(), Some(state));
        let get = |n: &str| call(&sv, "get", json!({"param": n}))["value"].clone();
        let sign = if state == "full" { -1.0 } else { 1.0 };
        assert!(near(&get("C:0.c"), sign / 60.0), "{state}");
        let r = call(
            &sv,
            "optimize",
            json!({"vars": ["C:0.c", "G1.t"], "configs": ["full", "less"], "iters": 3, "apply": true}),
        );
        assert_eq!(r["applicable"], json!([true, true]), "{state}");
        let own = [0, 1].map(|i| r["own"][i].as_f64().unwrap());
        assert!((own[0] - 1.0 / 60.0).abs() > 1e-6, "{own:?}");
        let rest = if state == "full" { 0.0 } else { 25.0 };
        assert!(near(&get("C:0.c"), sign * own[0]), "{state}: {own:?}");
        assert!(near(&get("G1.t"), own[1] + rest), "{state}: {own:?}");
        owns.push(own);
    }
    assert_eq!(owns[0], owns[1]);
    // 外して空気で残した玉の厚さ: 残した空気（ここでは G1 の間隔）は一緒に変わるが、玉の無い状態の系には書けない
    let mut doc = doc;
    doc["states"][1]["set"] = json!({"A": {"on": false, "off": "air"}});
    std::fs::write(&file, doc.to_string()).unwrap();
    for (state, there) in [("full", true), ("less", false)] {
        let sv = Session::new();
        load(&sv, file.to_str().unwrap(), Some(state));
        // ミラーまで（面 1〜5）の間隔の和
        let n = if state == "full" { 5 } else { 3 };
        let sum = || {
            let t = |j: usize| call(&sv, "get", json!({"param": format!("{j}.t")}));
            (1..n).map(|j| t(j)["value"].as_f64().unwrap()).sum::<f64>()
        };
        let was = sum();
        let r = call(
            &sv,
            "optimize",
            json!({"vars": ["A:0.t=1:10"], "configs": ["full", "less"], "iters": 3, "apply": true}),
        );
        assert_eq!(r["applicable"], json!([there]), "{state}");
        let step = r["own"][0].as_f64().unwrap() - 3.0;
        assert!(step.abs() > 1e-6, "{r}");
        assert!((sum() - was - step).abs() < 1e-9, "{state}: {was} {step}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 最適化は始めたときの系で回し、その間も読む・変える要求を止めない。回している間に系が変われば結果を当てない
#[test]
fn optimize_does_not_block_and_skips_stale_apply() {
    let sv = std::sync::Arc::new(Session::new());
    load(&sv, "tests/refs/A0/system.zmx", None);
    let p = json!({
        "vars": ["8.t", {"name": "6.c", "lo": 0.0, "hi": 0.05}],
        "merit": "spot",
        "iters": 1_000_000,
        "apply": true,
    });
    let mut skipped = false;
    for k in 0..5 {
        call(&sv, "set", json!({ "values": { "8.t": 0.3 } }));
        let (s2, p2) = (sv.clone(), p.clone());
        let h = std::thread::spawn(move || call(&s2, "optimize", p2));
        let t0 = std::time::Instant::now();
        while sv.optimize_progress().is_none() && !h.is_finished() {
            assert!(t0.elapsed().as_secs() < 30);
            std::thread::yield_now();
        }
        // 回している間も読める・変えられる
        let v = 1.0 + k as f64;
        call(&sv, "get", json!({"param": "8.t"}));
        call(&sv, "set", json!({ "values": { "8.t": v } }));
        sv.optimize_cancel();
        let r = h.join().unwrap();
        let now = call(&sv, "get", json!({"param": "8.t"}))["value"].clone();
        if r["applied"] == json!(false) {
            // 当てなかった: 後から入れた値が残り、注意が付く
            assert_eq!(now, json!(v));
            assert!(r["notes"].to_string().contains("system changed"), "{r}");
            skipped = true;
            break;
        }
    }
    assert!(skipped, "最適化が毎回 set より先に終わった");
}

/// スレッドのプールを使う場（threads ≥ 2）で、apply つきの最適化と別のスレッドの解析を並べても固まらない
/// （長い要求を読む要求のプールの盗みに載せない・場の鍵をプールのスレッドで待たない）
#[test]
fn optimize_with_threads_and_parallel_reads_does_not_hang() {
    let sv = std::sync::Arc::new(Session::new());
    load(&sv, "tests/refs/A0/system.zmx", None);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let (sv, stop) = (sv.clone(), stop.clone());
            std::thread::spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let p = json!({"cmd": "mtf", "freqs": [10, 20, 30]});
                    sv.call("analyze", &p, Some(4)).unwrap();
                }
            })
        })
        .collect();
    let (tx, rx) = std::sync::mpsc::channel();
    let s2 = sv.clone();
    std::thread::spawn(move || {
        let p = json!({"vars": ["1.c", "2.c"], "merit": "spot", "iters": 2, "apply": true});
        for _ in 0..30 {
            s2.call("optimize", &p, Some(4)).unwrap();
        }
        tx.send(()).unwrap();
    });
    let r = rx.recv_timeout(std::time::Duration::from_secs(120));
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(r.is_ok(), "最適化が終わらない（固まった）");
    for h in readers {
        h.join().unwrap();
    }
}

/// 同じプロセスの呼び手には、結果の型が決まっている method を型のまま返す（JSON を通さない）。JSON に書けば
/// serve の結果と同じ
#[test]
fn typed_answers_match_the_json_results() {
    use lensbench_engine::Answer;
    let sv = Session::new();
    load(&sv, "tests/refs/A0/system.zmx", None);
    let (a, _) = sv.call_answer("surface", &json!({}), None).unwrap();
    let Answer::Surfaces(t) = &a else {
        panic!("{a:?}");
    };
    assert!(!t.surfaces.is_empty());
    assert_eq!(a.into_json().unwrap(), call(&sv, "surface", json!({})));
    // 面を 1 つ指定したときは型のない JSON の答え
    let (a, _) = sv
        .call_answer("surface", &json!({ "surface": 1 }), None)
        .unwrap();
    assert!(a.as_json().is_some(), "{a:?}");
    let p = json!({ "vars": ["8.t"], "merit": "spot" });
    let (a, _) = sv.call_answer("optimize", &p, None).unwrap();
    let Answer::Optimize(t) = &a else {
        panic!("{a:?}");
    };
    assert_eq!(t.names, vec!["8.t".to_string()]);
    assert_eq!(a.into_json().unwrap(), call(&sv, "optimize", p));
    // 解析は結果の型のまま（書き出すときは JSON）
    let p = json!({ "cmd": "spot", "field": 1 });
    let (a, _) = sv.call_answer("analyze", &p, None).unwrap();
    let Answer::Analysis(t) = &a else {
        panic!("{a:?}");
    };
    assert_eq!(t.name(), "spot");
    assert!(
        t.get::<serde_json::Value>().is_none(),
        "spot has its own result type"
    );
    assert_eq!(a.into_json().unwrap(), call(&sv, "analyze", p));
    // 型の無い method は JSON
    let (a, _) = sv.call_answer("ping", &json!({}), None).unwrap();
    assert!(a.as_json().is_some_and(|v| v["version"].is_string()));
}

/// 大域の探索とガラスの置き換え: 結果の global_search・glass、apply で置き換えた材料と dn が読み込んだ系に当たる
#[test]
fn optimize_global_and_glass_apply() {
    let sv = Session::new();
    load(&sv, "tests/refs/A0/system.zmx", None);
    let vars: Vec<Value> = [1, 2, 3, 4, 6, 7]
        .iter()
        .map(|j| json!({"name": format!("{j}.c"), "lo": -0.08, "hi": 0.08}))
        .collect();
    let mut vs = vars.clone();
    vs.push(json!({"name": "3.dn", "lo": -0.05, "hi": 0.05}));
    let p = json!({
        "vars": vs,
        "starts": 4,
        "seed": 3,
        "stopped_as_vignetted": true,
        // カタログを省くと読み込んだ系のガラス（試験の SCHOTT の 4 種）から
        "glass": {"surfaces": [3], "candidates": 3},
        "apply": true,
    });
    let r = call(&sv, "optimize", p);
    let g = &r["global_search"];
    assert_eq!(g["ran"], json!(4));
    assert!(!g["solutions"].as_array().unwrap().is_empty());
    let gl = &r["glass"];
    assert_eq!(gl["changes"][0]["surface"], json!(3));
    let m = gl["materials"][0][1].as_str().unwrap().to_string();
    assert!(
        ["N-SK16", "F2", "N-BK7", "N-LAK9"].contains(&m.as_str()),
        "{m}"
    );
    assert_eq!(r["x"][6], json!(0.0));
    assert_eq!(r["applied"], json!(true), "{r}");
    // 当てた系: 材料が置き換わり、dn は 0、曲率は結果の値
    assert_eq!(
        call(&sv, "get", json!({"param": "3.dn"}))["value"],
        json!(0.0)
    );
    assert_eq!(
        call(&sv, "get", json!({"param": "1.c"}))["value"],
        r["x"][0]
    );
    let sd = call(&sv, "surface_data", json!({"surface": 3}));
    assert_eq!(sd["data"]["mat"].as_str(), Some(m.as_str()), "{sd}");
    // dn を変数にしない面の dn も、置き換えれば 0 にして当てる
    call(&sv, "set", json!({ "values": { "6.dn": 0.01 } }));
    let p6 = json!({"vars": vars, "glass": {"surfaces": [6], "candidates": 2}, "apply": true});
    let r6 = call(&sv, "optimize", p6);
    assert_eq!(r6["applied"], json!(true), "{r6}");
    assert_eq!(
        call(&sv, "get", json!({"param": "6.dn"}))["value"],
        json!(0.0)
    );
    // 間違い: 置き換える面が空気
    let bad = json!({"vars": vars, "glass": {"surfaces": [2]}});
    assert!(sv.call("optimize", &bad, None).is_err());
}

/// モデルガラスの nd・νd を変数にする: 評価関数が下がり、ほかの数はそのまま当たる。実在のガラスに置き換えると、材料が入って
/// 数の変数は当てない（値は置き換えたガラスの nd・νd）
#[test]
fn model_glass_numbers_are_variables() {
    let sv = Session::new();
    load(&sv, "tests/refs/A0/system.zmx", None);
    let mat = |m: &str| {
        let op = json!({"op": "set_material", "surface": 3, "material": m});
        call(&sv, "edit", json!({"ops": [op]}));
    };
    let now = || call(&sv, "surface_data", json!({"surface": 3}))["data"]["mat"].clone();
    mat("1.65,40,0.002");
    let p = json!({"vars": [{"name": "3.nd", "lo": 1.5, "hi": 1.9}, "3.vd", "6.c"], "apply": true});
    let r = call(&sv, "optimize", p.clone());
    assert!(
        r["merit"].as_f64().unwrap() < 0.9 * r["merit0"].as_f64().unwrap(),
        "{r}"
    );
    assert_eq!(r["applied"], json!(true), "{r}");
    let (nd, vd) = (r["x"][0].as_f64().unwrap(), r["x"][1].as_f64().unwrap());
    assert!(nd != 1.65 && vd != 40.0, "{nd} {vd}");
    assert_eq!(now(), json!(format!("{nd},{vd},0.002")));

    let mut g = p;
    g["glass"] = json!({"surfaces": [3], "candidates": 3});
    let r = call(&sv, "optimize", g);
    assert_eq!(r["applied"], json!(true), "{r}");
    let m = &r["glass"]["materials"][0][1];
    assert_eq!(&now(), m);
    assert_eq!(r["applicable"], json!([false, false, true]));
    let v = call(&sv, "get", json!({"param": "3.dn"}))["value"].clone();
    assert_eq!(v, json!(0.0));
    let nd = r["x"][0].as_f64().unwrap();
    assert!((1.4..2.0).contains(&nd), "{nd}");
}

/// マルチコンフィグの表に面の材料の行があるとき: 材料が構成で違えば組ごとに置き換え、apply は行の置き換えた構成の欄を書き換える
#[test]
fn optimize_glass_config_material_row() {
    let sv = Session::new();
    load(&sv, "tests/refs/A0/system.zmx", None);
    call(
        &sv,
        "edit",
        json!({ "ops": [
            { "op": "set_config_count", "n": 3 },
            { "op": "set_config_materials", "param": "3.material", "names": ["F2", "1.7,30", "F2"] },
        ] }),
    );
    let vars: Vec<Value> = [1, 2, 6, 7]
        .iter()
        .map(|j| json!({"name": format!("{j}.c"), "lo": -0.08, "hi": 0.08}))
        .collect();
    let p = json!({
        "vars": vars,
        "configs": [1, 2],
        "glass": {"surfaces": [3], "candidates": 2, "passes": 1, "exclude": ["N-SK16"]},
        "apply": true,
    });
    let r = call(&sv, "optimize", p);
    let gl = &r["glass"];
    let ch = gl["changes"].as_array().unwrap();
    // 構成 2 のモデルガラスは必ず置き換える（構成 2 だけの組）
    let c2 = ch
        .iter()
        .find(|c| c["configs"] == json!([2]))
        .expect("config 2");
    assert_eq!(c2["from"], json!("1.7,30"));
    let to2 = c2["to"].as_str().unwrap().to_string();
    assert_ne!(to2, "N-SK16");
    // 構成 1 の材料は F2 のままか、構成 1 だけの置き換え
    let to1 = ch
        .iter()
        .find(|c| c["configs"] == json!([1]))
        .map_or("F2".to_string(), |c| c["to"].as_str().unwrap().to_string());
    // 構成ごとの最後の材料は、違うときだけ
    if to1 == to2 {
        assert!(gl.get("config_materials").is_none(), "{gl}");
    } else {
        assert_eq!(gl["config_materials"], json!([[3, [to1, to2]]]), "{gl}");
    }
    assert_eq!(r["applied"], json!(true), "{r}");
    // 行の構成 1・2 の欄が置き換わり、問題に入れなかった構成 3 は F2 のまま
    let t = call(&sv, "config_table", json!({}));
    let row = t["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["param"] == "3.material")
        .unwrap()
        .clone();
    let names: Vec<String> = row["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            row["names"][v.as_f64().unwrap() as usize]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(names, [to1, to2, "F2".to_string()], "{row}");
}

/// 並べた状態で今の値が違う群の移動は、値の違う状態ごとの変数になり、それぞれの値から解く（最初の状態の値にそろえない）。
/// 効く状態は結果の configs。値の同じ間隔は 1 つの変数のまま
#[test]
fn values_that_differ_between_states_are_varied_per_state() {
    let sv = Session::new();
    load(&sv, "examples/projects/P17_zoom_three_groups.json", None);
    let term = |k: usize, target: f64| json!({"type": "paraxial", "q": "efl", "target": target, "weight": 10, "config": k});
    let states = ["wide", "mid", "tele"];
    let p = json!({"vars": ["G2.shift", "bfl.t"], "configs": states, "iters": 4,
        "terms": [term(1, 140.0), term(2, 160.0), term(3, 175.0)]});
    let r = call(&sv, "optimize", p);
    assert_eq!(
        r["names"],
        json!(["G2.shift", "G2.shift", "G2.shift", "bfl.t"])
    );
    assert_eq!(r["configs"], json!([[1], [2], [3], null]));
    assert_eq!(r["own0"], json!([0.0, 2.0, 5.0, 27.0]));
    // 「前」は、その状態だけの系の値
    let efl = |r: &Value| -> Vec<f64> {
        let t = r["terms"].as_array().unwrap().iter();
        let t = t.filter(|t| t["value_kind"] == "quantity");
        t.map(|t| t["value0"].as_f64().unwrap()).collect()
    };
    let was = efl(&r);
    assert_eq!(was.len(), 3, "{r}");
    for (n, was) in states.iter().zip(was) {
        let p = json!({"vars": ["bfl.t"], "configs": [n], "iters": 1, "terms": [term(1, 140.0)]});
        let alone = efl(&call(&sv, "optimize", p))[0];
        assert!(
            (was - alone).abs() < 1e-9 * alone.abs(),
            "{n}: {was} {alone}"
        );
    }
}

/// アフォーカルの系（状態で角度の単位を変える）を読んだ場
fn afocal(unit: &str) -> Session {
    let sv = Session::new();
    let p = json!({
        "wavelengths": [{ "um": 0.55 }],
        "aperture": { "type": "na", "value": 0.05 },
        "fields": { "type": "object_height", "points": [[0, 0]] },
        "object_distance": 49,
        "afocal": true,
        "afocal_unit": unit,
        "blocks": [
            { "type": "stop", "semi": 5 },
            { "type": "air", "id": "gap", "t": 2 },
            { "type": "surfaces", "id": "L", "surfaces": [{ "action": { "paraxial": { "f": 50 } } }] },
            { "type": "air", "t": 50 }
        ],
        "states": [{ "name": "same" }, { "name": "mm", "system": { "afocal": false } }]
    });
    call(&sv, "doc_set", json!({ "project": p }));
    sv
}

/// アフォーカルの最適化・公差の結果に、スポットの角度の単位が付き、値がその単位の値になっている。
/// 単位の違う状態を並べた評価関数の値には単位を付けない
#[test]
fn afocal_results_carry_the_angle_unit() {
    let p = json!({ "vars": ["gap.t=0.5:3"], "merit": "spot" });
    let run = |u: &str| call(&afocal(u), "optimize", p.clone());
    let (mrad, min) = (run("milliradians"), run("arc_minutes"));
    assert_eq!(mrad["spot_unit"], "mrad");
    assert_eq!(min["spot_unit"], "arcmin");
    let ratio = min["merit0"].as_f64().unwrap() / mrad["merit0"].as_f64().unwrap();
    let want = 1e-3 * 10_800.0 / std::f64::consts::PI;
    assert!((ratio / want - 1.0).abs() < 1e-9, "{ratio} {want}");

    let sv = afocal("milliradians");
    let units = |configs: Value| {
        let mut p = p.clone();
        p["configs"] = configs;
        call(&sv, "optimize", p)["spot_unit"].clone()
    };
    assert_eq!(units(json!(["same"])), "mrad");
    assert_eq!(units(json!(["mm"])), "mm");
    assert_eq!(units(json!(["same", "mm"])), "");

    let t = json!({ "trials": 2, "merit": "spot", "tols": [{ "param": "gap.t", "pm": 0.1 }] });
    assert_eq!(call(&sv, "tolerance", t)["spot_unit"], "mrad");
}
