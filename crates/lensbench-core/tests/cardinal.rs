//! 基点（report::cardinal）を厚肉レンズ・像空間がガラス・鏡の式と比べる

use lensbench_core::report::{cardinal, cardinal_span};
use lensbench_core::system::System;
use lensbench_formats::zmx;

const HEAD: &str =
    "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 8\nFTYP 0 0 1 1 0 0 0\n\
YFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";

fn sys(body: &str) -> System {
    let raw = zmx::parse_text(&format!("{HEAD}{body}")).unwrap();
    zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

fn close(a: f64, b: f64, what: &str) {
    assert!(
        (a - b).abs() < 1e-10 * (1.0 + b.abs()),
        "{what}: {a} != {b}"
    );
}

/// 空気中の厚肉レンズ（R1・R2・厚さ d・屈折率 n）の式
#[test]
fn thick_lens() {
    let (r1, r2, d, n, t_img): (f64, f64, f64, f64, f64) = (40.0, -60.0, 6.0, 1.6, 30.0);
    let s = sys(&format!(
        "SURF 1\n  STOP\n  TYPE STANDARD\n  CURV {}\n  DISZ {d}\n  GLAS ___BLANK 1 0 {n} 0 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV {}\n  DISZ {t_img}\nSURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        1.0 / r1,
        1.0 / r2
    ));
    let c = cardinal(&s, 0);
    let phi = (n - 1.0) * (1.0 / r1 - 1.0 / r2) + (n - 1.0).powi(2) * d / (n * r1 * r2);
    let f = 1.0 / phi;
    close(c.efl, f, "efl");
    close(c.efl, s.paraxial().efl, "EFFL と同じ");
    close(c.f_image, f, "f′");
    close(c.f_object, -f, "f");
    // 主点: 後側は最後の頂点から −f(n−1)d/(nR1)、前側は最初の頂点から −f(n−1)d/(nR2)
    let p2 = -f * (n - 1.0) * d / (n * r1);
    let p1 = -f * (n - 1.0) * d / (n * r2);
    close(c.bfl, f + p2, "BFL");
    close(c.ffl, p1 - f, "FFL");
    close(c.principal_image, p2 - t_img, "P′（像面から）");
    close(c.principal_object, p1, "P（面 1 から）");
    close(c.focal_image, f + p2 - t_img, "F′");
    close(c.focal_object, p1 - f, "F");
    // 空気中は節点 = 主点、反主点は焦点について主点の反対側（主点から 2f）
    close(c.nodal_image, c.principal_image, "N′");
    close(c.nodal_object, c.principal_object, "N");
    close(c.anti_principal_image, p2 + 2.0 * f - t_img, "反主点′");
    close(c.anti_principal_object, p1 - 2.0 * f, "反主点");
    // 面の範囲: 1〜2 は像空間の点を面 2 から測る。2 だけはガラスから空気への 1 面（物体空間の屈折率 n）
    let c12 = cardinal_span(&s, 1, 2, 0);
    close(c12.focal_image, f + p2, "F′（面 2 から）");
    close(c12.principal_object, p1, "P（面 1 から）");
    let c2 = cardinal_span(&s, 2, 2, 0);
    let f2 = 1.0 / ((1.0 - n) / r2);
    close(c2.efl, f2, "面 2 の efl");
    close(c2.n_object, n, "面 2 の前の屈折率");
    close(c2.f_object, -n * f2, "面 2 の f");
    close(c2.principal_image, 0.0, "面 2 の P′ は頂点");
    close(c2.nodal_object, r2, "面 2 の N は曲率中心");
}

/// 像空間がガラス（単一の屈折面 R、n → n′）: f′ = n′R/(n′−n)、f = −nR/(n′−n)、主点は頂点、節点は曲率中心
#[test]
fn single_surface_into_glass() {
    let (r, n1, t_img) = (25.0, 1.5, 80.0);
    let s = sys(&format!(
        "SURF 1\n  STOP\n  TYPE STANDARD\n  CURV {}\n  DISZ {t_img}\n  GLAS ___BLANK 1 0 {n1} 0 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        1.0 / r
    ));
    let c = cardinal(&s, 0);
    close(c.n_image, n1, "n′");
    close(c.f_image, n1 * r / (n1 - 1.0), "f′");
    close(c.f_object, -r / (n1 - 1.0), "f");
    close(c.efl, r / (n1 - 1.0), "efl（空気換算）");
    close(c.principal_object, 0.0, "P");
    close(c.principal_image, -t_img, "P′");
    close(c.nodal_object, r, "N = 曲率中心");
    close(c.nodal_image, r - t_img, "N′ = 曲率中心");
    close(c.focal_image, n1 * r / (n1 - 1.0) - t_img, "F′");
}

/// 凹面鏡（R = −100、像面は鏡の後 −50）: 焦点距離 50、像空間の屈折率は −1 で f′ = −50、位置は局所 z（OpticStudio と同じ）
#[test]
fn concave_mirror() {
    let s = sys(
        "SURF 1\n  STOP\n  TYPE STANDARD\n  CURV -0.01\n  DISZ -50\n  GLAS MIRROR 0 0 1.5 40 0 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
    );
    let c = cardinal(&s, 0);
    close(c.efl, 50.0, "efl");
    close(c.n_image, -1.0, "n′");
    close(c.f_image, -50.0, "f′");
    close(c.bfl, -50.0, "BFL");
    close(c.focal_image, 0.0, "F′ は像面");
    close(c.principal_image, 50.0, "P′ は鏡");
    // 節点は主点から (n′ − n)/φ = −100: 曲率中心
    close(c.nodal_object, -100.0, "N は曲率中心");
}

/// 無焦点（ケプラー型、f 50 と 25 の薄肉近軸レンズを 75 離す）
#[test]
fn afocal() {
    let s = sys("SURF 1\n  STOP\n  TYPE PARAXIAL\n  PARM 1 50\n  DISZ 75\n\
SURF 2\n  TYPE PARAXIAL\n  PARM 1 25\n  DISZ 10\nSURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n");
    let c = cardinal(&s, 0);
    assert!(c.efl.is_infinite() && c.focal_image.is_infinite());
}

/// OpticStudio の Cardinal Points（tests/refs/*/cardinal.json、表は 6 桁）と主波長で比べる。主波長以外の値は
/// 測るときに主波長を替えて求めたもので、ソルブがその波長で解き直されているので使わない
#[test]
fn opticstudio() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let mut n = 0;
    for e in std::fs::read_dir(root.join("refs")).unwrap() {
        let d = e.unwrap().path();
        let Ok(t) = std::fs::read_to_string(d.join("cardinal.json")) else {
            continue;
        };
        let j: serde_json::Value = serde_json::from_str(&t).unwrap();
        let opt = zmx::LoadOptions {
            catalog_dirs: vec![root.join("glass")],
            ..Default::default()
        };
        let s = zmx::load_with(&d.join("system.zmx"), &opt).unwrap();
        let r = &j["waves"][s.primary];
        let c = cardinal(&s, s.primary);
        let pair = |k: &str| [r[k][0].as_f64().unwrap(), r[k][1].as_f64().unwrap()];
        for (k, a, b) in [
            ("focal_length", c.f_object, c.f_image),
            ("focal", c.focal_object, c.focal_image),
            ("principal", c.principal_object, c.principal_image),
            (
                "anti_principal",
                c.anti_principal_object,
                c.anti_principal_image,
            ),
            ("nodal", c.nodal_object, c.nodal_image),
            ("anti_nodal", c.anti_nodal_object, c.anti_nodal_image),
        ] {
            let [ra, rb] = pair(k);
            for (x, v) in [(a, ra), (b, rb)] {
                assert!(
                    (x - v).abs() <= 1e-6 * v.abs().max(1.0),
                    "{}: {k} {x} != {v}",
                    d.display()
                );
            }
        }
        n += 1;
    }
    assert!(n >= 28, "{n}");
}

