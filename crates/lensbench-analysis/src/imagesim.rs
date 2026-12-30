//! イメージシミュレーション（OpticStudio の Image Simulation 相当）: 物体の視野に置いた画像を、画角ごとの回折 PSF・歪曲・
//! 相対照度（周辺光量）・波長ごとの位置（倍率色収差）をかけて像面の検出器の画素に写す。
//!
//! 1. 元の画像は中心の視野（[`ImageSimOpts::center_field`]、既定は軸上）に置き、画像の高さ（全体）が
//!    [`ImageSimOpts::field_height`]（視野の単位）。画素は正方形。行 0 が視野の +y、列 0 が −x。置く前に元の画像を
//!    反転・回転できる（[`ImageSimOpts::flip_source`]・[`ImageSimOpts::rotate`]）
//! 2. 写像の格子（[`ImageSimOpts::map_grid`]）の各点で主波長の主光線の像点（歪曲）と相対照度を求め、元の画素ごとに
//!    双線形に補間して、その像点へ画素の明るさを検出器の格子に双線形に置く
//! 3. PSF の格子（[`ImageSimOpts::psf_grid`]）の各点で回折 PSF（FFT PSF、像面の上。中心は主波長の主光線の像点なので
//!    波長ごとの位置のずれを含む）を求めて検出器の画素に積分し、和を 1 にする。PSF の格子の間は、格子点ごとに
//!    双線形の重みをかけた像を作ってその点の PSF で畳み込み（FFT）、足し合わせる（PSF を双線形に混ぜるのと同じ）
//!
//! 明るさは、一様な元の画像（値 1）が収差なしで相対照度そのものになる単位（元の画素ごとに像の面積 / 検出器の画素の面積を
//! かける。相対照度は歪曲による面積の変化を含むので、それ以上は割らない。OpticStudio と同じく検出器の画素の大きさに依らない）。
//! グレーの画像は重みのある全波長（波長の重みで足す）か 1 波長、RGB はチャンネルごとに 1 波長。

use crate::illum::exit_cone;
use crate::psf::{psf_for_image, ENCLOSED_WARN, PHASE_STEP_WARN};
use lensbench_core::error::Result;
use lensbench_core::invalid;
use lensbench_core::mem::{area, size::F64};
use lensbench_core::system::{FieldSel, System};
use lensbench_core::Waves;
use rustfft::num_complex::Complex;

/// 収差のかけ方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Aberrations {
    /// 歪曲と相対照度だけ（PSF をかけない）
    None,
    /// 回折 PSF（FFT PSF）
    #[default]
    Diffraction,
    /// 幾何 PSF（瞳の格子の光線の像面の点の密度。OpticStudio の Aberrations = Geometric）
    Geometric,
    /// Huygens PSF（像面の上で瞳の各点からの球面波を足す。像面が傾いた系・斜めの視野でも像面の上の PSF。
    /// GPU があれば GPU で足す）
    Huygens,
}

/// 画像の反転（OpticStudio の Flip Source・Flip Image）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Flip {
    #[default]
    None,
    /// 上下（行の順を逆に）
    TopBottom,
    /// 左右（列の順を逆に）
    LeftRight,
    /// 上下と左右（180 度の回転と同じ）
    Both,
}

/// 元の画像の回転（反時計回り、見たままの向き。OpticStudio の Rotation）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rotate {
    #[default]
    R0,
    R90,
    R180,
    R270,
}

/// 画像を反転する
pub fn flip(im: &SimImage, f: Flip) -> SimImage {
    let (w, h) = (im.width, im.height);
    let (fx, fy) = match f {
        Flip::None => return im.clone(),
        Flip::TopBottom => (false, true),
        Flip::LeftRight => (true, false),
        Flip::Both => (true, true),
    };
    let channels = im
        .channels
        .iter()
        .map(|c| {
            (0..w * h)
                .map(|k| {
                    let (i, j) = (k % w, k / w);
                    let (i, j) = (
                        if fx { w - 1 - i } else { i },
                        if fy { h - 1 - j } else { j },
                    );
                    c[j * w + i]
                })
                .collect()
        })
        .collect();
    SimImage {
        width: w,
        height: h,
        channels,
    }
}

/// 画像を反時計回りに回す（90・270 度は幅と高さが入れ替わる）
pub fn rotate(im: &SimImage, r: Rotate) -> SimImage {
    let (w, h) = (im.width, im.height);
    let (w1, h1) = match r {
        Rotate::R0 => return im.clone(),
        Rotate::R180 => return flip(im, Flip::Both),
        Rotate::R90 | Rotate::R270 => (h, w),
    };
    // 出力の画素 (i, j) が読む元の画素（反時計回り 90 度: 出力の上の行は元の右の列を上から下へ）
    let at = |i: usize, j: usize| {
        if r == Rotate::R90 {
            (w - 1 - j, i)
        } else {
            (j, h - 1 - i)
        }
    };
    let channels = im
        .channels
        .iter()
        .map(|c| {
            (0..w1 * h1)
                .map(|k| {
                    let (i0, j0) = at(k % w1, k / w1);
                    c[j0 * w + i0]
                })
                .collect()
        })
        .collect();
    SimImage {
        width: w1,
        height: h1,
        channels,
    }
}

/// イメージシミュレーションの設定
#[derive(Debug, Clone)]
pub struct ImageSimOpts {
    /// 元の画像の高さ（全体）[視野の単位]
    pub field_height: f64,
    /// PSF の格子の点の数 (x, y)（元の画像の範囲に等間隔、端を含む）
    pub psf_grid: (usize, usize),
    /// 歪曲・相対照度の格子の一辺（元の画像の範囲に等間隔、端を含む）
    pub map_grid: usize,
    /// PSF の瞳の格子（None で自動。幾何 PSF は [`GEO_PUPIL`]）
    pub pupil: Option<usize>,
    /// PSF の格子の一辺（像の格子。検出器の画素に積分する前）。None なら FFT PSF は PSF の広がりから 64〜512、
    /// Huygens PSF は [`HUYGENS_POINTS`]
    pub psf_points: Option<usize>,
    /// 検出器の画素の大きさ [レンズ単位]（None で元の 1 画素の軸上の像の大きさ）
    pub pixel: Option<f64>,
    /// 検出器の画素の数 (x, y)（None で元の画像と同じ）
    pub size: Option<(usize, usize)>,
    pub aberrations: Aberrations,
    /// 相対照度をかける
    pub relative_illumination: bool,
    /// RGB のチャンネルの波長の番号（0 から、R・G・B の順）。None なら系の波長 1〜3 を短い方から B・G・R に
    pub channel_waves: Option<[usize; 3]>,
    /// グレーの画像の波長の番号（0 から）。None ならウェイトのある全波長
    pub wave: Option<usize>,
    /// 元の画像の中心の視野 (x, y) [視野の単位]（OpticStudio の Field。検出器の中心はその主波長の主光線の像点）
    pub center_field: (f64, f64),
    /// 元の画像の反転（回転の前）
    pub flip_source: Flip,
    /// 元の画像の回転（反転の後）
    pub rotate: Rotate,
    /// 検出器の像の反転
    pub flip_image: Flip,
    /// カメラ内補正（[`crate::correction::correct_image`]）を当てた像も求める
    pub correct: Option<crate::correction::ImageFix>,
}

