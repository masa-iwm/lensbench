//! ブロックの面の値の上書き（ブロックの surface_edits。GUI の面の表）

use lensbench_project::{expand, Env, ExpandOpts, Project};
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

/// 面の種類を変える上書き: 形は shape、偶数次非球面は空の asph、paraxial・jones は値の無い action。
/// 系の面の値の名前（type）から書いて読み直しても同じ種類になる
#[test]
fn surface_type_edits() {
    use lensbench_core::surface::SurfType as T;
    use lensbench_project::surface_edit::{fields_to_set, set_to_fields};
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
        let set = fields_to_set(&f, false, 1.0, 1.0).unwrap();
        assert_eq!(
            set_to_fields(&set, false, 1.0, 1.0).unwrap(),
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
        fields_to_set(&f, false, 1.0, 1.0).unwrap()["asph"],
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
