//! 面の誤差（面の鍵 `figure_error`）のファイルの形: 中身・面の上書き・状態・ピックアップ・書き戻し・.zmx。
//! 往復する系は twins、群の反転は group_reversed で見る。

use lensbench_core::figure::FigureError;
use lensbench_core::param::Param;
use lensbench_core::System;
use lensbench_project::{expand, Env, ExpandOpts, Expansion, Project};
use serde_json::{json, Value};
use std::path::PathBuf;

fn env() -> Env<'static> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        step_files: None,
        base: root.join("tests/refs"),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    }
}

fn zern() -> Value {
    json!({"fringe": true, "norm": 8.0, "coef": [0.0, 0.0, 0.0, 0.0, 1e-3, 0.0, 5e-4],
        "extrapolate": true, "dx": 0.0, "dy": 0.0})
}

fn grid() -> Value {
    let z: Vec<_> = (0..25)
        .map(|k| json!([1e-3 * (k as f64).sin(), 0.0, 0.0, 0.0]))
        .collect();
    json!({"file": "m.dat", "data": {"nx": 5, "ny": 5, "dx": 4.0, "dy": 4.0, "xdec": 0.0, "ydec": 0.0, "z": z,
        "nodata": vec![false; 25], "linear": true}})
}

/// 鏡の後の玉 L1 の面 0 に error（null なら無し）を書き、上書き edits と states を付けたプロジェクト
fn doc(error: &Value, edits: Value, states: Value) -> Value {
    let mut face = json!({"radius": 50, "t": 4, "medium": "N-BK7", "semi": 8});
    if !error.is_null() {
        face["figure_error"] = error.clone();
    }
    json!({ "format": "lensbench-project", "format_version": 2,
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 5}, "states": states,
        "blocks": [{"type": "stop", "semi": 2.5}, {"type": "air", "t": 20},
          {"type": "mirror", "id": "M1", "surface": {"radius": -100}}, {"type": "air", "t": 9},
          {"type": "lens", "id": "L1", "surface_edits": edits,
            "source": {"surfaces": [face, {"radius": -50, "semi": 8}]}},
          {"type": "air", "t": 30}] })
}

fn load(v: &Value, state: Option<&str>) -> lensbench_core::Result<Expansion> {
    let p = Project::from_json(&v.to_string())?;
    assert_eq!(Project::from_json(&p.to_json()).unwrap().blocks, p.blocks);
    let o = ExpandOpts {
        state,
        ..Default::default()
    };
    expand(&p, &env(), &o).map_err(lensbench_core::Error::from)
}

fn error_of(s: &System) -> Option<&FigureError> {
    let d = s.surfaces.iter().find(|d| d.mat == "N-BK7").unwrap();
    d.figure_error.as_deref()
}

fn own(error: &Value, edits: Value) -> lensbench_core::Result<Option<FigureError>> {
    load(&doc(error, edits, json!([])), None).map(|x| error_of(&x.system).cloned())
}

fn edit(e: Value) -> Value {
    json!([{"surface": 0, "set": {"figure_error": e}}])
}

/// 中身に書いた誤差が往復して同じ系になる（書き出した系のファイルも）。鏡の後では矢高の符号が逆で、大きさ・角度は同じ。
/// 上書きで書いても同じ
#[test]
fn errors_round_trip_in_the_files() {
    for e in [
        json!({"zernike": zern()}),
        json!({"zernike": zern(), "scale": -2.0, "angle": 30.0, "on": false}),
        json!({"added": zern()}),
        json!({"zernike": zern(), "added": zern(), "scale": 3.0}),
        json!({"grid": grid(), "size": {"value": 0.5, "measure": "pv"}}),
        json!({"zernike": zern(), "grid": grid(),
            "size": {"value": 0.25, "measure": "rms", "unit": "fringe", "wavelength": 0.6328, "radius": 6.0}}),
    ] {
        let s = load(&doc(&e, json!([]), json!([])), None).unwrap().system;
        let got = error_of(&s).unwrap();
        let direct: FigureError = serde_json::from_value(e.clone()).unwrap();
        for (x, y) in [(1.0, 2.0), (-3.0, 0.5)] {
            let (a, b) = (got.eval(x, y), direct.eval(x, y));
            assert!(a.0 != 0.0 && a.0 == -b.0 && a.1 == -b.1 && a.2 == -b.2);
        }
        assert_eq!((got.angle(), got.on()), (direct.angle(), direct.on()));
        assert_eq!(got.size(), direct.size());
        let t = lensbench_project::sysfile::to_string(&s).unwrap();
        let r = lensbench_project::sysfile::from_str(&t).unwrap().0;
        assert_eq!(r.surfaces, s.surfaces);
        assert_eq!(own(&Value::Null, edit(e)).unwrap().as_ref(), Some(got));
    }
}

