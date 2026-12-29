//! 機構部品のケラレ: 系に置いた穴（円柱）で切れる光線を数える
use lensbench_core::mech::vignetting;
use lensbench_core::system::FieldSel;
use lensbench_project::{expand, Env, ExpandOpts, Project};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root().join("examples/lenses/LBP"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

/// 平行光（EPD 10）が絞りから 40 mm 進んで単レンズに入る系。`mechanics` は置く機構部品、
/// `aperture` は絞りから 10 mm に置く円の開口の半径（比べる用）
fn system(mechanics: &str, aperture: Option<f64>) -> lensbench_core::System {
    let ap = match aperture {
        Some(r) => format!(
            r#"{{"type": "air", "t": 10}}, {{"type": "surfaces", "id": "ap", "surfaces": [{{"aperture": {{"type": "circular", "max": {r}}}}}]}}, {{"type": "air", "t": 30}}"#
        ),
        None => r#"{"type": "air", "t": 40}"#.into(),
    };
    let p = Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
        "fields": {{"points": [[0, 0], [0, 5]]}},
        "blocks": [{{"type": "stop", "id": "stop"}}, {ap},
          {{"type": "lens", "id": "L1", "source": {{"surfaces": [{{ "radius": 50, "t": 4, "medium": "N-BK7" }}, {{"radius": -50}}]}}}},
          {{"type": "air", "t": 45}}],
        "mechanics": [{mechanics}]}}"#
    ))
    .unwrap();
    expand(&p, &env(), &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap()
}

fn pupil(n: usize) -> (Vec<f64>, Vec<f64>) {
    let (mut px, mut py) = (Vec::new(), Vec::new());
    for iy in 0..n {
        for ix in 0..n {
            let x = -1.0 + 2.0 * ix as f64 / (n - 1) as f64;
            let y = -1.0 + 2.0 * iy as f64 / (n - 1) as f64;
            if x * x + y * y <= 1.0 {
                px.push(x);
                py.push(y);
            }
        }
    }
    (px, py)
}

/// 長さ 0 の穴は、同じ位置の円の開口と同じ光線を切る
#[test]
fn thin_bore_matches_a_circular_aperture() {
    let (px, py) = pupil(31);
    for r in [3.5, 4.6] {
        let m = system(
            &format!(
                r#"{{"name": "ring", "mech": {{"bores": [{{"z0": 10, "z1": 10, "diameter": {}}}]}}, "on": {{"block": "stop"}}}}"#,
                2.0 * r
            ),
            None,
        );
        assert_eq!(m.mechanics.len(), 1);
        let a = system("", Some(r));
        let v = vignetting(&m, &m.mechanics, &[0, 1], &[0], &px, &py).unwrap();
        for (k, f) in [0usize, 1].iter().enumerate() {
            let t = a
                .try_trace(FieldSel::Index(*f), &px, &py, Some(0), None, false)
                .unwrap();
            let cut = t.rays.iter().filter(|x| x.vig != 0).count();
            assert!(cut > 0);
            assert_eq!(v[k].clipped[0], cut, "半径 {r} 視野 {f}");
            assert_eq!(v[k].first[0], cut);
            assert_eq!(v[k].passed, px.len() - cut);
            assert_eq!(v[k].optical, 0);
        }
    }
}

/// チューブ（長さのある穴）: 斜めの視野は、穴の出口の端で切れる。軸上は内径が光束より太ければ切れない
#[test]
fn tube_clips_the_oblique_field_at_its_exit() {
    let (px, py) = pupil(31);
    // 絞りから 5〜35 mm、内径 11（光束の半径 5、5° の視野は 35 mm で 3.06 mm ずれる）
    let m = system(
        r#"{"name": "tube", "mech": {"bores": [{"z0": 0, "z1": 30, "diameter": 11}], "length": 30, "outer_diameter": 14}, "on": {"block": "stop"}, "offset": [0, 0, 5]}"#,
        None,
    );
    let v = vignetting(&m, &m.mechanics, &[0, 1], &[0], &px, &py).unwrap();
    assert_eq!(v[0].clipped[0], 0);
    // 出口（35 mm）の位置の円の開口と同じ
    let thin = system(
        r#"{"mech": {"bores": [{"z0": 35, "z1": 35, "diameter": 11}]}, "on": {"block": "stop"}}"#,
        None,
    );
    let w = vignetting(&thin, &thin.mechanics, &[1], &[0], &px, &py).unwrap();
    assert!(v[1].clipped[0] > 0);
    assert_eq!(v[1].clipped[0], w[0].clipped[0]);
}

/// 2 つの部品: 最初に切った部品にだけ first を数える。ブロックの面と offset で置ける
#[test]
fn first_clip_goes_to_the_earlier_part() {
    let (px, py) = pupil(21);
    let m = system(
        r#"{"name": "front", "mech": {"bores": [{"z0": 0, "z1": 2, "diameter": 8}]}, "on": {"block": "stop"}, "offset": [0, 0, 5]},
           {"name": "back", "mech": {"bores": [{"z0": 0, "z1": 2, "diameter": 7}]}, "on": {"block": "L1", "surface": 1}, "offset": [0, 0, 2]}"#,
        None,
    );
    let v = vignetting(&m, &m.mechanics, &[0], &[0], &px, &py).unwrap();
    let r = &v[0];
    // 軸上の平行光（半径 5）は前の穴（半径 4）で切れ、レンズの後で光束は細くなる
    assert!(r.first[0] > 0);
    assert!(r.clipped[0] >= r.first[0]);
    assert_eq!(r.first[0] + r.first[1] + r.passed + r.optical, r.launched);
    assert!(r.clipped[1] >= r.first[1]);
    // 置いた面: stop は面 1、L1 の面 1（後面）は系の面 3
    assert_eq!(m.mechanics[0].surface, 1);
    assert_eq!(m.mechanics[1].surface, 3);
}

/// カタログの機構部品（LBP の例）と、誤りの書き方
#[test]
fn catalog_parts_and_errors() {
    let m = system(
        r#"{"source": {"user": {"path": "parts.json", "item": "TUBE-25-30"}}, "on": {"block": "stop"}}"#,
        None,
    );
    assert_eq!(m.mechanics[0].name, "TUBE-25-30");
    assert!(!m.mechanics[0].bores.is_empty());
    for bad in [
        // 機構でない品
        r#"{"source": {"user": {"path": "parts.json", "item": "WIN-254-3"}}, "on": {"block": "stop"}}"#,
        // 部品が無い
        r#"{"on": {"block": "stop"}}"#,
        // 内径が 0
        r#"{"mech": {"bores": [{"z0": 0, "z1": 1, "diameter": 0}]}}"#,
        // 面の番号が範囲外
        r#"{"mech": {"bores": [{"z0": 0, "z1": 1, "diameter": 5}]}, "on": {"block": "stop", "surface": 9}}"#,
    ] {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 40}}], "mechanics": [{bad}]}}"#
        ))
        .unwrap();
        assert!(
            expand(&p, &env(), &ExpandOpts::default())
                .map(|x| x.system)
                .is_err(),
            "{bad}"
        );
    }
}

/// 配置の確認の系: 絞りから 20 mm に厚さ 5・半径 12.7 の単レンズ L1
fn fit_system(mechanics: &str) -> lensbench_core::System {
    let p = Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
        "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 20}},
          {{"type": "lens", "id": "L1", "source": {{"surfaces": [{{ "radius": 60, "t": 5, "medium": "N-BK7", "semi": 12.7 }}, {{"radius": -60, "semi": 12.7}}]}}}},
          {{"type": "air", "t": 50}}],
        "mechanics": [{mechanics}]}}"#
    ))
    .unwrap();
    expand(&p, &env(), &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap()
}

fn kinds(s: &lensbench_core::System) -> Vec<(&'static str, usize, Option<usize>, f64)> {
    lensbench_core::mech::fit_check(s, &s.mechanics)
        .unwrap()
        .into_iter()
        .map(|f| (f.kind, f.part, f.other, f.value))
        .collect()
}

/// 部品の断面の輪: 穴の端で区切り、内側は穴の半径（保持径 22 より細い受けの段も、書いてある径のまま）
#[test]
fn profile_rings() {
    let s = fit_system(
        r#"{"mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 20}, {"z0": 3, "z1": 10, "diameter": 24}], "length": 12, "outer_diameter": 30, "holds": {"diameter": 22}}, "on": {"block": "stop"}}"#,
    );
    let p = &s.mechanics[0];
    assert_eq!(
        p.profile(),
        vec![
            [0.0, 3.0, 10.0, 15.0],
            [3.0, 10.0, 12.0, 15.0],
            [10.0, 12.0, 0.0, 15.0]
        ]
    );
    // どの穴も保持径より細ければ、一番太い穴だけを保持径まで広げる（段は残る）
    let u = fit_system(
        r#"{"mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 20}, {"z0": 3, "z1": 10, "diameter": 24}], "outer_diameter": 30, "holds": {"diameter": 25}}, "on": {"block": "stop"}}"#,
    );
    assert_eq!(
        u.mechanics[0].profile(),
        vec![[0.0, 3.0, 10.0, 15.0], [3.0, 10.0, 12.5, 15.0]]
    );
    // 光軸を折る部品の枝は広げない（素子は穴に斜めで、穴に入らない）
    let mut f = u.mechanics[0].clone();
    f.fold_with = "exit".into();
    assert_eq!(f.profile()[1][2], 12.0);
    // 外径なしは一番太い穴 + 1.5
    let t = fit_system(
        r#"{"mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 20}]}, "on": {"block": "stop"}}"#,
    );
    assert_eq!(t.mechanics[0].outer(), 11.5);
}

#[test]
fn fit_collision_protrude_loose() {
    // チューブ（保持径 25.4）に収まる: 何もない
    let ok = fit_system(
        r#"{"source": {"user": {"path": "parts.json", "item": "TUBE-25-30"}}, "on": {"block": "stop"}, "offset": [0, 0, 5], "holds": ["L1"]}"#,
    );
    assert_eq!(ok.mechanics[0].holds, vec![2, 3]);
    assert!(kinds(&ok).is_empty(), "{:?}", kinds(&ok));
    // 内径 20 の筒: レンズの縁（半径 12.7）が壁に 2.7 mm 当たる（前後の面）
    let hit = fit_system(
        r#"{"mech": {"bores": [{"z0": 0, "z1": 40, "diameter": 20}], "outer_diameter": 30}, "on": {"block": "stop"}}"#,
    );
    let k = kinds(&hit);
    assert_eq!(k.len(), 2);
    for (kind, _, _, v) in &k {
        assert_eq!(*kind, "collision");
        assert!((v - 2.7).abs() < 1e-9);
    }
    // 肉の薄い細い筒（内径 13.58、外径 17.8）: 量は筒の肉厚（2.1）でなく、縁が内壁から外へ出た長さ
    let thin = fit_system(
        r#"{"mech": {"bores": [{"z0": 0, "z1": 40, "diameter": 13.58}], "outer_diameter": 17.8}, "on": {"block": "stop"}}"#,
    );
    let k = kinds(&thin);
    assert_eq!(k.len(), 2, "{k:?}");
    for (kind, _, _, v) in &k {
        assert_eq!(*kind, "collision");
        assert!((v - (12.7 - 6.79)).abs() < 1e-9, "{v}");
    }
    // 長さ 22 の筒が L1 を保持: L1 は 20〜25 なので後ろが 3 mm 余りはみ出す（縁の矢高の分だけ短い）
    let out = fit_system(
        r#"{"mech": {"bores": [{"z0": 0, "z1": 22, "diameter": 23}], "outer_diameter": 30, "holds": {"diameter": 25.4}}, "on": {"block": "stop"}, "holds": ["L1"]}"#,
    );
    let k = kinds(&out);
    assert_eq!(k.iter().filter(|x| x.0 == "protrude").count(), 1, "{k:?}");
    let v = k.iter().find(|x| x.0 == "protrude").unwrap().3;
    assert!((v - 3.0).abs() < 1e-9, "{v}");
    // 保持径 30 に 25.4 のレンズ: 細い（注意）
    let loose = fit_system(
        r#"{"mech": {"bores": [{"z0": 0, "z1": 40, "diameter": 28}], "outer_diameter": 34, "holds": {"diameter": 30}}, "on": {"block": "stop"}, "holds": ["L1"]}"#,
    );
    let f = lensbench_core::mech::fit_check(&loose, &loose.mechanics).unwrap();
    assert_eq!(f.len(), 2);
    assert!(f
        .iter()
        .all(|x| x.kind == "loose" && !x.error && (x.value - 2.3).abs() < 1e-9));
}

