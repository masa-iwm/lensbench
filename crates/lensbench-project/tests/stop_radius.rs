//! 実光線エイミングの絞りの半径: 絞りより前の偏心・物体面のずれ・座標系の回転で、主光線のずれが半径に混ざらない。

use lensbench_analysis::analysis;
use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_project::sysfile;
use serde_json::{json, Value};

fn system(aiming: &str, aperture: Value, fields: Value, um: f64, surfaces: Value) -> System {
    let v = json!({
        "format": "lensbench-system",
        "format_version": sysfile::FORMAT_VERSION,
        "system": {
            "name": "t", "aiming": aiming, "aperture": aperture, "fields": fields,
            "surfaces": surfaces, "wavelengths": [{"um": um}],
        },
    });
    sysfile::from_str(&v.to_string()).unwrap().0
}

fn cb(decenter: [f64; 2], tilt: [f64; 3], t: f64, order: i32) -> Value {
    json!({"coordinate_break": {"decenter": decenter, "tilt": tilt, "order": order}, "t": t})
}

/// 絞りの上の光束の半幅 (x, y)（視野 1 の縁の光線）
fn half_width(s: &System) -> [f64; 2] {
    let (px, py) = ([1.0, -1.0, 0.0, 0.0], [0.0, 0.0, 1.0, -1.0]);
    let t = s
        .try_trace(FieldSel::Index(0), &px, &py, None, Some(s.stop()), false)
        .unwrap();
    assert!(t.rays.iter().all(|r| r.status.surf().is_none()));
    let p: Vec<_> = t.rays.iter().map(|r| r.xyz).collect();
    [
        ((p[0][0] - p[1][0]) / 2.0).abs(),
        ((p[2][1] - p[3][1]) / 2.0).abs(),
    ]
}

/// US7151592 の表 5 の 6 枚ミラー（EUV、物体側 NA 0.04、物体高 125〜135 mm）。shift なら、物体面の後の座標ブレークで物体の
/// 中心を物体高 130 mm へ移し、物体高を −5〜5 mm にする（光路は同じ）
fn ring_field(aiming: &str, shift: bool) -> System {
    let m = |t: f64, r: f64, k: f64, a: [f64; 5]| json!({"t": t, "radius": r, "action": "reflect", "conic": k, "asph": a});
    let mut sf = vec![json!({"object": true, "t": 493.9384})];
    if shift {
        sf.push(cb([0.0, -130.0], [0.0; 3], 0.0, 0));
    }
    sf.extend([
        m(
            -413.0257,
            3144.654088050315,
            -27.686599,
            [0.0, 0.0, 1.32694e-15, 2.00546e-20, -8.49471e-25],
        ),
        m(
            324.2006,
            1053.429967975729,
            -3.998204,
            [0.0, 0.0, 4.03849e-15, -6.15047e-20, 2.73303e-25],
        ),
        json!({"t": 423.6214, "stop": true}),
        m(
            -498.5484,
            788.9421863165867,
            0.424198,
            [0.0, 0.0, 1.58766e-15, -8.27965e-20, 2.80328e-24],
        ),
        m(
            889.9014,
            807.4283407347598,
            0.023155,
            [0.0, 0.0, 2.46048e-17, -1.08266e-22, 3.75259e-28],
        ),
        m(
            -281.5288,
            303.12950905144714,
            2.902916,
            [0.0, 0.0, 1.55628e-12, -6.71619e-17, -5.30379e-21],
        ),
        m(
            341.44939565608115,
            360.2785673883047,
            0.072942,
            [0.0, 0.0, 2.96285e-16, 3.99125e-21, 4.55007e-26],
        ),
        json!({"image": true}),
    ]);
    let y0 = if shift { 0.0 } else { 130.0 };
    system(
        aiming,
        json!({"type": "na", "value": 0.04}),
        json!({"type": "object_height", "points": [[0, y0 - 5.0], [0, y0], [0, y0 + 5.0]]}),
        0.013,
        json!(sf),
    )
}

/// 同じ光路なら、物体の中心をどこに取っても、近軸・実光線のどちらのエイミングでも波面が合う
/// （直す前は、実光線で物体をずらした系だけ 1342〜1441 波）
#[test]
fn a_shifted_object_keeps_the_wavefront() {
    let rms = |s: &System| -> Vec<f64> {
        (0..3)
            .map(|i| {
                analysis::wavefront(s, FieldSel::Index(i), None, 32, false)
                    .unwrap()
                    .rms
            })
            .collect()
    };
    let base = ring_field("real", false);
    let (r0, w0) = (rms(&base), half_width(&base));
    assert!((r0[1] - 0.0234).abs() < 1e-3, "{r0:?}");
    for (aiming, shift) in [("real", true), ("paraxial", false), ("paraxial", true)] {
        let s = ring_field(aiming, shift);
        let (r, w) = (rms(&s), half_width(&s));
        for (a, b) in r.iter().zip(&r0) {
            assert!((a / b - 1.0).abs() < 0.01, "{aiming} {shift}: {r:?} {r0:?}");
        }
        for (a, b) in w.iter().zip(&w0) {
            assert!((a / b - 1.0).abs() < 5e-3, "{aiming} {shift}: {w:?} {w0:?}");
        }
    }
}

