//! 光源（`sources`）と検出器のセンサ（`camera` の `sensor`）: 書式の誤り、スペクトルの重み、開口に入る割合、電子数

use lensbench_project::light::{ApertureSize, BeamProfile, Collimated, Emission, Fiber, PointLaw};
use lensbench_project::{LightSource, Project, Sensor};
use serde_json::json;

fn project(extra: serde_json::Value) -> serde_json::Value {
    let mut v = json!({
        "wavelengths": [{"um": 0.6}, {"um": 0.8, "weight": 3}],
        "aperture": {"type": "epd", "value": 10},
        "blocks": [{"type": "stop", "semi": 5}, {"type": "air", "t": 10}]
    });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn read(v: &serde_json::Value) -> Result<Project, String> {
    Project::from_json(&v.to_string()).map_err(|e| e.to_string())
}

#[test]
fn source_checks() {
    let ok = read(&project(json!({"sources": [{"id": "a", "power_w": 1e-3}]}))).unwrap();
    assert_eq!(ok.sources[0].power_w, Some(1e-3));
    for (v, msg) in [
        (json!({"sources": [{"id": "a", "power_w": 0}]}), "power_w 0"),
        (
            json!({"sources": [{"id": "a", "power_w": 1}, {"id": "a", "power_w": 2}]}),
            "two or more sources with id a",
        ),
        (
            json!({"sources": [{"id": "a", "power_w": 1, "emission": {"fiber": {"na": 0.1, "mfd_um": 5}}}]}),
            "one of na and mfd_um",
        ),
        (
            json!({"sources": [{"id": "a", "power_w": 1, "spectrum": {"table": [[0.8, 1], [0.6, 1]]}}]}),
            "must increase",
        ),
        (
            json!({"sources": [{"id": "a", "power_w": 1}], "beams": [{"name": "b", "source": "x"}]}),
            "beam b: no source x",
        ),
        (
            json!({"sources": [{"id": "a"}]}),
            "one of power_w and from_beam",
        ),
        (
            json!({"sources": [{"id": "a", "power_w": 1, "from_beam": {"beam": "x"}}]}),
            "one of power_w and from_beam",
        ),
        (
            json!({"sources": [{"id": "a", "from_beam": {"beam": "x"}}]}),
            "is the end of a fiber",
        ),
        (
            json!({"sources": [{"id": "a", "from_beam": {"beam": "x"}, "emission": {"fiber": {"na": 0.1}}}]}),
            "from_beam: no beam x",
        ),
        (
            json!({
                "sources": [
                    {"id": "a", "power_w": 1},
                    {"id": "f", "from_beam": {"beam": "x"}, "emission": {"fiber": {"na": 0.1}}}
                ],
                "beams": [{"name": "x", "source": "a"}]
            }),
            "the source of beam x (a) must be the end of a fiber",
        ),
        (
            json!({
                "sources": [
                    {"id": "a", "power_w": 1, "emission": {"fiber": {"na": 0.1}}},
                    {"id": "f", "from_beam": {"beam": "x", "loss_db": -1}, "emission": {"fiber": {"na": 0.1}}}
                ],
                "beams": [{"name": "x", "source": "a"}]
            }),
            "loss_db -1",
        ),
        (
            json!({
                "sources": [
                    {"id": "a", "power_w": 1, "emission": {"fiber": {"na": 0.1}}},
                    {"id": "f", "from_beam": {"beam": "x", "field": 0}, "emission": {"fiber": {"na": 0.1}}}
                ],
                "beams": [{"name": "x", "source": "a"}]
            }),
            "from_beam field 0",
        ),
    ] {
        let e = read(&project(v)).unwrap_err();
        assert!(e.contains(msg), "{e}");
    }
}

#[test]
fn beam_source_choice() {
    let one = read(&project(json!({"sources": [{"id": "a", "power_w": 1}]}))).unwrap();
    assert_eq!(one.beam_source(None).unwrap().id, "a");
    let two = read(&project(json!({
        "sources": [{"id": "a", "power_w": 1}, {"id": "b", "power_w": 2}],
        "beams": [{"name": "x", "source": "b"}, {"name": "y"}]
    })))
    .unwrap();
    assert_eq!(two.beam_source(Some("x")).unwrap().id, "b");
    let e = two.beam_source(Some("y")).unwrap_err().to_string();
    assert!(e.contains("beam y has no source"), "{e}");
    let none = read(&project(json!({}))).unwrap();
    assert!(none.beam_source(None).is_err());
}

#[test]
fn spectral_weights() {
    let src = |spectrum: serde_json::Value| -> LightSource {
        serde_json::from_value(json!({"id": "s", "power_w": 1, "spectrum": spectrum})).unwrap()
    };
    // 省略はシステムの重みを和 1 に
    let plain: LightSource = serde_json::from_value(json!({"id": "s", "power_w": 1})).unwrap();
    assert_eq!(
        plain.spectral_weights(&[0.6, 0.8], &[1.0, 3.0]).unwrap(),
        vec![0.25, 0.75]
    );
    // ガウス: 中心から半値半幅の点の重みは中心の半分
    let g = src(json!({"gaussian": {"center_um": 0.7, "fwhm_um": 0.2}}));
    let w = g.spectral_weights(&[0.7, 0.8], &[1.0, 1.0]).unwrap();
    assert!((w[1] / w[0] - 0.5).abs() < 1e-15, "{w:?}");
    // 表: 間は線形、外は 0
    let t = src(json!({"table": [[0.6, 1], [0.8, 3]]}));
    let w = t.spectral_weights(&[0.7, 0.9], &[1.0, 1.0]).unwrap();
    assert_eq!(w, vec![1.0, 0.0]);
    let e = t.spectral_weights(&[0.5], &[1.0]).unwrap_err().to_string();
    assert!(e.contains("zero at every system wavelength"), "{e}");
}

#[test]
fn aperture_fraction() {
    let cone = ApertureSize::Cone { sin: 0.05 };
    let fiber = Emission::Fiber(Fiber {
        na: Some(0.1),
        mfd_um: None,
    });
    let f = fiber.fraction(cone, 0.6).unwrap();
    assert!((f - (1.0 - (-0.5f64).exp())).abs() < 1e-15);
    // モードフィールド径から: θ = λ / (π w₀)
    let mfd = Emission::Fiber(Fiber {
        na: None,
        mfd_um: Some(2.0 * 0.6 / (std::f64::consts::PI * 0.1)),
    });
    assert!((mfd.fraction(cone, 0.6).unwrap() - f).abs() < 1e-15);
    let lam = Emission::Point(PointLaw::Lambertian);
    assert!((lam.fraction(cone, 0.6).unwrap() - 0.0025).abs() < 1e-17);
    let iso = Emission::Point(PointLaw::Isotropic);
    let a = 0.05f64.asin();
    assert!((iso.fraction(cone, 0.6).unwrap() - 0.5 * (1.0 - a.cos())).abs() < 1e-15);
    let pupil = ApertureSize::Pupil { diameter_mm: 2.0 };
    let flat = Emission::Collimated(Collimated {
        diameter_mm: 4.0,
        profile: BeamProfile::Flat,
    });
    assert_eq!(flat.fraction(pupil, 0.6).unwrap(), 0.25);
    let gauss = Emission::Collimated(Collimated {
        diameter_mm: 2.0,
        profile: BeamProfile::Gaussian,
    });
    assert!((gauss.fraction(pupil, 0.6).unwrap() - (1.0 - (-2.0f64).exp())).abs() < 1e-15);
    // 物体の種類と出方が食い違う
    let e = fiber.fraction(pupil, 0.6).unwrap_err().to_string();
    assert!(e.contains("finite object distance"), "{e}");
    assert!(flat.fraction(cone, 0.6).is_err());
}

#[test]
fn sensor_electrons() {
    let s: Sensor = serde_json::from_value(json!({
        "pixel_um": [3, 4], "pixels": [10, 20], "qe": [[0.5, 0.2], [0.7, 0.6]], "full_well": 1000, "bits": 10
    }))
    .unwrap();
    s.check().unwrap();
    assert_eq!(s.size_mm(), [0.03, 0.08]);
    assert!((s.qe_at(0.6).unwrap() - 0.4).abs() < 1e-15);
    assert!(s.qe_at(0.8).is_err());
    // 1 J の光子の数 λ / (h c) × QE
    let n = s.electrons_per_joule(0.6).unwrap();
    let want = 0.4 * 0.6e-6 / (6.626_070_15e-34 * 299_792_458.0);
    assert!((n / want - 1.0).abs() < 1e-14, "{n} {want}");
    let bad: Sensor =
        serde_json::from_value(json!({"pixel_um": 3, "pixels": [1, 1], "qe": 0.5, "bits": 8}))
            .unwrap();
    assert!(bad.check().unwrap_err().contains("bits need full_well"));
}

#[test]
fn polarizer_sensor() {
    // 偏光センサ: qe は透過軸に沿った直線偏光での値。光量の計算（qe_at）は偏光していない光の値
    let s: Sensor = serde_json::from_value(json!({
        "pixel_um": 3.45, "pixels": [10, 10], "qe": [[0.5, 0.4], [0.7, 0.6]],
        "filter": {"polarizer": {"layout": [90, 45, 135, 0], "extinction": [[0.5, 100], [0.7, 300]]}}
    }))
    .unwrap();
    s.check().unwrap();
    assert!((s.qe_axis_at(0.6).unwrap() - 0.5).abs() < 1e-15);
    assert!((s.qe_at(0.6).unwrap() - 0.5 * (1.0 + 1.0 / 200.0) / 2.0).abs() < 1e-15);
    // 画素ごとの偏光子の向きを扱う計算の電子の数は表の QE のまま
    let k = s.axis_electrons_per_joule(0.6).unwrap() / s.electrons_per_joule(0.6).unwrap();
    assert!((k - 2.0 / (1.0 + 1.0 / 200.0)).abs() < 1e-14, "{k}");
    // 消光比の表の外は端の値、省略は理想の偏光子（半分）
    let pol = s.filter.as_ref().unwrap().polarizer.as_ref().unwrap();
    assert_eq!(pol.extinction_at(0.4, None).unwrap(), 100.0);
    let ideal: Sensor = serde_json::from_value(json!({
        "pixel_um": 3.45, "pixels": [10, 10], "qe": 0.6, "filter": {"polarizer": {"layout": [0, 45, 90, 135]}}
    }))
    .unwrap();
    assert!((ideal.qe_at(0.6).unwrap() - 0.3).abs() < 1e-15);
    let bad: Sensor = serde_json::from_value(json!({
        "pixel_um": 3.45, "pixels": [10, 10], "qe": 0.6,
        "filter": {"polarizer": {"layout": [0, 45, 90, 135], "extinction": 0.5}}
    }))
    .unwrap();
    assert!(bad.check().unwrap_err().contains("extinction 0.5"));
}

#[test]
fn camera_block() {
    let cam = json!({"type": "camera", "id": "cam", "sensor": {"pixel_um": 5, "pixels": [100, 100], "qe": 0.5}, "exposure_s": 0.01});
    let mut v = project(json!({}));
    v["blocks"].as_array_mut().unwrap().push(cam.clone());
    let p = read(&v).unwrap();
    assert_eq!(p.detector().unwrap().kind, "camera");
    // センサの値の誤りは読むときに
    let mut bad = cam.clone();
    bad["sensor"]["qe"] = json!(1.5);
    let mut v = project(json!({}));
    v["blocks"].as_array_mut().unwrap().push(bad);
    let e = read(&v).unwrap_err();
    assert!(e.contains("sensor qe 1.5"), "{e}");
    // 露光は時間か目標のどちらか 1 つ（0 より大きい）
    for (extra, want) in [
        (
            json!({"exposure_target_e": 8000}),
            "exposure_s and exposure_target_e",
        ),
        (
            json!({"exposure_s": null, "exposure_target_e": 0}),
            "exposure_target_e 0",
        ),
    ] {
        let mut bad = cam.clone();
        for (k, x) in extra.as_object().unwrap() {
            bad[k] = x.clone();
        }
        let mut v = project(json!({}));
        v["blocks"].as_array_mut().unwrap().push(bad);
        let e = read(&v).unwrap_err();
        assert!(e.contains(want), "{e}");
    }
    // BS の口の先の並びの最後にも置ける
    let v = project(json!({"blocks": [
        {"type": "stop", "semi": 5},
        {"type": "air", "t": 10},
        {"type": "splitter", "id": "BS", "form": "ideal", "ports": {
            "b": [{"type": "air", "t": 10}],
            "c": [{"type": "air", "t": 20}, cam.clone()]
        }}
    ]}));
    let p = read(&v).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let env = lensbench_project::Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let x = lensbench_project::expand(
        &p,
        &env,
        &lensbench_project::ExpandOpts {
            path: Some("R"),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(x.detector.as_ref().unwrap().id, "cam");
    let t = lensbench_project::expand(
        &p,
        &env,
        &lensbench_project::ExpandOpts {
            path: Some("T"),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(t.detector.is_none());
}

#[test]
fn color_sensor_cells_and_checks() {
    // ベイヤーだけ（GRBG）: 周期 2 に 3 組、緑は 2 画素。QE は色ごとの表、偏光していない光の QE は画素の数の平均
    let s: Sensor = serde_json::from_value(json!({
        "pixel_um": 2.0, "pixels": [5, 3],
        "qe": {"r": [[0.4, 0.1], [0.7, 0.4]], "g": [[0.4, 0.2], [0.7, 0.5]], "b": [[0.4, 0.3], [0.7, 0.6]]},
        "filter": {"bayer": "GRBG"}
    }))
    .unwrap();
    s.check().unwrap();
    let cells = s.cells();
    let names: Vec<String> = cells.iter().map(|c| c.name()).collect();
    assert_eq!(names, ["g", "r", "b"]);
    assert_eq!(cells[0].at, vec![[0, 0], [1, 1]]);
    // 奇数の画素の数（5 × 3）: 緑 3·3 + 2·1 = 8、赤 2·2 = 4、青 3·1 = 3
    let n: Vec<u64> = cells.iter().map(|c| c.count(s.pixels)).collect();
    assert_eq!(n, [8, 4, 3]);
    let want = (0.15 + 2.0 * 0.25 + 0.35) / 4.0;
    assert!((s.qe_at(0.45).unwrap() - want).abs() < 1e-15);
    // 偏光子の無いカラーは向きの無い組。偏光していない光の QE と表の QE は同じ
    assert_eq!(s.qe_axis_at(0.45).unwrap(), s.qe_at(0.45).unwrap());
    // 誤り: 色の表なしのベイヤー、ベイヤーなしの色の表、ベイヤーなしの色ごとの消光比
    let bad = |v: serde_json::Value| -> String {
        serde_json::from_value::<Sensor>(v)
            .unwrap()
            .check()
            .unwrap_err()
    };
    let e = bad(json!({"pixel_um": 2.0, "pixels": [4, 4], "qe": 0.5, "filter": {"bayer": "RGGB"}}));
    assert!(e.contains("needs qe r, g and b"), "{e}");
    let e = bad(
        json!({"pixel_um": 2.0, "pixels": [4, 4], "qe": {"r": [[0.5, 0.5]], "g": [[0.5, 0.5]], "b": [[0.5, 0.5]]}}),
    );
    assert!(e.contains("are for a color sensor"), "{e}");
    let e = bad(json!({"pixel_um": 2.0, "pixels": [4, 4], "qe": 0.5,
        "filter": {"polarizer": {"layout": [0, 45, 90, 135], "extinction": {"r": [[0.5, 9]], "g": [[0.5, 9]], "b": [[0.5, 9]]}}}}));
    assert!(e.contains("extinction r, g and b are for a color"), "{e}");
    // フィルタの無いセンサは色も向きも無い組 1 つ
    let mono: Sensor =
        serde_json::from_value(json!({"pixel_um": 2.0, "pixels": [4, 4], "qe": 0.5})).unwrap();
    assert_eq!(mono.cells().len(), 1);
    assert_eq!(mono.cells()[0].name(), "");
}

/// X-Trans: 6×6 に緑 20・赤 8・青 8。どの行・列にも 3 色があり、半端な画素の数も数え上げと合う
#[test]
fn xtrans_sensor_cells() {
    let s: Sensor = serde_json::from_value(json!({
        "pixel_um": 3.9, "pixels": [20, 15],
        "qe": {"r": [[0.4, 0.1], [0.7, 0.4]], "g": [[0.4, 0.2], [0.7, 0.5]], "b": [[0.4, 0.3], [0.7, 0.6]]},
        "filter": {"xtrans": true}
    }))
    .unwrap();
    s.check().unwrap();
    let f = s.filter.as_ref().unwrap();
    let cells = s.cells();
    let of = |n: &str| cells.iter().find(|c| c.name() == n).unwrap();
    assert_eq!(cells.len(), 3);
    for (n, k) in [("g", 20), ("r", 8), ("b", 8)] {
        assert_eq!((of(n).at.len(), of(n).period), (k, 6), "{n}");
        let count = (0..15)
            .flat_map(|r| (0..20).map(move |c| (r, c)))
            .filter(|&(r, c)| f.at(r, c).0.unwrap().name() == n)
            .count();
        assert_eq!(of(n).count(s.pixels), count as u64, "{n}");
        for i in 0..6 {
            assert!((0..6).any(|j| f.at(i, j).0.unwrap().name() == n));
            assert!((0..6).any(|j| f.at(j, i).0.unwrap().name() == n));
        }
    }
    // 偏光していない光の QE は画素の数の平均
    let want = (8.0 * 0.15 + 20.0 * 0.25 + 8.0 * 0.35) / 36.0;
    assert!((s.qe_at(0.45).unwrap() - want).abs() < 1e-15);
    // 色を選ぶとその色だけのセンサ
    let g = s
        .channel_sensor(lensbench_project::light::Channel::G)
        .unwrap();
    assert_eq!(g.filter, None);
    assert!((g.qe_at(0.45).unwrap() - 0.25).abs() < 1e-15);
    // ベイヤー・偏光子とは一緒に書けない
    let e = serde_json::from_value::<Sensor>(json!({
        "pixel_um": 2.0, "pixels": [4, 4], "filter": {"xtrans": true, "bayer": "RGGB"}
    }))
    .unwrap()
    .check()
    .unwrap_err();
    assert!(e.contains("xtrans is without"), "{e}");
}

/// 出方の強さ（立体角・面積あたり）を開口で積分したものが、開口に入る割合（独立の式）に比例する
#[test]
fn intensity_integrates_to_the_fraction() {
    let l = 0.6;
    let fiber = Emission::Fiber(Fiber {
        na: Some(0.3),
        mfd_um: None,
    });
    let gauss = Emission::Collimated(Collimated {
        diameter_mm: 3.0,
        profile: BeamProfile::Gaussian,
    });
    let n = 20000;
    let sum = |f: &dyn Fn(f64) -> f64, end: f64| -> f64 {
        let h = end / f64::from(n);
        (0..n).map(|i| f((f64::from(i) + 0.5) * h) * h).sum()
    };
    for e in [
        fiber,
        Emission::Point(PointLaw::Isotropic),
        Emission::Point(PointLaw::Lambertian),
    ] {
        // ∫ I(θ) sin θ dθ
        let part = |s: f64| sum(&|t| e.intensity(t.sin(), l) * t.sin(), s.asin());
        let of = |s: f64| e.fraction(ApertureSize::Cone { sin: s }, l).unwrap();
        let (a, b) = (part(0.2) / part(0.8), of(0.2) / of(0.8));
        assert!((a / b - 1.0).abs() < 1e-6, "{e:?} {a} {b}");
    }
    let part = |d: f64| sum(&|r| gauss.intensity(r, l) * r, d / 2.0);
    let of = |d: f64| {
        let a = ApertureSize::Pupil { diameter_mm: d };
        gauss.fraction(a, l).unwrap()
    };
    let (a, b) = (part(1.0) / part(4.0), of(1.0) / of(4.0));
    assert!((a / b - 1.0).abs() < 1e-6, "{a} {b}");
}
