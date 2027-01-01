//! ブロックの面の値の上書き（ブロックの surface_edits。GUI の面の表）

use lensbench_core::System;
use lensbench_project::{expand, Env, ExpandOpts, Project};
use serde_json::json;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root().join("tests/refs"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

fn project(place: &str, edits: &str) -> lensbench_core::Result<lensbench_core::System> {
    let txt = format!(
        r#"{{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{{"um": 0.5875618}}],
        "aperture": {{"type": "epd", "value": 5}},
        "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 2}},
          {{"type": "lens", "id": "L1", {place} "source": {{"surfaces": [
            {{ "radius": 50, "t": 4, "medium": "N-BK7", "semi": 10 }}, {{"radius": -50, "semi": 10}}]}}}},
          {{"type": "air", "t": 30}}] }}"#
    );
    let txt = crate::put(&txt, "surface_edits", &[("L1", edits)]);
    expand(&Project::from_json(&txt)?, &env(), &ExpandOpts::default())
        .map_err(lensbench_core::Error::from)
        .map(|x| x.system)
}

#[test]
fn edits_count_surfaces_without_coordinate_breaks() {
    let edits = r#"[{"surface": 1, "set": {"radius": -40, "semi": 8}},
                    {"surface": 0, "set": {"medium": "F2"}}]"#;
    for place in ["", r#""decenter": [0, 0.5],"#] {
        let s = project(place, edits).unwrap();
        let lens: Vec<usize> = (0..s.surfaces.len())
            .filter(|&j| s.surfaces[j].mat == "F2")
            .collect();
        assert_eq!(lens.len(), 1, "{place}");
        let j = lens[0];
        assert!((s.surfaces[j].c - 1.0 / 50.0).abs() < 1e-15);
        assert!((s.surfaces[j + 1].c + 1.0 / 40.0).abs() < 1e-15, "{place}");
        assert_eq!(s.surfaces[j + 1].semi, 8.0);
    }
    // 無ければ上書きなしと同じ
    let a = project("", "[]").unwrap();
    assert!(a.surfaces.iter().any(|d| d.mat == "N-BK7"));
}

