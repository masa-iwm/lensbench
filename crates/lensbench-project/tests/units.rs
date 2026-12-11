//! ブロック・群の id が玉・群のパラメータになる

use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};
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

const HEAD: &str = r#""glass_catalogs": ["SCHOTT"],
  "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}], "primary": 2,
  "aperture": {"type": "epd", "value": 10},
  "fields": {"type": "angle", "points": [[0, 0], [0, 14]]},"#;

fn project(blocks: &str) -> System {
    let p = Project::from_json(&format!("{{ {HEAD} \"blocks\": {blocks} }}")).unwrap();
    expand(&p, &env(), &ExpandOpts::default())
        .map(|x| x.system)
        .unwrap()
}

fn a0() -> System {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root().join("tests/refs/A0/system.zmx"), &opt).unwrap()
}

fn a0_blocks(a: f64, b: f64, group: &str) -> String {
    let s = a0();
    let t: Vec<f64> = s.surfaces.iter().map(|d| d.t).collect();
    format!(
        r#"[{{"type": "lens", "id": "L1", "source": {{"file": {{"path": "A0/system.zmx", "lens": 1}}}}}}, {{"type": "air", "id": "d1", "t": {a}}},
            {{"type": "group", "id": "g2", "blocks": [
               {{"type": "lens", "id": "L2", "source": {{"file": {{"path": "A0/system.zmx", "lens": 2}}}}}}]{group}}},
            {{"type": "air", "id": "d2", "t": {b}}},
            {{"type": "stop", "semi": {}}}, {{"type": "air", "t": {}}},
            {{"type": "lens", "id": "L3", "source": {{"file": {{"path": "A0/system.zmx", "lens": 3}}}}}}, {{"type": "air", "t": {}}},
            {{"type": "surfaces", "surfaces": [{{"t": {}}}]}}]"#,
        s.surfaces[5].semi, t[5], t[7], t[8]
    )
}

fn same_surfaces(a: &System, b: &System) {
    assert_eq!(a.surfaces.len(), b.surfaces.len());
    for (j, (x, y)) in a.surfaces.iter().zip(&b.surfaces).enumerate() {
        assert_eq!(format!("{x:?}"), format!("{y:?}"), "面 {j}");
    }
}

