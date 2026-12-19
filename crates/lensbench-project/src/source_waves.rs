//! 光源のスペクトル（× 検出器の量子効率）から系の波長と重みを作る（serve の `waves_from_source`、GUI の系の設定の
//! 「光源から」）。作った後は普通の波長と重みで、光源・センサを変えても付いていかない（作り直す）。
//!
//! 重みは検出器があれば電子の数（スペクトルのパワー × QE × λ。QE は光子あたりなので、同じパワーなら波長の長い光ほど
//! 光子が多い）、無ければスペクトルのパワーに比例する。分布の両端 0.1 % ずつを除いた範囲を同じ幅の区間に分け、
//! 区間ごとに重みの積分を重み、重心を波長にする。重みは最大を 1 にそろえる

use crate::light::{Sensor, Spectrum};
use crate::Wave;

/// 作った波長と重み
#[derive(Debug, Clone, PartialEq)]
pub struct SourceWaves {
    /// 波長と重み（波長の順、重みの最大は 1）
    pub waves: Vec<Wave>,
    /// 主波長の番号（1 始まり。重みの最も大きい波長）
    pub primary: usize,
    /// 作り方の注意（QE の表の範囲で切った・空の区間を除いた）
    pub notes: Vec<String>,
}

/// 作れる波長の数の上限
pub const MAX_WAVES: usize = 24;

/// 両端で除く分布の割合（片側）
const TAIL: f64 = 1e-3;
/// 範囲を見つける格子の点の数
const GRID: usize = 4000;
/// 区間ごとの積分の点の数
const SUB: usize = 400;

/// スペクトル s と検出器のセンサ sensor（無ければ光源のパワーのまま）から count 個の波長と重み
pub fn source_waves(
    s: &Spectrum,
    sensor: Option<&Sensor>,
    count: usize,
) -> Result<SourceWaves, String> {
    if !(1..=MAX_WAVES).contains(&count) {
        return Err(format!("count {count} (1 to {MAX_WAVES})"));
    }
    s.check()?;
    let mut notes: Vec<String> = s.note().into_iter().collect();
    notes.extend(sensor.and_then(Sensor::no_qe_note));
    if let Spectrum::Nominal { center_um, .. } = s {
        // 1 本の線（幅が分からない）はその波長 1 つ。QE が 0 なら光が無い
        if let Some(x) = sensor {
            if x.qe_at(*center_um).map_err(|e| e.to_string())? <= 0.0 {
                return Err(zero(true));
            }
        }
        return Ok(SourceWaves {
            waves: vec![Wave::um(round_um(*center_um))],
            primary: 1,
            notes,
        });
    }
    let (mut lo, mut hi) = match s {
        // ±2 FWHM（±4.7 σ）の外は分布の 1e-6 より小さい
        Spectrum::Gaussian { center_um, fwhm_um } => (
            (center_um - 2.0 * fwhm_um).max(center_um * 1e-3),
            center_um + 2.0 * fwhm_um,
        ),
        Spectrum::Table(t) => (t[0][0], t[t.len() - 1][0]),
        Spectrum::Nominal { .. } => unreachable!("handled above"),
    };
    if let Some((a, b)) = sensor.and_then(|x| x.qe.as_ref()?.table_range()) {
        if b < lo || a > hi {
            return Err(format!(
                "the spectrum ({lo}–{hi} µm) is outside the sensor qe table ({a}–{b} µm)"
            ));
        }
        if a > lo || b < hi {
            // 表の外の波長は QE が分からない（解析も表の外は誤りにする）
            lo = lo.max(a);
            hi = hi.min(b);
            let (a, b) = (round_um(lo), round_um(hi));
            notes.push(format!(
                "the spectrum is cut to the sensor qe table ({a}–{b} µm)"
            ));
        }
    }
    let f = |l: f64| -> Result<f64, String> {
        let p = s.at(l);
        Ok(match sensor {
            Some(x) => p * x.qe_at(l).map_err(|e| e.to_string())? * l,
            None => p,
        })
    };
    if hi - lo <= 0.0 {
        // 表 1 行など幅の無いスペクトル
        if f(lo)? <= 0.0 {
            return Err(zero(sensor.is_some()));
        }
        return Ok(SourceWaves {
            waves: vec![Wave::um(round_um(lo))],
            primary: 1,
            notes,
        });
    }
    // 格子の台形の累積から、両端 TAIL を除いた範囲
    let h = (hi - lo) / GRID as f64;
    let ys = (0..=GRID)
        .map(|i| f(lo + h * i as f64))
        .collect::<Result<Vec<_>, _>>()?;
    let mut cum = vec![0.0; GRID + 1];
    for i in 1..=GRID {
        cum[i] = cum[i - 1] + 0.5 * h * (ys[i - 1] + ys[i]);
    }
    let total = cum[GRID];
    if !(total > 0.0 && total.is_finite()) {
        return Err(zero(sensor.is_some()));
    }
    let at = |c: f64| -> f64 {
        let i = cum.partition_point(|&x| x < c).clamp(1, GRID);
        let (c0, c1) = (cum[i - 1], cum[i]);
        let t = if c1 > c0 { (c - c0) / (c1 - c0) } else { 0.0 };
        lo + h * ((i - 1) as f64 + t)
    };
    let (a, b) = (at(TAIL * total), at((1.0 - TAIL) * total));
    // 同じ幅の区間ごとの重み（積分）と重心
    let w = (b - a) / count as f64;
    let mut bins = Vec::with_capacity(count);
    for k in 0..count {
        let x0 = a + w * k as f64;
        let d = w / SUB as f64;
        let (mut m0, mut m1) = (0.0, 0.0);
        for j in 0..SUB {
            let l = x0 + d * (j as f64 + 0.5);
            let y = f(l)?;
            m0 += y * d;
            m1 += y * l * d;
        }
        bins.push((m0, if m0 > 0.0 { m1 / m0 } else { x0 + 0.5 * w }));
    }
    let max = bins.iter().map(|b| b.0).fold(0.0, f64::max);
    let mut waves = Vec::with_capacity(count);
    let mut empty = 0;
    for (m0, l) in bins {
        let weight = round_weight(m0 / max);
        if weight > 0.0 {
            waves.push(Wave {
                um: round_um(l),
                weight,
            });
        } else {
            empty += 1;
        }
    }
    if empty > 0 {
        notes.push(format!(
            "{empty} of {count} wavelength intervals carry (almost) no light and are left out"
        ));
    }
    let primary = waves.iter().enumerate().fold(0, |best, (i, x)| {
        if x.weight > waves[best].weight {
            i
        } else {
            best
        }
    }) + 1;
    Ok(SourceWaves {
        waves,
        primary,
        notes,
    })
}

