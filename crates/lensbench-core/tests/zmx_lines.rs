//! 在庫レンズカタログの .zmx に出てくる行・面タイプ: トロイダル面（XDAT）、楕円の開口（ELAP）、
//! 円錐係数のピックアップ（PKUP）、読み飛ばす行（EDGE）。
use lensbench_core::param::Kind;
use lensbench_core::surface::{Aperture, SurfType};
use lensbench_core::system::{FieldSel, System};
use lensbench_core::trace::{sag, sag_toroidal};
use lensbench_formats::zmx;
use lensbench_formats::zmx_write;

const HEAD: &str =
    "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 3 1 0 0 0\n\
XFLN 0 4 -3\nYFLN 0 2 5\nFWGN 1 1 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";

fn build(txt: &str) -> System {
    let raw = zmx::parse_text(txt).unwrap();
    zmx::build(
        &raw,
        &zmx::LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        &[],
        None,
    )
    .unwrap()
}

/// 面 1（与えた行）・平面・像面の単玉
fn lens(surf1: &str) -> String {
    format!(
        "{HEAD}SURF 1\n  STOP\n{surf1}  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 40\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    )
}

fn toroid(c: f64, k: f64, r_rot: f64, asph: &[f64]) -> String {
    let mut s = format!("  TYPE TOROIDAL\n  CURV {c}\n  CONI {k}\n  PARM 1 {r_rot}\n");
    for (i, a) in asph.iter().enumerate() {
        s += &format!("  PARM {} {a}\n", i + 2);
    }
    s += "  XDAT 1 0.000000000000E+00 0 0 1.000000000000E+00 0.000000000000E+00 0 \"\"\n";
    s += "  XDAT 2 1.000000000000E+02 0 0 1.000000000000E+00 0.000000000000E+00 0 \"\"\n";
    s
}

const PX: [f64; 6] = [0.0, 0.7, -0.5, 0.3, 0.0, -0.8];
const PY: [f64; 6] = [0.0, 0.2, 0.6, -0.9, 0.95, 0.0];

/// 全視野の光線の像面の位置・方向・光路長が同じ
fn same_rays(a: &System, b: &System, px: &[f64], py: &[f64], tol: f64) {
    for fi in 0..a.fields.len() {
        let ta = a
            .try_trace(FieldSel::Index(fi), px, py, None, None, false)
            .unwrap();
        let tb = b
            .try_trace(FieldSel::Index(fi), px, py, None, None, false)
            .unwrap();
        for (i, (ra, rb)) in ta.rays.iter().zip(&tb.rays).enumerate() {
            assert_eq!(
                (ra.status, ra.vig),
                (rb.status, rb.vig),
                "視野 {fi} 光線 {i}"
            );
            assert!(ra.status.is_ok());
            for j in 0..3 {
                assert!(
                    (ra.xyz[j] - rb.xyz[j]).abs() < tol,
                    "視野 {fi} 光線 {i}: {:?} {:?}",
                    ra.xyz,
                    rb.xyz
                );
                assert!((ra.lmn[j] - rb.lmn[j]).abs() < tol, "視野 {fi} 光線 {i}");
            }
            assert!((ra.opl - rb.opl).abs() < tol, "視野 {fi} 光線 {i}");
        }
    }
}

#[test]
fn toroidal_sag_derivatives() {
    let (c, k, asph) = (1.0 / 15.0, -0.5, [0.0, 2e-5, -3e-8]);
    for cx in [0.0, 1.0 / 30.0, -1.0 / 25.0] {
        for (x, y) in [(0.0, 0.0), (1.3, -2.1), (-3.0, 4.0), (4.5, 0.3)] {
            let (z, zx, zy) = sag_toroidal(c, k, &asph, cx, x, y);
            let h = 1e-6;
            let fx = (sag_toroidal(c, k, &asph, cx, x + h, y).0
                - sag_toroidal(c, k, &asph, cx, x - h, y).0)
                / (2.0 * h);
            let fy = (sag_toroidal(c, k, &asph, cx, x, y + h).0
                - sag_toroidal(c, k, &asph, cx, x, y - h).0)
                / (2.0 * h);
            assert!(
                (zx - fx).abs() < 1e-8 && (zy - fy).abs() < 1e-8,
                "{cx} {x} {y}"
            );
            // x = 0 の断面は YZ 面の曲線
            assert_eq!(
                sag_toroidal(c, k, &asph, cx, 0.0, y).0,
                sag(c, k, &asph, y * y).0
            );
            // y を固めた断面は、軸から 1/cx − z(y) の円
            if cx != 0.0 {
                let z0 = sag(c, k, &asph, y * y).0;
                let rr = 1.0 / cx - z0;
                assert!(((1.0 / cx - z).powi(2) + x * x - rr * rr).abs() < 1e-9);
            }
        }
    }
}

/// 回転半径が y の曲率半径と同じトロイダル面は球面
#[test]
fn toroidal_with_equal_radii_is_a_sphere() {
    let a = build(&lens(&toroid(0.05, 0.0, 20.0, &[])));
    assert_eq!(a.surfaces[1].typ(), SurfType::Toroidal);
    let b = build(&lens("  TYPE STANDARD\n  CURV 0.05\n"));
    same_rays(&a, &b, &PX, &PY, 1e-11);
    assert!((a.paraxial().efl - b.paraxial().efl).abs() < 1e-12);
}

/// 回転半径 0（無限）の円柱面: YZ 面の光線は偶数次非球面と、XZ 面の光線は平面と同じ
#[test]
fn cylinder_matches_evenasph_in_yz_and_flat_in_xz() {
    let asph = [0.0, 1e-4, -2e-6];
    let cyl = |xfln: &str, yfln: &str| {
        lens(&toroid(0.08, -0.7, 0.0, &asph))
            .replace("XFLN 0 4 -3", xfln)
            .replace("YFLN 0 2 5", yfln)
    };
    // y の視野と瞳の y だけ
    let a = build(&cyl("XFLN 0 0 0", "YFLN 0 2 -5"));
    // 偶数次非球面のパラメータ 1〜 は r^2〜（トロイダル面は 2〜 が y^2〜）
    let mut ev = "  TYPE EVENASPH\n  CURV 0.08\n  CONI -0.7\n".to_string();
    for (i, v) in asph.iter().enumerate() {
        ev += &format!("  PARM {} {v}\n", i + 1);
    }
    let b = build(
        &lens(&ev)
            .replace("XFLN 0 4 -3", "XFLN 0 0 0")
            .replace("YFLN 0 2 5", "YFLN 0 2 -5"),
    );
    let py = [0.0, 0.3, -0.6, 0.95];
    same_rays(&a, &b, &[0.0; 4], &py, 1e-11);
    assert!((a.paraxial().efl - b.paraxial().efl).abs() < 1e-12);
    // x の視野と瞳の x だけ: 平面
    let a = build(&cyl("XFLN 0 3 -4", "YFLN 0 0 0"));
    let b = build(
        &lens("  TYPE STANDARD\n  CURV 0.0\n")
            .replace("XFLN 0 4 -3", "XFLN 0 3 -4")
            .replace("YFLN 0 2 5", "YFLN 0 0 0"),
    );
    same_rays(&a, &b, &py, &[0.0; 4], 1e-11);
}

/// 一般のトロイダル面: 交点が面の上にあり、屈折が法線とスネルの法則を満たす
#[test]
fn toroidal_rays_land_on_the_surface() {
    let (c, k, r, asph) = (1.0 / 15.0, -0.5, -30.0, [0.0, 2e-5]);
    let s = build(&lens(&toroid(c, k, r, &asph)));
    assert!((s.surfaces[1].cx() + 1.0 / 30.0).abs() < 1e-15);
    for fi in 0..s.fields.len() {
        let t = s
            .try_trace(FieldSel::Index(fi), &PX, &PY, None, Some(1), true)
            .unwrap();
        let rec = t.rec_at(1).unwrap();
        for (i, e) in (0..rec.xyz.len()).map(|i| (i, rec.entry(i))) {
            assert!(t.rays[i].status.is_ok());
            let q = e.xyz;
            let (z, zx, zy) = sag_toroidal(c, k, &asph, 1.0 / r, q[0], q[1]);
            assert!((q[2] - z).abs() < 1e-12, "視野 {fi} 光線 {i}");
            // 屈折の後の方向と法線の外積の大きさ ×n' = 入射側の ×n（入射方向は面 0 の後の空気）
            let nn = {
                let v = [-zx, -zy, 1.0];
                let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                [v[0] / l, v[1] / l, v[2] / l]
            };
            let cr = |a: [f64; 3]| {
                [
                    a[1] * nn[2] - a[2] * nn[1],
                    a[2] * nn[0] - a[0] * nn[2],
                    a[0] * nn[1] - a[1] * nn[0],
                ]
            };
            let k_in = t.k0[i];
            let (a, b) = (cr(k_in), cr(e.lmn));
            for j in 0..3 {
                assert!((a[j] - 1.5168 * b[j]).abs() < 1e-12, "視野 {fi} 光線 {i}");
            }
        }
    }
}

#[test]
fn toroidal_zernike_terms_are_not_implemented() {
    let t = lens(&toroid(0.05, 0.0, 0.0, &[]))
        .replace("XDAT 1 0.000000000000E+00", "XDAT 1 3.000000000000E+00");
    let raw = zmx::parse_text(&t).unwrap();
    let e = zmx::build(
        &raw,
        &zmx::LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        &[],
        None,
    );
    assert!(e
        .unwrap_err()
        .message()
        .unwrap_or_default()
        .contains("Zernike"));
}

/// 楕円の開口: 半軸の外の光線はけられる
#[test]
fn elliptical_aperture() {
    let t = lens("  TYPE STANDARD\n  CURV 0.02\n").replace(
        "  DIAM 6 1 0 0 1 \"\"\n",
        "  DIAM 6 1 0 0 1 \"\"\n  ELAP 3 4.6 0\n  EDGE 2 10.125\n",
    );
    let s = build(&t);
    assert_eq!(
        s.surfaces[1].ap,
        Aperture::Ellipse {
            hx: 3.0,
            hy: 4.6,
            dx: 0.0,
            dy: 0.0
        }
    );
    // 瞳の半径 5: (0, 0.9) は y 4.5 で中、(0.9, 0) は x 4.5 で外、(0.5, 0.75) は 0.69 + 0.66 > 1 で外
    let tr = s
        .try_trace(
            FieldSel::Index(0),
            &[0.0, 0.9, 0.5, 0.4],
            &[0.9, 0.0, 0.75, 0.5],
            None,
            None,
            false,
        )
        .unwrap();
    let vig: Vec<usize> = tr.rays.iter().map(|r| r.vig).collect();
    assert_eq!(vig, vec![0, 1, 1, 0]);
}

/// 円錐係数のピックアップ（PKUP 元の面 倍率 列。オフセットはない。OpticStudio 2026 R1.01 で実測）
#[test]
fn conic_pickup() {
    let t = format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.05\n  CONI -0.4\n  DISZ 3\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV -0.05\n  CONI 9\n  PKUP 1 -2 0\n  DISZ 40\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    let s = build(&t);
    assert!((s.surfaces[2].k - 0.8).abs() < 1e-15);
    // 別の列（2 = 厚さ）からのピックアップ: 倍率 × 面 1 の厚さ
    let s = build(&t.replace("PKUP 1 -2 0\n", "PKUP 1 -2 2\n"));
    assert_eq!(s.surfaces[2].k, -6.0);
    // 知らない列は未対応
    let raw = zmx::parse_text(&t.replace("PKUP 1 -2 0\n", "PKUP 1 -2 999\n"));
    assert!(raw.is_err());
}

/// 書き出して読み戻しても同じ光線
#[test]
fn toroid_and_ellipse_round_trip() {
    let t = lens(&toroid(1.0 / 15.0, -0.5, -30.0, &[0.0, 2e-5])).replace(
        "  DIAM 6 1 0 0 1 \"\"\n",
        "  DIAM 6 1 0 0 1 \"\"\n  ELAP 6 7 0\n  OBDC 0.2 -0.1\n",
    );
    let a = build(&t);
    let b = build(&zmx_write::write(&a).unwrap());
    assert_eq!(a.surfaces[1].ap, b.surfaces[1].ap);
    assert_eq!(b.surfaces[1].typ(), SurfType::Toroidal);
    same_rays(&a, &b, &PX, &PY, 1e-12);
}

/// 分散ありのモデルガラス: OpticStudio 2026 R1.01 の INDX（OpticStudio で実測した値の一部）
#[test]
fn model_glass_matches_opticstudio() {
    #[rustfmt::skip]
    let os = [
        (1.517, 52.0, 0.0, 0.35, 1.5462767712605419),
        (1.517, 52.0, 0.0, 0.5875618, 1.517001964311855),
        (1.517, 52.0, 0.0, 0.6562725, 1.5140069283794462),
        (1.517, 52.0, 0.0, 2.3, 1.4998772011159875),
        (1.55974358588, 42.4352086008, 0.0, 0.35, 1.6000712259033136),
        (1.55974358588, 42.4352086008, 0.0, 0.5875618, 1.5597461696289514),
        (1.55974358588, 42.4352086008, 0.0, 0.6562725, 1.5558351181081045),
        (1.55974358588, 42.4352086008, 0.0, 2.3, 1.5382715755426737),
        (1.45, 18.0, 0.01, 0.35, 1.5353779237154606),
        (1.45, 18.0, 0.01, 0.5875618, 1.4500047626002155),
        (1.45, 18.0, 0.01, 0.6562725, 1.4429683419731012),
        (1.45, 18.0, 0.01, 2.3, 1.4167988104648341),
        (2.05, 90.0, -0.008, 0.35, 2.0784796013633504),
        (2.05, 90.0, -0.008, 0.5875618, 2.050002393245533),
        (2.05, 90.0, -0.008, 0.6562725, 2.0462408444436826),
        (2.05, 90.0, -0.008, 2.3, 2.024985250161405),
        (1.75, 35.0, 0.0, 0.35, 1.817390311240109),
        (1.75, 35.0, 0.0, 0.5875618, 1.7500041692162833),
        (1.75, 35.0, 0.0, 0.6562725, 1.7437294224895663),
        (1.75, 35.0, 0.0, 2.3, 1.7166900380361565),
    ];
    for (nd, vd, dp, wl, n) in os {
        let v = lensbench_core::glass::model_index(nd, vd, dp, wl);
        assert!((v - n).abs() < 1e-14, "{nd} {vd} {dp} {wl}: {v} {n}");
    }
    // .zmx の GLAS ___BLANK（nd vd ΔPgF）から波長ごとに、書き出して読み戻しても同じ
    let t = lens("  TYPE STANDARD\n  CURV 0.05\n")
        .replace(
            "___BLANK 1 0 1.5168 0 0 0 0 0 0",
            "___BLANK 1 0 1.45 18 0.01 0 0 0 0",
        )
        .replace("WAVM 1 0.5876 1\n", "WAVM 1 0.35 1\nWAVM 2 2.3 1\n")
        .replace("FTYP 0 0 3 1 0 0 0", "FTYP 0 0 3 2 0 0 0");
    let s = build(&t);
    let n = &s.n(1);
    assert_eq!(n.len(), 2);
    assert!((n[0] - 1.5353779237154606).abs() < 1e-14 && (n[1] - 1.4167988104648341).abs() < 1e-14);
    let b = build(&zmx_write::write(&s).unwrap());
    assert_eq!(b.n(1), s.n(1));
    assert_eq!(b.surfaces[1].mat, "1.45,18,0.01");
}

/// 像面がガラスの中にある系の EFL: OpticStudio 2026 R1.01 の System Data
/// （面 1 R=±20、N-BK7 n=1.5167984 の中に像面、t=60、視野 5°）
#[test]
fn efl_with_image_in_glass() {
    let sys = |r: f64, ap: &str| {
        build(&format!(
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\n{ap}\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 5\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV {}\n  DISZ 60\n  GLAS ___BLANK 1 0 1.5167984 0 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
            1.0 / r
        ))
    };
    let close = |a: f64, b: f64| (a - b).abs() < 2e-6 * b.abs();
    for r in [20.0, -20.0] {
        let d = lensbench_core::report::system_data(&sys(r, "ENPD 4"));
        assert!(close(d.effl, 38.69981 * r.signum()), "{}", d.effl);
        assert!(close(d.isfn, 9.674952), "{}", d.isfn);
        assert!(close(d.pwfn, 9.674952), "{}", d.pwfn);
        assert!(close(d.pimh, 3.385794), "{}", d.pimh);
        // 像空間の NA はヘルプの定義 n′·sin(atan u′)（OpticStudio の表示 0.05161097 とは違う）
        let u: f64 = 2.0 / (1.5167984 * 38.69981);
        assert!(close(d.isna, 1.5167984 * u.atan().sin()), "{}", d.isna);
        assert!((d.isna - 0.0516499).abs() < 1e-7, "{}", d.isna);
        for ap in ["FNUM 5 0", "FNUM 5 1"] {
            let d = lensbench_core::report::system_data(&sys(r, ap));
            assert!(close(d.epdi, 7.739961), "{ap} {}", d.epdi);
        }
    }
}

/// マルチコンフィグの PRAM（面の PARM の値を構成ごとに変える）と、光線追跡に効かない行（SCOL・TCED、MCOM・CWGT。TCED は面の熱膨張係数として読む）
#[test]
fn pram_and_harmless_lines() {
    // マルチコンフィグの表の空の行（BLNK）は書き方に依らず読み飛ばす
    // 面 1 の後に座標ブレーク（面 2、PARM 2 = y 偏心）を置き、構成 2 で偏心を変える
    let base = |dec: f64, extra_mce: &str| {
        format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  SCOL 3\n  TCED 8.25 0 0\n  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 2\n  TYPE COORDBRK\n  PARM 1 0\n  PARM 2 {dec}\n  PARM 3 0\n  PARM 4 0\n  PARM 5 0\n  PARM 6 0\n  DISZ 0\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 40\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n{extra_mce}"
        )
    };
    let extra = "MNUM 2 1\n\
PRAM   2   1 2.0E-01 0 2 0 1 1 1.0E+00 0.0E+00 0 \"\" 0\n\
PRAM   2   2 -3.0E-01 0 2 0 1 1 1.0E+00 0.0E+00 0 \"\" 0\n\
BLNK \nBLNK   0   1\nBLNK   0   2 0 0 0 0 1 1 1.0E+00 0.0E+00 0 \"\" 0\n\
MCOM   0   1 a 0 0 0 1 1 1.0E+00 0.0E+00 0 \"\" 0\nMCOM   0   2 b 0 0 0 1 1 1.0E+00 0.0E+00 0 \"\" 0\n\
CWGT   0   1 1.0E+00 0 0 0 1 1 1.0E+00 0.0E+00 0 \"\" 0\nCWGT   0   2 2.0E+00 0 0 0 1 1 1.0E+00 0.0E+00 0 \"\" 0\n";
    let txt = base(5.0, extra);
    let raw = zmx::parse_text(&txt).unwrap();
    for (cfg, dec) in [(1, 0.2), (2, -0.3)] {
        let s = zmx::build(
            &raw,
            &zmx::LoadOptions {
                cfg,
                ..Default::default()
            },
            &[],
            None,
        )
        .unwrap();
        // 同じ偏心を PARM に直接書いた系と同じ光線
        let r = build(&base(dec, ""));
        same_rays(&s, &r, &PX, &PY, 1e-12);
        assert_eq!(s.surfaces[2].typ(), SurfType::CoordBrk);
        // TCED は面の熱膨張係数として持つ（光線には効かない）
        assert_eq!(s.surfaces[1].tce, 8.25);
    }
}