impl Default for ImageSimOpts {
    fn default() -> Self {
        ImageSimOpts {
            field_height: 0.0,
            psf_grid: (5, 5),
            map_grid: 17,
            pupil: None,
            psf_points: None,
            pixel: None,
            size: None,
            aberrations: Aberrations::Diffraction,
            relative_illumination: true,
            channel_waves: None,
            wave: None,
            center_field: (0.0, 0.0),
            flip_source: Flip::None,
            rotate: Rotate::R0,
            flip_image: Flip::None,
            correct: None,
        }
    }
}

/// 画像（行優先、行 0 が上）。チャンネルは 1（グレー）か 3（R・G・B）
#[derive(Debug, Clone, PartialEq)]
pub struct SimImage {
    pub width: usize,
    pub height: usize,
    pub channels: Vec<Vec<f64>>,
}

/// イメージシミュレーションの結果
#[derive(Debug, Clone)]
pub struct ImageSimOut {
    /// 検出器の像（行 0 が像面の +y、列 0 が −x）
    pub image: SimImage,
    /// カメラ内補正の後の像（[`ImageSimOpts::correct`]。画素の数と大きさは同じ）
    pub corrected: Option<SimImage>,
    /// 検出器の画素の大きさ [レンズ単位]
    pub pixel: f64,
    /// 検出器の中心（像面の局所座標。中心の視野の主波長の主光線の像点）
    pub center: (f64, f64),
    /// 元の画像の 1 画素の、軸上の像の大きさ [レンズ単位]
    pub source_pixel: f64,
    pub warnings: Vec<String>,
}

/// 元の画像の高さ（全体）の既定: 画像の角が最大の視野（半径）に届く高さ。width・height は視野に置く画像（回した後）の画素の数。
/// 正方形なら最大の視野の √2 倍（OpticStudio と同じ）
pub fn default_field_height(s: &System, width: usize, height: usize) -> f64 {
    let max = s.fields.iter().map(|f| f.x.hypot(f.y)).fold(0.0, f64::max);
    2.0 * max / (width as f64 / height as f64).hypot(1.0)
}

/// 規則的な格子の上の双線形補間（値は格子点ごとの配列、u・v は 0〜n−1 の格子の座標）
fn bilinear<T: Copy>(
    n: (usize, usize),
    u: f64,
    v: f64,
    at: impl Fn(usize, usize) -> T,
    mix: impl Fn(T, T, f64) -> T,
) -> T {
    // 格子の外は端の升を線形に延ばす（元の画素の像の面積を端でも差分で求めるため）
    let cell = |t: f64, n: usize| (t.floor().max(0.0) as usize).min(n.saturating_sub(2));
    let (i0, j0) = (cell(u, n.0), cell(v, n.1));
    let (i1, j1) = ((i0 + 1).min(n.0 - 1), (j0 + 1).min(n.1 - 1));
    let (fu, fv) = (u - i0 as f64, v - j0 as f64);
    let a = mix(at(i0, j0), at(i1, j0), fu);
    let b = mix(at(i0, j1), at(i1, j1), fu);
    mix(a, b, fv)
}

/// 1 次元の格子の位置 t（0〜n−1）の双線形の重み（点 k の重み）
fn hat(t: f64, k: usize, n: usize) -> f64 {
    if n == 1 {
        return 1.0;
    }
    let t = t.clamp(0.0, (n - 1) as f64);
    (1.0 - (t - k as f64).abs()).max(0.0)
}

/// イメージシミュレーション
pub fn image_sim(s: &System, src: &SimImage, o: &ImageSimOpts) -> Result<ImageSimOut> {
    let mut r = sim(s, src, o)?;
    if o.flip_image != Flip::None {
        r.image = flip(&r.image, o.flip_image);
        r.corrected = r.corrected.map(|c| flip(&c, o.flip_image));
    }
    Ok(r)
}

