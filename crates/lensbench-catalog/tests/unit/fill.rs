//! `lensbench_catalog::fill` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_project::UserItem;
use serde_json::{json, Value};

use lensbench_catalog::fill::*;

#[test]
fn page_reads_thickness_and_diameter() {
    // 欄と値が別の行（ブラウザの innerText の表）
    let t = "Physical & Mechanical Properties\nDiameter (mm):\n25.00 +0.00/-0.10\nThickness (mm):\n3.00 ±0.10\nMounted Thickness (mm):\n5.00\nClear Aperture CA (mm):\n22.00\n";
    let r = read_page(t);
    assert_eq!(r.thickness, Some(3.0));
    assert_eq!(r.diameter, Some(json!(25.0)));
    // 同じ行（`欄: 値`・タブ）とインチ
    let r = read_page("Thickness (inches):\t0.25\nDiameter (mm): 12.5");
    assert_eq!(r.thickness, Some(6.35));
    assert_eq!(r.diameter, Some(json!(12.5)));
    // 単位の無い欄: 数の直後の in だけインチ（including などの語は mm のまま）
    assert_eq!(
        read_page("Thickness: 3.0 including AR coating").thickness,
        Some(3.0)
    );
    assert_eq!(read_page("Thickness: 0.25 in").thickness, Some(6.35));
    assert_eq!(read_page("Thickness: 0.25in").thickness, Some(6.35));
    // 四角の寸法
    let r = read_page("Dimensions (mm):\n25.0 x 35.0\nThickness (mm): 1.1");
    assert_eq!(r.diameter, Some(json!([25.0, 35.0])));
    assert_eq!(r.thickness, Some(1.1));
}

fn frame(len: f64, od: f64, bore: f64) -> lensbench_project::MechSpec {
    lensbench_project::MechSpec {
        bores: vec![lensbench_project::BoreSpec {
            z0: 0.0,
            z1: len,
            diameter: bore,
        }],
        length: len,
        outer_diameter: od,
        holds: Some(lensbench_project::HoldSpec {
            diameter: bore,
            seat_z: 0.5,
            seat_back: false,
            max_diameter: 0.0,
            seat_kind: Default::default(),
        }),
        ..Default::default()
    }
}

/// STEP で分けた寸法と仕様表の値の突き合わせ（Edmund の枠付きフィルタの形）
#[test]
fn spec_check_compares_glass_and_frame() {
    let r = read_page("Diameter (mm):\n25.00\nSubstrate Thickness (mm):\n2.00\nMount Thickness (mm):\n3.50\nClear Aperture CA (mm):\n21.00\n");
    let s = SpecValues::of(&serde_json::Map::new(), Some(&r));
    let f = frame(3.5, 24.99, 21.209);
    let c = spec_check(Some(2.0), Some(23.9), Some(&f), false, &s);
    let keys: Vec<_> = c.iter().map(|c| (c.key, c.ok())).collect();
    // 径 25 は枠の外径 24.99 と合い、枠の外径の欄が無いので枠の値として比べる
    assert_eq!(
        keys,
        [
            ("thickness", true),
            ("mount_thickness", true),
            ("mount_diameter", true),
            ("clear_aperture", true),
        ]
    );
    assert_eq!(c[2].spec_key, "diameter");
    // 有効径が枠の穴より大きいのは食い違い
    let big = SpecValues {
        clear_aperture: Some(22.0),
        ..s
    };
    let c = spec_check(Some(2.0), Some(23.9), Some(&f), false, &big);
    assert!(!c[3].ok());
    assert!(
        c[3].note()
            .contains("clear aperture: STEP 21.209 mm, spec table 22 mm"),
        "{}",
        c[3].note()
    );
    // 品の specs の値も使う（読んだページが先）
    let mut m = serde_json::Map::new();
    m.insert("thickness".into(), json!(1.5));
    m.insert("clear_aperture".into(), json!(21.2));
    let s2 = SpecValues::of(&m, None);
    assert_eq!((s2.thickness, s2.clear_aperture), (Some(1.5), Some(21.2)));
    let c = spec_check(Some(2.0), None, Some(&f), false, &s2);
    assert_eq!(
        c.iter()
            .filter(|c| !c.ok())
            .map(|c| c.key)
            .collect::<Vec<_>>(),
        ["thickness"]
    );
    assert_eq!(SpecValues::from_value(&s.to_value()), s);
}

