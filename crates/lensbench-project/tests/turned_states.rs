//! 状態がレンズの向き（`reversed`）を基本と変えるときの、面の上書き・ピックアップ: 番号と値は基本の向きのもので、どちらの向きでも
//! 同じ面に付く。状態の系は、基本の系のレンズを y 軸のまわりに 180° 回したものになる

use lensbench_core::action::Action;
use lensbench_core::surface::{Aperture, Surface};
use lensbench_project::{doc_ops::find_block, expand, Env, ExpandOpts, Project};
use serde_json::{json, Value};
use std::path::PathBuf;

const N: usize = 3;

fn env() -> Env<'static> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        step_files: None,
        base: root.join("tests/refs"),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    }
}

/// 面を直接書いた玉の中身
fn rows() -> Value {
    json!({ "surfaces": [
        { "radius": 50, "conic": -0.1, "asph": [0, 2e-6], "t": 3, "medium": "N-BK7", "semi": 9, "coating": "I.98" },
        { "radius": 80, "shape": "zernike_fringe", "t": 2, "medium": "F2", "semi": 8,
          "zernike": { "fringe": true, "norm": 8.0, "coef": [0, 1e-3, 2e-3], "extrapolate": true,
            "dx": 0, "dy": 0 } },
        { "radius": 70, "conic": -0.3, "semi": 7 }] })
}

/// 同じ中身を、系のファイル・カタログの品から読むブロック（面の数は読まないと分からない）
fn sources() -> Vec<(&'static str, Value)> {
    sources_of(rows())
}

/// 中身の面が rows の玉（[`sources`]）
fn sources_of(rows: Value) -> Vec<(&'static str, Value)> {
    // 並んで回る試験が、書きかけのファイルを読まないように
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let k = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("lb-turned-states-{}-{k}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let lens = json!({ "type": "lens", "id": "K", "source": rows });
    let p = doc(lens.clone(), json!([]));
    let file = dir.join("lens.json");
    lensbench_project::sysfile::save(&file, &built(&p, None)).unwrap();
    let cat = dir.join("cat.json");
    let item = json!({ "items": { "L": { "glass_catalogs": ["SCHOTT"], "blocks": [lens] } } });
    std::fs::write(&cat, item.to_string()).unwrap();
    vec![
        ("rows", lens),
        (
            "file",
            json!({ "type": "lens", "id": "K", "source": { "file": { "path": file, "lens": 1 } } }),
        ),
        (
            "item",
            json!({ "type": "import", "id": "K", "source": { "user": { "path": cat, "item": "L" } } }),
        ),
    ]
}

fn doc(k: Value, states: Value) -> Project {
    let v = json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{ "um": 0.5875618 }],
        "aperture": { "type": "epd", "value": 4 },
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 }, k, { "type": "air", "t": 50 }],
        "states": states
    });
    Project::from_json(&v.to_string()).unwrap()
}

fn built(p: &Project, state: Option<&str>) -> lensbench_core::System {
    let o = ExpandOpts {
        state,
        ..ExpandOpts::default()
    };
    expand(p, &env(), &o).unwrap().system
}

fn faces(p: &Project, state: Option<&str>) -> Vec<Surface> {
    let s = built(p, state).surfaces.clone();
    s[2..s.len() - 1].to_vec()
}

/// 面 a と、y 軸のまわりに 180° 回した面 b が同じ面か（後の間隔は見ない）
fn same_face(a: &Surface, b: &Surface, why: &str) {
    assert_eq!(a.typ(), b.typ(), "{why}");
    let near = |x: f64, y: f64, what: &str| {
        assert!(
            (x - y).abs() <= 1e-12 * x.abs().max(1.0),
            "{why}: {what} {x} {y}"
        );
    };
    let parts = |s: &Surface| {
        (
            s.semi,
            s.mech_semi,
            s.coat.clone(),
            s.comment.clone(),
            s.ignore,
            s.chip_zone,
        )
    };
    assert_eq!(parts(a), parts(b), "{why}");
    for (x, y) in [(1.5, 2.0), (-1.5, 2.0), (0.0, 3.0), (2.5, -0.5)] {
        near(
            a.shape().sag(x, y).0,
            0.0 - b.shape().sag(0.0 - x, y).0,
            "sag",
        );
        let phase = |s: &Surface, x: f64| match s.action() {
            Action::Diffract(d) => d.map_or(0.0, |d| d.phase(x, y).0),
            _ => 0.0,
        };
        near(phase(a, x), phase(b, 0.0 - x), "phase");
    }
    let dx = |s: &Surface| match s.ap {
        Aperture::Rect { dx, dy, hx, hy } => Some([dx, dy, hx, hy]),
        _ => None,
    };
    assert_eq!(
        dx(a),
        dx(b).map(|v| [0.0 - v[0], v[1], v[2], v[3]]),
        "{why}: aperture"
    );
    let error = |s: &Surface| {
        let e = s.figure_error.as_ref()?;
        Some((e.on(), e.angle(), e.gain(), e.zern()?.coef.clone()))
    };
    let (ea, eb) = (error(a), error(b));
    assert_eq!(ea.is_some(), eb.is_some(), "{why}: figure error");
    if let (Some(x), Some(y)) = (ea, eb) {
        assert_eq!((x.0, x.1, x.2), (y.0, 0.0 - y.1, y.2), "{why}");
        for (k, (p, q)) in x.3.iter().zip(&y.3).enumerate() {
            // Fringe の 3 番目（y のチルト）までの符号: 定数・y は変わり、x は変わらない
            near(*p, if k == 1 { *q } else { 0.0 - q }, "figure coef");
        }
    }
}