/// 上書きは書いた項目だけを変える。大きさと倍率は書いたほうが勝ち、`null` は外す
#[test]
fn edits_change_only_what_they_name() {
    let base = json!({"zernike": zern(), "angle": 30.0,
        "size": {"value": 0.5, "measure": "rms", "unit": "wave", "wavelength": 0.6328}});
    let with = |path: &str, v: Value| {
        let mut b = base.clone();
        *b.pointer_mut(path).unwrap() = v;
        own(&b, json!([])).unwrap()
    };
    let get = |e: Value| own(&base, edit(e)).unwrap();
    assert_eq!(get(json!({"angle": 45.0})), with("/angle", json!(45.0)));
    assert_eq!(
        get(json!({"size": {"value": 2.0}})),
        with("/size/value", json!(2.0))
    );
    let mut coef = zern();
    coef["coef"] = json!([0.0, 0.0, 0.0, 2e-3]);
    assert_eq!(
        get(json!({"zernike": {"coef": coef["coef"]}})),
        with("/zernike", coef)
    );
    let scaled = json!({"zernike": zern(), "angle": 30.0, "scale": 3.0});
    assert_eq!(get(json!({"scale": 3.0})), own(&scaled, json!([])).unwrap());
    assert_eq!(
        own(&scaled, edit(json!({"size": base["size"]}))).unwrap(),
        own(&base, json!([])).unwrap()
    );
    assert_eq!(get(Value::Null), None);
    let swapped = json!({"grid": grid(), "angle": 30.0, "scale": 1.0});
    assert_eq!(
        get(json!({"zernike": null, "grid": grid(), "size": null})),
        own(&swapped, json!([])).unwrap()
    );
    // 同じ面の 2 つの上書きは順に当たる
    let two = json!([
        {"surface": 0, "set": {"figure_error": {"zernike": zern()}}},
        {"surface": 0, "set": {"figure_error": {"scale": 2.0, "on": false}}}]);
    let whole = json!({"zernike": zern(), "scale": 2.0, "on": false});
    assert_eq!(
        own(&Value::Null, two).unwrap(),
        own(&whole, json!([])).unwrap()
    );
    for (bad, word) in [
        (json!({"sise": {"value": 1.0}}), "sise"),
        (json!({"size": {"rms": 1.0}}), "rms"),
        (json!({"size": {"value": -1.0}}), "0 or more"),
        (json!({"zernike": {"norm": 0.0}}), "normalization radius"),
        (json!({"scale": 2.0, "size": {"value": 1.0}}), "not both"),
        (json!([1.0]), "figure_error"),
    ] {
        let e = own(&base, edit(bad.clone())).unwrap_err().to_string();
        assert!(e.contains(word), "{bad}: {e}");
    }
    // 誤差の無い面に大きさだけは書けない
    let e = own(&Value::Null, edit(json!({"size": {"value": 1.0}})));
    assert!(e.is_err());
    let e = own(&json!({"zernike": zern(), "size": {"value": 1}}), json!([]));
    assert!(e.is_err(), "measure が無い");
}

/// 形で光を曲げない面には書けない
#[test]
fn ideal_surfaces_refuse_an_error() {
    let mut v = doc(&json!({"zernike": zern()}), json!([]), json!([]));
    let face = &mut v["blocks"][4]["source"]["surfaces"][0];
    face.as_object_mut().unwrap().remove("radius");
    face["action"] = json!({"paraxial": {"f": 50}});
    let e = load(&v, None).unwrap_err().to_string();
    assert!(e.contains("figure error"), "{e}");
}

