//! カメラの中の補正（歪曲・倍率色収差・周辺光量）の後の像: 位置の引き伸ばしと、その場所の周波数の変わり方。
//!
//! カメラが直せるのは、色のチャンネル（R・G・B）ごとの画像の引き伸ばしだけ。チャンネル c の像の高さ r を g_c(r) に移すとき、
//! その場所では半径の向きに J_r = dg_c/dr 倍、円周の向きに J_t = g_c(r)/r 倍に伸びる。補正した画像の周波数 ν は、像面の
//! J ν に当たる。1 つのチャンネルの中の波長ごとのずれは残る。
//!
//! 点像の広がりの中では引き伸ばしを 1 次で表す。画素の補間・デモザイク・シャープ処理は入れない。

use crate::analysis::{otf_of_wave, MtfAxes};
use crate::sweep::FieldAxis;
use lensbench_core::coating::C64;
use lensbench_core::projection::Projection;
use lensbench_core::seidel::{distortion_points, distortion_ref, DistRef};
use lensbench_core::{invalid, par, FieldSel, Result, System, TanSag};

/// 色のチャンネルの数（R・G・B）
pub const CHANNELS: usize = 3;

/// 位置の直し方
#[derive(Debug, Clone, PartialEq)]
pub enum Stretch {
    /// 計算した収差をそのまま打ち消す
    Ideal { distortion: bool, lateral: bool },
    /// R・G・B ごとの多項式 g(r) = r (1 + k₁ρ² + k₂ρ⁴ + …)、ρ = r / 最大の像高
    Polynomial([Vec<f64>; CHANNELS]),
}

/// 補正の設定
#[derive(Debug, Clone, PartialEq)]
pub struct Correction {
    pub stretch: Stretch,
    /// 位置をどこまで直すか（0 で補正なし、1 で全部）
    pub amount: f64,
    /// 歪曲の無いときの像高の射影方式（None は系の設定）
    pub projection: Option<Projection>,
    /// チャンネルの境の波長 [µm]（B と G、G と R）
    pub split: [f64; 2],
}

/// チャンネル 1 つの、1 つの像高での引き伸ばし（1 次）
#[derive(Debug, Clone, Copy, PartialEq)]
struct Local {
    /// 像面の高さと、その補正の後の高さ
    from: f64,
    to: f64,
    /// 半径の向きと円周の向きの倍率
    radial: f64,
    around: f64,
}

impl Local {
    fn map(&self, r: f64) -> f64 {
        self.to + self.radial * (r - self.from)
    }

    /// amount まで直した引き伸ばし
    fn part(self, amount: f64) -> Local {
        let mix = |x: f64, none: f64| none + amount * (x - none);
        Local {
            from: self.from,
            to: mix(self.to, self.from),
            radial: mix(self.radial, 1.0),
            around: mix(self.around, 1.0),
        }
    }
}

/// 1 つの像高の結果
#[derive(Debug, Clone)]
pub struct Corrected {
    /// 主波長の主光線の像の高さ: 像面、補正の後、歪曲の無いとき
    pub height: f64,
    pub corrected: f64,
    pub ideal: f64,
    /// 主波長のチャンネルの引き伸ばし（半径の向き、円周の向き）
    pub stretch: [f64; 2],
    /// 波長ごとの主光線の、主波長の主光線からのずれ（半径の向き）: 補正の前と後
    pub lateral: Vec<[f64; 2]>,
    /// 周波数ごとの MTF: 補正の前と後
    pub before: TanSag<Vec<f64>>,
    pub after: TanSag<Vec<f64>>,
    /// MTF を出せない視野（全部けられるなど）の理由。このとき MTF は NaN
    pub missing: Option<String>,
}

impl Corrected {
    /// どの値も出せない視野（主光線が像面に届かない）
    pub fn none(waves: usize, freqs: usize, why: String) -> Corrected {
        let mtf = || TanSag::new(vec![f64::NAN; freqs], vec![f64::NAN; freqs]);
        Corrected {
            height: f64::NAN,
            corrected: f64::NAN,
            ideal: f64::NAN,
            stretch: [f64::NAN; 2],
            lateral: vec![[f64::NAN; 2]; waves],
            before: mtf(),
            after: mtf(),
            missing: Some(why),
        }
    }
}