fn sim(s: &System, src: &SimImage, o: &ImageSimOpts) -> Result<ImageSimOut> {
    if src.width == 0
        || src.height == 0
        || src
            .channels
            .iter()
            .any(|c| c.len() != src.width * src.height)
    {
        invalid!("image simulation: the source image is empty or its channels have the wrong size");
    }
    // 向きを変えた元の画像（変えないなら写しを作らない）
    let mut turned: Option<SimImage> = None;
    if o.flip_source != Flip::None {
        turned = Some(flip(src, o.flip_source));
    }
    if o.rotate != Rotate::R0 {
        turned = Some(rotate(turned.as_ref().unwrap_or(src), o.rotate));
    }
    // 元の画像のメモリ（呼び手の持つ物と、向きを変えた写し）
    let src_bytes = (1 + u64::from(turned.is_some())).saturating_mul(
        (F64 * src.channels.len() as u64).saturating_mul(area(src.width, src.height)),
    );
    let src = turned.as_ref().unwrap_or(src);
    let (w0, h0) = (src.width, src.height);
    if !(src.channels.len() == 1 || src.channels.len() == 3) {
        invalid!("image simulation: the source image must be gray (1 channel) or RGB (3 channels)");
    }
    if !(o.field_height > 0.0) {
        invalid!(
            "image simulation: field height {} must be positive",
            o.field_height
        );
    }
    if o.psf_grid.0 == 0 || o.psf_grid.1 == 0 || o.map_grid < 2 {
        invalid!(
            "image simulation: PSF grid {:?} must be 1 or more and the map grid {} 2 or more",
            o.psf_grid,
            o.map_grid
        );
    }
    let mut warnings = Vec::new();
    // 視野の単位の元の画素の大きさと、元の画素 (i, j) の中心の視野
    let fpx = o.field_height / h0 as f64;
    let (nx, ny) = s.field_norm_values();
    let (fcx, fcy) = o.center_field;
    if !(fcx.is_finite() && fcy.is_finite()) {
        invalid!("image simulation: center field ({fcx}, {fcy})");
    }
    let field_of = |i: f64, j: f64| -> (f64, f64) {
        let fx = fcx + (i + 0.5 - w0 as f64 / 2.0) * fpx;
        let fy = fcy + (h0 as f64 / 2.0 - (j + 0.5)) * fpx;
        (fx / nx, fy / ny)
    };
    // 波長ごとの (波長の番号, 重み) をチャンネルごとに
    let chans: Vec<Vec<(usize, f64)>> = if let (1, Some(w)) = (src.channels.len(), o.wave) {
        if w >= s.wavelengths.len() {
            let (wn, nw) = (w + 1, s.wavelengths.len());
            invalid!("wavelength number {wn} ({nw} in all)");
        }
        vec![vec![(w, 1.0)]]
    } else if src.channels.len() == 1 {
        let ws: Vec<(usize, f64)> = (0..s.wavelengths.len())
            .filter(|&w| s.weights[w] > 0.0)
            .map(|w| (w, s.weights[w]))
            .collect();
        let tot: f64 = ws.iter().map(|x| x.1).sum();
        if !(tot > 0.0) {
            invalid!("no weighted wavelength");
        }
        vec![ws.into_iter().map(|(w, k)| (w, k / tot)).collect()]
    } else {
        let cw = match o.channel_waves {
            Some(c) => c,
            None => {
                if s.wavelengths.len() < 3 {
                    invalid!("image simulation: an RGB image needs 3 wavelengths (or give the channel wavelengths)");
                }
                let mut idx = [0usize, 1, 2];
                idx.sort_by(|&a, &b| s.wave(b).mm().total_cmp(&s.wave(a).mm()));
                idx
            }
        };
        for &w in &cw {
            if w >= s.wavelengths.len() {
                let (wn, nw) = (w + 1, s.wavelengths.len());
                invalid!("wavelength number {wn} ({nw} in all)");
            }
        }
        cw.iter().map(|&w| vec![(w, 1.0)]).collect()
    };
    // 写像の格子: 主波長の主光線の像点と相対照度
    let m = o.map_grid;
    let grid_field = |a: usize, b: usize, na: usize, nb: usize| -> (f64, f64) {
        let t = |k: usize, n: usize, len: usize| {
            if n == 1 {
                (len as f64 - 1.0) / 2.0
            } else {
                k as f64 * (len as f64 - 1.0) / (n - 1) as f64
            }
        };
        field_of(t(a, na, w0), t(b, nb, h0))
    };
    let chief = |h: (f64, f64)| -> Result<(f64, f64)> {
        let c = s.try_trace(
            FieldSel::Norm(h.0, h.1),
            &[0.0],
            &[0.0],
            Some(s.primary),
            None,
            false,
        )?;
        if !c.traced(0) {
            invalid!("image simulation: can't trace the chief ray of field ({:.4}, {:.4}) (normalized); reduce the field height", h.0, h.1);
        }
        Ok((c.rays[0].xyz[0], c.rays[0].xyz[1]))
    };
    let mut pos = vec![(0.0, 0.0); m * m];
    let mut ri = vec![1.0; m * m];
    // 軸上の光束は格子の点ごとに求め直さない（[`relative_illumination`] と同じ値）
    let a0 = if o.relative_illumination {
        exit_cone(s, FieldSel::Norm(0.0, 0.0), s.primary, 64)?
    } else {
        1.0
    };
    // 主光線が像面の点に届かない（全部けられる）視野の点は暗い（相対照度 0）。全部の点がそうなら誤り
    let (mut dark, mut dark_err) = (0, None);
    for b in 0..m {
        for a in 0..m {
            lensbench_core::par::check_cancel()?;
            let h = grid_field(a, b, m, m);
            pos[b * m + a] = chief(h)?;
            if o.relative_illumination {
                ri[b * m + a] = match exit_cone(s, FieldSel::Norm(h.0, h.1), s.primary, 64) {
                    Ok(v) => v / a0,
                    Err(e) if crate::defs::field_vignetted(&e) => {
                        dark += 1;
                        dark_err.get_or_insert(e);
                        0.0
                    }
                    Err(e) => return Err(e),
                };
            }
        }
    }
    if let Some(e) = dark_err {
        if dark == m * m {
            return Err(e);
        }
        warnings.push(format!(
            "image simulation: the chief ray doesn't reach the image at {dark} of {} points of the field map (vignetted); they are taken as dark",
            m * m
        ));
    }
    let center = chief((fcx / nx, fcy / ny))?;
    // 軸上の元の 1 画素の像の大きさ（軸上の差分。中心の視野が軸の外でも軸上で決める。OpticStudio も同じ）
    let pixel_img = {
        let d = 1e-3;
        let c0 = chief((0.0, 0.0))?;
        // 像が光軸まわりに回る系でも縮まないように、動いた長さで測る
        let moved = |p: (f64, f64)| (p.0 - c0.0).hypot(p.1 - c0.1) / d;
        (
            moved(chief((d * fpx / nx, 0.0))?),
            moved(chief((0.0, d * fpx / ny))?),
        )
    };
    let source_pixel = pixel_img.0.max(pixel_img.1);
    let pixel = match o.pixel {
        Some(p) if p > 0.0 => p,
        Some(p) => invalid!("image simulation: detector pixel {p}"),
        None => source_pixel,
    };
    // 視野を動かしても像が動かない系（像空間が平行光など）では、画素の大きさが決まらない
    if !(pixel > 0.0 && pixel.is_finite()) {
        invalid!("image simulation: the image of a source pixel has no size (afocal image space?); give the detector pixel");
    }
    let (w1, h1) = o.size.unwrap_or((w0, h0));
    if w1 == 0 || h1 == 0 {
        invalid!("image simulation: detector size {w1} × {h1}");
    }
    // 同時に持つ配列の和 [バイト]: 元の画像・格子点の核（kernels バイト）・検出器の像・格子点ごとの理想の像
    // （ideals バイト）・畳み込み（一辺 n までの核を FFT で掛けるとき）。補正の後の像は、畳み込みが済んだ後に作る
    let (gx, gy) = o.psf_grid;
    let one = F64.saturating_mul(area(w1, h1));
    let outs = one.saturating_mul(src.channels.len() as u64);
    let total = |kernels: u64, ideals: u64, n: Option<usize>| -> u64 {
        let conv = n.map_or(0, |n| {
            let (acc, per) = conv_bytes(w1, h1, n);
            acc.saturating_add(per)
        });
        let fix = if o.correct.is_some() {
            outs.saturating_add(one)
        } else {
            0
        };
        (src_bytes.saturating_add(kernels).saturating_add(outs))
            .saturating_add(ideals.saturating_add(conv).max(fix))
    };
    let fits = |bytes: u64| -> Result<()> {
        lensbench_core::mem::need(
            bytes,
            &format!("image simulation of {w1} × {h1} pixels with a {gx} × {gy} PSF grid"),
        )
    };
    // 理想の像は光のある範囲だけ持つ。検出器の画素に光を置く格子点は 4 つまでなので、全部で画像 4 枚くらい。
    // 作る間は、格子の 1 行の分を画像の全体の大きさで持つ
    let whole_row = one.saturating_mul(gx as u64);
    let ideals_guess = one.saturating_mul((gx.min(2) * gy.min(2)) as u64);
    let making = |kernels: u64| total(kernels, ideals_guess.saturating_add(whole_row), None);
    // 核の大きさは求めるまで分からない。核が 1 画素でも足りないなら、ここで（時間のかかる計算の前に）断る
    let blur = (o.aberrations != Aberrations::None).then_some(1);
    fits(making(0).max(total(0, ideals_guess, blur)))?;
    // 元の画素 → 写像の格子の座標
    let to_map = |i: f64, j: f64| -> (f64, f64) {
        let t = |k: f64, len: usize| k * (m - 1) as f64 / (len as f64 - 1.0).max(1.0);
        (t(i, w0), t(j, h0))
    };
    // 元の 1 画素の像が検出器の画素より大きいと点で置くと隙間ができるので、元の画素を q × q に分けて置く
    // （q は写像の格子の升ごとの元の 1 画素の像の大きさの最大から）
    let q = {
        let (sx, sy) = (
            (w0 as f64 - 1.0).max(1.0) / (m - 1) as f64,
            (h0 as f64 - 1.0).max(1.0) / (m - 1) as f64,
        );
        let d = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        let mut big = 0.0f64;
        for b in 0..m {
            for a in 0..m - 1 {
                big = big.max(d(pos[b * m + a], pos[b * m + a + 1]) / sx);
                big = big.max(d(pos[a * m + b], pos[(a + 1) * m + b]) / sy);
            }
        }
        ((2.0 * big / pixel).ceil() as usize).clamp(1, 32)
    };
    let mix2 =
        |a: (f64, f64), b: (f64, f64), t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let mix1 = |a: f64, b: f64, t: f64| a + (b - a) * t;
    // PSF の格子
    let gtx = |i: usize| {
        if gx == 1 {
            0.0
        } else {
            i as f64 * (gx - 1) as f64 / (w0 as f64 - 1.0).max(1.0)
        }
    };
    let gty = |j: usize| {
        if gy == 1 {
            0.0
        } else {
            j as f64 * (gy - 1) as f64 / (h0 as f64 - 1.0).max(1.0)
        }
    };
    // 格子点ごとの PSF（検出器の画素に積分した核、奇数の一辺、中心が主波長の主光線の像点）。
    // 全部けられる格子点の核は 0（光が来ない）
    // 波長・格子点ごとに独立なので、全部の組をメモリの予算に収まる数ずつ並べて求める（注意の文は格子点の順に足す）
    let kernel = |w: usize, k: usize| -> Result<Kernel> {
        if o.aberrations == Aberrations::None {
            return Ok(Kernel::default());
        }
        let h = grid_field(k % gx, k / gx, gx, gy);
        let reach = w1.max(h1);
        let geo = |n: usize| geo_kernel(s, FieldSel::Norm(h.0, h.1), w, n, pixel, reach);
        if o.aberrations == Aberrations::Geometric {
            return Ok(Kernel {
                values: Some(geo(o.pupil.unwrap_or(GEO_PUPIL))?),
                ..Default::default()
            });
        }
        let p = if o.aberrations == Aberrations::Huygens {
            crate::huygens::huygens_psf(
                s,
                FieldSel::Norm(h.0, h.1),
                Waves::One(w),
                crate::huygens::HuygensOpts {
                    pupil: o.pupil,
                    image: o.psf_points.unwrap_or(HUYGENS_POINTS),
                    ..Default::default()
                },
            )?
        } else {
            // 自動の瞳の格子が上限でも位相の標本が足りない点は幾何 PSF にする: 回折の PSF はその格子で値が決まらず、
            // 像の格子にも光がほとんど入らない（像面が焦点から大きく外れた系）
            match psf_for_image(s, FieldSel::Norm(h.0, h.1), w, o.pupil, o.psf_points)? {
                Some(p) => p,
                None => {
                    return Ok(Kernel {
                        values: Some(geo(GEO_PUPIL)?),
                        notes: vec![GEO_FALLBACK.to_string()],
                        ..Default::default()
                    })
                }
            }
        };
        // 格子点ごとに数の違う同じ注意は並べず、全部の核を見てから 1 行にする（[`grid_notes`]）
        let same = crate::psf::sampling_notes(&p);
        Ok(Kernel {
            values: Some(bin_kernel(&p, pixel, reach)),
            notes: (p.warnings.iter())
                .filter(|w| !same.contains(w))
                .cloned()
                .collect(),
            grid: Some((p.enclosed, p.i.x().len(), p.phase_step, p.pupil)),
        })
    };
    let mut wl: Vec<usize> = Vec::new();
    for ws in &chans {
        for &(w, _) in ws {
            if !wl.contains(&w) {
                wl.push(w);
            }
        }
    }
    let tasks: Vec<(usize, usize)> = wl
        .iter()
        .flat_map(|&w| (0..gx * gy).map(move |k| (w, k)))
        .collect();
    // 中断を頼まれたら残りの格子点を始めない（格子点 1 つの PSF の中でも見る）
    // 求めた核は最後まで持つので、その分も予算から引く（検出器の端まで広がる核は 1 つが像の数枚分になる）
    let per = KERNEL_BYTES.saturating_add(F64.saturating_mul(area(
        w1.max(h1).saturating_mul(2).saturating_add(3),
        w1.max(h1).saturating_mul(2).saturating_add(3),
    )));
    let mut all: Vec<Result<Kernel>> = Vec::with_capacity(tasks.len());
    let mut held = 0u64;
    while all.len() < tasks.len() {
        let rest = &tasks[all.len()..];
        let k = lensbench_core::mem::parallel_beside(src_bytes.saturating_add(held), per);
        let got = lensbench_core::par::map(&rest[..k.min(rest.len())], |&(w, k)| {
            lensbench_core::par::check_cancel()?;
            kernel(w, k)
        });
        lensbench_core::par::check_cancel()?;
        for k in got.iter().flatten().filter_map(|k| k.values.as_ref()) {
            held = held.saturating_add(F64.saturating_mul(k.1.len() as u64));
        }
        all.extend(got);
        let done = all.len();
        lensbench_core::mem::need(
            src_bytes.saturating_add(held),
            &format!("image simulation: PSFs of {done} grid points"),
        )?;
    }
    warnings.extend(grid_notes(all.iter().flatten().filter_map(|k| k.grid)));
    // 0 でない値の少ない大きな核（幾何 PSF で光線の多くが検出器の外へ行く点）は、ずらして足す方が FFT より速い
    // （FFT の大きさは核の一辺で決まる）
    let sparse = |ker: &[f64], n: usize| -> bool {
        let nnz = ker.iter().filter(|v| **v != 0.0).count() as f64;
        let (pw, ph) = (
            crate::fft::smooth_len(w1 + n - 1) as f64,
            crate::fft::smooth_len(h1 + n - 1) as f64,
        );
        8.0 * nnz * (w1 * h1) as f64 <= pw * ph * (pw * ph).log2()
    };
    let widest = (all.iter().flatten())
        .filter_map(|k| k.values.as_ref())
        .filter(|(n, ker)| !sparse(ker, *n))
        .map(|k| k.0)
        .max();
    fits(making(held).max(total(held, ideals_guess, widest)))?;
    let mut out = vec![vec![0.0; w1 * h1]; src.channels.len()];
    for (c, ws) in chans.iter().enumerate() {
        // 格子点ごとの重みつきの理想の像。位置と明るさは主波長で決まるので波長によらない。PSF の格子の行ごとに並列
        // （元の画素は、挟む 2 行の両方で計算する）
        let ch = &src.channels[c];
        let row = |kj: usize| -> Result<Vec<Patch>> {
            let mut ideal = vec![vec![0.0; w1 * h1]; gx];
            let (mut px, mut py) = (Vec::new(), Vec::new());
            for j in 0..h0 {
                let wy = hat(gty(j), kj, gy);
                if wy == 0.0 {
                    continue;
                }
                lensbench_core::par::check_cancel()?;
                for i in 0..w0 {
                    let v = ch[j * w0 + i];
                    if v == 0.0 {
                        continue;
                    }
                    let tx = gtx(i);
                    for sj in 0..q {
                        for si in 0..q {
                            let fi = i as f64 + (si as f64 + 0.5) / q as f64 - 0.5;
                            let fj = j as f64 + (sj as f64 + 0.5) / q as f64 - 0.5;
                            let (u, t) = to_map(fi, fj);
                            let (x, y) = bilinear((m, m), u, t, |a, b| pos[b * m + a], mix2);
                            let r = bilinear((m, m), u, t, |a, b| ri[b * m + a], mix1);
                            // 検出器の格子の座標（列、行）
                            let cx = (x - center.0) / pixel + w1 as f64 / 2.0 - 0.5;
                            let cy = h1 as f64 / 2.0 - 0.5 - (y - center.1) / pixel;
                            // 元の画素の像の面積（写像の差分）をかける: 一様な元の画像の明るさが相対照度そのものになる
                            // （相対照度は歪曲による面積の変化を含むので、面積で割ると二重になる）
                            let at = |di: f64, dj: f64| {
                                let (u, t) = to_map(fi + di, fj + dj);
                                bilinear((m, m), u, t, |a, b| pos[b * m + a], mix2)
                            };
                            let (xa, xb, ya, yb) =
                                (at(-0.5, 0.0), at(0.5, 0.0), at(0.0, -0.5), at(0.0, 0.5));
                            let area = ((xb.0 - xa.0) * (yb.1 - ya.1)
                                - (xb.1 - xa.1) * (yb.0 - ya.0))
                                .abs();
                            let e = v * r * area / (pixel * pixel) / (q * q) as f64;
                            // 分けた 1 片の像の一辺（検出器の画素の単位）。点でなく正方形として重なりで配る（端の画素も欠けない）
                            let side = area.sqrt() / pixel / q as f64;
                            overlaps(&mut px, cx, side, w1);
                            overlaps(&mut py, cy, side, h1);
                            for (ki, img) in ideal.iter_mut().enumerate() {
                                let wx = hat(tx, ki, gx);
                                if wx == 0.0 {
                                    continue;
                                }
                                let e = e * wx * wy;
                                if side > 1e-9 {
                                    for &(y, oy) in &py {
                                        for &(x, ox) in &px {
                                            img[y * w1 + x] += e * ox * oy;
                                        }
                                    }
                                } else {
                                    splat(img, w1, h1, cx, cy, e);
                                }
                            }
                        }
                    }
                }
            }
            Ok(ideal.into_iter().map(|v| Patch::trim(v, w1)).collect())
        };
        let rows: Vec<usize> = (0..gy).collect();
        let together =
            lensbench_core::mem::parallel_beside(total(held, ideals_guess, None), whole_row);
        let mut ideal: Vec<Patch> = Vec::with_capacity(gx * gy);
        for some in rows.chunks(together.min(gy)) {
            for r in lensbench_core::par::map(some, |&kj| row(kj)) {
                ideal.extend(r?);
            }
        }
        let ideals: u64 = ideal.iter().map(|p| F64 * p.v.len() as u64).sum();
        fits(total(held, ideals, widest))?;
        for &(w, kw) in ws {
            let at = wl.iter().position(|&x| x == w).unwrap_or(0) * gx * gy;
            let (mut kernels, mut cut, mut cut_err) = (Vec::with_capacity(gx * gy), 0, None);
            for r in &all[at..at + gx * gy] {
                kernels.push(match r {
                    Ok(k) => {
                        for wn in &k.notes {
                            if !warnings.contains(wn) {
                                warnings.push(wn.clone());
                            }
                        }
                        k.values.as_ref().map(|(n, ker)| (*n, ker.as_slice()))
                    }
                    Err(e) if crate::defs::field_vignetted(e) => {
                        cut += 1;
                        cut_err.get_or_insert(e);
                        Some((1, [0.0].as_slice()))
                    }
                    Err(e) => return Err(e.clone()),
                });
            }
            if let Some(e) = cut_err {
                if cut == gx * gy {
                    return Err(e.clone());
                }
                let wn = format!(
                    "image simulation: {cut} of {} PSF grid points are fully vignetted; no light is taken from them",
                    gx * gy
                );
                if !warnings.contains(&wn) {
                    warnings.push(wn);
                }
            }
            // 格子点ごとの像と核の畳み込みの和（周波数の上で足して、逆変換は 1 回）
            let mut items = Vec::new();
            for (k, img) in ideal.iter().enumerate() {
                let acc = &mut out[c];
                match &kernels[k] {
                    None => {
                        for (y, line) in img.rows() {
                            let at = y * w1 + img.x0;
                            for (a, b) in acc[at..at + line.len()].iter_mut().zip(line) {
                                *a += kw * b;
                            }
                        }
                    }
                    Some((n, ker)) => {
                        if !img.v.is_empty() {
                            items.push((img, *ker, *n));
                        }
                    }
                }
            }
            let (few, items): (Vec<_>, Vec<_>) = items.into_iter().partition(|t| sparse(t.1, t.2));
            for (img, ker, n) in few {
                shift_add(&mut out[c], img, w1, h1, ker, n, kw)?;
            }
            if !items.is_empty() {
                let conv = convolve_sum(&items, w1, h1, total(held, ideals, None))?;
                for (a, b) in out[c].iter_mut().zip(&conv) {
                    *a += kw * b;
                }
            }
        }
    }
    let image = SimImage {
        width: w1,
        height: h1,
        channels: out,
    };
    let corrected = match &o.correct {
        Some(fix) => {
            let shown = crate::correction::Shown {
                light: o.relative_illumination,
                color: o.aberrations != Aberrations::None,
            };
            let (c, notes) =
                crate::correction::correct_image(s, &image, center, pixel, &chans, shown, fix)?;
            warnings.extend(notes);
            Some(c)
        }
        None => None,
    };
    Ok(ImageSimOut {
        image,
        corrected,
        pixel,
        center,
        source_pixel,
        warnings,
    })
}