#[test]
fn block_ids_become_units() {
    let a = a0();
    let (t2, t4) = (a.surfaces[2].t, a.surfaces[4].t);
    let s = project(&a0_blocks(t2, t4, ""));
    let names: Vec<&str> = s.units.iter().map(|u| u.name.as_str()).collect();
    // 空気（面がない）は玉・群にしない
    assert_eq!(names, ["lens1", "lens2", "lens3", "L1", "L2", "g2", "L3"]);
    let u = |n: &str| s.units[s.find_unit(n).unwrap()].spans.clone();
    assert_eq!(u("L1"), vec![[1, 2]]);
    assert_eq!(u("g2"), vec![[3, 4]]);
    // 群の移動のパラメータ = プロジェクトの shift（面の列がビットまで同じ）
    let sh = 1.25;
    let by_param = s
        .with_params(&[(s.param("g2.shift").unwrap(), sh)])
        .unwrap();
    let by_block = project(&a0_blocks(t2, t4, &format!(r#", "shift": {sh}"#)));
    same_surfaces(&by_param, &by_block);
    // 偏心・傾きもプロジェクトの place と同じ位置へ（展開は座標ブレークを入れる）
    let m = s
        .with_params(&[
            (s.param("L2.dy").unwrap(), 0.1),
            (s.param("L2.tx").unwrap(), 0.5),
        ])
        .unwrap();
    let placed = project(&a0_blocks(t2, t4, "").replace(
        r#""id": "L2","#,
        r#""id": "L2", "decenter": [0, 0.1], "tilt": [0.5, 0, 0],"#,
    ));
    let (fm, fp) = (m.frames(), placed.frames());
    // 玉 2 の面（展開では座標ブレークの次）と、その後の面
    for (j, k) in [(3, 4), (4, 5), (5, 7), (8, 10)] {
        let (x, y) = (fm.surf[j].unwrap(), fp.surf[k].unwrap());
        for i in 0..3 {
            assert!(
                (x.o[i] - y.o[i]).abs() < 1e-12,
                "{j} {k}: {:?} {:?}",
                x.o,
                y.o
            );
        }
    }
}

#[test]
fn a_lens_in_a_double_pass_is_one_unit_with_two_spans() {
    let s = project(
        r#"[{"type": "stop", "semi": 5}, {"type": "air", "t": 20},
            {"type": "group", "id": "G", "blocks": [{"type": "lens", "id": "L", "source": {"surfaces": [{ "radius": 40, "t": 4, "medium": "N-BK7" }, {"radius": -60}]}}]},
            {"type": "air", "t": 30}, {"type": "mirror", "id": "M", "back": true}]"#,
    );
    let u = s.find_unit("L").unwrap();
    assert_eq!(s.units[u].spans, vec![[2, 3], [5, 6]]);
    assert_eq!(s.units[s.find_unit("M").unwrap()].spans, vec![[4, 4]]);
    let m = s
        .with_params(&[
            (s.param("G.dy").unwrap(), 0.05),
            (s.param("L.tx").unwrap(), 0.2),
        ])
        .unwrap();
    let f = m.frames();
    for (x, y) in [(2, 6), (3, 5)] {
        let (a, b) = (f.surf[x].unwrap(), f.surf[y].unwrap());
        for i in 0..3 {
            assert!((a.o[i] - b.o[i]).abs() < 1e-12);
        }
    }
    // 群の移動は往復とも
    let m = s
        .with_params(&[(s.param("G.shift").unwrap(), 2.5)])
        .unwrap();
    let t: Vec<f64> = m.surfaces.iter().map(|d| d.t).collect();
    assert_eq!(&t[1..7], &[22.5, 4.0, 27.5, -27.5, -4.0, -22.5]);
}

/// 往復でたどる Zernike の面: 復路の面の項の係数は往路の面へピックアップでつながり（往路を変えると復路も変わる）、
/// 鏡の面の項の係数は鏡のブロックの id で引ける（`M.z5`）
#[test]
fn zernike_terms_of_a_double_pass_are_linked() {
    let z = r#""shape": "zernike_standard", "zernike": {"fringe": false, "norm": 5, "coef": [0, 0, 0, 1e-4, 2e-5], "extrapolate": false, "dx": 0, "dy": 0}"#;
    let s = project(&format!(
        r#"[{{"type": "stop", "semi": 5}}, {{"type": "air", "t": 20}},
            {{"type": "lens", "id": "L", "source": {{"surfaces": [{{"radius": 40, "t": 4, "medium": "N-BK7", {z}}}, {{"radius": -60}}]}}}},
            {{"type": "air", "t": 30}}, {{"type": "mirror", "id": "M", "back": true, "surface": {{{z}}}}}]"#
    ));
    // 面 2 の復路は面 6
    let zp: Vec<_> = s
        .pickups
        .iter()
        .filter(|q| matches!(q.what, lensbench_core::param::Kind::Zern(_)))
        .collect();
    assert!(
        zp.iter().any(|q| q.src == 2 && q.dst == 6),
        "{:?}",
        s.pickups
    );
    let coef = |s: &System, j: usize| s.surfaces[j].zern().unwrap().coef.clone();
    let m = s.with_params(&[(s.param("2.z4").unwrap(), 3e-4)]).unwrap();
    assert_eq!(coef(&m, 2)[3], 3e-4);
    assert_eq!(coef(&m, 6)[3], 3e-4);
    let m = s.with_params(&[(s.param("M.z5").unwrap(), 7e-5)]).unwrap();
    assert_eq!(coef(&m, 4)[4], 7e-5);
}

#[test]
fn ids_that_cannot_be_units_are_warned() {
    // id「3」（数字だけ）は玉・群の名前にできない
    let p = Project::from_json(&format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop", "id": "3"}}, {{"type": "air", "t": 10}}] }}"#
    ))
    .unwrap();
    let (s, warn) = expand(&p, &env(), &ExpandOpts::default())
        .map(|x| (x.system, x.notes))
        .unwrap();
    assert!(s.find_unit("3").is_none());
    assert!(warn.iter().any(|w| w.text.contains("block 3")), "{warn:?}");
}

