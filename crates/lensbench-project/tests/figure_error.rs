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
