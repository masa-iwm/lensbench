//! いつも出す系の数

use lensbench_gui_model::key_numbers::{defocus, field_rms, status, watch, SpotNow};
use serde_json::{json, Value};

/// 出る光が平行なら、焦点距離は ∞ と書き、意味の無い F 値・NA・像高は出さない。そうでなければ値と単位、無い値は「—」
#[test]
fn a_collimated_output_has_no_focal_length() {
    let info = |f: f64| {
        json!({"effl": f, "epd": 25.0, "wfno": f / 25.0, "image_na": 12.5 / f.abs(),
            "total_track": 210.0, "paraxial_image_height": 3951.4})
    };
    let v = status(&info(226376.0));
    let names: Vec<_> = v.iter().map(|x| x.0).collect();
    assert_eq!(names, ["Focal length", "Total track"]);
    assert_eq!(v[0].1, "∞ (collimated output)");
    assert_eq!(watch(Some(&info(-226376.0)), SpotNow::None).len(), 1);
    let mut near = info(100.0);
    near["wfno"] = json!(null);
    let v = status(&near);
    assert_eq!(
        (v.len(), v[0].1.as_str(), v[1].1.as_str()),
        (5, "100 mm", "—")
    );
    let w = watch(Some(&near), SpotNow::None);
    assert!(w.len() == 1 && w[0].name == "Focal length" && w[0].value == "100 mm");
}

/// 物体が有限なら、平行かは焦点距離でなく像の側の光の傾きで決まる: 焦点を持たないリレーは F 値・NA・像高が出て、有限の
/// 焦点距離のコリメーターは出ない
#[test]
fn a_finite_object_is_judged_by_the_light_that_comes_out() {
    // f = 50・100 mm の理想レンズを 150.1 mm 離したリレー（物体は 50 mm 前、開口 10 mm）
    let mut relay = json!({"effl": -50000.0, "epd": 10.0, "wfno": 10.01, "image_na": 0.0499,
        "total_track": 250.1, "object_to_image": 300.1, "paraxial_image_height": 4.0,
        "paraxial_defocus": 3.0, "primary": 1, "wavelengths_um": [0.55]});
    let of = |info: &Value, k: &str| {
        let v = status(info);
        v.into_iter().find(|x| x.0 == k).map(|x| x.1)
    };
    assert_eq!(of(&relay, "Focal length").unwrap(), "∞");
    assert_eq!(of(&relay, "Working F/#").unwrap(), "10.01");
    assert_eq!(of(&relay, "Image space NA").unwrap(), "0.0499");
    assert_eq!(of(&relay, "Paraxial image height").unwrap(), "4 mm");
    assert!(defocus(&relay).is_some());
    // 焦点に物体を置いた f = 50 mm のレンズ
    relay["effl"] = json!(50.0);
    relay["wfno"] = json!(1e9);
    relay["image_na"] = json!(1e-12);
    assert_eq!(of(&relay, "Focal length").unwrap(), "50 mm");
    for k in ["Working F/#", "Image space NA", "Paraxial image height"] {
        assert_eq!(of(&relay, k), None);
    }
    assert_eq!(defocus(&relay), None);
}

/// 像面が近軸の焦点から焦点深度（NA 0.1・0.5 µm で ±0.025 mm）を超えて離れたときだけ、向きと距離を言う
#[test]
fn the_image_plane_away_from_the_paraxial_focus_is_said() {
    let info = |z: serde_json::Value, na: f64| {
        json!({"effl": 100.0, "epd": 20.0, "image_na": na, "paraxial_defocus": z, "primary": 2,
            "wavelengths_um": [9.0, 0.5]})
    };
    let of = |z: f64| defocus(&info(json!(z), 0.1));
    assert_eq!((of(0.024), of(-0.024)), (None, None));
    let t = of(3.0214).unwrap();
    assert_eq!(t, "The paraxial focus is 3.02 mm behind the image plane");
    assert!(of(-3.0).unwrap().contains("in front of"));
    assert_eq!(defocus(&info(json!(null), 0.1)), None);
    assert_eq!(defocus(&info(json!(5000.0), 5e-5)), None);
}

/// 物体から像までは、有限の物体のときだけ「全長」の次に出る。値の無い項目は「—」
#[test]
fn object_to_image_is_shown_for_a_finite_object() {
    let of = |x: Value| {
        status(&json!({"effl": 50.12345, "wfno": 4.0, "total_track": 60.0, "object_to_image": x}))
    };
    let names =
        |v: &[(&'static str, String, &'static str)]| v.iter().map(|x| x.0).collect::<Vec<_>>();
    let (far, near) = (of(Value::Null), of(json!(260.004)));
    assert_eq!(far[0], ("Focal length", "50.123 mm".to_string(), ""));
    assert_eq!(far[2].1, "—");
    assert!(!names(&far).contains(&"Object to image"));
    assert_eq!((near[3].0, near[3].1.as_str()), ("Total track", "60 mm"));
    assert!(near[3].2.contains("folded"));
    assert_eq!(
        (near[4].0, near[4].1.as_str()),
        ("Object to image", "260 mm")
    );
}

/// 図の上の RMS: mm の結果は µm で、差は変更前から。同じ値・変更前に無い視野・単位の違う結果には差を出さない
#[test]
fn watched_rms_and_its_change() {
    let one = |f: u64, r: f64| json!({"field": f, "rms_centroid": r});
    let now = json!({"spot": [one(1, 0.002), one(2, 0.003), one(3, 0.004)]});
    let old = json!({"spot": [one(1, 0.0025), one(2, 0.003)]});
    let l = field_rms(&now, Some(&old));
    let w = watch(None, SpotNow::Fields(&l));
    let values: Vec<_> = w.iter().map(|w| w.value.as_str()).collect();
    assert_eq!(values, ["2 µm", "3 µm", "4 µm"]);
    assert!(w[0].name.contains('1'), "{w:?}");
    let c = w[0].change.as_ref().unwrap();
    assert!(c.text == "-0.5" && c.better, "{c:?}");
    assert!(w[1].change.is_none() && w[2].change.is_none(), "{w:?}");
    let deg = json!({"unit": "deg", "spot": [one(1, 2.0)]});
    let w = watch(None, SpotNow::Fields(&field_rms(&deg, Some(&old))));
    assert!(w[0].value == "2 deg" && w[0].change.is_none(), "{w:?}");
}

/// 視野は 6 つまで（残りがあることは「…」で）。古い結果は値を出さない
#[test]
fn watched_rms_is_short() {
    let spots: Vec<_> = (1..=7)
        .map(|f| json!({"field": f, "rms_centroid": 0.001}))
        .collect();
    let l = field_rms(&json!({ "spot": spots }), None);
    let w = watch(None, SpotNow::Fields(&l));
    assert!(w.len() == 7 && w[6].name == "…", "{w:?}");
    let old = watch(None, SpotNow::Old);
    assert!(old.len() == 1 && !old[0].value.contains("µm"), "{old:?}");
    assert_eq!(watch(None, SpotNow::None), []);
}