/// 傾けた玉の後が液浸の間隔（空気でない媒質）でも、玉の id は玉のパラメータになる。読込で作る玉（lens1）は間隔を
/// またいで後ろの玉まで 1 つに数えるので、半端に重なるものを外す
#[test]
fn a_tilted_lens_before_a_medium_gap_is_a_unit() {
    let p = Project::from_json(&format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 5}},
          {{"type": "lens", "id": "L", "tilt": [5, 0, 0], "source": {{"surfaces": [{{"radius": 20, "t": 3, "medium": "N-BK7"}}, {{"radius": -20}}]}}}},
          {{"type": "air", "t": 40, "medium": 1.33}},
          {{"type": "lens", "id": "L2", "source": {{"surfaces": [{{"radius": 30, "t": 2, "medium": "N-BK7"}}, {{"radius": -30}}]}}}},
          {{"type": "air", "t": 20}}] }}"#
    ))
    .unwrap();
    let (s, warn) = expand(&p, &env(), &ExpandOpts::default())
        .map(|x| (x.system, x.notes))
        .unwrap();
    assert!(
        !warn.iter().any(|w| w.text.contains("not made a lens")),
        "{warn:?}"
    );
    for id in ["L", "L2"] {
        assert!(s.find_unit(id).is_some(), "{id}");
    }
    // 後ろの玉に id が無くても、読込の玉（lens1）は残った範囲で作り直す
    let p = Project::from_json(&format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 5}},
          {{"type": "lens", "id": "L", "tilt": [5, 0, 0], "source": {{"surfaces": [{{"radius": 20, "t": 3, "medium": "N-BK7"}}, {{"radius": -20}}]}}}},
          {{"type": "air", "t": 40, "medium": 1.33}},
          {{"type": "lens", "source": {{"surfaces": [{{"radius": 30, "t": 2, "medium": "N-BK7"}}, {{"radius": -30}}]}}}},
          {{"type": "air", "t": 20}}] }}"#
    ))
    .unwrap();
    let s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
    let l = &s.units[s.find_unit("L").unwrap()];
    let a = &s.units[s.find_unit("lens1").unwrap()];
    assert!(a.auto);
    // 後ろの玉の 2 面だけ（L の範囲と重ならない）
    assert_eq!(a.spans.len(), 1);
    assert_eq!(
        a.spans[0][1] - a.spans[0][0],
        1,
        "{:?} {:?}",
        a.spans,
        l.spans
    );
    assert!(a.spans[0][0] > l.spans[0][1]);
}

/// 傾けた玉の id が玉のパラメータにならない（名前が数字だけ）ときも、重なりで外した読込の玉（lens1）は元に戻る
#[test]
fn a_dropped_auto_lens_comes_back_when_the_id_is_refused() {
    let p = Project::from_json(&format!(
        r#"{{ {HEAD} "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 5}},
          {{"type": "lens", "id": "12", "tilt": [5, 0, 0], "source": {{"surfaces": [{{"radius": 20, "t": 3, "medium": "N-BK7"}}, {{"radius": -20}}]}}}},
          {{"type": "air", "t": 40, "medium": 1.33}},
          {{"type": "lens", "source": {{"surfaces": [{{"radius": 30, "t": 2, "medium": "N-BK7"}}, {{"radius": -30}}]}}}},
          {{"type": "air", "t": 20}}] }}"#
    ))
    .unwrap();
    let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
    assert!(
        x.notes.iter().any(|w| w.text.contains("not made a lens")),
        "{:?}",
        x.notes
    );
    let s = x.system;
    let names: Vec<&str> = s.units.iter().map(|u| u.name.as_str()).collect();
    let a = &s.units[s.find_unit("lens1").unwrap_or_else(|| panic!("{names:?}"))];
    assert!(a.auto);
    // 液浸の間隔をまたいで両方の玉（4 面と座標ブレーク）
    assert!(
        a.spans.iter().map(|r| r[1] - r[0] + 1).sum::<usize>() >= 4,
        "{:?}",
        a.spans
    );
}