/// 像高の傾きを取る正規化視野の刻み
const STEP: f64 = 1e-4;

/// 補正を当てる系（回転対称で、像面が長さで測れるもの）
pub struct Corrector<'a> {
    s: &'a System,
    axis: FieldAxis,
    set: Correction,
    ideal: DistRef,
    /// 半径の向き（像面の局所座標の単位ベクトル。視野を振る向きの像の側）
    out: [f64; 2],
    /// 最大の像高
    top: f64,
    /// 使う波長と、そのチャンネル・ウェイト
    waves: Vec<(usize, usize, f64)>,
    primary: usize,
}

/// 1 つの波長の OTF（周波数の並び）と、ずれの量・周波数の番号から、足す値を選ぶ
type PickOtf<'a> = &'a dyn Fn(&TanSag<Vec<C64>>, f64, usize) -> C64;

impl<'a> Corrector<'a> {
    pub fn new(s: &'a System, axis: FieldAxis, set: Correction) -> Result<Corrector<'a>> {
        if s.afocal {
            invalid!("the correction needs a focused image (the image space is afocal)");
        }
        if !s.symmetric() {
            invalid!("the correction needs a rotationally symmetric system");
        }
        if !(set.split[0] < set.split[1]) {
            invalid!("the wavelengths between the color channels must increase");
        }
        if !(0.0..=1.0).contains(&set.amount) {
            invalid!("amount {}: must be from 0 to 1", set.amount);
        }
        let channel = |w: usize| {
            let um = s.wave(w).mm() * 1e3;
            // R・G・B の順
            2 - set.split.iter().filter(|x| um >= **x).count()
        };
        let waves: Vec<_> = (0..s.wavelengths.len())
            .filter(|&w| s.weights[w] > 0.0)
            .map(|w| (w, channel(w), s.weights[w]))
            .collect();
        if waves.is_empty() {
            invalid!("no weighted wavelength");
        }
        let edge = chief(s, axis, 1.0, s.primary)?;
        let top = edge[0].hypot(edge[1]);
        if !(top > 0.0) {
            invalid!("the correction needs a field other than the axis");
        }
        Ok(Corrector {
            s,
            axis,
            ideal: distortion_ref(
                s,
                set.projection.as_ref().unwrap_or(&s.projection),
                s.primary,
                None,
            )?,
            out: edge.map(|v| v / top),
            top,
            primary: channel(s.primary),
            waves,
            set,
        })
    }

    fn along(&self, p: [f64; 2]) -> f64 {
        p[0] * self.out[0] + p[1] * self.out[1]
    }

    /// 正規化視野 h の波長 w の主光線の像の高さ
    fn height(&self, h: f64, w: usize) -> Result<f64> {
        Ok(self.along(chief(self.s, self.axis, h, w)?))
    }

    /// 歪曲の無い像の高さ
    fn ideal(&self, h: f64) -> Result<f64> {
        let FieldSel::Norm(x, y) = self.axis.sel(h) else {
            invalid!("field {h}");
        };
        let (_, q) = distortion_points(self.s, self.s.primary, (x, y), &self.ideal)?;
        Ok(self.along(q))
    }

    /// チャンネル c の像の高さ（波長のウェイトの平均）。光の無いチャンネルは主波長
    fn channel(&self, h: f64, c: usize) -> Result<f64> {
        let (mut sum, mut total) = (0.0, 0.0);
        for &(w, _, k) in self.waves.iter().filter(|x| x.1 == c) {
            sum += k * self.height(h, w)?;
            total += k;
        }
        if total > 0.0 {
            Ok(sum / total)
        } else {
            self.height(h, self.s.primary)
        }
    }

    /// 理想の補正の、像面の高さと行き先
    fn pair(&self, h: f64, c: usize, distortion: bool, lateral: bool) -> Result<[f64; 2]> {
        let green = self.height(h, self.s.primary)?;
        let from = if lateral { self.channel(h, c)? } else { green };
        let to = if distortion { self.ideal(h)? } else { green };
        Ok([from, to])
    }

    /// 正規化視野 h の、チャンネル c の引き伸ばし
    fn local(&self, h: f64, c: usize) -> Result<Local> {
        let full = match &self.set.stretch {
            Stretch::Ideal {
                distortion,
                lateral,
            } => {
                let at = |h| self.pair(h, c, *distortion, *lateral);
                let (a, m) = (at(h - STEP)?, at(h)?);
                let (df, dt) = match at(h + STEP) {
                    Ok(b) => (b[0] - a[0], b[1] - a[1]),
                    // 射影方式の表・式の終わりの視野などで外側に届かなければ、内側の 3 点で微分する
                    Err(e) if h == 0.0 => return Err(e),
                    Err(_) => {
                        let c = at(h - 2.0 * STEP)?;
                        let slope = |i: usize| 3.0 * m[i] - 4.0 * a[i] + c[i];
                        (slope(0), slope(1))
                    }
                };
                if !(df > 0.0) {
                    invalid!("the image height doesn't increase at the normalized field {h}; the distortion can't be undone");
                }
                let radial = dt / df;
                Local {
                    from: m[0],
                    to: m[1],
                    radial,
                    around: if h == 0.0 { radial } else { m[1] / m[0] },
                }
            }
            Stretch::Polynomial(k) => {
                let r = self.height(h, self.s.primary)?;
                let q = (r / self.top).powi(2);
                let (mut g, mut d, mut p) = (1.0, 1.0, 1.0);
                for (i, k) in k[c].iter().enumerate() {
                    p *= q;
                    g += k * p;
                    d += (2 * i + 3) as f64 * k * p;
                }
                if !(d > 0.0) {
                    invalid!("the polynomial of the correction folds the image at the normalized field {h}");
                }
                Local {
                    from: r,
                    to: r * g,
                    radial: d,
                    around: g,
                }
            }
        };
        Ok(full.part(self.set.amount))
    }

    /// 正規化視野 h（0 以上）の補正の前と後。MTF は周波数 freqs [cycles/mm]、n は瞳の求積の点数の目安
    pub fn at(&self, h: f64, freqs: &[f64], n: Option<usize>) -> Result<Corrected> {
        let s = self.s;
        let field = self.axis.sel(h);
        let green = self.height(h, s.primary)?;
        let maps = (0..CHANNELS)
            .map(|c| self.local(h, c))
            .collect::<Result<Vec<_>>>()?;
        let corrected = maps[self.primary].map(green);
        let lateral = (0..s.wavelengths.len())
            .map(|w| {
                let r = self.height(h, w)?;
                let c = self.waves.iter().find(|x| x.0 == w).map(|x| x.1);
                let moved = c.map_or(f64::NAN, |c| maps[c].map(r) - corrected);
                Ok([r - green, moved])
            })
            .collect::<Result<Vec<_>>>()?;
        // 子午の向きが半径の外向きと逆なら、位相の符号も逆
        let tangential = crate::analysis::mtf_tangential(s, field, MtfAxes::Field)?;
        let way = tangential.map_or(1.0, |t| self.along(t).signum());
        let nf = freqs.len();
        let multi = self.waves.len() > 1;
        let each = par::try_map(&self.waves, |&(w, c, _)| -> Result<_> {
            par::check_cancel()?;
            let m = maps[c];
            let list: Vec<f64> = [1.0, m.radial, m.around]
                .iter()
                .flat_map(|k| freqs.iter().map(move |f| k * f))
                .collect();
            let o = otf_of_wave(s, field, w, n, &list, MtfAxes::Field)?;
            let k = lensbench_core::pupil::wave_weight(s, field, w, multi, None)?;
            // 主波長の主光線が、このチャンネルでは corrected からどれだけずれた所に来るか
            let off = way * (m.map(green) - corrected);
            Ok((k, o, off))
        });
        let place = Corrected {
            height: green,
            corrected,
            ideal: self.ideal(h)?,
            stretch: [maps[self.primary].radial, maps[self.primary].around],
            lateral,
            ..Corrected::none(0, nf, String::new())
        };
        let each = match each {
            Ok(v) => v,
            Err(e) if crate::defs::field_skipped(&e) => {
                return Ok(Corrected {
                    missing: Some(e.warning_text().to_string()),
                    ..place
                })
            }
            Err(e) => return Err(e),
        };
        let total: f64 = each.iter().map(|x| x.0).sum();
        if !(total > 0.0) {
            invalid!("no weighted wavelength");
        }
        let sum = |g: PickOtf| -> Vec<f64> {
            (0..nf)
                .map(|i| {
                    let z: C64 = each.iter().map(|(k, o, off)| g(o, *off, i) * *k).sum();
                    (z / total).norm()
                })
                .collect()
        };
        let turn = std::f64::consts::TAU;
        Ok(Corrected {
            before: TanSag::new(sum(&|o, _, i| o.tan[i]), sum(&|o, _, i| o.sag[i])),
            after: TanSag::new(
                sum(&|o, off, i| o.tan[nf + i] * C64::cis(-turn * freqs[i] * off)),
                sum(&|o, _, i| o.sag[2 * nf + i]),
            ),
            missing: None,
            ..place
        })
    }
}

/// 正規化視野 h の波長 w の主光線の像面の点
fn chief(s: &System, axis: FieldAxis, h: f64, w: usize) -> Result<[f64; 2]> {
    let t = s.try_trace(axis.sel(h), &[0.0], &[0.0], Some(w), None, false)?;
    if !t.traced(0) {
        invalid!(code = lensbench_core::error::code::CHIEF_RAY_MISSED; "the chief ray of the normalized field {h} doesn't reach the image");
    }
    Ok([t.rays[0].xyz[0], t.rays[0].xyz[1]])
}

// ------------------------------------------------------------------------------------------ 画像

/// 画像に当てる理想の補正
#[derive(Debug, Clone, PartialEq)]
pub struct ImageFix {
    pub distortion: bool,
    pub lateral: bool,
    pub vignetting: bool,
    /// どこまで直すか（0〜1）
    pub amount: f64,
    /// 歪曲の無いときの像高の射影方式（None は系の設定）
    pub projection: Option<Projection>,
}

/// 画像に写っているもの。写っていないものを直すと、逆にずれや明るさのむらが付く
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    /// 相対照度
    pub light: bool,
    /// 倍率色収差（PSF をかけない像は、どのチャンネルも主波長の主光線の位置に置く）
    pub color: bool,
}

