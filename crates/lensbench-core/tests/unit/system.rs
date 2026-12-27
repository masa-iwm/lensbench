//! `lensbench_core::system` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::system::types::*;

use lensbench_core::system::*;

/// 理想レンズ f 50（絞り）の後ろに、近軸像面から外した像面を置いた系。視野は近軸像高 (0, 5)
fn defocused(obj: &str, aperture: &str, image_t: f64) -> System {
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\n{aperture}\nFTYP 2 0 1 1 0 0 0\n\
         XFLN 0\nYFLN 5\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ {obj}\n\
         SURF 1\n  STOP\n  TYPE PARAXIAL\n  PARM 1 50\n  PARM 2 1\n  DISZ {image_t}\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    let raw = lensbench_formats::zmx::parse_text(&t).unwrap();
    lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

#[test]
fn paraxial_image_height_is_taken_at_the_paraxial_image_plane() {
    // 無限遠の物体: 像面がどこでも、近軸像面での高さ 5 は tanθ = 5/50
    for t in [50.0, 40.0, 60.0] {
        let s = defocused("INFINITY", "ENPD 10", t);
        match s.object_spec(0.0, 1.0).unwrap() {
            ObjSpec::Dir(d) => assert!(((d[1] / d[2]).abs() - 0.1).abs() < 1e-14, "{t}: {d:?}"),
            o => panic!("{o:?}"),
        }
    }
    // 有限の物体（距離 100、倍率 −1）: 物体高 5
    for t in [100.0, 80.0, 120.0] {
        let s = defocused("100", "OBNA 0.05 0", t);
        match s.object_spec(0.0, 1.0).unwrap() {
            ObjSpec::Point(p) => assert!((p[1].abs() - 5.0).abs() < 1e-12, "{t}: {p:?}"),
            o => panic!("{o:?}"),
        }
    }
}

/// 空気でない媒質の中の理想レンズは、.zmx から直に読んだ系でも追跡の入口で断る（近軸の式が空気の中のものなので、黙って
/// 違う光線を返さない）
#[test]
fn a_paraxial_lens_in_glass_is_refused_when_tracing() {
    let text = |glass: &str| {
        format!(
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
             XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
             SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
             SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n{glass}\
             SURF 2\n  TYPE PARAXIAL\n  PARM 1 50\n  DISZ 5\n{glass}\
             SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 45\n\
             SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        )
    };
    let load = |t: &str| {
        let raw = lensbench_formats::zmx::parse_text(t).unwrap();
        lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap()
    };
    let trace = |s: &System| {
        s.try_trace(FieldSel::Index(0), &[0.0], &[1.0], None, None, false)
            .map(|_| ())
    };
    trace(&load(&text(""))).unwrap();
    load(&text(""))
        .ray_segments(0, (0.0, 0.0), (0.0, 0.0))
        .unwrap();
    let s = load(&text("  GLAS ___BLANK 1 0 1.5 60 0 0 0 0 0 0\n"));
    let e = trace(&s).unwrap_err().to_string();
    assert!(e.contains("paraxial lens in a medium"), "{e}");
    // 分散（光線の区間の光路長）の入口も同じ
    let e = s.ray_segments(0, (0.0, 0.0), (0.0, 0.0)).unwrap_err();
    assert!(e.to_string().contains("paraxial lens in a medium"), "{e}");
}