/// 並び b が、並び a を回したものか
fn same_turned(a: &[Surface], b: &[Surface], why: &str) {
    assert_eq!(a.len(), b.len(), "{why}");
    let n = a.len();
    for i in 0..n {
        same_face(&a[i], &b[n - 1 - i], &format!("{why}, face {i}"));
        if i + 1 < n {
            let (x, y) = (&a[i], &b[n - 2 - i]);
            assert_eq!((x.t, &x.mat), (y.t, &y.mat), "{why}, gap {i}");
        }
    }
}

/// 上書きの例。最後の面の後の間隔（`t`）は玉の外なので書かない
fn edits() -> Vec<Value> {
    vec![
        json!({ "radius": 40 }),
        json!({ "c": 0.01, "conic": -2.0, "asph": [1e-4, 2e-6] }),
        json!({ "semi": 5, "mech": 6, "chip": 0.2, "coating": "I.90", "comment": "x", "ignore": false }),
        json!({ "t": 4.5 }),
        json!({ "medium": "N-LAK9", "radius": 33 }),
        json!({ "aperture": { "type": "rect", "hx": 3, "hy": 2, "dx": 0.5, "dy": 0.25 } }),
        json!({ "shape": "toroid", "toroid": { "cx": 0.02 } }),
        json!({ "shape": "biconic_xy", "biconic": { "cx": 0.02, "conic_x": -1 },
            "xy": { "norm": 6, "terms": [[1, 0, 1e-3], [2, 1, 2e-3], [1, 2, 3e-3]] } }),
        json!({ "shape": "zernike_standard", "zernike": { "norm": 9, "coef": [0, 1e-3, 2e-3, 3e-3, 0, 1e-3],
            "dx": 0.3, "dy": 0.1 } }),
        json!({ "action": { "binary1": { "phase": { "order": 1, "norm": 8,
            "terms": [[2, 1, 3.0], [1, 2, -2.0], [0, 1, 30.0], [1, 0, 12.0]] } } } }),
        json!({ "shape": "tilted", "asph": [0.01, 0.02] }),
        json!({ "shape": "irregular", "asph": [0.1, 0.2, 0.3, 0.4, 1e-3, 2e-3, 3e-3, 20] }),
        json!({ "action": { "grating": { "lines_per_mm": 100, "order": -1 } } }),
        json!({ "figure_error": { "zernike": { "fringe": true, "norm": 9, "coef": [1e-4, 2e-4, 3e-4],
            "extrapolate": true, "dx": 0, "dy": 0 }, "angle": 20, "scale": 0.5, "on": true } }),
    ]
}

/// どの種類の上書きも、どの面のものも、基本・状態のどちらに書いても、向きを変えた状態で同じ面に付く。中身を直接書いた玉も、
/// 読まないと面の数が分からない玉（ファイル・カタログの品）も同じ
#[test]
fn edits_stay_on_their_face_when_a_state_turns_the_lens() {
    for (name, k) in sources() {
        for reversed in [false, true] {
            for set in edits() {
                let gap = set.get("t").is_some() || set.get("medium").is_some();
                for face in 0..N - usize::from(gap) {
                    let why = format!("{name} reversed {reversed} face {face} {set}");
                    let list = json!([{ "surface": face, "set": set }]);
                    let mut k = k.clone();
                    k["reversed"] = json!(reversed);
                    let plain = doc(k.clone(), json!([]));
                    let mut with = k.clone();
                    with["surface_edits"] = list.clone();
                    let turn = json!({ "K": { "reversed": !reversed } });
                    let p = doc(with, json!([{ "name": "back", "set": turn }]));
                    let a = faces(&p, None);
                    assert_ne!(a, faces(&plain, None), "{why}");
                    same_turned(&a, &faces(&p, Some("back")), &why);
                    // 状態だけが書いた上書きも、番号は基本の向き
                    let own = json!({ "K": { "reversed": !reversed, "surface_edits": list } });
                    let q = doc(k, json!([{ "name": "back", "set": own }]));
                    assert_eq!(faces(&q, Some("back")), faces(&p, Some("back")), "{why}");
                    assert_eq!(faces(&q, None), faces(&plain, None), "{why}");
                }
            }
        }
    }
}