/// ガラスと枠が 1 つの立体（Thorlabs のマウント付きフィルタの形）: 仕様の厚さ・径は枠の値、
/// ガラスの径は見えている径なので比べない
#[test]
fn spec_check_merged_and_glass_diameter() {
    let f = frame(6.3, 25.4, 21.0);
    let s = SpecValues {
        thickness: Some(6.3),
        diameter: Some(25.4),
        clear_aperture: Some(21.0),
        ..Default::default()
    };
    let c = spec_check(Some(5.3), Some(21.0), Some(&f), true, &s);
    assert_eq!(
        c.iter()
            .map(|c| (c.key, c.spec_key, c.ok()))
            .collect::<Vec<_>>(),
        [
            ("mount_thickness", "thickness", true),
            ("mount_diameter", "diameter", true),
            ("clear_aperture", "clear_aperture", true),
        ]
    );
    // 仕様の径が枠の値なら、ガラスの径は補えない
    assert_eq!(spec_glass_diameter(21.0, &f, &s), None);
    // ガラスの径の欄があれば補う
    let s = SpecValues {
        diameter: Some(22.0),
        mount_diameter: Some(25.4),
        ..s
    };
    assert_eq!(spec_glass_diameter(21.0, &f, &s), Some(22.0));
    assert_eq!(
        spec_glass_diameter(
            21.0,
            &f,
            &SpecValues {
                diameter: Some(26.0),
                ..s
            }
        ),
        None
    );
    // 枠の無い品は厚さ・径だけ
    let c = spec_check(Some(2.0), Some(25.0), None, false, &s);
    assert_eq!(
        c.iter().map(|c| c.key).collect::<Vec<_>>(),
        ["thickness", "diameter"]
    );
}

/// 枠付きの品: 仕様表の枠の厚さ・外径・有効径から簡単な枠（ガラスは中央）
#[test]
fn page_frame_from_mount_fields() {
    let t = "Diameter (mm):\n25.00\nSubstrate Thickness (mm):\n2.00\nMount Thickness (mm):\n3.50\nClear Aperture CA (mm):\n21.00\n";
    let r = read_page(t);
    assert_eq!(r.thickness, Some(2.0));
    assert_eq!(
        (r.mount_thickness, r.mount_diameter, r.clear_aperture),
        (Some(3.5), None, Some(21.0))
    );
    // 「径」は枠の外径なので、ガラスの径には使わない。枠の外径の欄が別にあれば、ガラスの径
    assert_eq!(r.glass_diameter(), None);
    let both = read_page(&format!("{t}Mount Diameter (mm):\n30.00\n"));
    assert_eq!(both.glass_diameter(), Some(&json!(25.0)));
    let f = page_frame(&r, r.thickness, Some(23.9)).unwrap();
    assert_eq!(f.length, 3.5);
    assert_eq!(f.outer_diameter, 25.0);
    assert_eq!(f.bores.len(), 1);
    assert_eq!((f.bores[0].z1, f.bores[0].diameter), (3.5, 21.0));
    let h = f.holds.unwrap();
    assert_eq!((h.seat_z, h.diameter), (0.75, 23.9));
    // 有効径の「90%」は寸法でない
    assert_eq!(read_page("Clear Aperture (%): 90%").clear_aperture, None);
    assert!(page_frame(&read_page("Mount Thickness (mm): 3.5"), None, None).is_none());
    // 品に枠を入れる
    let it = incomplete("filter", &["thickness"], json!({ "diameter": 25.0 }));
    let c = complete(&it, Some(2.0), None, Some(f), FillFrom::Page, "").unwrap();
    assert_eq!(c.frame().unwrap().spec.length, 3.5);
    assert_eq!(c.specs["clear_aperture"], json!(21.0));
    assert!(
        c.notes.iter().any(|n| n.contains("middle of the mount")),
        "{:?}",
        c.notes
    );
    // はみ出すガラスは注記
    let c = complete(
        &it,
        Some(4.0),
        None,
        page_frame(&r, None, None),
        FillFrom::Page,
        "",
    )
    .unwrap();
    assert!(
        c.notes.iter().any(|n| n.contains("sticks out")),
        "{:?}",
        c.notes
    );
}