/// マルチコンフィグの PRAM の 13 番からは拡張データ（XDAT 1 から）: 構成ごとの係数・正規化半径が効く。
/// 係数だけの違いは構成の表に入り、.zmx に書いて読み直せる
#[test]
fn pram_of_extra_data() {
    let sys = |typ: &str, x: [f64; 5], extra: &str| {
        let xdat: String = (x.iter().enumerate())
            .map(|(i, v)| format!("  XDAT {} {v}\n", i + 1))
            .collect();
        format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE {typ}\n  CURV 0.02\n{xdat}  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 40\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n{extra}"
        )
    };
    let load = |txt: &str, cfg: usize| {
        let o = zmx::LoadOptions {
            cfg,
            ..Default::default()
        };
        zmx::build(&zmx::parse_text(txt).unwrap(), &o, &[], None).unwrap()
    };
    let x = [3.0, 8.0, 1e-3, 2e-3, -1e-3];
    for typ in ["SZERNSAG", "FZERNSAG", "XPOLYNOM", "XASPHERE"] {
        for (parm, v) in [(14, 9.0), (17, 5e-3)] {
            let rows = format!(
                "MNUM 2 1\nPRAM   1   1 {} 0 {parm} 0 1 1 1 0 0 \"\" 0\nPRAM   1   2 {v} 0 {parm} 0 1 1 1 0 0 \"\" 0\n",
                x[parm - 13]
            );
            let txt = sys(typ, x, &rows);
            let mut y = x;
            y[parm - 13] = v;
            same_rays(&load(&txt, 1), &build(&sys(typ, x, "")), &PX, &PY, 1e-15);
            let second = build(&sys(typ, y, ""));
            same_rays(&load(&txt, 2), &second, &PX, &PY, 1e-15);
            assert_ne!(second.surfaces[1], load(&txt, 1).surfaces[1]);
            if typ != "XASPHERE" && parm == 17 {
                let s = load(&txt, 1);
                let again = lensbench_formats::zmx_write::write(&s).unwrap();
                assert_eq!(s.configs.as_ref().unwrap().rows.len(), 1);
                // OpticStudio は PRAM の 13 番からの行をファイルから読まない（自分では EDVA で書く）
                assert!(again.contains("\r\nEDVA 1 2 0.005 0 5 "), "{again}");
                assert!(!again.contains("PRAM"));
                same_rays(&load(&again, 2), &second, &PX, &PY, 1e-15);
            }
        }
    }
}