/// 決まった座の無い部品・座を確かめていない部品は、座に合わせて置いたときだけ注意が出る（逆向きに置いても出る。面に置けば座は使わないので出ない）
#[test]
fn a_seat_that_is_not_fixed_is_noted_when_the_part_is_placed_by_it() {
    let seats = |kind: &str, how: &str| {
        let s = fit_system(&format!(
            r#"{{"mech": {{"bores": [{{"z0": 0, "z1": 40, "diameter": 25.6}}], "length": 40, "outer_diameter": 34,
                "holds": {{"diameter": 25.4, "seat_z": 0, "seat_kind": "{kind}"}}}}, "holds": ["L1"], {how}}}"#
        ));
        let f = lensbench_core::mech::fit_check(&s, &s.mechanics).unwrap();
        f.iter()
            .filter(|x| x.kind == "seat")
            .map(|x| (x.error, x.surface, x.message.clone()))
            .collect::<Vec<_>>()
    };
    for how in [r#""seat": true"#, r#""seat": true, "reversed": true"#] {
        for (kind, says) in [
            ("unverified", "is unverified"),
            ("adjustable", "no fixed seat"),
        ] {
            let v = seats(kind, how);
            assert_eq!(v.len(), 1, "{kind} {how}");
            assert!(!v[0].0 && v[0].1.is_some(), "{kind} {how}");
            assert!(v[0].2.contains(says), "{kind} {how}: {}", v[0].2);
        }
        assert!(seats("fixed", how).is_empty(), "{how}");
    }
    for kind in ["unverified", "adjustable"] {
        assert!(seats(kind, r#""on": {"block": "stop"}"#).is_empty());
    }
}

#[test]
fn fit_overlap_and_cage() {
    let tube = |z: f64, d: f64, o: f64| {
        format!(
            r#"{{"mech": {{"bores": [{{"z0": 0, "z1": 10, "diameter": {d}}}], "outer_diameter": {o}}}, "on": {{"block": "L1", "surface": 1}}, "offset": [0, 0, {z}]}}"#
        )
    };
    // 同じ位置に 2 本は重なる。端を突き合わせるのは重ならない。太い筒の穴の中の細い筒は重ならない
    let s = fit_system(&[tube(5.0, 20.0, 30.0), tube(8.0, 20.0, 30.0)].join(","));
    assert_eq!(kinds(&s), vec![("overlap", 0, Some(1), 0.0)]);
    let s = fit_system(&[tube(5.0, 20.0, 30.0), tube(15.0, 20.0, 30.0)].join(","));
    assert!(kinds(&s).is_empty());
    let s = fit_system(&[tube(5.0, 32.0, 40.0), tube(5.0, 20.0, 30.0)].join(","));
    assert!(kinds(&s).is_empty());
    // 離れた筒と、その先で重なる 2 本
    let far = [5.0, 60.0, 68.0].map(|z| tube(z, 20.0, 30.0)).join(",");
    assert_eq!(kinds(&fit_system(&far)), vec![("overlap", 1, Some(2), 0.0)]);
    // 横にずらした筒は重ならない
    let s = fit_system(&format!(
        "{},{}",
        tube(5.0, 20.0, 30.0),
        r#"{"mech": {"bores": [{"z0": 0, "z1": 10, "diameter": 20}], "outer_diameter": 30}, "on": {"block": "L1", "surface": 1}, "offset": [31, 0, 5]}"#
    ));
    assert!(kinds(&s).is_empty());
    // ケージ板 2 枚（間隔 30）: 板の前の端から後ろの端まで 8 + 30 + 8 = 46 mm のロッド
    let cage = |z: f64, sp: f64| {
        format!(
            r#"{{"mech": {{"bores": [{{"z0": 0, "z1": 8, "diameter": 22}}], "outer_diameter": 41, "rod_spacing": {sp}}}, "on": {{"block": "L1", "surface": 1}}, "offset": [0, 0, {z}]}}"#
        )
    };
    let s = fit_system(&[cage(5.0, 30.0), cage(43.0, 30.0)].join(","));
    let k = kinds(&s);
    assert_eq!(k.len(), 1);
    assert_eq!((k[0].0, k[0].1, k[0].2), ("rod", 0, Some(1)));
    assert!((k[0].3 - 46.0).abs() < 1e-9);
    let s = fit_system(&[cage(5.0, 30.0), cage(43.0, 60.0)].join(","));
    let k = kinds(&s);
    assert!(k.iter().any(|x| x.0 == "rod_mismatch"));
}

/// 枠付きのユーザーカタログの品（`frame`）を置くと、枠がガラスの最初の面に機構部品として付く。
/// 枠の座（0.4 mm）がガラスの前面に来て、縁（内径 21.2）が太い光束を切り、ガラスは枠に当たらない
#[test]
fn catalog_item_frame_is_placed_on_the_glass() {
    let dir = std::env::temp_dir().join(format!("lensbench-frame-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat = dir.join("framed.json");
    std::fs::write(
        &cat,
        r#"{"version": 2, "vendor": "LB", "items": {"F25": {
            "glass_catalogs": ["SCHOTT"], "kind": "filter",
            "blocks": [{"type": "lens", "source": {"surfaces": [{ "t": 2, "medium": "N-BK7", "semi": 11.95 }, {"semi": 11.95}]}}],
            "frame": {"bores": [{"z0": 0, "z1": 0.4, "diameter": 21.2}, {"z0": 0.4, "z1": 3.5, "diameter": 24.08}],
                      "length": 3.5, "outer_diameter": 25, "holds": {"diameter": 24.08, "seat_z": 0.4}}}}}"#,
    )
    .unwrap();
    // 往復で 2 回通る品は、復路の面も枠が保持する（番号は通った順）
    let p = Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
        "fields": {{"points": [[0, 0]]}},
        "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 10}},
          {{"type": "import", "id": "F", "source": {{"user": {{"path": {:?}, "item": "F25"}}}}}},
          {{"type": "air", "t": 20}}, {{"type": "mirror", "back": true}}]}}"#,
        cat.to_str().unwrap()
    ))
    .unwrap();
    let s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
    assert_eq!(s.mechanics.len(), 1);
    assert_eq!(s.mechanics[0].holds, vec![2, 3, 5, 6]);
    let sys = |epd: f64| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": {epd}}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 10}},
              {{"type": "import", "id": "F", "source": {{"user": {{"path": {:?}, "item": "F25"}}}}}},
              {{"type": "air", "t": 20}}]}}"#,
            cat.to_str().unwrap()
        ))
        .unwrap();
        expand(&p, &env(), &ExpandOpts::default())
            .map(|x| x.system)
            .unwrap()
    };
    let s = sys(24.0);
    assert_eq!(s.mechanics.len(), 1);
    let m = &s.mechanics[0];
    assert_eq!(m.name, "F mount");
    assert_eq!(m.offset, [0.0, 0.0, -0.4]);
    assert_eq!(m.holds.len(), 2);
    assert_eq!(m.surface, m.holds[0]);
    assert!(!s.surfaces[m.surface].mat.is_air(), "ガラスの前面");
    let fit = lensbench_core::mech::fit_check(&s, &s.mechanics).unwrap();
    assert!(fit.is_empty(), "{fit:?}");
    let (px, py) = pupil(41);
    let v = vignetting(&s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
    assert!(v[0].clipped[0] > 0);
    // 光束が縁より細ければ切れない
    let s = sys(20.0);
    let v = vignetting(&s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
    assert_eq!(v[0].clipped[0], 0);
    // 逆向き（光は枠の z の大きい端から）: 縁は後ろの端に来て、座はガラスの前面（3.5 − 0.4 − 2 = 1.1）
    let txt = std::fs::read_to_string(&cat).unwrap().replace(
        r#""kind": "filter","#,
        r#""kind": "filter", "frame_reversed": true,"#,
    );
    std::fs::write(&cat, txt).unwrap();
    let s = sys(24.0);
    let m = &s.mechanics[0];
    assert!((m.offset[2] + 1.1).abs() < 1e-12, "{:?}", m.offset);
    let b: Vec<[f64; 3]> = m
        .bores
        .iter()
        .map(|b| [b.z0, b.z1, 2.0 * b.radius])
        .collect();
    assert!((b[0][1] - 3.1).abs() < 1e-12 && b[0][2] == 24.08, "{b:?}");
    assert!((b[1][0] - 3.1).abs() < 1e-12 && b[1][2] == 21.2, "{b:?}");
    let fit = lensbench_core::mech::fit_check(&s, &s.mechanics).unwrap();
    assert!(fit.is_empty(), "{fit:?}");
    // 品の面は展開の出どころ（map）から引く: 空気にした群の中の品は枠も置かず、後ろの品の枠はその品の面を持つ
    let p = Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
        "fields": {{"points": [[0, 0]]}},
        "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 10}},
          {{"type": "group", "id": "G", "on": false, "off": "air", "blocks": [
            {{"type": "import", "id": "A", "source": {{"user": {{"path": {c:?}, "item": "F25"}}}}}}, {{"type": "air", "t": 3}}]}},
          {{"type": "import", "id": "B", "source": {{"user": {{"path": {c:?}, "item": "F25"}}}}, "decenter": [0.5, 0]}},
          {{"type": "air", "t": 20}}]}}"#,
        c = cat.to_str().unwrap()
    ))
    .unwrap();
    let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
    let s = &x.system;
    assert_eq!(s.mechanics.len(), 1, "{:?}", x.notes);
    let m = &s.mechanics[0];
    assert_eq!(m.name, "B mount");
    assert_eq!(m.holds.len(), 2);
    assert!(m
        .holds
        .iter()
        .all(|&j| x.map[j].is_in("B") && !s.surfaces[j].is_coord_break()));
    assert!(!s.surfaces[m.surface].mat.is_air());
    std::fs::remove_dir_all(&dir).ok();
}

/// L1（R 60・−60、半径 12.7）の面が径 22 の穴の縁（半径 11）で当たる所の矢高の大きさ
fn l1_sag_at_11() -> f64 {
    60.0 - (3600.0_f64 - 121.0).sqrt()
}

fn assert_offset(m: &lensbench_core::mech::MechPart, z: f64) {
    assert!(
        m.offset[0] == 0.0 && m.offset[1] == 0.0 && (m.offset[2] - z).abs() < 1e-12,
        "{:?} vs {z}",
        m.offset
    );
}

/// `seat`: 部品の座（holds.seat_z）に、保持する最初の素子の前面を当てて置く（at は省略できる）。凸の前面は座の縁の
/// 穴（径 22）に入り、穴の縁で当たるので、頂点は座より矢高の分だけ前
#[test]
fn seat_places_the_part_on_the_held_element() {
    let s = fit_system(
        r#"{"name": "cell", "mech": {"bores": [{"z0": 0, "z1": 2, "diameter": 22}, {"z0": 2, "z1": 12, "diameter": 25.6}], "outer_diameter": 30, "holds": {"diameter": 25.6, "seat_z": 2}}, "holds": ["L1"], "seat": true, "offset": [0, 0, 0.5]}"#,
    );
    let m = &s.mechanics[0];
    assert_eq!(m.surface, m.holds[0], "L1 の前面");
    assert_offset(m, 0.5 - (2.0 - l1_sag_at_11()));
    // 部品を 0.5 mm 奥へずらすと、段（半径 11）がレンズの縁（半径 12.7）に 1.7 mm 食い込む
    let k = kinds(&s);
    assert_eq!(k.len(), 1, "{k:?}");
    assert!(
        k[0].0 == "collision" && (k[0].3 - 1.7).abs() < 1e-9,
        "{k:?}"
    );
    // 座に正しく載れば当たらない（前から・裏返し・凸と凹）
    for r in [60.0, -60.0] {
        for extra in ["", r#", "reversed": true"#] {
            let p = Project::from_json(&format!(
                r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
                "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 20}},
                  {{"type": "lens", "id": "L1", "source": {{"surfaces": [{{"radius": {r}, "t": 5, "medium": "N-BK7", "semi": 12.7}}, {{"radius": {}, "semi": 12.7}}]}}}},
                  {{"type": "air", "t": 50}}],
                "mechanics": [{{"mech": {{"bores": [{{"z0": 0, "z1": 2, "diameter": 22}}, {{"z0": 2, "z1": 12, "diameter": 25.6}}],
                  "outer_diameter": 30, "holds": {{"diameter": 25.6, "seat_z": 2}}}}, "holds": ["L1"], "seat": true{extra}}}]}}"#,
                -r
            ))
            .unwrap();
            let s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
            assert!(kinds(&s).is_empty(), "{r}{extra}: {:?}", kinds(&s));
        }
    }
    // 座に接する細い穴の無い座（枠の端）は、面の全体が座を越えないように置く: 凸の前面は頂点が座。裏返すと凸の後ろの面の
    // 頂点が座（後ろの端）に来る
    let end = |extra: &str| {
        fit_system(&format!(
            r#"{{"name": "cell", "mech": {{"bores": [{{"z0": 0, "z1": 12, "diameter": 25.6}}], "length": 12, "outer_diameter": 30, "holds": {{"diameter": 25.6, "seat_z": 0}}}}, "holds": ["L1"], "seat": true{extra}}}"#
        ))
    };
    let s = end("");
    assert_offset(&s.mechanics[0], 0.0);
    assert!(kinds(&s).is_empty(), "{:?}", kinds(&s));
    let s = end(r#", "reversed": true"#);
    assert_offset(&s.mechanics[0], -(12.0 - 5.0));
    assert!(kinds(&s).is_empty(), "{:?}", kinds(&s));
    // 座の位置の無い部品・保持する素子の無い部品は誤り（置く所の無い部品は系の最初の面に置く）
    for bad in [
        r#"{"mech": {"bores": [{"z0": 0, "z1": 2, "diameter": 22}]}, "holds": ["L1"], "seat": true}"#,
        r#"{"mech": {"bores": [{"z0": 0, "z1": 2, "diameter": 22}], "holds": {"diameter": 25.6, "seat_z": 2}}, "seat": true}"#,
    ] {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 20}},
              {{"type": "lens", "id": "L1", "source": {{"surfaces": [{{ "radius": 60, "t": 5, "medium": "N-BK7", "semi": 12.7 }}, {{"radius": -60, "semi": 12.7}}]}}}},
              {{"type": "air", "t": 50}}], "mechanics": [{bad}]}}"#
        ))
        .unwrap();
        assert!(
            expand(&p, &env(), &ExpandOpts::default())
                .map(|x| x.system)
                .unwrap_err()
                .message()
                .unwrap_or_default()
                .contains("seat"),
            "{bad}"
        );
    }
}