/// モデルガラスの数だけの上書きは、ほかの数を面の媒質のままにする。同じ上書きで媒質も替えれば、替えた後の媒質の数。
/// モデルガラスでない面では誤り
#[test]
fn model_glass_numbers_are_set_one_at_a_time() {
    let mat = |edits: &str| {
        let s = project("", edits).unwrap();
        s.surfaces[2].mat.name()
    };
    let model = r#""medium": {"n": 1.6, "v": 40, "dpgf": 0.01}"#;
    let one = |set: &str| format!(r#"[{{"surface": 0, "set": {{{set}}}}}]"#);
    assert_eq!(mat(&one(model)), "1.6,40,0.01");
    assert_eq!(mat(&one(&format!(r#""nd": 1.7, {model}"#))), "1.7,40,0.01");
    let two = format!(
        r#"[{{"surface": 0, "set": {{{model}}}}}, {{"surface": 0, "set": {{"vd": 50, "dpgf": 0}}}}]"#
    );
    assert_eq!(mat(&two), "1.6,50");
    let e = project("", &one(r#""nd": 1.7"#)).unwrap_err().to_string();
    assert!(
        e.contains("needs a model glass") && e.contains("N-BK7"),
        "{e}"
    );
}

/// 上書きの媒質にも、文書のガラスカタログに無いガラスを `名前@カタログ` で書ける（面の並びの媒質と同じ）。引けない名前は誤り
#[test]
fn medium_edits_take_a_glass_with_its_catalog() {
    let s = project("", r#"[{"surface": 0, "set": {"medium": "S-FSL5@OHARA"}}]"#).unwrap();
    let j = (s.surfaces.iter())
        .position(|d| d.mat == "S-FSL5@OHARA")
        .unwrap();
    let n = s.surface_medium_index_at(j, &[0.5875618]).unwrap().unwrap()[0];
    assert!((n - 1.48749).abs() < 1e-4, "{n}");
    // 文書のカタログのガラスにカタログを付けても同じガラス
    let index = |m: &str| {
        let e = format!(r#"[{{"surface": 0, "set": {{"medium": "{m}"}}}}]"#);
        let s = project("", &e).unwrap();
        let j = s.surfaces.iter().position(|d| d.mat == m).unwrap();
        s.surface_medium_index_at(j, &[0.5]).unwrap().unwrap()[0]
    };
    assert_eq!(index("F2@SCHOTT"), index("F2"));
    let e = project("", r#"[{"surface": 0, "set": {"medium": "F2@OHARA"}}]"#).unwrap_err();
    assert!(e.to_string().contains("no glass F2@OHARA"), "{e}");
}

#[test]
fn bad_edits_are_errors() {
    let e = project("", r#"[{"surface": 2, "set": {"radius": 1}}]"#).unwrap_err();
    assert!(e.message().unwrap_or_default().contains("surface 2"), "{e}");
    let e = project("", r#"[{"surface": 0, "set": {"zz": 1}}]"#).unwrap_err();
    assert!(e.message().unwrap_or_default().contains("zz"), "{e}");
}

/// 鏡の back で往復するブロック: 1 つの上書きが往路と復路の同じ面に当たる（復路は逆の順、厚さは符号が逆）
#[test]
fn edits_apply_to_both_passes() {
    let txt = |edits: &str| {
        let t = r#"{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 5},
            "blocks": [{"type": "stop", "semi": 2.5}, {"type": "air", "t": 2},
              {"type": "lens", "id": "L1", "source": {"surfaces": [
                { "radius": 50, "t": 4, "medium": "N-BK7", "semi": 10 }, { "radius": -30, "t": 2, "medium": "F2", "semi": 9 },
                {"radius": -80, "semi": 8}]}},
              {"type": "air", "t": 10}, {"type": "mirror", "id": "M1", "back": true, "surface": { "semi": 12 } }, {"type": "air", "t": 20}] }"#;
        crate::put(t, "surface_edits", &[("L1", edits)])
    };
    let run = |edits: &str| {
        expand(
            &Project::from_json(&txt(edits)).unwrap(),
            &env(),
            &ExpandOpts::default(),
        )
        .map(|x| x.system)
    };
    let a = run("[]").unwrap();
    // 往路 2 3 4、鏡 5、復路 6 7 8（4 3 2 の順）
    assert_eq!(a.surfaces[7].c, a.surfaces[3].c);
    let s = run(r#"[{"surface": 1, "set": {"radius": -25, "semi": 7}},
            {"surface": 0, "set": {"t": 5, "medium": "F2"}}]"#)
    .unwrap();
    for j in [3, 7] {
        assert!((s.surfaces[j].c + 1.0 / 25.0).abs() < 1e-15, "面 {j}");
        assert_eq!(s.surfaces[j].semi, 7.0, "面 {j}");
    }
    assert_eq!(s.surfaces[2].t, 5.0);
    assert_eq!(s.surfaces[7].t, -5.0);
    assert_eq!(s.surfaces[2].mat, "F2");
    assert_eq!(s.surfaces[7].mat, "F2");
    // 往路と復路で同じ玉: 復路の面は往路の面を逆にたどった値
    for (f, b) in [(2, 8), (3, 7), (4, 6)] {
        assert_eq!(s.surfaces[f].c, s.surfaces[b].c, "{f} {b}");
        assert_eq!(s.surfaces[f].semi, s.surfaces[b].semi, "{f} {b}");
    }
    // 最後の面の後はブロックの外
    let e = run(r#"[{"surface": 2, "set": {"t": 3}}]"#).unwrap_err();
    assert!(
        e.message().unwrap_or_default().contains("air block after"),
        "{e}"
    );
    // 面の前後の傾き偏心は復路で前後・向きが変わるので断る
    let e = run(r#"[{"surface": 0, "set": {"before": {"decenter": [0, 0.1]}}}]"#).unwrap_err();
    assert!(
        e.message()
            .unwrap_or_default()
            .contains("tilts and decenters"),
        "{e}"
    );
    // 面の値だけなら最後の面も変えられる
    let s = run(r#"[{"surface": 2, "set": {"semi": 6}}]"#).unwrap();
    assert_eq!((s.surfaces[4].semi, s.surfaces[6].semi), (6.0, 6.0));
}

/// 開口・非球面の係数も面の鍵で書け、書けない鍵（絞りなど）は読むときに誤り
#[test]
fn aperture_and_asphere_edits() {
    let s = project(
        "",
        r#"[{"surface": 0, "set": {"asph": [0, 1e-5], "aperture": {"type": "circular", "max": 6}}}]"#,
    )
    .unwrap();
    let j = s.surfaces.iter().position(|d| d.mat == "N-BK7").unwrap();
    assert_eq!(s.surfaces[j].asph(), vec![0.0, 1e-5]);
    assert!(matches!(
        s.surfaces[j].ap,
        lensbench_core::surface::Aperture::Circular { max, .. } if max == 6.0
    ));
    for bad in [
        r#"{"stop": true}"#,
        r#"{"r": 40}"#,
        r#"{"radius": 40, "c": 0.1}"#,
    ] {
        let e = project("", &format!(r#"[{{"surface": 0, "set": {bad}}}]"#)).unwrap_err();
        assert!(
            e.message().unwrap_or_default().contains("surface edit")
                || e.message().unwrap_or_default().contains("radius and c"),
            "{bad}: {e}"
        );
    }
    let e = project("", r#"[{"surface": 0, "coordinate_break": 0, "set": {}}]"#).unwrap_err();
    assert!(
        e.message().unwrap_or_default().contains("one of them"),
        "{e}"
    );
}

/// どの種類の開口も、上書きで書けば面に直接書いたのと同じになる（元の開口の種類によらない）
#[test]
fn every_aperture_kind_can_be_an_edit() {
    let kinds = [
        json!({"type": "circular", "min": 1, "max": 6, "dx": 1, "hole_dy": 2}),
        json!({"type": "obscuration", "max": 2, "dy": 1}),
        json!({"type": "rect", "hx": 4, "hy": 3, "dx": 1}),
        json!({"type": "ellipse", "hx": 4, "hy": 3, "dy": 1}),
        json!({"type": "spider", "width": 1, "arms": 3, "dx": 1}),
        json!({"type": "spider", "width": 0.5, "arms": 4}),
        json!({"type": "floating", "semi": 4}),
        json!({"type": "floating"}),
    ];
    // semi は面の行の半直径（None は自動）、set は上書き
    let system_of = |semi: Option<f64>, ap: Option<&serde_json::Value>, set: serde_json::Value| {
        let mut front = json!({"radius": 50, "t": 4, "medium": "N-BK7"});
        if let Some(x) = semi {
            front["semi"] = json!(x);
        }
        if let Some(a) = ap {
            front["aperture"] = a.clone();
        }
        let mut lens = json!({"type": "lens", "id": "L1",
            "source": {"surfaces": [front, {"radius": -50, "semi": 10}]}});
        if !set.is_null() {
            lens["surface_edits"] = json!([{"surface": 0, "set": set}]);
        }
        let doc = json!({"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 5},
            "blocks": [{"type": "stop", "semi": 2.5}, {"type": "air", "t": 2}, lens,
                {"type": "air", "t": 30}]});
        expand(
            &Project::from_json(&doc.to_string()).unwrap(),
            &env(),
            &ExpandOpts::default(),
        )
        .unwrap_or_else(|e| panic!("{ap:?}: {e}"))
        .system
    };
    let system = |ap: Option<&serde_json::Value>, edit: Option<&serde_json::Value>| {
        system_of(
            Some(10.0),
            ap,
            edit.map_or(json!(null), |a| json!({"aperture": a})),
        )
    };
    for to in &kinds {
        let want = system(Some(to), None);
        for from in std::iter::once(None).chain(kinds.iter().map(Some)) {
            let got = system(from, Some(to));
            assert_eq!(got.surfaces, want.surfaces, "{from:?} → {to}");
        }
    }
    // 半径を省いた浮動開口は面の半直径（一緒に書いた値、自動の値も）
    let fl = json!({"type": "floating"});
    let got = system_of(Some(10.0), None, json!({"semi": 6, "aperture": fl}));
    let want = system_of(Some(6.0), Some(&fl), json!(null));
    assert_eq!(got.surfaces, want.surfaces);
    let got = system_of(None, None, json!({"aperture": fl}));
    let want = system_of(None, Some(&fl), json!(null));
    assert_eq!(got.surfaces, want.surfaces);
}

/// 面の種類を変える上書き: 形は shape、偶数次非球面は空の asph、paraxial・jones は値の無い action。
/// 系の面の値の名前（type）から書いて読み直しても同じ種類になる
#[test]
fn surface_type_edits() {
    use lensbench_core::surface::SurfType as T;
    use lensbench_project::surface_edit::{fields_to_set, set_to_fields, Signs};
    let first = |set: &str| {
        let s = project("", &format!(r#"[{{"surface": 0, "set": {set}}}]"#)).unwrap();
        let j = s.surfaces.iter().position(|d| d.mat == "N-BK7").unwrap();
        s.surfaces[j].typ()
    };
    assert_eq!(first(r#"{"asph": []}"#), T::EvenAsph);
    assert_eq!(
        first(r#"{"shape": "toroid", "toroid": {"radius_x": 30}}"#),
        T::Toroidal
    );
    assert_eq!(first(r#"{"shape": "odd_asphere"}"#), T::OddAsph);
    assert!(project("", r#"[{"surface": 0, "set": {"shape": "cube"}}]"#).is_err());
    for t in [
        "EVENASPH", "TOROIDAL", "STANDARD", "PARAXIAL", "JONESMAT", "IRREGULA",
    ] {
        let f: serde_json::Map<String, serde_json::Value> =
            [("type".to_string(), serde_json::json!(t))]
                .into_iter()
                .collect();
        let set = fields_to_set(&f, false, Signs::SAME).unwrap();
        assert_eq!(
            set_to_fields(&set, false, Signs::SAME).unwrap(),
            f,
            "{t}: {set:?}"
        );
    }
    // 係数を消すのは null、空の asph は種類
    let f: serde_json::Map<String, serde_json::Value> =
        [("asph".to_string(), serde_json::json!([]))]
            .into_iter()
            .collect();
    assert_eq!(
        fields_to_set(&f, false, Signs::SAME).unwrap()["asph"],
        serde_json::Value::Null
    );
}

/// OFF・空気で残す群の中のブロックの上書きは、後ろの別のブロックの面に当たらない（範囲の記録を巻き戻す）。
/// 系に無いブロックの上書きは当てず、注意も出さない
#[test]
fn off_air_group_does_not_leak_spans() {
    let txt = |edits: &str| {
        let t = r#"{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 5},
            "blocks": [{"type": "stop", "semi": 2.5}, {"type": "air", "t": 10},
              {"type": "group", "id": "G", "on": false, "off": "air", "blocks": [
                {"type": "lens", "id": "L1", "source": {"surfaces": [
                  { "radius": 50, "t": 4, "medium": "N-BK7", "semi": 6 }, {"radius": -50, "semi": 6}]}},
                {"type": "air", "id": "d1", "t": 3},
                {"type": "lens", "id": "L1b", "source": {"surfaces": [
                  { "radius": 40, "t": 3, "medium": "N-BK7", "semi": 6 }, {"radius": -40, "semi": 6}]}}]},
              {"type": "air", "t": 5},
              {"type": "lens", "id": "L2", "source": {"surfaces": [
                { "radius": 60, "t": 4, "medium": "N-BK7", "semi": 6 }, {"radius": -60, "semi": 6}]}},
              {"type": "air", "t": 60}] }"#;
        crate::put(t, "surface_edits", &[("L1", edits)])
    };
    let run = |e: &str| {
        expand(
            &Project::from_json(&txt(e)).unwrap(),
            &env(),
            &ExpandOpts::default(),
        )
        .map(|x| (x.system, x.notes))
        .unwrap()
    };
    let (a, _) = run("[]");
    let (b, warn) = run(r#"[{"surface": 0, "set": {"semi": 2.5}}]"#);
    assert_eq!(a.surfaces.len(), b.surfaces.len());
    for (x, y) in a.surfaces.iter().zip(&b.surfaces) {
        assert_eq!(x.semi, y.semi);
    }
    assert!(warn.is_empty(), "{warn:?}");
    // 群の長さ（4 + 3 + 3 = 10）は空気で残る: L2 の前面は 10 + 10 + 5 = 25 の位置
    let z: f64 = a.surfaces[1..a.surfaces.len() - 3]
        .iter()
        .map(|d| d.t)
        .sum();
    assert!((z - 25.0).abs() < 1e-12, "{z}");
}

/// 鏡の後の玉の上書きは、玉の中身を書き換えたのと同じ系になる（値はブロックを光が進む向きの符号。曲率・非球面・
/// 厚さの符号は展開が付ける）
#[test]
fn edits_after_a_mirror_use_the_block_sign() {
    let sys = |front: &str, edits: &str| {
        let txt = format!(
            r#"{{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{{"um": 0.5875618}}],
            "aperture": {{"type": "epd", "value": 5}},
            "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 20}},
              {{"type": "mirror", "id": "M", "fold": [45, 0], "surface": {{ "semi": 10 }} }}, {{"type": "air", "t": 20}},
              {{"type": "lens", "id": "L1", "source": {{"surfaces": [
                {{ {front}, "medium": "N-BK7", "semi": 10 }}, {{"radius": -50, "semi": 10}}]}}}},
              {{"type": "air", "t": 30}}] }}"#
        );
        let txt = crate::put(&txt, "surface_edits", &[("L1", edits)]);
        expand(
            &Project::from_json(&txt).unwrap(),
            &env(),
            &ExpandOpts::default(),
        )
        .unwrap()
        .system
    };
    let want = sys(r#""radius": 40, "asph": [0, 2e-6], "t": 6"#, "[]");
    let got = sys(
        r#""radius": 50, "t": 4"#,
        r#"[{"surface": 0, "set": {"radius": 40, "asph": [0, 2e-6], "t": 6}}]"#,
    );
    let j = want.surfaces.iter().position(|d| d.mat == "N-BK7").unwrap();
    assert!(
        want.surfaces[j].c < 0.0,
        "the lens after the mirror is flipped"
    );
    assert_eq!(got.surfaces[j].c, want.surfaces[j].c);
    assert_eq!(got.surfaces[j].t, want.surfaces[j].t);
    assert_eq!(got.surfaces[j].asph(), want.surfaces[j].asph());
}

/// 2 つの系の面の厚さ・座標ブレークの値が同じ（傾けた玉の置き方の戻りを比べる）
fn same_layout(a: &lensbench_core::System, b: &lensbench_core::System, what: &str) {
    use lensbench_core::surface::Form;
    assert_eq!(a.surfaces.len(), b.surfaces.len(), "{what}");
    for (j, (x, y)) in a.surfaces.iter().zip(&b.surfaces).enumerate() {
        if x.t.is_finite() || y.t.is_finite() {
            assert!(
                (x.t - y.t).abs() < 1e-12,
                "{what}: 面 {j} の厚さ {} {}",
                x.t,
                y.t
            );
        }
        if let (Form::CoordBrk { cb: p, .. }, Form::CoordBrk { cb: q, .. }) = (&x.form, &y.form) {
            for k in 0..5 {
                assert!(
                    (p[k] - q[k]).abs() < 1e-12,
                    "{what}: 面 {j} の座標ブレーク {p:?} {q:?}"
                );
            }
        }
    }
}

/// 傾け・偏心した玉の厚さの上書きは、中身を書き換えた玉と同じ所へ戻る（置き方は上書きの後の長さで）
#[test]
fn tilted_block_thickness_edit_matches_rewritten_contents() {
    let place = r#""decenter": [0.3, -0.2], "tilt": [5, -3, 10],"#;
    let edited = project(place, r#"[{"surface": 0, "set": {"t": 6}}]"#).unwrap();
    let txt = r#"{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 5},
        "blocks": [{"type": "stop", "semi": 2.5}, {"type": "air", "t": 2},
          {"type": "lens", "id": "L1", "decenter": [0.3, -0.2], "tilt": [5, -3, 10], "source": {"surfaces": [
            { "radius": 50, "t": 6, "medium": "N-BK7", "semi": 10 }, {"radius": -50, "semi": 10}]}},
          {"type": "air", "t": 30}] }"#;
    let rewritten = expand(
        &Project::from_json(txt).unwrap(),
        &env(),
        &ExpandOpts::default(),
    )
    .unwrap()
    .system;
    same_layout(&edited, &rewritten, "往路");
    // 上書きの無い玉とは違う（戻りが動いた）
    let plain = project(place, "[]").unwrap();
    assert!(plain
        .surfaces
        .iter()
        .zip(&edited.surfaces)
        .any(|(a, b)| (a.t - b.t).abs() > 1e-6));
}

/// 鏡の back で往復する傾けた玉: 往路・復路とも中身を書き換えた玉と同じ
#[test]
fn tilted_round_trip_thickness_edit_matches_rewritten_contents() {
    let txt = |t: f64| {
        format!(
            r#"{{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{{"um": 0.5875618}}],
            "aperture": {{"type": "epd", "value": 5}},
            "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 2}},
              {{"type": "lens", "id": "L1", "decenter": [0.2, 0.1], "tilt": [4, 2, 0], "source": {{"surfaces": [
                {{ "radius": 50, "t": {t}, "medium": "N-BK7", "semi": 10 }}, {{ "radius": -30, "t": 2, "medium": "F2", "semi": 9 }},
                {{"radius": -80, "semi": 8}}]}}}},
              {{"type": "air", "t": 10}}, {{"type": "mirror", "id": "M1", "back": true, "surface": {{ "semi": 12 }} }}, {{"type": "air", "t": 20}}] }}"#
        )
    };
    let run = |txt: &str| {
        expand(
            &Project::from_json(txt).unwrap(),
            &env(),
            &ExpandOpts::default(),
        )
        .unwrap()
        .system
    };
    let edited = run(&crate::put(
        &txt(4.0),
        "surface_edits",
        &[("L1", r#"[{"surface": 0, "set": {"t": 7}}]"#)],
    ));
    same_layout(&edited, &run(&txt(7.0)), "往復");
}

/// 中身の書き方 inner（`{T}` を厚さに）を、厚さ t で書いた系と、厚さ 4 で書いて L1 の面 0 の厚さを t に上書きした系
fn edited_and_rewritten(inner: &str, t: f64) -> (lensbench_core::System, lensbench_core::System) {
    let txt = |t: f64| {
        format!(
            r#"{{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{{"um": 0.5875618}}],
            "aperture": {{"type": "epd", "value": 5}},
            "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 2}}, {inner}, {{"type": "air", "t": 30}}] }}"#,
            inner = inner.replace("{T}", &t.to_string())
        )
    };
    let run = |txt: &str| {
        expand(
            &Project::from_json(txt).unwrap(),
            &env(),
            &ExpandOpts::default(),
        )
        .unwrap()
        .system
    };
    let edited = run(&crate::put(
        &txt(4.0),
        "surface_edits",
        &[("L1", &format!(r#"[{{"surface": 0, "set": {{"t": {t}}}}}]"#))],
    ));
    (edited, run(&txt(t)))
}

/// 傾けた群の中の傾けた玉（群の最後・途中）: 内の戻りの厚さは群の戻りへ回り、上書きでも同じ
#[test]
fn tilted_lens_in_a_tilted_group_thickness_edit_matches_rewritten_contents() {
    let lens = r#"{"type": "lens", "id": "L1", "decenter": [0.3, -0.2], "tilt": [5, -3, 10], "source": {"surfaces": [
        { "radius": 50, "t": {T}, "medium": "N-BK7", "semi": 10 }, {"radius": -50, "semi": 10}]}}"#;
    let last = format!(
        r#"{{"type": "group", "id": "G", "decenter": [0.1, 0.3], "tilt": [2, 1, 0], "blocks": [{{"type": "air", "t": 1}}, {lens}]}}"#
    );
    let mid = format!(
        r#"{{"type": "group", "id": "G", "decenter": [0.1, 0.3], "tilt": [2, 1, 0], "blocks": [{{"type": "air", "t": 1}}, {lens}, {{"type": "air", "t": 3}}]}}"#
    );
    for (what, inner) in [("群の最後", &last), ("群の途中", &mid)] {
        let (a, b) = edited_and_rewritten(inner, 7.0);
        same_layout(&a, &b, what);
    }
}

/// 面の並びの最後の面の厚さ（後の空気）の上書きも、書き換えた系と同じ（0 にしても）。玉の最後の面の厚さは
/// 使わないので上書きは誤り
#[test]
fn last_face_thickness_edits_of_tilted_blocks() {
    let surfs = |t: &str| {
        format!(
            r#"{{"type": "surfaces", "id": "L1", "tilt": [4, 0, 0], "surfaces": [
            {{ "radius": 50, "t": 4, "semi": 10 }}, {{"radius": -50, "semi": 10, "t": {t}}}]}}"#
        )
    };
    for t in [3.0, 0.0] {
        let txt = |inner: &str| {
            format!(
                r#"{{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{{"um": 0.5875618}}],
                "aperture": {{"type": "epd", "value": 5}},
                "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 2}}, {inner}, {{"type": "air", "t": 30}}] }}"#
            )
        };
        let run = |txt: &str| {
            expand(
                &Project::from_json(txt).unwrap(),
                &env(),
                &ExpandOpts::default(),
            )
            .unwrap()
            .system
        };
        let edited = run(&crate::put(
            &txt(&surfs("1.5")),
            "surface_edits",
            &[("L1", &format!(r#"[{{"surface": 1, "set": {{"t": {t}}}}}]"#))],
        ));
        same_layout(&edited, &run(&txt(&surfs(&t.to_string()))), "面の並び");
    }
    let e = project(
        r#""tilt": [5, 0, 0],"#,
        r#"[{"surface": 1, "set": {"t": 3}}]"#,
    )
    .unwrap_err();
    assert!(
        e.message()
            .unwrap_or_default()
            .contains("last surface of a lens"),
        "{e}"
    );
}

/// 上書きの媒質は、屈折率の数・モデルガラスでも書ける（前は数がガラスの名前として読まれ、見つからない誤りになった）
#[test]
fn medium_edits_take_an_index() {
    use lensbench_core::material::Material;
    for (medium, want) in [
        ("1.6", Material::Index(1.6)),
        (r#"{"n": 1.6}"#, Material::Index(1.6)),
        (
            r#"{"n": 1.6, "v": 50}"#,
            Material::Model {
                nd: 1.6,
                vd: 50.0,
                dpgf: 0.0,
            },
        ),
    ] {
        let edits = format!(r#"[{{"surface": 0, "set": {{"medium": {medium}}}}}]"#);
        let s = project("", &edits).unwrap_or_else(|e| panic!("{medium}: {e}"));
        assert!(s.surfaces.iter().any(|d| d.mat == want), "{medium}");
    }
}

/// 往復する群 G の中身 inner を書いた系（前に絞り、後ろに after）。edits は G の `surface_edits`
fn round_trip_group(inner: &str, edits: &str, after: &str) -> lensbench_core::Result<System> {
    let txt = format!(
        r#"{{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{{"um": 0.5875618}}],
        "aperture": {{"type": "epd", "value": 5}},
        "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 2}},
          {{"type": "group", "id": "G", "surface_edits": {edits}, "blocks": [{inner}]}}, {after}] }}"#
    );
    expand(
        &Project::from_json(&txt).unwrap(),
        &env(),
        &ExpandOpts::default(),
    )
    .map_err(lensbench_core::Error::from)
    .map(|x| x.system)
}

/// 面の値（形・厚さ・媒質・半直径）と座標ブレークが同じ
fn same_surfaces(a: &System, b: &System, what: &str) {
    same_layout(a, b, what);
    for (j, (x, y)) in a.surfaces.iter().zip(&b.surfaces).enumerate() {
        assert!((x.c - y.c).abs() < 1e-15, "{what}: 面 {j} の曲率");
        assert_eq!(x.mat, y.mat, "{what}: 面 {j} の媒質");
        assert_eq!(x.semi, y.semi, "{what}: 面 {j} の半直径");
    }
}

/// 3 面の玉。t・radius・medium は面 0・1 の厚さ、面 1 の半径、面 0 の媒質
fn triplet(place: &str, t: [f64; 2], radius: f64, medium: &str) -> String {
    format!(
        r#"{{"type": "lens", {place} "source": {{"surfaces": [
            {{"radius": 50, "t": {}, "medium": "{medium}", "semi": 10}},
            {{"radius": {radius}, "t": {}, "medium": "F2", "semi": 9}}, {{"radius": -80, "semi": 8}}]}}}}"#,
        t[0], t[1]
    )
}

/// 最後が往路を戻るミラーの群の上書きは、中身を書き換えた群と同じ（玉・ミラーの偏心や傾き、入れ子の群でも）
#[test]
fn group_edits_reach_both_passes_when_the_group_ends_in_a_back_mirror() {
    let last = r#"{"type": "air", "t": 20}"#;
    let tilt = r#""decenter": [0.2, 0.1], "tilt": [4, 2, 0],"#;
    for (lens, mirror, group) in [
        ("", "", ""),
        (tilt, "", ""),
        ("", tilt, ""),
        ("", "", tilt),
        (tilt, tilt, tilt),
    ] {
        // 群の中の群に玉を入れたものも
        let inner = |t: [f64; 2], radius: f64, medium: &str, air: f64, semi: f64| {
            format!(
                r#"{{"type": "group", {group} "blocks": [{}]}}, {{"type": "air", "t": {air}}},
                {{"type": "mirror", {mirror} "back": true, "surface": {{"radius": -200, "semi": {semi}}}}}"#,
                triplet(lens, t, radius, medium)
            )
        };
        let base = inner([4.0, 2.0], -30.0, "N-BK7", 10.0, 12.0);
        let what = format!("玉 [{lens}] 鏡 [{mirror}] 群 [{group}]");
        let edited = round_trip_group(
            &base,
            r#"[{"surface": 0, "set": {"t": 5, "medium": "F2"}}, {"surface": 1, "set": {"radius": -25, "t": 3}},
                {"surface": 3, "set": {"semi": 11}}]"#,
            last,
        )
        .unwrap_or_else(|e| panic!("{what}: {e}"));
        let want = inner([5.0, 3.0], -25.0, "F2", 10.0, 11.0);
        same_surfaces(
            &edited,
            &round_trip_group(&want, "[]", last).unwrap(),
            &what,
        );
        // 玉とミラーの間: 往路は玉の最後の面の後、復路はミラーの後。傾けた置き方の玉では空気は戻りの座標ブレークに
        // あるが、面の厚さは傾けていないときと同じく、次の面までの間隔の全部
        let edited = round_trip_group(&base, r#"[{"surface": 2, "set": {"t": 7}}]"#, last).unwrap();
        let want = inner([4.0, 2.0], -30.0, "N-BK7", 7.0, 12.0);
        same_surfaces(
            &edited,
            &round_trip_group(&want, "[]", last).unwrap(),
            &what,
        );
        // 媒質は往路の面だけにあり、ミラーの後もそのまま続く
        let edited = round_trip_group(&base, r#"[{"surface": 2, "set": {"medium": "F2"}}]"#, last)
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        let want = base.replace(r#""t": 10}"#, r#""t": 10, "medium": "F2"}"#);
        same_surfaces(
            &edited,
            &round_trip_group(&want, "[]", last).unwrap(),
            &what,
        );
    }
}

/// 中の群が往路を戻るミラーで終わる群: 光は中の群を出て前の玉も戻り、復路の面は往路の番号
#[test]
fn group_edits_reach_the_return_through_an_inner_group() {
    let last = r#"{"type": "air", "t": 20}"#;
    let inner = |r1: f64, r2: f64, t: f64| {
        format!(
            r#"{}, {{"type": "air", "t": 6}}, {{"type": "group", "blocks": [{}, {{"type": "air", "t": 10}},
                {{"type": "mirror", "back": true, "surface": {{"semi": 12}}}}]}}"#,
            triplet("", [4.0, 2.0], r1, "N-BK7"),
            triplet("", [t, 2.0], r2, "N-BK7")
        )
    };
    let base = inner(-30.0, -35.0, 4.0);
    for (edits, want) in [
        (
            r#"[{"surface": 1, "set": {"radius": -20}}]"#,
            inner(-20.0, -35.0, 4.0),
        ),
        (
            r#"[{"surface": 4, "set": {"radius": -20}}]"#,
            inner(-30.0, -20.0, 4.0),
        ),
        (
            r#"[{"surface": 3, "set": {"t": 5}}]"#,
            inner(-30.0, -35.0, 5.0),
        ),
    ] {
        same_surfaces(
            &round_trip_group(&base, edits, last).unwrap(),
            &round_trip_group(&want, "[]", last).unwrap(),
            edits,
        );
    }
    // 復路の面の名前も往路の番号
    let s = round_trip_group(&base, "[]", last).unwrap();
    let mut back: Vec<(&str, f64)> = (s.surface_names.iter())
        .filter(|n| n.name.starts_with("G:") && n.name.ends_with(":back"))
        .map(|n| (n.name.as_str(), s.surfaces[n.surface].c))
        .collect();
    back.sort_by_key(|x| x.0);
    let want = [
        ("G:0:back", 1.0 / 50.0),
        ("G:1:back", -1.0 / 30.0),
        ("G:2:back", -1.0 / 80.0),
        ("G:3:back", 1.0 / 50.0),
        ("G:4:back", -1.0 / 35.0),
        ("G:5:back", -1.0 / 80.0),
    ];
    assert_eq!(back, want);
}

/// 往復する群の途中の間隔の上書き: 復路の間隔は、隣の玉を傾けても往路と同じだけ変わる
#[test]
fn gap_edits_next_to_a_tilted_lens_change_both_passes_alike() {
    let tilt = r#""decenter": [0.2, 0.1], "tilt": [4, 2, 0],"#;
    let last = r#"{"type": "air", "t": 10}, {"type": "mirror", "back": true, "surface": {"semi": 12}}, {"type": "air", "t": 20}"#;
    for place in ["", tilt] {
        let inner = |air: f64| {
            format!(
                r#"{}, {{"type": "air", "t": {air}}}, {}"#,
                triplet("", [4.0, 2.0], -30.0, "N-BK7"),
                triplet(place, [4.0, 2.0], -35.0, "N-BK7")
            )
        };
        same_surfaces(
            &round_trip_group(&inner(6.0), r#"[{"surface": 2, "set": {"t": 9}}]"#, last).unwrap(),
            &round_trip_group(&inner(9.0), "[]", last).unwrap(),
            &format!("後ろの玉 [{place}]"),
        );
    }
}

/// 傾けた群の最後の面の厚さを外の群で上書きすると、次の面までの間隔の全部（中の群の最後の空気と、群の後ろの空気）が
/// その値になる。往路と復路で同じだけ変わり、傾けていない群とも同じ
#[test]
fn trailing_air_edits_of_a_tilted_group_change_both_passes_alike() {
    let last = r#"{"type": "air", "t": 20}"#;
    for place in ["", r#""decenter": [0.2, 0.1], "tilt": [4, 2, 0],"#] {
        let inner = |air: f64, after: f64| {
            format!(
                r#"{{"type": "group", {place} "blocks": [{}, {{"type": "air", "t": {air}}}]}},
            {{"type": "air", "t": {after}}}, {{"type": "mirror", "back": true, "surface": {{"semi": 12}}}}"#,
                triplet("", [4.0, 2.0], -30.0, "N-BK7")
            )
        };
        same_surfaces(
            &round_trip_group(
                &inner(3.0, 10.0),
                r#"[{"surface": 2, "set": {"t": 8}}]"#,
                last,
            )
            .unwrap(),
            &round_trip_group(&inner(3.0, 5.0), "[]", last).unwrap(),
            &format!("群の最後の空気 [{place}]"),
        );
    }
}

/// 往路を戻るミラーの後ろの厚さは手前の間隔と同じ物なので、ミラーの面では変えられない（ミラーのブロックでも群でも）
#[test]
fn gap_edits_on_a_back_mirror_are_errors() {
    let last = r#"{"type": "air", "t": 20}"#;
    let inner = |own: &str| {
        format!(
            r#"{}, {{"type": "air", "t": 10}}, {{"type": "mirror", "back": true, "surface_edits": {own}, "surface": {{"semi": 12}}}}"#,
            triplet("", [4.0, 2.0], -30.0, "N-BK7")
        )
    };
    let t = |i: usize| format!(r#"[{{"surface": {i}, "set": {{"t": 7}}}}]"#);
    for (own, edits) in [("[]".to_string(), t(3)), (t(0), "[]".to_string())] {
        let e = round_trip_group(&inner(&own), &edits, last).unwrap_err();
        assert!(
            e.message()
                .unwrap_or_default()
                .contains("in front of the mirror"),
            "{e}"
        );
    }
}

/// 往路を戻るミラーの後に続く玉のある群は、番号の付かない面があるので断る（違う玉の面に当てない）
#[test]
fn group_edits_past_a_back_mirror_are_errors() {
    let inner = format!(
        r#"{}, {{"type": "air", "t": 10}}, {{"type": "mirror", "back": true, "surface": {{"semi": 12}}}},
        {{"type": "surfaces", "surfaces": [{{"radius": 60, "t": 1}}, {{"radius": 61, "t": 1}}, {{"radius": 62, "t": 1}}, {{"radius": 63}}]}}"#,
        triplet("", [4.0, 2.0], -30.0, "N-BK7")
    );
    let last = r#"{"type": "air", "t": 20}"#;
    round_trip_group(&inner, "[]", last).unwrap();
    let e = round_trip_group(&inner, r#"[{"surface": 1, "set": {"semi": 5}}]"#, last).unwrap_err();
    assert!(
        e.message().unwrap_or_default().contains("same direction"),
        "{e}"
    );
}

/// 反射は媒質ではない: 面の上書き・レンズの面・空気の媒質に MIRROR と書くと、直し方を出して断る（黙って反射に変えると、
/// 後ろの面が反射した向きに並ばない）。ミラーの媒質も変えられない
#[test]
fn mirror_is_not_a_medium() {
    let says = |r: lensbench_core::Result<System>, what: &str| {
        let e = r.expect_err(what).to_string();
        assert!(e.contains("mirror"), "{what}: {e}");
    };
    for i in [0, 1] {
        for m in ["MIRROR", "mirror"] {
            let e = format!(r#"[{{"surface": {i}, "set": {{"medium": "{m}"}}}}]"#);
            // どの面の上書きかが分かる
            let r = project("", &e);
            let why = r.as_ref().err().map(|x| x.to_string());
            assert!(
                why.is_some_and(|w| w.contains(&format!("surface {i}"))),
                "{e}"
            );
            says(r, &e);
        }
    }
    let blocks = |b: &str| {
        let txt = format!(
            r#"{{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{{"um": 0.5875618}}],
            "aperture": {{"type": "epd", "value": 5}},
            "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 20}}, {b},
              {{"type": "air", "t": 30}}] }}"#
        );
        expand(&Project::from_json(&txt)?, &env(), &ExpandOpts::default())
            .map_err(lensbench_core::Error::from)
            .map(|x| x.system)
    };
    let lens = |last: &str| {
        format!(
            r#"{{"type": "lens", "id": "L1", "source": {{"surfaces": [
            {{"radius": 50, "t": 4, "medium": "N-BK7"}}, {{"radius": -50{last}}}]}}}}"#
        )
    };
    assert!(blocks(&lens("")).is_ok());
    says(blocks(&lens(r#", "medium": "MIRROR""#)), "last surface");
    says(
        blocks(r#"{"type": "air", "t": 1, "medium": "MIRROR"}"#),
        "air",
    );
    let mirror = |edit: &str| {
        blocks(&format!(
            r#"{{"type": "mirror", "id": "M1", "surface": {{"radius": -100}}{edit}}}"#
        ))
    };
    assert!(mirror("").is_ok());
    for m in [r#""N-BK7""#, "null"] {
        let e = format!(r#", "surface_edits": [{{"surface": 0, "set": {{"medium": {m}}}}}]"#);
        says(mirror(&e), &e);
    }
}

/// Zernike の面にする上書き: 種類（shape）と係数・正規化半径（zernike）で、中身に書いた面と同じ系になる。別々の上書きに
/// 書いても同じで、後の上書きは書いた項目だけを変える。土台の曲率・コーニックは残る
#[test]
fn zernike_edits() {
    use lensbench_project::surface_edit::{fields_to_set, set_to_fields, Signs};
    use serde_json::{json, Map, Value};
    let face = |edits: &str| {
        let s = project("", edits)?;
        let j = s.surfaces.iter().position(|d| d.mat == "N-BK7").unwrap();
        Ok::<_, lensbench_core::Error>(format!("{:?}", s.surfaces[j]))
    };
    let shape = r#""shape": "zernike_fringe""#;
    let whole = face(&format!(
        r#"[{{"surface": 0, "set": {{"conic": -0.5, {shape},
             "zernike": {{"coef": [0, 0, 0, 1e-3, 2e-3], "norm": 9, "extrapolate": true}}}}}}]"#
    ))
    .unwrap();
    assert!(whole.contains("ZernikeFringe") && whole.contains("0.002"));
    let split = format!(
        r#"[{{"surface": 0, "set": {{{shape}}}}},
            {{"surface": 1, "set": {{"semi": 9}}}},
            {{"surface": 0, "set": {{"zernike": {{"coef": [1], "norm": 9, "extrapolate": true}}}}}},
            {{"surface": 0, "set": {{"conic": -0.5}}}},
            {{"surface": 0, "set": {{"zernike": {{"coef": [0, 0, 0, 1e-3, 2e-3]}}}}}}]"#
    );
    assert_eq!(face(&split).unwrap(), whole);
    // 正規化半径が無い・0・種類が違う・知らない項目は誤り
    for bad in [
        r#""shape": "zernike_standard", "zernike": {"norm": 0}"#,
        r#""zernike": {"coef": [1e-3], "norm": 9}"#,
        r#""shape": "zernike_standard", "zernike": {"norm": 9, "fringe": true}"#,
        r#""shape": "zernike_standard", "zernike": {"norm": 9, "coef": 1}"#,
    ] {
        let e = face(&format!(r#"[{{"surface": 0, "set": {{{bad}}}}}]"#));
        assert!(e.is_err(), "{bad}");
    }
    // 系の面の値の名前から書いて読み直す（鏡の後では係数だけの符号が変わる）
    let f = json!({"type": "SZERNSAG", "zern_coef": [0.0, 1e-3], "zern_norm": 8.0,
        "zern_extrapolate": true, "zern_dx": 0.5, "zern_dy": -0.5});
    let f: Map<String, Value> = f.as_object().unwrap().clone();
    const BACK: Signs = Signs {
        c: -1.0,
        ..Signs::SAME
    };
    let set = fields_to_set(&f, false, BACK).unwrap();
    assert_eq!(set["zernike"]["coef"], json!([0.0, -1e-3]));
    assert_eq!(set["zernike"]["dx"], 0.5);
    let back = set_to_fields(&set, false, BACK).unwrap();
    assert_eq!(json!(back), json!(f));
}

/// バイコーニック + XY 多項式の面: 中身に書いた面と、上書きで作った面が同じになる。後の上書きは書いた項目だけを変え、
/// 書き出した系を読み直しても同じ。鏡の後では曲率と項の符号が変わる
#[test]
fn biconic_xy_edits() {
    use lensbench_core::biconic::XSection;
    use lensbench_project::surface_edit::{fields_to_set, set_to_fields, Signs};
    use serde_json::{json, Map, Value};
    let face = |edits: &str| {
        let s = project("", edits)?;
        let j = s.surfaces.iter().position(|d| d.mat == "N-BK7").unwrap();
        Ok::<_, lensbench_core::Error>(s.surfaces[j].clone())
    };
    let shape = r#""shape": "biconic_xy""#;
    // x の断面・項を書かなければ円錐面のまま（x の向きも y の向きの値）
    let plain = face(&format!(r#"[{{"surface": 0, "set": {{{shape}}}}}]"#)).unwrap();
    assert!(plain.x_section().is_none() && plain.xy().is_none() && plain.c == 0.02);
    let whole = face(&format!(
        r#"[{{"surface": 0, "set": {{"conic": -0.5, {shape},
             "biconic": {{"radius_x": 40, "conic_x": 0.3}},
             "xy": {{"norm": 9, "terms": [[2, 0, 1e-3], [0, 1, -2e-3]]}}}}}}]"#
    ))
    .unwrap();
    assert_eq!(whole.x_section(), Some(XSection { c: 0.025, k: 0.3 }));
    assert_eq!(whole.xy().unwrap().get(0, 1), -2e-3);
    let split = format!(
        r#"[{{"surface": 0, "set": {{{shape}, "biconic": {{"cx": 0.1}}, "xy": {{"norm": 9, "terms": [[1, 1, 1]]}}}}}},
            {{"surface": 0, "set": {{"biconic": {{"conic_x": 0.3}}, "conic": -0.5}}}},
            {{"surface": 0, "set": {{"biconic": {{"radius_x": 40}}, "xy": {{"terms": [[0, 1, -2e-3], [2, 0, 1e-3]]}}}}}}]"#
    );
    assert_eq!(face(&split).unwrap(), whole);
    // null は既定へ
    let back = split.replace(
        r#"{"radius_x": 40}, "xy": {"terms": [[0, 1, -2e-3], [2, 0, 1e-3]]}"#,
        r#"null, "xy": null"#,
    );
    let back = face(&back).unwrap();
    assert!(back.x_section().is_none() && back.xy().unwrap().coef().is_empty());
    for bad in [
        r#""biconic": {"radius_x": 40}"#,
        r#""xy": {"norm": 9, "terms": [[1, 0, 1]]}"#,
        r#""shape": "biconic_xy", "biconic": {"radius_x": 40, "cx": 0.1}"#,
        r#""shape": "biconic_xy", "biconic": {"kx": 1}"#,
        r#""shape": "biconic_xy", "xy": {"norm": 0}"#,
        r#""shape": "biconic_xy", "xy": {"norm": 1, "terms": [[0, 0, 1]]}"#,
        r#""shape": "biconic_xy", "xy": {"coef": [1]}"#,
    ] {
        let e = face(&format!(r#"[{{"surface": 0, "set": {{{bad}}}}}]"#));
        assert!(e.is_err(), "{bad}");
    }
    // 系の面の値の名前から書いて読み直す
    let f = json!({"bic_cx": 0.02, "bic_free": true, "bic_kx": 0.5, "type": "BICONICXY",
        "xy_coef": [0.0, 1e-3, 2e-3], "xy_norm": 8.0});
    let f: Map<String, Value> = f.as_object().unwrap().clone();
    const BACK: Signs = Signs {
        c: -1.0,
        ..Signs::SAME
    };
    let set = fields_to_set(&f, false, BACK).unwrap();
    assert_eq!(set["biconic"], json!({"cx": -0.02, "conic_x": 0.5}));
    assert_eq!(set["xy"]["terms"], json!([[0, 1, -1e-3], [2, 0, -2e-3]]));
    let mut again = set_to_fields(&set, false, BACK).unwrap();
    again.insert("bic_free".into(), json!(true));
    assert_eq!(again, f);
    // y と同じ面の値は null（読む値は y の向きの値）
    let f = json!({"bic_cx": 0.02, "bic_free": false, "bic_kx": 0.5});
    let set = fields_to_set(f.as_object().unwrap(), false, Signs::SAME).unwrap();
    assert_eq!(json!(set), json!({"biconic": null}));
}

/// バイコーニック + XY 多項式の面を中身に書いたプロジェクトが、往復して同じ系になる（書き出した系のファイル・鏡の後の面）。
/// 種類に合わない欄は誤り
#[test]
fn biconic_xy_faces() {
    let load = |surface: &str| {
        let txt = format!(
            r#"{{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{{"um": 0.5875618}}],
            "aperture": {{"type": "epd", "value": 5}},
            "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 20}},
              {{"type": "mirror", "id": "M1", "surface": {{"radius": -100}}}}, {{"type": "air", "t": 9}},
              {{"type": "lens", "id": "L1", "source": {{"surfaces": [
                {{{surface}, "t": 4, "medium": "N-BK7", "semi": 8}}, {{"radius": -50, "semi": 8}}]}}}},
              {{"type": "air", "t": 30}}] }}"#
        );
        let p = Project::from_json(&txt)?;
        assert_eq!(Project::from_json(&p.to_json()).unwrap().blocks, p.blocks);
        expand(&p, &env(), &ExpandOpts::default())
            .map_err(lensbench_core::Error::from)
            .map(|x| x.system)
    };
    let ok = r#""radius": 50, "conic": -1, "shape": "biconic_xy",
        "biconic": {"radius_x": 0}, "xy": {"norm": 8, "terms": [[1, 2, 1e-3]]}"#;
    let s = load(ok).unwrap();
    let d = (s.surfaces.iter()).find(|d| d.xy().is_some()).unwrap();
    // 鏡の後なので符号が逆
    assert_eq!((d.c, d.xy().unwrap().get(1, 2)), (-0.02, -1e-3));
    assert_eq!(d.x_section().unwrap().c, 0.0);
    let t = lensbench_project::sysfile::to_string(&s).unwrap();
    let r = lensbench_project::sysfile::from_str(&t).unwrap().0;
    assert_eq!(r.surfaces, s.surfaces);
    for bad in [
        ok.replace("biconic_xy", "standard"),
        ok.replace(r#""conic""#, r#""asph": [0, 1e-6], "conic""#),
        ok.replace(r#""radius_x": 0"#, r#""conic_x": 0"#),
    ] {
        assert!(load(&bad).is_err(), "{bad}");
    }
}

/// 最適化などで変えた x の向きの曲率・半径・円錐係数と多項式の項が、ブロックの面の上書きに書き戻る
#[test]
fn biconic_xy_parameters_are_written_back() {
    use lensbench_core::param::Param;
    use lensbench_project::edit_ops::EditOp;
    use lensbench_project::writeback::{write_back, Edited};
    let txt = r#"{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 5},
        "blocks": [{"type": "stop", "semi": 2.5}, {"type": "air", "t": 20},
          {"type": "lens", "id": "L1", "source": {"surfaces": [
            {"radius": 50, "shape": "biconic_xy", "biconic": {"radius_x": 40},
             "xy": {"norm": 8, "terms": [[1, 2, 1e-3]]}, "t": 4, "medium": "N-BK7", "semi": 8},
            {"radius": -50, "semi": 8}]}},
          {"type": "air", "t": 30}] }"#;
    for (name, v) in [
        ("cx", 0.01),
        ("rx", -80.0),
        ("kx", 0.7),
        ("x2y1", 2e-3),
        ("x1y2", 0.0),
    ] {
        let mut p = Project::from_json(txt).unwrap();
        let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
        let j = (x.system.surfaces.iter())
            .position(|d| d.xy().is_some())
            .unwrap();
        let param = format!("{j}.{name}");
        let ops: Vec<EditOp> = serde_json::from_value(serde_json::json!([
            {"op": "set_param", "param": param, "value": v}
        ]))
        .unwrap();
        let faces: Vec<_> = x.map.iter().map(|o| o.face.clone()).collect();
        let ed = Edited {
            system: &x.system,
            faces: &faces,
            before: &x.system,
            turned: &Default::default(),
        };
        let notes = write_back(&mut p, ed, &ops, &|_| Ok(()));
        assert!(notes.is_empty(), "{name}: {notes:?}");
        let y = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
        let q: Param = x.system.param(&param).unwrap();
        let want = x.system.with_params(&[(q, v)]).unwrap();
        assert_eq!(y.surfaces, want.surfaces, "{name}");
        assert_eq!(y.get_param(q).unwrap(), v);
    }
}

/// 回折の面: 中身に書いた面と、上書きで作った面が同じになる。後の上書きは書いた項目だけを変える（位相の中も）。
/// 反射型かは媒質で決まるので書けない。鏡の後でも位相の符号は変わらない
#[test]
fn diffractive_surface_edits() {
    use lensbench_project::surface_edit::{fields_to_set, set_to_fields, Signs};
    use serde_json::{json, Map, Value};
    let face = |edits: &str| {
        let s = project("", edits)?;
        let j = s.surfaces.iter().position(|d| d.mat == "N-BK7").unwrap();
        Ok::<_, lensbench_core::Error>(s.surfaces[j].clone())
    };
    let one = face(
        r#"[{"surface": 0, "set": {"action": {"grating": {"lines_per_mm": 600, "order": -1}}}}]"#,
    )
    .unwrap();
    let g = one.grating().unwrap();
    assert_eq!((g.lines_per_mm, g.order, one.c), (600.0, -1.0, 0.02));
    let split = face(
        r#"[{"surface": 0, "set": {"action": {"grating": {"lines_per_mm": 300, "order": -1}}}},
            {"surface": 0, "set": {"action": {"grating": {"lines_per_mm": 600}}}}]"#,
    );
    assert_eq!(split.unwrap(), one);
    let whole = face(
        r#"[{"surface": 0, "set": {"conic": -0.5, "asph": [0, 1e-6], "action": {"binary1": {"phase":
             {"order": 2, "norm": 9, "terms": [[0, 1, 30], [2, 0, -4]]}}}}}]"#,
    )
    .unwrap();
    let b = whole.bin1().unwrap();
    assert_eq!((b.order, b.poly.norm(), b.poly.get(0, 1)), (2.0, 9.0, 30.0));
    let split = face(
        r#"[{"surface": 0, "set": {"action": {"binary1": {"phase": {"order": 2, "norm": 1, "terms": [[1, 1, 1]]}}}}},
            {"surface": 0, "set": {"conic": -0.5, "asph": [0, 1e-6], "action": {"binary1": {"phase": {"norm": 9}}}}},
            {"surface": 0, "set": {"action": {"binary1": {"phase": {"terms": [[2, 0, -4], [0, 1, 30]]}}}}}]"#,
    );
    assert_eq!(split.unwrap(), whole);
    // 値を書かなければ、項の無い 1 次
    let plain = face(r#"[{"surface": 0, "set": {"action": {"binary1": {}}}}]"#).unwrap();
    assert!(plain.bin1().unwrap().poly.coef().is_empty());
    // 項があるのに正規化半径がどこにも無ければ誤り（分けて書いても）。後の上書きにあればよい
    let terms =
        r#"{"surface": 0, "set": {"action": {"binary1": {"phase": {"terms": [[0, 1, 30]]}}}}}"#;
    let kind = r#"{"surface": 0, "set": {"action": {"binary1": {}}}}"#;
    let norm = r#"{"surface": 0, "set": {"action": {"binary1": {"phase": {"norm": 9}}}}}"#;
    for bad in [format!("[{terms}]"), format!("[{kind}, {terms}]")] {
        let e = face(&bad).unwrap_err().to_string();
        assert!(e.contains("phase.norm"), "{bad}: {e}");
    }
    let b = face(&format!("[{kind}, {terms}, {norm}]")).unwrap();
    assert_eq!(b.bin1().unwrap().poly.norm(), 9.0);
    // 種類を戻す
    let back = face(
        r#"[{"surface": 0, "set": {"action": {"grating": {"order": 2}}}}, {"surface": 0, "set": {"action": null, "shape": "standard"}}]"#,
    );
    assert!(back.is_err() || back.unwrap().grating().is_none());
    for bad in [
        r#"{"grating": {"mirror": true}}"#,
        r#"{"grating": {"lines": 600}}"#,
        r#"{"binary1": {"order": 1}}"#,
        r#"{"binary1": {"phase": {"norm": 0}}}"#,
        r#"{"binary1": {"phase": {"norm": 9, "terms": [[0, 0, 1]]}}}"#,
        r#"{"binary2": {"phase": {"order": 2}}}"#,
        r#"{"grating": {"order": 1}, "binary1": {}}"#,
    ] {
        let e = face(&format!(
            r#"[{{"surface": 0, "set": {{"action": {bad}}}}}]"#
        ));
        assert!(e.is_err(), "{bad}");
    }
    // 系の面の値の名前から書いて読み直す
    for f in [
        json!({"type": "DGRATING", "grating_lines": 600.0, "grating_order": -1.0}),
        json!({"type": "BINARY_1", "binary1_order": 2.0, "binary1_norm": 9.0, "binary1_coef": [0.0, 30.0, -4.0]}),
        json!({"binary2_order": -1.0}),
    ] {
        let f: Map<String, Value> = f.as_object().unwrap().clone();
        for sign in [1.0, -1.0] {
            let set = fields_to_set(
                &f,
                false,
                Signs {
                    c: sign,
                    ..Signs::SAME
                },
            )
            .unwrap();
            // 値があれば種類は書かず、当てるときに合わせる
            let mut f = f.clone();
            f.remove("type");
            assert_eq!(
                set_to_fields(
                    &set,
                    false,
                    Signs {
                        c: sign,
                        ..Signs::SAME
                    }
                )
                .unwrap(),
                f,
                "{set:?}"
            );
        }
    }
}

/// 最適化などで変えた溝の密度・次数・位相の係数が、ブロックの面の上書きに書き戻る
#[test]
fn diffraction_parameters_are_written_back() {
    use lensbench_core::param::Param;
    use lensbench_project::edit_ops::EditOp;
    use lensbench_project::writeback::{write_back, Edited};
    let load = |action: &str| {
        Project::from_json(&format!(
            r#"{{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{{"um": 0.5875618}}],
            "aperture": {{"type": "epd", "value": 5}},
            "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 20}},
              {{"type": "lens", "id": "L1", "source": {{"surfaces": [
                {{"radius": 50, "action": {action}, "t": 4, "medium": "N-BK7", "semi": 8}},
                {{"radius": -50, "semi": 8}}]}}}},
              {{"type": "air", "t": 30}}] }}"#
        ))
        .unwrap()
    };
    let grating = r#"{"grating": {"lines_per_mm": 600, "order": 1}}"#;
    let b1 = r#"{"binary1": {"phase": {"order": 1, "norm": 8, "terms": [[0, 1, 30]]}}}"#;
    let b2 = r#"{"binary2": {"phase": {"order": 1, "norm": 8, "coef": [-20, 1]}}}"#;
    for (action, name, v) in [
        (grating, "lines", 610.5),
        (grating, "order", -1.0),
        (grating, "c", 0.01),
        (b1, "order", 2.0),
        (b1, "phx0y1", 31.5),
        (b1, "phx2y0", -4.0),
        (b1, "c", 0.01),
        (b2, "order", -1.0),
        (b2, "c", 0.01),
    ] {
        let mut p = load(action);
        let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
        let j = (x.system.surfaces.iter())
            .position(|d| d.mat == "N-BK7")
            .unwrap();
        let param = format!("{j}.{name}");
        let ops: Vec<EditOp> = serde_json::from_value(serde_json::json!([
            {"op": "set_param", "param": param, "value": v}
        ]))
        .unwrap();
        let faces: Vec<_> = x.map.iter().map(|o| o.face.clone()).collect();
        let ed = Edited {
            system: &x.system,
            faces: &faces,
            before: &x.system,
            turned: &Default::default(),
        };
        let notes = write_back(&mut p, ed, &ops, &|_| Ok(()));
        assert!(notes.is_empty(), "{action} {name}: {notes:?}");
        let y = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
        let q: Param = x.system.param(&param).unwrap();
        let want = x.system.with_params(&[(q, v)]).unwrap();
        assert_eq!(y.surfaces, want.surfaces, "{action} {name}");
    }
}