/// mm 以外のレンズ単位（in・cm・m）は読込で mm に直す: 同じ系を mm で書いたものと面の値・光線が一致
#[test]
fn lens_units_convert_to_mm() {
    let sys = |unit: &str, f: f64| {
        // mm の値を f（mm / 単位）で割って書く
        let l = |v: f64| v / f;
        format!(
            "VERS 260327 42\nMODE SEQ\nUNIT {unit} X W X CM MR CPMM\nENPD {}\nFTYP 1 0 2 1 0 0 0\n\
XFLN 0 0\nYFLN 0 {}\nFWGN 1 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ {}\n\
SURF 1\n  STOP\n  TYPE EVENASPH\n  CURV {}\n  PARM 1 {}\n  PARM 2 {}\n  CONI -0.5\n  DISZ {}\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n  DIAM {} 1 0 0 1 \"\"\n  CLAP 0 {} 0\n\
SURF 2\n  TYPE COORDBRK\n  PARM 1 {}\n  PARM 2 0\n  PARM 3 0.5\n  PARM 4 0\n  PARM 5 0\n  PARM 6 0\n  DISZ 0\n\
SURF 3\n  TYPE STANDARD\n  CURV {}\n  DISZ {}\n  MAZH 0 0\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
            l(10.0),
            l(2.0),
            l(500.0),
            0.04 * f,
            1e-5 * f.powi(1),
            -2e-8 * f.powi(3),
            l(4.0),
            l(6.0),
            l(5.5),
            l(0.1),
            -0.01 * f,
            l(40.0),
        )
    };
    let mm = build(&sys("MM", 1.0));
    for (unit, f) in [("IN", 25.4), ("CM", 10.0), ("METER", 1000.0)] {
        let s = build(&sys(unit, f));
        for (a, b) in mm.surfaces.iter().zip(&s.surfaces) {
            let close = |x: f64, y: f64| (x - y).abs() <= 1e-12 * x.abs().max(1e-30) || x == y;
            assert!(
                close(a.c, b.c) && close(a.semi, b.semi),
                "{unit}: {a:?} {b:?}"
            );
            assert!(
                a.t.is_infinite() || close(a.t, b.t),
                "{unit}: t {} {}",
                a.t,
                b.t
            );
            for (x, y) in a.asph().iter().zip(b.asph()) {
                assert!(close(*x, *y), "{unit}: asph {x} {y}");
            }
        }
        same_rays(&mm, &s, &PX, &PY, 1e-9);
    }
    // 換算の決まっていない面タイプは止める
    let t = sys("IN", 25.4).replace("TYPE COORDBRK", "TYPE TOROIDAL");
    assert!(zmx::build(
        &zmx::parse_text(&t).unwrap(),
        &zmx::LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        &[],
        None
    )
    .is_err());
}

