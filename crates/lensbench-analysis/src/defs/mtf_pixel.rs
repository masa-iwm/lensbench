//! MTF に画素の MTF（像面の検出器のセンサの画素の箱の OTF）をかける（mtf・geo-mtf・huygens-mtf の pixel_mtf）

use super::MtfDirs;
use crate::analysis;
use crate::registry::Cx;
use lensbench_core::{Error, FieldSel, Result};

/// pixel_mtf のときの検出器のセンサの画素 [µm]（x, y）。検出器・センサが無い・読めない・アフォーカル像空間は誤り
pub(super) fn pixel_mtf_of(cx: &Cx<'_>, on: bool) -> Result<Option<[f64; 2]>> {
    if !on {
        return Ok(None);
    }
    if cx.system.afocal {
        return Err(Error::Invalid(
            "pixel_mtf is for a focal image space (afocal frequencies are per angle)".into(),
        ));
    }
    match crate::detector::DetectorPixels::try_of(cx)? {
        Some(d) => Ok(Some(d.pixel_um)),
        None => Err(Error::Invalid(
            "pixel_mtf needs a project with a detector with a sensor at the image".into(),
        )),
    }
}

/// sin πx / πx
fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        let a = std::f64::consts::PI * x;
        a.sin() / a
    }
}

/// 開口率 100 % の長方形の画素 a × b [µm]（像面の局所の x・y）の OTF を向き d（単位ベクトル）の周波数 f [cycles/mm] で
fn pixel_otf(um: [f64; 2], d: [f64; 2], f: f64) -> f64 {
    sinc(f * d[0] * um[0] * 1e-3) * sinc(f * d[1] * um[1] * 1e-3)
}

/// 視野 i の MTF に画素の OTF を掛ける（um が None ならそのまま）。子午・球欠の向きは MTF の向きの組
/// （[`analysis::MtfAxes`]）の t・s を像面の局所の x・y の向きとして当てる: 3 つの MTF とも周波数は像面の局所の
/// 座標の t・s の向きで測る（幾何・Huygens は像面の点を t に投げ、回折 MTF は方向余弦の成分 (L, M)·t。
/// [`analysis::pupil_jacobian`] で瞳から写した向き J·t ではない）。絶対値は |P|、複素 OTF は P
pub(super) fn with_pixel(
    s: &lensbench_core::System,
    i: usize,
    w: Option<usize>,
    axes: MtfDirs,
    um: Option<[f64; 2]>,
    mut m: analysis::Mtf,
) -> Result<analysis::Mtf> {
    let Some(um) = um else {
        return Ok(m);
    };
    let fr = analysis::mtf_frame::MtfFrame::new(
        s,
        FieldSel::Index(i),
        w.unwrap_or(s.primary),
        axes.core(),
    )?;
    let pt: Vec<f64> = m.freqs.iter().map(|&f| pixel_otf(um, fr.t, f)).collect();
    let ps: Vec<f64> = m.freqs.iter().map(|&f| pixel_otf(um, fr.s, f)).collect();
    m.tan.iter_mut().zip(&pt).for_each(|(v, p)| *v *= p.abs());
    m.sag.iter_mut().zip(&ps).for_each(|(v, p)| *v *= p.abs());
    if let Some(o) = &mut m.otf {
        o.tan.iter_mut().zip(&pt).for_each(|(v, p)| *v *= *p);
        o.sag.iter_mut().zip(&ps).for_each(|(v, p)| *v *= *p);
    }
    Ok(m)
}