/// 種類を書かずに Zernike の項だけを変えた上書きも、面の種類（Fringe か Standard か）のとおりに直す
#[test]
fn a_partial_zernike_edit_reads_the_type_of_the_face() {
    for (name, mut k) in sources() {
        k["surface_edits"] = json!([{ "surface": 1, "set": { "zernike": { "coef": [0, 3e-3, -1e-3, 2e-3, 5e-4, 7e-4] } } }]);
        let p = doc(
            k,
            json!([{ "name": "back", "set": { "K": { "reversed": true } } }]),
        );
        same_turned(&faces(&p, None), &faces(&p, Some("back")), name);
    }
}

/// 上書きを直せない向きの変更は、理由を出して断る
#[test]
fn an_edit_that_cannot_turn_says_why() {
    let p = doc(
        json!({ "type": "lens", "id": "K", "source": rows(), "surface_edits": [
            { "surface": 0, "set": { "before": { "decenter": [0.5, 0] } } }] }),
        json!([{ "name": "back", "set": { "K": { "reversed": true } } }]),
    );
    let o = ExpandOpts {
        state: Some("back"),
        ..ExpandOpts::default()
    };
    let e = expand(&p, &env(), &o).map(|_| ()).unwrap_err().to_string();
    assert!(
        e.contains("block K") && e.contains("the edit of before on surface 0"),
        "{e}"
    );
}

/// 状態のピックアップの面の番号と値も基本の向き。写す先・元のどちらの状態が向きを変えていても、同じ面の値を写す
#[test]
fn picks_read_and_write_the_same_face_in_any_direction() {
    let own = json!([{ "surface": 0, "set": { "radius": 40, "conic": -2.0, "asph": [1e-4, 2e-6] } },
        { "surface": 1, "set": { "t": 4.5, "medium": "N-LAK9",
            "zernike": { "coef": [0, 3e-3, -1e-3] } } }]);
    let keys = [
        (0, "radius", None),
        (0, "conic", None),
        (0, "asph", None),
        (0, "asph", Some(1)),
        (1, "t", None),
        (1, "medium", None),
        (1, "zernike_coef", None),
        (1, "zernike_coef", Some(1)),
        (1, "zernike_coef", Some(2)),
    ];
    for (name, k) in sources() {
        for (from, to) in [(false, true), (true, false), (true, true)] {
            for (face, field, index) in keys {
                let why = format!("{name} {from} -> {to}: {face}.{field} {index:?}");
                let mut at = json!({ "block": "K", "surface": face, "field": field });
                if let Some(i) = index {
                    at["index"] = json!(i);
                }
                let states = json!([
                    { "name": "a", "set": { "K": { "reversed": from, "surface_edits": own } } },
                    { "name": "b", "set": { "K": { "reversed": to } }, "picks": [{ "to": at, "from": "a" }] },
                    { "name": "c", "set": { "K": { "reversed": !to } }, "picks": [{ "to": at, "from": "a" }] }
                ]);
                let p = doc(k.clone(), states);
                // 写した先は、向きを変えても同じ面
                let (b, c) = (faces(&p, Some("b")), faces(&p, Some("c")));
                same_turned(&b, &c, &why);
                // 写した面の値は、元と同じ
                let fwd = if to { c } else { b };
                let mut a = faces(&p, Some("a"));
                if from {
                    let mut q = serde_json::to_value(&p).unwrap();
                    q["states"][0]["set"]["K"]["reversed"] = json!(false);
                    a = faces(&Project::from_json(&q.to_string()).unwrap(), Some("a"));
                }
                let (x, y) = (&fwd[face], &a[face]);
                let base = &faces(&p, None)[face];
                match (field, index) {
                    ("radius", _) => assert!((x.c - y.c).abs() < 1e-15 && x.c != base.c, "{why}"),
                    ("conic", _) => assert_eq!(x.k, y.k, "{why}"),
                    ("asph", None) => assert_eq!(x.asph(), y.asph(), "{why}"),
                    ("asph", Some(i)) => assert_eq!(x.asph()[i], y.asph()[i], "{why}"),
                    ("t", _) => assert_eq!(x.t, y.t, "{why}"),
                    ("medium", _) => assert_eq!(x.mat, y.mat, "{why}"),
                    (_, i) => {
                        let (u, v) = (&x.zern().unwrap().coef, &y.zern().unwrap().coef);
                        let list: Vec<usize> = i.map_or_else(|| (0..3).collect(), |i| vec![i]);
                        list.into_iter()
                            .for_each(|i| assert_eq!(u[i], v[i], "{why}"));
                    }
                }
            }
        }
    }
}