/// 状態で誤差を切り替える・大きさをピックアップで変える。元の値は残る
#[test]
fn states_switch_and_resize_an_error() {
    let base = json!({"zernike": zern(), "angle": 10.0, "size": {"value": 0.5, "measure": "pv"}});
    let at = |field: &str| json!({"block": "L1", "surface": 0, "field": field});
    let states = json!([
        {"name": "off", "set": {"L1": {"surface_edits": edit(json!({"on": false}))}}},
        {"name": "big", "set": {"L1": {"surface_edits": edit(json!({"size": {"value": 2.0}}))}}},
        {"name": "pick", "picks": [
            {"to": at("figure_error_size"), "scale": 3.0},
            {"to": at("figure_error_angle"), "offset": 5.0}]}]);
    let v = doc(&base, json!([]), states);
    let get = |n: &str| {
        error_of(&load(&v, Some(n)).unwrap().system)
            .unwrap()
            .clone()
    };
    let off = get("off");
    assert!(!off.on() && off.size().unwrap().value == 0.5);
    assert_eq!(get("big").size().unwrap().value, 2.0);
    let p = get("pick");
    assert!((p.size().unwrap().value - 1.5).abs() < 1e-15 && p.angle() == 15.0);

    let f = std::env::temp_dir().join(format!("lb-figure-{}.json", std::process::id()));
    std::fs::write(&f, v.to_string()).unwrap();
    let src = lensbench_project::open::Source::read(&f).unwrap();
    std::fs::remove_file(&f).unwrap();
    let spec = lensbench_project::open::OpenSpec {
        cfg: 1,
        ..Default::default()
    };
    let d = |a: &str, b: &str| src.state_diff(&spec, &[a.into(), b.into()]).unwrap();
    // 誤差の値は、動きでは変えられない量
    assert_eq!(
        d("big", "pick").stuck,
        ["L1:0.figure_error_angle", "L1:0.figure_error_size"]
    );
    assert_eq!(
        d("off", "big").stuck,
        ["L1:0.figure_error_on", "L1:0.figure_error_size"]
    );
}

/// 最適化などで変えた大きさ・倍率・角度が、ブロックの面の上書きに書き戻る（変えた値だけ）
#[test]
fn parameters_are_written_back() {
    use lensbench_project::writeback::{write_back, Edited};
    let sized = json!({"zernike": zern(), "size": {"value": 0.5, "measure": "pv"}});
    let scaled = json!({"zernike": zern(), "scale": 2.0});
    for (error, name, v, set) in [
        (&sized, "errsize", 0.8, json!({"size": {"value": 0.8}})),
        (&sized, "errangle", 12.0, json!({"angle": 12.0})),
        (&scaled, "errscale", -1.5, json!({"scale": -1.5})),
    ] {
        let mut p = Project::from_json(&doc(error, json!([]), json!([])).to_string()).unwrap();
        let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
        let j = (x.system.surfaces.iter())
            .position(|d| d.figure_error.is_some())
            .unwrap();
        let param = format!("{j}.{name}");
        let ops = serde_json::from_value::<Vec<_>>(
            json!([{"op": "set_param", "param": param, "value": v}]),
        )
        .unwrap();
        let faces: Vec<_> = x.map.iter().map(|o| o.face.clone()).collect();
        let ed = Edited {
            system: &x.system,
            faces: &faces,
            before: &x.system,
            turned: &Default::default(),
        };
        let notes = write_back(&mut p, ed, &ops, &|_| Ok(()));
        assert!(notes.is_empty(), "{name}: {notes:?}");
        let v2 = serde_json::to_value(&p).unwrap();
        assert_eq!(v2["blocks"][4]["surface_edits"], edit(set));
        let y = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
        let q: Param = x.system.param(&param).unwrap();
        assert_eq!(
            y.surfaces,
            x.system.with_params(&[(q, v)]).unwrap().surfaces
        );
    }
    // もう一方の値はパラメータにできない
    let x = load(&doc(&sized, json!([]), json!([])), None)
        .unwrap()
        .system;
    let j = (x.surfaces.iter())
        .position(|d| d.figure_error.is_some())
        .unwrap();
    let e = x.param(&format!("{j}.errscale"));
    let e = e.and_then(|p| x.check_param(p)).unwrap_err().to_string();
    assert!(e.contains("errsize"), "{e}");
}

/// .zmx には、次の面に矢高を足す面として書く（注意は出ない）。読み直すと同じ面の誤差になり、切ってある誤差は切ったまま
#[test]
fn zmx_files_keep_the_error() {
    for on in [true, false] {
        let e = json!({"zernike": zern(), "on": on});
        let s = load(&doc(&e, json!([]), json!([])), None).unwrap().system;
        let n = lensbench_formats::zmx_write::write_notes(&s);
        assert!(!n.iter().any(|n| n.contains("figure error")), "{n:?}");
        let txt = lensbench_formats::zmx_write::write(&s).unwrap();
        let p = std::path::Path::new("t.zmx");
        let r = lensbench_formats::zmx::load_text_with(&txt, p, &Default::default()).unwrap();
        let of = |s: &System| -> Vec<bool> {
            let e = s.surfaces.iter().filter_map(|d| d.figure_error.as_ref());
            e.map(|e| e.on()).collect()
        };
        assert_eq!(of(&s), [on]);
        assert_eq!(of(&r), [on]);
        let at = |s: &System| {
            s.surfaces
                .iter()
                .find(|d| d.figure_error.is_some())
                .unwrap()
                .shape()
                .sag(3.0, 1.5)
        };
        assert!((at(&s).0 - at(&r).0).abs() < 1e-15);
    }
}

