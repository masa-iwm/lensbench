//! ユーザーカタログ（玉・ブロックの保存と他のプロジェクトでの再利用）の自己照合

use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};
use lensbench_project::{block_item, expand, lens_item, Env, ExpandOpts, Project, UserCatalog};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn env_at(base: &Path) -> Env<'static> {
    Env {
        step_files: None,
        base: base.to_path_buf(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

fn a0() -> System {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root().join("tests/refs/A0/system.zmx"), &opt).unwrap()
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lb-cat-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 像面の光線を比べる
fn same_rays(a: &System, b: &System, tol: f64) {
    let (px, py) = (vec![0.0, 0.7, -0.5, 0.3], vec![0.0, 0.2, 0.6, -0.9]);
    for f in 0..a.fields.len() {
        let t0 = a
            .try_trace(FieldSel::Index(f), &px, &py, None, None, false)
            .unwrap();
        let t1 = b
            .try_trace(FieldSel::Index(f), &px, &py, None, None, false)
            .unwrap();
        for i in 0..px.len() {
            assert_eq!(t0.rays[i].status, t1.rays[i].status);
            for k in 0..3 {
                assert!(
                    (t0.rays[i].xyz[k] - t1.rays[i].xyz[k]).abs() < tol,
                    "{f} {i} {:?} {:?}",
                    t0.rays[i].xyz,
                    t1.rays[i].xyz
                );
            }
        }
    }
}

const HEAD: &str = r#""glass_catalogs": [],
  "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}], "primary": 2,
  "aperture": {"type": "epd", "value": 10},
  "fields": {"type": "angle", "points": [[0, 0], [0, 14], [0, 20], [10, 10]]},"#;

#[test]
fn saved_lenses_rebuild_the_triplet_in_another_project() {
    let a = a0();
    let dir = tmp("lens");
    let mut cat = UserCatalog::default();
    for k in 1..=3 {
        cat.items
            .insert(format!("A0 lens {k}"), lens_item(&a, k, "").unwrap());
    }
    assert_eq!(cat.items["A0 lens 1"].glass_catalogs, ["SCHOTT"]);
    cat.save(&dir.join("my.json")).unwrap();
    // 読み戻しても同じ
    let back = UserCatalog::load(&dir.join("my.json")).unwrap();
    assert_eq!(back.to_json(), cat.to_json());
    let t: Vec<f64> = a.surfaces.iter().map(|s| s.t).collect();
    // プロジェクトのガラスカタログは空: 項目のカタログ（SCHOTT）が足される
    let txt = format!(
        r#"{{ {HEAD} "blocks": [
            {{"type": "import", "source": {{"user": {{"path": "my.json", "item": "A0 lens 1"}}}}}}, {{"type": "air", "t": {}}},
            {{"type": "import", "source": {{"user": {{"path": "my.json", "item": "A0 lens 2"}}}}}}, {{"type": "air", "t": {}}},
            {{"type": "stop", "semi": {}}}, {{"type": "air", "t": {}}},
            {{"type": "import", "source": {{"user": {{"path": "my.json", "item": "A0 lens 3"}}}}}}, {{"type": "air", "t": {}}},
            {{"type": "surfaces", "surfaces": [{{"t": {}}}]}}] }}"#,
        t[2], t[4], a.surfaces[5].semi, t[5], t[7], t[8]
    );
    let s = expand(
        &Project::from_json(&txt).unwrap(),
        &env_at(&dir),
        &ExpandOpts::default(),
    )
    .map(|x| x.system)
    .unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(s.surfaces.len(), a.surfaces.len());
    same_rays(&s, &a, 1e-12);
}

#[test]
fn a_saved_group_works_in_another_folder() {
    // P6 の前の群（.zmx の玉 2 つ）を保存し、別のフォルダのプロジェクトで使う
    let ex = root().join("examples/projects");
    let p6 = Project::from_json(
        &std::fs::read_to_string(ex.join("P6_states_focus_group.json")).unwrap(),
    )
    .unwrap();
    let item = block_item(&p6, &env_at(&ex), "front", "front group").unwrap();
    // .zmx の玉は面を直接書いた玉に（.zmx のパスが残らない）
    let js = serde_json::to_string(&item).unwrap();
    assert!(!js.contains("system.zmx"), "{js}");
    let dir = tmp("group");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let mut cat = UserCatalog::default();
    cat.items.insert("front".into(), item);
    cat.save(&dir.join("sub/cat.json")).unwrap();
    // P6 の前の群をユーザーカタログ（別のフォルダ、絶対パス）の参照に置き換える
    let mut v: serde_json::Value = serde_json::to_value(&p6).unwrap();
    let cp = dir.join("sub/cat.json").to_string_lossy().into_owned();
    v["blocks"][0] = serde_json::json!({"type": "import", "id": "front", "source": {"user": {"path": cp, "item": "front"}}});
    let q: Project = serde_json::from_value(v).unwrap();
    let s = expand(&q, &env_at(&ex), &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap();
    let s0 = expand(&p6, &env_at(&ex), &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap();
    // 状態で ON/OFF・偏心もできる（id は参照のブロックのもの）
    let mut q2 = q.clone();
    q2.states = vec![lensbench_project::State {
        name: "off".into(),
        set: [(
            "front".to_string(),
            serde_json::json!({"on": false, "off": "air"})
                .as_object()
                .unwrap()
                .clone(),
        )]
        .into(),
        ..Default::default()
    }];
    let off = lensbench_project::expand(
        &q2,
        &env_at(&ex),
        &lensbench_project::ExpandOpts {
            state: Some("off"),
            ..Default::default()
        },
    )
    .map(|x| x.system)
    .unwrap();
    std::fs::remove_dir_all(&dir).ok();
    same_rays(&s, &s0, 1e-12);
    assert!(off.surfaces.len() < s.surfaces.len());
}

#[test]
fn a_saved_lens_in_a_double_pass() {
    let dir = tmp("dp");
    let lens = r#"{"type": "lens", "source": {"surfaces": [{ "radius": 40, "t": 4, "medium": "N-BK7" }, {"radius": -60}]}}"#;
    let cat =
        format!(r#"{{"items": {{"L": {{"glass_catalogs": ["SCHOTT"], "blocks": [{lens}]}}}}}}"#);
    std::fs::write(dir.join("c.json"), cat).unwrap();
    let mk = |b: &str| {
        let txt = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 5}}, {{"type": "air", "t": 20}}, {b},
                {{"type": "air", "t": 30}}, {{"type": "mirror", "back": true, "surface": {{ "radius": -80 }} }}] }}"#
        );
        expand(
            &Project::from_json(&txt).unwrap(),
            &env_at(&dir),
            &ExpandOpts::default(),
        )
        .map(|x| x.system)
    };
    let s =
        mk(r#"{"type": "import", "source": {"user": {"path": "c.json", "item": "L"}}}"#).unwrap();
    let txt = format!(r#"{{"type": "group", "blocks": [{lens}]}}"#);
    let mut p: serde_json::Value = serde_json::from_str(&format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop", "semi": 5}}, {{"type": "air", "t": 20}}, {txt},
            {{"type": "air", "t": 30}}, {{"type": "mirror", "back": true, "surface": {{ "radius": -80 }} }}] }}"#
    ))
    .unwrap();
    p["glass_catalogs"] = serde_json::json!(["SCHOTT"]);
    let s0 = expand(
        &serde_json::from_value(p).unwrap(),
        &env_at(&dir),
        &ExpandOpts::default(),
    )
    .map(|x| x.system)
    .unwrap();
    let e = mk(r#"{"type": "import", "source": {"user": {"path": "c.json", "item": "nope"}}}"#)
        .unwrap_err();
    let e2 = mk(r#"{"type": "import", "source": {"user": {"path": "none.json", "item": "L"}}}"#)
        .unwrap_err();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(format!("{:?}", s.surfaces), format!("{:?}", s0.surfaces));
    assert!(e.message().unwrap_or_default().contains("nope"), "{e}");
    assert!(
        e2.message().unwrap_or_default().contains("none.json"),
        "{e2}"
    );
}

#[test]
fn a_catalog_item_referring_to_itself_is_an_error() {
    let dir = tmp("cycle");
    // a → a、b → c → b（c は別のファイルから相対パスで）
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(
        dir.join("c.json"),
        r#"{"items": {"a": {"blocks": [{"type": "import", "source": {"user": {"path": "c.json", "item": "a"}}}]},
                      "b": {"blocks": [{"type": "import", "source": {"user": {"path": "sub/d.json", "item": "c"}}}]}}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("sub/d.json"),
        r#"{"items": {"c": {"blocks": [{"type": "import", "source": {"user": {"path": "../c.json", "item": "b"}}}]}}}"#,
    )
    .unwrap();
    let mk = |item: &str| {
        let txt = format!(
            r#"{{ {HEAD} "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 5}},
                {{"type": "import", "source": {{"user": {{"path": "c.json", "item": "{item}"}}}}}}, {{"type": "air", "t": 5}}] }}"#
        );
        expand(
            &Project::from_json(&txt).unwrap(),
            &env_at(&dir),
            &ExpandOpts::default(),
        )
        .map(|x| x.system)
    };
    let (ea, eb) = (mk("a").unwrap_err(), mk("b").unwrap_err());
    // 同じ項目を 2 回並べるのは循環ではない
    std::fs::write(
        dir.join("e.json"),
        r#"{"items": {"x": {"blocks": [{"type": "air", "t": 1}]},
                      "y": {"blocks": [{"type": "import", "source": {"user": {"path": "e.json", "item": "x"}}}, {"type": "import", "source": {"user": {"path": "e.json", "item": "x"}}}]}}}"#,
    )
    .unwrap();
    let txt = format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop"}}, {{"type": "import", "source": {{"user": {{"path": "e.json", "item": "y"}}}}}}] }}"#
    );
    let ok = expand(
        &Project::from_json(&txt).unwrap(),
        &env_at(&dir),
        &ExpandOpts::default(),
    )
    .map(|x| x.system);
    std::fs::remove_dir_all(&dir).ok();
    assert!(
        ea.message()
            .unwrap_or_default()
            .contains("a loop of imports"),
        "{ea}"
    );
    assert!(
        eb.message()
            .unwrap_or_default()
            .contains("a loop of imports"),
        "{eb}"
    );
    // 循環の道: b → c → b
    let m = eb.message().unwrap_or_default();
    assert!(m.contains("item b → ") && m.contains("item c → "), "{eb}");
    assert_eq!(ok.unwrap().surfaces[1].t, 2.0);
}

