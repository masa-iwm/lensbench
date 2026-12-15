//! 軸外の鏡（鏡のブロックの `off_axis`）: 軸外放物面鏡は平行光を反射焦点距離の所に集める

use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_project::{expand, Env, ExpandOpts, Project};
use std::path::PathBuf;

fn env() -> Env<'static> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        step_files: None,
        base: root.join("tests/refs"),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    }
}

fn project(blocks: &str) -> Result<System, String> {
    let txt = format!(
        r#"{{"wavelengths": [{{"um": 0.55}}], "aperture": {{"type": "epd", "value": 10}}, "blocks": {blocks}}}"#
    );
    let p = Project::from_json(&txt).unwrap();
    expand(&p, &env(), &ExpandOpts::default())
        .map(|x| x.system)
        .map_err(|e| e.to_string())
}

/// 軸外角 θ [deg]・反射焦点距離 rfl の軸外放物面鏡の (親の焦点距離, 軸外の距離)
fn oap(theta: f64, rfl: f64) -> (f64, f64) {
    let t = theta.to_radians();
    (rfl * (1.0 + t.cos()) / 2.0, rfl * t.sin())
}

/// 軸上の平行光の像面での位置（局所座標の x・y）と方向
fn image_rays(s: &System) -> Vec<([f64; 3], [f64; 3])> {
    let (mut px, mut py) = (vec![0.0], vec![0.0]);
    for i in 0..12 {
        let a = i as f64 * 30f64.to_radians();
        for r in [0.5, 1.0] {
            px.push(r * a.cos());
            py.push(r * a.sin());
        }
    }
    let t = s
        .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
        .unwrap();
    t.rays
        .iter()
        .map(|r| {
            assert!(r.status.is_ok(), "{:?}", r.status);
            assert_eq!(r.vig, 0);
            (r.xyz, r.lmn)
        })
        .collect()
}

fn mirror(off: [f64; 2], pfl: f64, extra: &str) -> String {
    format!(
        r#"{{"type": "mirror", "off_axis": [{}, {}], "surface": {{"radius": {}, "conic": -1, "semi": 12.7}}{extra}}}"#,
        off[0],
        off[1],
        -2.0 * pfl
    )
}

#[test]
fn an_off_axis_parabola_focuses_collimated_light_at_its_reflected_focal_length() {
    for theta in [90.0, 45.0, 30.0] {
        let rfl = 50.8;
        let (pfl, oad) = oap(theta, rfl);
        for off in [[0.0, oad], [0.0, -oad], [oad, 0.0], [oad * 0.6, oad * 0.8]] {
            let s = project(&format!(
                r#"[{{"type": "stop"}}, {{"type": "air", "t": 20}}, {}, {{"type": "air", "t": {rfl}}}]"#,
                mirror(off, pfl, "")
            ))
            .unwrap();
            let rays = image_rays(&s);
            for (xyz, _) in &rays {
                assert!(
                    xyz[0].hypot(xyz[1]) < 1e-9,
                    "θ {theta} off {off:?}: {xyz:?}"
                );
            }
            // 主光線は新しい光軸に乗る
            let (_, k) = rays[0];
            assert!(k[0].hypot(k[1]) < 1e-12, "θ {theta} off {off:?}: {k:?}");
        }
    }
}

#[test]
fn an_off_axis_mirror_expands_to_a_decenter_the_parent_and_a_turn() {
    let (pfl, oad) = oap(90.0, 50.8);
    let s = project(&format!(
        r#"[{{"type": "stop"}}, {{"type": "air", "t": 20}}, {}, {{"type": "air", "t": 50.8}}]"#,
        mirror([0.0, oad], pfl, "")
    ))
    .unwrap();
    let n = s.surfaces.len();
    // 物体・絞り・偏心・親の面・傾き・像
    assert_eq!(n, 6);
    let (c1, m, c2) = (&s.surfaces[2], &s.surfaces[3], &s.surfaces[4]);
    assert_eq!(c1.cb(), [0.0, -oad, 0.0, 0.0, 0.0]);
    assert!((m.c + 1.0 / (2.0 * pfl)).abs() < 1e-15);
    assert_eq!(m.k, -1.0);
    // 切り出しの中心の矢高へ（90° では −PFL）
    assert!((m.t + pfl).abs() < 1e-12, "{}", m.t);
    assert!((m.semi - (oad + 12.7)).abs() < 1e-12);
    assert_eq!(
        m.ap,
        lensbench_core::surface::Aperture::Circular {
            min: 0.0,
            max: 12.7,
            dx: 0.0,
            dy: oad
        }
    );
    let d = c2.cb();
    assert_eq!(&d[..2], &[0.0, oad]);
    assert!((d[2].abs() - 90.0).abs() < 1e-12 && d[3] == 0.0, "{d:?}");
}