/// 軸外の鏡の置き方は設計の形で決まる（誤差の勾配で、切り出しの中心の向きと後の光軸が動かない）
#[test]
fn an_off_axis_mirror_stays_in_place() {
    let sys = |error: Value| {
        let mut m = json!({"radius": -100, "conic": -1, "semi": 12.7});
        if !error.is_null() {
            m["figure_error"] = error;
        }
        let v = json!({ "format": "lensbench-project", "format_version": 2,
            "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 10},
            "blocks": [{"type": "stop"}, {"type": "air", "t": 20},
              {"type": "mirror", "off_axis": [0, 30], "surface": m}, {"type": "air", "t": 50}] });
        load(&v, None).unwrap().system
    };
    let tilt = json!({"zernike": {"fringe": true, "norm": 40.0, "coef": [0.0, 0.0, 0.05], "extrapolate": true}});
    let (a, b) = (sys(Value::Null), sys(tilt));
    assert!(b.surfaces.iter().any(|d| d.figure_error.is_some()));
    let at = |s: &System| -> Vec<_> {
        let f = s.frames();
        f.surf.iter().flatten().map(|f| (f.o, f.r)).collect()
    };
    assert_eq!(at(&a), at(&b));
}

/// 面のデータで省いた大きさの単位は µm（前の誤差の単位と波長を引き継がない）。持たない値は書き戻さない
#[test]
fn data_without_a_unit_and_values_it_lacks() {
    use lensbench_project::writeback::{write_back, Edited};
    let base = json!({"zernike": zern(),
        "size": {"value": 0.5, "measure": "rms", "unit": "wave", "wavelength": 0.6328}});
    let run = |op: Value| {
        let mut p = Project::from_json(&doc(&base, json!([]), json!([])).to_string()).unwrap();
        let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
        let j = (x.system.surfaces.iter())
            .position(|d| d.figure_error.is_some())
            .unwrap();
        let mut op = op;
        op["surface"] = json!(j);
        let ops = serde_json::from_value::<Vec<_>>(json!([op])).unwrap();
        let faces: Vec<_> = x.map.iter().map(|o| o.face.clone()).collect();
        let ed = Edited {
            system: &x.system,
            faces: &faces,
            before: &x.system,
            turned: &Default::default(),
        };
        let check = |p: &Project| {
            expand(p, &env(), &ExpandOpts::default())
                .map(|_| ())
                .map_err(|e| e.to_string())
        };
        let notes = write_back(&mut p, ed, &ops, &check);
        let y = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
        (notes, error_of(&y).cloned())
    };
    let new = json!({"zernike": zern(), "size": {"value": 0.1, "measure": "rms"}});
    let (notes, e) = run(json!({"op": "set_surface_data", "data": {"figure_error": new.clone()}}));
    assert!(notes.is_empty(), "{notes:?}");
    // 面のデータは系の向き（ミラーの後なので、ブロックの向きとは符号が逆）
    let mut want = own(&new, json!([])).unwrap().unwrap();
    want.negate();
    assert_eq!(e, Some(want));
    // そのまま足す項は大きさと別に書ける（並びは系の向き）
    let added =
        json!({"zernike": zern(), "size": {"value": 0.1, "measure": "rms"}, "added": zern()});
    let ops = [
        json!({"op": "set_surface_data", "data": {"figure_error": added}}),
        json!({"op": "set_surface", "fields": {"err_added": [0.0, 0.0, 2e-3]}}),
    ];
    let (notes, e) = run(ops[0].clone());
    assert!(notes.is_empty() && e.unwrap().added_term(5) == 1e-3);
    let (notes, e) = run(ops[1].clone());
    assert!(
        notes.iter().any(|n| n.contains("no added terms")),
        "{notes:?}"
    );
    assert_eq!(e, own(&base, json!([])).unwrap());
    let (notes, e) = run(json!({"op": "set_surface", "fields": {"err_scale": 2.0}}));
    assert!(notes.iter().any(|n| n.contains("not a scale")), "{notes:?}");
    assert_eq!(e, own(&base, json!([])).unwrap());
}

