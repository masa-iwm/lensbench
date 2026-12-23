//! マルチコンフィグの表のカメラ・光源の型番の行: 状態の列で品を選ぶと状態の値（カメラは状態の `set` の `sensor`、光源は状態の
//! システムの値 `sources`）、基本の値に戻すと外れる

use super::state_table::{Doc, InDoc};
use lensbench_gui_model::state_table::*;
use serde_json::json;

/// 見本のカタログ（examples/lenses/LBD）の品
fn part(p: &str, color: bool) -> Val {
    Val::Part(Some(Part {
        vendor: "LB".into(),
        part: p.into(),
        color,
    }))
}

/// 理想レンズ → カタログのカメラ、カタログの光源、状態 A・B
fn doc() -> Doc {
    let v = json!({
        "wavelengths": [{"um": 0.84}],
        "aperture": {"type": "na", "value": 0.05},
        "fields": {"type": "object_height", "points": [[0, 0]]},
        "object_distance": 50,
        "sources": [{"id": "sld", "power_w": 0.01, "catalog": {"vendor": "LB", "part": "SLD-840"}}],
        "blocks": [
            {"type": "stop", "semi": 10},
            {"type": "air", "t": 5},
            {"type": "surfaces", "id": "L", "surfaces": [{"action": {"paraxial": {"f": 25}}}]},
            {"type": "air", "t": 50},
            {"type": "camera", "id": "cam", "sensor": {"catalog": {"vendor": "LB", "part": "CAM-5M-GE"}}}
        ]
    });
    Doc::open(&v, &["A", "B"])
}

#[test]
fn camera_rows_take_parts_by_state() {
    let mut d = doc();
    let cam = Item::Sensor("cam".into());
    // 全部の行に、カタログのカメラを持つ検出器と光源の行
    let all = items(&d.read(), true, &[]);
    assert!(
        all.contains(&cam) && all.contains(&Item::Source("sld".into())),
        "{all:?}"
    );
    assert!(items(&d.read(), false, &[]).is_empty());
    d.set(&cam, Some("B"), part("CAM-2M-SPEC", false));
    assert!(cam.own_in(&d, "B") && !cam.own_in(&d, "A"));
    assert_eq!(items(&d.read(), false, &[]), vec![cam.clone()]);
    assert_eq!(
        cam.val(&d, Some("B"), &super::state_table::none),
        Some(part("CAM-2M-SPEC", false))
    );
    assert_eq!(
        cam.val(&d, None, &super::state_table::none),
        Some(part("CAM-5M-GE", false))
    );
    assert_eq!(
        d.state("B").set["cam"]["sensor"],
        json!({"catalog": {"vendor": "LB", "part": "CAM-2M-SPEC"}})
    );
    // カラーの品は色が要る（緑から）
    d.set(&cam, Some("A"), part("CAM-5C-GE", true));
    assert_eq!(d.state("A").set["cam"]["sensor"]["channel"], json!("g"));
    // 基本と同じ品は状態の値にしない。基本の値に戻すと外れる
    d.set(&cam, Some("A"), part("CAM-5M-GE", false));
    assert!(!cam.own_in(&d, "A"));
    d.edit(McEdit::Clear(cam.clone(), "B".into()));
    assert!(!cam.own_in(&d, "B"));
    assert!(d.p.states.iter().all(|s| !s.set.contains_key("cam")));
    // 基本の列はブロックの参照を書き換える
    d.set(&cam, None, part("CAM-2M-SPEC", false));
    assert_eq!(
        cam.val(&d, Some("A"), &super::state_table::none),
        Some(part("CAM-2M-SPEC", false))
    );
}

#[test]
fn source_rows_take_parts_by_state() {
    let mut d = doc();
    let src = Item::Source("sld".into());
    d.set(&src, Some("B"), part("LED-530", false));
    assert!(src.own_in(&d, "B") && !src.own_in(&d, "A"));
    assert_eq!(
        src.val(&d, Some("B"), &super::state_table::none),
        Some(part("LED-530", false))
    );
    assert_eq!(
        src.val(&d, None, &super::state_table::none),
        Some(part("SLD-840", false))
    );
    // 状態は並びをまるごと持つ（パワーなどは基本の値のまま）
    assert_eq!(
        d.state("B").system["sources"],
        json!([{"id": "sld", "power_w": 0.01, "catalog": {"vendor": "LB", "part": "LED-530"}}])
    );
    d.edit(McEdit::Clear(src.clone(), "B".into()));
    assert!(!src.own_in(&d, "B"));
    assert!(!d.state("B").system.contains_key("sources"));
    // 値を書いた光源は品の参照にすると、品から決まるスペクトルを外す
    d.set(&src, None, part("LD-633", false));
    assert_eq!(
        d.p.sources[0].catalog.as_ref().map(|r| r.part.as_str()),
        Some("LD-633")
    );
}
