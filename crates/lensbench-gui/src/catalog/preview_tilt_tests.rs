//! 傾いた鏡のカタログのプレビュー

use super::*;
use serde_json::json;

/// 45° の平面鏡のプレビュー: 絞りは鏡の手前の端より前、光線は絞りを通ってから鏡で折れる
#[test]
fn tilted_mirror_preview_stop_before_mirror() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    // 鏡の面は品から引く（ユーザーカタログの平面鏡）
    let cat = root.join("examples/lenses/LBP/parts.json");
    let lbp = root.join("examples/lenses/LBP").display().to_string();
    let r = LensRow {
        vendor: "LB".into(),
        part: "PM-254".into(),
        efl: f64::INFINITY,
        diameter: 25.4,
        thickness: 6.35,
        mirror: Some((f64::INFINITY, 0.0)),
        source: Some(cat.display().to_string()),
        ..Default::default()
    };
    let p = preview_project(&r);
    let glass = root.join("tests/glass").display().to_string();
    let dir = std::env::temp_dir().join(format!("lensbench-gui-mirprev-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.json");
    lensbench_core::vfs::write(&f, p.to_string()).unwrap();
    let lay = crate::combo::LayoutData::parse(
        &lensbench_engine::Session::new()
            .preview_layout(
                &json!({ "file": f.display().to_string(), "glass_dirs": [glass], "lens_catalogs": [lbp] }),
                &json!({ "rays": 5 }),
            )
            .unwrap(),
    );
    std::fs::remove_dir_all(&dir).ok();
    assert!(!lay.rays.is_empty());
    // 光線は z = 0（絞り）から +z へ進んでから折れる（絞りより前で鏡に当たらない）
    for (_, pts) in &lay.rays {
        assert!(pts[1][0] > 0.5, "{pts:?}");
    }
}

/// カタログの玉は既定でロック、鏡・BS はロックしない
#[test]
fn catalog_lens_locked_by_default() {
    let lens = LensRow {
        vendor: "V".into(),
        part: "L".into(),
        efl: 50.0,
        diameter: 25.4,
        thickness: 3.0,
        pieces: 1,
        ..Default::default()
    };
    assert!(pick_from(&lens).0.locked());
    let mirror = LensRow {
        mirror: Some((f64::INFINITY, 0.0)),
        ..lens
    };
    assert!(!pick_from(&mirror).0.locked());
}

/// 足す要素の後の空気の初めの値: カタログの玉は焦点距離、鏡は 20、BS は 10（焦点距離に依らない）
#[test]
fn catalog_rows_start_with_their_kind_air() {
    let lens = LensRow {
        vendor: "V".into(),
        part: "L".into(),
        efl: 50.0,
        diameter: 25.4,
        ..Default::default()
    };
    assert_eq!(pick_from(&lens).1, 50.0);
    let mirror = LensRow {
        mirror: Some((f64::INFINITY, 0.0)),
        ..lens.clone()
    };
    assert_eq!(pick_from(&mirror).1, 20.0);
    let bs = LensRow {
        kind: RowKind::Splitter,
        splitter: Some(json!({ "type": "splitter", "form": "cube", "semi": 12.7 })),
        ..lens
    };
    assert_eq!(pick_from(&bs).1, 10.0);
    // 要素を足すメニューの種類ごとの値（Pick::new と同じ）
    use crate::combo::{ElemKind, Pick};
    for k in [
        ElemKind::Mirror,
        ElemKind::ZmxRange,
        ElemKind::Stop,
        ElemKind::Splitter,
        ElemKind::Aperture,
        ElemKind::Lens,
    ] {
        let mut c = crate::combo::Combo::default();
        c.push_elem(Pick::new(k));
        assert_eq!(c.air_after(0), k.new_air(), "{k:?}");
    }
}

/// 45° の平板 BS（径 25.4、厚さ 1）のプレビュー: 板は前後に径 × sin45° 広がるので、絞りは板の手前の端より前、
/// 光線は絞りを通ってから板を貫く（板より後ろから始まらない）
#[test]
fn plate_splitter_preview_stop_before_plate() {
    // 中身は品から（ユーザーカタログの平板 BS）
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cat = root.join("examples/lenses/LBP/parts.json");
    let lbp = root.join("examples/lenses/LBP").display().to_string();
    let r = LensRow {
        vendor: "LB".into(),
        part: "BSP-254".into(),
        source: Some(cat.display().to_string()),
        kind: RowKind::Splitter,
        efl: f64::NAN,
        diameter: 25.4,
        thickness: 1.0,
        splitter: Some(json!({
            "type": "splitter", "id": "BS", "form": "plate", "thickness": 1.0,
            "semi": 12.7, "glass": "N-BK7", "ratio": 0.5
        })),
        ..Default::default()
    };
    let p = preview_project(&r);
    let glass = root.join("tests/glass").display().to_string();
    let dir = std::env::temp_dir().join(format!("lensbench-gui-bsprev-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.json");
    lensbench_core::vfs::write(&f, p.to_string()).unwrap();
    let lay = crate::combo::LayoutData::parse(
        &lensbench_engine::Session::new()
            .preview_layout(
                &json!({ "file": f.display().to_string(), "glass_dirs": [glass], "lens_catalogs": [lbp] }),
                &json!({ "rays": 5 }),
            )
            .unwrap(),
    );
    std::fs::remove_dir_all(&dir).ok();
    assert!(!lay.rays.is_empty());
    // 光線は絞り（z = 0）から +z へ進んでから板に当たる。板が絞りより前にはみ出すと、後ろ向きに板まで戻る線になる
    // （B の口は軸上で板の厚さの所にあり、板の縁の側では裏面より少し手前になるので、厚さほどの戻りは許す）
    for (_, pts) in &lay.rays {
        assert!(pts[1][0] > 0.5, "{pts:?}");
        for w in pts.windows(2) {
            assert!(w[1][0] >= w[0][0] - 1.0, "{pts:?}");
        }
    }
}
