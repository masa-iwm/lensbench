//! カメラの中の補正の後の性能（camera-correction）: 補正なしは今の MTF のまま、理想の補正で歪曲とチャンネルの間の色のずれが
//! 消えること、補正の後の MTF が、引き伸ばす前の周波数の OTF を主光線をそろえて足した値になること

use super::color::{nums, run, system};
use lensbench_analysis::analysis::{mtf_amp, MtfAxes};
use lensbench_core::coating::C64;
use lensbench_core::{FieldSel, System, Waves};
use serde_json::{json, Value};

/// 青・緑・赤のチャンネルに 1 つずつの波長の系
fn three() -> System {
    let mut s = system("A0");
    s.edit(|p| {
        p.wavelengths = vec![0.46, 0.55, 0.64];
        p.weights = vec![1.0, 2.0, 1.0];
        p.primary = 1;
        Ok(())
    })
    .unwrap();
    s
}

fn at(v: &Value, i: usize) -> f64 {
    v[i].as_f64().unwrap()
}

#[test]
fn no_correction_leaves_the_mtf_of_the_field() {
    let s = three();
    let p = json!({ "amount": 0.0, "points": 4, "freqs": [20.0] });
    let v = run(&s, "camera-correction", p);
    let f = run(&s, "mtf-field", json!({ "points": 4, "freqs": [20.0] }));
    for i in 0..4 {
        let row = &f["field_mtf"][i];
        for dir in ["tangential", "sagittal"] {
            let m = &v["mtf"][0][dir];
            let want = row[dir].as_f64().unwrap();
            assert!((at(&m["before"], i) - want).abs() < 1e-9, "{i} {dir}");
            assert!((at(&m["after"], i) - want).abs() < 1e-9, "{i} {dir}");
        }
        assert!((at(&v["stretch_radial"], i) - 1.0).abs() < 1e-12);
        assert_eq!(v["height"]["before"][i], v["height"]["after"][i]);
        assert!((at(&v["gain"], i) - 1.0).abs() < 1e-12);
    }
}

#[test]
fn the_ideal_correction_undoes_distortion_and_lateral_color() {
    let s = three();
    let v = run(&s, "camera-correction", json!({ "points": 5 }));
    let before = nums(&v["distortion"]["before"]);
    let fc = run(&s, "field-curvature", json!({ "points": 5, "wave": 2 }));
    let max = fc["max_distortion"].as_f64().unwrap();
    assert!(
        (before[4] - max).abs() < 1e-6 || before[4].abs() <= max.abs() + 1e-9,
        "{before:?} {max}"
    );
    assert!(before[4].abs() > 0.01, "{before:?}");
    for d in nums(&v["distortion"]["after"]) {
        assert!(d.abs() < 1e-9, "{d}");
    }
    for c in v["lateral_color"].as_array().unwrap() {
        let wave = c["wave"].as_u64().unwrap();
        let (a, b) = (nums(&c["lateral"]["before"]), nums(&c["lateral"]["after"]));
        assert!(b.iter().all(|x| x.abs() < 1e-9), "{b:?}");
        assert_eq!(a[4].abs() > 1e-5, wave != 2, "{a:?}");
    }
    // 光: 補正の後は一様、光のゆらぎの雑音は 1 / √E 倍
    let e = nums(&v["illumination"]["before"]);
    for i in 0..5 {
        assert!((at(&v["illumination"]["after"], i) - 1.0).abs() < 1e-12);
        assert!((at(&v["noise"], i) - 1.0 / e[i].sqrt()).abs() < 1e-12);
        assert!((at(&v["gain"], i) - 1.0 / e[i]).abs() < 1e-12);
    }
}

/// 倍率色収差だけを直した子午の MTF は、波長ごとの OTF（引き伸ばす前の周波数）の原点を波長ごとの主光線に移して足した大きさ
#[test]
fn the_mtf_after_the_correction_lines_the_colors_up() {
    let s = three();
    let nu = 25.0;
    let p = json!({ "distortion": false, "points": 2, "freqs": [nu] });
    let v = run(&s, "camera-correction", p);
    let field = FieldSel::Norm(0.0, 1.0);
    let height = |h: f64, w: usize| {
        let f = FieldSel::Norm(0.0, h);
        let t = s
            .try_trace(f, &[0.0], &[0.0], Some(w), None, false)
            .unwrap();
        t.rays[0].xyz[1]
    };
    let (mut sum, mut total) = (C64::new(0.0, 0.0), 0.0);
    for w in 0..3 {
        // 主波長の高さの傾き / この波長の高さの傾き
        let d = 1e-3;
        let j =
            (height(1.0 + d, 1) - height(1.0 - d, 1)) / (height(1.0 + d, w) - height(1.0 - d, w));
        let m = mtf_amp(
            &s,
            field,
            Waves::One(w),
            None,
            &[j * nu],
            Default::default(),
            None,
            None,
            MtfAxes::Field,
        )
        .unwrap();
        let off = height(1.0, w) - height(1.0, 1);
        let turn = std::f64::consts::TAU * j * nu * off;
        sum += m.otf.unwrap().tan[0] * C64::cis(turn) * s.weights[w];
        total += s.weights[w];
    }
    let want = (sum / total).norm();
    let m = &v["mtf"][0]["tangential"];
    let (before, after) = (at(&m["before"], 1), at(&m["after"], 1));
    assert!((after - want).abs() < 2e-4, "{after} {want}");
    assert!((after - before).abs() > 1e-3, "{after} {before}");
}