/// 固定の半直径の浮動開口（OpticStudio 2026 R1 の読込と同じ）: MEMA の行の有無によらず玉の面に付ける。空気どうしの面はそのまま
#[test]
fn fixed_semi_diameter_becomes_floating_aperture() {
    use lensbench_core::surface::Aperture;
    let txt = |mema: bool| {
        let m = if mema { "  MEMA 6 0 0 0 1 \"\"\n" } else { "" };
        format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n  DIAM 6 1 0 0 1 \"\"\n{m}\
SURF 2\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n  DIAM 6 1 0 0 1 \"\"\n{m}\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 40\n  DIAM 5.5 1 0 0 1 \"\"\n{m}\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        )
    };
    for mema in [false, true] {
        let s = build(&txt(mema));
        assert_eq!(
            s.surfaces[1].ap,
            Aperture::None,
            "空気どうしの絞り（MEMA {mema}）"
        );
        assert!(
            matches!(s.surfaces[2].ap, Aperture::Floating { .. }),
            "MEMA {mema}"
        );
        assert!(
            matches!(s.surfaces[3].ap, Aperture::Floating { .. }),
            "MEMA {mema}"
        );
    }
    // 系の設定 floating_clip: 既定はける、false でけらない（以前の環境変数 LENSBENCH_FLOATING_CLIP の代わり）
    let mut s = build(&txt(false));
    assert!(s.floating_clip);
    let py: Vec<f64> = (0..=24).map(|i| 1.2 * i as f64 / 24.0).collect();
    let px = vec![0.0; py.len()];
    let vig = |s: &System| -> usize {
        let t = s
            .try_trace(
                lensbench_core::FieldSel::Index(0),
                &px,
                &py,
                None,
                None,
                false,
            )
            .unwrap();
        t.rays.iter().filter(|r| r.vig != 0).count()
    };
    assert!(vig(&s) > 0);
    s.edit_raw(|p| {
        p.floating_clip = false;
        Ok(())
    })
    .unwrap();
    assert_eq!(vig(&s), 0);
}

/// カタログの玉として読む .zmx の、径の書いていない面（DIAM の行が無い）: 半直径は機械半径（MEMA）の値、同じガラスの反対側の面の方が
/// 大きければその値になる。半径の空の浮動開口（FLAP 0 0 0）もその半径になり、光を止めない
#[test]
fn catalog_surface_without_a_diameter_takes_the_mechanical_one() {
    use lensbench_core::surface::Aperture;
    let load = |unit: &str, front: &str, back: &str| {
        let txt = format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n{front}\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 40\n{back}\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        )
        .replace("UNIT MM", &format!("UNIT {unit}"));
        let opt = zmx::LoadOptions {
            cfg: 1,
            fixed_semi: true,
            ..Default::default()
        };
        zmx::build(&zmx::parse_text(&txt).unwrap(), &opt, &[], None).unwrap()
    };
    let d6 = "  DIAM 6 1 0 0 1 \"\"\n  MEMA 6 0 0 0 1 \"\"\n";
    let mema = |v: f64| format!("  MEMA {v} 0 0 0 1 \"\"\n");
    let flap = format!("{}  FLAP 0 0 0\n", mema(6.0));
    let s = load("MM", d6, &flap);
    assert_eq!(s.surfaces[2].semi, 6.0);
    assert_eq!(s.surfaces[2].ap, Aperture::Floating { semi: 6.0 });
    let t = s
        .try_trace(
            lensbench_core::FieldSel::Index(0),
            &[0.0, 0.5],
            &[0.5, 0.0],
            None,
            None,
            false,
        )
        .unwrap();
    assert!(t.rays.iter().all(|r| r.vig == 0));
    // 両面とも書いていない・機械半径が玉より小さい・大きい（固定の径はファイルのまま）・機械半径も無い
    let semis = |front: &str, back: &str| {
        let s = load("MM", front, back);
        assert!(s.surfaces.iter().all(|d| !d.semi_auto));
        [s.surfaces[1].semi, s.surfaces[2].semi]
    };
    assert_eq!(semis(&mema(2.5), &mema(2.5)), [2.5, 2.5]);
    assert_eq!(semis(d6, &mema(4.0)), [6.0, 6.0]);
    assert_eq!(semis(d6, &mema(7.0)), [6.0, 7.0]);
    assert_eq!(semis(d6, ""), [6.0, 6.0]);
    // レンズ単位は mm に直す
    assert_eq!(load("CM", d6, &flap).surfaces[2].semi, 60.0);
}

/// 機械半径のピックアップ（OpticStudio 2026 R1.01 の実測: MEMA 値 2 元の面 0 倍率、値は元の面の機械半径の表示の値 × 倍率）。
/// 読み書きで保たれ、元の面の機械半径に追従する。自動の機械半径は今の値で書く。機械半径の自動・固定・ピックアップ以外のソルブは自動にして注意を出す
#[test]
fn mechanical_semi_diameter_pickup() {
    use lensbench_core::edit::SurfValue;
    let g = "  GLAS ___BLANK 1 0 1.5168 64.17 0 0 0 0 0 0\n";
    let txt = |mema3: &str| {
        format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.01\n  DISZ 3\n{g}  DIAM 6 1 0 0 1 \"\"\n  MEMA 12 1 0 0 1 \"\"\n\
SURF 2\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 5\n  DIAM 6 1 0 0 1 \"\"\n  MEMA 0 0 0 0 1 \"\"\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.01\n  DISZ 3\n{g}  DIAM 6 1 0 0 1 \"\"\n{mema3}\
SURF 4\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 40\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 5\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        )
    };
    let mut s = build(&txt("  MEMA 24 2 1 0 2 \"\"\n"));
    assert_eq!(s.surfaces[3].mech_semi, Some(24.0));
    assert_eq!(s.lens_radius(3), 24.0);
    let q = s.pickups.iter().find(|q| q.dst == 3).unwrap();
    assert_eq!(
        (q.src, q.what, q.scale),
        (1, lensbench_core::param::Kind::MechSemi, 2.0)
    );
    // 書いて読み直しても同じ
    let w = zmx_write::write(&s).unwrap();
    assert!(w.contains("  MEMA 24 2 1 0 2 \"\""), "{w}");
    // 自動の機械半径も今の値（玉の半径）を書く（OpticStudio と同じ。0 だと OpticStudio はその面からのピックアップを外す）
    assert!(w.contains("  MEMA 12 0 0 0 1 \"\""), "{w}");
    let b = build(&w);
    assert_eq!(b.pickups, s.pickups);
    assert_eq!(b.surfaces[3].mech_semi, Some(24.0));
    // 元の面の機械半径に追従する（先の面は値を直接変えられない）
    s.set_surface_fields(1, &[("mech".into(), SurfValue::Num(15.0))])
        .unwrap();
    assert_eq!(s.surfaces[3].mech_semi, Some(30.0));
    assert!(s
        .set_surface_fields(3, &[("mech".into(), SurfValue::Num(5.0))])
        .is_err());
    // 元の面が自動なら、自動の玉の半径（半直径 6 + チップゾーン 0）× 倍率
    s.set_surface_fields(1, &[("mech".into(), SurfValue::Text("auto".into()))])
        .unwrap();
    assert_eq!(s.surfaces[3].mech_semi, Some(12.0));
    // 先が元と同じ玉の面（面 2 ← 面 1）: 先の固定の値は元の玉の半径に数えない。倍率 1 は元を下げても追従し、倍率 2 も収まる
    for (sc, want12, want8) in [(1.0, 12.0, 8.0), (2.0, 24.0, 16.0)] {
        let t = txt("").replace(
            "  MEMA 0 0 0 0 1 \"\"\n",
            &format!("  MEMA 0 2 1 0 {sc} \"\"\n"),
        );
        let mut s = build(&t);
        assert_eq!(s.surfaces[2].mech_semi, Some(want12), "scale {sc}");
        s.set_surface_fields(1, &[("mech".into(), SurfValue::Num(8.0))])
            .unwrap();
        assert_eq!(s.surfaces[2].mech_semi, Some(want8), "scale {sc}");
    }
    // 知らないソルブ・0 でない列は読込を止めず、自動にして注意を出す（機械半径は追跡に効かない）
    for (line, want) in [
        ("  MEMA 24 5 0 0 1 \"\"\n", "solve 5 is not supported"),
        ("  MEMA 24 2 1 1 1 \"\"\n", "picks up column 1"),
    ] {
        let s = build(&txt(line));
        assert_eq!(s.surfaces[3].mech_semi, None, "{line}");
        assert!(!s.pickups.iter().any(|q| q.dst == 3), "{line}");
        assert!(
            s.import_notes
                .iter()
                .any(|n| n.contains(want) && n.contains("surface 3")),
            "{:?}",
            s.import_notes
        );
    }
}