/// PSF の格子点 1 つの核
#[derive(Debug, Clone, Default)]
struct Kernel {
    /// 一辺と値（PSF をかけないなら None）
    values: Option<(usize, Vec<f64>)>,
    notes: Vec<String>,
    /// 像の格子に入った光の割合と格子の一辺、瞳の隣り合う標本の位相差と瞳の格子（回折の PSF だけ）
    grid: Option<(f64, usize, f64, usize)>,
}

/// PSF の格子の不足の注意を、格子点と波長をまとめて種類ごとに 1 行に（いちばん悪い所の値で）
fn grid_notes(all: impl Iterator<Item = (f64, usize, f64, usize)>) -> Vec<String> {
    let all: Vec<_> = all.collect();
    let total = all.len();
    let mut out = Vec::new();
    let small = all.iter().filter(|g| g.0 < ENCLOSED_WARN);
    let n = small.clone().count();
    if let Some((held, size, ..)) = small.min_by(|a, b| a.0.total_cmp(&b.0)) {
        let held = 100.0 * held;
        out.push(format!(
            "image simulation: {n} of {total} PSFs (grid points × wavelengths) do not fit in the PSF grid; the worst holds {held:.1} % of the light in {size} points on a side (increase the PSF grid size, --psf-points)"
        ));
    }
    let coarse = all.iter().filter(|g| g.2 > PHASE_STEP_WARN);
    let n = coarse.clone().count();
    if let Some((_, _, step, pupil)) = coarse.max_by(|a, b| a.2.total_cmp(&b.2)) {
        out.push(format!(
            "image simulation: {n} of {total} PSFs (grid points × wavelengths) are undersampled in the pupil; the phase changes by up to {step:.2} rad between neighboring samples (pupil grid {pupil}; above π/2 the value depends on the grid; increase the pupil grid, --pupil)"
        ));
    }
    out
}

