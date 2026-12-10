//! `lensbench_project::end_surface`（物体面・像面の行を面の値で変える）の試験
use lensbench_project::edit_spec::EndSurf;
use lensbench_project::Project;
use serde_json::json;
use serde_json::{Map, Value};

fn empty() -> Project {
    Project::from_json(r#"{"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 10}, "fields": {"type": "angle", "points": [[0, 0]]}, "blocks": []}"#).unwrap()
}

fn fields(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

#[test]
fn image_shape_and_tilt() {
    let mut p = empty();
    p.set_end_fields(EndSurf::Image, 5, &fields(json!({ "r": -50.0, "k": -1.0 })))
        .unwrap();
    let r = p.image.as_deref().unwrap();
    let v = serde_json::to_value(r).unwrap();
    assert_eq!(v["c"], json!(-0.02), "{v}");
    assert_eq!(v["conic"], json!(-1.0), "{v}");
    p.set_end_fields(
        EndSurf::Image,
        5,
        &fields(json!({ "before": { "d": [0.0, 0.0, 2.0, 0.0, 0.0], "order": 0 } })),
    )
    .unwrap();
    let v = serde_json::to_value(p.image.as_deref().unwrap()).unwrap();
    assert!(v.get("before").is_some(), "{v}");
    // 像面の後の媒質・厚さは書けない
    assert!(p
        .set_end_fields(EndSurf::Image, 5, &fields(json!({ "material": "N-BK7" })))
        .is_err());
    assert!(p
        .set_end_fields(EndSurf::Image, 5, &fields(json!({ "t": 1.0 })))
        .is_err());
    // 平面に戻せば行は無くなる（傾きを外してから）
    p.set_end_fields(EndSurf::Image, 5, &fields(json!({ "before": null })))
        .unwrap();
    p.set_end_fields(EndSurf::Image, 5, &fields(json!({ "r": 0.0, "k": 0.0 })))
        .unwrap();
    assert_eq!(p.image, None);
}

#[test]
fn object_medium_and_shape() {
    let mut p = empty();
    p.set_end_fields(
        EndSurf::Object,
        0,
        &fields(json!({ "material": "1.33,55" })),
    )
    .unwrap();
    let v = serde_json::to_value(p.object.as_deref().unwrap()).unwrap();
    assert!(v.get("medium").is_some(), "{v}");
    p.set_end_fields(EndSurf::Object, 0, &fields(json!({ "r": 100.0 })))
        .unwrap();
    let v = serde_json::to_value(p.object.as_deref().unwrap()).unwrap();
    assert_eq!(v["c"], json!(0.01), "{v}");
    // 鏡・座標ブレーク・面の前の傾きは断る
    for bad in [
        json!({ "material": "MIRROR" }),
        json!({ "type": "COORDBRK" }),
        json!({ "before": { "d": [0.0, 1.0, 0.0, 0.0, 0.0], "order": 0 } }),
        json!({ "ignore": true }),
    ] {
        let before = p.object.clone();
        assert!(
            p.set_end_fields(EndSurf::Object, 0, &fields(bad.clone()))
                .is_err(),
            "{bad}"
        );
        assert_eq!(p.object, before);
    }
}