/// 向きを 2 回直すと元に戻る。系の面の値の名前で 1 つずつ直しても同じ
#[test]
fn turning_edits_twice_gives_them_back() {
    use lensbench_project::turn_edits::turned_edits;
    for set in edits() {
        for surface in 0..N {
            let list =
                vec![serde_json::from_value(json!({ "surface": surface, "set": set })).unwrap()];
            let turn = |v: &[_]| turned_edits(v, N, true, &|_, _| None).unwrap();
            let (once, twice) = (turn(&list), turn(&turn(&list)));
            // 中の面の、向きによらない値と、最後の面の後の間隔は変わらない
            let still = surface == 1 || (surface == N - 1 && set.get("t").is_some());
            assert!(once != list || still, "{surface} {set}");
            let flat = |v: &[lensbench_project::SurfaceEdit]| {
                let mut out: Vec<(usize, String, String)> = v
                    .iter()
                    .flat_map(|e| e.set.iter().map(|(k, x)| (e.surface, k.clone(), nums(x))))
                    .collect();
                out.sort();
                out
            };
            assert_eq!(flat(&twice), flat(&list), "{surface} {set}");
        }
    }
}

/// 整数と小数を同じに書いた JSON（0 の項は省く）
fn nums(v: &Value) -> String {
    match v {
        Value::Number(x) => format!("{:e}", x.as_f64().unwrap() + 0.0),
        Value::Array(a) => a.iter().map(nums).collect::<Vec<_>>().join(","),
        Value::Object(o) => o
            .iter()
            .filter(|(_, x)| !x.is_null() && x.as_f64() != Some(0.0))
            .map(|(k, x)| format!("{k}:{};", nums(x)))
            .collect(),
        v => v.to_string(),
    }
}

/// 状態を当てたプロジェクトのブロックは、中身を直接書いた玉なら、もう今の向きの番号になっている
#[test]
fn a_written_lens_is_turned_when_the_state_is_applied() {
    let mut k = json!({ "type": "lens", "id": "K", "source": rows() });
    k["surface_edits"] = json!([{ "surface": 0, "set": { "radius": 40, "t": 4 } }]);
    let p = doc(
        k,
        json!([{ "name": "back", "set": { "K": { "reversed": true } } }]),
    );
    let q = p.with_state("back").unwrap();
    let v = serde_json::to_value(find_block(&q.blocks, "K")).unwrap();
    let want =
        json!([{ "surface": 2, "set": { "radius": -40.0 } }, { "surface": 1, "set": { "t": 4 } }]);
    assert_eq!(v["surface_edits"], want);
    assert!(!v.to_string().contains("turned"), "{v}");
}

/// 反転した状態で開いた系の面の値を変えて書き戻すと、上書きは基本の向きの番号で書かれ、変えた面がその値になる。基本では同じ面が変わる
#[test]
fn values_written_back_from_a_turned_state_land_on_their_face() {
    use lensbench_project::edit_ops::EditOp;
    use lensbench_project::turn_edits::turned_ids;
    use lensbench_project::writeback::{write_back, Edited};
    for (name, k) in sources() {
        let p = doc(
            k,
            json!([{ "name": "back", "set": { "K": { "reversed": true } } }]),
        );
        for (face, field, v) in [
            (0, "c", 0.02),
            (2, "k", -3.0),
            (1, "t", 6.5),
            (1, "z2", 4e-3),
        ] {
            let why = format!("{name} face {face} {field}");
            let o = ExpandOpts {
                state: Some("back"),
                ..ExpandOpts::default()
            };
            let x = expand(&p, &env(), &o).unwrap();
            let param = format!("{}.{field}", face + 2);
            let q = x.system.param(&param).unwrap();
            let want = x.system.with_params(&[(q, v)]).unwrap();
            let map: Vec<_> = x.map.iter().map(|o| o.face.clone()).collect();
            let turned = turned_ids(&p, Some("back"));
            let ed = Edited {
                system: &want,
                faces: &map,
                before: &x.system,
                turned: &turned,
            };
            let ops: Vec<EditOp> =
                serde_json::from_value(json!([{ "op": "set_param", "param": param, "value": v }]))
                    .unwrap();
            let mut r = p.clone();
            let notes = write_back(&mut r, ed, &ops, &|_| Ok(()));
            assert!(notes.is_empty(), "{why}: {notes:?}");
            let got = faces(&r, Some("back"));
            assert_eq!(got, want.surfaces[2..2 + N], "{why}");
            same_turned(&faces(&r, None), &got, &why);
        }
    }
}