/// `seat_back`: 座は素子の後ろの面が当たる縁（光の入る側の止め輪で押し当てる）。凸の後ろの面は縁の穴（径 22）の縁で当たり、
/// 素子の前面は後ろの頂点から厚み（L1 は 5 mm）だけ前。裏返すと縁は前面を受けるので、厚みを使わない
#[test]
fn seat_back_places_the_element_back_on_the_lip() {
    let cell = |extra: &str| {
        format!(
            r#"{{"name": "cell", "mech": {{"bores": [{{"z0": 0, "z1": 9, "diameter": 25.6}}, {{"z0": 9, "z1": 12, "diameter": 22}}],
            "length": 12, "outer_diameter": 30, "holds": {{"diameter": 25.6, "seat_z": 9, "seat_back": true}}}},
            "holds": ["L1"], "seat": true{extra}}}"#
        )
    };
    let s = fit_system(&cell(r#", "offset": [0, 0, 0.5]"#));
    let m = &s.mechanics[0];
    assert_eq!(m.surface, m.holds[0], "L1 の前面");
    assert_offset(m, 0.5 - (9.0 - 5.0 + l1_sag_at_11()));
    assert!(kinds(&s).is_empty(), "{:?}", kinds(&s));
    let s = fit_system(&cell(r#", "reversed": true"#));
    assert_offset(&s.mechanics[0], -(3.0 - l1_sag_at_11()));
    assert!(kinds(&s).is_empty(), "{:?}", kinds(&s));
}

/// 座に当たる所の矢高は、面の項を全部入れた形から求める: 同じ形を r⁴ の係数と XY 多項式の項で書いた面は同じ位置になり、
/// 回転対称でない面は、輪の上で座に最初に当たる点（前の面は矢高の最小、後ろの面は最大）で置く
#[test]
fn seats_use_every_term_of_the_surface() {
    // 前面を座の穴（径 22）に当てるか、後ろの面を縁（径 22）に当てたときの、部品の置く位置
    let place = |face: &str, back: bool| {
        let (front, rear, mech) = if back {
            (
                r#""radius": 60"#,
                face,
                r#""bores": [{"z0": 0, "z1": 9, "diameter": 25.6}, {"z0": 9, "z1": 12, "diameter": 22}],
              "holds": {"diameter": 25.6, "seat_z": 9, "seat_back": true}"#,
            )
        } else {
            (
                face,
                r#""radius": -60"#,
                r#""bores": [{"z0": 0, "z1": 2, "diameter": 22}, {"z0": 2, "z1": 12, "diameter": 25.6}],
              "holds": {"diameter": 25.6, "seat_z": 2}"#,
            )
        };
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 20}},
              {{"type": "lens", "id": "L1", "source": {{"surfaces": [{{{front}, "t": 5, "medium": "N-BK7", "semi": 12.7}}, {{{rear}, "semi": 12.7}}]}}}},
              {{"type": "air", "t": 50}}],
            "mechanics": [{{"mech": {{{mech}, "length": 12, "outer_diameter": 30}}, "holds": ["L1"], "seat": true}}]}}"#
        ))
        .unwrap();
        let s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
        let z = s.mechanics[0].offset[2];
        // 部品の原点から見た、座に当たる面の頂点での値を矢高に直す
        if back {
            z + 9.0 - 5.0
        } else {
            z + 2.0
        }
    };
    let xy = |a: f64| {
        format!(
            r#""shape": "biconic_xy", "xy": {{"norm": 1, "terms": [[4, 0, {a}], [2, 2, {}], [0, 4, {a}]]}}"#,
            2.0 * a
        )
    };
    for (r, a, back) in [
        (-80.0, -2e-4, false),
        (80.0, 2e-4, false),
        (-80.0, -2e-4, true),
        (80.0, 2e-4, true),
    ] {
        let same = place(&format!(r#""radius": {r}, "asph": [0, {a}]"#), back);
        let terms = place(&format!(r#""radius": {r}, {}"#, xy(a)), back);
        let bare = place(&format!(r#""radius": {r}"#), back);
        assert!((same - terms).abs() < 1e-12, "{r} {back}: {same} {terms}");
        assert!((same - bare).abs() > 1.0, "{r} {back}: {same} {bare}");
    }
    let sag = |r: f64, h: f64| h * h / (r * (1.0 + (1.0 - h * h / (r * r)).sqrt()));
    let near = |a: f64, b: f64, what: &str| assert!((a - b).abs() < 1e-12, "{what}: {a} vs {b}");
    // x の半径だけが違う面: 凸の前面は穴の縁（11）で矢高の小さい向き、凹の前面は素子の縁（12.7）で大きく凹む向き
    let bic = |r: f64, rx: f64| {
        format!(r#""radius": {r}, "shape": "biconic_xy", "biconic": {{"radius_x": {rx}}}"#)
    };
    near(place(&bic(60.0, 90.0), false), sag(90.0, 11.0), "bic");
    near(place(&bic(90.0, 60.0), false), sag(90.0, 11.0), "bic");
    near(place(&bic(-60.0, -40.0), false), sag(-40.0, 12.7), "bic");
    near(
        place(&bic(-60.0, -90.0), true),
        sag(-90.0, 11.0),
        "bic back",
    );
    let tor = |r: f64, rx: f64| {
        format!(r#""radius": {r}, "shape": "toroid", "toroid": {{"radius_x": {rx}}}"#)
    };
    near(place(&tor(60.0, 90.0), false), sag(90.0, 11.0), "tor");
    // Zernike の非点の項（√6 ρ² cos 2θ）: 平らな面では縁の谷
    let z = place(
        r#""radius": null, "shape": "zernike_standard", "zernike": {"norm": 12.7, "fringe": false, "extrapolate": true, "coef": [0, 0, 0, 0, 0, 0.01]}"#,
        false,
    );
    near(z, -0.01 * 6f64.sqrt(), "zernike");
}

/// `after`: 前の部品の後ろの端につなぐ。オスのねじ（前の端）は前の部品のメスにねじの長さだけ重なる。
/// ねじが合わなければ注記して突き当てる
#[test]
fn after_chains_parts_with_threads() {
    let tube = |name: &str, after: &str, front_male: bool| {
        format!(
            r#"{{"name": "{name}", "mech": {{"bores": [{{"z0": 0, "z1": 10, "diameter": 26.3}}], "length": 10, "outer_diameter": 30.5,
            "front_thread": {{"thread": "SM1", "male": {front_male}, "length": 3}},
            "back_thread": {{"thread": "SM1", "male": false, "length": 7}}}}{after}}}"#
        )
    };
    let first = tube(
        "t1",
        r#", "on": {"block": "L1"}, "offset": [0, 0, -2]"#,
        true,
    );
    let second = tube("t2", r#", "after": "t1""#, true);
    let third = tube("t3", r#", "after": "t2", "offset": [0, 0, 1]"#, false);
    let p = Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
        "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 20}},
          {{"type": "lens", "id": "L1", "source": {{"surfaces": [{{ "radius": 60, "t": 5, "medium": "N-BK7", "semi": 12.7 }}, {{"radius": -60, "semi": 12.7}}]}}}},
          {{"type": "air", "t": 50}}],
        "mechanics": [{first}, {second}, {third}]}}"#
    ))
    .unwrap();
    let (s, warn) =
        lensbench_project::expand(&p, &env(), &lensbench_project::ExpandOpts::default())
            .map(|x| (x.system, x.notes))
            .unwrap();
    let m = &s.mechanics;
    assert_eq!((m[1].surface, m[2].surface), (m[0].surface, m[0].surface));
    // t2 のオス（3 mm）が t1 のメスにねじ込む: -2 + 10 - 3
    assert!((m[1].offset[2] - 5.0).abs() < 1e-12, "{:?}", m[1].offset);
    // t3 の前はメスで t2 の後ろもメス: 合わないので突き当て（+ offset 1）
    assert!((m[2].offset[2] - 16.0).abs() < 1e-12, "{:?}", m[2].offset);
    assert!(
        warn.iter().any(|w| w.text.contains("don't match")),
        "{warn:?}"
    );
    // 前に無い部品・at との併用は誤り
    for bad in [
        tube("x", r#", "after": "nope""#, true),
        tube("x", r#", "after": "t1", "on": {"block": "L1"}"#, true),
    ] {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 20}},
              {{"type": "lens", "id": "L1", "source": {{"surfaces": [{{ "radius": 60, "t": 5, "medium": "N-BK7", "semi": 12.7 }}, {{"radius": -60, "semi": 12.7}}]}}}},
              {{"type": "air", "t": 50}}], "mechanics": [{first}, {bad}]}}"#
        ))
        .unwrap();
        assert!(
            expand(&p, &env(), &ExpandOpts::default())
                .map(|x| x.system)
                .unwrap_err()
                .to_string()
                .contains("after"),
            "{bad}"
        );
    }
}

/// ねじでつないだ組の、かみ合うねじの所は重なり（`overlap`）にしない。外形は部品の一番太い径の円柱なので、オスのねじの所も
/// 太く見えていた（直す前は下の 4 組とも `overlap` が出る）。ねじの外で壁が本当に当たる組は出す
#[test]
fn screwed_threads_are_not_an_overlap() {
    let run = |a: &str, b: &str| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 50}}],
            "mechanics": [{{"name": "a", "mech": {a}}}, {{"name": "b", "after": "a", "mech": {b}}}]}}"#
        ))
        .unwrap();
        let s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
        kinds(&s).iter().filter(|k| k.0 == "overlap").count()
    };
    // 前の 3 mm がオス、後ろの 7 mm がメスの筒（奥に径 24 の縁）
    let tube = |male: f64, extra: &str| {
        format!(
            r#"{{"length": 12, "outer_diameter": 30.5, "bores": [{{"z0": 0, "z1": 5, "diameter": 24}}, {{"z0": 5, "z1": 12, "diameter": 26.3}}],
            "front_thread": {{"thread": "SM1", "male": true, "length": {male}}},
            "back_thread": {{"thread": "SM1", "male": false, "length": 7}}{extra}}}"#
        )
    };
    let plate = |recess: f64| {
        format!(
            r#"{{"length": 9, "outer_diameter": 40.6, "outline": "square", "bores": [{{"z0": 0, "z1": 9, "diameter": 26.3}}],
            "front_thread": {{"thread": "SM1", "male": false, "length": 6, "recess": {recess}}},
            "back_thread": {{"thread": "SM1", "male": false, "length": 6, "recess": {recess}}}}}"#
        )
    };
    let back_male = r#"{"length": 12, "outer_diameter": 30.5, "bores": [{"z0": 0, "z1": 12, "diameter": 24}],
        "back_thread": {"thread": "SM1", "male": true, "length": 3}}"#;
    assert_eq!(run(&tube(3.0, ""), &tube(3.0, "")), 0, "筒と筒");
    assert_eq!(run(&plate(0.0), &tube(3.0, "")), 0, "角の板の後ろに筒");
    assert_eq!(run(back_male, &plate(0.0)), 0, "後ろがオスの筒に角の板");
    // メスのねじが端より 1 mm 奥にあれば、その分だけ深く入る
    assert_eq!(run(&plate(1.0), &tube(3.0, "")), 0, "奥のねじ");
    // オスのねじ 9 mm は、7 mm の穴の奥の縁に当たる
    assert_eq!(run(&tube(3.0, ""), &tube(9.0, "")), 1, "穴より長いねじ");
    // オスのねじ 3.048 mm が、2.159 mm の穴の奥の薄い縁（厚さ 0.635 mm）を突き抜ける。縁の奥は広い
    let long_male = r#"{"length": 12.7, "outer_diameter": 17.78, "bores": [{"z0": 0, "z1": 12.7, "diameter": 11.43}],
        "back_thread": {"thread": "SM05", "male": true, "length": 3.048}}"#;
    let lipped = r#"{"length": 7.62, "outer_diameter": 30.48, "bores": [{"z0": 0, "z1": 2.159, "diameter": 13.589},
        {"z0": 2.159, "z1": 2.794, "diameter": 11.43}, {"z0": 2.794, "z1": 7.62, "diameter": 16}],
        "front_thread": {"thread": "SM05", "male": false, "length": 2.159}}"#;
    assert_eq!(run(long_male, lipped), 1, "薄い縁を突き抜けるねじ");
}

/// `reversed`: 裏返して置く（両端のねじも入れ替わる）。裏返したチューブの後ろのオスに、前がメスのケージ板をつなぐ
#[test]
fn reversed_tube_connects_to_cage_plate() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 10},
        "blocks": [{"type": "stop", "id": "stop"}, {"type": "air", "t": 20},
          {"type": "lens", "id": "L1", "source": {"surfaces": [{ "radius": 60, "t": 5, "medium": "N-BK7", "semi": 12.7 }, {"radius": -60, "semi": 12.7}]}},
          {"type": "air", "t": 50}],
        "mechanics": [
          {"name": "tube", "reversed": true, "on": {"block": "L1"},
           "mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 24}, {"z0": 3, "z1": 10, "diameter": 26.3}], "length": 10, "outer_diameter": 30.5,
             "front_thread": {"thread": "SM1", "male": true, "length": 3},
             "back_thread": {"thread": "SM1", "male": false, "length": 7}}},
          {"name": "plate", "after": "tube",
           "mech": {"bores": [{"z0": 0, "z1": 8, "diameter": 26.3}], "length": 8, "outer_diameter": 40.6, "rod_spacing": 30,
             "front_thread": {"thread": "SM1", "male": false, "length": 8}}}]}"#,
    )
    .unwrap();
    let (s, warn) =
        lensbench_project::expand(&p, &env(), &lensbench_project::ExpandOpts::default())
            .map(|x| (x.system, x.notes))
            .unwrap();
    let m = &s.mechanics;
    // 裏返した穴: 細い穴（内径 24）が後ろに
    assert_eq!(
        m[0].bores.last().map(|b| (b.z0, b.z1, b.radius)),
        Some((7.0, 10.0, 12.0))
    );
    // ケージ板はチューブの後ろのオス（3 mm）に重なる: 10 - 3
    assert!((m[1].offset[2] - 7.0).abs() < 1e-12, "{:?}", m[1].offset);
    assert!(!warn.iter().any(|w| w.text.contains("threads")), "{warn:?}");
}

/// 簡易外形 `outline`: 角なら部品は正方形の柱（壁の中か は |x|・|y| の大きい方で見る）。省略は丸
#[test]
fn square_outline_reaches_corners() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 10},
        "blocks": [{"type": "stop", "id": "stop"}, {"type": "air", "t": 20}],
        "mechanics": [
          {"name": "plate", 
           "mech": {"bores": [{"z0": 0, "z1": 8, "diameter": 26}], "length": 8, "outer_diameter": 40, "outline": "square"}},
          {"name": "tube",  "offset": [0, 0, 10],
           "mech": {"bores": [{"z0": 0, "z1": 8, "diameter": 26}], "length": 8, "outer_diameter": 40}}]}"#,
    )
    .unwrap();
    let (s, _) = lensbench_project::expand(&p, &env(), &lensbench_project::ExpandOpts::default())
        .map(|x| (x.system, x.notes))
        .unwrap();
    let m = &s.mechanics;
    assert!(m[0].square && !m[1].square);
    // 角の近く（半径 26.9 > 外径の半径 20）は角の板の壁の中、丸のチューブの外
    let corner = [19.0, 19.0, 4.0];
    assert!(m[0].inside_wall(corner, 1e-9));
    assert!(!m[1].inside_wall(corner, 1e-9));
    // 辺の外は角でも外
    assert!(!m[0].inside_wall([20.5, 0.0, 4.0], 1e-9));
    // 書き戻し: 丸は outline を書かない
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v["mechanics"][0]["mech"]["outline"], "square");
    assert!(v["mechanics"][1]["mech"].get("outline").is_none());
}

/// 系の設定 mech_clip を変えた系
fn with_mech_clip(s: &lensbench_core::System, on: bool) -> lensbench_core::System {
    let mut c = s.clone();
    c.edit(|p| {
        p.mech_clip = on;
        Ok(())
    })
    .unwrap();
    c
}

