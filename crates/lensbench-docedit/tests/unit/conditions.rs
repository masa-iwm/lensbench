//! 計算の条件（`conditions`）の試験: 留めたカードは帯を変えても変わらず、系の外の番号は全部に戻る

use lensbench_core::system::ImageAt;
use lensbench_docedit::conditions::{effective, Conds, Takes};
use serde_json::{json, Map, Value};

#[test]
fn a_pinned_card_keeps_its_own_values() {
    let band = Conds {
        field: 2,
        wave: 1,
        image: None,
    };
    assert_eq!(effective(&band, None), band);
    let pin = Conds {
        field: 3,
        wave: 0,
        image: None,
    };
    assert_eq!(effective(&band, Some(&pin)), pin);
    assert_eq!(effective(&Conds::default(), Some(&pin)), pin);
}

#[test]
fn numbers_outside_the_system_fall_back_to_all() {
    let c = Conds {
        field: 3,
        wave: 2,
        image: None,
    };
    assert_eq!(c.clone().within(3, 2), c);
    assert_eq!(
        c.clone().within(2, 2),
        Conds {
            field: 0,
            wave: 2,
            image: None
        }
    );
    assert_eq!(
        c.clone().within(3, 1),
        Conds {
            field: 3,
            wave: 0,
            image: None
        }
    );
}

#[test]
fn the_saved_form_reads_missing_items_as_all() {
    let c: Conds = serde_json::from_str(r#"{"field": 2}"#).unwrap();
    assert_eq!(
        c,
        Conds {
            field: 2,
            wave: 0,
            image: None
        }
    );
}

/// 途中の像面: 設定への出し入れで値が変わらず、受けない解析には渡らない
#[test]
fn the_image_plane_goes_in_and_out_of_the_settings() {
    let v = json!({"surface": "L1:1", "offset": 2.5});
    let band = Conds {
        field: 2,
        wave: 0,
        image: Some(serde_json::from_value(v.clone()).unwrap()),
    };
    let both = Takes {
        sel: true,
        image: true,
    };
    let sel = Takes {
        sel: true,
        image: false,
    };
    let image = Takes {
        sel: false,
        image: true,
    };
    let mut m = Map::new();
    band.put(&mut m);
    assert_eq!(
        Value::from(m.clone()),
        json!({"field": 2, "image_at": {"surface": "L1:1", "offset": 2.5}})
    );
    // 受ける物だけを取り出し、残りは設定に残す
    let mut only = m.clone();
    let c = Conds::take(&mut only, image).unwrap();
    assert_eq!((c.field, c.image.clone()), (0, band.image.clone()));
    assert_eq!(Value::from(only), json!({"field": 2}));
    assert_eq!(Conds::take(&mut m, both), Some(band.clone()));
    assert!(m.is_empty());
    assert_eq!(Conds::take(&mut m, both), None);
    // 読めない値は黙って捨てない
    let mut bad = Map::from_iter([(String::from("image_at"), json!({"offset": 1.0}))]);
    assert_eq!(Conds::take(&mut bad, both), None);
    assert!(bad.contains_key("image_at"));
    // 受けない解析には渡らない
    assert_eq!(band.clone().only(sel).image, None);
    assert_eq!(band.clone().only(image).field, 0);
    // 系の外の番号に戻しても、像面は残る
    assert_eq!(band.clone().within(1, 1).image, band.image);
}

/// 像面の短い字: 面・距離（符号つき）・焦点・アフォーカル
#[test]
fn the_image_plane_text_is_short() {
    let at = |v: Value| serde_json::from_value::<ImageAt>(v).unwrap();
    let t = |v: Value| at(v).text("focus", "afocal");
    assert_eq!(t(json!({"surface": "L1:1"})), "L1:1");
    assert_eq!(t(json!({"surface": 3, "offset": -2.5})), "3 −2.5 mm");
    assert_eq!(t(json!({"surface": 3, "offset": "focus"})), "3 focus");
    assert_eq!(
        t(json!({"surface": "L1:1", "offset": 4.0, "afocal": true})),
        "L1:1 +4 mm afocal"
    );
}