/// 組合せの要素・範囲の保存（GUI）: 面の表の変更（surface_edits）を焼き込み、範囲は間の空気も入れる
#[test]
fn blocks_item_bakes_surface_edits_and_ranges() {
    use lensbench_project::blocks_item;
    let head = HEAD.replace(r#""glass_catalogs": []"#, r#""glass_catalogs": ["SCHOTT"]"#);
    let txt = format!(
        r#"{{ {head} "blocks": [
            {{"type": "stop", "semi": 5}}, {{"type": "air", "t": 2}},
            {{"type": "lens", "id": "L1", "reversed": true, "decenter": [0.1, 0],
              "surface_edits": [{{"surface": 1, "set": {{"radius": 70.0, "semi": 7.5}}}}],
              "source": {{"surfaces": [
                {{ "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -80, "semi": 8}}]}}}},
            {{"type": "air", "t": 3}},
            {{"type": "lens", "id": "L2", "source": {{"surfaces": [
                {{ "radius": -40, "t": 2, "medium": "F2", "semi": 8 }}, {{"radius": 200, "semi": 8}}]}}}},
            {{"type": "air", "t": 50}}] }}"#
    );
    let p = Project::from_json(&txt).unwrap();
    let dir = tmp("bake");
    let env = env_at(&dir);
    let s0 = expand(&p, &env, &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap();
    // 1 つ: 変更が焼き込まれ、反転は面の向きに入る
    let one = blocks_item(&p, &env, &["L1".into()], "edited").unwrap();
    assert_eq!(one.glass_catalogs, ["SCHOTT"]);
    let js = serde_json::to_value(&one.blocks()[0]).unwrap();
    assert!(js.get("reversed").is_none(), "{js}"); // 既定（false）は書かない
    assert_eq!(js["decenter"], serde_json::json!([0.1, 0.0]), "{js}");
    // 書き戻しの曲率は c（往復で値が変わらない）
    assert_eq!(js["source"]["surfaces"][1]["c"], 1.0 / 70.0, "{js}");
    assert_eq!(js["source"]["surfaces"][1]["semi"], 7.5, "{js}");
    // 範囲: L1・空気・L2
    let range = blocks_item(&p, &env, &["L1".into(), "L2".into()], "").unwrap();
    assert_eq!(range.blocks().len(), 3);
    let mut cat = UserCatalog::default();
    cat.items.insert("pair".into(), range);
    cat.save(&dir.join("my.json")).unwrap();
    // 同じ系を、保存した範囲（変更なし）で組み直すと光線が同じ
    let txt2 = format!(
        r#"{{ {HEAD} "blocks": [
            {{"type": "stop", "semi": 5}}, {{"type": "air", "t": 2}},
            {{"type": "import", "source": {{"user": {{"path": "my.json", "item": "pair"}}}}}},
            {{"type": "air", "t": 50}}] }}"#
    );
    let s1 = expand(
        &Project::from_json(&txt2).unwrap(),
        &env,
        &ExpandOpts::default(),
    )
    .map(|x| x.system)
    .unwrap();
    std::fs::remove_dir_all(&dir).ok();
    same_rays(&s1, &s0, 1e-12);
    // 玉でないブロックの変更は焼き込めない
    let mut q = p.clone();
    q.blocks[0] = serde_json::from_value(serde_json::json!({"type": "stop", "id": "S", "semi": 5,
        "surface_edits": [{"surface": 0, "set": {"semi": 4.0}}]}))
    .unwrap();
    let e = blocks_item(&q, &env, &["S".into(), "L1".into()], "").unwrap_err();
    assert!(
        e.message().unwrap_or_default().contains("only lenses"),
        "{e}"
    );
}

/// 焼き込みで面の開口・玉の中の座標ブレークが残り、書けない値（面の前後の傾き偏心）は誤り（のレビュー）
#[test]
fn baking_keeps_aperture_and_inner_coordbrk() {
    use lensbench_core::surface::Aperture;
    use lensbench_project::blocks_item;
    let head = HEAD.replace(r#""glass_catalogs": []"#, r#""glass_catalogs": ["SCHOTT"]"#);
    let proj = |edits: &str| {
        let t = format!(
            r#"{{ {head} "blocks": [
            {{"type": "stop", "semi": 5}}, {{"type": "air", "t": 2}},
            {{"type": "lens", "id": "L1", "decenter": [0, 0.05], "source": {{"surfaces": [
                {{ "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8, "aperture": {{"type": "circular", "max": 4.5}} }},
                {{ "coordinate_break": {{ "decenter": [0, 0.02], "tilt": [0.1, 0, 0] }} }},
                {{"radius": -80, "semi": 8}}]}}}},
            {{"type": "air", "t": 50}}] }}"#
        );
        crate::put(&t, "surface_edits", &[("L1", edits)])
    };
    let p = Project::from_json(&proj(r#"[{"surface": 1, "set": {"radius": -70.0}}]"#)).unwrap();
    let dir = tmp("bake2");
    let env = env_at(&dir);
    let s0 = expand(&p, &env, &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap();
    let item = blocks_item(&p, &env, &["L1".into()], "").unwrap();
    let js = serde_json::to_value(&item.blocks()[0]).unwrap();
    let sf = &js["source"]["surfaces"];
    assert_eq!(sf.as_array().unwrap().len(), 3, "{js}");
    assert_eq!(sf[0]["aperture"]["max"], 4.5, "{js}");
    assert_eq!(
        sf[1]["coordinate_break"],
        serde_json::json!({ "decenter": [0.0, 0.02], "tilt": [0.1, 0.0, 0.0] }),
        "{js}"
    );
    assert_eq!(sf[2]["c"], -1.0 / 70.0, "{js}");
    let mut cat = UserCatalog::default();
    cat.items.insert("L1".into(), item);
    cat.save(&dir.join("my.json")).unwrap();
    let txt2 = format!(
        r#"{{ {HEAD} "blocks": [
            {{"type": "stop", "semi": 5}}, {{"type": "air", "t": 2}},
            {{"type": "import", "source": {{"user": {{"path": "my.json", "item": "L1"}}}}}},
            {{"type": "air", "t": 50}}] }}"#
    );
    let s1 = expand(
        &Project::from_json(&txt2).unwrap(),
        &env,
        &ExpandOpts::default(),
    )
    .map(|x| x.system)
    .unwrap();
    same_rays(&s1, &s0, 1e-12);
    let aps0: Vec<&Aperture> = s0.surfaces.iter().map(|x| &x.ap).collect();
    let aps1: Vec<&Aperture> = s1.surfaces.iter().map(|x| &x.ap).collect();
    assert_eq!(aps0, aps1);
    // 面の前後の傾き偏心も書け、同じ系に戻る
    let q = Project::from_json(&proj(
        r#"[{"surface": 0, "set": {"before": {"decenter": [0.5, 0]}}}]"#,
    ))
    .unwrap();
    let sq = expand(&q, &env, &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap();
    let item = blocks_item(&q, &env, &["L1".into()], "").unwrap();
    let js = serde_json::to_value(&item.blocks()[0]).unwrap();
    assert_eq!(
        js["source"]["surfaces"][0]["before"]["decenter"],
        serde_json::json!([0.5, 0.0]),
        "{js}"
    );
    cat.items.insert("L1".into(), item);
    cat.save(&dir.join("my.json")).unwrap();
    let s2 = expand(
        &Project::from_json(&txt2).unwrap(),
        &env,
        &ExpandOpts::default(),
    )
    .map(|x| x.system)
    .unwrap();
    std::fs::remove_dir_all(&dir).ok();
    same_rays(&s2, &sq, 1e-12);
}

/// 標準面でない面（Odd Asphere・トロイダル・Fresnel）の玉も、面を直接書いた玉に保存して同じ光線になる
#[test]
fn saved_lens_keeps_odd_asphere_toroidal_and_fresnel() {
    const ZHEAD: &str =
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 3 1 0 0 0\n\
XFLN 0 4 -3\nYFLN 0 2 5\nFWGN 1 1 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";
    let surf1 = [
        // アキシコン風の Odd Asphere（β1 の円錐 + β3）
        "  TYPE ODDASPHE\n  CURV 0.02\n  PARM 1 -0.05\n  PARM 2 0\n  PARM 3 1e-5\n",
        // 円柱面（回転半径 0）と、x にも曲率のあるトロイダル面
        "  TYPE TOROIDAL\n  CURV 0.04\n  CONI -0.5\n  PARM 1 0\n  PARM 2 0\n  PARM 3 2e-6\n",
        "  TYPE TOROIDAL\n  CURV 0.04\n  PARM 1 60\n",
        // Fresnel（平面の上で、傾きは偶数次非球面の面）
        "  TYPE FRESNELS\n  CURV 0.05\n  CONI -1\n  PARM 1 0\n  PARM 2 1e-6\n",
    ];
    let dir = tmp("shape");
    for (n, s1) in surf1.iter().enumerate() {
        let txt = format!(
            "{ZHEAD}SURF 1\n  STOP\n{s1}  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 2\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 40\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        );
        let raw = zmx::parse_text(&txt).unwrap();
        let a = zmx::build(
            &raw,
            &LoadOptions {
                cfg: 1,
                ..Default::default()
            },
            &[],
            None,
        )
        .unwrap();
        let item = lens_item(&a, 1, "").unwrap();
        let js = serde_json::to_string(&item).unwrap();
        let want = [
            "\"shape\":\"odd_asphere\"",
            "\"shape\":\"toroid\"",
            "\"shape\":\"toroid\"",
            "\"action\":{\"fresnel\":{}}",
        ][n];
        assert!(js.contains(want), "{js}");
        assert_eq!(js.contains("\"toroid\":{\"cx\""), n == 2, "{js}");
        let mut cat = UserCatalog::default();
        cat.items.insert("L".into(), item);
        cat.save(&dir.join("s.json")).unwrap();
        let p = r#"{ "glass_catalogs": [],
          "wavelengths": [{"um": 0.5876}], "primary": 1,
          "aperture": {"type": "epd", "value": 10},
          "fields": {"type": "angle", "points": [[0, 0], [4, 2], [-3, 5]]},
          "blocks": [{"type": "stop"}, {"type": "import", "source": {"user": {"path": "s.json", "item": "L"}}},
            {"type": "air", "t": 40}, {"type": "surfaces", "surfaces": [{"t": 0}]}] }"#;
        let s = expand(
            &Project::from_json(p).unwrap(),
            &env_at(&dir),
            &ExpandOpts::default(),
        )
        .map(|x| x.system)
        .unwrap();
        same_rays(&s, &a, 1e-12);
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// 古い書式の .zmx（WAVM が無く WAVL・WWGT に波長と重み）
#[test]
fn old_zmx_wavelength_lines() {
    let txt = "VERS 31125 33\nUNIT MM X W X CM\nENPD 4\nWAVL 0.486 0.5876 0.656\nWWGT 1 2 1\n\
WAVN 0.486 0.5876 0.656 0.55 0.55 0.55 0.55 0.55 0.55 0.55 0.55 0.55\nPWAV 2\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.1\n  DISZ 2\n  GLAS ___BLANK 1 0 1.5168 64.17 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = zmx::parse_text(txt).unwrap();
    let s = zmx::build(
        &raw,
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        &[],
        None,
    )
    .unwrap();
    assert_eq!(s.wavelengths, vec![0.486, 0.5876, 0.656]);
    assert_eq!(s.primary, 1);
}

/// 古い .zmx の重みを省いた WAVM と短い FTYP（Edmund の一部の品の .zmx）
#[test]
fn old_zmx_wavm_without_weight() {
    let txt = "UNIT MM X W X CM\nENPD 12\nFTYP 0 0\n\
XFLD 0\nYFLD 0\nFWGT 1\nWAVM 1 0.5876\nPWAV 1\n\
SURF 0\n  CURV 0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  CURV 0.1\n  DISZ 2\n  GLAS ___BLANK 1 0 1.5168 64.17 0 0 0 0 0\n  DIAM 5.5\n\
SURF 2\n  CURV -0.1\n  DISZ 10\n  DIAM 5.5\n\
SURF 3\n  CURV 0\n  DISZ 0\n";
    let raw = zmx::parse_text(txt).unwrap();
    let s = zmx::build(
        &raw,
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        &[],
        None,
    )
    .unwrap();
    assert_eq!(s.wavelengths, vec![0.5876]);
    assert_eq!(s.primary, 0);
}

/// 面の行を字下げしない古い .zmx（Edmund の一部の品の .zmx の形）
#[test]
fn old_zmx_unindented_surfaces() {
    let txt = "NAME 22163\nUNIT MM X W X CM\nENPD 12\nFTYP 0 0\nWAVM 1 0.5876\nPWAV 1\n\
SURF 0\nCURV 0\nDISZ INFINITY\nSURF 1\nstop\nCOMM 22163\nCURV 0.1\nDISZ 2\n\
GLAS ___BLANK 1 0 1.5168 64.17 0 0 0 0 0\nDIAM 5.5\nOEMA 0.5\nSURF 2\nCURV -0.1\nDISZ 10\n\
MAZH 0 0\nDIAM 5.5\nSURF 3\nCURV 0\nDISZ 0\n";
    let raw = zmx::parse_text(txt).unwrap();
    let s = zmx::build(
        &raw,
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        &[],
        None,
    )
    .unwrap();
    assert_eq!(s.stop(), 1);
    assert!((s.surfaces[1].c - 0.1).abs() < 1e-12);
    assert!((s.surfaces[2].c + 0.1).abs() < 1e-12);
}

#[test]
fn registered_lens_items_import_by_vendor_and_part() {
    let lbp = root().join("examples/lenses/LBP");
    let reg = lensbench_project::Registered::load(std::slice::from_ref(&lbp)).unwrap();
    let mk = |src: &str| {
        let s = format!(
            r#"{{"format": "lensbench-project", "format_version": 2, "name": "c", {HEAD}
            "blocks": [{{"type": "stop", "semi": 4}}, {{"type": "air", "t": 5}},
              {{"type": "import", "id": "L", "source": {src}}}, {{"type": "air", "t": 50}}]}}"#
        );
        let p: Project = serde_json::from_str(&s).unwrap();
        let e = Env {
            catalog: Some(&reg),
            ..env_at(&root())
        };
        expand(&p, &e, &ExpandOpts::default()).map(|x| x.system)
    };
    let path = lbp
        .join("parts.json")
        .display()
        .to_string()
        .replace('\\', "/");
    let a = mk(&format!(
        r#"{{"user": {{"path": "{path}", "item": "SL-254-50"}}}}"#
    ))
    .unwrap();
    let b = mk(r#"{"catalog": {"vendor": "lb", "part": "sl-254-50"}}"#).unwrap();
    assert_eq!(a.surfaces.len(), b.surfaces.len());
    same_rays(&a, &b, 1e-12);
    let e = mk(r#"{"catalog": {"vendor": "LB", "part": "SL-999"}}"#).unwrap_err();
    assert!(e.to_string().contains("no such item"), "{e}");
}

/// 見本のカメラ・光源のカタログ（examples/lenses/LBD/devices.json）
fn devices() -> UserCatalog {
    UserCatalog::load(&root().join("examples/lenses/LBD/devices.json")).unwrap()
}

#[test]
fn camera_items_give_the_project_sensor_of_the_mode() {
    let c = devices();
    let (s, notes) = c.camera_sensor("CAM-5M-GE", None, None).unwrap();
    // 既定のモード 12bit の飽和・雑音・ビット数、センサは sensors の LB-S5M から
    assert_eq!((s.full_well, s.read_noise, s.bits), (10500.0, 2.2, 12));
    assert_eq!(s.pixels, [2448, 2048]);
    assert!(notes.is_empty(), "{notes:?}");
    let (s8, _) = c.camera_sensor("CAM-5M-GE", Some("8bit"), None).unwrap();
    assert_eq!((s8.bits, s8.read_noise), (8, 2.4));
    // 同じセンサの機種違いは同じ量子効率
    let (u3, _) = c.camera_sensor("CAM-5M-U3", None, None).unwrap();
    assert_eq!(u3.qe, s.qe);
    let e = c
        .camera_sensor("CAM-5M-GE", Some("10bit"), None)
        .unwrap_err();
    assert!(e.to_string().contains("no such mode"), "{e}");
    // カラーは色を選ばなければ色の格子のまま（色ごとの QE）、選べばその色だけ
    let (all, _) = c.camera_sensor("CAM-5C-GE", None, None).unwrap();
    assert_eq!(all.cells().len(), 3);
    let (g, notes) = c
        .camera_sensor(
            "CAM-5C-GE",
            None,
            Some(lensbench_project::light::Channel::G),
        )
        .unwrap();
    assert!(g.qe_at(0.53).unwrap() > 0.5);
    assert!(
        notes.iter().any(|n| n.contains("read from a graph")),
        "{notes:?}"
    );
    // 1 点だけの量子効率は注意つきで数のまま
    let (one, notes) = c.camera_sensor("CAM-2M-SPEC", None, None).unwrap();
    assert_eq!(one.qe_at(0.9).unwrap(), 0.65);
    assert!(
        notes.iter().any(|n| n.contains("single value")),
        "{notes:?}"
    );
    assert!(c.camera_sensor("SLD-840", None, None).is_err());
}

/// レンズ交換式カメラの品: マウントの規格・X-Trans・板の厚さと飽和の出どころ
#[test]
fn interchangeable_lens_camera_marks_what_is_not_from_the_maker() {
    use lensbench_project::device_item::{standard_flange_back, CameraItem, MOUNTS};
    use serde_json::json;
    let c = devices();
    let cam = c.items["CAM-24X-ILC"].camera().unwrap();
    assert_eq!(cam.flange_back(), Some((17.7, true)));
    let (s, notes) = c.camera_sensor("CAM-24X-ILC", None, None).unwrap();
    assert!(s.filter.as_ref().unwrap().xtrans);
    assert_eq!(
        notes,
        ["the full well and read noise are estimates (likely 25000 to 45000 e- and 2 to 5 e-)"]
    );
    // 同じ文字の別のマウントは、メーカーの名前で分ける。文字だけの名前は規格を引かない
    assert_eq!(standard_flange_back("hasselblad x"), Some(18.14));
    assert_eq!(standard_flange_back("X"), None);
    assert_eq!(standard_flange_back("F"), None);
    for (i, (n, f)) in MOUNTS.iter().enumerate() {
        assert!(*f > 0.0 && !MOUNTS[..i].iter().any(|(m, _)| m.eq_ignore_ascii_case(n)));
    }
    let good = serde_json::to_value(cam).unwrap();
    let check = |at: &str, v: serde_json::Value| {
        let mut j = good.clone();
        *j.pointer_mut(at).unwrap() = v;
        serde_json::from_value::<CameraItem>(j)
            .unwrap()
            .check(&Default::default())
    };
    let from = "/modes/ISO 200/from";
    check(
        from,
        json!({"third_party": {"author": "A", "url": "https://example.com"}}),
    )
    .unwrap();
    check(from, json!({"same_sensor": {"vendor": "LB", "part": "Z"}})).unwrap();
    let bad = |at: &str, v| check(at, v).unwrap_err();
    let e = bad(from, json!({"third_party": {"author": " ", "url": "u"}}));
    assert!(e.contains("author is empty"), "{e}");
    let e = bad(
        from,
        json!({"estimated": {"method": "m", "full_well": [1, 2], "read_noise": [2, 5]}}),
    );
    assert!(e.contains("must hold the value 30000"), "{e}");
    let e = bad("/window/0/from", json!({"patent": {"numbers": []}}));
    assert!(e.contains("give the patent numbers"), "{e}");
    let e = bad(
        "/window/0/from",
        json!({"patent": {"numbers": ["N"], "range_mm": [1.0, 2.0]}}),
    );
    assert!(e.contains("must hold the value 2.8"), "{e}");
    let e = bad("/window/0/from", json!({"vendor": {"url": ""}}));
    assert!(e.contains("url is empty"), "{e}");
}

#[test]
fn camera_without_qe_and_source_with_only_the_nominal_wavelength() {
    use lensbench_project::light::{Channel, NO_QE_NOTE};
    let c = devices();
    c.check_devices().unwrap();
    // QE の無い品はプロジェクトのセンサにも QE を書かない（偽の曲線を作らない）。QE を読む計算は QE = 1 で、注意を出す
    let (s, notes) = c.camera_sensor("CAM-2C-NOQE", None, None).unwrap();
    assert_eq!(s.qe, None);
    assert_eq!(s.cells().len(), 3);
    assert_eq!(s.qe_at(0.55).unwrap(), 1.0);
    assert_eq!(s.no_qe_note().as_deref(), Some(NO_QE_NOTE));
    assert!(notes.is_empty(), "{notes:?}");
    let (g, _) = c
        .camera_sensor("CAM-2C-NOQE", None, Some(Channel::G))
        .unwrap();
    assert_eq!((g.qe.clone(), g.filter.clone()), (None, None));
    assert_eq!(g.qe_at(1.0).unwrap(), 1.0);
    // QE のある品は注意なし
    let (q, _) = c.camera_sensor("CAM-5M-GE", None, None).unwrap();
    assert_eq!(q.no_qe_note(), None);
    // qe と qe_from は組
    let bad = |sensor: &str| {
        UserCatalog::from_json(&format!(
            r#"{{"sensors": {{"S": {sensor}}}, "items": {{}}}}"#
        ))
        .unwrap_err()
        .to_string()
    };
    let e = bad(r#"{"pixel_um": 3.45, "pixels": [10, 10], "qe": [[0.5, 0.5], [0.6, 0.5]]}"#);
    assert!(e.contains("sensor qe needs qe_from"), "{e}");
    let e =
        bad(r#"{"pixel_um": 3.45, "pixels": [10, 10], "qe_from": {"vendor_table": {"url": "u"}}}"#);
    assert!(e.contains("qe_from is only with qe"), "{e}");
    // 公称の波長だけの光源: 幅は無い（推定しない）。公称のスペクトルと出どころ nominal は組
    let l = c.items["LD-785-NOM"].light().unwrap();
    let (center, fwhm) = l.center_fwhm_um();
    assert_eq!(center, 0.785);
    assert!(fwhm.is_nan());
    // 引いても「仕様の中心と幅からのガウス形」の注意は出ない（公称の波長の注意は波長を作るときの 1 つだけ）
    let mut v: serde_json::Value = serde_json::from_str(
        r#"{"sources": [{"id": "s", "catalog": {"vendor": "LB", "part": "LD-785-NOM"}, "power_w": 1e-3}]}"#,
    )
    .unwrap();
    struct Cat;
    impl lensbench_project::CatalogAccess for Cat {
        fn zmx(&self, _: &str, _: &str) -> lensbench_core::Result<String> {
            Err("no zmx".into())
        }
        fn item_file(&self, _: &str, _: &str) -> Option<PathBuf> {
            Some(root().join("examples/lenses/LBD/devices.json"))
        }
    }
    let mut notes = Vec::new();
    lensbench_project::device_ref::resolve_value(&mut v, || Ok(Cat), &mut notes).unwrap();
    assert!(!notes.iter().any(|n| n.contains("Gaussian")), "{notes:?}");
    let light = |spectrum: &str, from: &str| {
        UserCatalog::from_json(&format!(
            r#"{{"items": {{"L": {{"kind": "source", "light": {{"class": "laser", "spectrum": {spectrum}, "spectrum_from": {from}}}}}}}}}"#
        ))
        .map_err(|e| e.to_string())
    };
    let e = light(
        r#"{"nominal": {"center_um": 0.785, "kind": "laser"}}"#,
        r#""gaussian_approx""#,
    )
    .unwrap_err();
    assert!(e.contains("gaussian_approx needs a gaussian"), "{e}");
    let e = light(
        r#"{"nominal": {"center_um": 0.785, "kind": "laser"}}"#,
        r#"{"vendor_table": {"url": "u"}}"#,
    )
    .unwrap_err();
    assert!(
        e.contains("nominal spectrum goes with spectrum_from nominal"),
        "{e}"
    );
    let e = light(
        r#"{"gaussian": {"center_um": 0.785, "fwhm_um": 0.001}}"#,
        r#""nominal""#,
    )
    .unwrap_err();
    assert!(
        e.contains("nominal spectrum goes with spectrum_from nominal"),
        "{e}"
    );
    let e = light(
        r#"{"nominal": {"center_um": 0, "kind": "laser"}}"#,
        r#""nominal""#,
    )
    .unwrap_err();
    assert!(e.contains("nominal center_um 0"), "{e}");
}

#[test]
fn polarizer_camera_carries_the_polarizer() {
    // カタログの qe は透過軸に沿った直線偏光での値。プロジェクトのセンサにはその表と偏光子（並びと消光比）を写し、
    // 偏光していない光の値（qe × (1 + 1/消光比) / 2）は qe_at が出す。EMVA 1288 の 1 点（偏光していない光）と比べても注意は出ない
    let c = devices();
    let (s, notes) = c.camera_sensor("CAM-5P-GE", None, None).unwrap();
    let want = 0.596 * (1.0 + 1.0 / 300.0) / 2.0;
    assert!(
        (s.qe_at(0.55).unwrap() - want).abs() < 1e-12,
        "{}",
        s.qe_at(0.55).unwrap()
    );
    // 消光比の表の外は端の値（0.35 µm は 0.45 µm の 120）
    assert!((s.qe_at(0.35).unwrap() - 0.342 * (1.0 + 1.0 / 120.0) / 2.0).abs() < 1e-12);
    assert!((s.qe_axis_at(0.55).unwrap() - 0.596).abs() < 1e-12);
    let pol = &s
        .filter
        .as_ref()
        .expect("the polarizer is carried")
        .polarizer
        .as_ref()
        .unwrap();
    assert_eq!(pol.extinction_at(0.55, None).unwrap(), 300.0);
    assert_eq!(pol.layout.len(), 4);
    assert!(
        !notes.iter().any(|n| n.contains("EMVA 1288 value")),
        "{notes:?}"
    );
}

#[test]
fn color_polarizer_camera_carries_the_channel_extinction() {
    // カラーの偏光（偏光子の下にベイヤー）: 色を選び、その色の消光比を写す（偏光していない光の値はその消光比で）
    use lensbench_project::light::Channel;
    let c = devices();
    let spec = c.items["CAM-5PC-GE"]
        .camera()
        .unwrap()
        .sensor_spec(&c.sensors)
        .unwrap();
    assert_eq!(spec.filter.name(), "bayer_polarizer");
    assert!(spec.filter.is_color());
    let (g, notes) = c
        .camera_sensor("CAM-5PC-GE", None, Some(Channel::G))
        .unwrap();
    let table = |ch: Channel| match spec.qe.as_ref().unwrap().pick(Some(ch)).unwrap() {
        lensbench_project::light::Qe::Table(t) => t,
        q => panic!("a table: {q:?}"),
    };
    let axis = table(Channel::G);
    let at = |t: &[[f64; 2]], l: f64| lensbench_project::light::interp(t, l).unwrap();
    // 0.525 µm の緑の消光比は表 [[0.5, 250], [0.55, 300]] の間の 275（qe も 0.5・0.55 の点の間を線形に）
    let want = |l: f64, er: f64| at(&axis, l) * (1.0 + 1.0 / er) / 2.0;
    assert!((g.qe_at(0.55).unwrap() - want(0.55, 300.0)).abs() < 1e-12);
    assert!((g.qe_at(0.5).unwrap() - want(0.5, 250.0)).abs() < 1e-12);
    // 赤は赤の表（0.6 µm で 150）
    let (r, _) = c
        .camera_sensor("CAM-5PC-GE", None, Some(Channel::R))
        .unwrap();
    let axis_r = table(Channel::R);
    assert!((r.qe_at(0.6).unwrap() - at(&axis_r, 0.6) * (1.0 + 1.0 / 150.0) / 2.0).abs() < 1e-12);
    assert_eq!(
        r.filter
            .as_ref()
            .unwrap()
            .polarizer
            .as_ref()
            .unwrap()
            .extinction_at(0.6, None)
            .unwrap(),
        150.0
    );
    assert!(
        !notes.iter().any(|n| n.contains("EMVA 1288 value")),
        "{notes:?}"
    );
}

#[test]
fn sensor_filter_grid_is_checked() {
    let bad = |filter: &str, qe: &str| {
        UserCatalog::from_json(&format!(
            r#"{{"sensors": {{"S": {{"pixel_um": 3.45, "pixels": [10, 10], "filter": {filter}, "qe": {qe}, "qe_from": {{"vendor_table": {{"url": "u"}}}}}}}}, "items": {{}}}}"#
        ))
        .unwrap_err()
        .to_string()
    };
    let one = "[[0.5, 0.5]]";
    let rgb = r#"{"r": [[0.5, 0.5]], "g": [[0.5, 0.5]], "b": [[0.5, 0.5]]}"#;
    let pol = r#""polarizer": {"layout": [90, 45, 135, 0]}"#;
    let e = bad("{}", one);
    assert!(e.contains("needs bayer, xtrans or polarizer"), "{e}");
    let e = bad(&format!(r#"{{"bayer_cell": 2, {pol}}}"#), one);
    assert!(e.contains("bayer_cell is only with bayer"), "{e}");
    let e = bad(
        &format!(r#"{{"bayer": "RGGB", "bayer_cell": 0, {pol}}}"#),
        rgb,
    );
    assert!(e.contains("bayer_cell 0"), "{e}");
    // カラーの偏光も qe は r・g・b
    let e = bad(
        &format!(r#"{{"bayer": "RGGB", "bayer_cell": 2, {pol}}}"#),
        one,
    );
    assert!(e.contains("r, g and b"), "{e}");
    // 色ごとの消光比はカラーだけ、どの色も 1 以上
    let ext_rgb = r#""extinction": {"r": [[0.6, 100]], "g": [[0.5, 200]], "b": [[0.45, 0.5]]}"#;
    let e = bad(
        &format!(r#"{{"polarizer": {{"layout": [90, 45, 135, 0], {ext_rgb}}}}}"#),
        one,
    );
    assert!(e.contains("extinction r, g and b are for a color"), "{e}");
    let e = bad(
        &format!(
            r#"{{"bayer": "RGGB", "bayer_cell": 2, "polarizer": {{"layout": [90, 45, 135, 0], {ext_rgb}}}}}"#
        ),
        rgb,
    );
    assert!(
        e.contains("polarizer extinction b 0.5 at 0.45 µm (1 or more)"),
        "{e}"
    );
    // 書いた形のまま書き戻す（bayer_cell 1 は書かない）
    let ok = UserCatalog::from_json(&format!(
        r#"{{"sensors": {{"S": {{"pixel_um": 3.45, "pixels": [10, 10], "filter": {{"bayer": "GBRG", "bayer_cell": 1}}, "qe": {rgb}, "qe_from": {{"vendor_table": {{"url": "u"}}}}}}}}, "items": {{}}}}"#
    ))
    .unwrap();
    let v = serde_json::to_value(&ok.sensors["S"].filter).unwrap();
    assert_eq!(v, serde_json::json!({"bayer": "GBRG"}));
}

#[test]
fn camera_qe_far_from_the_emva_point_is_noted() {
    let mut c = devices();
    let Some(lensbench_project::device_item::CameraItem { modes, .. }) = c
        .items
        .get_mut("CAM-5M-GE")
        .and_then(|i| match &mut i.body {
            lensbench_project::ItemBody::Camera(cam) => Some(cam),
            _ => None,
        })
    else {
        panic!("a camera")
    };
    modes.get_mut("12bit").unwrap().qe_at = Some([0.525, 0.5]);
    let (_, notes) = c.camera_sensor("CAM-5M-GE", None, None).unwrap();
    assert!(
        notes.iter().any(|n| n.contains("EMVA 1288 value is 0.5")),
        "{notes:?}"
    );
}

/// QE が IRCF を含まない品（`qe_includes_ircf: false`）は、IRCF の透過率を QE に掛ける。含むなら掛けず、分からなければ
/// 掛けずに注意
#[test]
fn camera_qe_takes_the_ircf_transmission_when_it_does_not_include_it() {
    use lensbench_project::light::Channel;
    let mut c = devices();
    let (with, notes) = c
        .camera_sensor("CAM-5C-GE", None, Some(Channel::G))
        .unwrap();
    assert!(!notes.iter().any(|n| n.contains("IR cut")), "{notes:?}");
    let set = |c: &mut UserCatalog, v: Option<bool>| match &mut c
        .items
        .get_mut("CAM-5C-GE")
        .unwrap()
        .body
    {
        lensbench_project::ItemBody::Camera(cam) => cam.qe_includes_ircf = v,
        _ => panic!("a camera"),
    };
    set(&mut c, Some(true));
    let (bare, notes) = c
        .camera_sensor("CAM-5C-GE", None, Some(Channel::G))
        .unwrap();
    assert!(!notes.iter().any(|n| n.contains("IR cut")), "{notes:?}");
    // 透過率の表: 0.4〜0.65 µm で 0.9〜0.92、0.7 µm で 0.05
    let r = with.qe_at(0.55).unwrap() / bare.qe_at(0.55).unwrap();
    assert!((r - (0.9 + 0.02 * 0.15 / 0.25)).abs() < 1e-12, "{r}");
    let r = with.qe_at(0.7).unwrap() / bare.qe_at(0.7).unwrap();
    assert!((r - 0.05).abs() < 1e-12, "{r}");
    set(&mut c, None);
    let (unknown, notes) = c
        .camera_sensor("CAM-5C-GE", None, Some(Channel::G))
        .unwrap();
    assert_eq!(unknown.qe, bare.qe);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("unknown whether the QE includes the IR cut filter")),
        "{notes:?}"
    );
}

/// ステージの品: 動き・ストローク・分解能を読む。ストロークは 0 より大きく、種類 stage には欄 stage が要り、カメラと一緒には持てない
#[test]
fn stage_items_are_read_and_checked() {
    let read = |items: &str| UserCatalog::from_json(&format!(r#"{{"items": {items}}}"#));
    let c = read(r#"{"S": {"stage": {"motion": "linear", "travel": 25, "resolution": 0.001}}}"#)
        .unwrap();
    let it = &c.items["S"];
    assert_eq!(
        it.kind,
        Some(lensbench_project::catalog_spec::ItemKind::Stage)
    );
    let st = it.stage().unwrap();
    assert_eq!(
        st.motion,
        lensbench_project::device_item::StageMotion::Linear
    );
    assert_eq!((st.travel, st.resolution), (Some(25.0), Some(0.001)));
    let bad = |items: &str| read(items).unwrap_err().to_string();
    let e = bad(r#"{"S": {"stage": {"motion": "rotary", "travel": 0}}}"#);
    assert!(e.contains("items.S") && e.contains("stage travel 0"), "{e}");
    let e = bad(r#"{"S": {"kind": "stage"}}"#);
    assert!(e.contains("kind stage needs stage"), "{e}");
    let e = bad(
        r#"{"S": {"stage": {"motion": "linear"}, "light": {"class": "led", "spectrum": {"gaussian": {"center_um": 0.5, "fwhm_um": 0.02}}, "spectrum_from": "gaussian_approx"}}}"#,
    );
    assert!(
        e.contains("more than one of a camera, a light source and a stage"),
        "{e}"
    );
}

#[test]
fn camera_and_source_items_are_checked_when_read() {
    let bad = |items: &str, sensors: &str| {
        UserCatalog::from_json(&format!(r#"{{"sensors": {sensors}, "items": {items}}}"#))
            .unwrap_err()
            .to_string()
    };
    let s = r#"{"S": {"pixel_um": 3.45, "pixels": [10, 10], "qe": [[0.4, 0.5], [0.7, 0.6]], "qe_from": {"vendor_table": {"url": "u"}}}}"#;
    let mode = r#"{"bits": 12, "from": "emva1288", "full_well": 1000, "read_noise": 2}"#;
    let e = bad(r#"{"C": {"camera": {"sensor_model": "T"}}}"#, s);
    assert!(e.contains("items.C") && e.contains("no such sensor"), "{e}");
    let e = bad(
        &format!(
            r#"{{"C": {{"camera": {{"sensor_model": "S", "sensor": {}}}}}}}"#,
            &s[6..s.len() - 1]
        ),
        s,
    );
    assert!(e.contains("one of sensor_model and sensor"), "{e}");
    let e = bad(
        &format!(
            r#"{{"C": {{"camera": {{"sensor_model": "S", "modes": {{"a": {mode}, "b": {mode}}}}}}}}}"#
        ),
        s,
    );
    assert!(e.contains("default mode"), "{e}");
    let e = bad(
        r#"{"C": {"kind": "lens", "camera": {"sensor_model": "S"}}}"#,
        s,
    );
    assert!(e.contains("kind lens for a camera"), "{e}");
    let e = bad(r#"{"C": {"kind": "camera"}}"#, s);
    assert!(e.contains("kind camera needs camera"), "{e}");
    let e = bad(
        r#"{"C": {"camera": {"sensor_model": "S"}, "mech": {"length": 10, "outer_diameter": 25}}}"#,
        s,
    );
    assert!(e.contains("a camera, light source or stage with"), "{e}");
    // 1 つの数の量子効率は single_point だけ、カラーは r・g・b
    let e = bad(
        "{}",
        r#"{"S": {"pixel_um": 3.45, "pixels": [10, 10], "qe": 0.5, "qe_from": {"vendor_table": {"url": "u"}}}}"#,
    );
    assert!(e.contains("sensors.S") && e.contains("single_point"), "{e}");
    let e = bad(
        "{}",
        r#"{"S": {"pixel_um": 3.45, "pixels": [10, 10], "filter": {"bayer": "RGGB"}, "qe": [[0.5, 0.5]], "qe_from": {"vendor_table": {"url": "u"}}}}"#,
    );
    assert!(e.contains("r, g and b"), "{e}");
    let e = bad(
        r#"{"L": {"light": {"class": "led", "spectrum": {"table": [[0.5, 1]]}, "spectrum_from": "gaussian_approx"}}}"#,
        "{}",
    );
    assert!(e.contains("gaussian_approx needs a gaussian"), "{e}");
    let e = bad(
        r#"{"L": {"light": {"class": "led", "spectrum": {"gaussian": {"center_um": 0.5, "fwhm_um": 0.03}}, "spectrum_from": "gaussian_approx", "power_max_w": 0}}}"#,
        "{}",
    );
    assert!(e.contains("power_max_w 0"), "{e}");
    // 同じセンサの曲線は、測った点が無ければ合わせる波長を書かずに写せる。書いたなら 0 より大きい
    let copied = |at: &str| {
        format!(
            r#"{{"S": {{"pixel_um": 3.45, "pixels": [10, 10], "qe": [[0.5, 0.5]], "qe_from": {{"same_sensor": {{"vendor": "V", "sensor": "X"{at}}}}}}}}}"#
        )
    };
    let c = UserCatalog::from_json(&format!(
        r#"{{"sensors": {}, "items": {{"C": {{"camera": {{"sensor_model": "S"}}}}}}}}"#,
        copied("")
    ))
    .unwrap();
    let notes = c.items["C"]
        .camera()
        .unwrap()
        .sensor_spec(&c.sensors)
        .unwrap()
        .qe_from
        .as_ref()
        .and_then(|f| f.note());
    assert_eq!(
        notes.as_deref(),
        Some("the QE curve is copied from V X (not measured on this camera)")
    );
    let e = bad("{}", &copied(r#", "scaled_at_um": 0"#));
    assert!(e.contains("qe_from wavelength 0"), "{e}");
    // 相対の形を見積もった高さに合わせた曲線: 高さの範囲が曲線の一番高い値を含む
    let estimated = |shape: &str, peak: &str| {
        format!(
            r#"{{"S": {{"pixel_um": 3.45, "pixels": [10, 10], "qe": [[0.5, 0.6], [0.6, 0.3]], "qe_from": {{"estimated": {{"shape": "{shape}", "author": "A", "url": "u", "peak": {peak}}}}}}}}}"#
        )
    };
    let c = UserCatalog::from_json(&format!(
        r#"{{"sensors": {}, "items": {{"C": {{"camera": {{"sensor_model": "S"}}}}}}}}"#,
        estimated("X", "[0.45, 0.8]")
    ))
    .unwrap();
    let (s, notes) = c.camera_sensor("C", None, None).unwrap();
    assert_eq!(s.qe_at(0.5).unwrap(), 0.6);
    assert!(
        notes.iter().any(|n| n
            == "the QE is an estimate: the relative curve of X measured by A, scaled to an assumed peak (likely 0.45 to 0.8)"),
        "{notes:?}"
    );
    for (shape, peak, want) in [
        ("X", "[0.45, 0.5]", "the range must hold the value 0.6"),
        ("X", "[0.45, 1.2]", "qe_from estimated peak 1.2"),
        (" ", "[0.45, 0.8]", "shape is empty"),
    ] {
        let e = bad("{}", &estimated(shape, peak));
        assert!(e.contains(want), "{e}");
    }
    // 見本は読めて、書き戻しても同じ
    let c = devices();
    let again = UserCatalog::from_json(&c.to_json()).unwrap();
    assert_eq!(again.to_json(), c.to_json());
    assert_eq!(
        c.items["SLD-840"].kind,
        Some(lensbench_project::catalog_spec::ItemKind::Source)
    );
    let (center, fwhm) = c.items["SLD-840"].light().unwrap().center_fwhm_um();
    assert!(
        (center - 0.84).abs() < 1e-3 && (fwhm - 0.0414).abs() < 2e-3,
        "{center} {fwhm}"
    );
}

/// カメラ・ステージの品はブロックとして置けない
#[test]
fn camera_items_are_not_placed_as_blocks() {
    let l = root().join("examples/lenses");
    let reg = lensbench_project::Registered::load(&[l.join("LBD"), l.join("LBS")]).unwrap();
    for part in ["CAM-5M-GE", "LS-25"] {
        let s = format!(
            r#"{{"format": "lensbench-project", "format_version": 2, "name": "c", {HEAD}
            "blocks": [{{"type": "stop", "semi": 4}}, {{"type": "air", "t": 5}},
              {{"type": "import", "id": "C", "source": {{"catalog": {{"vendor": "LB", "part": "{part}"}}}}}}]}}"#
        );
        let p: Project = serde_json::from_str(&s).unwrap();
        let e = Env {
            catalog: Some(&reg),
            ..env_at(&root())
        };
        let err = expand(&p, &e, &ExpandOpts::default()).unwrap_err();
        assert!(
            err.to_string().contains("not placed as a block"),
            "{part}: {err}"
        );
    }
}

#[test]
fn color_polarizer_camera_without_a_channel_has_every_cell() {
    // 色を選ばなければ色と偏光子の格子のまま: RGGB の色の升 2 画素 × 偏光子 [90, 45, 135, 0] の 4×4 の周期に 12 組
    use lensbench_project::light::Channel;
    let c = devices();
    let (s, _) = c.camera_sensor("CAM-5PC-GE", None, None).unwrap();
    let f = s.filter.as_ref().unwrap();
    assert_eq!((f.period(), f.bayer_cell), (4, 2));
    let cells = s.cells();
    let names: Vec<String> = cells.iter().map(|c| c.name()).collect();
    assert_eq!(
        names,
        ["r90", "r45", "g90", "g45", "r135", "r0", "g135", "g0", "b90", "b45", "b135", "b0"]
    );
    // 緑は周期の中に 2 画素（右上の升と左下の升）、ほかは 1 画素
    let g90 = &cells[2];
    assert_eq!(g90.at, vec![[0, 2], [2, 0]]);
    assert!(cells
        .iter()
        .all(|c| c.at.len() == if c.channel == Some(Channel::G) { 2 } else { 1 }));
    // 組の画素の数の和はセンサの画素の数
    let n: u64 = cells.iter().map(|c| c.count(s.pixels)).sum();
    assert_eq!(n, u64::from(s.pixels[0]) * u64::from(s.pixels[1]));
    // 組の QE は色の表（透過軸に沿った直線偏光）、偏光していない光はその色の消光比で
    let (r, _) = c
        .camera_sensor("CAM-5PC-GE", None, Some(Channel::R))
        .unwrap();
    let r45 = &cells[1];
    assert_eq!(
        s.cell_qe_axis_at(r45, 0.6).unwrap(),
        r.qe_axis_at(0.6).unwrap()
    );
    assert_eq!(s.cell_qe_at(r45, 0.6).unwrap(), r.qe_at(0.6).unwrap());
    // 偏光していない光の QE は組の画素の数で重みを付けた平均（R 1・G 2・B 1）
    let (g, _) = c
        .camera_sensor("CAM-5PC-GE", None, Some(Channel::G))
        .unwrap();
    let (b, _) = c
        .camera_sensor("CAM-5PC-GE", None, Some(Channel::B))
        .unwrap();
    let l = 0.55;
    let mean = (r.qe_at(l).unwrap() + 2.0 * g.qe_at(l).unwrap() + b.qe_at(l).unwrap()) / 4.0;
    assert!((s.qe_at(l).unwrap() - mean).abs() < 1e-15);
    // 書き戻して読んでも同じ（プロジェクトのセンサの形）
    let back: lensbench_project::Sensor =
        serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
    assert_eq!(back, s);
    back.check().unwrap();
}
