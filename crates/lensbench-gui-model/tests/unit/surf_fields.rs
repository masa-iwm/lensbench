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
        ("Z5".to_string(), "n = 2, m = 2 cos".to_string())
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