fn zero(qe: bool) -> String {
    if qe {
        "the source spectrum times the sensor qe is zero everywhere".into()
    } else {
        "the source spectrum is zero everywhere".into()
    }
}

/// 波長は 0.01 nm に丸める
fn round_um(l: f64) -> f64 {
    (l * 1e5).round() / 1e5
}

/// 重みは小数 4 桁に丸める（1e-4 より小さい重みは 0）
fn round_weight(w: f64) -> f64 {
    (w * 1e4).round() / 1e4
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light::Qe;

    fn sensor(qe: Qe) -> Sensor {
        serde_json::from_value(serde_json::json!({
            "pixel_um": 5.0, "pixels": [10, 10], "qe": qe
        }))
        .unwrap()
    }

    #[test]
    fn no_qe_sensor_weighs_by_power_times_lambda_and_is_noted() {
        // QE の無いセンサは QE = 1: 重みはパワー × λ（光子の数）で、注意が必ず出る
        let s = Spectrum::Table(vec![[0.5, 1.0], [0.7, 1.0]]);
        let no_qe: Sensor =
            serde_json::from_value(serde_json::json!({"pixel_um": 5.0, "pixels": [10, 10]}))
                .unwrap();
        let r = source_waves(&s, Some(&no_qe), 2).unwrap();
        let flat = source_waves(&s, Some(&sensor(Qe::Flat(1.0))), 2).unwrap();
        assert_eq!(r.waves, flat.waves);
        assert!(r.waves[0].weight < r.waves[1].weight);
        assert_eq!(r.notes, vec![crate::light::NO_QE_NOTE.to_string()]);
        assert!(flat.notes.is_empty(), "{:?}", flat.notes);
    }

    #[test]
    fn nominal_spectrum_gives_its_one_wavelength_with_a_note() {
        let s = Spectrum::Nominal {
            center_um: 0.785,
            kind: crate::light::NominalKind::Laser,
        };
        for n in [1, 5] {
            let r = source_waves(&s, None, n).unwrap();
            assert_eq!(r.waves, vec![Wave::um(0.785)]);
            assert!(
                r.notes[0].contains("only the nominal wavelength 0.785"),
                "{:?}",
                r.notes
            );
        }
        // QE の表の外は誤り（表のある所しか QE が分からない）
        let e = source_waves(
            &s,
            Some(&sensor(Qe::Table(vec![[0.4, 0.5], [0.7, 0.5]]))),
            3,
        )
        .unwrap_err();
        assert!(e.contains("outside the table"), "{e}");
        // 系の波長の重み: 当たる波長だけ。当たらなければ足す波長を言う
        assert_eq!(s.weights(&[0.6, 0.785]).unwrap(), vec![0.0, 1.0]);
        let e = s.weights(&[0.6, 0.78]).unwrap_err().to_string();
        assert!(e.contains("add it to the system wavelengths"), "{e}");
        // 幅の要る計算は仮の幅（レーザー 1 nm）のガウスで注意
        let (g, n) = s.with_assumed_width();
        assert_eq!(
            g,
            Spectrum::Gaussian {
                center_um: 0.785,
                fwhm_um: 1e-3
            }
        );
        assert!(n.unwrap().contains("assumed laser FWHM of 1 nm"));
        let b = Spectrum::Nominal {
            center_um: 0.84,
            kind: crate::light::NominalKind::Broadband,
        };
        assert!(b
            .with_assumed_width()
            .1
            .unwrap()
            .contains("broadband FWHM of 42 nm"));
        let t = Spectrum::Table(vec![[0.5, 1.0], [0.7, 1.0]]);
        assert_eq!(t.with_assumed_width(), (t.clone(), None));
    }

    #[test]
    fn gaussian_is_symmetric_around_the_centre() {
        let s = Spectrum::Gaussian {
            center_um: 0.84,
            fwhm_um: 0.02,
        };
        let r = source_waves(&s, None, 5).unwrap();
        assert_eq!(r.waves.len(), 5);
        assert_eq!(r.primary, 3);
        assert_eq!(r.waves[2], Wave::um(0.84));
        // 対称: 両側の重みが同じ、波長は中心から同じだけ離れる
        assert_eq!(r.waves[0].weight, r.waves[4].weight);
        assert_eq!(r.waves[1].weight, r.waves[3].weight);
        assert!((r.waves[0].um + r.waves[4].um - 1.68).abs() < 2e-5);
        // 重みの重心は中心
        let sw: f64 = r.waves.iter().map(|w| w.weight).sum();
        let c: f64 = r.waves.iter().map(|w| w.weight * w.um).sum::<f64>() / sw;
        assert!((c - 0.84).abs() < 1e-5, "{c}");
        // 1 つなら中心
        let r = source_waves(&s, None, 1).unwrap();
        assert_eq!((r.waves, r.primary), (vec![Wave::um(0.84)], 1));
    }

    #[test]
    fn qe_weights_by_electrons_and_cuts_to_the_table() {
        // 平らなスペクトル 0.5–0.7 µm、QE は 0.6 µm から上だけ 0.5（下は 0）
        let s = Spectrum::Table(vec![[0.5, 1.0], [0.7, 1.0]]);
        let q = sensor(Qe::Table(vec![
            [0.55, 0.0],
            [0.5999, 0.0],
            [0.6, 0.5],
            [0.8, 0.5],
        ]));
        let r = source_waves(&s, Some(&q), 4).unwrap();
        assert!(
            r.notes[0].contains("cut to the sensor qe table"),
            "{:?}",
            r.notes
        );
        assert!(r.waves.iter().all(|w| w.um >= 0.599), "{:?}", r.waves);
        // QE が平らなら重みは λ に比例する（電子の数。区間の積分なので重心の比とは少し違う）
        let q = sensor(Qe::Flat(0.5));
        let r = source_waves(&s, Some(&q), 2).unwrap();
        let ratio = r.waves[0].weight / r.waves[1].weight;
        assert!(
            (ratio - r.waves[0].um / r.waves[1].um).abs() < 1e-3,
            "{r:?}"
        );
        assert_eq!(r.primary, 2);
        // センサが無ければパワーのまま（平ら）
        let r = source_waves(&s, None, 2).unwrap();
        assert_eq!((r.waves[0].weight, r.waves[1].weight), (1.0, 1.0));
    }

    #[test]
    fn gaps_are_left_out_and_errors() {
        // 2 つの山（0.45 と 0.65 µm）の間は 0
        let s = Spectrum::Table(vec![
            [0.44, 0.0],
            [0.45, 1.0],
            [0.46, 0.0],
            [0.64, 0.0],
            [0.65, 1.0],
            [0.66, 0.0],
        ]);
        let r = source_waves(&s, None, 7).unwrap();
        assert!(
            r.waves.len() < 7 && r.notes[0].contains("left out"),
            "{r:?}"
        );
        assert!(source_waves(&s, None, 0).is_err());
        assert!(source_waves(&s, None, MAX_WAVES + 1).is_err());
        let q = sensor(Qe::Table(vec![[0.9, 0.5], [1.0, 0.5]]));
        assert!(source_waves(&s, Some(&q), 3)
            .unwrap_err()
            .contains("outside the sensor qe table"));
    }
}
