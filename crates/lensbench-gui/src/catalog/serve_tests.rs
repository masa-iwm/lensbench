//! serve と同じ API でカタログ・組合せを読む試験（catalog.rs から分けた）

use super::*;
use serde_json::{json, Value};

/// serve と同じ API で、カタログの一覧を取り、組合せのプロジェクトを読んで解析できる
#[test]
fn combo_loads_through_serve_api() {
    // 自分の場で読む（画面のテストの場と重ならない）
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let glass = root.join("tests/glass").display().to_string();
    let lb = root.join("examples/lenses/LB").display().to_string();
    let sv = lensbench_engine::Session::new();
    let call = |m: &str, p: Value| sv.call(m, &p, Some(1)).unwrap();
    let g = parse_glasses(&call("glasses", json!({ "glass_dirs": [glass] })));
    assert!(g.iter().any(|x| x.name == "N-BK7"));
    let l = parse_full(&call(
        "lenses",
        json!({ "lens_catalogs": [lb], "glass_dirs": [glass] }),
    ));
    assert_eq!(l.len(), 5);
    assert!(l.iter().all(|x| x.error.is_none()), "{l:?}");
    let mut b = Browser::default();
    b.list.set_lenses(l);
    let mut d = ComboDoc::default();
    let pcx = b
        .list
        .lenses
        .iter()
        .find(|x| x.part == "PCX-100")
        .unwrap()
        .clone();
    b.add_pick(&d, &pcx);
    for e in std::mem::take(&mut b.edits) {
        d.apply_cat(e);
    }
    assert_eq!(d.view().air(0), Some((pcx.efl * 1e3).round() / 1e3));
    let dir = std::env::temp_dir().join(format!("lensbench-gui-test-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("combo.json");
    lensbench_core::vfs::write(&f, d.project_now().to_string()).unwrap();
    let s = call(
        "load",
        json!({ "file": f.display().to_string(), "glass_dirs": [glass], "lens_catalogs": [lb] }),
    );
    assert_eq!(s["fields"].as_array().unwrap().len(), 3);
    let info = call("analyze", json!({ "cmd": "info" }));
    let efl = info["effl"].as_f64().unwrap();
    assert!((efl - pcx.efl).abs() < 1e-6 * pcx.efl, "{efl} {}", pcx.efl);
    let spot = call("analyze", json!({ "cmd": "spot", "field": 1 }));
    assert!(spot.is_object());
    // レイアウト図の像面から、像面を近軸の焦点へ（GUI と同じ手順）
    let lay = crate::combo::LayoutData::parse(&call("layout", json!({})));
    let img = lay.image_surface().unwrap();
    let ray = |last: usize| {
        let p = json!({ "px": [0.0], "py": [1e-3], "hx": 0.0, "hy": 0.0, "last": last });
        let (_, a) = sv.call_arrays("trace", &p, Some(1)).unwrap();
        let g = |k: &str| a.iter().find(|x| x.0 == k).unwrap().1[0];
        (g("y"), g("z"), g("m"), g("n"))
    };
    let card = call("analyze", json!({ "cmd": "cardinal", "last": img - 1 }));
    let t = lensbench_gui_model::refocus::FocusPoint::of(
        lensbench_gui_model::refocus::Refocus::Asked,
        &card,
    )
    .unwrap()
    .gap;
    // 平凸の後ろの焦点はほぼ焦点距離（主点のずれの分だけ短い）
    assert!(t > 0.9 * pcx.efl && t < pcx.efl, "{t}");
    d.apply_cat(lensbench_gui_model::catalog::CatEdit::Fig {
        edits: vec![lensbench_docedit::fig_edit::FigEdit::Gap { k: Some(0), t }],
        refocus: false,
    });
    lensbench_core::vfs::write(&f, d.project_now().to_string()).unwrap();
    call(
        "load",
        json!({ "file": f.display().to_string(), "glass_dirs": [glass], "lens_catalogs": [lb] }),
    );
    let (y_img, ..) = ray(img);
    assert!(y_img.abs() < 1e-9, "{y_img}");
    std::fs::remove_dir_all(&dir).ok();
}
/// lensbench 形式のカタログの BS・鏡・玉を組合せに足し、serve で系にできる
#[test]
fn json_catalog_parts_build() {
    let _g = crate::english();
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let glass = root.join("tests/glass").display().to_string();
    let lbp = root.join("examples/lenses/LBP").display().to_string();
    let sv = lensbench_engine::Session::new();
    let call = |m: &str, p: Value| sv.call(m, &p, Some(1));
    let l = parse_full(
        &call(
            "lenses",
            json!({ "lens_catalogs": [lbp], "glass_dirs": [glass] }),
        )
        .unwrap(),
    );
    assert!(l.iter().all(|x| x.error.is_none()), "{l:?}");
    let row = |p: &str| l.iter().find(|x| x.part == p).unwrap().clone();
    assert_eq!(row("BS-127").kind, RowKind::Splitter);
    assert_eq!(row("PM-254").kind, RowKind::Mirror);
    assert_eq!(row("SL-254-50").kind, RowKind::Lens);
    // 種類で絞り込む
    let q = LensFilter {
        category: Some("splitter".into()),
        ..Default::default()
    };
    assert_eq!(filter_lenses(&l, &q, LensSort::Vendor, false).len(), 3);
    // 品の種類・仕様の条件・語（説明・タグ・仕様）で絞り込む
    let parts = |q: &LensFilter| -> Vec<String> {
        filter_lenses(&l, q, LensSort::Part, false)
            .into_iter()
            .map(|i| l[i].part.clone())
            .collect()
    };
    let q = LensFilter {
        category: Some("waveplate".into()),
        ..Default::default()
    };
    assert_eq!(parts(&q), ["QWP-254-633"]);
    let q = LensFilter {
        spec: "extinction_ratio>=1000 wavelength_nm=650".into(),
        ..Default::default()
    };
    assert_eq!(parts(&q), ["PBS-127", "POL-254"]);
    let q = LensFilter {
        text: "dielectric".into(),
        ..Default::default()
    };
    assert_eq!(parts(&q), ["PM-254"]);
    assert!(parse_spec_filters("efl>=x").is_err());
    let bs = row("BS-127");
    assert_eq!(bs.url(), "https://example.com/lb/bs-127");
    assert_eq!(bs.category, "splitter");
    assert!(
        bs.spec_summary().starts_with("50:50, 400–700 nm"),
        "{}",
        bs.spec_summary()
    );
    assert_eq!(row("PM-254").url(), "https://example.com/lb/PM-254");
    let dir = std::env::temp_dir().join(format!("lensbench-gui-parts-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("combo.json");
    for parts in [
        vec!["SL-254-50", "BS-127"],
        vec!["SL-254-50", "BSP-254"],
        vec!["SL-254-50", "PM-254"],
        vec!["CM-254-100"],
    ] {
        // 空の文書（前の絞りの径 5）の後ろへ順に足す
        let mut d = ComboDoc::default();
        for p in &parts {
            let (q, air, lock) = pick_from(&row(p));
            let at = d.view().len();
            d.apply_cat(lensbench_gui_model::catalog::CatEdit::Fig {
                edits: vec![lensbench_docedit::fig_edit::FigEdit::Insert {
                    at,
                    pick: Box::new(q),
                    air,
                    split: false,
                    lock,
                }],
                refocus: false,
            });
        }
        let pr = d.project_now();
        let b = pr["blocks"].as_array().unwrap();
        if parts[1..].contains(&"BSP-254") {
            // 中身は品から引く（ブロックは出どころだけ）
            let bs = b.iter().find(|x| x["type"] == "splitter").unwrap();
            assert_eq!(bs["source"]["catalog"]["part"], "BSP-254");
            assert!(bs.get("form").is_none(), "{bs}");
        }
        if parts[0] == "SL-254-50" {
            // 登録されたカタログの品は `catalog` の形（最後に読んだ登録されたカタログはほかの試験と共有なので、
            // ファイルの項目の形も認める。決め方は pick の試験で見る）
            assert!(b.iter().any(|x| x["type"] == "import"
                && (x["source"]["catalog"]["part"] == "SL-254-50"
                    || x["source"]["user"]["item"] == "SL-254-50")));
        }
        lensbench_core::vfs::write(&f, pr.to_string()).unwrap();
        // serve の load は系を差し替える（ほかのテストと並ぶ）ので、系を変えない下書きの断面で確かめる
        let lay = lensbench_engine::Session::new()
            .preview_layout(
                &json!({ "file": f.display().to_string(), "glass_dirs": [glass], "lens_catalogs": [lbp] }),
                &json!({}),
            )
            .unwrap_or_else(|e| panic!("{parts:?}: {e}"));
        assert!(!lay["solids"].as_array().unwrap().is_empty(), "{parts:?}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// 負の単レンズのプレビューは、集まる光を入れて平行光で出し、絞りは玉の前
#[test]
fn negative_singlet_preview_exits_parallel() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let glass = root.join("tests/glass").display().to_string();
    let lb = root.join("examples/lenses/LB").display().to_string();
    let sv = lensbench_engine::Session::new();
    let call = |m: &str, p: Value| sv.call(m, &p, Some(1));
    let l = parse_full(
        &call(
            "lenses",
            json!({ "lens_catalogs": [lb.clone()], "glass_dirs": [glass.clone()] }),
        )
        .unwrap(),
    );
    let dir = std::env::temp_dir().join(format!("lensbench-gui-negprev-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.json");
    for part in ["BCC-32", "PCX-100", "ACH-45"] {
        let r = l.iter().find(|x| x.part == part).unwrap();
        let p = preview_project(r);
        let neg = part == "BCC-32";
        // 負の単レンズだけ、集まる光（有限の物体距離）を入れる
        assert_eq!(p["object_distance"].is_number(), neg, "{part}: {p}");
        lensbench_core::vfs::write(&f, p.to_string()).unwrap();
        let mut lay = crate::combo::LayoutData::parse(
            &lensbench_engine::Session::new().preview_layout(
                &json!({ "file": f.display().to_string(), "glass_dirs": [glass.clone()], "lens_catalogs": [lb.clone()] }),
                &json!({}),
            )
            .unwrap_or_else(|e| panic!("{part}: {e}")),
        );
        assert!(!lay.solids.is_empty() && !lay.rays.is_empty(), "{part}");
        lay.virtual_object_from_front();
        // 光線は玉の前から始まる
        assert!(
            !neg || lay.rays.iter().all(|(_, p)| p[0][0] < -1.0),
            "{part}"
        );
        // 縁の光線の最後の区間の傾き
        let slope = |pts: &[[f64; 2]]| {
            let a = pts[pts.len() - 2];
            let b = pts[pts.len() - 1];
            (b[1] - a[1]) / (b[0] - a[0])
        };
        // 軸上の視野の光線
        let max = lay
            .rays
            .iter()
            .filter(|(c, _)| *c == 1)
            .map(|(_, p)| slope(p).abs())
            .fold(0.0, f64::max);
        if neg {
            // 平行に近い（前側焦点は近似の位置、縁の光線は球面収差の分だけ開く）。入る光の傾きの 1/4 未満
            let first = |pts: &[[f64; 2]]| (pts[1][1] - pts[0][1]) / (pts[1][0] - pts[0][0]);
            let max_in = lay
                .rays
                .iter()
                .map(|(_, p)| first(p).abs())
                .fold(0.0, f64::max);
            assert!(max < 0.1 * max_in, "{part}: {max} / {max_in}");
            // 絞りは玉の前
            let stop = lay.stop.unwrap();
            let lens_first = lay.solids[0].surfaces[0];
            assert!(stop < lens_first, "{part}: stop {stop} {:?}", lay.blocks);
        } else {
            assert!(max > 0.02, "{part}: {max}");
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}
