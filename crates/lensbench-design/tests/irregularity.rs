//! 面の不規則性の公差（`3.irr`）: どの種類の面でも、もう誤差のある面でも、式のとおりの矢高が足されるか。往復の同じ面・状態の
//! 並び・代理モデル・誤りの文。OpticStudio との照合は tolerance_os

use std::collections::HashMap;
use std::path::PathBuf;
use std::slice::from_ref;
use std::sync::Arc;

use lensbench_core::figure::FigureError;
use lensbench_core::freeform::ZernSag;
use lensbench_core::param::Kind;
use lensbench_core::pickup::Pickup;
use lensbench_core::surface::{Aperture, SurfType};
use lensbench_core::System;
use lensbench_design::montecarlo::{perturbed, run, McSpec};
use lensbench_design::tolerance::{out_opts, result_json, spec_from_json};
use lensbench_project::{expand, Env, ExpandOpts, Project};
use serde_json::{json, Value};

fn load(v: &str) -> System {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let env = Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let p = Project::from_json(v).unwrap();
    expand(&p, &env, &ExpandOpts::default()).unwrap().system
}

/// 絞り 1・玉 2-3・鏡 4・戻りの空気の中の玉 5-6 の系（鏡の後は光が逆向き）
fn sys() -> System {
    load(
        &json!({ "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 10},
            "fields": {"type": "angle", "points": [[0, 0], [0, 2]]},
            "blocks": [{"type": "stop"}, {"type": "air", "t": 5},
              {"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 60, "t": 4, "medium": "N-BK7", "semi": 8}, {"radius": -90, "semi": 8}]}},
              {"type": "air", "t": 30},
              {"type": "mirror", "id": "M1", "surface": {"radius": -300, "semi": 9}},
              {"type": "air", "t": 9},
              {"type": "lens", "id": "L2", "source": {"surfaces": [
                {"radius": 70, "t": 3, "medium": "N-BK7", "semi": 8}, {"radius": 0, "semi": 8}]}},
              {"type": "air", "t": 25}] })
        .to_string(),
    )
}

fn spec(configs: &[System], tols: Value) -> lensbench_core::Result<McSpec> {
    let v = json!({"preset": "none", "tols": tols, "trials": 0, "comp_mode": "none"});
    spec_from_json(&v, configs.to_vec(), &HashMap::new())
}

/// 面 j の、公差で足された矢高（面の座標の z が正。曲率などと同じ）
fn added(before: &System, after: &System, j: usize, x: f64, y: f64) -> f64 {
    let z = |s: &System| s.surfaces[j].shape().sag(x, y).0;
    z(after) - z(before)
}

const POINTS: [(f64, f64); 5] = [(0.0, 0.0), (0.0, 8.0), (8.0, 0.0), (3.0, -5.0), (-6.1, 2.2)];

/// 名前・面・系の直し方
type Case = (&'static str, usize, Box<dyn Fn(&mut System)>);

/// 省いた形: 値 v [µm] が (v/2)(ρ⁴ + ρ_y²)、角度はその形を回す。面の種類・もうある誤差によらない
#[test]
fn any_surface_gets_the_same_irregularity() {
    let base = sys();
    let measured = ZernSag::new(true, 7.0, vec![0.0, 0.0, 0.0, 0.0, 2e-4, 3e-4], true);
    let kinds: Vec<Case> = vec![
        ("standard", 2, Box::new(|_| {})),
        ("after a mirror", 5, Box::new(|_| {})),
        ("mirror", 4, Box::new(|_| {})),
        (
            "even asphere",
            3,
            Box::new(|s| set_type(s, 3, SurfType::EvenAsph)),
        ),
        (
            "zernike",
            3,
            Box::new(|s| set_type(s, 3, SurfType::ZernikeStd)),
        ),
        (
            "biconic xy",
            5,
            Box::new(|s| set_type(s, 5, SurfType::BiconicXy)),
        ),
        (
            "toroidal",
            3,
            Box::new(|s| set_type(s, 3, SurfType::Toroidal)),
        ),
        (
            "measured",
            2,
            Box::new(move |s| {
                let z = measured.clone();
                s.edit(|rx| {
                    let d = json!({"zernike": z, "scale": 1.7, "angle": 20.0});
                    let e = FigureError::new(serde_json::from_value(d).unwrap())?;
                    rx.surfaces[2].figure_error = Some(Arc::new(e));
                    Ok(())
                })
                .unwrap();
            }),
        ),
    ];
    for (name, j, edit) in kinds {
        let mut s = base.clone();
        edit(&mut s);
        let m = spec(
            from_ref(&s),
            json!([{"param": format!("{j}.irr"), "pm": 0.4}]),
        )
        .unwrap();
        // 公差を付けただけでは形が変わらない
        for (x, y) in POINTS {
            assert_eq!(added(&s, &m.problem.configs[0], j, x, y), 0.0, "{name}");
        }
        let r = s.surfaces[j].semi;
        for (v, deg) in [(0.4, 0.0), (-0.3, 0.0), (0.4, 90.0), (0.2, 33.0)] {
            let q = &perturbed(&m, &[v, deg]).unwrap()[0];
            let (sn, cs) = f64::to_radians(deg).sin_cos();
            for (x, y) in POINTS {
                let (rx, ry) = (x / r, y / r);
                let along = ry * cs - rx * sn;
                let want = v * 0.5e-3 * ((rx * rx + ry * ry).powi(2) + along * along);
                let got = added(&s, q, j, x, y);
                assert!(
                    (got - want).abs() < 1e-13,
                    "{name} {v} {deg} ({x}, {y}): {got} {want}"
                );
            }
            // 近軸の量と面の種類は設計のまま
            assert_eq!(q.surfaces[j].typ(), s.surfaces[j].typ(), "{name}");
            assert_eq!(q.paraxial().efl, s.paraxial().efl, "{name}");
            // .zmx に書いて読み直しても、足した形は残る
            let txt = lensbench_formats::zmx_write::write(q).unwrap();
            let p = std::path::Path::new("t.zmx");
            let back = lensbench_formats::zmx::load_text_with(&txt, p, &Default::default());
            let back = back.unwrap();
            let mut with_error = back.surfaces.iter().filter(|d| d.figure().is_some());
            let d = with_error.next().unwrap();
            assert!(with_error.next().is_none(), "{name}");
            for (x, y) in POINTS {
                let (a, b) = (d.shape().sag(x, y).0, q.surfaces[j].shape().sag(x, y).0);
                assert!(
                    (a - b).abs() < 1e-12,
                    "{name} {v} {deg} ({x}, {y}): {a} {b}"
                );
            }
        }
    }
}

fn set_type(s: &mut System, j: usize, t: SurfType) {
    s.edit(|rx| {
        let semi = rx.surfaces[j].semi;
        rx.surfaces[j].set_type(t);
        rx.surfaces[j].semi = semi;
        if let Some(z) = rx.surfaces[j].zern_mut() {
            let coef = vec![0.0, 0.0, 0.0, 1e-4, 0.0, 2e-4];
            *z = Some(Arc::new(ZernSag::new(false, 9.0, coef, true)));
        }
        Ok(())
    })
    .unwrap();
}

/// Zernike の項で書いた形: standard は値が RMS（試行ではどの向きでも上限）、fringe は項ごとに値/√n
#[test]
fn zernike_terms_have_the_given_size() {
    let s = sys();
    let item = |order: &str, a: usize, b: usize| json!([{"param": "5.irr", "pm": 0.1, "zernike": {"order": order, "from": a, "to": b}}]);
    let m = spec(from_ref(&s), item("standard", 5, 9)).unwrap();
    assert_eq!(m.tols.len(), 6);
    for d in [
        vec![0.1, 0.0, 0.0, 0.0, 0.0, 0.0],
        vec![0.03, 0.5, -0.2, 0.9, 0.0, -0.4],
    ] {
        let q = &perturbed(&m, &d).unwrap()[0];
        // 円の中の RMS（極座標の格子で積分）
        let (n, mut sq) = (400, 0.0);
        for i in 0..n {
            let r = 8.0 * ((i as f64 + 0.5) / n as f64).sqrt();
            for k in 0..32 {
                let (sn, cs) = (k as f64 * std::f64::consts::TAU / 32.0).sin_cos();
                sq += added(&s, q, 5, r * cs, r * sn).powi(2);
            }
        }
        let rms = (sq / (n * 32) as f64).sqrt();
        assert!((rms - 1e-4).abs() < 1e-9, "{d:?}: RMS {rms}");
    }
    let m = spec(from_ref(&s), item("fringe", 4, 9)).unwrap();
    assert_eq!(m.tols.len(), 1);
    let q = &perturbed(&m, &[0.1]).unwrap()[0];
    let mut coef = vec![0.0; 9];
    coef[3..].fill(1e-4 / 6f64.sqrt());
    let want = ZernSag::new(true, 8.0, coef, true);
    for (x, y) in POINTS {
        let (got, want) = (added(&s, q, 5, x, y), want.eval(x, y).0);
        assert!((got - want).abs() < 1e-13, "({x}, {y}): {got} {want}");
    }
}

/// 往復で 2 回通る同じ面: 行きの面に付ければ、戻りにも同じ物の形で入る。自分で並べた 2 つの面も同じ
#[test]
fn the_same_piece_gets_the_same_error() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    // P16 は、キューブの BS を 2 回目は別の口から通る
    for (file, want) in [("P4_double_pass.json", 2), ("P16_twyman_green.json", 4)] {
        let p = std::fs::read_to_string(root.join("examples/projects").join(file)).unwrap();
        let s = load(&p);
        let last = s.image();
        let mut seen = 0;
        for j in 1..last {
            let same = |p: &&Pickup| (p.src, p.what) == (j, Kind::Curv) && p.scale.abs() == 1.0;
            let Some(k) = s.pickups.iter().find(same).map(|p| p.dst) else {
                continue;
            };
            if !s.surfaces[j].takes_figure_error() {
                continue;
            }
            seen += 1;
            let m = spec(
                from_ref(&s),
                json!([{"param": format!("{j}.irr"), "pm": 0.5}]),
            )
            .unwrap();
            let q = &perturbed(&m, &[0.5, 25.0]).unwrap()[0];
            let r = s.surfaces[j].semi;
            for (x, y) in [(0.3 * r, 0.4 * r), (-0.7 * r, 0.1 * r)] {
                let z = |s: &System, j: usize| s.surfaces[j].shape().sag(x, y).0;
                let (a, b) = (z(q, j) - z(&s, j), z(q, k) - z(&s, k));
                assert!(a.abs() > 1e-6 && (a - b).abs() < 1e-14, "{j} {k}: {a} {b}");
            }
            // 戻りの面だけには付けられない
            let e = spec(
                from_ref(&s),
                json!([{"param": format!("{k}.irr"), "pm": 0.5}]),
            )
            .unwrap_err();
            assert!(e.to_string().contains("another pass"), "{e}");
        }
        assert!(seen >= want, "{file}: {seen}");
    }

    let s = sys();
    let m = spec(
        from_ref(&s),
        json!([{"params": ["2.irr", "6.irr"], "pm": 0.5}]),
    )
    .unwrap();
    assert_eq!(m.tols[0].params[0].index(), 2);
    let q = &perturbed(&m, &[0.5, 0.0]).unwrap()[0];
    let z = |s: &System, j: usize| s.surfaces[j].shape().sag(1.0, 4.0).0;
    let (a, b) = (z(q, 2) - z(&s, 2), z(q, 6) - z(&s, 6));
    assert!(a.abs() > 1e-6 && (a - b).abs() < 1e-15, "{a} {b}");

    // 面を共有する並びは 1 つの組になる（3 面とも、2 つの公差の和）
    let m = spec(
        from_ref(&s),
        json!([{"params": ["2.irr", "6.irr"], "pm": 0.5}, {"params": ["2.irr", "3.irr"], "pm": 0.5}]),
    )
    .unwrap();
    let q = &perturbed(&m, &[0.5, 0.0, 0.2, 0.0]).unwrap()[0];
    let d = [2, 3, 6].map(|j| z(q, j) - z(&s, j));
    assert!(d.iter().all(|x| (x - a * 1.4).abs() < 1e-15), "{d:?} {a}");
}

/// 複数の状態: クリア半径が状態で違っても、同じ面は同じ形（いちばん大きい円の項）。軸から外れた開口は、その円の中の項
#[test]
fn states_share_one_shape() {
    let (a, mut b) = (sys(), sys());
    b.edit(|rx| {
        rx.surfaces[2].semi = 6.0;
        rx.surfaces[3].t = 28.0;
        Ok(())
    })
    .unwrap();
    let m = spec(
        &[a.clone(), b.clone()],
        json!([{"param": "2.irr", "pm": 0.5}]),
    )
    .unwrap();
    let q = perturbed(&m, &[0.5, 10.0]).unwrap();
    for (x, y) in POINTS {
        let (za, zb) = (added(&a, &q[0], 2, x, y), added(&b, &q[1], 2, x, y));
        assert!((za - zb).abs() < 1e-15, "({x}, {y}): {za} {zb}");
    }
    assert!((added(&a, &q[0], 2, 0.0, 8.0) - 5e-4).abs() < 2e-5);

    // 状態で鏡の数が違う面には、1 つの誤差を当てられない
    let mut c = sys();
    c.edit(|rx| {
        rx.surfaces[4].ignore = true;
        Ok(())
    })
    .unwrap();
    let e = spec(&[a, c], json!([{"param": "5.irr", "pm": 0.5}])).unwrap_err();
    assert!(e.to_string().contains("number of mirrors"), "{e}");

    let mut s = sys();
    s.edit(|rx| {
        rx.surfaces[4].ap = Aperture::Circular {
            min: 0.0,
            max: 3.0,
            dx: 0.0,
            dy: 5.0,
            hdx: 0.0,
            hdy: 0.0,
        };
        Ok(())
    })
    .unwrap();
    let m = spec(from_ref(&s), json!([{"param": "4.irr", "pm": 0.5}])).unwrap();
    let q = &perturbed(&m, &[0.5, 0.0]).unwrap()[0];
    let at = |x, y| added(&s, q, 4, x, y);
    assert!(at(0.0, 5.0).abs() < 1e-15);
    assert!((at(0.0, 8.0) - 5e-4).abs() < 1e-13, "{}", at(0.0, 8.0));
    assert!((at(3.0, 5.0) - 2.5e-4).abs() < 1e-13);
}

/// 代理モデル（既定の計算）と全部の光線の追跡が同じ。結果の公差の表には、書いたとおりの名前で出る
#[test]
fn surrogate_matches_full_tracing() {
    let s = sys();
    let v = |method: &str| {
        json!({"preset": "none", "trials": 40, "seed": 5, "compensators": ["6.t"], "method": method,
            "tols": [{"param": "2.irr", "pm": 0.3}, {"param": "3.t", "pm": 0.02},
                {"param": "4.irr", "pm": 0.05, "zernike": {"order": "standard", "from": 5, "to": 15}}]})
    };
    let go = |method: &str| {
        let m = spec_from_json(&v(method), vec![s.clone()], &HashMap::new()).unwrap();
        let r = run(&m).unwrap();
        (result_json(&m, &r, &out_opts(&json!({})).unwrap()), r)
    };
    let ((out, a), (_, b)) = (go("surrogate"), go("full"));
    let info = a.surrogate.as_ref().unwrap();
    assert!(!info.fell_back, "{info:?}");
    for (x, y) in a.trials.iter().zip(&b.trials) {
        assert_eq!(x.deltas, y.deltas);
        let merit = |t: &lensbench_design::montecarlo::Trial| t.eval.as_ref().unwrap().merit;
        let (x, y) = (merit(x), merit(y));
        assert!((x - y).abs() < 2e-3 * y, "{x} {y}");
    }
    let t = &out["tolerances"][0];
    assert_eq!((&t["params"], &t["hi"]), (&json!(["2.irr"]), &json!(0.3)));
    assert!(t["scale"].is_null(), "{t}");
}

#[test]
fn wrong_items_are_refused() {
    let mut s = sys();
    set_type(&mut s, 3, SurfType::Paraxial);
    for (tols, words) in [
        (
            json!([{"param": "3.irr", "pm": 0.1}]),
            "can't have an irregularity",
        ),
        (
            json!([{"param": "2.irr", "pm": 0.1, "relative": true}]),
            "isn't relative",
        ),
        (
            json!([{"param": "2.irr", "pm": 0.1, "scale": [2]}]),
            "takes no scale",
        ),
        (
            json!([{"params": ["2.irr", "2.t"], "pm": 0.1}]),
            "can't be mixed",
        ),
        (
            json!([{"param": "2.t", "pm": 0.1, "zernike": {"order": "fringe", "from": 4, "to": 9}}]),
            "zernike is for",
        ),
        (
            json!([{"param": "2.irr", "pm": 0.1, "zernike": {"order": "fringe", "from": 9, "to": 4}}]),
            "Zernike terms 9 to 4",
        ),
        (
            json!([{"params": ["2.irr", "5.irr"], "pm": 0.1}, {"param": "5.irr", "pm": 0.1}]),
            "share a surface",
        ),
    ] {
        let e = spec(from_ref(&s), tols.clone()).unwrap_err().to_string();
        assert!(e.contains(words), "{tols}: {e}");
    }
    // 同じ面に 2 つ（省いた形と Zernike の項）は足し合わさる
    let m = spec(
        from_ref(&s),
        json!([{"param": "2.irr", "pm": 0.1},
            {"param": "2.irr", "pm": 0.1, "zernike": {"order": "fringe", "from": 9, "to": 9}}]),
    )
    .unwrap();
    let q = |d: [f64; 3]| {
        let q = perturbed(&m, &d).unwrap().remove(0);
        added(&s, &q, 2, 1.0, 6.0)
    };
    let (a, b, both) = (q([0.1, 40.0, 0.0]), q([0.0, 0.0, 0.1]), q([0.1, 40.0, 0.1]));
    assert!((a + b - both).abs() < 1e-15 && b != 0.0, "{a} {b} {both}");
}