/// 正レンズ → 絞り → 正レンズ。前のレンズだけを y に dy、x まわりに tx 傾ける
fn front_moved(dy: f64, tx: f64) -> System {
    system(
        "real",
        json!({"type": "epd", "value": 10}),
        json!({"type": "angle", "points": [[0, 0]]}),
        0.5876,
        json!([
            {"object": true, "t": {"$f": "inf"}},
            cb([0.0, dy], [tx, 0.0, 0.0], 0.0, 0),
            {"radius": 60, "t": 4, "medium": 1.5168, "semi": 15},
            {"radius": -60, "t": 0, "semi": 15},
            cb([0.0; 2], [0.0; 3], -4.0, 0),
            cb([0.0, -dy], [-tx, 0.0, 0.0], 24.0, 1),
            {"stop": true, "t": 10},
            {"radius": 50, "t": 4, "medium": 1.5168, "semi": 15},
            {"t": 22, "semi": 15},
            {"image": true},
        ]),
    )
}

/// 絞りより前のレンズの偏心・傾きで、絞りの半幅は 2 次でしか変わらない（直す前は 0.1 mm で 1.2 %、2 mm で 24 %）
#[test]
fn a_decentered_front_lens_keeps_the_stop() {
    let r0 = half_width(&front_moved(0.0, 0.0));
    assert!((r0[0] - r0[1]).abs() < 1e-12, "{r0:?}");
    let change = |dy: f64, tx: f64| half_width(&front_moved(dy, tx)).map(|v| v / r0[0] - 1.0);
    for (dy, tx, lim) in [
        (0.1, 0.0, 3e-5),
        (-0.1, 0.0, 3e-5),
        (2.0, 0.0, 1e-2),
        (0.0, 0.5, 5e-5),
        (0.0, 5.0, 4e-3),
    ] {
        let d = change(dy, tx);
        assert!(d.iter().all(|v| v.abs() < lim), "{dy} {tx}: {d:?}");
    }
    // 偏心を 2 倍にすると、変わる量は 4 倍（1 次の分が無い）
    for a in 0..2 {
        let q = change(1.0, 0.0)[a] / change(0.5, 0.0)[a];
        assert!((q - 4.0).abs() < 0.1, "{a}: {q}");
    }
}

/// 絞りの座標系を光軸のまわりに回しても半幅は同じ（直す前は 45° で 0.71 倍、90° で 0）
#[test]
fn a_rolled_stop_keeps_the_size() {
    let s = |roll: f64| {
        system(
            "real",
            json!({"type": "epd", "value": 10}),
            json!({"type": "angle", "points": [[0, 0]]}),
            0.5876,
            json!([
                {"object": true, "t": {"$f": "inf"}},
                cb([0.0; 2], [0.0, 0.0, roll], 0.0, 0),
                {"radius": 60, "t": 4, "medium": 1.5168, "semi": 15},
                {"radius": -60, "t": 20, "semi": 15},
                {"stop": true, "t": 40},
                {"image": true},
            ]),
        )
    };
    let r0 = half_width(&s(0.0));
    for roll in [45.0, 90.0, 180.0, -90.0] {
        let r = half_width(&s(roll));
        for a in 0..2 {
            assert!((r[a] - r0[a]).abs() < 1e-9, "{roll}: {r:?} {r0:?}");
        }
    }
}

/// 偏心のある系で絞りの座標系を ±135° 前後に回しても、半径の x・y の符号はそろう（片方だけ変わると、瞳が鏡映になる）
#[test]
fn a_rolled_stop_does_not_mirror_the_pupil() {
    for (dx, dy, tx, ty) in [
        (0.4, 0.7, 1.0, 0.6),
        (0.7, -0.4, 0.6, -1.0),
        (0.0, 0.5, 0.0, 0.0),
        (0.5, 0.0, 0.0, 0.0),
    ] {
        for a in [45.0, 135.0] {
            for roll in [a - 0.1, a, a + 0.1, -a - 0.1, -a, -a + 0.1] {
                let s = system(
                    "real",
                    json!({"type": "epd", "value": 10}),
                    json!({"type": "angle", "points": [[0, 0]]}),
                    0.5876,
                    json!([
                        {"object": true, "t": {"$f": "inf"}},
                        cb([dx, dy], [tx, ty, 0.0], 0.0, 0),
                        {"radius": 60, "t": 4, "medium": 1.5168, "semi": 15},
                        {"radius": -60, "t": 20, "semi": 15},
                        cb([0.0; 2], [0.0, 0.0, roll], 0.0, 0),
                        {"stop": true, "t": 40},
                        {"image": true},
                    ]),
                );
                let (rx, ry) = s.stop_radius();
                assert!(rx * ry > 0.0, "{dx} {dy} {roll}: {rx} {ry}");
                assert!((rx / ry - 1.0).abs() < 0.01, "{dx} {dy} {roll}: {rx} {ry}");
            }
        }
    }
}

/// 焦点の点光源を軸外放物面で平行光にする系: 絞りの半幅は、軸の回りの放物面でなく、使う所の焦点距離 × NA
#[test]
fn an_off_axis_parabola_uses_its_own_focal_length() {
    let phi = 60.0f64;
    let h = 100.0 * (phi.to_radians() / 2.0).tan();
    let s = system(
        "real",
        json!({"type": "na", "value": 0.1}),
        json!({"type": "object_height", "points": [[0, 0]]}),
        0.5876,
        json!([
            {"object": true, "t": 0},
            cb([0.0; 2], [phi, 0.0, 0.0], 50.0, 0),
            {"radius": -100, "conic": -1, "action": "reflect", "t": 0},
            cb([0.0, h], [0.0; 3], -80.0, 0),
            {"stop": true, "t": -50},
            {"image": true},
        ]),
    );
    let f = 100.0 / (1.0 + phi.to_radians().cos());
    let r = half_width(&s);
    for v in r {
        assert!((v / (0.1 * f) - 1.0).abs() < 5e-3, "{r:?} {f}");
    }
}
