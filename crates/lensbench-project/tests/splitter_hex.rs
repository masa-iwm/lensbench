//! 六角柱の BS（`form: hex`）: 透過はガラスの板、反射は 180° − 2θ の振れで透過と同じ光路、描く形は六角柱。

use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_project::{expand, paths, Env, ExpandOpts, Project};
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
  "wavelengths": [{"um": 0.5875618}], "primary": 1,
  "aperture": {"type": "na", "value": 0.05},
  "fields": {"type": "object_height", "points": [[0, 0], [0, 1.5], [1, -1]]},
  "object_distance": 50,"#;

fn proj(blocks: &str) -> Project {
    Project::from_json(&format!("{{ {HEAD} \"blocks\": {blocks} }}")).unwrap()
}

fn sys(blocks: &str, path: Option<&str>) -> System {
    expand(
        &proj(blocks),
        &env(),
        &ExpandOpts {
            path,
            ..Default::default()
        },
    )
    .unwrap()
    .system
}

/// UFPBS103 の形（入出力の面 10 mm、反射の振れ 67.5°）
fn hex(extra: &str) -> String {
    format!(
        r#"[{{"type": "stop", "semi": 3}}, {{"type": "air", "t": 10}},
           {{"type": "splitter", "id": "BS", "form": "hex", "size": 10, "glass": "N-BK7", "angle": [56.25, 0]{extra}}},
           {{"type": "air", "t": 30}}]"#
    )
}

fn chief(s: &System) -> lensbench_core::trace::RayOut {
    let r = s
        .try_trace(FieldSel::Index(0), &[0.0], &[0.0], Some(0), None, false)
        .unwrap()
        .rays[0];
    assert_eq!((r.status.code(), r.vig), (0, 0));
    r
}

/// 口 A から B までは size·tan θ のガラスの板
#[test]
fn hex_transmission_is_a_glass_block() {
    let l = 10.0 * 56.25f64.to_radians().tan();
    let bs = sys(&hex(""), None);
    let hand = sys(
        &format!(
            r#"[{{"type": "stop", "semi": 3}}, {{"type": "air", "t": 10}},
           {{"type": "lens", "source": {{"surfaces": [{{ "t": {l}, "medium": "N-BK7" }}, {{}}]}}}},
           {{"type": "air", "t": 30}}]"#
        ),
        None,
    );
    for f in 0..3 {
        let px = [0.0, 0.7, -0.5, 0.3];
        let py = [0.0, 0.2, 0.6, -0.9];
        let a = bs
            .try_trace(FieldSel::Index(f), &px, &py, Some(0), None, false)
            .unwrap();
        let b = hand
            .try_trace(FieldSel::Index(f), &px, &py, Some(0), None, false)
            .unwrap();
        for (ra, rb) in a.rays.iter().zip(&b.rays) {
            assert_eq!((ra.status.code(), ra.vig, rb.status.code()), (0, 0, 0));
            for k in 0..3 {
                assert!((ra.p[k] - rb.p[k]).abs() < 1e-11 && (ra.k[k] - rb.k[k]).abs() < 1e-12);
            }
            assert!((ra.opl - rb.opl).abs() < 1e-11);
        }
    }
}

/// 反射は 180° − 2θ = 67.5° 振れ、口 C の面に垂直に出る。中心から口までの光路は透過と同じ
#[test]
fn hex_reflection_deviates_by_its_angle_with_the_same_path() {
    let t = chief(&sys(&hex(""), Some("T")));
    let r = chief(&sys(&hex(""), Some("R")));
    let d = 67.5f64.to_radians();
    // 傾き x の分ける面の反射は y・z の面の中（キューブの [45, 0] は −y）
    assert!(r.k[0].abs() < 1e-12, "{:?}", r.k);
    assert!((r.k[2] - d.cos()).abs() < 1e-12, "{:?}", r.k);
    assert!((r.k[1].abs() - d.sin()).abs() < 1e-12, "{:?}", r.k);
    assert!((t.opl - r.opl).abs() < 1e-11, "{} {}", t.opl, r.opl);
    // 出た点: 中心 (0, 0, 10 + l/2) から反射の向きへ l/2 と空気 30
    let l = 10.0 * 56.25f64.to_radians().tan();
    let want = [
        0.0,
        r.k[1] * (l / 2.0 + 30.0),
        10.0 + l / 2.0 + r.k[2] * (l / 2.0 + 30.0),
    ];
    for k in 0..3 {
        assert!((r.p[k] - want[k]).abs() < 1e-10, "{:?} {want:?}", r.p);
    }
}

/// 透過の口 B で戻ると、反射は口 D（C の反対の向き）へ出る。経路の数はキューブと同じ
#[test]
fn hex_turns_back_like_a_cube() {
    let blocks = r#"[{"type": "stop", "semi": 3}, {"type": "air", "t": 10},
           {"type": "splitter", "id": "BS", "form": "hex", "size": 10, "glass": "N-BK7", "angle": [56.25, 0], "ar": "I.s=1,p=1"},
           {"type": "air", "t": 20}, {"type": "mirror", "back": true, "surface": { "coating": "I.s=0,p=0" } }, {"type": "air", "t": 30}]"#;
    assert_eq!(
        paths(&proj(blocks), &env()).unwrap(),
        vec!["TT", "TR", "RT", "RR"]
    );
    let rc = chief(&sys(&hex(""), Some("R")));
    let tr = chief(&sys(blocks, Some("TR")));
    for k in 0..3 {
        assert!((tr.k[k] + rc.k[k]).abs() < 1e-12, "{:?} {:?}", tr.k, rc.k);
    }
}

/// 描く形は 2 つの半分（8 点ずつ）で、合わせると図面の六角柱: 横 l、縦 size·(1 + 2 cos 67.5°)、高さ size
#[test]
fn hex_is_drawn_as_a_hexagonal_prism() {
    for path in ["T", "R"] {
        let s = sys(&hex(""), Some(path));
        assert_eq!(s.solids.len(), 2, "{path}");
        let fr = s.frames();
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for d in &s.solids {
            assert_eq!(d.pts.len(), 8);
            assert_eq!(d.glass, "N-BK7");
            let f = fr.surf[d.surface].unwrap();
            for p in &d.pts {
                let g = lensbench_core::math::add(f.o, lensbench_core::math::mv(&f.r, *p));
                for k in 0..3 {
                    lo[k] = lo[k].min(g[k]);
                    hi[k] = hi[k].max(g[k]);
                }
            }
        }
        let l = 10.0 * 56.25f64.to_radians().tan();
        let tall = 10.0 * (1.0 + 2.0 * 67.5f64.to_radians().cos());
        let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        for (k, want) in [10.0, tall, l].into_iter().enumerate() {
            assert!((size[k] - want).abs() < 1e-9, "{path} {size:?}");
        }
        assert!((lo[2] - 10.0).abs() < 1e-9, "{path} {lo:?}");
    }
}

#[test]
fn hex_angle_must_be_between_45_and_90() {
    for angle in ["[45, 0]", "[30, 0]", "[90, 0]", "[60, 10]"] {
        let blocks = format!(
            r#"[{{"type": "stop", "semi": 3}}, {{"type": "air", "t": 10}},
               {{"type": "splitter", "id": "BS", "form": "hex", "size": 10, "glass": "N-BK7", "angle": {angle}}},
               {{"type": "air", "t": 30}}]"#
        );
        let e = expand(&proj(&blocks), &env(), &ExpandOpts::default())
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains("hexagonal prism's angle"), "{angle}: {e}");
    }
}