/// Binary 2 の位相の近軸の屈折力は鏡の前後・反射でも実光線と同じ向き。位相 a ρ² の平面（正規化半径 1、1 次）は
/// 焦点距離 f = −π / (λ a)。鏡の後ろの透過・反射の位相板とも、実光線は同じ f の近軸レンズ・凹面鏡と同じに曲がる
/// （透過は PARAXIAL、反射は曲率 ∓1/(2f) の鏡。実光線が 1e-9 まで同じなのは作ったときに確かめた）ので、EFL も同じ f になる
#[test]
fn binary2_phase_after_a_mirror() {
    let (f, lam) = (100.0, 0.5876e-3);
    let a = -std::f64::consts::PI / (lam * f);
    let plate = |glas: &str, t: f64| {
        format!(
            "  TYPE BINARY_2\n  CURV 0.0\n  PARM 0 1\n  XDAT 1 1\n  XDAT 2 1\n  XDAT 3 {a}\n  DISZ {t}\n{glas}"
        )
    };
    let mirror = "SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ -20\n  GLAS MIRROR 0 0 1.5 40 0 0 0 0 0 0\n";
    let img = |k: usize| format!("SURF {k}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n");
    let m = "  GLAS MIRROR 0 0 1.5 40 0 0 0 0 0 0\n";
    let cases = [
        (
            "透過",
            format!("SURF 1\n  STOP\n{}{}", plate("", 50.0), img(2)),
        ),
        (
            "鏡の後の透過",
            format!("{mirror}SURF 2\n{}{}", plate("", -50.0), img(3)),
        ),
        (
            "反射",
            format!("SURF 1\n  STOP\n{}{}", plate(m, -50.0), img(2)),
        ),
        (
            "鏡の後の反射",
            format!("{mirror}SURF 2\n{}{}", plate(m, 50.0), img(3)),
        ),
    ];
    for (what, body) in cases {
        close(cardinal(&sys(&body), 0).efl, f, what);
    }
    // 同じ曲がりの比べる相手: 鏡の後の PARAXIAL、凹面鏡（R = −2f）、鏡の後の鏡（R = +2f）
    let refs = [
        format!(
            "{mirror}SURF 2\n  TYPE PARAXIAL\n  PARM 1 {f}\n  DISZ -50\n{}",
            img(3)
        ),
        format!(
            "SURF 1\n  STOP\n  TYPE STANDARD\n  CURV {}\n  DISZ -50\n{m}{}",
            -0.5 / f,
            img(2)
        ),
        format!(
            "{mirror}SURF 2\n  TYPE STANDARD\n  CURV {}\n  DISZ 50\n{m}{}",
            0.5 / f,
            img(3)
        ),
    ];
    for body in refs {
        close(cardinal(&sys(&body), 0).efl, f, "比べる相手");
    }
}