/// x の向きの断面を別に持たせる操作（値なし）は、今の y の向きの値を断面として書き戻す。別ファイルと同じく面を上書きする
/// ブロックでも、鏡の後（符号が逆）でも、組み直して断面が残り、形は変わらない。やめると断面が消える
#[test]
fn an_x_section_of_its_own_is_written_back() {
    use lensbench_project::edit_ops::EditOp;
    use lensbench_project::writeback::{write_back, Edited};
    let lens = r#"{"type": "lens", "id": "L1", "source": {"surfaces": [
        {"radius": 50, "conic": -0.5, "shape": "biconic_xy", "t": 4, "medium": "N-BK7", "semi": 8},
        {"radius": -50, "semi": 8}]}}"#;
    for front in [
        "",
        r#"{"type": "mirror", "id": "M", "fold": [45, 0], "surface": {"semi": 9}}, {"type": "air", "t": 20},"#,
    ] {
        let txt = format!(
            r#"{{ "glass_catalogs": ["SCHOTT"], "wavelengths": [{{"um": 0.5875618}}],
            "aperture": {{"type": "epd", "value": 5}},
            "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 20}}, {front} {lens},
              {{"type": "air", "t": 30}}] }}"#
        );
        let mut p = Project::from_json(&txt).unwrap();
        let mut put = |fields: &[serde_json::Value]| {
            let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
            let j = (x.system.surfaces.iter())
                .position(|d| d.typ() == lensbench_core::surface::SurfType::BiconicXy)
                .unwrap();
            let op = |f| serde_json::json!({"op": "set_surface", "surface": j, "fields": f});
            let ops: Vec<EditOp> = (fields
                .iter()
                .map(|f| serde_json::from_value(op(f)).unwrap()))
            .collect();
            let faces: Vec<_> = x.map.iter().map(|o| o.face.clone()).collect();
            let ed = Edited {
                system: &x.system,
                faces: &faces,
                before: &x.system,
                turned: &Default::default(),
            };
            let notes = write_back(&mut p, ed, &ops, &|_| Ok(()));
            assert!(notes.is_empty(), "{notes:?}");
            let y = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
            // 同じ操作を系に当てた面とも合う
            let mut e = x.system.clone();
            lensbench_project::edit_ops::apply(&mut e, &ops).unwrap();
            assert_eq!(y.surfaces[j].x_section(), e.surfaces[j].x_section());
            assert_eq!(y.surfaces[j].c, e.surfaces[j].c);
            (x.system.surfaces[j].clone(), y.surfaces[j].clone())
        };
        let (on, off) = (json!({"bic_free": true}), json!({"bic_free": false}));
        let (a, b) = put(std::slice::from_ref(&on));
        let own = b.x_section().expect("an X section");
        assert_eq!((own.c, own.k), (a.c, a.k));
        assert_eq!(a.shape().sag(3.0, 2.0), b.shape().sag(3.0, 2.0));
        let (_, c) = put(std::slice::from_ref(&off));
        assert_eq!(c, a);
        // y の値と一緒に（1 つの操作でも、分けた操作でも）別に持たせると、断面は変えた後の y の値
        let (c, k) = (1.5 * a.c, -0.8);
        let both = json!({"c": c, "k": k, "bic_free": true});
        for ops in [vec![both], vec![json!({"c": c, "k": k}), on.clone()]] {
            let (_, b) = put(&ops);
            let own = b.x_section().expect("an X section");
            assert_eq!((own.c, own.k), (c, k));
            put(&[off.clone(), json!({"c": a.c, "k": a.k})]);
        }
    }
}