#[test]
fn a_polynomial_stretches_each_channel() {
    let s = three();
    let p = json!({ "green": [0.1, -0.02], "red": [0.05], "points": 3, "freqs": [10.0] });
    let v = run(&s, "camera-correction", p);
    let (a, b) = (nums(&v["height"]["before"]), nums(&v["height"]["after"]));
    assert!((b[2] / a[2] - 1.08).abs() < 1e-12, "{a:?} {b:?}");
    assert!((at(&v["stretch_around"], 2) - 1.08).abs() < 1e-12);
    // d/dr r (1 + 0.1 ρ² − 0.02 ρ⁴) = 1 + 0.3 − 0.1
    assert!((at(&v["stretch_radial"], 2) - 1.2).abs() < 1e-12);
    let red = &v["lateral_color"][2]["lateral"];
    assert!((at(&red["after"], 2) - at(&red["before"], 2) + 0.03 * a[2]).abs() < 0.01 * a[2]);
    let list = lensbench_analysis::registry::Analyses::builtin();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    for p in [
        json!({ "green": [-1.0] }),
        json!({ "amount": 1.5 }),
        json!({ "split": [0.6, 0.5] }),
        json!({ "split": [0.6] }),
        json!({ "freqs": [-1.0] }),
    ] {
        assert!(
            list.get("camera-correction")
                .unwrap()
                .run_json(&cx, &p)
                .is_err(),
            "{p}"
        );
    }
}

/// 白い点 1 つの RGB の画像: 補正の前はチャンネルの重心が倍率色収差だけずれ、補正の後は 3 つとも歪曲の無い高さに来る。
/// 一様な画像は、周辺光量を直すと一様になる
#[test]
fn the_simulated_image_is_corrected() {
    use lensbench_analysis::correction::ImageFix;
    use lensbench_analysis::imagesim::{image_sim, Aberrations, ImageSimOpts, SimImage};
    use lensbench_core::projection::Projection;
    use lensbench_core::seidel::{distortion_points, distortion_ref};
    let s = three();
    let n = 129;
    let top = s.field_norm_values().1;
    let fix = ImageFix {
        distortion: true,
        lateral: true,
        vignetting: true,
        amount: 1.0,
        projection: None,
    };
    let o = ImageSimOpts {
        field_height: 2.0 * top,
        psf_grid: (3, 9),
        map_grid: 33,
        correct: Some(fix),
        ..Default::default()
    };
    let mut dot = vec![0.0; n * n];
    // 上から 8 画素目の点（視野の高さ 56.5 / 64.5）
    dot[8 * n + 64] = 1.0;
    let src = |v: Vec<f64>| SimImage {
        width: n,
        height: n,
        channels: vec![v.clone(), v.clone(), v],
    };
    let r = image_sim(&s, &src(dot), &o).unwrap();
    let fixed = r.corrected.unwrap();
    // 重心の高さ（像面の y）。画像の外側の端の行は使わない
    let y = |c: &[f64]| {
        let (mut sum, mut m) = (0.0, 0.0);
        for (k, v) in c.iter().enumerate() {
            sum += v;
            m += v * (0.5 * n as f64 - 0.5 - (k / n) as f64) * r.pixel;
        }
        m / sum
    };
    let before: Vec<f64> = r.image.channels.iter().map(|c| y(c)).collect();
    let after: Vec<f64> = fixed.channels.iter().map(|c| y(c)).collect();
    let h = 56.0 / 64.5;
    let d = distortion_ref(&s, &Projection::Tan, s.primary, None).unwrap();
    let (real, ideal) = distortion_points(&s, s.primary, (0.0, h), &d).unwrap();
    assert!(
        (before[1] - real[1]).abs() < 0.2 * r.pixel,
        "{before:?} {real:?}"
    );
    assert!(
        (after[1] - ideal[1]).abs() < 0.2 * r.pixel,
        "{after:?} {ideal:?}"
    );
    let spread = |v: &[f64]| (v[0] - v[2]).abs();
    assert!(
        spread(&after) < 0.35 * spread(&before),
        "{before:?} {after:?}"
    );
    // 一様な画像
    let o = ImageSimOpts {
        aberrations: Aberrations::None,
        ..o
    };
    let r = image_sim(&s, &src(vec![1.0; n * n]), &o).unwrap();
    let (a, b) = (&r.image.channels[1], &r.corrected.unwrap().channels[1]);
    let edge = 12 * n + 64;
    assert!(a[edge] < 0.99, "{}", a[edge]);
    for k in [edge, 64 * n + 64, 64 * n + 20, 30 * n + 90] {
        assert!((b[k] - 1.0).abs() < 2e-3, "{k}: {}", b[k]);
    }
}