/// 浮動開口は前後で媒質が変わる面だけ（OpticStudio 2026 R1.01 の実測）: 座標ブレークは半直径・材料を読込で捨てるので
/// 付かない（ガラスの中で DIAM 0 1 でも光線をけらない）。同じガラスどうしの面にも付かず、別のガラスの境には付く
/// （半直径を固定した 0 の面には付かない）
#[test]
fn floating_aperture_only_where_the_medium_changes() {
    use lensbench_core::surface::Aperture;
    let g1 = "  GLAS ___BLANK 1 0 1.5168 64.17 0 0 0 0 0 0\n";
    let g2 = "  GLAS ___BLANK 1 0 1.62 36.4 0 0 0 0 0 0\n";
    let txt = |s2: &str| {
        format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.01\n  DISZ 2\n{g1}  DIAM 12 1 0 0 1 \"\"\n\
SURF 2\n{s2}  DISZ 3\n\
SURF 3\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 40\n  DIAM 12 1 0 0 1 \"\"\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        )
    };
    let py: Vec<f64> = (0..=20).map(|i| i as f64 / 20.0).collect();
    let px = vec![0.0; py.len()];
    let vig = |s: &System| -> usize {
        let t = s
            .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
            .unwrap();
        t.rays.iter().filter(|r| r.vig != 0).count()
    };
    for (what, s2, flap) in [
        (
            "CB in glass, fixed 0",
            format!("  TYPE COORDBRK\n{g1}  DIAM 0 1 0 0 1 \"\"\n"),
            false,
        ),
        (
            "CB in glass, fixed 1",
            format!("  TYPE COORDBRK\n{g1}  DIAM 1 1 0 0 1 \"\"\n"),
            false,
        ),
        (
            "CB without glass",
            "  TYPE COORDBRK\n  DIAM 0 1 0 0 1 \"\"\n".to_string(),
            false,
        ),
        (
            "same glass",
            format!("  TYPE STANDARD\n  CURV 0.0\n{g1}  DIAM 1 1 0 0 1 \"\"\n"),
            false,
        ),
        (
            "another glass",
            format!("  TYPE STANDARD\n  CURV 0.0\n{g2}  DIAM 1 1 0 0 1 \"\"\n"),
            true,
        ),
        // 半直径を固定した 0 の面には付けない（OpticStudio 2026 R1.01 の実測: 半直径 0 の固定の玉の面のある .zmx を
        // 開いてもけられない）
        (
            "another glass, fixed 0",
            format!("  TYPE STANDARD\n  CURV 0.0\n{g2}  DIAM 0 1 0 0 1 \"\"\n"),
            false,
        ),
    ] {
        let s = build(&txt(&s2));
        assert!(
            matches!(s.surfaces[1].ap, Aperture::Floating { .. }),
            "{what}"
        );
        assert!(
            matches!(s.surfaces[3].ap, Aperture::Floating { .. }),
            "{what}"
        );
        assert_eq!(
            matches!(s.surfaces[2].ap, Aperture::Floating { .. }),
            flap,
            "{what}"
        );
        assert_eq!(vig(&s) > 0, flap, "{what}");
    }
}

/// Odd Asphere の面のコバ厚のソルブ（アキシコン: 平面 → β1 の円錐、EDGE で中心厚を決める）
#[test]
fn edge_solve_on_odd_asphere() {
    let txt = format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 1\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n  EDGE 5 0\n  DIAM 12.7 1 0 0 1 \"\"\n\
SURF 2\n  TYPE ODDASPHE\n  CURV 0.0\n  PARM 1 -0.0087268677907590\n  DISZ 100\n  DIAM 12.7 1 0 0 1 \"\"\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    let s = build(&txt);
    // 半直径 12.7 での矢高は β1·r なので、中心厚 = 5 − β1·12.7
    let want = 5.0 + 0.0087268677907590 * 12.7;
    assert!(
        (s.surfaces[1].t - want).abs() < 1e-12,
        "{}",
        s.surfaces[1].t
    );
}

/// OpticStudio が書いた .zmx（構成 1 つでも MNUM・MOFF の行がある）の単位を cm にしても読め、長さが 10 倍の系になる
/// （以前はマルチコンフィグのオペランド MOFF で止まった）
#[test]
fn real_zmx_in_cm() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let txt = lensbench_core::glass::read_text(&root.join("tests/refs/A0/system.zmx")).unwrap();
    assert!(txt.contains("MOFF"));
    let opt = zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let load =
        |t: &str| zmx::build(&zmx::parse_text(t).unwrap(), &opt, &opt.catalog_dirs, None).unwrap();
    let mm = load(&txt);
    let cm = load(&txt.replacen("UNIT MM", "UNIT CM", 1));
    let (a, b) = (mm.paraxial().efl, cm.paraxial().efl);
    assert!((b / a - 10.0).abs() < 1e-9, "{a} {b}");
}

/// ほかの列を拾うピックアップの倍率と構成ごとの倍率も換算する（同じ字の .zmx を mm と in で読むと、レンズ単位の数が同じになる）
#[test]
fn pickups_across_columns_keep_their_numbers_in_other_units() {
    let t = format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  CONI 0.5\n  DISZ 4\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 2\n  TYPE STANDARD\n  CURV 0 4 1 0.01 2 \"\"\n  DISZ 0\n  PZUP 1 0.1 0.5 1\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 3\n  TYPE EVENASPH\n  CURV 0\n  CONI 0\n  PKUP 1 0.25 2\n  PPAR 2 1 1e-6 0 2\n  DISZ 0\n  PZUP 1 3 0 0\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n\
MNUM 2 1\n\
TSP2 2 1 0.1 0 0 0 1 1 1 0 0 \"\" 0\nTSP2 2 2 0.2 0 0 0 1 1 1 0 0 \"\" 0\n"
    )
    .replace("ENPD 10", "ENPD 2");
    let load = |t: &str, cfg: usize| {
        let opt = zmx::LoadOptions {
            cfg: cfg as _,
            ..Default::default()
        };
        zmx::build(&zmx::parse_text(t).unwrap(), &opt, &[], None).unwrap()
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() <= 1e-12 * b.abs(), "{a} {b}");
    for cfg in 1..=2 {
        let mm = load(&t, cfg);
        let inch = load(&t.replacen("UNIT MM", "UNIT IN", 1), cfg);
        near(mm.surfaces[2].t, 0.1 * cfg as f64 * 50.0 + 0.5);
        near(mm.surfaces[2].c, 0.01 / 4.0);
        near(mm.surfaces[3].k, 1.0);
        for j in 1..=3 {
            let (a, b) = (&mm.surfaces[j], &inch.surfaces[j]);
            near(b.t, a.t * 25.4);
            near(b.c, a.c / 25.4);
            near(b.k, a.k);
        }
        let parm = |s: &System| lensbench_core::pickup::pick_get(&s.surfaces[3], Kind::Parm(2));
        near(parm(&mm).unwrap(), 4e-6);
        near(parm(&inch).unwrap(), 4e-6 / 25.4f64.powi(3));
    }
}

/// 同じ構成の SATP の行が 2 つあれば後の行が勝つ。開口の値の換算（長さか F 値か）も後の行で決める
#[test]
fn repeated_aperture_type_rows_use_the_last_one_in_other_units() {
    let t = lens("  TYPE STANDARD\n  CURV 0.01\n").replacen("UNIT MM", "UNIT IN", 1)
        + "MNUM 2 1\n\
SATP 0 1 0 0 0 0 1 1 1 0 0 \"\" 0\nSATP 0 2 0 0 0 0 1 1 1 0 0 \"\" 0\n\
SATP 0 2 1 0 0 0 1 1 1 0 0 \"\" 0\n\
APER 0 1 1 0 0 0 1 1 1 0 0 \"\" 0\nAPER 0 2 4 0 0 0 1 1 1 0 0 \"\" 0\n";
    let s = zmx::build(
        &zmx::parse_text(&t).unwrap(),
        &zmx::LoadOptions {
            cfg: 2,
            ..Default::default()
        },
        &[],
        None,
    )
    .unwrap();
    assert_eq!(s.aperture.1, 4.0, "{:?}", s.aperture);
}

fn a0_text() -> (String, zmx::LoadOptions) {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let txt = lensbench_core::glass::read_text(&root.join("tests/refs/A0/system.zmx"))
        .unwrap()
        .replace("\r\n", "\n");
    let opt = zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    (txt, opt)
}

/// UTF-8・Shift_JIS の .zmx の日本語の名前・面のコメントが化けずに読め、書いて読み直しても同じ
#[test]
fn japanese_names_roundtrip() {
    let (txt, opt) = a0_text();
    let txt = txt.replacen("NAME ", "NAME 試験レンズ", 1).replacen(
        "SURF 1\n",
        "SURF 1\n  COMM 前玉\n",
        1,
    );
    let (sj, _, _) = encoding_rs::SHIFT_JIS.encode(&txt);
    // UTF-16（OpticStudio の既定）は BOM で LE・BE を見分ける
    let utf16 = |be: bool| -> Vec<u8> {
        let mut b = if be {
            vec![0xfe, 0xff]
        } else {
            vec![0xff, 0xfe]
        };
        for u in txt.encode_utf16() {
            b.extend(if be { u.to_be_bytes() } else { u.to_le_bytes() });
        }
        b
    };
    for bytes in [
        txt.as_bytes().to_vec(),
        sj.into_owned(),
        utf16(false),
        utf16(true),
    ] {
        let t = lensbench_core::glass::decode_text(&bytes);
        let s = zmx::build(&zmx::parse_text(&t).unwrap(), &opt, &opt.catalog_dirs, None).unwrap();
        assert_eq!(s.name, "試験レンズ");
        assert_eq!(s.surfaces[1].comment, "前玉");
        let w = zmx_write::write(&s).unwrap();
        let s2 = zmx::build(&zmx::parse_text(&w).unwrap(), &opt, &opt.catalog_dirs, None).unwrap();
        assert_eq!(
            (s2.name.as_str(), s2.surfaces[1].comment.as_str()),
            ("試験レンズ", "前玉")
        );
    }
}