/// 部品で切る設定（既定）: 追跡でけった光線とその面が、mech-check の最初に切った区間（clip_point）と同じ。
/// 切ると追跡では切れない
#[test]
fn trace_clips_like_mech_check() {
    let (px, py) = pupil(21);
    for mech in [
        r#"{"name": "front", "mech": {"bores": [{"z0": 0, "z1": 2, "diameter": 8}]}, "on": {"block": "stop"}, "offset": [0, 0, 5]},
           {"name": "back", "mech": {"bores": [{"z0": 0, "z1": 2, "diameter": 7}]}, "on": {"block": "L1", "surface": 1}, "offset": [0, 0, 2]}"#,
        r#"{"name": "tube", "mech": {"bores": [{"z0": 0, "z1": 30, "diameter": 11}], "length": 30, "outer_diameter": 14}, "on": {"block": "stop"}, "offset": [0, 0, 5], "tilt": [1.5, 0, 0]}"#,
    ] {
        let s = system(mech, None);
        assert!(s.mech_clip, "既定はける");
        let off = with_mech_clip(&s, false);
        let frames = lensbench_core::mech::frames(&s, &s.mechanics).unwrap();
        let lands = lensbench_core::mech::clip_landings(&s, &s.mechanics, &frames);
        for f in [0, 1] {
            let v = vignetting(&s, &s.mechanics, &[f], &[0], &px, &py).unwrap();
            let t = s
                .try_trace(FieldSel::Index(f), &px, &py, Some(0), None, true)
                .unwrap();
            let u = off
                .try_trace(FieldSel::Index(f), &px, &py, Some(0), None, true)
                .unwrap();
            assert!(u.rays.iter().all(|r| r.vig == 0), "切なら追跡では切れない");
            let cut = t.rays.iter().filter(|r| r.vig != 0).count();
            assert_eq!(cut, px.len() - v[0].passed, "視野 {f}");
            for (i, r) in u.rays.iter().enumerate() {
                let pts = points(&s, &u, i);
                let c = lensbench_core::mech::clip_point(&pts, &s.mechanics, &frames, &lands);
                assert!(r.status.is_ok());
                assert_eq!(t.rays[i].vig, c.map_or(0, |c| c.surface), "光線 {i}");
                // 切れる点は穴の壁か端の面の上（部品の座標で半径 ≥ 穴の半径）
                if let Some(c) = c {
                    let (o, m) = frames[c.part];
                    let q = lensbench_core::math::mtv(&m, lensbench_core::math::sub(c.point, o));
                    let rr = s.mechanics[c.part]
                        .bores
                        .iter()
                        .map(|b| b.radius)
                        .fold(f64::MAX, f64::min);
                    assert!(q[0].hypot(q[1]) >= rr - 1e-9, "{q:?}");
                }
            }
        }
    }
}

/// P19（チューブとケージ板）: 部品で切る設定なら 20° の光線は全部けられ、0°・10° はけられない。切なら部品ではけない
#[test]
fn p19_twenty_degrees_is_vignetted_by_the_parts() {
    let path = root().join("examples/projects/P19_tube_cage.json");
    let p = Project::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let env = Env::for_file(&path, &[root().join("tests/glass")], None);
    let s = expand(&p, &env, &ExpandOpts::default()).unwrap().system;
    let (px, py) = pupil(21);
    let off = with_mech_clip(&s, false);
    for (f, all_cut) in [(0, false), (1, false), (2, true)] {
        let t = s
            .try_trace(FieldSel::Index(f), &px, &py, None, None, false)
            .unwrap();
        let cut = t.rays.iter().filter(|r| r.vig != 0).count();
        assert_eq!(cut, if all_cut { px.len() } else { 0 }, "視野 {f}");
        let u = off
            .try_trace(FieldSel::Index(f), &px, &py, None, None, false)
            .unwrap();
        // 切なら、けられるのは光学面の開口だけ（mech-check の、部品より先に開口で切れた光線と、部品で切れた後に
        // 開口でも切れる光線）。部品で切れる光線の一部は開口を通って像面に届く
        let v = vignetting(&s, &s.mechanics, &[f], &[0], &px, &py).unwrap();
        let reach = u.rays.iter().filter(|r| r.vig == 0).count();
        assert!(reach >= v[0].passed, "視野 {f}");
        if !all_cut {
            assert_eq!(reach, px.len(), "視野 {f}");
        } else {
            assert!(reach > 0, "切なら 20° の一部は像面に届く");
        }
    }
}

/// 穴を円形開口のダミー面にした系（.zmx に書く形）: 部品で切る系と同じ光線がけられ、通る光線は像面の同じ点に届く。
/// .zmx に書いて読み直しても同じ
#[test]
fn bores_as_dummy_apertures_vignette_the_same_rays() {
    let path = root().join("examples/projects/P19_tube_cage.json");
    let p = Project::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let env = Env::for_file(&path, &[root().join("tests/glass")], None);
    let s = expand(&p, &env, &ExpandOpts::default()).unwrap().system;
    let (a, notes) = lensbench_core::mech::as_apertures(&s).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert!(a.mechanics.is_empty());
    let nb: usize = s.mechanics.iter().map(|m| m.bores.len()).sum();
    let dummies = a
        .surfaces
        .iter()
        .filter(|d| d.comment.starts_with("MECH "))
        .count();
    assert_eq!(dummies, 2 * nb);
    assert_eq!(a.surfaces.len(), s.surfaces.len() + 2 * nb);
    // 像面までの長さは同じ
    let len =
        |x: &lensbench_core::System| x.surfaces[1..x.image()].iter().map(|d| d.t).sum::<f64>();
    assert!((len(&a) - len(&s)).abs() < 1e-9);
    let dir = std::env::temp_dir().join(format!("lb_mechzmx_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p19.zmx");
    let warn = lensbench_formats::zmx_write::save(&f, &s).unwrap();
    assert!(
        warn.iter().any(|w| w.contains("dummy surfaces")),
        "{warn:?}"
    );
    let back = lensbench_formats::zmx::load_with(
        &f,
        &lensbench_formats::zmx::LoadOptions {
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let (px, py) = pupil(21);
    for f in 0..s.fields.len() {
        let t0 = s
            .try_trace(FieldSel::Index(f), &px, &py, None, None, false)
            .unwrap();
        for (what, x) in [("dummy", &a), ("zmx", &back)] {
            let t1 = x
                .try_trace(FieldSel::Index(f), &px, &py, None, None, false)
                .unwrap();
            for i in 0..px.len() {
                let (r0, r1) = (&t0.rays[i], &t1.rays[i]);
                assert_eq!(r0.vig != 0, r1.vig != 0, "{what} 視野 {f} 光線 {i}");
                if r0.vig == 0 {
                    for c in 0..3 {
                        assert!(
                            (r0.xyz[c] - r1.xyz[c]).abs() < 1e-9,
                            "{what} 視野 {f} 光線 {i}"
                        );
                    }
                }
            }
        }
    }
}

/// ずらした部品は開口の偏心に、傾いた部品は書かずに注意。ずらした部品のダミー面も同じ光線をける
#[test]
fn shifted_parts_become_decentered_apertures_tilted_ones_are_noted() {
    let (px, py) = pupil(21);
    let s = system(
        r#"{"name": "tube", "mech": {"bores": [{"z0": 5, "z1": 35, "diameter": 11}]}, "on": {"block": "stop"}, "offset": [0.8, -0.5, 0]}"#,
        None,
    );
    let (a, notes) = lensbench_core::mech::as_apertures(&s).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let d: Vec<_> = a
        .surfaces
        .iter()
        .filter(|d| d.comment.starts_with("MECH "))
        .collect();
    assert_eq!(d.len(), 2);
    assert_eq!(
        d[0].ap,
        lensbench_core::surface::Aperture::Circular {
            min: 0.0,
            max: 5.5,
            dx: 0.8,
            dy: -0.5,
            hdx: 0.0,
            hdy: 0.0,
        }
    );
    for f in [0, 1] {
        let t0 = s
            .try_trace(FieldSel::Index(f), &px, &py, Some(0), None, false)
            .unwrap();
        let t1 = a
            .try_trace(FieldSel::Index(f), &px, &py, Some(0), None, false)
            .unwrap();
        let v0: Vec<bool> = t0.rays.iter().map(|r| r.vig != 0).collect();
        let v1: Vec<bool> = t1.rays.iter().map(|r| r.vig != 0).collect();
        assert_eq!(v0, v1, "視野 {f}");
    }
    let tilted = system(
        r#"{"name": "tube", "mech": {"bores": [{"z0": 5, "z1": 35, "diameter": 11}]}, "on": {"block": "stop"}, "tilt": [2, 0, 0]}"#,
        None,
    );
    let (b, notes) = lensbench_core::mech::as_apertures(&tilted).unwrap();
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!(b.surfaces.len(), tilted.surfaces.len());
}

/// 穴の端が面の頂点の上にあっても、前後の隙間の一方に書いて同じ光線をける。どちらの隙間かは穴の向きでなく
/// 縁の矢高の向きで決まる（凸の前の面は前の隙間の終わり、凹の後ろの面は後ろの隙間の始まり、どちらも空気）。
/// 向きの取り違えは粗い瞳では見えないので、瞳 101 と直径を数通り
#[test]
fn bore_ends_on_a_vertex_go_to_one_gap() {
    let (px, py) = pupil(101);
    // 穴 20〜40 は L1 の前の面の頂点（40）まで、44〜60 は後ろの面の頂点（44）から
    for (z0, z1, front) in [(20, 40, true), (44, 60, false)] {
        for dia in [8.6, 9.0, 9.4, 9.8] {
            let bore = format!(r#"{{"z0": {z0}, "z1": {z1}, "diameter": {dia}}}"#);
            let s = system(
                &format!(
                    r#"{{"name": "tube", "mech": {{"bores": [{bore}]}}, "on": {{"block": "stop"}}}}"#
                ),
                None,
            );
            let (a, notes) = lensbench_core::mech::as_apertures(&s).unwrap();
            assert!(notes.is_empty(), "{notes:?}");
            let ix: Vec<usize> = (0..a.surfaces.len())
                .filter(|&i| a.surfaces[i].comment.starts_with("MECH "))
                .collect();
            assert_eq!(ix.len(), 2, "{bore}");
            for &i in &ix {
                assert_eq!(
                    a.surfaces[i].mat,
                    lensbench_core::surface::Material::Air,
                    "{bore}"
                );
            }
            // 前の面: 頂点の端は前の隙間の終わり（厚さ 0）。後ろの面: 後ろの隙間の始まり（次の端まで 16）
            if front {
                assert!(a.surfaces[ix[1]].t.abs() < 1e-9, "{bore}");
            } else {
                assert!((a.surfaces[ix[0]].t - 16.0).abs() < 1e-9, "{bore}");
            }
            let mut cut = 0;
            for f in [0, 1] {
                let t0 = s
                    .try_trace(FieldSel::Index(f), &px, &py, Some(0), None, false)
                    .unwrap();
                let t1 = a
                    .try_trace(FieldSel::Index(f), &px, &py, Some(0), None, false)
                    .unwrap();
                let v0: Vec<bool> = t0.rays.iter().map(|r| r.vig != 0).collect();
                let v1: Vec<bool> = t1.rays.iter().map(|r| r.vig != 0).collect();
                let diff = v0.iter().zip(&v1).filter(|(x, y)| x != y).count();
                assert_eq!(diff, 0, "{bore} 視野 {f}");
                cut += v0.iter().filter(|&&x| x).count();
            }
            assert!(cut > 0, "{bore}");
        }
    }
}

/// 瞳の点ごとの結果（state）は数と合い、20° の P19 ではどの点も部品で切れる
#[test]
fn pupil_state_matches_the_counts() {
    use lensbench_core::mech::{STATE_FAILED, STATE_OPTICAL, STATE_PASSED};
    let path = root().join("examples/projects/P19_tube_cage.json");
    let p = Project::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let env = Env::for_file(&path, &[root().join("tests/glass")], None);
    let s = expand(&p, &env, &ExpandOpts::default()).unwrap().system;
    let (px, py) = lensbench_core::opd::pupil_grid(21);
    let v = vignetting(&s, &s.mechanics, &[0, 1, 2], &[0], &px, &py).unwrap();
    for r in &v {
        assert_eq!(r.state.len(), px.len());
        let n = |x: i32| r.state.iter().filter(|&&q| q == x).count();
        assert_eq!(n(STATE_PASSED), r.passed);
        assert_eq!(n(STATE_OPTICAL), r.optical);
        assert_eq!(n(STATE_FAILED), r.failed);
        for k in 0..s.mechanics.len() {
            assert_eq!(n(k as i32 + 1), r.first[k], "部品 {k}");
        }
    }
    assert!(v[2].state.iter().all(|&q| q >= 1));
    assert!(v[0].state.iter().all(|&q| q == STATE_PASSED));
}

/// 絞り・面の行・玉の縁・機構部品に書いた仕上げが、系の面の番号・部品の名前の仕上げになる
#[test]
fn finishes_on_blocks_and_parts_reach_the_system() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 10},
        "fields": {"points": [[0, 0]]},
        "blocks": [{"type": "stop", "id": "stop", "reflectance": 0.4}, {"type": "air", "t": 40},
          {"type": "lens", "id": "L1", "edge": {"reflectance": 0.1},
           "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7"}, {"radius": -50, "scatter": {"model": "lambert"}}]}},
          {"type": "air", "t": 45}],
        "mechanics": [{"name": "tube", "reflectance": 0.2,
          "mech": {"bores": [{"z0": 0, "z1": 30, "diameter": 11}], "length": 30, "outer_diameter": 14}, "on": {"block": "stop"}, "offset": [0, 0, 5]}]}"#,
    )
    .unwrap();
    let s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
    let f = &s.finishes;
    assert_eq!(
        f.len(),
        4,
        "{f:?} {:?}",
        s.surfaces
            .iter()
            .map(|x| x.comment.clone())
            .collect::<Vec<_>>()
    );
    let at = |j: usize| {
        f.iter()
            .find(|x| x.surface == Some(j))
            .unwrap_or_else(|| panic!("{j} {f:?}"))
    };
    assert_eq!(at(1).reflect, Some(0.4));
    assert!(at(3).scatter.is_some());
    assert!(f
        .iter()
        .any(|x| x.edge == Some(2) && x.reflect == Some(0.1)));
    assert!(f
        .iter()
        .any(|x| x.mech.as_deref() == Some("tube") && x.reflect == Some(0.2)));
}

