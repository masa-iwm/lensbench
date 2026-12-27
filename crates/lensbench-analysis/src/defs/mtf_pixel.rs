//! MTF に画素の MTF（像面の検出器のセンサの画素の箱の OTF）をかける（mtf・geo-mtf・huygens-mtf・mtf-focus・mtf-field・
//! mtf-map の pixel_mtf）。1 点の MTF は [`with_pixel`]、掃引の格子は [`with_pixel_sweep`]（mtf-field・mtf-map）と [`with_pixel_focus`]（mtf-focus）。どちらも同じ [`factors`] を使う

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

/// 視野 f の周波数 freqs での画素の OTF（子午, 球欠）
fn factors(
    s: &lensbench_core::System,
    f: FieldSel,
    w: Option<usize>,
    axes: MtfDirs,
    fft: bool,
    um: [f64; 2],
    freqs: &[f64],
) -> Result<(Vec<f64>, Vec<f64>)> {
    let w = w.unwrap_or(s.primary);
    let fr = analysis::mtf_frame::MtfFrame::new(s, f, w, axes.core())?;
    let [sg, ta] = if fft {
        fr.diffraction_dirs(s, f, w)?
    } else {
        fr.image()
    };
    Ok((
        freqs.iter().map(|&q| pixel_otf(um, ta, q)).collect(),
        freqs.iter().map(|&q| pixel_otf(um, sg, q)).collect(),
    ))
}

/// 視野 f の MTF に画素の OTF を掛ける（um が None ならそのまま）。向きは、その MTF の周波数を測った像面の局所の向き:
/// 既定（[`analysis::MtfAxes::Field`]）では 3 つの MTF とも視野の向きを像面に写した向き。瞳の向き
/// （[`analysis::MtfAxes::Pupil`]）では、幾何・Huygens は像面の局所の x・y、回折 MTF（fft）は瞳の px・py が像面に写る向き。
/// 絶対値は |P|、複素 OTF は P
#[allow(clippy::too_many_arguments)]
pub(super) fn with_pixel(
    s: &lensbench_core::System,
    f: FieldSel,
    w: Option<usize>,
    axes: MtfDirs,
    fft: bool,
    um: Option<[f64; 2]>,
    mut m: analysis::Mtf,
) -> Result<analysis::Mtf> {
    let Some(um) = um else {
        return Ok(m);
    };
    let (pt, ps) = factors(s, f, w, axes, fft, um, &m.freqs)?;
    m.tan.iter_mut().zip(&pt).for_each(|(v, p)| *v *= p.abs());
    m.sag.iter_mut().zip(&ps).for_each(|(v, p)| *v *= p.abs());
    if let Some(o) = &mut m.otf {
        o.tan.iter_mut().zip(&pt).for_each(|(v, p)| *v *= *p);
        o.sag.iter_mut().zip(&ps).for_each(|(v, p)| *v *= *p);
    }
    Ok(m)
}

/// 掃引（mtf-field・mtf-map）の絶対値の格子に画素の OTF の大きさを掛ける（um が None ならそのまま）。
/// at は横軸の点の視野。複素 OTF の値
/// （part real・imaginary・phase）は格子でなく 1 点ごとに [`with_pixel`] で（符号と位相を part の前に）
#[allow(clippy::too_many_arguments)]
pub(super) fn with_pixel_sweep(
    s: &lensbench_core::System,
    w: Option<usize>,
    axes: MtfDirs,
    fft: bool,
    um: Option<[f64; 2]>,
    at: impl Fn(f64) -> FieldSel,
    m: &mut crate::sweep::MtfSweep,
) -> Result<()> {
    let Some(um) = um else {
        return Ok(());
    };
    let freqs = m.freqs().to_vec();
    let xs = m.x().to_vec();
    for (j, &x) in xs.iter().enumerate() {
        let (pt, ps) = factors(s, at(x), w, axes, fft, um, &freqs)?;
        for k in 0..freqs.len() {
            m.tan[k][j] *= pt[k].abs();
            m.sag[k][j] *= ps[k].abs();
        }
    }
    Ok(())
}

/// 焦点の掃引（mtf-focus）の絶対値の格子に画素の OTF の大きさを掛ける。視野が dz によらないので、画素の OTF は 1 回だけ作る
/// （[`with_pixel_sweep`] は横軸の点ごとに作る）
pub(super) fn with_pixel_focus(
    s: &lensbench_core::System,
    f: FieldSel,
    w: Option<usize>,
    axes: MtfDirs,
    fft: bool,
    um: Option<[f64; 2]>,
    m: &mut crate::sweep::MtfSweep,
) -> Result<()> {
    let Some(um) = um else {
        return Ok(());
    };
    let (pt, ps) = factors(s, f, w, axes, fft, um, m.freqs())?;
    for k in 0..pt.len() {
        m.tan[k].iter_mut().for_each(|v| *v *= pt[k].abs());
        m.sag[k].iter_mut().for_each(|v| *v *= ps[k].abs());
    }
    Ok(())
}
