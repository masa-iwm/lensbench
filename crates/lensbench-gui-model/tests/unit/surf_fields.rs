//! 右の設定の面の詳細（面の表に無い項目）の欄と値の試験

use lensbench_gui_model::lens_data::{Act, TYPE_NAMES};
use lensbench_gui_model::surf_fields::*;
use serde_json::{json, Map, Value};

fn keys(d: &Value) -> Vec<&'static str> {
    text_fields(d).iter().map(|f| f.key).collect()
}

fn field(d: &Value, key: &str) -> TextField {
    text_fields(d).into_iter().find(|f| f.key == key).unwrap()
}

/// 表の面タイプの候補は、どれも面のデータの typ から出る（知らない typ だけが STANDARD になる）
#[test]
fn every_table_type_has_a_surface_type() {
    assert_eq!(zmx_type("ZernikeStd"), "SZERNSAG");
    assert_eq!(zmx_type("Jones"), "JONESMAT");
    let typs = [
        "Standard",
        "EvenAsph",
        "CoordBrk",
        "Jones",
        "Paraxial",
        "Toroidal",
        "ZernikeStd",
        "ZernikeFringe",
        "GridSag",
        "Fresnel",
        "CylFresnel",
        "Binary2",
        "Binary1",
        "Grating",
        "OddAsph",
        "TiltSurf",
        "Irregular",
        "BiconicXy",
        "Gradium",
        "Gradient9",
        "Gradient5",
        "User",
    ];
    let names = typs.map(zmx_type);
    for (t, _) in TYPE_NAMES {
        assert!(names.contains(t), "{t}");
    }
}

/// 出す字の欄: 非球面は表のパラメータの列に出ない面タイプか係数のある面、形のデータはその面タイプか値のある面
#[test]
fn text_fields_follow_the_surface_type() {
    assert_eq!(keys(&json!({"typ": "Standard"})), ["density"]);
    assert_eq!(
        keys(&json!({"typ": "Standard", "asph": [1e-6]})),
        ["asph", "density"]
    );
    // 偶数次の係数は表の列で変える
    assert_eq!(
        keys(&json!({"typ": "EvenAsph", "asph": [1e-6]})),
        ["density"]
    );
    // 表の列（8 個）より項が多ければ、全部の項をここにも出す
    for (typ, name) in [
        ("EvenAsph", "Asphere r², r⁴, …"),
        ("OddAsph", "Asphere r, r², …"),
    ] {
        let d = json!({"typ": typ, "asph": [1e-6, 0, 0, 0, 0, 0, 0, 0, 2.5e-23]});
        assert_eq!(keys(&d), ["asph", "density"]);
        let f = field(&d, "asph");
        assert_eq!(f.name, name);
        // 小さい係数も字にして戻すと同じ値
        let v = json!([1e-6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.5e-23]);
        assert_eq!(f.read(&f.text(&v)).unwrap(), v);
    }
    // Zernike の項は数の欄（[`zern`]）で
    assert_eq!(keys(&json!({"typ": "ZernikeStd"})), ["density"]);
    assert_eq!(keys(&json!({"typ": "Gradient5"})), ["density", "grin"]);
    assert_eq!(
        keys(&json!({"typ": "Standard", "bin2": {"order": 1}})),
        ["density", "bin2"]
    );
}