/// 取り込んだ .zmx（像の前の間隔はソルブ）の 2 つ目の群 g2（面の番号 2・3）に置き方 place と、取り込みに edits
fn zmx_groups(place: serde_json::Value, edits: serde_json::Value) -> Project {
    let mut g2 = serde_json::json!({"id": "g2", "name": "G2", "from": 3, "to": 4});
    g2.as_object_mut()
        .unwrap()
        .extend(place.as_object().unwrap().clone());
    let p = serde_json::json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 5},
        "blocks": [{"type": "import", "id": "A", "stop": 4, "surface_edits": edits,
            "groups": [{"id": "g1", "name": "G1", "from": 1, "to": 2}, g2],
            "source": {"file": {"path": root().join("tests/refs/A0/system.zmx")}}}]
    });
    Project::from_json(&p.to_string()).unwrap()
}

fn zmx_places() -> [serde_json::Value; 4] {
    [
        serde_json::json!({}),
        serde_json::json!({"decenter": [0.2, -0.1]}),
        serde_json::json!({"tilt": [5, 0, 0]}),
        serde_json::json!({"decenter": [0.2, -0.1], "tilt": [5, -3, 10]}),
    ]
}

/// 面の頂点の位置（座標ブレークを除く）
fn vertices(s: &System) -> Vec<[f64; 3]> {
    let f = s.frames();
    (1..=s.image())
        .filter(|&j| !s.surfaces[j].is_coord_break())
        .map(|j| f.surf[j].unwrap().o)
        .collect()
}

