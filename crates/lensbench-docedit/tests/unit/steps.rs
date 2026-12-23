//! `lensbench_docedit::steps` の試験: 元に戻す段の名前

use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::steps::{describe_docs, Step};
use lensbench_project::Project;
use serde_json::{json, Value};

/// 自作の玉のブロック（両凸 R50・N-BK7）
fn lens(id: &str) -> Value {
    json!({"type": "lens", "id": id, "source": {"surfaces": [
        {"radius": 50.0, "semi": 12.7, "t": 4.0, "medium": "N-BK7"},
        {"radius": -50.0, "semi": 12.7}]}})
}

/// 前の絞りと玉 L1・L2（後の空気は 1 mm）
fn sample() -> Value {
    let v = json!({
        "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}],
        "primary": 2,
        "aperture": {"type": "epd", "value": 5.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0], [0.0, 1.0], [0.0, 2.0]]},
        "blocks": [{"type": "stop", "semi": 2.5}, {"type": "air", "t": 5.0},
            lens("L1"), {"type": "air", "t": 1.0}, lens("L2"), {"type": "air", "t": 1.0}],
    });
    let p = lensbench_docedit::doc_open::open(&v, "/".as_ref()).unwrap();
    serde_json::to_value(p).unwrap()
}

/// 文書 a（見え方 va）から b（vb）への段
fn describe(a: &Value, va: &GuiView, b: &Value, vb: &GuiView, kind: Option<&str>) -> Step {
    let side = |v: &Value, view: &GuiView| {
        let p: Project = serde_json::from_value(v.clone()).unwrap();
        let rows = DocView::build(&p, None, view);
        (p, rows)
    };
    let ((pa, ra), (pb, rb)) = (side(a, va), side(b, vb));
    describe_docs([Some(&pa), Some(&pb)], [&ra, &rb], kind)
}

/// 段の名前: 系の値・要素の値・面の上書きは「何: 前 → 後」、変わった所が多いと「ほか N か所」、操作の種類を頭に
#[test]
fn steps_name_what_changed() {
    let v0 = GuiView::default();
    let d = |a: &Value, b: &Value, kind| describe(a, &v0, b, &v0, kind);
    let a = sample();
    let mut b = a.clone();
    b["wavelengths"][0]["um"] = json!(0.6563);
    let s = d(&a, &b, None);
    assert!(
        s.title.contains("Wavelength 1") && s.title.contains("→ 0.6563"),
        "{s:?}"
    );
    let mut b = a.clone();
    b["blocks"][5]["t"] = json!(12.5);
    let s = d(&a, &b, Some("Optimize"));
    assert!(s.title.starts_with("Optimize: Element 2 ("), "{s:?}");
    assert!(
        s.title.ends_with("air: 1 → 12.5") || s.title.contains("→ 12.5"),
        "{s:?}"
    );
    // 面の上書き（面の表・マルチコンフィグの表の面の行）
    let mut b = a.clone();
    b["blocks"][2]["surface_edits"] = json!([{"surface": 0, "set": {"t": 6.0}}]);
    let s = d(&a, &b, None);
    assert!(s.title.contains("surface 1 thickness: — → 6"), "{s:?}");
    let mut c = b.clone();
    c["blocks"][2]["surface_edits"][0]["set"]["t"] = json!(7.0);
    let s = d(&b, &c, None);
    assert!(s.title.contains("surface 1 thickness: 6 → 7"), "{s:?}");
    // 群の中の要素も、群をまたいで数えた要素の番号で
    let mut g = a.clone();
    let bl = g["blocks"].as_array().unwrap().clone();
    g["blocks"] = json!([bl[0], bl[1], {"type": "group", "id": "G1",
        "blocks": [bl[2], bl[3], bl[4]]}, bl[5]]);
    let mut h = g.clone();
    h["blocks"][2]["blocks"][2]["surface_edits"] = json!([{"surface": 0, "set": {"t": 6.0}}]);
    let s = d(&g, &h, None);
    assert!(
        s.title.starts_with("Element 2 (") && s.title.contains("surface 1 thickness: — → 6"),
        "{s:?}"
    );
    // 多くの所: 1 行目＋ほか、中身は全部
    let mut b = a.clone();
    b["wavelengths"][0]["um"] = json!(0.5);
    b["fields"]["points"][1][1] = json!(9.0);
    b["aperture"]["value"] = json!(3.0);
    let s = d(&a, &b, None);
    assert_eq!(s.details.len(), 3, "{s:?}");
    assert!(s.title.contains("2 more"), "{s:?}");
    assert!(s.tip().lines().count() == 4);
    // ロックだけ変えたら、その要素の変更
    let mut v1 = GuiView::default();
    v1.set_lock("L2", true, false);
    assert!(describe(&a, &v0, &a, &v1, None)
        .title
        .starts_with("Change element 2 ("));
    // 要素の追加・削除は今までの名前
    let mut b = a.clone();
    b["blocks"]
        .as_array_mut()
        .unwrap()
        .extend([lens("L3"), json!({"type": "air", "t": 1.0})]);
    assert!(d(&a, &b, None).title.starts_with("Add element"));
    assert!(Step::new("x", Vec::new()).age().contains('s'));
}
