//! 有限距離の物体・角度の視野の系（B3）の歪曲とザイデル係数を OpticStudio 26.1.1 の実測（tests/refs/B3/dist_os.json）と比べる。
//! 前は近軸主光線の倍率に物体距離が掛からず、グリッド歪曲・像面湾曲の歪曲が 2 万 %、ザイデル係数が桁で小さく出ていた

use crate::common::root;
use lensbench_analysis::Analyses;
use lensbench_core::projection::Projection;
use lensbench_core::seidel;
use lensbench_core::system::{FieldSel, FieldType};
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};
use serde_json::{json, Value};

fn load() -> System {
    zmx::load_with(
        &root().join("tests/refs/B3/system.zmx"),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap()
}

fn os() -> Value {
    let p = root().join("tests/refs/B3/dist_os.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn run(s: &System, name: &str, p: Value) -> Value {
    let cx = lensbench_analysis::Cx::new(s);
    Analyses::builtin()
        .get(name)
        .unwrap()
        .run_json(&cx, &p)
        .unwrap()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} vs {b} (tol {tol})");
}

/// 主波長（0 から数えて 1）
const W: usize = 1;

#[test]
fn grid_distortion() {
    let (s, o) = (load(), os());
    let v = run(&s, "grid-distortion", json!({ "grid": 9 }));
    let pts = v["points"].as_array().unwrap();
    let refs = o["grid"].as_array().unwrap();
    assert_eq!(pts.len(), refs.len());
    for r in refs {
        let what = format!("grid ({}, {})", f(&r["hx"]), f(&r["hy"]));
        // 格子の点の並びは OpticStudio と違うので、視野で引く
        let p = pts
            .iter()
            .find(|p| {
                (f(&p["hx"]) - f(&r["hx"])).abs() < 1e-12
                    && (f(&p["hy"]) - f(&r["hy"])).abs() < 1e-12
            })
            .unwrap_or_else(|| panic!("{what}: no point"));
        for k in 0..2 {
            near(f(&p["ideal"][k]), f(&r["ideal"][k]), 1e-9, &what);
            near(f(&p["real"][k]), f(&r["real"][k]), 1e-9, &what);
        }
        near(f(&p["distortion"]), f(&r["distortion"]), 1e-8, &what);
    }
    // 軸上の基準の A・D（OpticStudio の ABCD）
    let r = seidel::distortion_ref(&s, &Projection::Tan, W, None).unwrap();
    near(r.j[0][0], f(&o["abcd_axis"][0]), 1e-8, "ABCD A");
    near(r.j[1][1], f(&o["abcd_axis"][3]), 1e-8, "ABCD D");
}

#[test]
fn distortion_operands_and_field_curvature() {
    let (s, o) = (load(), os());
    // DISG の基準の視野の番号（1 は軸上）の正規化視野。視野は (0, 0)・(0, 5)・(0, 8)・(3, 3) 度
    let ref_field = |k: u64| match k {
        1 => None,
        2 => Some((0.0, 5.0 / 8.0)),
        _ => unreachable!(),
    };
    for d in o["disg"].as_array().unwrap() {
        let h = (f(&d["hx"]), f(&d["hy"]));
        let r = ref_field(d["ref_field"].as_u64().unwrap());
        let (_, pct) = seidel::distortion_at(&s, &Projection::Tan, W, h, r).unwrap();
        // 視野 2 を基準にした x の向きの微分（ABCD の A）は OpticStudio と相対 7e-8 違う（差分の刻みの違いとみる。
        // D と軸上の基準は 1e-10 で合う）ので、x の成分のある点は 1e-5 % まで。視野 2 を基準にした y だけの点も、
        // 基準の微分を主光線の位置の中心差分（刻み 1e-5·t）で求めるので、主光線の位置の丸めが差分で増え、% で 1e-8
        // ほどゆれる（エイミングの差分の刻みを変えると最後の反復の丸めが変わって 1.5e-9 動いた）。そこは 1e-8 % まで
        let tol = if r.is_some() && h.0 != 0.0 {
            1e-5
        } else if r.is_some() {
            1e-8
        } else {
            1e-9
        };
        near(pct, f(&d["value"]), tol, &format!("DISG {r:?} {h:?}"));
    }
    near(
        seidel::distortion_max(&s, &Projection::Tan, W, (0.0, 1.0), false).unwrap(),
        f(&o["dimx_pct"]),
        1e-9,
        "DIMX %",
    );
    near(
        seidel::distortion_max(&s, &Projection::Tan, W, (0.0, 1.0), true).unwrap(),
        f(&o["dimx_abs"]),
        1e-10,
        "DIMX mm",
    );
    let (da, dp) = seidel::ftheta_distortion(&s, W).unwrap();
    near(da, f(&o["disc_abs"]), 1e-10, "DISC mm");
    near(dp, f(&o["disc_pct"]), 1e-9, "DISC %");
    let v = run(&s, "field-curvature", json!({ "points": 101 }));
    let wv = &v["waves"][W];
    for (i, r) in o["fc_distortion"]["distortion"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        near(
            f(&wv["distortion"][i]),
            f(r),
            1e-7,
            &format!("field curvature distortion {i}"),
        );
    }
}

#[test]
fn seidel_sums() {
    let (s, o) = (load(), os());
    let z = seidel::seidel(&s, W).unwrap();
    let sum = z.waves(0);
    for (k, key) in ["SPHA", "COMA", "ASTI", "FCUR"].iter().enumerate() {
        near(sum[k], f(&o["seidel_waves_sum"][key]), 1e-6, key);
    }
    for r in o["seidel_waves_surfaces"].as_array().unwrap() {
        let j = r["surface"].as_u64().unwrap() as usize;
        let w = z.waves(j);
        for (k, key) in ["SPHA", "COMA", "ASTI", "FCUR", "DIST"].iter().enumerate() {
            near(w[k], f(&r[key]), 1e-6, &format!("{key} surface {j}"));
        }
    }
}

/// 焦点距離が負の無限遠の系（1 枚目の像を 2 枚目で結び直す。像は正立で、像高の倍率が負）
const REIMAGED: &str = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\n\
FTYP 0 0 2 2 0 0 0\nXFLN 0 0\nYFLN 0 2\nFWGN 1 1\nWAVM 1 0.55 1\nWAVM 2 0.65 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 4\n  GLAS N-BK7 0 0 1.5 40 0 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV -0.02\n  DISZ 110\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.03\n  DISZ 4\n  GLAS N-BK7 0 0 1.5 40 0 0 0 0 0 0\n\
SURF 4\n  TYPE STANDARD\n  CURV -0.03\n  DISZ 70\n\
SURF 5\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";

/// 視野の種類と y の視野の値を入れ替えた系
fn with_fields(s: &System, t: FieldType, ys: &[f64]) -> System {
    let mut s = s.clone();
    s.edit_raw(|rx| {
        for (f, &y) in rx.fields.iter_mut().zip(ys) {
            f.y = y;
        }
        rx.field_type = t;
        Ok(())
    })
    .unwrap();
    s
}

/// 像高の視野の系の歪曲とザイデル係数・近軸の主光線の量は、同じ物点を角度・物体の高さで書いた系と同じ（像が物点と反対側に
/// 出る系）。前は近軸主光線の倍率の符号が落ち、歪曲が −200 %、奇数次の係数と倍率色収差の符号が逆に出ていた
#[test]
fn image_height_fields_agree_with_angle_fields() {
    let b4 = zmx::load_with(
        &root().join("tests/refs/B4/system.zmx"),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap();
    let raw = zmx::parse_text(REIMAGED).unwrap();
    let opt = LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let far = zmx::build(&raw, &opt, &[], None).unwrap();
    for (name, base) in [("finite", b4), ("infinite", far)] {
        let h1 = base.paraxial().chief_parimage_per_unit;
        assert!(h1 < 0.0, "{name}: {h1}");
        let n = base.fields.len();
        let deg: Vec<f64> = (0..n).map(|i| 2.0 * i as f64 / (n - 1) as f64).collect();
        let a = with_fields(&base, FieldType::Angle, &deg);
        // 同じ物点の近軸主光線の倍率と近軸像高。角度と像高で正の向きが逆なら、視野の値は負
        let k: Vec<f64> = deg.iter().map(|&d| a.angle_chief_scale(d)).collect();
        let hs: Vec<f64> = k.iter().map(|k| k * h1).collect();
        let b = with_fields(&base, FieldType::ParH, &hs);
        // 正規化視野 +1 の主光線が、角度の系の +1（物点が同じ）か −1（光軸の反対側）か
        let sign = hs[n - 1].signum();

        let (ra, rb) = (
            seidel::distortion_ref(&a, &Projection::Tan, 0, None).unwrap(),
            seidel::distortion_ref(&b, &Projection::Tan, 0, None).unwrap(),
        );
        assert!(rb.j[0][0] > 0.0, "{name}: {:?} {:?}", ra.j, rb.j);
        for h in [0.35, 0.7, 1.0] {
            // 角度の視野の tan h に比例する点
            let t = (h * 2f64.to_radians().tan()).atan().to_degrees() / 2.0;
            let da = seidel::distortion_at(&a, &Projection::Tan, 0, (0.0, t), None).unwrap();
            let db = seidel::distortion_at(&b, &Projection::Tan, 0, (0.0, h), None).unwrap();
            near(db.0, da.0, 1e-9, &format!("{name} DISG mm {h}"));
            near(db.1, da.1, 1e-7, &format!("{name} DISG % {h}"));
            assert!(db.1.abs() < 10.0, "{name}: {db:?}");
        }
        near(
            seidel::distortion_max(&b, &Projection::Tan, 0, (0.0, 1.0), false).unwrap(),
            seidel::distortion_max(&a, &Projection::Tan, 0, (0.0, 1.0), false).unwrap(),
            1e-6,
            &format!("{name} DIMX"),
        );
        let g = |s: &System| run(s, "grid-distortion", json!({ "grid": 5 }));
        let (ga, gb) = (g(&a), g(&b));
        let (pa, pb) = (
            ga["points"].as_array().unwrap(),
            gb["points"].as_array().unwrap(),
        );
        assert_eq!(pa.len(), pb.len());
        for (x, y) in pa.iter().zip(pb) {
            let what = format!("{name} grid");
            near(f(&y["distortion"]), f(&x["distortion"]), 1e-6, &what);
        }
        let fc = run(&b, "field-curvature", json!({ "points": 3 }));
        assert!(f(&fc["max_distortion"]).abs() < 10.0, "{name}: {fc}");

        // ザイデル係数: 正規化視野 +1 の主光線の値。角度の系と反対側の物点なら、奇数次（コマ・歪曲）の符号だけ裏返る
        let (za, zb) = (
            seidel::seidel(&a, 0).unwrap(),
            seidel::seidel(&b, 0).unwrap(),
        );
        for j in 0..za.surf.len() {
            let (va, vb) = (za.waves(j), zb.waves(j));
            for q in 0..5 {
                let g = if q == 1 || q == 4 { sign } else { 1.0 };
                let tol = 1e-9 * (1.0 + va[q].abs());
                near(vb[q], g * va[q], tol, &format!("{name} S{} {j}", q + 1));
            }
        }
        let (ca, cb) = (
            seidel::chromatic(&a, 0, 0, 1).unwrap(),
            seidel::chromatic(&b, 0, 0, 1).unwrap(),
        );
        for (x, y) in ca.iter().zip(&cb) {
            near(y[0], x[0], 1e-12, &format!("{name} C_L"));
            near(y[1], sign * x[1], 1e-12, &format!("{name} C_T"));
        }
        let (ia, ib) = (seidel::seidel_info(&a, 0), seidel::seidel_info(&b, 0));
        near(ib.invariant, sign * ia.invariant, 1e-12, "invariant");
        // 近軸主光線の像面の高さ（LACL）は、最大の視野の実主光線と同じ側
        let y = seidel::chief_height(&b, 0);
        near(y, sign * seidel::chief_height(&a, 0), 1e-9, "chief height");
        assert!(y > 0.0, "{name}: {y}");
    }
}

/// 実像高の視野と、像面の位置で書いた視野の条件でも、歪曲は同じ主光線を角度の視野で書いた系と同じ（前は、理想の像高を視野の値から
/// 作っていたので 0 % か像面のずれの混ざった値、その後は値なし）。有限の物体（B4）と無限遠の物体（A5・像を結び直す系）
#[test]
fn real_image_height_fields_agree_with_angle_fields() {
    use lensbench_core::system::FieldCond;
    let load = |name: &str| {
        let opt = LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        };
        zmx::load_with(&root().join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap()
    };
    let opt = LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let mut far = zmx::build(&zmx::parse_text(REIMAGED).unwrap(), &opt, &[], None).unwrap();
    far.edit_raw(|rx| {
        rx.fields.push(rx.fields[1]);
        Ok(())
    })
    .unwrap();
    for (name, base, deg) in [
        ("A5", load("A5"), [0.0, 7.0, 12.0]),
        ("B4", load("B4"), [0.0, 1.0, 2.0]),
        ("reimaged", far, [0.0, 1.0, 2.0]),
    ] {
        let a = with_fields(&base, FieldType::Angle, &deg);
        let chief = |s: &System, h: f64| {
            let t = s
                .try_trace(FieldSel::Norm(0.0, h), &[0.0], &[0.0], None, None, false)
                .unwrap();
            t.rays[0].xyz[1]
        };
        let hs: Vec<f64> = deg.iter().map(|d| chief(&a, d / deg[2])).collect();
        let img = FieldType::Solve(FieldCond::Position { surf: a.image() });
        for t in [FieldType::RealH, img] {
            let b = with_fields(&base, t, &hs);
            // 像が倒立しても、正規化視野 +1 は最大の像高の側。角度の系では視野 3 の側
            let sign = hs[2].signum();
            for h in [0.4, 1.0] {
                // 角度の視野 h と同じ像高の点
                let hb = chief(&a, h) / hs[2].abs();
                for (reference, rb) in [
                    (None, None),
                    (
                        Some((0.0, deg[1] / deg[2])),
                        Some((0.0, hs[1] / hs[2].abs())),
                    ),
                ] {
                    let da = seidel::distortion_at(&a, &Projection::Tan, 0, (0.0, h), reference)
                        .unwrap();
                    let db = seidel::distortion_at(&b, &Projection::Tan, 0, (0.0, hb), rb).unwrap();
                    let what = format!("{name} {h} {reference:?}");
                    near(db.0, da.0, 1e-8, &what);
                    near(db.1, da.1, 1e-6, &what);
                    let (ja, jb) = (
                        seidel::distortion_ref(&a, &Projection::Tan, 0, reference)
                            .unwrap()
                            .j,
                        seidel::distortion_ref(&b, &Projection::Tan, 0, rb)
                            .unwrap()
                            .j,
                    );
                    near(jb[1][1], ja[1][1], 1e-6 * ja[1][1].abs(), &what);
                }
            }
            near(
                seidel::distortion_max(&b, &Projection::Tan, 0, (0.0, sign), false).unwrap(),
                seidel::distortion_max(&a, &Projection::Tan, 0, (0.0, 1.0), false).unwrap(),
                1e-6,
                &format!("{name} DIMX"),
            );
            // グリッドは主光線の物体側の角の tan の等間隔なので、点も同じ
            let g = |s: &System| run(s, "grid-distortion", json!({ "grid": 5 }));
            let (ga, gb) = (g(&a), g(&b));
            let (pa, pb) = (
                ga["points"].as_array().unwrap(),
                gb["points"].as_array().unwrap(),
            );
            assert_eq!(pa.len(), pb.len());
            for (x, y) in pa.iter().zip(pb) {
                near(f(&y["distortion"]), f(&x["distortion"]), 1e-6, name);
            }
            let fc = |s: &System| run(s, "field-curvature", json!({ "points": 3 }));
            let (fa, fb) = (fc(&a), fc(&b));
            assert!(
                fb["warnings"].as_array().is_none_or(|w| w.is_empty()),
                "{fb}"
            );
            let last = |v: &Value| {
                f(v["waves"][0]["distortion"]
                    .as_array()
                    .unwrap()
                    .last()
                    .unwrap())
            };
            near(last(&fb), last(&fa), 1e-6, name);
            assert!(last(&fa).abs() > 1e-4, "{name}: {fa}");
        }
    }
}

/// 物体側テレセントリックな有限の物体では入射瞳の中心から見た角が無いので、理想の像高は物体の高さに比例する。
/// 実像高の視野の歪曲は、同じ主光線を物体高で書いた系と同じ
#[test]
fn real_image_height_fields_agree_with_object_heights_when_telecentric() {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let mut base = zmx::load_with(&root().join("tests/refs/B4/system.zmx"), &opt).unwrap();
    base.edit_raw(|rx| {
        rx.telecentric = true;
        rx.aperture = (lensbench_core::system::ApertureKind::Na, 0.01);
        rx.aiming = Default::default();
        Ok(())
    })
    .unwrap();
    let a = with_fields(&base, FieldType::ObjH, &[0.0, 0.5, 1.0]);
    let chief = |h: f64| {
        let t = a
            .try_trace(FieldSel::Norm(0.0, h), &[0.0], &[0.0], None, None, false)
            .unwrap();
        t.rays[0].xyz[1]
    };
    let (half, full) = (chief(0.5), chief(1.0));
    let b = with_fields(&base, FieldType::RealH, &[0.0, half, full]);
    assert!(!seidel::distortion_in_tan(&b));
    for (reference, rb) in [
        (None, None),
        (Some((0.0, 0.5)), Some((0.0, half / full.abs()))),
    ] {
        let da = seidel::distortion_at(&a, &Projection::Tan, 0, (0.0, 1.0), reference).unwrap();
        let db = seidel::distortion_at(&b, &Projection::Tan, 0, (0.0, full.signum()), rb).unwrap();
        near(db.0, da.0, 1e-8, &format!("{reference:?}"));
        near(db.1, da.1, 1e-6, &format!("{reference:?}"));
        assert!(da.1.abs() > 1e-4, "{da:?}");
    }
}
