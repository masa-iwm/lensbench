//! `lensbench_catalog::spec` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_project::catalog_spec::{ItemKind, Overlay};
use serde_json::json;

use lensbench_catalog::spec::*;

#[test]
fn glob() {
    assert!(glob_match("LA1*", "la1050-A"));
    assert!(glob_match("*-A", "LA1050-A"));
    assert!(glob_match("BS01?", "BS013"));
    assert!(!glob_match("BS01?", "BS0134"));
    assert!(glob_match("*", ""));
    assert!(!glob_match("AC", "AC254"));
}

#[test]
fn spec_filters() {
    let row = json!({
        "vendor": "LB", "part": "P1", "efl": 100.0,
        "specs": { "wavelength_nm": [400, 700], "extinction_ratio": 1000, "coating": "AR 400-700 nm", "split_ratio": "50:50" }
    });
    let row = CatalogRow::new(&row);
    let ok = |s: &str| SpecFilter::parse(s).unwrap().matches(&row);
    assert!(ok("wavelength_nm=633"));
    assert!(!ok("wavelength_nm=800"));
    assert!(ok("wavelength_nm=450..650"));
    assert!(!ok("wavelength_nm=350..650"));
    assert!(ok("wavelength_nm>=650"));
    assert!(!ok("wavelength_nm>=800"));
    assert!(ok("wavelength_nm<=400"));
    assert!(ok("extinction_ratio>=1000"));
    assert!(!ok("extinction_ratio>1000"));
    assert!(ok("extinction_ratio=1000"));
    assert!(ok("coating=ar 400"));
    assert!(ok("split_ratio=50:50"));
    assert!(ok("efl=90..110"));
    assert!(ok("efl<200"));
    assert!(ok("coating"));
    assert!(!ok("wedge"));
    assert!(SpecFilter::parse("efl>=x").is_err());
    assert!(SpecFilter::parse(">=1").is_err());
    // 数として読める値でも、数で比べられない仕様には文字列の含むで当たる
    assert!(ok("split_ratio=50"));
    assert!(!ok("split_ratio=50..60"));
}

#[test]
fn spec_filter_first_operator() {
    let row = json!({ "specs": { "damage_threshold": ">10 J/cm2", "mount": "SM1 <x>", "n": 5 } });
    let row = CatalogRow::new(&row);
    let f = SpecFilter::parse("damage_threshold=>10 J/cm2").unwrap();
    assert_eq!(
        (f.name.as_str(), f.op, f.text.as_str()),
        ("damage_threshold", Op::Eq, ">10 J/cm2")
    );
    assert!(f.matches(&row));
    let f = SpecFilter::parse("mount=SM1 <x>").unwrap();
    assert_eq!((f.name.as_str(), f.op), ("mount", Op::Eq));
    assert!(f.matches(&row));
    // 同じ位置なら 2 文字の演算子
    let f = SpecFilter::parse("n>=5").unwrap();
    assert_eq!((f.op, f.lo), (Op::Ge, 5.0));
    assert!(f.matches(&row));
    assert_eq!(SpecFilter::parse("n<5").unwrap().op, Op::Lt);
}

#[test]
fn overlay_and_template() {
    let mut cat = lensbench_project::UserCatalog {
        vendor: "Edmund Optics".into(),
        url_template: "https://example.com/p/{part}".into(),
        ..Default::default()
    };
    cat.overlay.insert(
        "AB*".into(),
        Overlay {
            specs: [("coating".to_string(), json!("MgF2"))].into(),
            kind: Some(ItemKind::Lens),
            tags: vec!["achromat".into()],
            ..Default::default()
        },
    );
    cat.overlay.insert(
        "AB12".into(),
        Overlay {
            specs: [("coating".to_string(), json!("VIS-NIR"))].into(),
            url: "https://example.com/special".into(),
            ..Default::default()
        },
    );
    let mut row = json!({ "vendor": "EDMUND_OPTICS", "part": "AB12", "kind": "lens" });
    apply_overlays(&mut row, &[&cat]);
    assert_eq!(row["specs"]["coating"], "VIS-NIR");
    assert_eq!(row["url"], "https://example.com/special");
    assert_eq!(row["tags"][0], "achromat");
    let mut row =
        json!({ "vendor": "EDMUND_OPTICS", "part": "AB13", "specs": { "coating": "own" } });
    apply_overlays(&mut row, &[&cat]);
    assert_eq!(row["specs"]["coating"], "own");
    assert_eq!(row["url"], "https://example.com/p/AB13");
    let mut row = json!({ "vendor": "OTHER", "part": "AB13" });
    apply_overlays(&mut row, &[&cat]);
    assert!(row.get("url").is_none());
}

#[test]
fn query() {
    let rows = [
        json!({ "vendor": "LB", "part": "W1", "category": "window", "kind": "lens", "description": "UV fused silica", "specs": { "wavelength_nm": [200, 2000] } }),
        json!({ "vendor": "LB", "part": "M1", "kind": "mirror", "tags": ["dielectric"] }),
        json!({ "vendor": "XY", "part": "L1", "kind": "lens", "glasses": ["N-BK7"] }),
    ];
    let rows: Vec<CatalogRow> = rows.iter().map(CatalogRow::new).collect();
    let n = |q: &CatalogQuery| rows.iter().filter(|r| q.matches(r)).count();
    assert_eq!(n(&CatalogQuery::default()), 3);
    assert_eq!(
        n(&CatalogQuery {
            kinds: vec![ItemKind::Window],
            ..Default::default()
        }),
        1
    );
    assert_eq!(
        n(&CatalogQuery {
            kinds: vec![ItemKind::Lens],
            ..Default::default()
        }),
        1
    );
    assert_eq!(
        n(&CatalogQuery {
            vendor: "lb".into(),
            ..Default::default()
        }),
        2
    );
    assert_eq!(
        n(&CatalogQuery {
            text: "fused silica".into(),
            ..Default::default()
        }),
        1
    );
    assert_eq!(
        n(&CatalogQuery {
            text: "dielectric".into(),
            ..Default::default()
        }),
        1
    );
    assert_eq!(
        n(&CatalogQuery {
            text: "bk7".into(),
            ..Default::default()
        }),
        1
    );
    assert_eq!(
        n(&CatalogQuery {
            specs: vec![SpecFilter::parse("wavelength_nm=1550").unwrap()],
            ..Default::default()
        }),
        1
    );
}