#[test]
fn an_off_axis_mirror_after_a_fold_still_focuses() {
    let (pfl, oad) = oap(45.0, 101.6);
    let s = project(&format!(
        r#"[{{"type": "stop"}}, {{"type": "air", "t": 20}}, {{"type": "mirror", "fold": [45, 0], "surface": {{"semi": 20}}}},
            {{"type": "air", "t": 30}}, {}, {{"type": "air", "t": 101.6}}]"#,
        mirror([oad, 0.0], pfl, "")
    ))
    .unwrap();
    for (xyz, _) in image_rays(&s) {
        assert!(xyz[0].hypot(xyz[1]) < 1e-9, "{xyz:?}");
    }
}

#[test]
fn a_mount_decenter_of_an_off_axis_mirror_moves_the_focus_with_it() {
    // 親の放物面を x へ 0.5 ずらすと、焦点も一緒に動く（軸上の平行光は親の軸に平行なまま、像は点のまま）
    let (pfl, oad) = oap(90.0, 50.8);
    let s = project(&format!(
        r#"[{{"type": "stop"}}, {{"type": "air", "t": 20}}, {}, {{"type": "air", "t": 50.8}}]"#,
        mirror([0.0, oad], pfl, r#", "decenter": [0.5, 0]"#)
    ))
    .unwrap();
    for (xyz, _) in image_rays(&s) {
        assert!(
            (xyz[0] - 0.5).abs() < 1e-9 && xyz[1].abs() < 1e-9,
            "{xyz:?}"
        );
    }
    // 入射面に垂直な軸（x）のまわりに傾けると、出ていく光線は傾きの 2 倍で振れる。回す中心は切り出しの中心なので、
    // 主光線は像面で RFL·tan 2α の所に来る
    let a = 0.01f64;
    let s = project(&format!(
        r#"[{{"type": "stop"}}, {{"type": "air", "t": 20}}, {}, {{"type": "air", "t": 50.8}}]"#,
        mirror([0.0, oad], pfl, &format!(r#", "tilt": [{a}, 0, 0]"#))
    ))
    .unwrap();
    let (xyz, k) = image_rays(&s)[0];
    let want = 50.8 * (2.0 * a.to_radians()).tan();
    assert!(
        (xyz[1] - want).abs() < 1e-9 && xyz[0].abs() < 1e-12,
        "{xyz:?} {want}"
    );
    assert!((k[1] - (2.0 * a.to_radians()).sin()).abs() < 1e-9, "{k:?}");
}

#[test]
fn an_off_axis_mirror_refuses_fold_back_and_surface_tilts() {
    let (pfl, oad) = oap(90.0, 50.8);
    for extra in [r#", "fold": [10, 0]"#, r#", "back": true"#] {
        let e = project(&format!(
            r#"[{{"type": "stop"}}, {{"type": "air", "t": 20}}, {}, {{"type": "air", "t": 50.8}}]"#,
            mirror([0.0, oad], pfl, extra)
        ))
        .unwrap_err();
        assert!(e.contains("off-axis"), "{e}");
    }
    let e = project(&format!(
        r#"[{{"type": "stop"}}, {{"type": "air", "t": 20}},
            {{"type": "mirror", "off_axis": [0, {oad}], "surface": {{"radius": {}, "conic": -1, "semi": 12.7, "before": {{"tilt": [1, 0, 0]}}}}}},
            {{"type": "air", "t": 50.8}}]"#,
        -2.0 * pfl
    ))
    .unwrap_err();
    assert!(e.contains("off-axis"), "{e}");
}