/// 物体空間が媒質（n）で無限遠の物体: 近軸像高は、近軸像面へ追跡した主光線の高さ（n·efl·tan θ）。空気のときの式 efl·tan θ ではない
#[test]
fn paraxial_image_height_with_the_object_in_a_medium() {
    let (n0, n1, r) = (1.4, 1.605, 30.0);
    let mut s = sys(&format!(
        "  GLAS ___BLANK 1 0 {n0} 0 0 0 0 0 0\nSURF 1\n  STOP\n  TYPE STANDARD\n  CURV {}\n  DISZ 8\n  GLAS ___BLANK 1 0 {n1} 0 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV {}\n  DISZ 50\nSURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        1.0 / r,
        -1.0 / r
    ));
    s.edit(|rx| {
        rx.fields[0].y = 3.0;
        Ok(())
    })
    .unwrap();
    let t = 3f64.to_radians().tan();
    let p = s.paraxial();
    let d = lensbench_core::report::system_data(&s);
    close(
        d.pimh,
        (p.chief_parimage_per_unit * t).abs(),
        "追跡した主光線",
    );
    close(
        d.pimh,
        (cardinal(&s, 0).f_object * t).abs(),
        "物体空間の焦点距離",
    );
    close(d.pimh, n0 * p.efl.abs() * t, "n·efl");
}
