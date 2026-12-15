//! `lensbench_catalog::device` の試験: カメラ・光源の品の仕様と、波長ごとの量子効率での絞り込み

use lensbench_catalog::device::*;
use lensbench_catalog::spec::{CatalogRow, SpecFilter};
use lensbench_project::UserCatalog;
use serde_json::json;

fn devices() -> UserCatalog {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lenses/LBD/devices.json");
    UserCatalog::load(&p).unwrap()
}

#[test]
fn camera_specs_come_from_the_sensor_and_the_default_mode() {
    let c = devices();
    let cam = c.items["CAM-5M-GE"].camera().unwrap();
    let s = camera_specs(cam, &c.sensors);
    assert_eq!(s["pixel_um"], json!(3.45));
    assert_eq!(
        (s["pixels_x"].clone(), s["pixels_y"].clone()),
        (json!(2448), json!(2048))
    );
    assert_eq!(s["megapixels"], json!(5.01));
    assert_eq!(s["filter"], json!("mono"));
    assert_eq!(s["full_well"], json!(10500.0));
    assert_eq!(s["bits"], json!(12));
    assert_eq!(s["qe_from"], json!("vendor_table"));
    // 対角 = 3.45 µm × (2448, 2048) の対角
    let d = (2448.0f64 * 3.45e-3).hypot(2048.0 * 3.45e-3);
    assert!((s["sensor_diag_mm"].as_f64().unwrap() - d).abs() < 1e-3);
    let l = light_specs(c.items["LD-633"].light().unwrap());
    assert_eq!(l["wavelength_nm"], json!(633.0));
    assert_eq!(l["power_mw"], json!(5.0));
    assert_eq!(l["class"], json!("laser"));
    assert_eq!(l["fwhm_nm"], json!(1.0));
}

#[test]
fn a_narrow_linewidth_keeps_four_significant_digits() {
    // 直す前は 0.01 nm に丸めて 1e-5 nm（0.01 pm）の線幅が 0 になっていた
    let l: lensbench_project::device_item::LightItem = serde_json::from_value(json!({
        "class": "laser",
        "spectrum": {"gaussian": {"center_um": 1.064, "fwhm_um": 1.2346e-8}},
        "spectrum_from": "gaussian_approx"
    }))
    .unwrap();
    let s = light_specs(&l);
    assert_eq!(s["fwhm_nm"], json!(1.235e-5));
    // 広い幅も端数を出さない（12345.6 nm → 12350）
    let mut w = l.clone();
    w.spectrum =
        serde_json::from_value(json!({"gaussian": {"center_um": 10.6, "fwhm_um": 12.3456}}))
            .unwrap();
    assert_eq!(light_specs(&w)["fwhm_nm"], json!(12350.0));
    assert_eq!(s["wavelength_nm"], json!(1064.0));
}

#[test]
fn qe_at_a_wavelength_filters_cameras() {
    let row = |qe: serde_json::Value| {
        CatalogRow::new(&json!({"vendor": "LB", "part": "C", "category": "camera", "qe": qe}))
    };
    let mono = row(json!({"": [[0.5, 0.6], [0.7, 0.4]]}));
    let f = |s: &str| SpecFilter::parse(s).unwrap();
    // 0.633 µm は 0.6 + (0.4 − 0.6) × 0.133/0.2 = 0.467
    assert!(f("qe@633>0.46").matches(&mono));
    assert!(!f("qe@633>0.47").matches(&mono));
    // 表の外は外れる。色の名前の無い品に qe_g@ は外れる
    assert!(!f("qe@800>0").matches(&mono));
    assert!(!f("qe_g@600>0").matches(&mono));
    let color = row(json!({"r": [[0.6, 0.5]], "g": [[0.4, 0.2], [0.6, 0.6]], "b": [[0.45, 0.4]]}));
    assert!(f("qe_g@550>0.45").matches(&color));
    assert!(!f("qe@550>0").matches(&color));
    // 1 点だけの量子効率は測った波長だけで当たる（直す前は数のまま、どの波長でも当たっていた）
    let c = devices();
    let one = qe_row(c.items["CAM-2M-SPEC"].camera().unwrap(), &c.sensors).unwrap();
    assert_eq!(one, json!({"": [[0.525, 0.65]]}));
    let one = row(one);
    assert!(f("qe@525=0.65").matches(&one));
    assert!(!f("qe@1000>0.5").matches(&one));
    assert!(!f("qe@633>0").matches(&one));
    // 表の両端は 1e-9 µm ほどの幅で比べる（換算の丸めで端の一致が外れない）。それより外は外れる
    let q = json!({"": [[0.35, 0.3], [0.7, 0.4]]});
    assert_eq!(qe_at(&q, "", 0.35 - 5e-10), Some(0.3));
    assert_eq!(qe_at(&q, "", 0.7 + 5e-10), Some(0.4));
    assert_eq!(qe_at(&q, "", 0.35 - 1e-8), None);
    assert_eq!(qe_at(&q, "", 0.7 + 1e-8), None);
    // 名前の形
    assert_eq!(parse_qe_name("qe_b@450"), Some(("b".into(), 0.45)));
    assert_eq!(parse_qe_name("qe@x"), None);
    assert_eq!(parse_qe_name("qe_peak"), None);
}