/// 厚さの上書きは、群を傾けても傾けなくても次の面までの間隔の全部（傾けた群の後ろの空気に足されない）。ソルブの間隔は、
/// 上書きの後に戻りを置き直した系の値
#[test]
fn thickness_edits_of_an_import_do_not_depend_on_the_tilt_of_its_group() {
    let open = |p: &Project| expand(p, &env(), &ExpandOpts::default()).unwrap().system;
    // 群の中の厚さ、群の後ろの空気（0 と元の値も）
    for (face, t) in [(2, 5.9), (3, 5.9), (3, 0.0), (3, 2.3), (3, 1.0)] {
        let edits = serde_json::json!([{"surface": face, "set": {"t": t}}]);
        let straight = open(&zmx_groups(serde_json::json!({}), edits.clone()));
        for place in zmx_places() {
            let what = format!("面 {face} の厚さ {t} {place}");
            let s = open(&zmx_groups(place.clone(), edits.clone()));
            // 群より後ろの面は、傾けていない系と同じ所（最後の 2 つはソルブの間隔の後ろ）
            let (a, b) = (vertices(&s), vertices(&straight));
            for k in 4..a.len() - 2 {
                for i in 0..3 {
                    assert!((a[k][i] - b[k][i]).abs() < 1e-9, "{what}: {a:?} {b:?}");
                }
            }
            let mut again = s.clone();
            again.resolve_links().unwrap();
            for (j, (x, y)) in s.surfaces.iter().zip(&again.surfaces).enumerate().skip(1) {
                assert!(
                    (x.t - y.t).abs() < 1e-9,
                    "{what}: 面 {j} の厚さ {} が、ソルブを解き直すと {}",
                    x.t,
                    y.t
                );
            }
        }
    }
}