/// 字の欄の読み書きと、書く操作
#[test]
fn text_fields_read_and_write() {
    let d = json!({"typ": "User"});
    let asph = field(&d, "asph");
    assert_eq!(asph.read("1, 2.5 -3").unwrap(), json!([1.0, 2.5, -3.0]));
    assert!(asph.read("1, x").is_err() && asph.read("inf").is_err());
    assert_eq!(asph.text(&json!([0.0, 1e-6])), "0, 0.000001");
    assert_eq!(
        asph.act(3, json!([1.0])),
        Act::Fields {
            j: 3,
            fields: Map::from_iter([("asph".to_string(), json!([1.0]))])
        }
    );
    let density = field(&d, "density");
    let v = density.read("0 0.1; 5 2").unwrap();
    assert_eq!(v, json!([[0.0, 0.1], [5.0, 2.0]]));
    assert_eq!(density.text(&v), "0 0.1; 5 2");
    assert!(density.read("1 2 3").is_err());
    assert_eq!(density.read(" ").unwrap(), Value::Null);
    assert_eq!(density.text(&Value::Null), "");
    let user = field(&d, "user");
    let v = user.read(r#"{"norm": 10.0}"#).unwrap();
    assert_eq!(user.text(&v), r#"{"norm":10.0}"#);
    assert!(user.read("{").is_err());
    assert_eq!(
        user.act(3, Value::Null),
        Act::Data {
            j: 3,
            data: Map::from_iter([("user".to_string(), Value::Null)])
        }
    );
}

/// 開口の値は core の形で読める。種類を替えると大きさを引き継ぎ、無い欄は既定
#[test]
fn aperture_values_read_back() {
    use lensbench_core::surface::Aperture;
    for (k, _, keys) in AP_KINDS {
        let v = ap_value(k, &Map::new(), 2.0);
        let _: Aperture = serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{k}: {e}"));
        let (kind, vals) = ap_parts(&v);
        assert_eq!((kind, vals.len()), (*k, keys.len()));
    }
    let v = ap_value("Circular", &Map::new(), 5.0);
    let a: Aperture = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(
        a,
        Aperture::Circular {
            min: 0.0,
            max: 5.0,
            dx: 0.0,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        }
    );
    // 円の最大半径は半幅に。大きさの無い種類からは面の半直径、それも無ければ 1
    let d = json!({"semi": 9.0, "ap": v});
    let r = json!({"Rect": {"hx": 5.0, "hy": 5.0, "dx": 0.0, "dy": 0.0}});
    assert_eq!(ap_changed(&d, "Rect"), r);
    assert_eq!(ap_with(&r, "hy", 3.0)["Rect"]["hy"], 3.0);
    assert_eq!(ap_with(&r, "hy", 3.0)["Rect"]["hx"], 5.0);
    let s = ap_changed(&json!({"semi": 10.0, "ap": "None"}), "Spider");
    assert_eq!(
        serde_json::from_value::<Aperture>(s.clone()).unwrap(),
        Aperture::Spider {
            width: 1.0,
            arms: 4,
            dx: 0.0,
            dy: 0.0
        }
    );
    assert_eq!(ap_with(&s, "arms", 2.6)["Spider"]["arms"], 3);
    assert_eq!(
        ap_changed(&json!({"ap": "None"}), "Floating"),
        json!({"Floating": {"semi": 1.0}})
    );
    assert_eq!(ap_changed(&d, "None"), json!("None"));
}

/// 傾き偏心・複屈折材の板の値は core の形で読め、読み直すと同じ
#[test]
fn tilts_and_birefringence_read_back() {
    use lensbench_core::surface as core;
    let t = Tilt {
        d: [1.0, 0.0, 2.0, 0.0, 0.0],
        order: 1,
    };
    let c: core::Tilt = serde_json::from_value(before_value(Some(t))).unwrap();
    assert_eq!((c.d[0], c.d[2], c.order), (1.0, 2.0, 1));
    assert_eq!(before(&json!({"before": t.value()})), Some(t));
    assert_eq!(before(&json!({"before": before_value(None)})), None);
    for (i, a) in After::ALL.into_iter().chain([After::Tilt(t)]).enumerate() {
        let _: core::After = serde_json::from_value(a.value()).unwrap();
        assert_eq!(After::of(&json!({"after": a.value()})), a);
        assert_eq!(a.index(), i.min(2));
    }
    let b = Bire::In {
        mode: 3,
        axis: [1.0, 0.0, 0.0],
    };
    for b in Bire::ALL.into_iter().chain([b]) {
        assert_eq!(Bire::of(&b.value()), b);
    }
}

/// 全部の項目（JSON）は絞りと鏡を出さず、変えた項目だけを返す
#[test]
fn all_fields_return_only_the_changes() {
    let was = all_fields(&json!({"semi": 1.0, "asph": [1.0], "stop": true, "mirror": false}));
    assert_eq!(was, json!({"semi": 1.0, "asph": [1.0]}));
    let m = changed_fields(&was, r#"{"semi": 2.0, "asph": [1.0]}"#).unwrap();
    assert_eq!(Value::Object(m), json!({"semi": 2.0}));
    assert!(changed_fields(&was, "[1]").is_err() && changed_fields(&was, "{").is_err());
}

/// Zernike の項の欄: 項のある面だけ。係数・項の数を変えた並びと、書いた値を面のデータに重ねた形
#[test]
fn zernike_terms_read_and_write() {
    let mut d = json!({"typ": "ZernikeFringe", "zern": {"fringe": true, "norm": 8.0, "extrapolate": true,
        "coef": [0.0, 1e-3], "dx": 0.0, "dy": 0.0}});
    assert!(zern(&json!({"typ": "Standard", "zern": null})).is_none());
    let z = zern(&d).unwrap().clone();
    assert_eq!(zern_coefs(&z), [0.0, 1e-3]);
    assert_eq!(zern_max(&z), 37);
    assert_eq!(
        zern_term(&z, 4),
        ("Z5 Astigmatism".to_string(), "n = 2, m = 2 cos".to_string())
    );
    assert_eq!(zern_with(&z, 3, 2e-3), json!([0.0, 1e-3, 0.0, 2e-3]));
    assert_eq!(zern_resized(&z, 1), json!([0.0]));
    assert_eq!(zern_resized(&z, 99).as_array().unwrap().len(), 37);
    overlay(&mut d, "zern_coef", &json!([5e-4]));
    overlay(&mut d, "zern_norm", &json!(9.0));
    overlay(&mut d, "ap", &json!("None"));
    assert_eq!(d["zern"]["coef"], json!([5e-4]));
    assert_eq!(
        (&d["zern"]["norm"], &d["ap"]),
        (&json!(9.0), &json!("None"))
    );
    assert_eq!(d["zern"]["fringe"], json!(true));
}

/// バイコーニックの値は面のデータの形から読み、書いた値を重ねた形はそのまま面のデータとして読める
#[test]
fn biconic_values_overlay_the_surface_data() {
    let mut d =
        json!({"typ": "BiconicXy", "c": 0.02, "k": -1.0, "semi": 8.0, "x": null, "xy": null});
    let b = biconic(&d).unwrap();
    assert_eq!((b.own, b.rx, b.kx, b.norm), (false, 50.0, -1.0, 8.0));
    assert_eq!(b.coef, [0.0; 14]);
    let put = |d: &mut Value, m: Map<String, Value>| {
        for (k, v) in &m {
            overlay(d, k, v);
        }
    };
    put(&mut d, rx_value(40.0));
    let m = xy_with(&d, 6, 2e-4);
    assert_eq!(m["xy_norm"], json!(8.0));
    put(&mut d, m);
    assert_eq!(d["x"], json!({"c": 0.025, "k": -1.0}));
    assert_eq!(d["xy"], json!({"norm": 8.0, "terms": [[2, 1, 2e-4]]}));
    let b = biconic(&d).unwrap();
    assert_eq!((b.own, b.rx, b.coef[6]), (true, 40.0, 2e-4));
    overlay(&mut d, "bic_free", &json!(false));
    assert!(d["x"].is_null());
    assert_eq!(biconic(&json!({"typ": "Standard"})), None);
}

/// まとめて打つ欄: 項は名前でも次数でも書け、アナモルフィック係数は打った値で読み返せる
#[test]
fn xy_terms_typed_at_once() {
    let mut d = json!({"typ": "BiconicXy", "c": 0.0, "k": 0.0, "semi": 8.0,
        "xy": {"norm": 10.0, "terms": [[1, 0, 1e-3]]}});
    let mut put = |t: XyText, s: &str| {
        let m = t.read(&d, s).unwrap();
        assert_eq!(m.len(), 1, "the radius is there already");
        overlay(&mut d, "xy_coef", &m["xy_coef"]);
        (XyText::ALL.map(|t| t.text(&d)), d["xy"].clone())
    };
    let (text, _) = put(XyText::Terms, "x2 1e-5; 2 1 -3e-6\nxy 0.5;");
    assert_eq!(text, ["x2y0 1e-5; x1y1 0.5; x2y1 -3e-6", ""]);
    let (text, xy) = put(XyText::Anamorphic, "2e-7 0 -3e-13; 0.1, 0, -0.25");
    assert_eq!(text[1], "2e-7 0 -3e-13 0; 0.1 0 -0.25 0");
    // 2e-7 (0.9 x² + 1.1 y²)² の x² y² の係数 × 10⁴
    let a = xy["terms"][1].clone();
    assert_eq!((&a[0], &a[1]), (&json!(2), &json!(2)));
    assert!(
        (a[2].as_f64().unwrap() - 2e-3 * 2.0 * 0.9 * 1.1).abs() < 1e-15,
        "{a}"
    );
    assert_eq!(put(XyText::Anamorphic, " ").0, ["", ""]);
    for bad in ["x 1 2 3", "z2 1", "x2", "x2 a", "x21y0 1"] {
        assert!(XyText::Terms.read(&d, bad).is_err(), "{bad}");
    }
    for bad in ["1 2 3", "1 2 3 4 5; 0", "a; 1"] {
        assert!(XyText::Anamorphic.read(&d, bad).is_err(), "{bad}");
    }
}

/// 回折の値の欄は面のデータの形から読み、書いた値を重ねた形はそのまま面のデータとして読める
#[test]
fn diffraction_values_overlay_the_surface_data() {
    let put = |d: &mut Value, i: usize, x: f64| {
        let f = phase_nums(d)[i].clone();
        for (k, v) in &phase_with(d, &f, x) {
            overlay(d, k, v);
        }
    };
    let mut d = json!({"typ": "Grating", "grating": {"lines_per_mm": 300.0, "order": 1.0}});
    put(&mut d, 0, 600.0);
    put(&mut d, 1, -1.0);
    assert_eq!(d["grating"], json!({"lines_per_mm": 600.0, "order": -1.0}));
    let mut d = json!({"typ": "Binary1",
        "bin1": {"order": 1.0, "poly": {"norm": 8.0, "terms": [[0, 1, 30.0]]}}});
    let n = phase_nums(&d);
    assert_eq!(
        (n.len(), n[3].name.as_str(), n[3].value),
        (16, "Phase x0y1", 30.0)
    );
    put(&mut d, 1, 9.0);
    put(&mut d, 8, 2.0);
    let b: lensbench_core::diffract::Binary1 = serde_json::from_value(d["bin1"].clone()).unwrap();
    assert_eq!(
        (b.poly.norm(), b.poly.get(0, 1), b.poly.get(2, 1)),
        (9.0, 30.0, 2.0)
    );
    assert!(phase_nums(&json!({"typ": "Standard"})).is_empty());
}

/// 面のデータ d に、欄の変更 m を重ねた物
fn figure_put(d: &Value, m: Map<String, Value>) -> Value {
    let mut d = d.clone();
    for (k, v) in &m {
        overlay(&mut d, k, v);
    }
    d
}

/// 面の誤差の欄: 足した誤差は core が読める形で、大きさの決め方・単位・項の順を替えても矢高は変わらない
#[test]
fn figure_error_fields_keep_the_shape() {
    use figure::{Basis, Item};
    use lensbench_core::figure::{FigureError, SizeUnit};
    let sag = |d: &Value| {
        let e: FigureError = serde_json::from_value(d[figure::KEY].clone()).unwrap();
        [[3.0, 1.0], [-2.0, 6.0]].map(|[x, y]| e.eval(x, y).0)
    };
    // 欄の値は 10 桁に丸める
    let same =
        |a: [f64; 2], b: [f64; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9 * b.abs());
    let d = json!({"typ": "EvenAsph", "semi": 10.0, "figure_error": null});
    assert!(figure::takes(&d) && figure::figure(&d).is_none());
    assert!(!figure::takes(&json!({"typ": "CoordBrk"})));
    let d = figure_put(&d, figure::with_terms(&d));
    let f = figure::figure(&d).unwrap();
    assert_eq!((f.on, f.basis, f.value), (true, Basis::Scale, 1.0));
    assert_eq!((f.terms, f.fringe), (Some(16), true));
    assert!(f.flat);
    // 名前で選んだ形は、その項だけの PV λ/4
    for (_, term) in figure::SHAPES {
        let d = figure_put(&d, figure::with_shape(&d, term));
        let g = figure::figure(&d).unwrap();
        assert_eq!(
            (g.basis, g.unit, g.value),
            (Basis::Pv, SizeUnit::Wave, 0.25)
        );
        assert!(!g.flat && sag(&d)[0] != 0.0, "Z{term}");
        let z = zern_coefs(&d["figure_error"]["zernike"]);
        assert_eq!(z.iter().filter(|c| **c != 0.0).count(), 1);
        assert!(z[term - 1] != 0.0);
    }
    // 平らな誤差の大きさは決められない
    assert!(figure::with_basis(&d, Basis::Pv).is_err());

    let c = zern_with(&d["figure_error"]["zernike"], 4, 2e-4);
    let d = figure_put(&d, figure::with_term(&d, "zern_coef", c));
    let d = figure_put(&d, f.with_num(Item::Value, 1.5));
    let at = sag(&d);
    assert!(at[0].abs() > 1e-6, "{at:?}");
    let pv = figure_put(&d, figure::with_basis(&d, Basis::Pv).unwrap());
    let f = figure::figure(&pv).unwrap();
    // Fringe の Z5（ρ² cos 2θ）の PV は係数の 2 倍
    assert!((f.value - 0.6).abs() < 1e-3, "{f:?}");
    assert!(same(sag(&pv), at), "{:?} {at:?}", sag(&pv));
    let fringe = figure_put(&pv, figure::with_unit(&pv, SizeUnit::Fringe).unwrap());
    let f = figure::figure(&fringe).unwrap();
    assert!((f.value - 0.6 / 0.3164).abs() < 1e-2, "{f:?}");
    assert!(same(sag(&fringe), at));
    let order = figure_put(&fringe, figure::with_order(&fringe, false).unwrap());
    assert!(same(sag(&order), at));
    assert!(!figure::figure(&order).unwrap().fringe);
    let back = figure_put(&order, figure::with_basis(&order, Basis::Scale).unwrap());
    assert!(same(sag(&back), at));
    assert!(back["figure_error"].get("size").is_none_or(Value::is_null));

    // 項のほかに何も無ければ、項を外すと誤差ごと消える
    let gone = figure_put(&back, figure::without(&back, "zernike"));
    assert!(gone["figure_error"].is_null());
    let bad = figure::with_basis(
        &figure_put(
            &back,
            figure::figure(&back).unwrap().with_num(Item::Value, -1.0),
        ),
        Basis::Rms,
    );
    assert!(bad.is_err());
}

/// 測ったデータ（.DAT）を読む。項のある誤差には足し、読めないファイルは名前と理由
#[test]
fn measured_data_goes_into_the_figure_error() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/freeform");
    let p = dir.join("lb_grid_nod_cubic.dat");
    let d = json!({"typ": "Standard", "semi": 10.0, "figure_error": null});
    let a = figure_put(&d, figure::read_grid(&d, &p).unwrap());
    let f = figure::figure(&a).unwrap();
    assert!(f.terms.is_none(), "{f:?}");
    let t = f.grid.unwrap();
    assert!(
        t.starts_with("lb_grid_nod_cubic.dat (") && t.contains("points"),
        "{t}"
    );
    let b = figure_put(&d, figure::with_terms(&d));
    let b = figure_put(&b, figure::read_grid(&b, &p).unwrap());
    let f = figure::figure(&b).unwrap();
    assert!(f.terms.is_some() && f.grid.is_some());
    let b = figure_put(&b, figure::without(&b, "grid"));
    assert!(figure::figure(&b).is_some_and(|f| f.grid.is_none()));
    let e = figure::read_grid(&d, &dir.join("no such.dat")).unwrap_err();
    assert!(e.starts_with("no such.dat: "), "{e}");
}

/// 続けて来た誤差の変更は、後の変更が前の項目を全部書き直すときだけ前を捨てる（別の項目の変更は両方残る）
#[test]
fn only_the_same_part_of_a_figure_error_replaces() {
    let act = |v: Value| Act::Data {
        j: 1,
        data: Map::from_iter([(figure::KEY.to_string(), v)]),
    };
    let angle = act(json!({"angle": 1.0}));
    assert!(angle.replaced_by(&act(json!({"angle": 2.0}))));
    assert!(angle.replaced_by(&act(Value::Null)));
    assert!(!angle.replaced_by(&act(json!({"on": false}))));
    let size = act(json!({"size": {"value": 1.0}}));
    assert!(!size.replaced_by(&act(json!({"size": {"radius": 3.0}}))));
    assert!(!act(Value::Null).replaced_by(&angle));
}

/// 選んだ何行かに広げる誤差の変更は、その値のある面だけに当てる（足すのは、誤差を足せる種類の面全部）
#[test]
fn figure_errors_spread_to_the_faces_that_take_them() {
    use lensbench_gui_model::lens_data::{fan_out, FigureNums, Row};
    let row = |typ: &str, err: Option<FigureNums>| Row {
        typ: typ.into(),
        err,
        ..Row::default()
    };
    let nums = |size: Option<f64>| FigureNums {
        on: true,
        size,
        scale: size.is_none().then_some(1.0),
        angle: 0.0,
    };
    let rows = [
        row("STANDARD", Some(nums(Some(1.0)))),
        row("STANDARD", Some(nums(None))),
        row("EVENASPH", None),
        row("COORDBRK", None),
    ];
    let at = |data: Map<String, Value>| {
        let out = fan_out(
            vec![Act::Data { j: 0, data }],
            0,
            &[0, 1, 2, 3],
            &|_, _| None,
            &rows,
        );
        let v = match out.into_iter().next() {
            Some(Act::Batch(v)) => v,
            a => a.into_iter().collect(),
        };
        v.iter()
            .map(|a| match a {
                Act::Data { j, .. } => *j,
                a => panic!("{a:?}"),
            })
            .collect::<Vec<_>>()
    };
    let d = json!({"typ": "Standard", "semi": 5.0, "figure_error": null});
    assert_eq!(at(figure::with_terms(&d)), [0, 1, 2]);
    assert_eq!(at(figure::with_on(false)), [0, 1]);
    assert_eq!(at(figure::removed()), [0, 1]);
    let size = json!({"size": {"value": 2.0}});
    assert_eq!(at(Map::from_iter([(figure::KEY.into(), size)])), [0]);
}

/// 大きさの決め方・単位の変更は、ほかの面には数を書かずに広げる（数は面ごとに違う）。数だけの変更はそのまま
#[test]
fn recasting_spreads_without_the_number_of_this_face() {
    use figure::{Basis, SizeUnit};
    let d = json!({ "figure_error": {
        "zernike": {"fringe": true, "norm": 5.0, "coef": [0.0, 0.0, 0.0, 1e-3], "extrapolate": true, "dx": 0.0, "dy": 0.0},
        "size": {"measure": "pv", "value": 1.0, "unit": "um", "radius": 4.0},
    }});
    let other = |m: Map<String, Value>| figure::for_others(&m)[figure::KEY].clone();
    let unit = figure::with_unit(&d, SizeUnit::Wave).unwrap();
    assert!(unit[figure::KEY]["size"]["value"].is_number());
    assert_eq!(
        other(unit),
        json!({"size": {"unit": "wave", "wavelength": 0.6328}})
    );
    let rms = other(figure::with_basis(&d, Basis::Rms).unwrap());
    assert_eq!(
        rms,
        json!({"size": {"measure": "rms", "unit": "um", "wavelength": null}})
    );
    let scale = other(figure::with_basis(&d, Basis::Scale).unwrap());
    assert_eq!(scale, json!({"size": null}));
    for v in [json!({"size": {"value": 2.0}}), json!({"scale": 2.0})] {
        assert_eq!(other(Map::from_iter([(figure::KEY.into(), v.clone())])), v);
    }
}