/// 項の並びの読み方が面の行だけに書いてあるとき、係数だけの上書き・係数 1 つのピックアップも、端の面の種類のとおりに裏返す
#[test]
fn coefficient_edits_read_the_type_of_an_end_face() {
    let irregular = json!({ "zs": 1e-3, "za": 2e-3, "zc": 3e-3, "decenter": [0.1, 0.2], "tilt": [0.3, 0.4], "angle": 20 });
    let ends = [
        (
            json!({ "shape": "zernike_standard", "zernike": { "fringe": false, "norm": 8, "coef": [0, 1e-3], "extrapolate": true, "dx": 0, "dy": 0 } }),
            json!({ "zernike": { "coef": [0, 3e-3, -1e-3, 2e-3, 5e-4, 7e-4] } }),
            ("zernike_coef", 1),
        ),
        (
            json!({ "shape": "tilted", "tilted": { "tan": [0.03, 0.01] } }),
            json!({ "asph": [0.01, 0.02] }),
            ("asph", 0),
        ),
        (
            json!({ "shape": "irregular", "irregular": irregular }),
            json!({ "asph": [0.3, 0.1, 0.2, 0.5, 2e-3, 1e-3, 4e-3, -30] }),
            ("asph", 3),
        ),
    ];
    for (row, set, (field, index)) in ends {
        for face in [0, N - 1] {
            for reversed in [false, true] {
                let why = format!("{row} {face} {reversed}");
                let mut k =
                    json!({ "type": "lens", "id": "K", "source": rows(), "reversed": reversed });
                let at = if reversed { N - 1 - face } else { face };
                let t = k["source"]["surfaces"][at].as_object_mut().unwrap();
                t.retain(|x, _| ["t", "medium", "semi", "radius"].contains(&x.as_str()));
                t.extend(row.as_object().unwrap().clone());
                let turn = json!({ "K": { "reversed": !reversed } });
                let plain = k.clone();
                k["surface_edits"] = json!([{ "surface": face, "set": set }]);
                let p = doc(k, json!([{ "name": "back", "set": turn }]));
                same_turned(&faces(&p, None), &faces(&p, Some("back")), &why);
                let to = json!({ "block": "K", "surface": face, "field": field, "index": index });
                let pick = json!([{ "to": to, "scale": 2 }]);
                let p = doc(
                    plain,
                    json!([{ "name": "fwd", "picks": pick }, { "name": "back", "set": turn, "picks": pick }]),
                );
                let (a, b) = (faces(&p, Some("fwd")), faces(&p, Some("back")));
                assert_ne!(a, faces(&p, None), "{why}");
                same_turned(&a, &b, &why);
            }
        }
    }
}

/// 基本の向きを替えると、基本は裏返しになり、自分で向きを書いた状態は変わらない。上書き・ピックアップも同じ面に付いたまま
#[test]
fn turning_the_base_keeps_every_value_on_its_face() {
    use lensbench_project::turn_edits::{turn_base, Coefs};
    let shown = [Coefs::Power, Coefs::Fringe, Coefs::Power].map(|c| (c, Vec::new()));
    for (name, k) in sources() {
        for base in [false, true] {
            let e = json!([{ "surface": 0, "set": { "radius": 40, "t": 4, "asph": [1e-4, 2e-6] } },
                { "surface": 1, "set": { "zernike": { "coef": [0, 3e-3, -1e-3] } } }]);
            let own = json!([{ "surface": 2, "set": { "radius": 61, "semi": 5 } }]);
            let mut k = k.clone();
            k["reversed"] = json!(base);
            k["surface_edits"] = e;
            let at = |i: usize, f: &str| json!({ "block": "K", "surface": i, "field": f });
            let coef = json!({ "block": "K", "surface": 1, "field": "zernike_coef", "index": 2 });
            let p = doc(
                k,
                json!([
                    { "name": "plain", "set": {} },
                    { "name": "fwd", "set": { "K": { "reversed": false, "surface_edits": own } } },
                    { "name": "back", "set": { "K": { "reversed": true, "surface_edits": own } } },
                    { "name": "picks", "set": { "K": { "reversed": !base } }, "picks": [
                        { "to": at(0, "c"), "from": "fwd", "scale": 1.5, "offset": 1e-3 },
                        { "to": at(2, "conic"), "src": at(0, "c"), "from": "back", "offset": -0.5 },
                        { "to": at(0, "t"), "src": at(1, "t"), "offset": 0.5 },
                        { "to": coef, "from": "", "scale": 3 },
                        { "to": at(2, "asph"), "from": "back" }] }
                ]),
            );
            let ops = turn_base(&p, "K", (None, Some(&shown))).unwrap();
            let q = lensbench_project::doc_ops::apply(&p, &ops).unwrap();
            for s in [None, Some("plain")] {
                same_turned(&faces(&p, s), &faces(&q, s), &format!("{name} {s:?}"));
            }
            for s in ["fwd", "back", "picks"] {
                let (a, b) = (faces(&p, Some(s)), faces(&q, Some(s)));
                assert_eq!(a.len(), b.len());
                for (x, y) in a.iter().zip(&b) {
                    let of = |f: &Surface| {
                        let z = f.zern().map(|z| z.coef.clone());
                        (f.c, f.k, f.t, f.semi, f.asph().to_vec(), z)
                    };
                    assert_eq!(of(x), of(y), "{name} {base} {s}");
                }
            }
            // 2 回で元の文書
            let back = turn_base(&q, "K", (None, Some(&shown))).unwrap();
            let r = lensbench_project::doc_ops::apply(&q, &back).unwrap();
            for s in [None, Some("fwd"), Some("picks")] {
                assert_eq!(faces(&r, s), faces(&p, s), "{name} {base} {s:?}");
            }
            // 面の数が分からなければ、別の面に付けずに断る
            let no = turn_base(&p, "K", (None, None));
            assert_eq!(no.is_ok(), name == "rows", "{name}");
        }
    }
}

