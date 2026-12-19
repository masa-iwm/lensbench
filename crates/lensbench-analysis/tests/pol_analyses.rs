//! 偏光の解析（pol-pupil-map・transmission・transmission-fan・pol-phase）: 空気中の平行平板の解析解（垂直入射の
//! Fresnel の透過率）

use lensbench_analysis::defs::{
    PolPhaseOut, PolPupilMapOut, PolRayTraceOut, TransFanOut, TransmissionOut,
};
use lensbench_analysis::{Analyses, Cx};
use lensbench_core::System;
use lensbench_formats::zmx;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

/// 面 1・2 が平行平板（n = 1.5、膜なし、内部透過率 1）、軸上の平行光
fn plate() -> System {
    let t = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 1 1 0 0 0\n\
         YFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n  GLAS ___BLANK 1 0 1.5 0 0 0 0 0 0\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 20\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = zmx::parse_text(t).unwrap();
    zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

fn run<T: DeserializeOwned>(s: &System, cmd: &str, p: Value) -> T {
    let v = Analyses::builtin()
        .get(cmd)
        .unwrap()
        .run_json(&Cx::new(s), &p)
        .unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
    serde_json::from_value(v).unwrap()
}

fn err(s: &System, cmd: &str, p: Value) -> String {
    Analyses::builtin()
        .get(cmd)
        .unwrap()
        .run_json(&Cx::new(s), &p)
        .err()
        .unwrap_or_else(|| panic!("{cmd} {p}: no error"))
        .to_string()
}

/// 1 つの境界の垂直入射の透過率と、平板の透過率
const T1: f64 = 0.96;
const T2: f64 = T1 * T1;

#[test]
fn plate_transmission_is_fresnel() {
    let s = plate();
    for p in [
        json!({}),
        json!({ "unpolarized": false, "jx": 1.0, "jy": 0.0 }),
        json!({ "unpolarized": false, "jx": 2.0, "jy": 2.0, "phase_y": 90.0 }),
    ] {
        let o: TransmissionOut = run(&s, "transmission", p.clone());
        let f = &o.fields[0];
        assert!(
            (f.waves[0] - T2).abs() < 1e-12 && (f.total - T2).abs() < 1e-12,
            "{p}: {f:?}"
        );
        let rel = &f.chief_relative[0];
        assert!(
            (rel[0] - T1).abs() < 1e-12
                && (rel[1] - T1).abs() < 1e-12
                && (rel[2] - 1.0).abs() < 1e-12,
            "{rel:?}"
        );
        assert!((f.chief_total[0][2] - T2).abs() < 1e-12);
    }
    let o: TransFanOut = run(&s, "transmission-fan", json!({ "points": 4 }));
    assert_eq!(o.p.len(), 9);
    for v in o.fans[0].tangential.iter().chain(&o.fans[0].sagittal) {
        assert!((v - T2).abs() < 1e-12, "{v}");
    }
}

#[test]
fn plate_keeps_the_polarization() {
    let s = plate();
    // y の直線偏光: 楕円は y 向きの線、強度は平板の透過率
    let m: PolPupilMapOut = run(&s, "pol-pupil-map", json!({ "sampling": 5 }));
    assert_eq!(m.px.len(), 13, "points inside the pupil of a 5 × 5 grid");
    assert!((m.transmission - T2).abs() < 1e-12);
    for i in 0..m.px.len() {
        assert!(m.ex[i] < 1e-12 && (m.ey[i] - T2.sqrt()).abs() < 1e-12);
        assert!((m.intensity[i] - T2).abs() < 1e-12 && (m.orientation[i] - 90.0).abs() < 1e-9);
        assert!(m.minor[i] < 1e-12);
    }
    // 円偏光: 長軸と短軸が等しく、Ex と Ey の位相の差は −90°
    let m: PolPupilMapOut = run(
        &s,
        "pol-pupil-map",
        json!({ "sampling": 3, "jx": 1.0, "jy": 1.0, "phase_y": 90.0 }),
    );
    for i in 0..m.px.len() {
        assert!(
            (m.major[i] - m.minor[i]).abs() < 1e-12 && (m.phase[i] + 90.0).abs() < 1e-9,
            "{i}"
        );
    }
    // 位相収差は無い
    let o: PolPhaseOut = run(
        &s,
        "pol-phase",
        json!({ "points": 10, "jx": 1.0, "jy": 1.0 }),
    );
    assert_eq!(o.p.len(), 21);
    for v in [
        &o.sagittal_x,
        &o.sagittal_y,
        &o.tangential_x,
        &o.tangential_y,
    ] {
        assert!(v.iter().all(|x| x.abs() < 1e-12), "{v:?}");
    }
}

#[test]
fn plate_ray_trace_is_fresnel() {
    let s = plate();
    let o: PolRayTraceOut = run(
        &s,
        "pol-ray-trace",
        json!({ "py": 0.5, "jx": 1.0, "jy": 0.0 }),
    );
    assert_eq!(
        o.surfaces.iter().map(|r| r.surface).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert!((o.total - T2).abs() < 1e-12, "{}", o.total);
    let r = &o.surfaces[0];
    // 垂直入射: r = (1 − n) / (1 + n)、t = √T（パワー規格化）、S × P = 向き
    for i in 0..2 {
        assert!(
            (r.ray_r[i][0] + 0.2).abs() < 1e-12 && (r.t[i] - T1).abs() < 1e-12,
            "{r:?}"
        );
        assert!((r.ray_t[i][0] - T1.sqrt()).abs() < 1e-12);
    }
    assert!((r.cos_in - 1.0).abs() < 1e-12 && r.normal[2] < 0.0);
    assert!((r.e_after[0][0].hypot(r.e_after[0][1]) - T1.sqrt()).abs() < 1e-12);
    assert!(r.minor < 1e-12 && r.angle.abs() < 1e-9, "x linear: {r:?}");
    let o2 = &o.surfaces[1];
    assert!((o2.tau - 5.0).abs() < 1e-12 && (o2.i_after - T2).abs() < 1e-12);
    // 像面は境界でない
    assert!(o.surfaces[2].coating.is_none() && o.surfaces[2].t == [1.0, 1.0]);
}

#[test]
fn settings_that_dont_fit_are_errors() {
    let s = plate();
    assert!(err(&s, "pol-pupil-map", json!({ "sampling": 4 })).contains("odd"));
    assert!(err(&s, "pol-pupil-map", json!({ "jx": 0.0, "jy": 0.0 })).contains("must not be zero"));
    assert!(err(&s, "pol-pupil-map", json!({ "field": 2 })).contains("no field 2"));
    assert!(err(&s, "pol-pupil-map", json!({ "surface": 0 })).contains("after the object"));
    assert!(err(&s, "transmission", json!({ "sampling": 1 })).contains("2 to 1024"));
    assert!(err(&s, "transmission-fan", json!({ "points": 0 })).contains("1 to 10000"));
    assert!(err(&s, "pol-phase", json!({ "points": 10001 })).contains("1 to 10000"));
    assert!(err(&s, "pol-ray-trace", json!({ "wave": 9 })).contains("9"));
}

/// 半径で変わる光学濃度: 偏光の光線追跡（カーネルを通らない）も交点の半径の 10^(−OD) を掛け、transmission と合う
#[test]
fn density_in_ray_trace_and_transmission() {
    let mut s = plate();
    s.edit_raw(|p| {
        p.surfaces[1].density = Some(lensbench_core::density::RadialOd(vec![
            [0.0, 1.0],
            [2.0, 0.0],
        ]));
        Ok(())
    })
    .unwrap();
    // py 0.5 は半径 1 mm（OD 0.5）
    let d = 10f64.powf(-0.5);
    let o: PolRayTraceOut = run(
        &s,
        "pol-ray-trace",
        json!({ "py": 0.5, "jx": 1.0, "jy": 0.0 }),
    );
    assert!((o.total - T2 * d).abs() < 1e-12, "{}", o.total);
    let r = &o.surfaces[0];
    for i in 0..2 {
        assert!((r.t[i] - T1 * d).abs() < 1e-12, "{r:?}");
        assert!((r.ray_t[i][0] - (T1 * d).sqrt()).abs() < 1e-12);
    }
    assert!((r.i_after - T1 * d).abs() < 1e-12, "{}", r.i_after);
    // 中心の光線は OD 1
    let o: PolRayTraceOut = run(
        &s,
        "pol-ray-trace",
        json!({ "py": 0.0, "jx": 1.0, "jy": 0.0 }),
    );
    assert!((o.total - T2 * 0.1).abs() < 1e-12, "{}", o.total);
}