/// 往路を戻る鏡で 2 回通る面の仕上げは、どちらの回の面にも付く
#[test]
fn a_finish_on_a_surface_passed_twice_is_on_both_passes() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 10},
        "fields": {"points": [[0, 0]]},
        "blocks": [{"type": "stop", "id": "stop"}, {"type": "air", "t": 40},
          {"type": "lens", "id": "L1",
           "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7", "scatter": {"model": "lambert"}}, {"radius": -50}]}},
          {"type": "air", "t": 20}, {"type": "mirror", "id": "M", "back": true}]}"#,
    )
    .unwrap();
    let s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
    let j: Vec<usize> = s.finishes.iter().filter_map(|x| x.surface).collect();
    assert_eq!(j.len(), 2, "{:?}", s.finishes);
    assert_ne!(j[0], j[1]);
}

/// 絞りのブロックの仕上げは、往路を戻る鏡で絞りの位置をもう一度通っても、絞りの板（往路の面）だけに付く。復路の
/// 面は絞りでも開口でもない空気中の面で、非順次の場面の物にならない。開口を持つ絞りは復路の面も板なので両方に付く
#[test]
fn a_finish_on_a_stop_passed_twice_is_on_the_plate() {
    let mk = |stop: &str| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop", "scatter": {{"model": "lambert"}}{stop}}}, {{"type": "air", "t": 40}},
              {{"type": "lens", "id": "L1",
               "source": {{"surfaces": [{{"radius": 50, "t": 4, "medium": "N-BK7"}}, {{"radius": -50}}]}}}},
              {{"type": "air", "t": 20}}, {{"type": "mirror", "id": "M", "back": true}}]}}"#
        ))
        .unwrap();
        expand(&p, &env(), &ExpandOpts::default()).unwrap().system
    };
    let s = mk("");
    let j: Vec<usize> = s.finishes.iter().filter_map(|x| x.surface).collect();
    assert_eq!(j, vec![s.stop()], "{:?}", s.finishes);
    let s = mk(r#", "semi": 6, "aperture": {"type": "circular", "max": 6}"#);
    let j: Vec<usize> = s.finishes.iter().filter_map(|x| x.surface).collect();
    assert_eq!(j.len(), 2, "{:?}", s.finishes);
    assert_eq!(j[0], s.stop());
}

/// 機構部品の `source.catalog`: 登録されたカタログの品をメーカーと型番で引く（ファイルで書いた品と同じ部品）。
/// 部品と寸法の両方は誤り
#[test]
fn catalog_form_parts_come_from_registered_catalogs() {
    let reg = lensbench_project::Registered::load(&[root().join("examples/lenses/LBP")]).unwrap();
    let mk = |m: &str| {
        Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 40}}],
            "mechanics": [{m}]}}"#
        ))
        .unwrap()
    };
    let e = Env {
        catalog: Some(&reg),
        base: std::env::temp_dir(),
        ..env()
    };
    let cat = expand(
        &mk(r#"{"source": {"catalog": {"vendor": "LB", "part": "TUBE-25-30"}}}"#),
        &e,
        &ExpandOpts::default(),
    )
    .unwrap()
    .system;
    let file = system(
        r#"{"source": {"user": {"path": "parts.json", "item": "TUBE-25-30"}}}"#,
        None,
    );
    assert_eq!(cat.mechanics[0].bores, file.mechanics[0].bores);
    let both = expand(
        &mk(
            r#"{"source": {"catalog": {"vendor": "LB", "part": "TUBE-25-30"}}, "mech": {"bores": [{"z0": 0, "z1": 1, "diameter": 5}]}}"#,
        ),
        &e,
        &ExpandOpts::default(),
    );
    assert!(both.is_err());
}

/// 光軸を折る部品（45° のミラーマウント）: 入る側は来た光軸、出る側は反射した光軸に沿い、どちらも折れる点（ミラーの頂点）で
/// 交わる。出る側の穴も光線を切る。系の折る角が品と違えば注意。穴は折れる点のまわりの空き（ミラーに当たる光の幅）の外
#[test]
fn folding_mount_follows_the_mirror_axes() {
    let run_r = |fold: f64, exit_d: f64, reversed: bool| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 20}},
              {{"type": "mirror", "id": "M1", "fold": [{fold}, 0], "surface": {{"semi": 12.7}}}},
              {{"type": "air", "t": 30}}],
            "mechanics": [{{"name": "H", "mech": {{"bores": [{{"z0": 0, "z1": 3, "diameter": 12}}], "length": 15,
              "outer_diameter": 30, "outline": "square", "holds": {{"diameter": 25.4}},
              "fold": {{"z": 10, "angle": 90, "exit": {{"bores": [{{"z0": 7, "z1": 12, "diameter": {exit_d}}}]}}}}}},
              "holds": ["M1"], "seat": true, "reversed": {reversed}}}]}}"#
        ))
        .unwrap();
        expand(&p, &env(), &ExpandOpts::default()).unwrap()
    };
    let run = |fold: f64, exit_d: f64| run_r(fold, exit_d, false);
    let x = run(45.0, 12.0);
    let s = &x.system;
    assert_eq!(s.mechanics.len(), 2, "{:?}", x.notes);
    assert_eq!(s.mechanics[1].name, "H exit");
    let f0 = s.mechanics[0].frame(s).unwrap();
    let f1 = s.mechanics[1].frame(s).unwrap();
    let ax0 = lensbench_core::mech::axis(&f0);
    let ax1 = lensbench_core::mech::axis(&f1);
    let mirror = s
        .frames()
        .surf
        .iter()
        .enumerate()
        .find(|(j, f)| f.is_some() && s.surfaces[*j].is_mirror())
        .and_then(|(_, f)| *f)
        .expect("mirror");
    // 入る側は大域の +z、z = 10 がミラーの頂点。出る側は原点がミラーの頂点で、入る側と 90°
    let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9);
    assert!(near(ax0, [0.0, 0.0, 1.0]), "{ax0:?}");
    assert!(near(
        lensbench_core::mech::to_global(&f0, [0.0, 0.0, 10.0]),
        mirror.o
    ));
    assert!(near(f1.0, mirror.o), "{:?} {:?}", f1.0, mirror.o);
    let c = ax0[0] * ax1[0] + ax0[1] * ax1[1] + ax0[2] * ax1[2];
    assert!(c.abs() < 1e-9, "{ax1:?}");
    assert!(
        !x.notes.iter().any(|n| n.text.contains("folds by")),
        "{:?}",
        x.notes
    );
    // 当たりの確かめ: 保持するミラーは部品の壁の誤りにならない
    let fit = lensbench_core::mech::fit_check(s, &s.mechanics).unwrap();
    assert!(fit.iter().all(|f| !f.error), "{fit:?}");
    // 光線は入る側・出る側の穴を通る。出る側を細くすると、出る側の部品が切る
    let (px, py) = pupil(9);
    let v = vignetting(s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
    assert_eq!(v[0].passed, px.len(), "{v:?}");
    let x = run(45.0, 6.0);
    let s = &x.system;
    let v = vignetting(s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
    assert_eq!(v[0].clipped[0], 0, "{v:?}");
    assert!(v[0].first[1] > 0, "{v:?}");
    // reversed は出る側の口から入る: Ø6 の口が入る側になり、入る側の部品が切る
    let x = run_r(45.0, 6.0, true);
    let s = &x.system;
    let v = vignetting(s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
    assert!(v[0].first[0] > 0 && v[0].clipped[1] == 0, "{v:?}");
    let f0 = s.mechanics[0].frame(s).unwrap();
    assert!((lensbench_core::mech::axis(&f0)[2] - 1.0).abs() < 1e-9);
    // 30° の fold は光軸を 120° 折る: 品の 90° と違うので注意
    let x = run(30.0, 12.0);
    assert!(
        x.notes
            .iter()
            .any(|n| n.text.contains("folds by 120.0 deg")),
        "{:?}",
        x.notes
    );
}

/// 折る部品 2 つの U ターン: 戻りの光とほかの部品のミラーは、部品の z の範囲を横切るが外形の外なので、切れず当たらない
/// （直す前は全光線がケラレ、ミラーが壁に当たる誤りが出た）
#[test]
fn folding_mounts_ignore_light_and_elements_outside_their_outline() {
    let run = |gap: f64, outline: &str| {
        let part = |name: &str, id: &str| {
            format!(
                r#"{{"name": "{name}", "mech": {{"bores": [{{"z0": 0, "z1": 3, "diameter": 12}}], "length": 15,
                "outer_diameter": 30, "outline": "{outline}", "holds": {{"diameter": 25.4}},
                "fold": {{"z": 10, "angle": 90, "exit": {{"bores": [{{"z0": 7, "z1": 12, "diameter": 12}}]}}}}}},
                "holds": ["{id}"], "seat": true}}"#
            )
        };
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 40}},
              {{"type": "mirror", "id": "M1", "fold": [45, 0], "surface": {{"semi": 12.7}}}},
              {{"type": "air", "t": {gap}}},
              {{"type": "mirror", "id": "M2", "fold": [45, 0], "surface": {{"semi": 12.7}}}},
              {{"type": "air", "t": 60}}],
            "mechanics": [{}, {}]}}"#,
            part("A", "M1"),
            part("B", "M2")
        ))
        .unwrap();
        expand(&p, &env(), &ExpandOpts::default()).unwrap().system
    };
    let (px, py) = pupil(9);
    for outline in ["round", "square"] {
        let s = run(60.0, outline);
        assert_eq!(s.mechanics.len(), 4);
        let v = vignetting(&s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
        assert_eq!(v[0].passed, px.len(), "{outline}: {v:?}");
        // 追跡（mech_clip）も同じ
        let t = s
            .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
            .unwrap();
        assert!(
            s.mech_clip && t.rays.iter().all(|r| r.vig == 0),
            "{outline}"
        );
        let fit = lensbench_core::mech::fit_check(&s, &s.mechanics).unwrap();
        assert!(fit.iter().all(|f| !f.error), "{outline}: {fit:?}");
        // .zmx に書く開口の面も、外形の外を通るほかの腕の隙間には置かない
        let (ap, notes) = lensbench_core::mech::as_apertures(&s).unwrap();
        assert!(notes.is_empty(), "{outline}: {notes:?}");
        let t = ap
            .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
            .unwrap();
        assert!(t.rays.iter().all(|r| r.vig == 0), "{outline}");
        // 戻りの光がもう一方の部品に当たる近さ（25 mm、外形の半分は 15 mm）では、部品どうしも重なる
        let s = run(25.0, outline);
        let fit = lensbench_core::mech::fit_check(&s, &s.mechanics).unwrap();
        assert!(
            fit.iter().any(|f| f.kind == "overlap"),
            "{outline}: {fit:?}"
        );
        // 戻りの光が部品 A の壁を通る近さ（18 mm、光の幅は ±5 mm）では切れる
        let s = run(18.0, outline);
        let v = vignetting(&s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
        assert!(
            v[0].passed < px.len() && v[0].clipped[0] > 0,
            "{outline}: {v:?}"
        );
    }
}

/// 部品が保持する空気中のミラーの外に当たった光線は、外形の外を通っても通らない（ミラーの無い所で反射しない）。
/// 追跡・`vignetting`・`clip_point` で同じ判定
#[test]
fn light_missing_a_held_mirror_is_clipped() {
    let tube = r#"{"name": "T", "mech": {"bores": [{"z0": 0, "z1": 10, "diameter": 25.5}], "length": 10,
        "outer_diameter": 30.5, "holds": {"diameter": 25.5, "seat_z": 5}}, "holds": ["M1"], "seat": true}"#;
    let fold = r#"{"name": "T", "mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 25.4}], "length": 15,
        "outer_diameter": 30, "holds": {"diameter": 25.5},
        "fold": {"z": 10, "angle": 90, "exit": {"bores": [{"z0": 13, "z1": 15, "diameter": 25.4}]}}},
        "holds": ["M1"], "seat": true}"#;
    let (px, py) = pupil(41);
    for (mech, mirror, tilted) in [
        (tube, r#""surface": {"radius": -200, "semi": 12.7}"#, false),
        (tube, r#""surface": {"radius": -200}"#, false),
        (fold, r#""fold": [45, 0], "surface": {"semi": 12.7}"#, true),
    ] {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 60}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}},
              {{"type": "mirror", "id": "M1", {mirror}}}, {{"type": "air", "t": 60}}],
            "mechanics": [{mech}]}}"#
        ))
        .unwrap();
        let s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
        let off = with_mech_clip(&s, false);
        let u = off
            .try_trace(FieldSel::Index(0), &px, &py, None, None, true)
            .unwrap();
        let t = s
            .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
            .unwrap();
        let v = vignetting(&s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
        let frames = lensbench_core::mech::frames(&s, &s.mechanics).unwrap();
        let lands = lensbench_core::mech::clip_landings(&s, &s.mechanics, &frames);
        let j = (1..s.image()).find(|&j| s.surfaces[j].is_mirror()).unwrap();
        let (mut passed, mut inside) = (0, 0);
        for i in 0..px.len() {
            let (x, y) = (30.0 * px[i], 30.0 * py[i]);
            // ミラーの面の中の、中心からの距離（45° では y の向きに √2 倍に伸びる）
            let r = x.hypot(if tilted {
                y * std::f64::consts::SQRT_2
            } else {
                y
            });
            let ok = t.rays[i].vig == 0;
            assert!(!ok || r < 12.76, "{mirror}: r {r}");
            passed += usize::from(ok);
            inside += usize::from(r < 12.75);
            assert_eq!(ok, v[0].state[i] == 0, "{mirror}: 光線 {i}");
            let pts = points(&s, &u, i);
            let c = lensbench_core::mech::clip_point(&pts, &s.mechanics, &frames, &lands);
            assert_eq!(
                t.rays[i].vig,
                c.map_or(0, |c| c.surface),
                "{mirror}: 光線 {i}"
            );
        }
        assert!(t.rays.iter().any(|r| r.vig == j));
        // ミラーの中の光は通る（折る部品では口の穴も切る）
        assert!(
            passed > 0 && passed <= inside,
            "{mirror}: {passed} {inside}"
        );
        if !tilted {
            assert_eq!(passed, inside, "{mirror}");
        }
    }
}