/// 面の上書きの並びを項目で写すピックアップは、向きを変えた状態では断る（番号と符号が違う）。同じ向きなら写せる
#[test]
fn a_pick_of_the_edit_list_is_refused_in_a_turned_state() {
    let k = json!({ "type": "lens", "id": "K", "source": rows(),
        "surface_edits": [{ "surface": 0, "set": { "radius": 40 } }] });
    for item in ["surface_edits", "surface_edits/0/set/radius"] {
        for (from, to) in [(false, false), (false, true), (true, false), (true, true)] {
            let p = doc(
                k.clone(),
                json!([
                    { "name": "a", "set": { "K": { "reversed": from, "surface_edits": [{ "surface": 0, "set": { "radius": 45 } }] } } },
                    { "name": "b", "set": { "K": { "reversed": to } },
                        "picks": [{ "to": { "block": "K", "item": item }, "from": "a" }] }
                ]),
            );
            match p.with_state("b") {
                Ok(_) => assert!(!from && !to, "{item} {from} {to}"),
                Err(e) => {
                    let e = e.to_string();
                    assert!(
                        (from || to) && e.contains("state b: pickup: surface_edits"),
                        "{e}"
                    );
                }
            }
        }
    }
}

/// 状態の上書きの並びは、基本の向きを替えた後も基本の並びと置き換わったまま（空でも消えない）。種類も、効いていない基本の
/// 上書きからは引かない
#[test]
fn turning_the_base_keeps_the_list_of_a_state_apart() {
    use lensbench_project::turn_edits::{turn_base, Coefs};
    let shown = [Coefs::Tilted, Coefs::Fringe, Coefs::Power].map(|c| (c, Vec::new()));
    for (name, mut k) in sources() {
        k["surface_edits"] =
            json!([{ "surface": 0, "set": { "shape": "tilted", "asph": [0.01, 0.02] } }]);
        let own = json!([{ "surface": 0, "set": { "asph": [1e-4, 2e-6] } }]);
        let p = doc(
            k,
            json!([{ "name": "empty", "set": { "K": { "surface_edits": [] } } },
                { "name": "own", "set": { "K": { "surface_edits": own } } }]),
        );
        let ops = turn_base(&p, "K", (None, Some(&shown))).unwrap();
        let q = lensbench_project::doc_ops::apply(&p, &ops).unwrap();
        for s in [None, Some("empty"), Some("own")] {
            same_turned(&faces(&p, s), &faces(&q, s), &format!("{name} {s:?}"));
        }
    }
}

/// インポートの最後の面の後の間隔 `t` の上書きは、状態がインポートを反転しても、ブロックの終わりまでの間隔として効く:
/// 後ろの空気のブロックは残り、鏡の後では符号だけが変わる。玉では、どちらの向きでも使わない値なので断る
#[test]
fn the_last_thickness_keeps_the_air_after_a_turned_import() {
    let states = json!([{ "name": "back", "set": { "K": { "reversed": true } } },
        { "name": "pick", "set": { "K": { "reversed": true } },
          "picks": [{ "to": { "block": "K", "surface": N - 1, "field": "t" }, "scale": 1, "offset": 1.5 }] }]);
    let mirror = json!({ "type": "mirror", "surface": { "radius": -300 } });
    for behind in [false, true] {
        let p = |k: &Value, edits: Value| {
            let mut k = k.clone();
            k["surface_edits"] = edits;
            let mut v = serde_json::to_value(doc(k, states.clone())).unwrap();
            if behind {
                let blocks = v["blocks"].as_array_mut().unwrap();
                blocks.insert(1, mirror.clone());
            }
            Project::from_json(&v.to_string()).unwrap()
        };
        let sign = if behind { -1.0 } else { 1.0 };
        for (name, k) in sources() {
            let edit = json!([{ "surface": N - 1, "set": { "t": 1.5 } }]);
            let (e, k) = (p(&k, edit), p(&k, json!([])));
            for (p, state, want) in [
                (&e, None, [3.0, 2.0, 51.5]),
                (&e, Some("back"), [2.0, 3.0, 51.5]),
                (&k, Some("pick"), [2.0, 3.0, 51.5]),
            ] {
                let why = format!("{name} {state:?} behind {behind}");
                let o = ExpandOpts {
                    state,
                    ..ExpandOpts::default()
                };
                let s = expand(p, &env(), &o).map(|x| x.system.surfaces.clone());
                if name != "item" {
                    let e = s.unwrap_err().to_string();
                    assert!(
                        e.contains("the thickness after the last surface"),
                        "{why}: {e}"
                    );
                    continue;
                }
                let s = s.unwrap();
                let at = s.len() - 1 - N;
                let gaps: Vec<f64> = s[at..at + N].iter().map(|x| sign * x.t).collect();
                assert_eq!(gaps, want, "{why}");
            }
        }
    }
}