/// 値 e を検出器の格子の座標 (cx, cy)（列、行）に双線形に置く
#[doc(hidden)]
pub fn splat(img: &mut [f64], w: usize, h: usize, cx: f64, cy: f64, e: f64) {
    let (x0, y0) = (cx.floor(), cy.floor());
    let (fx, fy) = (cx - x0, cy - y0);
    for (dx, wx) in [(0i64, 1.0 - fx), (1, fx)] {
        for (dy, wy) in [(0i64, 1.0 - fy), (1, fy)] {
            let (x, y) = (
                (x0 as i64).saturating_add(dx),
                (y0 as i64).saturating_add(dy),
            );
            if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                img[y as usize * w + x as usize] += e * wx * wy;
            }
        }
    }
}

/// 中心 c・一辺 side（検出器の画素の単位）の区間が重なる画素（0〜n−1）と、重なりの割合を out に。画素 k は
/// [k − 0.5, k + 0.5]
fn overlaps(out: &mut Vec<(usize, f64)>, c: f64, side: f64, n: usize) {
    let (a, b) = (c - side / 2.0, c + side / 2.0);
    let (k0, k1) = (
        (a + 0.5).floor().max(0.0) as i64,
        (b + 0.5).floor().min(n as f64 - 1.0) as i64,
    );
    out.clear();
    out.extend((k0..=k1).filter_map(|k| {
        let o = (b.min(k as f64 + 0.5) - a.max(k as f64 - 0.5)) / side;
        (o > 0.0).then_some((k as usize, o))
    }));
}