/// 玉 L1（置き方 place）の展開の面（座標ブレークを除く）の頂点と光軸の向き。vars は展開した系に当てる玉の動き
fn placed_faces(place: &lensbench_project::Place, vars: &[(&str, f64)]) -> Vec<[f64; 6]> {
    let mut l1 = serde_json::json!({"type": "lens", "id": "L1", "source": {"surfaces": [
        {"radius": 50, "medium": "N-BK7", "t": 3}, {"radius": -50}]}});
    let pv = serde_json::to_value(place).unwrap();
    for (k, x) in pv.as_object().unwrap() {
        l1[k] = x.clone();
    }
    let v = serde_json::json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 5},
        "blocks": [{"type": "stop", "id": "ST", "semi": 2.5}, {"type": "air", "id": "A0", "t": 5},
            l1, {"type": "air", "id": "A1", "t": 50}]
    });
    let p = Project::from_json(&v.to_string()).unwrap();
    let mut s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
    for (n, x) in vars {
        let q = s.param(n).unwrap();
        s.set_param(q, *x).unwrap();
    }
    let f = s.frames();
    (0..s.surfaces.len())
        .filter(|&j| !s.surfaces[j].is_coord_break())
        .filter_map(|j| {
            let fr = f.surf[j].as_ref()?;
            let z = lensbench_core::math::mv(&fr.r, [0.0, 0.0, 1.0]);
            Some([fr.o[0], fr.o[1], fr.o[2], z[0], z[1], z[2]])
        })
        .collect()
}

/// 玉の動き（`L1.decenter/0`・`L1.tilt/0` …、`L1.dx` などの別名）を置き方に足した `Place::moved_by` の置き方は、
/// 動かした系と同じ面の位置・向きになる。偏心した置き方を傾ける動きは置き方で書けないので None
#[test]
fn unit_motion_folds_into_the_placement() {
    use lensbench_project::Place;
    let place = |d: [f64; 2], t: [f64; 3]| Place {
        decenter: d,
        tilt: t,
        ..Place::default()
    };
    let near = |a: &[[f64; 6]], b: &[[f64; 6]]| {
        let e = a
            .iter()
            .zip(b)
            .flat_map(|(x, y)| x.iter().zip(y).map(|(p, q)| (p - q).abs()))
            .fold(0.0, f64::max);
        assert!(a.len() == b.len() && e < 1e-12, "{e}");
    };
    let cases: [([f64; 2], [f64; 3], [f64; 5]); 4] = [
        ([0.0, 0.0], [0.0, 0.0, 0.0], [0.3, 1.0, 2.0, -1.5, 4.0]),
        ([0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0, 0.0]),
        ([0.0, 0.0], [0.0, 3.0, 1.0], [0.0, 0.0, 2.0, 0.5, -3.0]),
        ([0.4, -0.2], [1.0, 2.0, 3.0], [0.1, 0.2, 0.0, 0.0, 0.0]),
    ];
    let names = [
        "L1.decenter/0",
        "L1.decenter/1",
        "L1.tilt/0",
        "L1.tilt/1",
        "L1.tz",
    ];
    for (d, t, m) in cases {
        let p0 = place(d, t);
        let vars: Vec<(&str, f64)> = names.iter().copied().zip(m).collect();
        let want = placed_faces(&p0, &vars);
        let got = p0.moved_by(m).unwrap();
        near(&placed_faces(&got, &[]), &want);
    }
    // 偏心した置き方を x のまわりに傾ける: 偏心が光軸の向きの成分を持つ
    assert!(place([0.0, 1.0], [0.0; 3])
        .moved_by([0.0, 0.0, 2.0, 0.0, 0.0])
        .is_none());
}