/// 種類だけを替えた上書き（`asph` の数は中身のものが残る）は、状態が向きを変えても、基本の向きを替えても、玉の群を反転しても、
/// 同じ面を裏返したものになる。符号の変わる項は前の種類と後の種類で違う
#[test]
fn a_type_change_keeps_the_numbers_of_the_face_in_every_turn() {
    use lensbench_project::turn_edits::{kind_of, turn_base, Terms};
    let irregular = json!({ "radius": 50, "semi": 8, "shape": "irregular", "irregular": { "decenter": [1e-3, 2e-3],
        "tilt": [3e-7, 4e-9], "zs": 1e-11, "za": 2e-13, "zc": 3e-15, "angle": 2e-17 } });
    let asphere = json!({ "radius": 50, "semi": 8, "asph": [1e-3, 2e-3, 3e-3, 4e-3, 1e-5] });
    let tilted = json!({ "semi": 8, "shape": "tilted", "tilted": { "tan": [0.01, 0.02] } });
    let sets = [
        json!({ "shape": "odd_asphere" }),
        json!({ "asph": [] }),
        json!({ "shape": "irregular" }),
        json!({ "shape": "tilted" }),
        json!({ "shape": null }),
        json!({ "shape": "toroid", "toroid": { "cx": 0.02 } }),
        json!({ "action": { "grating": { "lines_per_mm": 100, "order": -1 } } }),
    ];
    for row in [irregular, asphere, tilted] {
        let mut first = row.clone();
        first["t"] = json!(3);
        first["medium"] = json!("N-BK7");
        let all = json!({ "surfaces": [first, { "radius": 80, "t": 2, "medium": "F2", "semi": 8 }, row] });
        for (name, k) in sources_of(all) {
            for set in &sets {
                for (face, base) in [(0, false), (2, false), (0, true)] {
                    let why = format!("{name} {set} face {face} reversed {base} {row}");
                    let list = json!([{ "surface": face, "set": set }]);
                    let mut k = k.clone();
                    k["reversed"] = json!(base);
                    k["surface_edits"] = list.clone();
                    let states = json!([
                        { "name": "back", "set": { "K": { "reversed": !base } } },
                        { "name": "own", "set": { "K": { "surface_edits": list } } },
                        { "name": "none", "set": { "K": { "surface_edits": [] } } }]);
                    let p = doc(k.clone(), states.clone());
                    let a = faces(&p, None);
                    same_turned(&a, &faces(&p, Some("back")), &why);
                    for here in [None, Some("back"), Some("own"), Some("none")] {
                        let shown: Vec<_> = (faces(&p, here).iter())
                            .map(|d| (kind_of(d, Terms::Shape).unwrap(), d.asph().to_vec()))
                            .collect();
                        let ops = turn_base(&p, "K", (here, Some(&shown))).unwrap();
                        let q = lensbench_project::doc_ops::apply(&p, &ops).unwrap();
                        for s in [None, Some("own"), Some("none")] {
                            same_turned(
                                &faces(&p, s),
                                &faces(&q, s),
                                &format!("{why} {here:?} {s:?}"),
                            );
                        }
                    }
                    // 群の反転（状態は「own」だけが種類を替える組も）
                    for (bare, mirror) in [(false, false), (true, false), (true, true)] {
                        let mut k = k.clone();
                        if bare {
                            k["surface_edits"] = json!([]);
                        }
                        let g = json!({ "type": "group", "id": "G", "blocks": [k] });
                        let mut p = doc(g, states.clone());
                        if mirror {
                            // 鏡の後でも、残る数は光が進む向きのもの
                            let mut v = serde_json::to_value(&p).unwrap();
                            let m = json!({ "type": "mirror", "surface": { "radius": null, "semi": 30 } });
                            let b = v["blocks"].as_array_mut().unwrap();
                            b.insert(2, m);
                            b.insert(3, json!({ "type": "air", "t": 20 }));
                            p = Project::from_json(&v.to_string()).unwrap();
                        }
                        let op = lensbench_project::reverse_group_op(&p, &env(), "G").unwrap();
                        let q = lensbench_project::doc_ops::apply(&p, &[op]).unwrap();
                        let at = |p: &Project, s| faces(p, s).split_off(usize::from(mirror));
                        for s in [None, Some("own"), Some("none")] {
                            same_turned(
                                &at(&p, s),
                                &at(&q, s),
                                &format!("{why} group {bare} {s:?}"),
                            );
                        }
                    }
                }
            }
        }
    }
}