/// 往復で同じミラーに 2 回目に当たる光も、ミラーの外なら通らない（1 回目は全部ミラーの中、2 回目は光束がミラーと部品の
/// 外形より太い）。空気中で反射する BS を 2 回通る経路と、2 回目の面を別のブロックに書いた系
#[test]
fn light_missing_a_held_mirror_on_the_return_is_clipped() {
    let part = |mech: &str, holds: &str| {
        format!(r#"{{"name": "T", "mech": {{{mech}}}, "holds": [{holds}], "seat": true}}"#)
    };
    let tube = r#""bores": [{"z0": 0, "z1": 10, "diameter": 25.5}], "length": 10, "outer_diameter": 30.5,
        "holds": {"diameter": 25.5, "seat_z": 5}"#;
    let fold = r#""bores": [{"z0": 0, "z1": 3, "diameter": 25.4}], "length": 15, "outer_diameter": 30,
        "holds": {"diameter": 25.5},
        "fold": {"z": 10, "angle": 90, "exit": {"bores": [{"z0": 13, "z1": 15, "diameter": 25.4}]}}"#;
    let behind = r#""bores": [{"z0": 0, "z1": 6, "diameter": 25.5}], "length": 25.7, "outer_diameter": 29.5,
        "holds": {"diameter": 25.5, "seat_z": 6, "seat_back": true}, "incidence": 45"#;
    let mirror = |id: &str, fold: &str| {
        format!(r#"{{"type": "mirror", "id": "{id}"{fold}, "surface": {{"semi": 12.7}}}}"#)
    };
    let ideal = r#"{"type": "splitter", "id": "M1", "form": "ideal", "angle": [45, 0]}"#;
    let plate = r#"{"type": "splitter", "id": "M1", "form": "plate", "angle": [45, 0], "thickness": 5, "glass": "N-BK7"}"#;
    // 平行光（EPD 10）を、M1 の先の凸面ミラー（R 100、焦点距離 50）で広げて戻す。M1 に戻る光束は直径 32
    let far = |back: bool| {
        format!(
            r#"{{"type": "air", "t": 110}}, {{"type": "mirror", "back": {back}, "surface": {{"radius": 100, "semi": 20}}}}"#
        )
    };
    // 戻りの光は逆向きに来るので、同じミラーの折り曲げの角は逆の符号
    let twice = |fold: &str, again: &str| {
        format!(
            r#"{}, {}, {{"type": "air", "t": 110}}, {}, {{"type": "air", "t": 60}}"#,
            mirror("M1", fold),
            far(false),
            mirror("M2", again)
        )
    };
    let bent = || twice(r#", "fold": [45, 0]"#, r#", "fold": [-45, 0]"#);
    let split = |bs: &str| format!("{bs}, {}", far(true));
    let both = r#""M1", "M2""#;
    // 最後の欄は、ミラーの範囲を部品の軸のまわりで見る系（半径の指定の無い BS）
    let (px, py) = pupil(41);
    for (what, blocks, mech, path, along) in [
        ("tube", twice("", ""), part(tube, both), None, false),
        ("fold", bent(), part(fold, both), None, false),
        ("incidence", bent(), part(behind, both), None, false),
        (
            "fold BS",
            split(ideal),
            part(fold, r#""M1""#),
            Some("RR"),
            true,
        ),
        (
            "incidence BS",
            split(plate),
            part(behind, r#""M1""#),
            Some("RR"),
            true,
        ),
    ] {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}}, {blocks}],
            "mechanics": [{mech}]}}"#
        ))
        .unwrap();
        let opts = ExpandOpts {
            path,
            ..Default::default()
        };
        let s = expand(&p, &env(), &opts).unwrap().system;
        assert!(s.mech_clip && !s.mechanics.is_empty(), "{what}");
        let hits: Vec<usize> = (1..s.image())
            .filter(|&j| s.surfaces[j].is_mirror())
            .collect();
        let (m1, m2) = (hits[0], hits[2]);
        for q in &s.mechanics {
            assert!(
                q.holds.contains(&m1) && q.holds.contains(&m2),
                "{what}: {q:?}"
            );
        }
        let off = with_mech_clip(&s, false);
        let u = off
            .try_trace(FieldSel::Index(0), &px, &py, None, None, true)
            .unwrap();
        let t = s
            .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
            .unwrap();
        let v = vignetting(&s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
        let frames = lensbench_core::mech::frames(&s, &s.mechanics).unwrap();
        let lands = lensbench_core::mech::clip_landings(&s, &s.mechanics, &frames);
        let f = s.frames().surf[m2].unwrap();
        // 2 回目の面は 1 回目と同じ所
        let f1 = s.frames().surf[m1].unwrap();
        let turn = lensbench_core::math::dot(
            lensbench_core::math::col(&f1.r, 2),
            lensbench_core::math::col(&f.r, 2),
        );
        assert!(
            lensbench_core::math::norm(lensbench_core::math::sub(f1.o, f.o)) < 1e-9
                && turn.abs() > 1.0 - 1e-12,
            "{what}"
        );
        let (mut inside, mut outside, mut wide) = (0, 0, 0.0f64);
        for i in 0..px.len() {
            let pts = points(&s, &u, i);
            // 2 回目にミラーに当たる点の、ミラーの中心からの距離
            let g = pts.iter().find(|q| q.0 == m2).unwrap().1;
            let d = lensbench_core::math::sub(g, f.o);
            let mut r = lensbench_core::math::norm(d);
            if along {
                let z = lensbench_core::mech::axis(&frames[0]);
                r = (r * r - lensbench_core::math::dot(d, z).powi(2)).sqrt();
            }
            let ok = t.rays[i].vig == 0;
            wide = wide.max(r);
            if r > 12.76 {
                outside += 1;
                assert!(!ok, "{what}: 光線 {i} が中心から {r} のミラーの外を通った");
            } else if ok {
                inside += 1;
            }
            assert_eq!(ok, v[0].state[i] == 0, "{what}: 光線 {i}");
            let c = lensbench_core::mech::clip_point(&pts, &s.mechanics, &frames, &lands);
            assert_eq!(
                t.rays[i].vig,
                c.map_or(0, |c| c.surface),
                "{what}: 光線 {i}"
            );
        }
        assert!(wide > 15.25 && outside > 0 && inside > 0, "{what}: {wide}");
        // 2 回目の面で切れた光線がある（部品の壁だけでは切れない）
        assert!(t.rays.iter().any(|r| r.vig == m2), "{what}");
        // 折る部品では、2 回目の面も保持する素子として、部品の壁との当たりを見ない
        let fit = lensbench_core::mech::fit_check(&s, &s.mechanics).unwrap();
        assert!(along || fit.is_empty(), "{what}: {fit:?}");
        assert!(!mech.contains("exit") || fit.is_empty(), "{what}: {fit:?}");
    }
}

/// 光が 2 回通る保持したレンズの確認（はみ出し・保持径・間隔環）は、面ごとに 1 回だけ出る
#[test]
fn fit_of_a_lens_passed_twice_is_reported_once() {
    let run = |back: bool, bore: &str, t: f64| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 20}},
              {{"type": "group", "id": "G", "blocks": [
                {{"type": "lens", "id": "L1", "source": {{"surfaces": [{{"t": {t}, "medium": "N-BK7", "semi": 12.7}}, {{"semi": 12.7}}]}}}},
                {{"type": "air", "t": 6}},
                {{"type": "lens", "id": "L2", "source": {{"surfaces": [{{"t": {t}, "medium": "N-BK7", "semi": 12.7}}, {{"semi": 12.7}}]}}}}]}},
              {{"type": "air", "t": 60}}, {{"type": "mirror", "back": {back}, "surface": {{"semi": 20}}}},
              {{"type": "air", "t": 60}}],
            "mechanics": [{{"name": "T", "mech": {{{bore}, "outer_diameter": 34, "holds": {{"diameter": 30}}}},
              "on": {{"block": "stop"}}, "holds": ["G"]}}]}}"#
        ))
        .unwrap();
        let s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
        let fit = lensbench_core::mech::fit_check(&s, &s.mechanics).unwrap();
        let mut n: Vec<_> = fit.iter().map(|f| (f.kind, f.surface)).collect();
        n.sort_unstable();
        (s.mechanics[0].holds.len(), n)
    };
    let bore = r#""bores": [{"z0": 0, "z1": 32, "diameter": 28}]"#;
    let (one, once) = run(false, bore, 4.0);
    let (two, twice) = run(true, bore, 4.0);
    assert_eq!((one, two), (4, 8));
    for k in ["loose", "protrude", "spacer"] {
        assert!(once.iter().any(|x| x.0 == k), "{k}: {once:?}");
    }
    assert_eq!(once, twice);
    // 厚さ 0 の素子の表と裏は、重なっていても別の面
    let (_, once) = run(false, bore, 0.0);
    let (_, twice) = run(true, bore, 0.0);
    assert_eq!(
        once.iter().filter(|x| x.0 == "loose").count(),
        4,
        "{once:?}"
    );
    assert_eq!(once, twice);
}

/// 素子の表の前の縁（折る部品の `fold.lip`、表が外に出たマウントの座の前の穴）は、入る光と反射した光の両方を切る。45° のミラーの
/// 面の中の座標 (x, v) に当たる光は、厚さ t の縁の表の面を v から t だけずれた所で通るので、通るのは x² + (|v| + t)² ≤ r² の光。
/// 直す前は口の穴だけを見て全部通していた
#[test]
fn lip_in_front_of_a_folding_mirror_clips_both_ways() {
    let fold = |lip: &str| {
        format!(
            r#""bores": [{{"z0": 0, "z1": 3, "diameter": 40}}], "length": 25, "outer_diameter": 50,
            "holds": {{"diameter": 25.4}}, "fold": {{"z": 25, "angle": 90,
              "exit": {{"bores": [{{"z0": 20, "z1": 25, "diameter": 40}}]}}{lip}}}"#
        )
    };
    let thin = fold(r#", "lip": [{"z0": -1, "z1": 0, "diameter": 22}]"#);
    let face = r#""bores": [{"z0": -1, "z1": -0.25, "diameter": 22}, {"z0": -0.25, "z1": 7, "diameter": 26}],
        "length": 26, "outer_diameter": 40, "holds": {"diameter": 25.4, "seat_z": -0.25}, "incidence": 45"#;
    let run = |mech: &str, surface: &str, reversed: bool| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 17.9}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}},
              {{"type": "mirror", "id": "M1", "fold": [45, 0], "surface": {{{surface}"semi": 12.7}}}},
              {{"type": "air", "t": 80}}],
            "mechanics": [{{"name": "H", "mech": {{{mech}}}, "holds": ["M1"], "seat": true,
              "reversed": {reversed}}}]}}"#
        ))
        .unwrap();
        expand(&p, &env(), &ExpandOpts::default())
    };
    let (px, py) = pupil(41);
    let passed = |x: &lensbench_project::Expansion| {
        let s = &x.system;
        vignetting(s, &s.mechanics, &[0], &[0], &px, &py).unwrap()[0].passed
    };
    let want = |t: f64| {
        px.iter()
            .zip(&py)
            .filter(|(x, y)| {
                let (x, v) = (8.95 * *x, 8.95 * std::f64::consts::SQRT_2 * y.abs());
                x.hypot(v + t) <= 11.0
            })
            .count()
    };
    for reversed in [false, true] {
        let x = run(&thin, "", reversed).unwrap();
        assert!(x.notes.is_empty(), "{:?}", x.notes);
        let names: Vec<_> = x.system.mechanics.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["H", "H exit", "H lip"]);
        assert!(want(1.0) > 0 && want(1.0) < px.len());
        assert_eq!(passed(&x), want(1.0), "reversed {reversed}");
        let fit = lensbench_core::mech::fit_check(&x.system, &x.system.mechanics).unwrap();
        assert!(fit.is_empty(), "{fit:?}");
        let x = run(face, "", reversed).unwrap();
        assert!(x.notes.is_empty(), "{:?}", x.notes);
        assert_eq!(passed(&x), want(0.75), "reversed {reversed}");
        let fit = lensbench_core::mech::fit_check(&x.system, &x.system.mechanics).unwrap();
        assert!(fit.is_empty(), "{fit:?}");
    }
    // 縁が無ければ全部通る
    assert_eq!(passed(&run(&fold(""), "", false).unwrap()), px.len());
    // 凹面（縁が光の来る側へ出る）は、縁に当たる所の矢高だけ手前に置く
    let sag = 100.0 - (100.0f64.powi(2) - 12.7f64.powi(2)).sqrt();
    for (mech, k, at) in [(thin.as_str(), 2, 0.0), (face, 0, -0.25)] {
        let x = run(mech, r#""radius": -100, "#, false).unwrap();
        let s = &x.system;
        let m = (1..s.image()).find(|&j| s.surfaces[j].is_mirror()).unwrap();
        let f = s.mechanics[k].frame(s).unwrap();
        let (o, z) = (
            s.frames().surf[m].unwrap().o,
            lensbench_core::mech::axis(&f),
        );
        let vertex: f64 = (0..3).map(|i| (o[i] - f.0[i]) * z[i]).sum();
        assert!((vertex - (at + sag)).abs() < 1e-9, "{vertex}");
    }
    // 誤り: 縁が素子の表より奥、光を分ける部品の縁、表の側の座の前に縁が無い
    for bad in [
        fold(r#", "lip": [{"z0": -1, "z1": 1, "diameter": 22}]"#),
        fold(r#", "through": true, "lip": [{"z0": -1, "z1": 0, "diameter": 22}]"#),
        face.replace(r#""diameter": 22"#, r#""diameter": 26"#),
        face.replace(r#""seat_z": -0.25"#, r#""seat_z": 0"#),
    ] {
        assert!(run(&bad, "", false).is_err(), "{bad}");
    }
    // 45° でない入射（30°、折れる角 120°）: 縁を通る所のずれは t·tan 30°、面の中の座標は v = y / cos 30°
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 20.8},
        "fields": {"points": [[0, 0]]},
        "blocks": [{"type": "stop", "id": "stop"}, {"type": "air", "t": 60},
          {"type": "mirror", "id": "M1", "fold": [30, 0], "surface": {"semi": 12.7}}, {"type": "air", "t": 80}],
        "mechanics": [{"name": "H", "mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 40}], "length": 25,
          "outer_diameter": 50, "holds": {"diameter": 25.4}, "fold": {"z": 25, "angle": 120,
          "exit": {"bores": [{"z0": 20, "z1": 25, "diameter": 40}]}, "lip": [{"z0": -1, "z1": 0, "diameter": 22}]}},
          "holds": ["M1"], "seat": true}]}"#,
    )
    .unwrap();
    let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
    assert!(x.notes.is_empty(), "{:?}", x.notes);
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let n = px
        .iter()
        .zip(&py)
        .filter(|(x, y)| (10.4 * *x).hypot(10.4 * y.abs() / cos + sin / cos) <= 11.0)
        .count();
    assert!(n > 0 && n < px.len());
    // 口の筒どうしが重なる角なので、縁の部品だけで見る
    let lip = &x.system.mechanics[2..];
    assert_eq!(lip[0].name, "H lip");
    let got = vignetting(&x.system, lip, &[0], &[0], &px, &py).unwrap()[0].passed;
    assert_eq!(got, n);
}