/// 読まない系の行は注意に残し、瞳のアポダイゼーションは止める（カタログの玉としてなら注意）。マルチコンフィグの読めない行は誤り
#[test]
fn unread_lines_are_reported() {
    let (txt, opt) = a0_text();
    let load =
        |t: &str| zmx::parse_text(t).and_then(|r| zmx::build(&r, &opt, &opt.catalog_dirs, None));
    let s = load(&txt).unwrap();
    assert!(s.import_notes.is_empty(), "{:?}", s.import_notes);
    let s = load(&txt.replacen("SDMA 0 1 0", "SDMA 1 1 0", 1).replacen(
        "HYPR 0",
        "HYPR 0\nZZZZ 3 4",
        1,
    ))
    .unwrap();
    assert_eq!(s.import_notes.len(), 2, "{:?}", s.import_notes);
    // GFAC は瞳のアポダイゼーションとして読む
    let g = load(&txt.replacen("GFAC 0 0", "GFAC 3 1", 1)).unwrap();
    assert_eq!(
        g.apodization,
        lensbench_core::pupil::Apodization::Gaussian(3.0)
    );
    // 幾何の解析の重みにも入るので注意は出さない
    assert!(g.import_notes.is_empty(), "{:?}", g.import_notes);
    assert!(load(&txt.replacen("GFAC 0 0", "GFAC 0 5", 1)).is_err());
    // 種類が一様なら係数が残っていても一様（OpticStudio は種類を変えても係数を残す）
    let u = load(&txt.replacen("GFAC 0 0", "GFAC 2.25 0", 1)).unwrap();
    assert_eq!(u.apodization, lensbench_core::pupil::Apodization::Uniform);
    assert!(u.import_notes.is_empty(), "{:?}", u.import_notes);
    // カタログの玉として読むとき（fixed_semi）は注意だけ
    let cat = zmx::LoadOptions {
        fixed_semi: true,
        ..opt.clone()
    };
    let s = zmx::parse_text(&txt.replacen("GFAC 0 0", "GFAC 1 1", 1))
        .and_then(|r| zmx::build(&r, &cat, &cat.catalog_dirs, None))
        .unwrap();
    assert_eq!(s.import_notes.len(), 1, "{:?}", s.import_notes);
    assert!(s.import_notes[0].contains("GFAC"));
    assert!(load(&format!("{txt}\nTHIC 2 x broken\n")).is_err());
    // 数として読めない系の値は既定値にせず誤り
    assert!(load(&txt.replacen("ENPD ", "ENPD abc ", 1)).is_err());
}

/// マルチコンフィグの .zmx はマルチコンフィグの表として読み、どの構成も構成を選んで読んだ系と同じ。書いて読み直しても表は同じ
#[test]
fn multi_config_table_roundtrip() {
    let (txt, opt) = a0_text();
    let mce = "MNUM 2 1\nMOFF   0   1 \"\" 0 0 0 1 1 0 0.0 \"\" 0\n\
               THIC   4   1 2.3 0 0 0 1 1 1 0 0 \"\" 0\n\
               THIC   4   2 2.8 0 0 0 1 1 1 0 0 \"\" 0\n\
               THIC   2   1 5.8 0 0 0 1 1 1 0 0 \"\" 0\n\
               THIC   2   2 6.3 0 0 0 1 1 1 0 0 \"\" 0\n";
    let i = txt.find("MNUM 1 1").unwrap();
    let txt = format!("{}{mce}", &txt[..i]);
    let load = |t: &str, cfg: usize| {
        let o = zmx::LoadOptions { cfg, ..opt.clone() };
        zmx::build(&zmx::parse_text(t).unwrap(), &o, &o.catalog_dirs, None).unwrap()
    };
    let s = load(&txt, 1);
    let c = s.configs.as_ref().expect("マルチコンフィグの表");
    assert_eq!((c.n, c.active, c.rows.len()), (2, 1, 2), "{c:?}");
    assert!(s.import_notes.is_empty(), "{:?}", s.import_notes);
    for k in 1..=2 {
        let (a, b) = (s.config(k).unwrap(), load(&txt, k));
        for j in 0..a.surfaces.len() {
            assert_eq!(a.surfaces[j].t, b.surfaces[j].t, "構成 {k} 面 {j}");
        }
        assert!((a.paraxial().efl - b.paraxial().efl).abs() < 1e-12);
    }
    let out = zmx_write::write(&s).unwrap();
    assert!(out.contains("MNUM 2 1"), "{out}");
    let back = load(&out, 1);
    assert_eq!(back.configs.as_ref().unwrap().rows, c.rows);
}

/// .zmx に書けないもの（曲率半径のピックアップ等）は注意として返し、書けるものだけの系では空
#[test]
fn write_notes_list_dropped_items() {
    use lensbench_core::param::Kind;
    use lensbench_core::pickup::Pickup;
    let (txt, opt) = a0_text();
    let mut s = zmx::build(
        &zmx::parse_text(&txt).unwrap(),
        &opt,
        &opt.catalog_dirs,
        None,
    )
    .unwrap();
    assert!(zmx_write::write_notes(&s).is_empty());
    s.edit_raw(|p| {
        p.pickups.push(Pickup::new(3, 1, Kind::Radius, 1.0, 0.0));
        Ok(())
    })
    .unwrap();
    let notes = zmx_write::write_notes(&s);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("radius of curvature") && n.contains("surface 3")),
        "{notes:?}"
    );
    // 偏心・傾きのピックアップは成分ごとに 5 つ。同じ面の文は 1 回
    s.edit_raw(|p| {
        for i in 0..5 {
            p.pickups.push(Pickup::new(4, 1, Kind::Before(i), 1.0, 0.0));
        }
        Ok(())
    })
    .unwrap();
    let notes = zmx_write::write_notes(&s);
    let n = (notes.iter())
        .filter(|n| n.contains("tilt and decenter") && n.contains("surface 4 "))
        .count();
    assert_eq!(n, 1, "{notes:?}");
    s.edit_raw(|p| {
        p.floating_clip = false;
        Ok(())
    })
    .unwrap();
    assert!(zmx_write::write_notes(&s)
        .iter()
        .any(|n| n.contains("floating_clip")));
}

/// 非順次の物体（NSOH の行、非順次・混合モードの系）は、それと分かる文で断る
#[test]
fn non_sequential_objects_are_named() {
    let txt = format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE NONSEQCO\n  CURV 0.0\n  DISZ 0\n  NSOH NSC_VSRE 0 0 \n  NOID 3\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    let e = zmx::parse_text(&txt).unwrap_err().to_string();
    assert!(e.contains("non-sequential objects (NSOH)"), "{e}");
}