/// 向きを変えた状態で面の種類だけを替える編集を書き戻しても、残る係数は編集した系と同じ
#[test]
fn a_type_change_in_a_turned_state_is_written_back() {
    use lensbench_project::turn_edits::turned_ids;
    use lensbench_project::writeback::{write_back, Edited};
    let irregular = json!({ "decenter": [0.1, 0.2], "tilt": [0.3, 0.4], "zs": 1e-3, "za": 2e-3, "zc": 3e-3, "angle": 20 });
    for (row, to) in [
        (
            json!({ "shape": "irregular", "irregular": irregular }),
            "ODDASPHE",
        ),
        (
            json!({ "shape": "irregular", "irregular": irregular }),
            "EVENASPH",
        ),
        (json!({ "asph": [1e-3, 2e-3, 3e-3, 4e-3] }), "IRREGULA"),
        (json!({ "asph": [1e-3, 2e-3, 3e-3, 4e-3] }), "TILTSURF"),
        (
            json!({ "shape": "odd_asphere", "asph": [1e-3, 2e-3] }),
            "TILTSURF",
        ),
        (
            json!({ "shape": "tilted", "tilted": { "tan": [0.01, 0.02] } }),
            "EVENASPH",
        ),
        (
            json!({ "shape": "tilted", "tilted": { "tan": [0.01, 0.02] } }),
            "ODDASPHE",
        ),
        (
            json!({ "shape": "tilted", "tilted": { "tan": [0.01, 0.02] } }),
            "IRREGULA",
        ),
    ] {
        let mut rows = rows();
        rows["surfaces"][0] = json!({ "radius": 50, "t": 3, "medium": "N-BK7", "semi": 9 });
        rows["surfaces"][0]
            .as_object_mut()
            .unwrap()
            .extend(row.as_object().unwrap().clone());
        for (name, k) in sources_of(rows) {
            let p = doc(
                k,
                json!([{ "name": "back", "set": { "K": { "reversed": true } } }]),
            );
            let o = ExpandOpts {
                state: Some("back"),
                ..ExpandOpts::default()
            };
            let x = expand(&p, &env(), &o).unwrap();
            let ops = serde_json::from_value::<Vec<lensbench_project::edit_ops::EditOp>>(
                json!([{ "op": "set_surface", "surface": N + 1, "fields": { "type": to } }]),
            )
            .unwrap();
            let mut want = x.system.clone();
            lensbench_project::edit_ops::apply(&mut want, &ops).unwrap();
            let map: Vec<_> = x.map.iter().map(|o| o.face.clone()).collect();
            let turned = turned_ids(&p, Some("back"));
            let ed = Edited {
                system: &want,
                faces: &map,
                before: &x.system,
                turned: &turned,
            };
            let mut r = p.clone();
            let notes = write_back(&mut r, ed, &ops, &|_| Ok(()));
            assert!(notes.is_empty(), "{name} {to}: {notes:?}");
            assert_eq!(
                faces(&r, Some("back")),
                want.surfaces[2..2 + N],
                "{name} {to}"
            );
        }
    }
}

/// 同じ面の種類を 2 回替える上書きで、前の種類が数を持てなければ、中身の数は戻らない。持てれば残る
#[test]
fn numbers_dropped_by_an_earlier_type_do_not_come_back() {
    let tilted = json!({ "semi": 9, "shape": "tilted", "tilted": { "tan": [0.01, 0.02] } });
    let asphere = json!({ "radius": 50, "semi": 9, "asph": [1e-3, 2e-3, 3e-3, 4e-3] });
    let grating = json!({ "action": { "grating": { "lines_per_mm": 100, "order": -1 } } });
    for (row, sets, left) in [
        (
            &tilted,
            [json!({ "shape": "standard" }), json!({ "asph": [] })],
            0,
        ),
        (&tilted, [grating, json!({ "asph": [] })], 0),
        (
            &asphere,
            [json!({ "shape": null }), json!({ "shape": "irregular" })],
            0,
        ),
        (
            &asphere,
            [
                json!({ "shape": "tilted" }),
                json!({ "shape": "irregular" }),
            ],
            2,
        ),
        (
            &tilted,
            [
                json!({ "shape": "irregular" }),
                json!({ "shape": "odd_asphere" }),
            ],
            2,
        ),
    ] {
        let mut rows = rows();
        rows["surfaces"][0] = row.clone();
        rows["surfaces"][0]["t"] = json!(3);
        rows["surfaces"][0]["medium"] = json!("N-BK7");
        for (name, mut k) in sources_of(rows) {
            let why = format!("{name} {row} {sets:?}");
            k["surface_edits"] = sets
                .iter()
                .map(|s| json!({ "surface": 0, "set": s }))
                .collect();
            let p = doc(
                k,
                json!([{ "name": "back", "set": { "K": { "reversed": true } } }]),
            );
            let a = faces(&p, None);
            let some = a[0].asph().iter().filter(|x| **x != 0.0).count();
            assert_eq!(some, left, "{why}");
            same_turned(&a, &faces(&p, Some("back")), &why);
        }
    }
}