/// 素子の表が外に出たマウント（`incidence`）: 本体は素子の裏にあり、有効径の中の光は本体に触れず全部通る。2 枚目の
/// ミラー（前の反射で座標の向きが変わる）でも、reversed でも同じ
#[test]
fn exposed_mount_sits_behind_the_mirror() {
    use lensbench_core::mech::{axis, to_global};
    let run = |fold: f64, epd: f64, extra: &str| {
        let part = |name: &str, id: &str| {
            format!(
                r#"{{"name": "{name}", "mech": {{"bores": [{{"z0": 0, "z1": 6, "diameter": 25.5}}], "length": 25.7,
                "outer_diameter": 29.5, "holds": {{"diameter": 25.5, "seat_z": 6, "seat_back": true}},
                "incidence": 45}}, "holds": ["{id}"], "seat": true{extra}}}"#
            )
        };
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": {epd}}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}},
              {{"type": "mirror", "id": "M1", "fold": [{fold}, 0], "surface": {{"semi": 12.7}}}},
              {{"type": "air", "t": 80}},
              {{"type": "mirror", "id": "M2", "fold": [{fold}, 0], "surface": {{"semi": 12.7}}}},
              {{"type": "air", "t": 80}}],
            "mechanics": [{}, {}]}}"#,
            part("A", "M1"),
            part("B", "M2")
        ))
        .unwrap();
        expand(&p, &env(), &ExpandOpts::default()).unwrap()
    };
    let (px, py) = pupil(15);
    let mut ys = Vec::new();
    for extra in ["", r#", "reversed": true"#] {
        // 45° のミラーの有効径 25.4 に入る光の幅は 25.4·cos 45° = 17.96
        let x = run(45.0, 17.9, extra);
        assert!(x.notes.is_empty(), "{:?}", x.notes);
        let s = &x.system;
        assert_eq!(s.mechanics.len(), 2);
        let v = vignetting(s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
        assert_eq!(v[0].passed, px.len(), "{v:?}");
        let fit = lensbench_core::mech::fit_check(s, &s.mechanics).unwrap();
        assert!(fit.is_empty(), "{fit:?}");
        // 本体はどちらのミラーでも裏の側: 入る光・出る光の光軸の上の点は、部品の z の負の側
        let o = |j: usize| s.frames().surf[j].unwrap().o;
        let m: Vec<usize> = (1..s.image())
            .filter(|&j| s.surfaces[j].is_mirror())
            .collect();
        for (part, j, before, after) in [
            (0, m[0], [0.0, 0.0, 0.0], o(m[1])),
            (1, m[1], o(m[0]), o(s.image())),
        ] {
            let f = s.mechanics[part].frame(s).unwrap();
            assert!((0..3).all(|i| (f.0[i] - o(j)[i]).abs() < 1e-9));
            let (z, back) = (axis(&f), to_global(&f, [0.0, 0.0, 10.0]));
            let side = |p: [f64; 3]| (0..3).map(|i| (p[i] - o(j)[i]) * z[i]).sum::<f64>();
            assert!(side(before) < -1.0 && side(after) < -1.0 && side(back) > 9.0);
        }
        let f = s.mechanics[0].frame(s).unwrap();
        let y = to_global(&f, [0.0, 1.0, 0.0]);
        // 部品の y は光の進む向き（大域の +z）の側、reversed は逆
        ys.push(y[2] - f.0[2]);
    }
    let c = std::f64::consts::FRAC_1_SQRT_2;
    assert!(
        (ys[0] - c).abs() < 1e-9 && (ys[1] + c).abs() < 1e-9,
        "{ys:?}"
    );
    // 系の入射角 30° は品の 45° と違うので注意
    let x = run(30.0, 5.0, "");
    assert!(
        x.notes.iter().any(|n| n.text.contains("at 30.0 deg")),
        "{:?}",
        x.notes
    );
    // 凹面のミラーは縁を本体の表にそろえ、厚さのある平板は裏を座に当てる
    let z_of = |block: &str| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 4}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}}, {block}, {{"type": "air", "t": 60}}],
            "mechanics": [{{"name": "A", "mech": {{"bores": [{{"z0": 0, "z1": 6, "diameter": 25.5}}], "length": 25.7,
              "outer_diameter": 29.5, "holds": {{"diameter": 25.5, "seat_z": 6, "seat_back": true}}, "incidence": 45}},
              "holds": ["M1"], "seat": true}}]}}"#
        ))
        .unwrap();
        // 平板の BS は反射でも素通りでも本体が同じ所に付く
        let z = ["T", "R"].map(|path| {
            let opts = ExpandOpts {
                path: block.contains("splitter").then_some(path),
                ..Default::default()
            };
            let x = expand(&p, &env(), &opts).unwrap();
            // 素通りの光路では、本体の裏の穴のケラレを見ていない注意が出る
            let note = x.notes.iter().any(|n| n.text.contains("behind M1"));
            assert_eq!(note, opts.path == Some("T"), "{:?}", x.notes);
            let s = x.system;
            let part = &s.mechanics[0];
            let f = part.frame(&s).unwrap();
            let z = axis(&f);
            let v = s.frames().surf[part.holds[0]].unwrap().o;
            (0..3).map(|i| (v[i] - f.0[i]) * z[i]).sum::<f64>()
        });
        assert!((z[0] - z[1]).abs() < 1e-9, "{z:?}");
        z[0]
    };
    let sag = 100.0 - (100.0f64 * 100.0 - 12.7 * 12.7).sqrt();
    let v = z_of(
        r#"{"type": "mirror", "id": "M1", "fold": [45, 0], "surface": {"radius": -100, "semi": 12.7}}"#,
    );
    assert!((v - sag).abs() < 1e-9, "{v} {sag}");
    let v = z_of(
        r#"{"type": "splitter", "id": "M1", "form": "plate", "angle": [45, 0], "thickness": 5, "glass": "N-BK7", "semi": 12.7}"#,
    );
    assert!((v - 1.0).abs() < 1e-9, "{v}");
}

/// 素子の表が外に出たマウントで平板の BS を保持し、光が素通りすると、光の進む先の脚の穴（`rear`）で切れる。基本の置き方は `forward`、
/// `reversed` は `back`。表で反射するだけの光路では脚の部品を置かない
#[test]
fn light_through_an_exposed_mount_is_clipped_by_its_rear_bore() {
    // 厚さ 5 の板を深さ 6 の座に当てる: 光は表（z 1）に y 0 で入り、裏（z 6）に y 5 tan θ' で出て、出た光を戻すと z 0 で
    // y = 5 tan θ' − 6
    let nd = 1.51680;
    let y = 5.0 * (std::f64::consts::FRAC_1_SQRT_2 / nd).asin().tan() - 6.0;
    // 脚の軸を光から 2 mm（軸に直交する向き）ずらす
    let y1 = y + 2.0 * std::f64::consts::SQRT_2;
    let project = |path: &str, reversed: bool, rear: &str| {
        // 2 文字の光路は、反射の腕の平面ミラーで折り返して BS に戻り、口 d へ出る
        let (far, end) = if path.len() == 2 {
            (
                r#", "ports": {"c": [{"type": "air", "t": 60}, {"type": "mirror", "back": true}], "d": [{"type": "air", "t": 60}]}"#,
                "",
            )
        } else {
            ("", r#", {"type": "air", "t": 60}"#)
        };
        Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5875618}}], "aperture": {{"type": "epd", "value": 12}},
            "fields": {{"points": [[0, 0]]}}, "path": "{path}",
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}},
              {{"type": "splitter", "id": "BS", "form": "plate", "angle": [45, 0], "thickness": 5, "glass": "N-BK7", "semi": 12.7{far}}}{end}],
            "mechanics": [{{"name": "A", "mech": {{"bores": [{{"z0": 0, "z1": 6, "diameter": 25.5}}], "length": 25.7,
              "outer_diameter": 29.5, "holds": {{"diameter": 25.5, "seat_z": 6, "seat_back": true}}, "incidence": 45{rear}}},
              "holds": ["BS"], "seat": true, "reversed": {reversed}}}]}}"#
        ))
        .unwrap()
    };
    let run = |path: &str, reversed: bool, rear: &str| {
        let p = project(path, reversed, rear);
        expand(&p, &env(), &ExpandOpts::default()).unwrap()
    };
    let rear = format!(
        r#", "rear": {{"forward": {{"y": {y1}, "bores": [{{"z0": 14, "z1": 20, "diameter": 10}}]}},
        "back": {{"y": {}, "bores": [{{"z0": 12, "z1": 20, "diameter": 7}}]}}}}"#,
        -y
    );
    let (px, py) = pupil(41);
    let passed = |x: &lensbench_project::Expansion| {
        let s = &x.system;
        let fit = lensbench_core::mech::fit_check(s, &s.mechanics).unwrap();
        assert!(fit.is_empty(), "{fit:?}");
        vignetting(s, &s.mechanics, &[0], &[0], &px, &py).unwrap()[0].passed
    };
    // 出た光は脚の軸に平行なので、軸から穴の半径までの光が通る（瞳の半径 6、軸のずれ c）
    let inside = |c: f64, r: f64| {
        let n = |c: f64| {
            px.iter()
                .zip(&py)
                .filter(|(x, y)| (6.0 * **x).hypot(6.0 * **y - c) < r)
                .count()
        };
        // ずれの向きは瞳の上下で対称
        assert_eq!(n(c), n(-c));
        n(c)
    };
    for (reversed, want) in [(false, inside(2.0, 5.0)), (true, inside(0.0, 3.5))] {
        let x = run("T", reversed, &rear);
        assert!(x.notes.is_empty(), "{:?}", x.notes);
        let names: Vec<_> = x.system.mechanics.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["A", "A rear forward", "A rear back"]);
        assert!(want > 0 && want < px.len());
        // 脚の外形の形は本体と同じ（角の本体なら角）
        let sq = run("T", reversed, &format!(r#"{rear}, "outline": "square""#));
        assert!(sq.system.mechanics.iter().all(|m| m.square));
        assert_eq!(passed(&x), want, "reversed {reversed}");
        let r = run("R", reversed, &rear);
        assert!(r.notes.is_empty(), "{:?}", r.notes);
        assert_eq!(r.system.mechanics.len(), 1);
        assert_eq!(passed(&r), px.len());
    }
    // 非順次の場面でも、素子の穴の奥は詰まった壁にしない（裏の脚の穴の部品だけが壁）
    let sc =
        lensbench_project::scene::Scene::from_project(&project("T", false, &rear), &env()).unwrap();
    for name in ["A", "A rear forward", "A rear back"] {
        let o = sc.objects.iter().find(|o| o.name == name).expect(name);
        assert!(!o.faces.is_empty());
        for &k in &o.faces {
            if let lensbench_project::scene::Shape::Annulus { r0, .. } = sc.faces[k].shape {
                assert!(r0 > 0.0, "{name}");
            }
        }
    }
    // 表で反射して戻り、素通りする光路（干渉計の腕）: 反射した光の反対側の脚（基本の置き方で `back`）を通る
    for (reversed, want) in [(false, inside(0.0, 3.5)), (true, inside(2.0, 5.0))] {
        let x = run("RT", reversed, &rear);
        assert!(x.notes.is_empty(), "{:?}", x.notes);
        assert_eq!(passed(&x), want, "RT, reversed {reversed}");
    }
    // 脚の穴を書いていなければ全部通り、確かめていない注意が出る
    let x = run("T", false, "");
    assert_eq!(passed(&x), px.len());
    assert!(
        x.notes.iter().any(|n| n.text.contains("is not checked")),
        "{:?}",
        x.notes
    );
}

/// `incidence` の寸法の誤り: `fold` と一緒・座が素子の裏でない・角の範囲・座に置かない
#[test]
fn exposed_mount_rejects_wrong_sizes() {
    let seat = r#""holds": {"diameter": 25.5, "seat_z": 6, "seat_back": true}"#;
    let leg = r#"{"y": 0, "bores": [{"z0": 9, "z1": 12, "diameter": 8}]}"#;
    for (size, place) in [
        (
            format!(r#"{seat}, "incidence": 0"#),
            r#""holds": ["M1"], "seat": true"#,
        ),
        (
            format!(r#"{seat}, "incidence": 90"#),
            r#""holds": ["M1"], "seat": true"#,
        ),
        (
            r#""holds": {"diameter": 25.5, "seat_z": 6}, "incidence": 45"#.to_string(),
            r#""holds": ["M1"], "seat": true"#,
        ),
        (
            format!(
                r#"{seat}, "incidence": 45, "fold": {{"z": 10, "angle": 90, "exit": {{"bores": [{{"z0": 0, "z1": 12, "diameter": 12}}]}}}}"#
            ),
            r#""holds": ["M1"], "seat": true"#,
        ),
        (
            format!(r#"{seat}, "incidence": 45"#),
            r#""on": {"block": "M1"}"#,
        ),
        (
            format!(
                r#"{seat}, "incidence": 45, "rear": {{"forward": {{"bores": []}}, "back": {leg}}}"#
            ),
            r#""holds": ["M1"], "seat": true"#,
        ),
        (
            format!(r#"{seat}, "rear": {{"forward": {leg}, "back": {leg}}}"#),
            r#""holds": ["M1"], "seat": true"#,
        ),
    ] {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 20}},
              {{"type": "mirror", "id": "M1", "fold": [45, 0]}}, {{"type": "air", "t": 30}}],
            "mechanics": [{{"mech": {{"bores": [{{"z0": 0, "z1": 6, "diameter": 25.5}}], {size}}}, {place}}}]}}"#
        ))
        .unwrap();
        assert!(
            expand(&p, &env(), &ExpandOpts::default()).is_err(),
            "{size}"
        );
    }
}