/// 格子の点は、数の並びで書いても詰めた文字列で書いても同じ系になり、書き出すのは詰めた文字列（文書の編集は JSON の値を何度も
/// 写すので、点ごとの値にしない）。値の無い点の印は、あるときだけ書く
#[test]
fn grid_points_are_packed_in_the_document() {
    for marks in [vec![], vec![3, 8, 24]] {
        let mut g = grid();
        for k in &marks {
            g["data"]["nodata"][*k] = json!(true);
        }
        let v = doc(&json!({ "grid": g }), json!([]), json!([]));
        let p = Project::from_json(&v.to_string()).unwrap();
        let out = serde_json::to_value(&p).unwrap();
        let d = &out["blocks"][4]["source"]["surfaces"][0]["figure_error"]["grid"]["data"];
        // 25 点 × 32 バイト、印は 25 ビットで 4 バイト
        assert_eq!(d["z"].as_str().unwrap().len(), 1068, "{d}");
        let bits = (!marks.is_empty()).then(|| json!("CAEAAQ=="));
        assert_eq!(d.get("nodata"), bits.as_ref());
        let q: Project = serde_json::from_value(out.clone()).unwrap();
        assert_eq!(q.blocks, p.blocks);
        let s = load(&v, None).unwrap().system;
        let got = error_of(&s).unwrap().grid().unwrap();
        // 鏡の後なので符号が逆
        let at = |k: usize| -(1e-3 * (k as f64).sin());
        assert!((0..25).all(|k| got.z[k][0].to_bits() == at(k).to_bits()));
        assert!((0..25).all(|k| got.nodata[k] == marks.contains(&k)));
    }
}

/// 点の数に合わない・読めない文字列は誤り
#[test]
fn broken_grid_points_are_refused() {
    let p =
        serde_json::from_value::<Project>(doc(&json!({ "grid": grid() }), json!([]), json!([])));
    let good = serde_json::to_value(p.unwrap()).unwrap();
    let at = "/blocks/4/source/surfaces/0/figure_error/grid/data";
    let z = good.pointer(at).unwrap()["z"].as_str().unwrap().to_string();
    for (k, x) in [
        // 24 点
        ("z", json!(z[..1024])),
        ("z", json!(z[..1064])),
        ("z", json!(format!("{}?", &z[..1067]))),
        ("z", json!(3)),
        // 3 バイトの印、25 番より後の印
        ("nodata", json!("CAEA")),
        ("nodata", json!("CAEAgA==")),
        ("nodata", json!([true])),
    ] {
        let mut v = good.clone();
        v.pointer_mut(at).unwrap()[k] = x.clone();
        assert!(serde_json::from_value::<Project>(v).is_err(), "{k} {x}");
    }
}

/// 格子の誤差は、面の行・上書き・状態の上書きのどこに、数の並びと詰めた文字列のどちらで書いても、鏡の前でも後でも同じ系に
/// なる。上書きは、どちらで書いても同じ文書になる
#[test]
fn grids_in_edits_follow_the_light() {
    let rows = json!({ "grid": grid() });
    let e: FigureError = serde_json::from_value(rows.clone()).unwrap();
    let packed = serde_json::to_value(&e).unwrap();
    assert!(packed["grid"]["data"]["z"].is_string());
    for mirror in [false, true] {
        let want = 1e-3 * 1f64.sin() * if mirror { -1.0 } else { 1.0 };
        let get = |error: &Value, edits: Value, state: Option<&Value>| {
            let set = |e: &Value| json!([{"name": "s", "set": {"L1": {"surface_edits": edit(e.clone())}}}]);
            let mut v = doc(error, edits, state.map_or(json!([]), set));
            if !mirror {
                v["blocks"][2] = json!({"type": "surfaces", "id": "M1", "surfaces": [{"semi": 8}]});
            }
            let s = load(&v, state.map(|_| "s")).unwrap().system;
            let doc = Project::from_json(&v.to_string()).unwrap();
            (error_of(&s).unwrap().grid().unwrap().z[1][0], doc)
        };
        let null = Value::Null;
        for e in [&rows, &packed] {
            assert_eq!(get(e, json!([]), None).0, want);
            assert_eq!(get(&null, edit(e.clone()), None).0, want);
            assert_eq!(get(&null, json!([]), Some(e)).0, want);
        }
        let docs = |e: &Value| {
            let base = get(&null, edit(e.clone()), None).1;
            (base, get(&null, json!([]), Some(e)).1)
        };
        assert!(docs(&rows) == docs(&packed));
    }
}