/// 傾けた群の後ろの座標ブレークの厚さを変えると、群の最後の面の上書きに書き戻り、開き直した系は編集した系と同じ。
/// 群の中に残る厚さ（群の最後の面）は書かずに、変える面を言う
#[test]
fn the_air_behind_a_tilted_group_is_written_back() {
    use lensbench_project::edit_spec::EditOp;
    use lensbench_project::writeback::{write_back, Edited};
    for place in zmx_places().into_iter().skip(1) {
        let run = |param: String, t: f64| {
            let mut p = zmx_groups(place.clone(), serde_json::json!([]));
            let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
            let ops: Vec<EditOp> = serde_json::from_value(serde_json::json!([
                {"op": "set_param", "param": param, "value": t}
            ]))
            .unwrap();
            let faces: Vec<_> = x.map.iter().map(|o| o.face.clone()).collect();
            let q = x.system.param(&param).unwrap();
            let want = x.system.with_params(&[(q, t)]).unwrap();
            let ed = Edited {
                system: &want,
                faces: &faces,
                before: &x.system,
                turned: &Default::default(),
            };
            let notes = write_back(&mut p, ed, &ops, &|_| Ok(()));
            let saved = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
            (notes, want, saved)
        };
        for (param, t) in [("6.t", 5.9), ("6.t", 0.0), ("4.t", 5.9), ("2.t", 7.0)] {
            let (notes, want, saved) = run(param.into(), t);
            assert!(notes.is_empty(), "{place} {param}: {notes:?}");
            same_layout(&saved, &want, &format!("{place} {param} = {t}"));
        }
        let (notes, _, _) = run("5.t".into(), 5.9);
        assert!(
            notes.len() == 1 && notes[0].contains("change the thickness of surface 6"),
            "{place}: {notes:?}"
        );
    }
}