/// Huygens PSF の像の格子の一辺の既定（格子点の数だけ瞳の和を取るので、広がりに合わせて増やさない）
pub const HUYGENS_POINTS: usize = 64;

/// 幾何 PSF の瞳の格子の一辺の既定
pub const GEO_PUPIL: usize = 64;

/// 回折の PSF の代わりに幾何 PSF を使った格子点があるときの注意
const GEO_FALLBACK: &str = "image simulation: at some PSF grid points the diffraction PSF would need a pupil grid above 2048 (the wavefront changes faster than the sampling; the image is far out of focus); the geometric PSF is used there";

/// PSF の格子点 1 つの核を求めるメモリの見積もりの上限（瞳の格子 2048 の FFT の PSF。格子点を並べる数を予算で抑えるため）
const KERNEL_BYTES: u64 = 768 * lensbench_core::mem::MIB;

/// 幾何 PSF の核（OpticStudio の Aberrations = Geometric）: 瞳の正方格子（一辺 n の各区間の中心、円の中）の波長 w の
/// 光線が像面に当たる点を、主波長の主光線の像点を中心に検出器の画素へ配る（重みは系のアポダイゼーションの強度、
/// けられた光線は除く）。和を 1 にした奇数の一辺の核
fn geo_kernel(
    s: &System,
    field: FieldSel,
    w: usize,
    n: usize,
    pixel: f64,
    reach: usize,
) -> Result<(usize, Vec<f64>)> {
    if n < 2 {
        invalid!("image simulation: geometric PSF pupil grid {n}");
    }
    let c = s.try_trace(field, &[0.0], &[0.0], Some(s.primary), None, false)?;
    if !c.traced(0) {
        return Err(lensbench_core::Error::Invalid(s.advise_aiming(
            "image simulation: the chief ray doesn't reach the image (geometric PSF)",
            true,
        ))
        .with_code(lensbench_core::error::code::PUPIL_VIGNETTED));
    }
    let c0 = (c.rays[0].xyz[0], c.rays[0].xyz[1]);
    let (px, py) = lensbench_core::opd::pupil_grid(n);
    let t = s.try_trace(field, &px, &py, Some(w), None, false)?;
    let wts = crate::analysis::apodized(s, field, &px, &py, &vec![1.0; px.len()])?;
    let pts: Vec<(f64, f64, f64)> = (0..px.len())
        .filter(|&i| t.ok(i) && wts[i] > 0.0)
        .map(|i| (t.rays[i].xyz[0] - c0.0, t.rays[i].xyz[1] - c0.1, wts[i]))
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .collect();
    if pts.is_empty() {
        invalid!(code = lensbench_core::error::code::ALL_VIGNETTED; "image simulation: no ray of the pupil reaches the image (geometric PSF)");
    }
    // 核は検出器の端から端まで（reach 画素）で切る: 元の画像は検出器の上に置くので、それより遠くへ行く光は検出器に
    // 届かない。和は切る前の全部の光線の重みで割る（切った光は失われる）。前は光束の広がりで核を取り、像面が焦点から
    // 大きく外れた系（光束が検出器の 70 倍）で核が一辺 3 万画素を超えてメモリを使い切っていた
    let tot: f64 = pts.iter().map(|p| p.2).sum();
    let lim = reach as f64 + 1.0;
    let pts: Vec<(f64, f64, f64)> = pts
        .into_iter()
        .filter(|p| (p.0 / pixel).abs() <= lim && (p.1 / pixel).abs() <= lim)
        .collect();
    let half = pts
        .iter()
        .fold(0.0f64, |a, p| a.max(p.0.abs()).max(p.1.abs()));
    let r = (half / pixel).ceil() as usize + 1;
    let m = 2 * r + 1;
    let mut k = vec![0.0; m * m];
    for &(x, y, wt) in &pts {
        splat(&mut k, m, m, x / pixel + r as f64, r as f64 - y / pixel, wt);
    }
    for v in &mut k {
        *v /= tot;
    }
    Ok((m, k))
}