/// 像高を振る刻み（正規化視野）と、振る点の数の上限（最大の視野の 4 倍まで）
const TABLE_STEP: f64 = 1.0 / 64.0;
const TABLE_MAX: usize = 256;

/// 検出器の画像（像面の center を中心に、画素の大きさ pixel、チャンネルごとの (波長, ウェイト) が channels）を補正した画像。
/// 画素の数と大きさは同じで、中心は center の補正の後の位置。補正の後の位置から像面の位置を求めて 3 次の補間で読む
/// （カメラの中と同じく、補間によるぼけがわずかに入る）。画像に写っていないもの（shown）は直さず、注意を返す
pub fn correct_image(
    s: &System,
    im: &crate::imagesim::SimImage,
    center: (f64, f64),
    pixel: f64,
    channels: &[Vec<(usize, f64)>],
    shown: Shown,
    fix: &ImageFix,
) -> Result<(crate::imagesim::SimImage, Vec<String>)> {
    let mut notes = Vec::new();
    // 視野が実の主光線で決まる系の像は、視野の割りのとおりに並ぶ（歪曲が写っていない）ので、直すと逆に歪む
    let mut fix = fix.clone();
    if fix.distortion && lensbench_core::seidel::field_by_ray(s) {
        fix.distortion = false;
        notes.push(
            "the image does not show the distortion of the system, so the distortion is not corrected in it"
                .to_string(),
        );
    }
    if fix.lateral && !shown.color {
        fix.lateral = false;
        notes.push("the image does not show the lateral color of the system (no point spread function is applied), so the lateral color is not corrected in it".to_string());
    }
    if fix.vignetting && !shown.light {
        fix.vignetting = false;
        notes.push("the image does not include the relative illumination, so there is no light falloff to correct in it".to_string());
    }
    let set = Correction {
        stretch: Stretch::Ideal {
            distortion: fix.distortion,
            lateral: fix.lateral,
        },
        amount: fix.amount,
        projection: fix.projection,
        split: [0.5, 0.6],
    };
    let axis = FieldAxis::Y;
    let k = Corrector::new(s, axis, set)?;
    if fix.lateral && channels.len() == 1 {
        notes.push("a gray image has one channel, so its lateral color can't be corrected (use an RGB image)".to_string());
    }
    let lateral = fix.lateral && channels.len() > 1;
    let (w, h) = (im.width, im.height);
    let far =
        (center.0.abs() + 0.5 * w as f64 * pixel).hypot(center.1.abs() + 0.5 * h as f64 * pixel);
    // 像高を中心から外へ振った表: 主波長の高さと、チャンネルごとの (補正の後, 像面)
    let mut green = Vec::new();
    let mut tables = vec![Vec::<[f64; 2]>::new(); channels.len()];
    let mut whole = false;
    for i in 0..=TABLE_MAX {
        par::check_cancel()?;
        // 軸上は比（像面 / 補正の後）が 0/0 なので、すぐそばで
        let t = if i == 0 { 1e-3 } else { i as f64 * TABLE_STEP };
        let row = || -> Result<(f64, Vec<[f64; 2]>)> {
            let g = k.height(t, s.primary)?;
            let to = if fix.distortion { k.ideal(t)? } else { g };
            let one = |c: &Vec<(usize, f64)>| -> Result<[f64; 2]> {
                let mut from = g;
                if lateral {
                    let total: f64 = c.iter().map(|x| x.1).sum();
                    from = 0.0;
                    for &(w, k1) in c {
                        from += k1 / total * k.height(t, w)?;
                    }
                }
                Ok([from + fix.amount * (to - from), from])
            };
            Ok((g, channels.iter().map(one).collect::<Result<_>>()?))
        };
        let Ok((g, row)) = row() else { break };
        // 像の高さが増えなくなったら、その先は 1 対 1 に戻せない
        let folds = |a: Option<f64>, b: f64| !b.is_finite() || a.is_some_and(|a| b <= a);
        if folds(green.last().map(|x: &[f64; 2]| x[0]), g)
            || (tables.iter().zip(&row)).any(|(v, r)| {
                folds(v.last().map(|x| x[0]), r[0]) || folds(v.last().map(|x| x[1]), r[1])
            })
        {
            break;
        }
        green.push([g, t]);
        for (v, r) in tables.iter_mut().zip(&row) {
            v.push(*r);
        }
        if g > far && row.iter().all(|r| r[0] > far && r[1] > far) {
            whole = true;
            break;
        }
    }
    if !whole {
        notes.push(
            "the correction can't be computed out to the corners of the image; they are left black"
                .to_string(),
        );
    }
    let curve = |x: Vec<f64>, y: Vec<f64>| {
        lensbench_core::pchip::Pchip::new(x, y).ok_or_else(|| {
            lensbench_core::Error::Invalid(
                "the correction of the image can't be computed: too few fields reach the image"
                    .into(),
            )
        })
    };
    let inverse = (tables.iter())
        .map(|v| {
            curve(
                v.iter().map(|r| r[0]).collect(),
                v.iter().map(|r| r[1] / r[0]).collect(),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    // 相対照度（像面の主波長の高さに対する）。光の来ない視野は暗いまま
    let light = if fix.vignetting {
        let step = (green.len() / 32).max(1);
        let pick: Vec<[f64; 2]> = green.iter().copied().step_by(step).collect();
        let pick = [pick, green.last().copied().into_iter().collect()].concat();
        let mut x: Vec<[f64; 2]> = Vec::new();
        let got = par::map(&pick, |g| {
            let e = crate::illum::relative_illumination(s, axis.sel(g[1]), s.primary, 64);
            [g[0], e.unwrap_or(0.0)]
        });
        for g in got {
            if x.last().is_none_or(|l| g[0] > l[0]) {
                x.push(g);
            }
        }
        Some(curve(
            x.iter().map(|g| g[0]).collect(),
            x.iter().map(|g| g[1]).collect(),
        )?)
    } else {
        None
    };
    let (first, last) = (green[0][0], green[green.len() - 1][0]);
    // 画像の中心の補正の後の位置（主波長）
    let grow = {
        let r = center.0.hypot(center.1);
        let near = green.partition_point(|g| g[0] < r).min(green.len() - 1);
        if r > first && fix.distortion {
            let t = green[near][1] * r / green[near][0];
            1.0 + fix.amount * (k.ideal(t)? / k.height(t, s.primary)? - 1.0)
        } else {
            1.0
        }
    };
    let mid = (center.0 * grow, center.1 * grow);
    let rows: Vec<usize> = (0..h).collect();
    let out = (im.channels.iter().zip(&inverse).zip(&tables))
        .map(|((src, inv), table)| {
            let end = table[table.len() - 1][0];
            let lines = par::map(&rows, |&j| {
                let y = mid.1 + (0.5 * h as f64 - 0.5 - j as f64) * pixel;
                (0..w)
                    .map(|i| {
                        let x = mid.0 + (i as f64 + 0.5 - 0.5 * w as f64) * pixel;
                        let r = x.hypot(y);
                        if r > end {
                            return 0.0;
                        }
                        let Some(q) = inv.eval(r.max(table[0][0])) else {
                            return 0.0;
                        };
                        let (u, v) = (x * q, y * q);
                        let col = (u - center.0) / pixel + 0.5 * w as f64 - 0.5;
                        let row = 0.5 * h as f64 - 0.5 - (v - center.1) / pixel;
                        let e = light
                            .as_ref()
                            .map_or(1.0, |l| l.eval((r * q).clamp(first, last)).unwrap_or(0.0));
                        if !(e > 0.0) {
                            return 0.0;
                        }
                        cubic(src, w, h, col, row).max(0.0) * e.powf(-fix.amount)
                    })
                    .collect::<Vec<f64>>()
            });
            lines.concat()
        })
        .collect();
    let image = crate::imagesim::SimImage {
        width: w,
        height: h,
        channels: out,
    };
    Ok((image, notes))
}

/// 画像 v（w × h）の (列, 行) の値（3 次の補間、Catmull-Rom。画像の外の画素は端の値、半画素より外の点は 0）
fn cubic(v: &[f64], w: usize, h: usize, col: f64, row: f64) -> f64 {
    if !(col >= -0.5 && row >= -0.5 && col <= w as f64 - 0.5 && row <= h as f64 - 0.5) {
        return 0.0;
    }
    let weights = |t: f64| {
        let (t2, t3) = (t * t, t * t * t);
        [
            0.5 * (-t3 + 2.0 * t2 - t),
            0.5 * (3.0 * t3 - 5.0 * t2 + 2.0),
            0.5 * (-3.0 * t3 + 4.0 * t2 + t),
            0.5 * (t3 - t2),
        ]
    };
    let (c0, r0) = (col.floor(), row.floor());
    let (wx, wy) = (weights(col - c0), weights(row - r0));
    let at = |k: f64, n: usize| k.clamp(0.0, (n - 1) as f64) as usize;
    let mut sum = 0.0;
    for (j, wj) in wy.iter().enumerate() {
        let y = at(r0 + j as f64 - 1.0, h);
        for (i, wi) in wx.iter().enumerate() {
            sum += wj * wi * v[y * w + at(c0 + i as f64 - 1.0, w)];
        }
    }
    sum
}