/// 空気で始まる群（入れ子も）を傾けても、その前の間隔の上書きは次の面までの全部: 群より後ろの面は傾けない系と同じ所。
/// 前のレンズも傾けたとき、鏡で戻るときも
#[test]
fn thickness_edits_in_front_of_a_tilted_group_count_its_first_air() {
    let tilt = r#""decenter": [0.2, 0.1], "tilt": [5, 2, 0],"#;
    let back = r#"{"type": "air", "t": 6}, {"type": "mirror", "back": true, "surface": {"semi": 30}}, {"type": "air", "t": 40}"#;
    for after in [r#"{"type": "air", "t": 20}"#, back] {
        let open = |front: &str, outer: &str, inner: &str, air: f64, edits: &str| {
            let g = format!(
                r#"{}, {{"type": "air", "t": {air}}}, {{"type": "group", {outer} "blocks": [{{"type": "air", "t": 1.4}},
                {{"type": "group", {inner} "blocks": [{{"type": "air", "t": 0.6}}, {}]}}]}}, {{"type": "air", "t": 3}}, {}"#,
                triplet(front, [4.0, 2.0], -30.0, "N-BK7"),
                triplet("", [4.0, 2.0], -35.0, "N-BK7"),
                triplet("", [3.0, 2.0], -40.0, "N-BK7"),
            );
            round_trip_group(&g, edits, after).unwrap()
        };
        let edits = r#"[{"surface": 2, "set": {"t": 7}}]"#;
        for front in ["", tilt] {
            for outer in ["", tilt] {
                for inner in ["", tilt] {
                    let what = format!("[{front}] [{outer}] [{inner}]");
                    let s = open(front, outer, inner, 3.0, edits);
                    // 前の空気を 7 − 1.4 − 0.6 に書き換えた系
                    same_surfaces(&s, &open(front, outer, inner, 5.0, "[]"), &what);
                    // 群より後ろの玉（往路の面 6 から。絞りが最初の面）
                    let (a, b) = (vertices(&s), vertices(&open("", "", "", 5.0, "[]")));
                    for k in 7..10 {
                        for i in 0..3 {
                            assert!((a[k][i] - b[k][i]).abs() < 1e-9, "{what}: {a:?} {b:?}");
                        }
                    }
                }
            }
        }
    }
}

