//! ボケの図（bokeh）: 円の形と明るさの測り方、物体の距離で置いたボケの広がりがその距離のスポットと合うこと

use super::color::{nums, run, system};
use lensbench_analysis::analysis;
use lensbench_analysis::bokeh::{disc, rms_radius};
use lensbench_analysis::color::sunflower;
use lensbench_core::system::{Field, FieldType};
use lensbench_core::{FieldSel, Waves};
use serde_json::json;

fn points(n: usize, keep: impl Fn(f64, f64) -> bool, w: impl Fn(f64) -> f64) -> Vec<[f64; 3]> {
    let (x, y) = sunflower(n);
    (x.iter().zip(&y))
        .filter(|(x, y)| keep(**x, **y))
        .map(|(x, y)| [3.0 + 2.0 * x, 2.0 * y - 1.0, w(x.hypot(*y))])
        .collect()
}

/// 一様な円は縁 / 中心も差し渡しの比も 1、RMS 半径は半径 / √2。縁を明るくした円は、足した光の分だけ比が上がる。
/// 2 つの円の重なり（口径食のレモン形）は、差し渡しの比が形のとおりで、明るさの比は 1 のまま
#[test]
fn the_shape_and_the_brightness_of_a_disc() {
    let even = points(50_000, |_, _| true, |_| 1.0);
    let d = disc(&even).unwrap();
    assert!((d.edge - 1.0).abs() < 0.02, "{d:?}");
    assert!((d.roundness - 1.0).abs() < 0.005, "{d:?}");
    assert!((rms_radius(&even) - 2.0 / 2f64.sqrt()).abs() < 1e-3);
    let rim = points(50_000, |_, _| true, |r| if r > 0.75 { 1.6 } else { 1.0 });
    let d = disc(&rim).unwrap();
    assert!((d.edge - 1.6).abs() < 0.03, "{d:?}");
    // 中心の間が 0.8 の 2 つの単位円の重なり: 幅 2 − 0.8、高さ 2 √(1 − 0.4²)
    let lemon = points(50_000, |x, y| (x - 0.8).hypot(y) < 1.0, |_| 1.0);
    let d = disc(&lemon).unwrap();
    let want = 1.2 / (2.0 * (1.0 - 0.16f64).sqrt());
    assert!((d.roundness - want).abs() < 0.01, "{d:?} {want}");
    assert!((d.edge - 1.0).abs() < 0.04, "{d:?}");
    assert!(disc(&[[1.0, 1.0, 1.0]; 4]).is_none());
}

/// 軸上の点を有限・無限遠に置いたボケの RMS 半径は、物体の距離を書き換えた系のスポットの RMS 半径と同じ。
/// 並びは手前から奥で、光は全部画像に入る
#[test]
fn a_point_at_a_distance_matches_the_spot_of_that_distance() {
    let mut s = system("A0");
    s.edit(|p| {
        p.surfaces[0].t = 2000.0;
        p.field_type = FieldType::ObjH;
        p.fields = vec![Field::xy(0.0, 0.0), Field::xy(0.0, 200.0)];
        Ok(())
    })
    .unwrap();
    let p = json!({ "distance": [8000.0, 1000.0], "infinity": true, "waves": [2] });
    let v = run(&s, "bokeh", p);
    let want = [Some(1000.0), Some(8000.0), None];
    assert_eq!(v["places"].as_array().unwrap().len(), 3);
    for (i, d) in want.iter().enumerate() {
        assert_eq!(v["places"][i]["distance"].as_f64(), *d);
        let mut t = s.clone();
        t.edit_raw(|p| {
            p.surfaces[0].t = d.unwrap_or(f64::INFINITY);
            p.field_type = FieldType::Angle;
            p.fields = vec![Field::xy(0.0, 0.0)];
            Ok(())
        })
        .unwrap();
        let spot = analysis::spot(&t, FieldSel::Index(0), Waves::One(1), 20).unwrap();
        for row in 0..2 {
            let x = &v["rows"][row]["discs"][i];
            assert_eq!(x["place"], i);
            assert!((x["inside"].as_f64().unwrap() - 1.0).abs() < 1e-9, "{x}");
        }
        let got = v["rows"][0]["discs"][i]["rms"].as_f64().unwrap();
        assert!(
            (got / spot.rms_centroid - 1.0).abs() < 0.01,
            "{d:?}: {got} {}",
            spot.rms_centroid
        );
    }
    // ピントの合う 2000 mm の手前と奥で、近いほど・遠いほど大きい。画像のいちばん明るい所は 1
    let img = &v["rows"][1]["discs"][0]["image"];
    let top = (0..3).map(|c| nums(&img[c]).into_iter().fold(0.0, f64::max));
    assert!((top.fold(0.0, f64::max) - 1.0).abs() < 1e-12);
}

/// 何も渡さなければ像面のずらしを自動で選び、手前から奥に並べる。距離とずらしの両方は受けない
#[test]
fn the_places_are_chosen_when_nothing_is_given() {
    let s = system("A0");
    let v = run(&s, "bokeh", json!({}));
    let z: Vec<f64> = (v["places"].as_array().unwrap().iter())
        .map(|p| p["shift"].as_f64().unwrap())
        .collect();
    assert!(z.len() == 4 && z[0] < z[1] && z[1] < 0.0, "{z:?}");
    assert!(z[3] == -z[0] && z[2] == -z[1], "{z:?}");
    let a = lensbench_analysis::registry::Analyses::builtin();
    let cx = lensbench_analysis::registry::Cx::new(&s);
    for p in [
        json!({ "distance": [100.0], "shift": [0.1] }),
        json!({ "distance": [-3.0] }),
        json!({ "distance": [] }),
        json!({ "shift": [] }),
    ] {
        assert!(a.get("bokeh").unwrap().run_json(&cx, &p).is_err(), "{p}");
    }
}
