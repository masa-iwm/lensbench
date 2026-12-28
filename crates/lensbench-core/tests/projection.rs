//! 射影方式（システムの設定 `projection`）と視野の近軸像高: 同じ射影の理想レンズで実像高が視野の値になることと、同じ主光線の
//! 角度の視野の系と一致すること

use lensbench_core::plugin::{Config, Value};
use lensbench_core::projection::Projection;
use lensbench_core::seidel;
use lensbench_core::surface::SurfType;
use lensbench_core::system::{Field, FieldKind, FieldType};
use lensbench_core::usersurf::UserSurf;
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx;

fn read(json: &str) -> Projection {
    serde_json::from_str(json).unwrap()
}

/// tan のほかの全部の方式と、`ideal_mapping`（f 50）の同じ関係の設定
fn all() -> Vec<(Projection, Vec<(&'static str, Value)>)> {
    let s = |m: &str| ("mapping", Value::Str(m.into()));
    let deg = vec![0.0, 20.0, 50.0, 80.0, 120.0];
    let ratio = [0.0, 0.35, 0.86, 1.3, 1.8];
    vec![
        (Projection::Theta, vec![s("theta")]),
        (Projection::Sin, vec![s("sin")]),
        (Projection::Equisolid, vec![s("equisolid")]),
        (Projection::Stereographic, vec![s("stereographic")]),
        (
            Projection::Poly(vec![-0.05, 0.002]),
            vec![s("poly"), ("coef", Value::Nums(vec![-0.05, 0.002]))],
        ),
        (
            read(
                r#"{"table": {"theta_deg": [0, 20, 50, 80, 120], "ratio": [0, 0.35, 0.86, 1.3, 1.8]}}"#,
            ),
            vec![
                s("table"),
                ("theta_deg", Value::Nums(deg)),
                (
                    "height",
                    Value::Nums(ratio.iter().map(|r| r * 50.0).collect()),
                ),
            ],
        ),
    ]
}

/// 薄い理想レンズ（焦点距離 f）と像面
fn thin(f: f64) -> System {
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 1 1 0 0 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE PARAXIAL\n  PARM 1 {f}\n  PARM 2 1\n  DISZ {f}\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    zmx::build(
        &zmx::parse_text(&t).unwrap(),
        &Default::default(),
        &[],
        None,
    )
    .unwrap()
}

/// 離れた絞りと単レンズ（物体の距離 obj、像空間に水）
fn singlet(obj: &str) -> System {
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 2\nFTYP 0 0 1 1 0 0 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ {obj}\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 4\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.01\n  DISZ 5\n  GLAS ___BLANK 1 0 1.6 0 0 0 0 0 0 0\n\
SURF 3\n  TYPE STANDARD\n  CURV -0.04\n  DISZ 40\n  GLAS ___BLANK 1 0 1.33 0 0 0 0 0 0 0\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    zmx::build(
        &zmx::parse_text(&t).unwrap(),
        &Default::default(),
        &[],
        None,
    )
    .unwrap()
}

fn with(s: &System, p: &Projection, t: FieldType, xy: &[[f64; 2]]) -> System {
    let mut s = s.clone();
    s.edit_raw(|r| {
        r.projection = p.clone();
        r.field_type = t;
        r.fields = xy.iter().map(|q| Field::xy(q[0], q[1])).collect();
        Ok(())
    })
    .unwrap();
    s
}

fn chief(s: &System, f: usize) -> [f64; 6] {
    let t = s.try_trace(FieldSel::Index(f), &[0.0], &[0.0], None, None, false);
    let r = &t.unwrap().rays[0];
    assert!(r.status.surf().is_none(), "field {f} stopped");
    [r.xyz[0], r.xyz[1], r.xyz[2], r.lmn[0], r.lmn[1], r.lmn[2]]
}

fn near(a: &[f64], b: &[f64], tol: f64, what: &str) {
    assert_eq!(a.len(), b.len());
    assert!(
        a.iter().zip(b).all(|(a, b)| (a - b).abs() <= tol),
        "{what}: {a:?} {b:?}"
    );
}

/// 同じ射影の理想レンズでは、実光線の像高が視野の値（斜めの視野も半径で換算）
#[test]
fn the_ideal_lens_of_a_projection_puts_the_field_at_its_value() {
    let fields = [[0.0, 0.0], [0.0, 30.0], [-18.0, 24.0], [44.0, -5.0]];
    for (p, cfg) in all() {
        let mut lens = thin(50.0);
        let mut c: Config = cfg
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        c.insert("f".into(), Value::Num(50.0));
        lens.edit_raw(|r| {
            r.surfaces[1].set_type(SurfType::User);
            *r.surfaces[1].user_mut().unwrap() = Some(UserSurf::new("ideal_mapping", c).unwrap());
            Ok(())
        })
        .unwrap();
        // 表の h/f の傾きが 1 でなければ、近軸の焦点距離は表の傾き。f を合わせて比べる
        let k = lens.paraxial().chief_parimage_per_unit / 50.0;
        let scaled = fields.map(|q| q.map(|a| a * k));
        let s = with(&lens, &p, FieldType::ParH, &scaled);
        for (i, q) in fields.iter().enumerate() {
            let c = chief(&s, i);
            near(&c[..2], q, 1e-9, p.formula());
        }
    }
}

/// 近軸像高の視野と、同じ主光線の角度の視野が一致する（無限遠・有限の物体、像空間が水、f が負、f θ などは 90° も超える）
#[test]
fn projected_heights_are_the_same_chief_rays_as_angles() {
    let systems = [
        (thin(50.0), true),
        (thin(-50.0), true),
        (singlet("INFINITY"), false),
        (singlet("120"), false),
        (singlet("15"), false),
    ];
    for (k, (base, thin)) in systems.iter().enumerate() {
        for (p, _) in all() {
            let what = format!("{} system {k}", p.formula());
            let f = base.image_height_per_slope();
            for th in [0.0f64, 0.2, 0.5, 1.2, 2.0] {
                if th > 0.6 && !thin {
                    continue;
                }
                let Some(g) = p.ratio(th) else {
                    assert!(th > p.max_angle(), "{what} {th}");
                    continue;
                };
                // 方位 (0.6, 0.8)
                let h = [0.6 * f * g, 0.8 * f * g];
                let s = with(base, &p, FieldType::ParH, &[h]);
                let v = s.field_in_kinds(h[0], h[1]);
                let a = v.of(FieldKind::Angle).unwrap();
                let r = with(base, &p, FieldType::Angle, &[a]);
                // 向きの半径の角が θ
                let (x, y) = s.hxhy(0);
                match s.object_spec(x, y).unwrap() {
                    lensbench_core::system::ObjSpec::Dir(d) => {
                        assert!((d[0].hypot(d[1]).atan2(d[2]) - th).abs() < 1e-12, "{what}");
                    }
                    lensbench_core::system::ObjSpec::Point(q) => {
                        let l = -(s.surfaces[0].t + s.paraxial().enpp);
                        assert!(
                            (q[0].hypot(q[1]) / l.abs() - th.tan()).abs() < 1e-12,
                            "{what}"
                        );
                    }
                }
                let back = r.field_in_kinds(a[0], a[1]);
                let q = back.of(FieldKind::ParaxialImageHeight).unwrap();
                near(&q, &h, 1e-9, &what);
                if th < 1.5 {
                    near(&chief(&s, 0), &chief(&r, 0), 1e-9, &what);
                }
                let pimh = |s: &System| lensbench_core::report::system_data(s).pimh;
                let want = (f * g).abs();
                near(&[pimh(&s), pimh(&r)], &[want, want], 1e-9, &what);
            }
        }
    }
}

/// 近軸主光線を使う値（ザイデル係数・近軸主光線の像の高さ・歪曲・グリッド歪曲の格子）は、同じ主光線の角度の視野と同じ
#[test]
fn seidel_and_distortion_do_not_depend_on_how_the_field_is_written() {
    for base in [singlet("INFINITY"), singlet("120")] {
        for (p, _) in all() {
            let f = base.image_height_per_slope();
            let h = f * p.ratio(0.4).unwrap();
            let s = with(&base, &p, FieldType::ParH, &[[0.0, 0.0], [0.0, h]]);
            let a = with(
                &base,
                &Projection::Tan,
                FieldType::Angle,
                &[[0.0, 0.0], [0.0, 0.4f64.to_degrees()]],
            );
            let sign = f.signum();
            let (x, y) = (seidel::chief_scale(&s), seidel::chief_scale(&a));
            near(&[x * sign], &[y * sign], 1e-10, p.formula());
            let (sa, sb) = (
                seidel::seidel(&s, 0).unwrap(),
                seidel::seidel(&a, 0).unwrap(),
            );
            near(&sa.at(0), &sb.at(0), 1e-12, p.formula());
            let dist = |s: &System| {
                let (d, pct) = seidel::distortion_at(s, 0, (0.0, 1.0), None).unwrap();
                [d, pct]
            };
            near(&dist(&s), &dist(&a), 1e-8, p.formula());
            let grid = |s: &System| {
                let r = seidel::distortion_ref(s, 0, None).unwrap();
                let g = seidel::grid_field(s, 1.0, -0.5).unwrap();
                let (q, i) = seidel::distortion_points(s, 0, g, &r).unwrap();
                [q[0], q[1], i[0], i[1]]
            };
            // 像の高さが負の系では、格子の向きが視野の向きに合わせて裏返る
            near(&grid(&s).map(|v| v * sign), &grid(&a), 1e-8, p.formula());
        }
    }
}

/// 実像高の視野のザイデル係数は、値を射影方式の理想の像高とみなす（f tan θ で近軸像高とみなすのと同じ）。主光線は実像高のまま
#[test]
fn real_image_heights_take_the_paraxial_chief_ray_of_the_projection() {
    let base = singlet("INFINITY");
    for (p, _) in all() {
        let h = base.image_height_per_slope() * p.ratio(0.4).unwrap();
        let real = with(&base, &p, FieldType::RealH, &[[0.0, h]]);
        let ideal = with(&base, &p, FieldType::ParH, &[[0.0, h]]);
        let k = seidel::chief_scale(&real);
        near(&[k], &[seidel::chief_scale(&ideal)], 1e-12, p.formula());
        assert!((k.abs() - 0.4f64.tan()).abs() < 1e-10, "{}", p.formula());
        near(&chief(&real, 0)[..2], &[0.0, h], 1e-6, p.formula());
    }
}

/// 90° 以上の視野に近軸主光線は無い
#[test]
fn a_projected_field_beyond_90_degrees_has_no_paraxial_chief_ray() {
    let s = with(
        &thin(10.0),
        &Projection::Theta,
        FieldType::ParH,
        &[[0.0, 17.0]],
    );
    assert!(seidel::chief_scale(&s).is_nan());
    let e = s.height_chief_scale(17.0).unwrap_err().to_string();
    assert!(e.contains("below 90 degrees"), "{e}");
    let v = s.field_in_kinds(0.0, 17.0);
    near(
        &v.angle.unwrap(),
        &[0.0, 1.7f64.to_degrees()],
        1e-10,
        "angle",
    );
}

#[test]
fn heights_the_projection_cannot_reach_are_refused_with_the_limit() {
    let s = with(
        &thin(10.0),
        &Projection::Sin,
        FieldType::ParH,
        &[[0.0, 10.5]],
    );
    let e = s.object_spec(0.0, 1.0).unwrap_err().to_string();
    assert!(
        e.contains("projection f sin θ reaches at most 10 mm"),
        "{e}"
    );
    // 有限の物体では 90° 以上の画角が無い
    let base = singlet("120");
    let h = base.image_height_per_slope() * 1.7;
    let s = with(&base, &Projection::Theta, FieldType::ParH, &[[0.0, h]]);
    let e = s.object_spec(0.0, 1.0).unwrap_err().to_string();
    assert!(e.contains("must be below 90°"), "{e}");
    // 物体側テレセントリックには画角が無い
    let r = singlet("120").edit_raw(|r| {
        r.aperture = (lensbench_core::system::ApertureKind::Na, 0.01);
        r.telecentric = true;
        r.projection = Projection::Theta;
        Ok(())
    });
    let e = r.unwrap_err().to_string();
    assert!(e.contains("there is no field angle"), "{e}");
}

#[test]
fn the_angle_is_the_inverse_of_the_ratio() {
    let mut l: Vec<Projection> = all().into_iter().map(|(p, _)| p).collect();
    l.push(Projection::Tan);
    for p in l {
        for k in 0..=180 {
            let th = (k as f64).to_radians();
            let Some(r) = p.ratio(th) else {
                assert!(th >= p.max_angle(), "{} {k}", p.formula());
                continue;
            };
            let back = p.angle(r).unwrap();
            // 上限では g′ = 0 の式があり、角度の誤差は √ε まで
            assert!((back - th).abs() < 1e-7, "{} {k}: {back} {th}", p.formula());
        }
        if let Some(m) = p.max_ratio() {
            assert_eq!(p.angle(m * (1.0 + 1e-12)), None, "{}", p.formula());
        }
    }
    // θ − θ³/6 は √2 rad で折り返す
    let p = Projection::Poly(vec![-1.0 / 6.0]);
    assert!((p.max_angle() - 2.0f64.sqrt()).abs() < 1e-12);
    assert_eq!(p.ratio(1.5), None);
}

#[test]
fn the_json_forms_are_read_back_and_checked() {
    for (t, p) in [
        ("\"tan\"", Projection::Tan),
        ("\"stereographic\"", Projection::Stereographic),
        ("{\"poly\":[-0.05]}", Projection::Poly(vec![-0.05])),
    ] {
        assert_eq!(read(t), p);
        assert_eq!(serde_json::to_string(&p).unwrap(), t);
    }
    for (p, _) in all() {
        assert_eq!(read(&serde_json::to_string(&p).unwrap()), p);
        p.check().unwrap();
    }
    for (t, want) in [
        (
            r#"{"table":{"theta_deg":[0,10,20],"ratio":[0,0.2,0.1]}}"#,
            "ascending",
        ),
        (
            r#"{"table":{"theta_deg":[5,10],"ratio":[0,0.2]}}"#,
            "must start at",
        ),
        (r#"{"table":{"theta_deg":[0,190],"ratio":[0,2]}}"#, "180°"),
    ] {
        let e = read(t).check().unwrap_err().to_string();
        assert!(e.contains(want), "{e}");
    }
    let bad = serde_json::from_str::<Projection>(r#"{"table":{"theta_deg":[0],"ratio":[0]}}"#);
    assert!(bad.unwrap_err().to_string().contains("2 or more"));
}