/// 帯域の限られた補間の窓の半幅 [標本]
const LANCZOS: f64 = 8.0;

/// ランチョスの補間の重み（標本からの距離 t [標本]。帯域がナイキストより少し下までなら、標本の間の値がほぼ厳密に戻る）
fn lanczos(t: f64) -> f64 {
    if t == 0.0 {
        return 1.0;
    }
    if t.abs() >= LANCZOS {
        return 0.0;
    }
    let a = std::f64::consts::PI * t;
    a.sin() / a * (a / LANCZOS).sin() / (a / LANCZOS)
}

/// 1 方向の、PSF の標本（位置 xs、等間隔）から核の画素 0〜2 r への重み。標本の間を補間した曲線に、画素の幅の三角形
/// （元の画素の幅と検出器の画素の幅の畳み込み）を掛けて積分する。返り値は画素ごとの (始めの標本, 重みの列)
fn kernel_weights(xs: &[f64], pixel: f64, r: usize, sign: f64) -> Vec<(usize, Vec<f64>)> {
    let step = if xs.len() > 1 { xs[1] - xs[0] } else { 0.0 };
    // 1 つの標本の幅を q 個の点に分けて積分する（点の間隔を画素の半分以下に）
    let q = ((2.0 * step.abs() / pixel).ceil() as usize).clamp(1, 4096);
    let mut rows = vec![(usize::MAX, Vec::new()); 2 * r + 1];
    for k in 0..xs.len() * q {
        // 標本の番号で測った点の位置
        let t = (k as f64 + 0.5) / q as f64 - 0.5;
        let c = sign * (xs[0] + t * step) / pixel + r as f64;
        let near = |a: f64| a.clamp(0.0, xs.len() as f64 - 1.0) as usize;
        // 間隔が画素より細かければ補間は要らない
        let (i0, h): (usize, Vec<f64>) = if q == 1 {
            (k, vec![1.0])
        } else {
            let (a, b) = ((t - LANCZOS).ceil() as i64, (t + LANCZOS).floor() as i64);
            let sum: f64 = (a..=b).map(|i| lanczos(t - i as f64)).sum();
            let (i0, i1) = (near(a as f64), near(b as f64));
            let h = (i0..=i1).map(|i| lanczos(t - i as f64) / sum).collect();
            (i0, h)
        };
        for (n, w) in [
            (c.floor(), 1.0 - (c - c.floor())),
            (c.floor() + 1.0, c - c.floor()),
        ] {
            if n < 0.0 || n > (2 * r) as f64 || w == 0.0 {
                continue;
            }
            // 点は標本の順に進むので、始めの標本の番号も順に増える
            let (first, row) = &mut rows[n as usize];
            *first = (*first).min(i0);
            let at = i0 - *first;
            row.resize(row.len().max(at + h.len()), 0.0);
            for (v, x) in row[at..].iter_mut().zip(&h) {
                *v += x * w / q as f64;
            }
        }
    }
    rows
}

/// PSF の格子を検出器の画素（大きさ pixel）の核に積分する（和を 1 に）。PSF は瞳の自己相関で帯域が限られ、格子の間隔は
/// その限界なので、標本の間は帯域の限られた補間で埋める（標本を間隔の幅の四角や点とみなすと、その幅の分だけ余計にぼけるか、
/// 櫛になる）。返り値は (一辺 n（奇数）, 行優先の値。行 0 が +y)。核は [`geo_kernel`] と同じく検出器の端から端まで
/// （reach 画素）で切り、和は切る前の全部の光で割る（画素が PSF の格子よりずっと細かいとき、核がメモリを使い切らない）
#[doc(hidden)]
pub fn bin_kernel(p: &crate::psf::Psf, pixel: f64, reach: usize) -> (usize, Vec<f64>) {
    let (xs, ys) = (p.i.x(), p.i.y());
    let half_w = xs.iter().chain(ys).fold(0.0f64, |a, v| a.max(v.abs()));
    let r = ((half_w / pixel).ceil() as usize).min(reach) + 1;
    let cut = half_w / pixel > reach as f64;
    let n = 2 * r + 1;
    let (wx, wy) = (
        kernel_weights(xs, pixel, r, 1.0),
        kernel_weights(ys, pixel, r, -1.0),
    );
    let value = |v: f64| if v.is_finite() { v } else { 0.0 };
    // 先に行ごとに x の向きへ、次に列ごとに y の向きへ
    let across: Vec<Vec<f64>> = (p.i.rows())
        .map(|row| {
            (wx.iter())
                .map(|(i0, w)| {
                    let v = row.iter().skip(*i0).zip(w);
                    v.map(|(v, w)| value(*v) * w).sum()
                })
                .collect()
        })
        .collect();
    let mut k = vec![0.0; n * n];
    for (out, (j0, w)) in k.chunks_exact_mut(n).zip(&wy) {
        for (row, w) in across.iter().skip(*j0).zip(w) {
            for (o, v) in out.iter_mut().zip(row) {
                *o += v * w;
            }
        }
    }
    // 強度は負にならない（補間の誤差の分を切る）
    k.iter_mut().for_each(|v| *v = v.max(0.0));
    let tot: f64 = if cut {
        p.i.rows().flatten().map(|v| value(*v)).sum()
    } else {
        k.iter().sum()
    };
    if tot > 0.0 {
        for v in &mut k {
            *v /= tot;
        }
    }
    (n, k)
}

/// 画像の、0 でない値を囲む長方形だけ（左上が (x0, y0)、幅 w、行優先。全部 0 なら空）
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub struct Patch {
    pub x0: usize,
    pub y0: usize,
    pub w: usize,
    pub v: Vec<f64>,
}