/// マルチコンフィグの別の行からの構成のピックアップ: 上の行の前か同じ構成からなら表の別の行からのピックアップ。下の行・後の構成からの
/// ものは OpticStudio 2026 R1.01 と同じく値だけ読み、注意を出す。lensbench では付けられ、書き出しは値だけ
#[test]
fn config_pickup_from_another_row_needs_a_row_above() {
    let mce = |a: &str, b: &str| {
        format!(
            "MNUM 2 1\n\
THIC 1 1 4 0 0 0 1 1 1 0 0 \"\" 0\nTHIC 1 2 5 {a} 0 \"\" 0\n\
THIC 2 1 40 0 0 0 1 1 1 0 0 \"\" 0\nTHIC 2 2 11 {b} 0 \"\" 0\n"
        )
    };
    // 行 2 構成 2 = 行 1 構成 2 × 2 + 1（種類 3 = 元の構成 2 + 1）
    let s =
        build(&(lens("  TYPE STANDARD\n  CURV 0.01\n") + &mce("0 0 0 1 1 1 0", "3 0 0 2 1 2 1")));
    assert!(s.import_notes.is_empty(), "{:?}", s.import_notes);
    let c = s.configs().unwrap();
    assert_eq!(c.rows[1].picks.len(), 1);
    assert_eq!(c.rows[1].picks[0].row, Some(c.rows[0].param));
    assert_eq!(c.rows[1].values, vec![40.0, 11.0]);
    let w = zmx_write::write(&s).unwrap();
    assert!(w.contains("THIC 2 2 11 3 0 0 2 1 2 1 0"), "{w}");
    // 行 1 構成 2 = 行 2 構成 1 × 2 + 1（下の行から）は値だけ
    let s =
        build(&(lens("  TYPE STANDARD\n  CURV 0.01\n") + &mce("2 0 0 1 2 2 1", "0 0 0 1 2 1 0")));
    assert!(s.configs().unwrap().rows.iter().all(|r| r.picks.is_empty()));
    assert!(
        s.import_notes
            .iter()
            .any(|n| n.contains("from a row below")),
        "{:?}",
        s.import_notes
    );
    // lensbench では下の行からも付けられ（11/22 masa 決定）、.zmx には値だけ書いて注意を出す
    let mut s = s;
    let (p0, p1) = {
        let c = s.configs().unwrap();
        (c.rows[0].param, c.rows[1].param)
    };
    s.set_config_pickup_from(p0, 2, Some(p1), 1, 2.0, 1.0)
        .unwrap();
    assert_eq!(s.configs().unwrap().rows[0].values, vec![4.0, 81.0]);
    let w = zmx_write::write(&s).unwrap();
    assert!(w.contains("THIC 1 2 81 0 0 0 1 1 1 0 0"), "{w}");
    assert!(
        zmx_write::write_notes(&s)
            .iter()
            .any(|n| n.contains("only the values of the configuration pickups")),
        "{:?}",
        zmx_write::write_notes(&s)
    );
}

/// 光線エイミングの瞳のずれ・圧縮（PUSH ずれ z・y・x・視野で倍率・圧縮 x・y、RAIM の 10 番目は自動のずれ。OpticStudio 2026 R1.01
/// で実測）を読み書きし、マルチコンフィグの PSHX〜PSCY を表と構成を選んだ読込の両方に入れる。追跡には効かない。インチの系のずれは mm に
#[test]
fn aim_pupil_shift_and_compress() {
    let mce = "MNUM 2 1\n\
PSHX 0 1 0.5 0 0 0 1 1 1 0 0 \"\" 0\nPSHX 0 2 0.75 0 0 0 1 1 1 0 0 \"\" 0\n\
PSCY 0 1 -0.2 0 0 0 1 1 1 0 0 \"\" 0\nPSCY 0 2 -0.3 0 0 0 1 1 1 0 0 \"\" 0\n";
    let base = lens("  TYPE STANDARD\n  CURV 0.01\n").replace(
        "PWAV 1\n",
        "PWAV 1\nRAIM 0 2 1 1 0 0 0 0 0 0\nPUSH 2 1 0.5 1 0.1 -0.2\n",
    );
    let plain = build(&base);
    let s = build(&(base.clone() + mce));
    assert!(s.import_notes.is_empty(), "{:?}", s.import_notes);
    let ap = plain.aim_pupil;
    assert_eq!(ap.shift, [0.5, 1.0, 2.0]);
    assert_eq!(ap.compress, [0.1, -0.2]);
    assert!(ap.scale_by_field && ap.auto_shift == Some(false));
    // 追跡には効かない
    let none = build(&base.replace("PUSH 2 1 0.5 1 0.1 -0.2\n", ""));
    same_rays(&plain, &none, &[0.0, 0.7, -1.0], &[1.0, 0.3, 0.0], 1e-300);
    let c = s.configs().unwrap();
    let names: Vec<String> = c.rows.iter().map(|r| r.param.name()).collect();
    assert_eq!(names, ["pshx", "pscy"]);
    assert_eq!(c.rows[0].values, vec![0.5, 0.75]);
    assert_eq!(s.config(2).unwrap().aim_pupil.shift[0], 0.75);
    // 構成 2 を選んで読んでも入る
    let raw = zmx::parse_text(&(base.clone() + mce)).unwrap();
    let d = zmx::build(
        &raw,
        &zmx::LoadOptions {
            cfg: 2,
            ..Default::default()
        },
        &[],
        None,
    )
    .unwrap();
    assert_eq!(d.aim_pupil.shift[0], 0.75);
    assert_eq!(d.aim_pupil.compress[1], -0.3);
    // 書いて読み直す
    let w = zmx_write::write(&s).unwrap();
    assert!(w.contains("RAIM 0 2 1 1 0 0 0 0 0 0"), "{w}");
    assert!(w.contains("PUSH 2 1 0.5 1 0.1 -0.2"), "{w}");
    let back = build(&w);
    assert_eq!(back.aim_pupil, s.aim_pupil);
    assert_eq!(back.configs(), s.configs());
    // インチの系: ずれは mm に、圧縮はそのまま
    let inch = build(&base.replacen("UNIT MM", "UNIT IN", 1));
    assert_eq!(inch.aim_pupil.shift, [0.5 * 25.4, 25.4, 2.0 * 25.4]);
    assert_eq!(inch.aim_pupil.compress, [0.1, -0.2]);
    // マルチコンフィグの行のずれも mm に（表と構成を選んだ読込）、圧縮はそのまま
    let txt = (base.clone() + mce).replacen("UNIT MM", "UNIT IN", 1);
    let inch2 = build(&txt);
    let rows = &inch2.configs().unwrap().rows;
    assert_eq!(rows[0].values, vec![0.5 * 25.4, 0.75 * 25.4]);
    assert_eq!(rows[1].values, vec![-0.2, -0.3]);
    let d = zmx::build(
        &zmx::parse_text(&txt).unwrap(),
        &zmx::LoadOptions {
            cfg: 2,
            ..Default::default()
        },
        &[],
        None,
    )
    .unwrap();
    assert_eq!(d.aim_pupil.shift[0], 0.75 * 25.4);
    assert_eq!(d.aim_pupil.compress[1], -0.3);
}

/// 座標の戻り（SCBD 3 戻し方 戻り先の面、MCE の CROR・CRSR）: 戻した後の面が戻り先の面の座標系にそろう
#[test]
fn coordinate_return() {
    let sys = |ret: &str, t4: f64, mce: &str| {
        format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 2\n  TYPE COORDBRK\n  PARM 1 0.5\n  PARM 2 -1\n  PARM 3 10\n  PARM 4 -5\n  PARM 5 20\n  PARM 6 0\n  DISZ 20\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n\
SURF 4\n  TYPE COORDBRK\n{ret}  DISZ {t4}\n\
SURF 5\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 30\n\
SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n{mce}"
        )
    };
    let fr = |s: &System, j: usize| s.frames().surf[j].unwrap();
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let same_r = |s: &System| {
        let (a, b) = (fr(s, 1).r, fr(s, 5).r);
        (0..3).all(|i| (0..3).all(|k| close(a[i][k], b[i][k])))
    };
    // 面 1 の座標系で見た面 5 の原点
    let local = |s: &System| {
        let (f1, f5) = (fr(s, 1), fr(s, 5));
        let d = [f5.o[0] - f1.o[0], f5.o[1] - f1.o[1], f5.o[2] - f1.o[2]];
        [0, 1, 2].map(|i| (0..3).map(|k| f1.r[k][i] * d[k]).sum::<f64>())
    };
    // XYZ: 次の面は面 1 の頂点
    let s = build(&sys("  SCBD 3 3 1\n", 0.0, ""));
    assert!(s.import_notes.is_empty(), "{:?}", s.import_notes);
    assert!(same_r(&s));
    assert!(local(&s).iter().all(|&v| close(v, 0.0)), "{:?}", local(&s));
    // 前の面を変えても求め直す
    let moved = s
        .with_params(&[
            (s.param("3.t").unwrap(), 9.0),
            (s.param("2.tx").unwrap(), -25.0),
        ])
        .unwrap();
    assert!(
        local(&moved).iter().all(|&v| close(v, 0.0)),
        "{:?}",
        local(&moved)
    );
    assert!(!close(moved.surfaces[4].t, s.surfaces[4].t));
    // XY: 厚さは戻した向きの z に当てる
    let s = build(&sys("  SCBD 3 2 1\n", 7.0, ""));
    assert!(same_r(&s));
    let p = local(&s);
    assert!(close(p[0], 0.0) && close(p[1], 0.0), "{p:?}");
    assert!(!close(p[2], 0.0));
    // Only: 向きだけ
    let s = build(&sys("  SCBD 3 1 1\n", 7.0, ""));
    assert!(same_r(&s));
    assert!(!close(local(&s)[1], 0.0));
    // 書いて読み直す（求めた傾き・偏心・厚さも書く）
    let s = build(&sys("  SCBD 3 3 1\n", 0.0, ""));
    let w = zmx_write::write(&s).unwrap();
    assert!(w.contains("SCBD 3 3 1"), "{w}");
    let back = build(&w);
    assert_eq!(back.surfaces[4].coord_return, s.surfaces[4].coord_return);
    assert!(close(back.surfaces[4].t, s.surfaces[4].t));
    // 標準面の行は使わない（OpticStudio と同じ）
    let plain = sys("", 0.0, "").replace(
        "SURF 5\n  TYPE STANDARD\n",
        "SURF 5\n  TYPE STANDARD\n  SCBD 3 3 1\n",
    );
    assert!(build(&plain).surfaces[5].coord_return.is_none());
    // マルチコンフィグ: 構成 2 は戻さない、構成 3 は面 3 へ
    let mce = "MNUM 3 1\n\
CROR 4 1 3 0 0 0 1 1 0 0 0 \"\" 0\nCROR 4 2 0 0 0 0 1 1 0 0 0 \"\" 0\nCROR 4 3 3 0 0 0 1 1 0 0 0 \"\" 0\n\
CRSR 4 1 1 0 0 0 1 1 0 0 0 \"\" 0\nCRSR 4 2 1 0 0 0 1 1 0 0 0 \"\" 0\nCRSR 4 3 3 0 0 0 1 1 0 0 0 \"\" 0\n";
    let s = build(&sys("  SCBD 3 3 1\n", 0.0, mce));
    assert!(s.import_notes.is_empty(), "{:?}", s.import_notes);
    let names: Vec<String> = s
        .configs()
        .unwrap()
        .rows
        .iter()
        .map(|r| r.param.name())
        .collect();
    assert_eq!(names, ["4.cror", "4.crsr"]);
    assert!(local(&s).iter().all(|&v| close(v, 0.0)));
    let c3 = s.config(3).unwrap();
    let (f3, f5) = (fr(&c3, 3), fr(&c3, 5));
    assert!((0..3).all(|i| close(f3.o[i], f5.o[i])), "{f3:?} {f5:?}");
    let back = build(&zmx_write::write(&s).unwrap());
    assert_eq!(back.configs(), s.configs());
}

