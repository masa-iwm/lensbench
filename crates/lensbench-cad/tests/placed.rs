//! 品の STEP を系に置いて描くまでの通し（プロジェクトの展開 → 場面 → 詳しい形の網）
#![cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
#![allow(clippy::unwrap_used)] // 試験の補助は panic で知らせる

use lensbench_core::math::V3;
use lensbench_export::mesh::{meshes, Mesh, MeshKind, Options3D};

/// 45° のミラーで光軸を折るマウント。試験用に書いたもので、メーカーの部品ではない。素子の穴（Ø25.5）は 45° に傾き、
/// その縁に幅 4 mm の切り欠きがある。押さえの環は別の立体。折れる点は原点で、Ø12 の口が z −16（入る口）と y 18（出る口）にある
const STEP: &str = include_str!("data/folding_mount.stp");

/// マウントを座で置いて、ミラー（x のまわりに 45°）で光軸を +z から折る系の網。入る光軸の、ミラーまでの長さは 60 mm。
/// `detail` は詳しい形で描くか
fn placed(reversed: bool, detail: bool) -> Vec<Mesh> {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("lensbench-cad-placed-{reversed}-{detail}"));
    std::fs::create_dir_all(&dir).unwrap();
    // 品の寸法は、カタログを作るときと同じ測りで STEP から取る
    let mech = lensbench_catalog::step::read_step_fold(STEP, 25.4)
        .unwrap()
        .frame
        .unwrap();
    let catalog = serde_json::json!({
        "version": 2, "vendor": "LB",
        "items": { "FM": { "kind": "mount", "mech": mech, "cad": { "step": "https://example.com/fm.step" } } },
    });
    std::fs::write(dir.join("lb.json"), catalog.to_string()).unwrap();
    let step = dir.join("fm.step");
    std::fs::write(&step, STEP).unwrap();
    let find = |item: &str, url: &str| {
        (item == "FM" && url == "https://example.com/fm.step").then(|| step.clone())
    };
    let project = serde_json::json!({
        "wavelengths": [{ "um": 0.5876 }],
        "aperture": { "type": "epd", "value": 8 },
        "fields": { "points": [[0, 0]] },
        "blocks": [
            { "type": "stop", "id": "stop" },
            { "type": "air", "t": 60 },
            { "type": "mirror", "id": "M", "fold": [45, 0], "surface": { "semi": 12.7 } },
            { "type": "air", "t": 50 },
        ],
        "mechanics": [{ "name": "FM", "source": { "user": { "path": "lb.json", "item": "FM" } }, "holds": ["M"], "seat": true, "reversed": reversed }],
    });
    let p = lensbench_project::Project::from_json(&project.to_string()).unwrap();
    let env = lensbench_project::Env {
        base: dir.clone(),
        step_files: Some(&find),
        ..Default::default()
    };
    let s = lensbench_project::expand(&p, &env, &Default::default())
        .unwrap()
        .system;
    let sc = lensbench_export::scene::build(&s, &Default::default()).unwrap();
    let o = Options3D {
        mech_detail: detail.then(lensbench_cad::detail::details),
        ..Default::default()
    };
    meshes(&sc, &o, None)
}

/// 面 `axis` = `at` の上にある口（Ø12）の縁の点。外形の角・ほかの穴と分けるため、口の軸（`center` を通る）から 10 mm の中だけ
fn port(m: &Mesh, axis: usize, at: f64, center: V3) -> Vec<f64> {
    m.pos
        .iter()
        .filter(|p| (p[axis] - at).abs() < 1e-9)
        .map(|p| {
            let d: V3 = std::array::from_fn(|i| if i == axis { 0.0 } else { p[i] - center[i] });
            lensbench_core::math::norm(d)
        })
        .filter(|r| *r < 10.0)
        .collect()
}

/// 測った品をミラーに座で置くと、詳しい形の入る口・出る口の穴（Ø12）の軸が系の 2 本の光軸に乗り、傾いた穴の縁の切り欠きが
/// 決まった側に来る。`reversed` は 2 つの口が入れ替わる。別の立体の環も一緒に描き、出る側の簡易外形は重ねない
#[test]
fn folding_mount_is_drawn_on_the_two_axes_of_the_system() {
    // 光軸の折れる点
    let o = [0.0, 0.0, 60.0];
    // (reversed, 入る口の面の z, 出る口の面の y, STEP の点を系の座標へ写す式)
    type Case = (bool, f64, f64, fn(V3) -> V3);
    let cases: [Case; 2] = [
        (false, 60.0 - 16.0, 18.0, |p| [p[0], p[1], 60.0 + p[2]]),
        (true, 60.0 - 18.0, 16.0, |p| [p[0], -p[2], 60.0 - p[1]]),
    ];
    for (reversed, entrance, exit, to) in cases {
        let ms = placed(reversed, true);
        let mech: Vec<&Mesh> = ms.iter().filter(|m| m.kind == MeshKind::Mech).collect();
        assert_eq!(mech.len(), 1, "出る側の簡易外形は描かない");
        let m = mech[0];
        assert_eq!(m.name, "FM");
        // 本体 202 と環 140。面の切り抜き方を変えたら数は変わる
        assert_eq!(m.tris.len(), 342, "reversed {reversed}");

        for r in [port(m, 2, entrance, o), port(m, 1, exit, o)] {
            assert!(r.len() > 8, "reversed {reversed}: {r:?}");
            assert!(
                r.iter().all(|r| (r - 6.0).abs() < 1e-6),
                "reversed {reversed}: {r:?}"
            );
        }
        // 口の面が外形の端（光はどちらの口でも、部品の外から入って外へ出る）
        let min_z = m.pos.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
        let max_y = m.pos.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
        assert!((min_z - entrance).abs() < 1e-9, "{min_z}");
        assert!((max_y - exit).abs() < 1e-9, "{max_y}");
        // 切り欠きの角（x ±2）と、環の外の縁（STEP の軸 (0, 1, −1)/√2 の上で −7 mm、半径 12.5 の点）
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let marks = [
            [2.0, 16.0 - 8.0 * 2f64.sqrt(), 16.0],
            [-2.0, 16.0 - 8.0 * 2f64.sqrt(), 16.0],
            [0.0, (12.5 - 7.0) * s, (12.5 + 7.0) * s],
        ];
        for q in marks.map(to) {
            assert!(
                (m.pos.iter()).any(|p| (0..3).all(|i| (p[i] - q[i]).abs() < 1e-6)),
                "reversed {reversed}: {q:?}"
            );
        }
    }
}

/// 詳しい形を頼まなければ、同じ品は入る側・出る側の 2 つの簡易外形で描く
#[test]
fn folding_mount_without_detail_is_two_simple_outlines() {
    let ms = placed(false, false);
    let names: Vec<&str> = (ms.iter().filter(|m| m.kind == MeshKind::Mech))
        .map(|m| m.name.as_str())
        .collect();
    assert_eq!(names, ["FM", "FM exit"]);
}
