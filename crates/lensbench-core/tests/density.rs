//! 半径で変わる光学濃度（アポダイズ ND）: 偏光追跡の強度が面の交点の半径の 10^(−OD) になり、幾何の追跡は変わらない

use lensbench_core::coating::{Coatings, C64};
use lensbench_core::density::RadialOd;
use lensbench_core::system::PolIn;
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx;

// 空気中の平面（面 1 = 絞り、半径 5 mm の光束）の後に f 50 の理想レンズ
const ZMX: &str =
    "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 2 1 0 0 0\n\
XFLN 0 0\nYFLN 0 5\nFWGN 1 1\nWAVM 1 0.55 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
SURF 2\n  TYPE PARAXIAL\n  PARM 1 50\n  PARM 2 1\n  DISZ 50\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";

fn sys(t: Option<RadialOd>) -> System {
    let raw = zmx::parse_text(ZMX).unwrap();
    let mut s = zmx::build(&raw, &zmx::LoadOptions::default(), &[], None).unwrap();
    s.edit_raw(|p| {
        p.surfaces[1].density = t;
        Ok(())
    })
    .unwrap();
    s
}

fn table() -> RadialOd {
    // 中心 OD 1、半径 5 mm で OD 0（アポダイズ ND の形）
    RadialOd(vec![[0.0, 1.0], [2.0, 0.6], [5.0, 0.0]])
}

#[test]
fn polarized_intensity_follows_the_radius() {
    let (a, b) = (sys(None), sys(Some(table())));
    let c = Coatings::default();
    let x = [C64::new(1.0, 0.0), C64::new(0.0, 0.0)];
    let px = [0.0, 0.2, -0.4, 0.0, 0.6, 1.0];
    let py = [0.0, 0.0, 0.3, -0.8, 0.8, 0.0];
    for f in 0..a.fields.len() {
        let ta = a
            .try_trace_pol(FieldSel::Index(f), &px, &py, None, PolIn::new(&[x], &c))
            .unwrap();
        let tb = b
            .try_trace_pol(FieldSel::Index(f), &px, &py, None, PolIn::new(&[x], &c))
            .unwrap();
        // 幾何（着地点・光路長）は同じ
        let ga = a
            .try_trace(FieldSel::Index(f), &px, &py, None, None, true)
            .unwrap();
        let gb = b
            .try_trace(FieldSel::Index(f), &px, &py, None, None, true)
            .unwrap();
        for i in 0..px.len() {
            assert_eq!(ga.rays[i].xyz, gb.rays[i].xyz);
            assert_eq!(ga.rays[i].opl, gb.rays[i].opl);
            // 面 1 は入射瞳の面なので、交点は瞳の座標 × 5 mm
            let want = table().transmittance(5.0 * px[i], 5.0 * py[i]);
            let ia: f64 = ta.e[i][0].iter().map(|v| v.norm_sqr()).sum();
            let ib: f64 = tb.e[i][0].iter().map(|v| v.norm_sqr()).sum();
            assert!(
                (ib / ia - want).abs() < 1e-12,
                "field {f} ray {i}: {} {want}",
                ib / ia
            );
        }
    }
}

#[test]
fn bad_tables_are_rejected() {
    let raw = zmx::parse_text(ZMX).unwrap();
    let mut s = zmx::build(&raw, &zmx::LoadOptions::default(), &[], None).unwrap();
    let e = s
        .edit_raw(|p| {
            p.surfaces[1].density = Some(RadialOd(vec![[1.0, 0.5], [0.5, 0.2]]));
            Ok(())
        })
        .unwrap_err()
        .to_string();
    assert!(e.contains("radii must increase"), "{e}");
}

#[test]
fn interpolates_and_clamps() {
    let t = RadialOd(vec![[1.0, 2.0], [3.0, 0.0]]);
    t.check().unwrap();
    assert_eq!(t.od(0.0), 2.0);
    assert_eq!(t.od(1.0), 2.0);
    assert_eq!(t.od(2.0), 1.0);
    assert_eq!(t.od(3.0), 0.0);
    assert_eq!(t.od(9.0), 0.0);
    assert!((t.transmittance(0.0, 2.0) - 0.1).abs() < 1e-15);
    assert!((t.amplitude(2.0, 0.0).powi(2) - 0.1).abs() < 1e-15);
}

#[test]
fn rejects_bad_tables() {
    assert!(RadialOd(vec![]).check().is_err());
    assert!(RadialOd(vec![[1.0, 0.0], [1.0, 1.0]]).check().is_err());
    assert!(RadialOd(vec![[-1.0, 0.0]]).check().is_err());
    assert!(RadialOd(vec![[0.0, -0.1]]).check().is_err());
    assert!(RadialOd(vec![[0.0, f64::NAN]]).check().is_err());
}

#[test]
fn a_coordinate_break_has_no_density() {
    let raw = zmx::parse_text(ZMX).unwrap();
    let mut s = zmx::build(&raw, &zmx::LoadOptions::default(), &[], None).unwrap();
    let e = s
        .edit_raw(|p| {
            p.surfaces[1].set_type(lensbench_core::surface::SurfType::CoordBrk);
            p.surfaces[1].density = Some(RadialOd(vec![[0.0, 1.0]]));
            Ok(())
        })
        .unwrap_err()
        .to_string();
    assert!(e.contains("coordinate break has no optical density"), "{e}");
}