/// 視野が実像高の系の画像には歪曲が写らないので、歪曲を直すと指定しても画像は動かさず、注意を出す
#[test]
fn an_image_without_distortion_is_not_distorted_by_the_correction() {
    use lensbench_analysis::correction::ImageFix;
    use lensbench_analysis::imagesim::{image_sim, Aberrations, ImageSimOpts, SimImage};
    let mut s = three();
    s.edit(|p| {
        p.field_type = lensbench_core::system::FieldType::RealH;
        Ok(())
    })
    .unwrap();
    let n = 65;
    let o = ImageSimOpts {
        field_height: 2.0 * s.field_norm_values().1,
        aberrations: Aberrations::None,
        relative_illumination: false,
        correct: Some(ImageFix {
            distortion: true,
            lateral: false,
            vignetting: true,
            amount: 1.0,
            projection: None,
        }),
        ..Default::default()
    };
    let line = |k: usize| if k / n % 8 == 4 { 1.0 } else { 0.0 };
    let src = SimImage {
        width: n,
        height: n,
        channels: vec![(0..n * n).map(line).collect()],
    };
    let r = image_sim(&s, &src, &o).unwrap();
    let fixed = r.corrected.unwrap();
    for (a, b) in r.image.channels[0].iter().zip(&fixed.channels[0]) {
        assert!((a - b).abs() < 1e-9, "{a} {b}");
    }
    let said = |w: &String| w.contains("the distortion is not corrected in it");
    assert!(r.warnings.iter().any(said), "{:?}", r.warnings);
    // 相対照度を入れていない像は、周辺光量も直さず、注意を出す
    let said = |w: &String| w.contains("no light falloff to correct in it");
    assert!(r.warnings.iter().any(said), "{:?}", r.warnings);
}

/// PSF をかけない画像はどのチャンネルも同じ位置にあるので、倍率色収差を直すと指定しても色ずれは付かず、注意を出す
#[test]
fn an_image_without_lateral_color_gets_none_from_the_correction() {
    use lensbench_analysis::correction::ImageFix;
    use lensbench_analysis::imagesim::{image_sim, Aberrations, ImageSimOpts, SimImage};
    let s = three();
    let n = 65;
    let o = ImageSimOpts {
        field_height: 2.0 * s.field_norm_values().1,
        aberrations: Aberrations::None,
        correct: Some(ImageFix {
            distortion: true,
            lateral: true,
            vignetting: false,
            amount: 1.0,
            projection: None,
        }),
        ..Default::default()
    };
    let line: Vec<f64> = (0..n * n)
        .map(|k| if k / n % 8 == 4 { 1.0 } else { 0.0 })
        .collect();
    let src = SimImage {
        width: n,
        height: n,
        channels: vec![line; 3],
    };
    let r = image_sim(&s, &src, &o).unwrap();
    let c = r.corrected.unwrap().channels;
    for i in 0..n * n {
        assert!((c[0][i] - c[1][i]).abs() < 1e-9 && (c[2][i] - c[1][i]).abs() < 1e-9);
    }
    let said = |w: &String| w.contains("the lateral color is not corrected in it");
    assert!(r.warnings.iter().any(said), "{:?}", r.warnings);
}

/// ケラレ係数は、視野の掃引の mtf-field と同じく使わない（A6 は定義した視野の点に係数がある）
#[test]
fn vignetting_factors_are_not_used_as_in_the_field_mtf() {
    let s = system("A6");
    let p = json!({ "amount": 0.0, "points": 3, "freqs": [15.0] });
    let v = run(&s, "camera-correction", p);
    let f = run(&s, "mtf-field", json!({ "points": 3, "freqs": [15.0] }));
    for i in 0..3 {
        for dir in ["tangential", "sagittal"] {
            let want = f["field_mtf"][i][dir].as_f64().unwrap();
            let got = at(&v["mtf"][0][dir]["after"], i);
            assert!((got - want).abs() < 1e-9, "{i} {dir}: {got} {want}");
        }
    }
    let w = v["warnings"].to_string();
    assert!(w.contains("vignetting factors are not used"), "{w}");
}