/// 系の入射偏光（POLS 偏光なし Jx Jy X の位相 Y の位相 変換 方法、MCE の GPIU・GPJX・GPJY・GPPX・GPPY。OpticStudio 2026 R1.01
/// で実測）を読み書きする。既定（POLS 1 0 1 0 0 1 0）は書かない
#[test]
fn input_polarization() {
    let base = lens("  TYPE STANDARD\n  CURV 0.01\n");
    let s = build(&base.replace("PWAV 1\n", "PWAV 1\nPOLS 0 1 1 0 90 1 0\n"));
    assert!(s.import_notes.is_empty(), "{:?}", s.import_notes);
    let ip = s.input_pol;
    assert!(!ip.unpolarized);
    assert_eq!(
        [ip.jx, ip.jy, ip.phase_x, ip.phase_y],
        [1.0, 1.0, 0.0, 90.0]
    );
    let w = zmx_write::write(&s).unwrap();
    assert!(w.contains("POLS 0 1 1 0 90 1 0"), "{w}");
    assert_eq!(build(&w).input_pol, ip);
    // 既定は書かない・読んで既定
    let d = build(&base.replace("PWAV 1\n", "PWAV 1\nPOLS 1 0 1 0 0 1 0\n"));
    assert!(d.input_pol.is_default() && d.import_notes.is_empty());
    assert!(!zmx_write::write(&d).unwrap().contains("POLS"));
    // 基底の決め方が既定でなければ注意
    let n = build(&base.replace("PWAV 1\n", "PWAV 1\nPOLS 0 1 0 0 0 1 2\n"));
    assert!(
        n.import_notes.iter().any(|x| x.contains("POLS")),
        "{:?}",
        n.import_notes
    );
    // マルチコンフィグ: 構成 2 は偏光なし
    let mce = "MNUM 2 1\n\
GPIU 0 1 0 0 0 0 1 1 0 0 0 \"\" 0\nGPIU 0 2 1 0 0 0 1 1 0 0 0 \"\" 0\n\
GPJX 0 1 1 0 0 0 1 1 0 0 0 \"\" 0\nGPJX 0 2 0.5 0 0 0 1 1 0 0 0 \"\" 0\n";
    let s = build(&(base.replace("PWAV 1\n", "PWAV 1\nPOLS 0 1 1 0 90 1 0\n") + mce));
    assert!(s.import_notes.is_empty(), "{:?}", s.import_notes);
    let names: Vec<String> = s
        .configs()
        .unwrap()
        .rows
        .iter()
        .map(|r| r.param.name())
        .collect();
    assert_eq!(names, ["polun", "poljx"]);
    let c2 = s.config(2).unwrap();
    assert!(c2.input_pol.unpolarized && c2.input_pol.jx == 0.5);
    assert_eq!(c2.input_pol.phase_y, 90.0);
    let back = build(&zmx_write::write(&s).unwrap());
    assert_eq!(back.configs(), s.configs());
    assert_eq!(back.input_pol, s.input_pol);
}

/// ガラス置換のテンプレート（GSTD 使う 上限 6 つ 値の無いガラスを除く 状態 4 つ 確かめる 6 つ。OpticStudio 2026 R1.01 で 1 欄ずつ
/// 実測）を読み書きする。既定（GSTD 0 100 100 100 100 100 100 0 1 1 0 0 1 1 1 1 1 1）は書かない
#[test]
fn glass_substitution_template() {
    let base = lens("  TYPE STANDARD\n  CURV 0.01\n");
    let line = "GSTD 1 2 3 0 2 2 2 1 1 0 0 1 1 1 1 0 1 1";
    let s = build(&base.replace("PWAV 1\n", &format!("PWAV 1\n{line}\n")));
    assert!(s.import_notes.is_empty(), "{:?}", s.import_notes);
    let t = s.glass_template;
    assert!(t.enabled && t.exclude_incomplete);
    assert_eq!(t.max, [2.0, 3.0, 0.0, 2.0, 2.0, 2.0]);
    assert_eq!(t.status, [true, false, false, true]);
    assert_eq!(t.check, [true, true, true, false, true, true]);
    let w = zmx_write::write(&s).unwrap();
    assert!(w.contains(line), "{w}");
    assert_eq!(build(&w).glass_template, t);
    let d = build(&base.replace(
        "PWAV 1\n",
        "PWAV 1\nGSTD 0 100 100 100 100 100 100 0 1 1 0 0 1 1 1 1 1 1\n",
    ));
    assert!(d.glass_template.is_default() && d.import_notes.is_empty());
    assert!(!zmx_write::write(&d).unwrap().contains("GSTD"));
}

/// 数でない視野の値は、行の名前を示して断る（黙って 0 にしない）
#[test]
fn field_values_that_are_not_numbers_are_refused() {
    for (key, line) in [("YFLN", "YFLN 0 2 5"), ("FWGN", "FWGN 1 1 1")] {
        let bad = lens("  TYPE STANDARD\n  CURV 0.02\n").replace(line, &format!("{key} 0 1x 5"));
        let raw = zmx::parse_text(&bad).unwrap();
        let e = zmx::build(&raw, &Default::default(), &[], None).unwrap_err();
        assert!(e.to_string().contains(&format!("{key}: ")), "{e}");
    }
}

/// 自動の機械半径（OpticStudio が保存したファイルの `MEMA 値 0`）: 自由曲面は自分の縁、標準面・非球面は、ガラスでつながる面のうち
/// 自由曲面を除いた面の最大。読んだ系の値と書き出しの行が元のファイルと合う
#[test]
fn automatic_mechanical_semi_diameters_match_opticstudio() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let mema = |txt: &str| -> Vec<f64> {
        txt.lines()
            .filter_map(|l| l.trim().strip_prefix("MEMA "))
            .map(|l| l.split(' ').next().unwrap().parse().unwrap())
            .collect()
    };
    let opt = zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("glass")],
        fixed_semi: true,
        ..Default::default()
    };
    for name in ["A0", "E0", "Z0", "Z1", "Z3", "Z4", "G0", "G2"] {
        let path = root.join(format!("refs/{name}/system.zmx"));
        let want = mema(&lensbench_core::glass::read_text(&path).unwrap());
        let s = zmx::load_with(&path, &opt).unwrap();
        let got = mema(&zmx_write::write(&s).unwrap());
        assert_eq!(want.len(), got.len(), "{name}");
        for j in 1..s.image() {
            for v in [got[j], s.mech_radius(j)] {
                assert!((v - want[j]).abs() < 1e-12, "{name} {j}: {v} {}", want[j]);
            }
        }
    }
}