impl Patch {
    /// 幅 w の画像 v から
    pub fn trim(v: Vec<f64>, w: usize) -> Patch {
        let (mut x, mut y) = ((usize::MAX, 0), (usize::MAX, 0));
        for (j, line) in v.chunks_exact(w).enumerate() {
            if let Some(a) = line.iter().position(|v| *v != 0.0) {
                let b = line.iter().rposition(|v| *v != 0.0).unwrap_or(a);
                x = (x.0.min(a), x.1.max(b + 1));
                y = (y.0.min(j), j + 1);
            }
        }
        if y.1 == 0 {
            return Patch {
                x0: 0,
                y0: 0,
                w: 0,
                v: Vec::new(),
            };
        }
        let cut = (v[y.0 * w..y.1 * w].chunks_exact(w))
            .flat_map(|line| &line[x.0..x.1])
            .copied();
        let mut out = Vec::with_capacity((x.1 - x.0) * (y.1 - y.0));
        out.extend(cut);
        Patch {
            x0: x.0,
            y0: y.0,
            w: x.1 - x.0,
            v: out,
        }
    }

    /// (画像の行の番号, その行の x0 からの値)
    fn rows(&self) -> impl Iterator<Item = (usize, &[f64])> {
        (self.v.chunks_exact(self.w.max(1)).enumerate()).map(|(j, line)| (self.y0 + j, line))
    }
}

/// 一辺 n までの核の [`convolve_sum`] のメモリ [バイト]: (和の格子 1 つ, 並べる組 1 つあたり複素数の格子 2 つ)
fn conv_bytes(w: usize, h: usize, n: usize) -> (u64, u64) {
    let len = |a: usize| crate::fft::smooth_len(a.saturating_add(n) - 1);
    let acc = lensbench_core::mem::size::C64.saturating_mul(area(len(w), len(h)));
    (acc, acc.saturating_mul(2))
}

/// 像 img（w × h の中の長方形）と核 ker（n × n、中心が原点）の組ごとの畳み込みの和（FFT、像の外は 0）。
/// 像と核を 1 つの複素数の格子（実部と虚部）に入れて 1 回の変換で両方の変換を得て、積を周波数の上で足し、逆変換は 1 回。
/// 格子の大きさは w + n − 1 以上の速い長さ（像の外へ回り込まない）。
/// held は呼び手がほかに持つ配列 [バイト]（予算からその分を引く）
#[doc(hidden)]
pub fn convolve_sum(
    items: &[(&Patch, &[f64], usize)],
    w: usize,
    h: usize,
    held: u64,
) -> Result<Vec<f64>> {
    let nmax = items.iter().map(|t| t.2).max().unwrap_or(1);
    let (pw, ph) = (
        crate::fft::smooth_len(w + nmax - 1),
        crate::fft::smooth_len(h + nmax - 1),
    );
    let (fwd, inv) = (
        crate::fft::Fft2::new(pw, ph, false),
        crate::fft::Fft2::new(pw, ph, true),
    );
    let zero = || vec![Complex::new(0.0, 0.0); pw * ph];
    let spectrum = |&(img, ker, n): &(&Patch, &[f64], usize)| -> Vec<Complex<f64>> {
        let r = n / 2;
        let mut z = zero();
        for (y, line) in img.rows() {
            for (z, v) in z[y * pw + img.x0..].iter_mut().zip(line) {
                z.re = *v;
            }
        }
        // 核の中心を原点に（負の添字は端に回す）
        for y in 0..n {
            for x in 0..n {
                let (px, py) = ((x + pw - r) % pw, (y + ph - r) % ph);
                z[py * pw + px].im = ker[y * n + x];
            }
        }
        fwd.process(&mut z);
        // 実の a・b の変換 A = (Z(k) + Z*(−k)) / 2、B = (Z(k) − Z*(−k)) / 2i から A·B = (Z(k)² − Z*(−k)²) / 4i
        let mut out = zero();
        for ky in 0..ph {
            for kx in 0..pw {
                let zk = z[ky * pw + kx];
                let zm = z[((ph - ky) % ph) * pw + (pw - kx) % pw].conj();
                out[ky * pw + kx] = (zk * zk - zm * zm) * Complex::new(0.0, -0.25);
            }
        }
        out
    };
    // 足す順を番号の順に決める（スレッドの数で値が変わらない）。並列に求めるのは決まった数ずつ（使う記憶を抑える。
    // メモリの予算に収まる数まで）
    const BATCH: usize = 8;
    let (sum, per) = conv_bytes(w, h, nmax);
    let batch_len = BATCH.min(lensbench_core::mem::parallel_beside(
        held.saturating_add(sum),
        per,
    ));
    let mut acc = zero();
    for batch in items.chunks(batch_len) {
        for v in lensbench_core::par::map_or_cancel(batch, spectrum)? {
            for (u, x) in acc.iter_mut().zip(&v) {
                *u += x;
            }
        }
    }
    inv.process(&mut acc);
    let sc = 1.0 / (pw * ph) as f64;
    let mut out = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] = acc[y * pw + x].re * sc;
        }
    }
    Ok(out)
}

/// acc += k ×（像 img（w × h の中の長方形）と核 ker（n × n、中心が原点）の畳み込み）を、核の 0 でない値ごとに像をずらして足す
/// （[`convolve_sum`] と同じ向き。像の外は 0）
fn shift_add(
    acc: &mut [f64],
    img: &Patch,
    w: usize,
    h: usize,
    ker: &[f64],
    n: usize,
    k: f64,
) -> Result<()> {
    let r = (n / 2) as i64;
    for ky in 0..n {
        lensbench_core::par::check_cancel()?;
        for kx in 0..n {
            let v = ker[ky * n + kx];
            if v == 0.0 {
                continue;
            }
            let (dx, dy) = (kx as i64 - r, ky as i64 - r);
            for (sy, line) in img.rows() {
                let y = sy as i64 + dy;
                if y < 0 || y >= h as i64 {
                    continue;
                }
                for (i, u) in line.iter().enumerate() {
                    let x = (img.x0 + i) as i64 + dx;
                    if x < 0 || x >= w as i64 {
                        continue;
                    }
                    acc[(y * w as i64 + x) as usize] += k * v * u;
                }
            }
        }
    }
    Ok(())
}

/// 像 img（w × h）と核 ker（n × n、中心が原点）の畳み込み（FFT、像の外は 0）
#[doc(hidden)]
pub fn convolve(img: &[f64], w: usize, h: usize, ker: &[f64], n: usize) -> Result<Vec<f64>> {
    assert_eq!(img.len(), w * h, "image size");
    convolve_sum(&[(&Patch::trim(img.to_vec(), w), ker, n)], w, h, 0)
}