/// 射影方式の表の終わりが最大の視野のときも、端の引き伸ばしが内側の差分で出る（表は f θ と同じ直線なので、f θ と同じ値）
#[test]
fn the_correction_reaches_the_end_of_the_projection() {
    use lensbench_core::projection::Projection;
    let s = three();
    let top = s.fields.iter().map(|f| f.x.hypot(f.y)).fold(0.0, f64::max);
    let table: Projection = serde_json::from_value(json!({
        "table": { "theta_deg": [0.0, top / 2.0, top], "ratio": [0.0, top.to_radians() / 2.0, top.to_radians()] }
    }))
    .unwrap();
    let with = |p: Projection| {
        let mut s = s.clone();
        s.edit(|r| {
            r.projection = p;
            Ok(())
        })
        .unwrap();
        run(
            &s,
            "camera-correction",
            json!({ "points": 3, "freqs": [20.0] }),
        )
    };
    let (a, b) = (with(table), with(Projection::Theta));
    for key in ["stretch_radial", "stretch_around"] {
        for (x, y) in nums(&a[key]).iter().zip(nums(&b[key])) {
            assert!((x - y).abs() < 1e-6, "{key} {x} {y}");
        }
    }
    for (x, y) in nums(&a["mtf"][0]["tangential"]["after"])
        .iter()
        .zip(nums(&b["mtf"][0]["tangential"]["after"]))
    {
        assert!((x - y).abs() < 1e-6, "{x} {y}");
    }
}

/// 最大歪曲は符号つき。像面が近軸の焦点に無い系は、歪曲の基準の倍率と焦点距離の両方を出す
#[test]
fn the_maximum_distortion_has_a_sign_and_says_its_scale() {
    let mut s = three();
    let v = run(&s, "field-curvature", json!({ "points": 9 }));
    let w = &v["waves"][s.primary]["distortion"];
    let far = nums(w)
        .into_iter()
        .max_by(|a, b| a.abs().total_cmp(&b.abs()));
    assert_eq!(v["max_distortion"].as_f64(), far);
    assert!(v["max_distortion"].as_f64().unwrap() < 0.0, "{v}");
    assert!(v["scale"].is_null(), "{}", v["scale"]);
    let last = s.image() - 1;
    s.edit(|p| {
        p.surfaces[last].t += 5.0;
        Ok(())
    })
    .unwrap();
    for a in ["field-curvature", "grid-distortion"] {
        let v = run(&s, a, json!({}));
        let (used, f) = (at2(&v, "used"), at2(&v, "focal_length"));
        assert!((f - s.paraxial().efl).abs() < 1e-9, "{a}: {f}");
        assert!(used > 1.05 * f, "{a}: {used} {f}");
    }

    // f θ でも同じ倍率を使う（理想の像高 = 倍率 × θ）。図の注に、別の射影方式の式は書かない
    let th = json!({ "projection": "theta", "grid": 3 });
    let v = run(&s, "grid-distortion", th);
    let p = (v["points"].as_array().unwrap().iter())
        .find(|p| p["hx"].as_f64() == Some(0.0) && p["hy"].as_f64() > Some(0.0))
        .unwrap();
    let max = s.fields.iter().map(|f| f.x.hypot(f.y)).fold(0.0, f64::max);
    let want = at2(&v, "used") * p["hy"].as_f64().unwrap() * max.to_radians();
    let got = nums(&p["ideal"])[1].abs();
    assert!((got - want).abs() < 1e-9 * want, "{got} {want}");
    let all = lensbench_analysis::registry::Analyses::builtin();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    for name in ["field-curvature", "grid-distortion"] {
        let a = all.get(name).unwrap();
        let v = a.run_json(&cx, &json!({ "projection": "theta" })).unwrap();
        let t = lensbench_analysis::Typed::json(name, v);
        let f = a.figure(&t, &Default::default()).unwrap();
        let say = |n: &lensbench_analysis::figure::Text| n.localize(&|k| k.into());
        let notes: Vec<String> = f.notes.iter().map(say).collect();
        let note = notes.iter().find(|n| n.contains("with a scale of"));
        let note = note.unwrap_or_else(|| panic!("{name}: {notes:?}"));
        assert!(!note.contains("tan"), "{name}: {note}");
    }
}

fn at2(v: &Value, k: &str) -> f64 {
    v["scale"][k].as_f64().unwrap()
}
