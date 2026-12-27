//! `lensbench_core::usersurf` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::math::{dot, V3};
use lensbench_core::plugin::{Config, ConfigReader, Value};
use lensbench_core::Result;
use std::sync::Arc;

use lensbench_core::usersurf::*;

fn cfg(kv: &[(&str, Value)]) -> Config {
    kv.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

/// x の向きに光を曲げる面（裏返しの試験用）。`flip` は「x について裏返すと曲げる向きが逆」を設定で表す。
/// `wrong` なら設定をそのまま返す（約束を破る）
struct Prism {
    wrong: bool,
    flips: bool,
}
struct PrismInst(f64);
impl SurfaceInstance for PrismInst {
    fn deflect(&self, _p: V3, k: V3, _: f64, _: f64, _: f64) -> Option<(V3, f64)> {
        let t = [k[0] / k[2].abs() + self.0, k[1] / k[2].abs()];
        let n = (1.0 + t[0] * t[0] + t[1] * t[1]).sqrt();
        Some(([t[0] / n, t[1] / n, k[2].signum() / n], 0.0))
    }
}
impl SurfaceModel for Prism {
    fn name(&self) -> &str {
        "lbtest_prism"
    }
    fn prepare(&self, config: &Config) -> Result<Arc<dyn SurfaceInstance>> {
        Ok(Arc::new(PrismInst(
            ConfigReader::new(config).num("a", 0.0)?,
        )))
    }
    fn flip(&self, config: &Config, how: Flip) -> Result<Option<Config>> {
        if !self.flips {
            return Ok(None);
        }
        let a = ConfigReader::new(config).num("a", 0.0)?;
        let a = if how == Flip::X && !self.wrong { -a } else { a };
        Ok(Some(cfg(&[("a", Value::Num(a))])))
    }
}

/// 裏返しの約束: 同梱の ideal_mapping は守る。曲げる向きを映さないモデルは check_flip で見つかる。
/// flip の無いモデルの面は裏返すと誤り（面とモデルの名前つき）
#[test]
fn flips_follow_the_contract() {
    for m in ["tan", "theta", "sin"] {
        let c = cfg(&[("f", Value::Num(-40.0)), ("mapping", Value::Str(m.into()))]);
        check_flip(&IdealMapping, &c).unwrap();
    }
    let c = cfg(&[("a", Value::Num(0.1))]);
    check_flip(
        &Prism {
            wrong: false,
            flips: true,
        },
        &c,
    )
    .unwrap();
    let e = check_flip(
        &Prism {
            wrong: true,
            flips: true,
        },
        &c,
    )
    .unwrap_err();
    assert!(e.to_string().contains("flipped in x"), "{e}");
    check_flip(
        &Prism {
            wrong: false,
            flips: false,
        },
        &c,
    )
    .unwrap();
    let mut ext = lensbench_core::ext::Ext::default();
    ext.add_surface_model(Arc::new(Prism {
        wrong: false,
        flips: false,
    }));
    lensbench_core::ext::with(Arc::new(ext), || {
        let u = UserSurf::new("lbtest_prism", c.clone()).unwrap();
        let e = u.flipped(Flip::Z).unwrap_err();
        assert!(
            e.to_string().contains("lbtest_prism can't be flipped in z"),
            "{e}"
        );
        let mut s = lensbench_core::surface::Surface::default();
        s.set_type(lensbench_core::surface::SurfType::User);
        *s.user_mut().unwrap() = Some(u.clone());
        let before = s.clone();
        assert!(s.flip_z().is_err());
        assert_eq!(s, before);
    });
}

#[test]
fn tan_matches_the_paraxial_lens() {
    let u = UserSurf::new("ideal_mapping", cfg(&[("f", Value::Num(50.0))])).unwrap();
    for (p, k) in [
        ([1.0, -2.0, 0.0], [0.1, 0.05, 1.0]),
        ([0.0, 3.0, 0.0], [0.0, -0.3, 1.0]),
        ([2.0, 0.5, 0.0], [-0.2, 0.1, -1.0]),
    ] {
        let k = lensbench_core::math::normalize(k);
        let (k2, dl) = u.instance().deflect(p, k, 1.0, 1.0, 0.5).unwrap();
        let (k3, dl3) = lensbench_core::trace::paraxial(50.0, p, k, f64::INFINITY);
        assert_eq!((k2, dl), (k3, dl3));
    }
}

#[test]
fn rays_of_one_direction_meet_at_h_theta_with_equal_path() {
    for (m, h) in [
        ("theta", 50.0 * 0.3),
        ("sin", 50.0 * 0.3f64.sin()),
        ("equisolid", 100.0 * 0.15f64.sin()),
        ("stereographic", 100.0 * 0.15f64.tan()),
    ] {
        let u = UserSurf::new(
            "ideal_mapping",
            cfg(&[("f", Value::Num(50.0)), ("mapping", Value::Str(m.into()))]),
        )
        .unwrap();
        let th: f64 = 0.3;
        let k = [0.0, th.sin(), th.cos()];
        let mut lens = Vec::new();
        for y in [-5.0, -1.0, 0.0, 2.0, 4.0] {
            for x in [-3.0, 0.0, 1.5] {
                let p = [x, y, 0.0];
                let (k2, dl) = u.instance().deflect(p, k, 1.0, 1.0, 0.5).unwrap();
                // 焦点面 z = 50 での位置
                let s = 50.0 / k2[2];
                let q = [x + s * k2[0], y + s * k2[1]];
                assert!(
                    q[0].abs() < 1e-9 && (q[1] - h).abs() < 1e-9,
                    "{m}: {q:?} {h}"
                );
                // 平行光の波面（原点を通る）から P までの光路長 + 位相が一定
                lens.push(dot(k, p) + s + dl);
            }
        }
        let (lo, hi) = lens
            .iter()
            .fold((f64::MAX, f64::MIN), |a, &v| (a.0.min(v), a.1.max(v)));
        assert!(hi - lo < 1e-9, "{m}: {lo} {hi}");
    }
}

/// 位相の、レンズの面の上の傾きは、出る向きと入る向きの面内の成分の差（光路が停留する条件）。焦点距離の正負・写像によらない
#[test]
fn the_phase_slope_is_the_change_of_direction() {
    for f in [50.0, -50.0] {
        for m in ["tan", "theta", "sin", "equisolid", "stereographic"] {
            let c = cfg(&[("f", Value::Num(f)), ("mapping", Value::Str(m.into()))]);
            let u = UserSurf::new("ideal_mapping", c).unwrap();
            for k in [[0.0, 0.3, 1.0], [-0.2, 0.1, 1.0], [0.1, 0.2, -1.0]] {
                let k = lensbench_core::math::normalize(k);
                let at = |x: f64, y: f64| {
                    let p = [x, y, 0.0];
                    u.instance().deflect(p, k, 1.0, 1.0, 0.5).unwrap()
                };
                let h = 1e-3;
                for (x, y) in [(0.0, 0.0), (3.0, -2.0), (-1.0, 4.0)] {
                    let k2 = at(x, y).0;
                    let sx = (at(x + h, y).1 - at(x - h, y).1) / (2.0 * h);
                    let sy = (at(x, y + h).1 - at(x, y - h).1) / (2.0 * h);
                    for (s, d) in [(sx, k2[0] - k[0]), (sy, k2[1] - k[1])] {
                        assert!((s - d).abs() < 1e-9, "f {f} {m} {k:?}: {s} {d}");
                    }
                }
            }
        }
    }
}

#[test]
fn poly_table_and_errors() {
    let poly = UserSurf::new(
        "ideal_mapping",
        cfg(&[
            ("f", Value::Num(20.0)),
            ("mapping", Value::Str("poly".into())),
            ("coef", Value::Nums(vec![-0.1, 0.01])),
        ]),
    )
    .unwrap();
    let th = 0.4f64;
    let (k2, _) = poly
        .instance()
        .deflect([0.0; 3], [0.0, th.sin(), th.cos()], 1.0, 1.0, 0.5)
        .unwrap();
    let want = 20.0 * (th - 0.1 * th.powi(3) + 0.01 * th.powi(5));
    assert!((20.0 * k2[1] / k2[2] - want).abs() < 1e-12);
    assert!((poly.instance().paraxial_power() - 1.0 / 20.0).abs() < 1e-15);
    // 表: f θ を表で与えると theta と同じ（PCHIP は直線を正確に再現）
    let deg: Vec<f64> = (0..=8).map(|i| 10.0 * i as f64).collect();
    let hs: Vec<f64> = deg.iter().map(|d| 20.0 * d.to_radians()).collect();
    let tab = UserSurf::new(
        "ideal_mapping",
        cfg(&[
            ("f", Value::Num(20.0)),
            ("mapping", Value::Str("table".into())),
            ("theta_deg", Value::Nums(deg)),
            ("height", Value::Nums(hs)),
        ]),
    )
    .unwrap();
    let th_ = UserSurf::new(
        "ideal_mapping",
        cfg(&[
            ("f", Value::Num(20.0)),
            ("mapping", Value::Str("theta".into())),
        ]),
    )
    .unwrap();
    let k = [0.0, 0.5f64.sin(), 0.5f64.cos()];
    let a = tab
        .instance()
        .deflect([0.3, 1.0, 0.0], k, 1.0, 1.0, 0.5)
        .unwrap();
    let b = th_
        .instance()
        .deflect([0.3, 1.0, 0.0], k, 1.0, 1.0, 0.5)
        .unwrap();
    assert!((a.0[1] - b.0[1]).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12);
    assert!((tab.instance().paraxial_power() - 1.0 / 20.0).abs() < 1e-12);
    // 表の外（85°）は光線を落とす
    let far = [0.0, 85f64.to_radians().sin(), 85f64.to_radians().cos()];
    assert!(tab
        .instance()
        .deflect([0.0; 3], far, 1.0, 1.0, 0.5)
        .is_none());
    for c in [
        cfg(&[]),
        cfg(&[("f", Value::Num(0.0))]),
        cfg(&[("f", Value::Num(1.0)), ("mapping", Value::Str("x".into()))]),
        cfg(&[("f", Value::Num(1.0)), ("coef", Value::Nums(vec![1.0]))]),
        cfg(&[
            ("f", Value::Num(1.0)),
            ("mapping", Value::Str("table".into())),
            ("theta_deg", Value::Nums(vec![1.0, 2.0])),
            ("height", Value::Nums(vec![0.0, 1.0])),
        ]),
        cfg(&[("f", Value::Num(1.0)), ("g", Value::Num(1.0))]),
    ] {
        assert!(UserSurf::new("ideal_mapping", c.clone()).is_err(), "{c:?}");
    }
    assert!(UserSurf::new("none", cfg(&[])).is_err());
}