/// 光軸を折る部品は保持する素子の座に置く（座の無い置き方・on・after は誤り）
#[test]
fn folding_mount_needs_a_seat() {
    for bad in [
        r#""holds": ["M1"]"#,
        r#""holds": ["M1"], "seat": true, "on": {"block": "M1"}"#,
        r#""seat": true"#,
        r#""after": "x""#,
    ] {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 20}},
              {{"type": "mirror", "id": "M1", "fold": [45, 0]}}, {{"type": "air", "t": 30}}],
            "mechanics": [{{"mech": {{"bores": [{{"z0": 0, "z1": 10, "diameter": 12}}],
              "fold": {{"z": 10, "angle": 90, "exit": {{"bores": [{{"z0": 0, "z1": 12, "diameter": 12}}]}}}}}}, {bad}}}]}}"#
        ))
        .unwrap();
        assert!(expand(&p, &env(), &ExpandOpts::default()).is_err(), "{bad}");
    }
}

/// 直角プリズムを保持する折る部品: 折れる点は入る光軸と出る光軸の交わる所（斜面の中心）
#[test]
fn folding_mount_on_a_right_angle_prism_turns_at_the_hypotenuse() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 4},
        "fields": {"points": [[0, 0]]},
        "blocks": [{"type": "stop", "id": "stop"}, {"type": "air", "t": 20},
          {"type": "prism", "id": "P", "kind": "right_angle", "glass": "N-BK7", "size": 10},
          {"type": "air", "t": 30}],
        "mechanics": [{"name": "R", "mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 9}], "length": 14,
          "fold": {"z": 8, "angle": 90, "exit": {"bores": [{"z0": 6, "z1": 9, "diameter": 9}]}}},
          "holds": ["P"], "seat": true}]}"#,
    )
    .unwrap();
    let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
    let s = &x.system;
    assert_eq!(s.mechanics.len(), 2, "{:?}", x.notes);
    assert!(
        !x.notes.iter().any(|n| n.text.contains("folds by")),
        "{:?}",
        x.notes
    );
    let f0 = s.mechanics[0].frame(s).unwrap();
    let f1 = s.mechanics[1].frame(s).unwrap();
    // 入る面の頂点（z 20）から 5 mm 奥が斜面の中心
    let fold = lensbench_core::mech::to_global(&f0, [0.0, 0.0, 8.0]);
    assert!(
        (fold[2] - 25.0).abs() < 1e-9 && fold[0].abs() < 1e-9 && fold[1].abs() < 1e-9,
        "{fold:?}"
    );
    assert!(
        (0..3).all(|i| (f1.0[i] - fold[i]).abs() < 1e-9),
        "{:?}",
        f1.0
    );
    let (px, py) = pupil(7);
    let v = vignetting(s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
    assert_eq!(v[0].passed, px.len(), "{v:?}");
    let fit = lensbench_core::mech::fit_check(s, &s.mechanics).unwrap();
    assert!(fit.iter().all(|f| !f.error), "{fit:?}");
}

/// 光軸を折る部品の入る・出る光軸は面の局所の z で取る: ミラーの前後に横の偏心の座標ブレークがあっても軸は傾かない
#[test]
fn folding_mount_axes_ignore_lateral_decenters() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 4},
        "fields": {"points": [[0, 0]]},
        "blocks": [{"type": "stop", "id": "stop"}, {"type": "air", "t": 50},
          {"type": "surfaces", "surfaces": [{"coordinate_break": {"decenter": [5, 0]}}]},
          {"type": "mirror", "id": "M1", "fold": [45, 0], "surface": {"semi": 12.7}},
          {"type": "surfaces", "surfaces": [{"coordinate_break": {"decenter": [0, 3]}}]},
          {"type": "air", "t": 30}],
        "mechanics": [{"name": "H", "mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 12}], "length": 15,
          "fold": {"z": 10, "angle": 90, "exit": {"bores": [{"z0": 7, "z1": 12, "diameter": 12}]}}},
          "holds": ["M1"], "seat": true}]}"#,
    )
    .unwrap();
    let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
    let s = &x.system;
    assert!(
        !x.notes.iter().any(|n| n.text.contains("folds by")),
        "{:?}",
        x.notes
    );
    let f0 = s.mechanics[0].frame(s).unwrap();
    let f1 = s.mechanics[1].frame(s).unwrap();
    let ax0 = lensbench_core::mech::axis(&f0);
    let ax1 = lensbench_core::mech::axis(&f1);
    assert!((ax0[2] - 1.0).abs() < 1e-9, "{ax0:?}");
    assert!(
        ax1[2].abs() < 1e-9 && (ax1[1].abs() - 1.0).abs() < 1e-9,
        "{ax1:?}"
    );
    // 折れる点はずらしたミラーの頂点（x 5）
    let fold = lensbench_core::mech::to_global(&f0, [0.0, 0.0, 10.0]);
    assert!(
        (fold[0] - 5.0).abs() < 1e-9 && (fold[2] - 50.0).abs() < 1e-9,
        "{fold:?}"
    );
}

/// 光を分ける部品（ダイクロイックのキューブ、`through`）: BS を反射の光路でも素通りの光路でも置け、どちらでも出る側の筒は
/// 分ける面で反射した向き（横の口）で、入る側の筒は素通りの軸。素通りで系が折れなくても注意を出さない。分ける面が裏の
/// 平板も、反射の光路と同じく表の頂点で折れる。reversed（向こうの口から入る）は素通りの光路だけで、横の口は反射の反対の側（反射の光路は誤り）。
/// 光を分けない部品を素通りの光路に置くと注意
#[test]
fn splitting_cube_mount_follows_the_split_face_on_both_paths() {
    let run = |form: &str, path: &str, through: bool, reversed: bool| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 8}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 20}},
              {{"type": "splitter", "id": "BS", {form}, "angle": [45, 0]}},
              {{"type": "air", "t": 30}}],
            "mechanics": [{{"name": "Q", "mech": {{"bores": [{{"z0": 0, "z1": 4, "diameter": 25.4}},
              {{"z0": 34, "z1": 38, "diameter": 25.4}}], "length": 38, "outer_diameter": 38, "outline": "square",
              "holds": {{"diameter": 25.4}},
              "fold": {{"z": 19, "angle": 90, "through": {through},
                "exit": {{"bores": [{{"z0": 15, "z1": 19, "diameter": 25.4}}], "length": 19}}}}}},
              "holds": ["BS"], "seat": true, "reversed": {reversed}}}]}}"#
        ))
        .unwrap();
        expand(
            &p,
            &env(),
            &ExpandOpts {
                path: Some(path),
                ..Default::default()
            },
        )
    };
    let near = |a: [f64; 3], b: [f64; 3], tol: f64| (0..3).all(|i| (a[i] - b[i]).abs() < tol);
    let plate_back =
        r#""form": "plate", "thickness": 3, "glass": "N-BK7", "semi": 15, "split_face": "back""#;
    for form in [
        r#""form": "cube", "size": 12, "glass": "N-BK7""#,
        r#""form": "plate", "thickness": 3, "glass": "N-BK7", "semi": 15"#,
        plate_back,
        r#""form": "ideal""#,
    ] {
        let mut exits = Vec::new();
        let mut folds = Vec::new();
        for path in ["T", "R"] {
            let x = run(form, path, true, false).unwrap();
            let s = &x.system;
            assert_eq!(s.mechanics.len(), 2, "{form} {path}: {:?}", x.notes);
            assert!(
                !x.notes.iter().any(|n| n.text.contains("folds by")),
                "{form} {path}: {:?}",
                x.notes
            );
            let f0 = s.mechanics[0].frame(s).unwrap();
            let f1 = s.mechanics[1].frame(s).unwrap();
            // 入る側は大域の +z、折れる点は分ける面の上（キューブは入る面の頂点から 6 mm、表の平板・理想の面は z 20）
            assert!(
                near(lensbench_core::mech::axis(&f0), [0.0, 0.0, 1.0], 1e-9),
                "{form} {path}"
            );
            let fold = lensbench_core::mech::to_global(&f0, [0.0, 0.0, 19.0]);
            assert!(near(f1.0, fold, 1e-9), "{form} {path}: {:?}", f1.0);
            let c = if form.contains("cube") { 26.0 } else { 20.0 };
            assert!(near(fold, [0.0, 0.0, c], 1e-9), "{form} {path}: {fold:?}");
            folds.push(fold);
            exits.push(lensbench_core::mech::axis(&f1));
            let (px, py) = pupil(7);
            let v = vignetting(s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
            assert_eq!(v[0].passed, px.len(), "{form} {path}: {v:?}");
        }
        // 出る側の筒は、素通りでも反射でも同じ横の口の向き、同じ折れる点
        assert!(near(exits[0], exits[1], 1e-9), "{form}: {exits:?}");
        assert!(exits[0][2].abs() < 1e-9, "{exits:?}");
        assert!(near(folds[0], folds[1], 1e-9), "{form}: {folds:?}");
        // reversed: 素通りの光路では横の口が反射の反対の側。反射の光路は誤り
        let x = run(form, "T", true, true).unwrap();
        let s = &x.system;
        let f1 = s.mechanics[1].frame(s).unwrap();
        let e = lensbench_core::mech::axis(&f1);
        assert!(
            near(e, [-exits[0][0], -exits[0][1], -exits[0][2]], 1e-9),
            "{form}: {e:?}"
        );
        let err = run(form, "R", true, true).unwrap_err().to_string();
        assert!(err.contains("placed reversed"), "{form}: {err}");
    }
    // 光を分けない部品は、素通りの光路で「折る角が違う」注意
    let x = run(r#""form": "ideal""#, "T", false, false).unwrap();
    assert!(
        x.notes.iter().any(|n| n.text.contains("folds by 0.0 deg")),
        "{:?}",
        x.notes
    );
}

/// 光軸を折るだけのキューブを入れ替えて（reversed）置く: 入る側の筒の、折れる点より先の向こうの口の穴は、出る側の筒の
/// 後ろ（負の z）に出さず、出る側の穴は筒の 0〜length に収まる
#[test]
fn reversed_folding_cube_keeps_exit_bores_in_the_tube() {
    let m: lensbench_project::MechSpec = serde_json::from_str(
        r#"{"bores": [{"z0": 0, "z1": 12, "diameter": 20}, {"z0": 12, "z1": 25.4, "diameter": 20}],
            "length": 25.4, "fold": {"z": 12.7, "angle": 90,
              "exit": {"bores": [{"z0": 0, "z1": 12.7, "diameter": 20}], "length": 12.7}}}"#,
    )
    .unwrap();
    let s = m.fold_swapped();
    let f = s.fold.as_ref().unwrap();
    assert_eq!(f.exit.length, 12.7);
    assert!(
        f.exit
            .bores
            .iter()
            .all(|b| b.z0 >= -1e-12 && b.z1 <= f.exit.length + 1e-12),
        "{:?}",
        f.exit.bores
    );
    // 折れる点までの入る側の穴は出る側に残る（12.7 − 12 = 0.7 と 0.7〜12.7）
    let ends: Vec<(f64, f64)> = f.exit.bores.iter().map(|b| (b.z0, b.z1)).collect();
    assert_eq!(ends.len(), 2, "{ends:?}");
    assert!(
        (ends[0].0).abs() < 1e-12 && (ends[0].1 - 0.7).abs() < 1e-9,
        "{ends:?}"
    );
    assert!(
        (ends[1].0 - 0.7).abs() < 1e-9 && (ends[1].1 - 12.7).abs() < 1e-9,
        "{ends:?}"
    );
}

/// 状態のピックアップで玉の厚さを変えると、後ろの面で保持する部品も、同じ厚さを上書きに書いたときと同じ所に置かれる
/// （部品を置いてから厚さを変えない）
#[test]
fn state_pickups_move_the_parts_with_the_lens() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 10},
        "blocks": [{"type": "stop"}, {"type": "air", "t": 40},
          {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 12}, {"radius": -50, "semi": 12}]}},
          {"type": "air", "t": 45}],
        "mechanics": [{"name": "ring", "mech": {"bores": [{"z0": 0, "z1": 5, "diameter": 22}],
          "holds": {"diameter": 25, "seat_z": 2, "seat_back": true}}, "holds": ["L1"], "seat": true}],
        "states": [
          {"name": "pk", "picks": [{"to": {"block": "L1", "surface": 0, "field": "t"}, "offset": 3}]},
          {"name": "set", "set": {"L1": {"surface_edits": [{"surface": 0, "set": {"t": 7}}]}}}]}"#,
    )
    .unwrap();
    let parts = |state: Option<&str>| {
        let o = ExpandOpts {
            state,
            ..Default::default()
        };
        let s = expand(&p, &env(), &o).unwrap().system;
        format!("{:?}", s.mechanics)
    };
    assert_eq!(parts(Some("pk")), parts(Some("set")));
    assert_ne!(parts(Some("pk")), parts(None));
}

/// 追跡 `t` の光線 i の、光の通る順の点。先頭は物体からの区間の始まり（面 0）
fn points(
    s: &lensbench_core::System,
    t: &lensbench_core::system::Trace,
    i: usize,
) -> Vec<(usize, [f64; 3])> {
    let fr = lensbench_core::mech::frames(s, &s.mechanics).unwrap();
    let lead = lensbench_core::mech::Lead::new(s, s.mechanics.iter().zip(&fr));
    let mut q: Vec<(usize, [f64; 3])> = (t.rec.iter())
        .filter(|q| q.surf >= 1)
        .map(|q| (q.surf, q.entry(i).p))
        .collect();
    q.insert(0, (0, lead.start(t.p0[i], t.k0[i], q[0].1)));
    q
}

/// 瞳の点の数の割合は、瞳の面積の割合（縁の輪だけが切れる・横にずれた円で切れる）
#[test]
fn pupil_points_count_areas() {
    let (px, py) = lensbench_core::mech::pupil_points(lensbench_core::mech::PUPIL_RAYS);
    let share = |cut: &dyn Fn(f64, f64) -> bool| {
        let n = px.iter().zip(&py).filter(|(x, y)| cut(**x, **y)).count();
        100.0 * n as f64 / px.len() as f64
    };
    for ring in [0.5, 4.33, 12.0, 40.0] {
        let got = share(&|x, y| x * x + y * y > 1.0 - ring / 100.0);
        assert!((got - ring).abs() <= 0.1, "{ring} {got}");
    }
    // 中心を d ずらした同じ半径の円の外: 1 − (2 acos(d/2) − d √(1 − d²/4))/π
    for d in [0.1, 0.4, 0.8f64] {
        let lens = 2.0 * (d / 2.0).acos() - d * (1.0 - d * d / 4.0).sqrt();
        let want = 100.0 * (1.0 - lens / std::f64::consts::PI);
        let got = share(&|x, y| (x - d).powi(2) + y * y > 1.0);
        assert!((got - want).abs() < 0.5, "{d} {got} {want}");
    }
}