/// 鏡の後の Irregular の面は、面の行に書いても、`surface_edits` に書いても（係数だけ・種類も・種類だけ）、1 つの値だけの
/// ピックアップで写しても同じ系になる。偏心と項の角度の符号は光の向きで変わらない
#[test]
fn an_irregular_edit_after_a_mirror_matches_the_row() {
    use lensbench_core::surface::SurfType;
    use serde_json::Value;
    let coef = [0.1, 0.2, 0.3, 0.4, 1e-3, 2e-3, 3e-3, 20.0];
    let row = |p: &[f64; 8]| {
        json!({ "radius": 50, "t": 4, "medium": "N-BK7", "semi": 10, "shape": "irregular", "irregular": {
            "decenter": [p[0], p[1]], "tilt": [p[2], p[3]], "zs": p[4], "za": p[5], "zc": p[6], "angle": p[7] } })
    };
    let sys = |mirrors: usize, back: bool, front: Value, edits: Value, state: Option<Value>| {
        let mut blocks = vec![
            json!({ "type": "stop", "semi": 2.5 }),
            json!({ "type": "air", "t": 20 }),
        ];
        for _ in 0..mirrors {
            blocks.push(json!({ "type": "mirror", "fold": [45, 0], "surface": { "semi": 10 } }));
            blocks.push(json!({ "type": "air", "t": 20 }));
        }
        blocks.push(json!({ "type": "lens", "id": "L1", "surface_edits": edits,
            "source": { "surfaces": [front, { "radius": -50, "semi": 10 }] } }));
        blocks.push(json!({ "type": "air", "t": 30 }));
        if back {
            blocks.push(json!({ "type": "mirror", "back": true, "surface": { "semi": 10 } }));
        }
        let mut v = json!({ "glass_catalogs": ["SCHOTT"], "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 5 }, "blocks": blocks });
        let name = state.map(|s| {
            v["states"] = s;
            "s"
        });
        let o = ExpandOpts {
            state: name,
            ..ExpandOpts::default()
        };
        expand(&Project::from_json(&v.to_string()).unwrap(), &env(), &o)
            .unwrap()
            .system
    };
    let plain = json!({ "radius": 50, "t": 4, "medium": "N-BK7", "semi": 10 });
    let asphere = json!({ "radius": 50, "t": 4, "medium": "N-BK7", "semi": 10, "asph": coef });
    let edit = |set: Value| json!([{ "surface": 0, "set": set }]);
    for (mirrors, back) in [(0, false), (0, true), (1, false), (2, false)] {
        let want = sys(mirrors, back, row(&coef), json!([]), None);
        let mut other = coef;
        other[1] = 0.7;
        let pick = json!([{ "name": "s", "picks": [{ "from": "a", "to":
            { "block": "L1", "surface": 0, "field": "asph", "index": 1 } }] },
            { "name": "a", "set": { "L1": { "surface_edits": edit(json!({ "asph": coef })) } } }]);
        let got = [
            (
                "asph",
                sys(
                    mirrors,
                    back,
                    row(&[1e-3; 8]),
                    edit(json!({ "asph": coef })),
                    None,
                ),
            ),
            (
                "shape and asph",
                sys(
                    mirrors,
                    back,
                    plain.clone(),
                    edit(json!({ "shape": "irregular", "asph": coef })),
                    None,
                ),
            ),
            (
                "shape",
                sys(
                    mirrors,
                    back,
                    asphere.clone(),
                    edit(json!({ "shape": "irregular" })),
                    None,
                ),
            ),
            (
                "pickup",
                sys(mirrors, back, row(&other), json!([]), Some(pick)),
            ),
        ];
        let of = |s: &lensbench_core::System| -> Vec<(f64, Vec<f64>)> {
            (s.surfaces.iter())
                .filter(|d| d.typ() == SurfType::Irregular)
                .map(|d| (d.c, d.asph().to_vec()))
                .collect()
        };
        assert_eq!(of(&want).len(), 1 + usize::from(back));
        for (what, s) in got {
            assert_eq!(of(&s), of(&want), "{mirrors} mirrors, back {back}: {what}");
        }
    }
}

/// ミラーの後で面の種類だけを替える編集（Irregular と、ほかの非球面の間）を書き戻しても、編集した系と同じ係数になる
#[test]
fn a_type_change_after_a_mirror_is_written_back_with_its_coefficients() {
    use lensbench_project::edit_ops::EditOp;
    use lensbench_project::writeback::{write_back, Edited};
    let a = json!([0.1, 0.2, 0.3, 0.4, 1e-3, 2e-3, 3e-3, 20.0]);
    let asphere = json!({ "radius": 50, "t": 4, "medium": "N-BK7", "semi": 10, "asph": a });
    let irregular = json!({ "radius": 50, "t": 4, "medium": "N-BK7", "semi": 10, "shape": "irregular",
        "irregular": { "decenter": [0.1, 0.2], "tilt": [0.3, 0.4], "zs": 1e-3, "za": 2e-3, "zc": 3e-3, "angle": 20 } });
    let to = |t: &str| json!({ "op": "set_surface", "surface": "J", "fields": { "type": t } });
    let set = json!({ "op": "set_param", "param": "J.a4", "value": 0.9 });
    for (row, ops) in [
        (&asphere, json!([to("IRREGULA")])),
        (&asphere, json!([set, to("IRREGULA"), set])),
        (&irregular, json!([to("EVENASPH")])),
        (&irregular, json!([to("EVENASPH"), to("IRREGULA")])),
        (&irregular, json!([to("STANDARD")])),
        (
            &irregular,
            json!([{ "op": "set_surface", "surface": "J",
                "fields": { "type": "EVENASPH", "asph": [0.0, 0.2] } }]),
        ),
    ] {
        let v = json!({ "glass_catalogs": ["SCHOTT"], "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 5 }, "blocks": [{ "type": "stop", "semi": 2.5 },
            { "type": "air", "t": 20 }, { "type": "mirror", "fold": [45, 0], "surface": { "semi": 10 } },
            { "type": "air", "t": 20 }, { "type": "lens", "id": "L1", "source": { "surfaces": [row,
            { "radius": -50, "semi": 10 }] } }, { "type": "air", "t": 30 }] });
        let mut p = Project::from_json(&v.to_string()).unwrap();
        let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
        let find = |d: &lensbench_core::surface::Surface| d.mat == "N-BK7";
        let j = x.system.surfaces.iter().position(find).unwrap();
        let t = (ops.to_string().replace("\"J\"", &j.to_string())).replace("J.", &format!("{j}."));
        let list: Vec<EditOp> = serde_json::from_str(&t).unwrap();
        let mut live = x.system.clone();
        lensbench_project::edit_ops::apply(&mut live, &list).unwrap();
        let faces: Vec<_> = x.map.iter().map(|o| o.face.clone()).collect();
        let edited = Edited {
            system: &live,
            faces: &faces,
            before: &x.system,
            turned: &Default::default(),
        };
        let notes = write_back(&mut p, edited, &list, &|_| Ok(()));
        assert!(notes.is_empty(), "{t}: {notes:?}");
        let back = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
        let (a, b) = (&live.surfaces[j], &back.surfaces[j]);
        assert_eq!((a.typ(), a.asph()), (b.typ(), b.asph()), "{t}");
    }
}

/// ブロック・群の最後の面の `t` の上書きは、中身の最後の面の `t` を書き換えたのと同じ: ブロックの後ろの空気は残り、次の面までの
/// 間隔は偏心・チルト・群の移動・入れ子によらない。状態のピックアップも同じ値を読み書きする
#[test]
fn last_thickness_edits_keep_the_air_after_the_block() {
    let places = [
        "",
        r#""decenter": [0.3, -0.2],"#,
        r#""tilt": [5, 0, 0],"#,
        r#""decenter": [0.3, 0], "tilt": [4, -3, 10],"#,
    ];
    let edit = |t: f64| format!(r#""surface_edits": [{{"surface": 1, "set": {{"t": {t}}}}}],"#);
    // 面の並び S（最後の面の t）と、S の後ろに空気 air のある群 G
    let surfs = |place: &str, more: &str, t: f64| {
        format!(
            r#"{{"type": "surfaces", "id": "S", {place} {more} "surfaces": [
            {{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 10}}, {{"radius": -50, "semi": 10, "t": {t}}}]}}"#
        )
    };
    let group = |place: &str, more: &str, inner: &str, air: f64, shift: f64| {
        format!(
            r#"{{"type": "group", "id": "G", "shift": {shift}, {place} {more}
            "blocks": [{inner}, {{"type": "air", "t": {air}}}]}}"#
        )
    };
    let run = |block: &str, pick: Option<(&str, f64)>| {
        let states = pick.map_or(String::new(), |(id, by)| {
            format!(
                r#", "states": [{{"name": "a"}}, {{"name": "b", "picks": [
                {{"to": {{"block": "{id}", "surface": 1, "field": "t"}}, "scale": 1, "offset": {by}}}]}}]"#
            )
        });
        let p = Project::from_json(&format!(
            r#"{{"glass_catalogs": ["SCHOTT"], "wavelengths": [{{"um": 0.5875618}}],
            "aperture": {{"type": "epd", "value": 5}},
            "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 2}}, {block},
              {{"type": "air", "t": 7}}, {{"type": "surfaces", "surfaces": [{{"semi": 20}}]}}, {{"type": "air", "t": 30}}]{states}}}"#
        ))
        .unwrap();
        let opts = ExpandOpts {
            state: pick.map(|_| "b"),
            ..Default::default()
        };
        expand(&p, &env(), &opts)
            .unwrap_or_else(|e| panic!("{block}: {e}"))
            .system
    };
    let same = |a: &System, b: &System, what: &str| {
        let (x, y) = (vertices(a), vertices(b));
        assert_eq!(x.len(), y.len(), "{what}");
        for (p, q) in x.iter().zip(&y) {
            assert!(
                (0..3).all(|i| (p[i] - q[i]).abs() < 1e-9),
                "{what}: {x:?} {y:?}"
            );
        }
    };
    for place in places {
        for t in [5.9, 0.0] {
            let what = format!("[{place}] t {t}");
            let want = run(&surfs(place, "", t), None);
            same(&run(&surfs(place, &edit(t), 1.5), None), &want, &what);
            same(
                &run(&surfs(place, "", 1.5), Some(("S", t - 1.5))),
                &want,
                &format!("{what} ピックアップ"),
            );
            for (inner, shift) in [("", 0.0), (places[3], 0.0), ("", 0.4), (places[2], 0.4)] {
                let what = format!("{what} 群の中 [{inner}] 移動 {shift}");
                let s = |t| surfs(inner, "", t);
                // 群の中の間隔（面の 1.5 と空気の 2.3）の全部が上書きの値になる
                let want = run(&group(place, "", &s(t), 0.0, shift), None);
                let edited = run(&group(place, &edit(t), &s(1.5), 2.3, shift), None);
                same(&edited, &want, &what);
                let picked = group(place, "", &s(1.5), 2.3, shift);
                same(
                    &run(&picked, Some(("G", t - 3.8))),
                    &want,
                    &format!("{what} ピックアップ"),
                );
                // 中のブロックの上書きは、群の中の空気を残す
                let want = run(&group(place, "", &s(t), 2.3, shift), None);
                let edited = group(place, "", &surfs(inner, &edit(t), 1.5), 2.3, shift);
                same(&run(&edited, None), &want, &format!("{what} 中のブロック"));
            }
        }
    }
}