#[test]
fn page_without_values_does_not_stop() {
    let r = read_page("");
    assert_eq!(r, PageRead::default());
    let r = read_page("Just a moment...\nVerify you are human\nThickness\n");
    assert!(r.thickness.is_none() && r.diameter.is_none());
    // 公称値が 2 つ並ぶ欄は決めない（見つけた欄としては返す）
    let r = read_page("Substrate Thickness (mm):\n2.00 & 3.00\n");
    assert!(r.thickness.is_none());
    assert_eq!(r.found.len(), 1);
    assert!(r.found[0].value.is_none());
    // 大きなページ（数 MB）でも返る
    let big = "lorem ipsum dolor\n".repeat(400_000) + "Thickness (mm): 2.0\n";
    let r = read_page(&big);
    assert!(r.thickness.is_none() || r.thickness == Some(2.0));
}

#[test]
fn center_thickness_is_second_choice() {
    let r = read_page("Center Thickness CT (mm): 4.0\nThickness (mm): 3.0\n");
    assert_eq!(r.thickness, Some(3.0));
    let r = read_page("Center Thickness CT (mm): 4.0\n");
    assert_eq!(r.thickness, Some(4.0));
}

fn incomplete(kind: &str, missing: &[&str], specs: Value) -> UserItem {
    serde_json::from_value(json!({
        "kind": kind, "url": "https://example.com/p/1", "title": "Filter 1",
        "missing": missing, "specs": specs,
    }))
    .unwrap()
}

#[test]
fn complete_builds_blocks() {
    let it = incomplete("filter", &["thickness"], json!({ "diameter": 25.0 }));
    assert!(it.is_incomplete());
    assert!(complete(&it, None, None, None, FillFrom::Page, "2026-11-10").is_err());
    let c = complete(&it, Some(3.0), None, None, FillFrom::Page, "2026-11-10").unwrap();
    assert!(!c.is_incomplete() && c.missing().is_empty());
    assert_eq!(c.blocks().len(), 1);
    assert_eq!(c.specs["thickness"], json!(3.0));
    assert_eq!(c.glass_catalogs, vec!["SCHOTT"]);
    assert_eq!(c.source, "https://example.com/p/1");
    assert_eq!(c.checked, "2026-11-10");
    assert!(c.notes.iter().any(|n| n.contains("use N-BK7 instead")));
    let b = serde_json::to_value(&c.blocks()[0]).unwrap();
    assert_eq!(b["type"], "lens");
    // 鏡は平面鏡、径だけ
    let m = incomplete(
        "mirror",
        &["diameter"],
        json!({ "material": "Fused Silica" }),
    );
    let c = complete(
        &m,
        None,
        Some(json!(25.4)),
        None,
        FillFrom::Step,
        "2026-11-10",
    )
    .unwrap();
    let b = serde_json::to_value(&c.blocks()[0]).unwrap();
    assert_eq!(b["type"], "mirror");
    assert_eq!(b["surface"]["semi"], json!(12.7));
    // 基板の分かる品
    let w = incomplete(
        "polarizer",
        &["diameter"],
        json!({ "thickness": 2, "material": "Fused Silica (Corning 7980)" }),
    );
    let c = complete(
        &w,
        None,
        Some(json!([10.0, 20.0])),
        None,
        FillFrom::Manual,
        "",
    )
    .unwrap();
    assert_eq!(c.glass_catalogs, vec!["MISC"]);
    // 四角い品は両面に矩形の開口、semi は対角の半分
    let b = serde_json::to_value(&c.blocks()[0]).unwrap();
    for q in b["source"]["surfaces"].as_array().unwrap() {
        assert_eq!(q["aperture"]["type"], "rect", "{q}");
        assert_eq!(q["aperture"]["hx"], json!(5.0));
        assert_eq!(q["aperture"]["hy"], json!(10.0));
        assert!((q["semi"].as_f64().unwrap() - 125f64.sqrt()).abs() < 1e-12);
    }
    let c = complete(
        &m,
        None,
        Some(json!([10.0, 20.0])),
        None,
        FillFrom::Manual,
        "",
    )
    .unwrap();
    let b = serde_json::to_value(&c.blocks()[0]).unwrap();
    assert_eq!(b["surface"]["aperture"]["hx"], json!(5.0));
    assert_eq!(b["surface"]["aperture"]["hy"], json!(10.0));
    assert!(c.notes.iter().all(|n| !n.contains("N-BK7 instead")));
}