/// 鏡の後の面に書き戻した格子の誤差は、上書きには光が進む向きの符号で入る
#[test]
fn written_back_grids_keep_the_sign_of_the_light() {
    use lensbench_project::writeback::{write_back, Edited};
    let e: FigureError = serde_json::from_value(json!({ "grid": grid() })).unwrap();
    for new in [json!({ "grid": grid() }), serde_json::to_value(&e).unwrap()] {
        let edits = edit(json!({"zernike": zern()}));
        let mut p = Project::from_json(&doc(&Value::Null, edits, json!([])).to_string()).unwrap();
        let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
        let j = (x.system.surfaces.iter()).position(|d| d.mat == "N-BK7");
        let op = json!([{"op": "set_surface_data", "surface": j, "data": {"figure_error": new}}]);
        let ops = serde_json::from_value::<Vec<_>>(op).unwrap();
        let faces: Vec<_> = x.map.iter().map(|o| o.face.clone()).collect();
        let ed = Edited {
            system: &x.system,
            faces: &faces,
            before: &x.system,
            turned: &std::collections::BTreeSet::new(),
        };
        write_back(&mut p, ed, &ops, &|_| Ok(()));
        let v = serde_json::to_value(&p).unwrap();
        let edits = v["blocks"][4]["surface_edits"].as_array().unwrap();
        let d = (edits.iter().rev())
            .find_map(|e| e["set"]["figure_error"].pointer("/grid/data"))
            .unwrap();
        let g: lensbench_core::freeform::GridSag = serde_json::from_value(d.clone()).unwrap();
        // 系での値は new、上書きはその逆の符号
        assert_eq!(g.z[1][0], -1e-3 * 1f64.sin());
    }
}

/// 格子の誤差の上書きは、鏡の後でも、状態が玉を反転しても、同じ面に付く。数の並びと詰めた文字列のどちらで書いても同じで、反転した
/// 状態の系は基本の系の玉を y 軸のまわりに 180° 回したもの（値の無い点も面と一緒に動く）
#[test]
fn grids_in_edits_turn_with_the_face() {
    let mut g = grid();
    g["data"]["nodata"][3] = json!(true);
    let rows = json!({ "grid": g });
    let e: FigureError = serde_json::from_value(rows.clone()).unwrap();
    let packed = serde_json::to_value(&e).unwrap();
    assert!(packed["grid"]["data"]["nodata"].is_string());
    let back = json!([{"name": "b", "set": {"L1": {"reversed": true}}}]);
    for mirror in [false, true] {
        for e in [&rows, &packed] {
            // 玉の j 番目の面の誤差の格子
            let get = |error: &Value, edits: Value, state: Option<&str>, j: usize| {
                let mut v = doc(error, edits, back.clone());
                if !mirror {
                    v["blocks"][2] =
                        json!({"type": "surfaces", "id": "M1", "surfaces": [{"semi": 8}]});
                }
                let s = load(&v, state).unwrap().system;
                let first = (s.surfaces.iter()).position(|d| d.mat == "N-BK7").unwrap();
                let at = |j: usize| s.surfaces[first + j].figure_error.clone();
                assert!(at(1 - j).is_none(), "{mirror} {state:?}");
                at(j).unwrap().grid().unwrap().clone()
            };
            let null = Value::Null;
            let base = get(&null, edit(e.clone()), None, 0);
            let turned = get(&null, edit(e.clone()), Some("b"), 1);
            // 面の行に書いた誤差と同じ
            assert_eq!(base, get(e, json!([]), None, 0), "{mirror}");
            assert_eq!(turned, get(e, json!([]), Some("b"), 1), "{mirror}");
            let sign = if mirror { -1.0 } else { 1.0 };
            for k in 0..25 {
                let m = k / 5 * 5 + 4 - k % 5;
                assert_eq!(base.z[k][0], sign * 1e-3 * (k as f64).sin(), "{mirror} {k}");
                assert_eq!(turned.z[m][0], 0.0 - base.z[k][0], "{mirror} {k}");
                assert_eq!((base.nodata[k], turned.nodata[m]), (k == 3, k == 3));
            }
        }
    }
}
