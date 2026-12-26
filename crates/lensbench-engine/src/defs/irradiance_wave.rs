//! 像面の照度分布の回折の方法（[`super::irradiance`] の `method: diffraction`）。
//!
//! 像面の前の自由空間の始めの面で、光線から場を作る（振幅は光源の出方と透過率、位相は光路長）。それを像面まで伝え、
//! 波長ごとの |u|² を足す。パワーは光量の通し計算（光線の方法）にそろえる。絞りからその面までの間で出る回折は入らないので、
//! その面は焦点から離れている必要がある（近ければ注意を出す）

use lensbench_analysis::defs::ray_transmissions;
use lensbench_analysis::pop::{self, Beam, OutGrid, PopMethod, Prop, RayBeamOpts};
use lensbench_core::coating::C64;
use lensbench_core::{Error, FieldSel, Result, System};
use lensbench_project::light::{Camera, Exposure, LightSource};
use serde_json::Value;
use std::f64::consts::PI;

use super::irradiance::{blur, extent, light_at, Light, Map};
use super::power::{aperture_size, pupil_launch};
use super::sensor::{sensor_stats, Hit, Window, P2};

/// 長さの単位は λ d / 場の幅（一様な円のエアリーディスクの半径は 1.22）。計算する範囲の半幅の下限、光の幾何的な範囲の外に
/// 計算する幅、図の範囲に入れる幅
const REACH: f64 = 32.0;
const MARGIN: f64 = 10.0;
const SEEN: f64 = 6.0;
/// 出力の一辺の標本の数の上限（Fresnel・角スペクトルと、重い Rayleigh-Sommerfeld の積分）
const MOST: usize = 512;
const MOST_DIRECT: usize = 192;
/// 積分の核の位相の、入力の標本の間の差の上限 [rad]。超えたら入力の標本を増やす
const KERNEL_STEP: f64 = 1.0;
/// 検出器の値の、光の範囲の分け方（一辺）
const BINS: usize = 512;
/// 補間に使う標本の数（片側）
const TAPS: usize = 6;

/// 波長 1 つの場
struct Wave {
    /// 波長の番号
    w: usize,
    /// 場を作った面の後の場（パワーは W）
    beam: Beam,
    method: PopMethod,
    /// 像面で計算する正方形の範囲の中心と半幅、一辺の標本の数
    center: P2,
    half: f64,
    n: usize,
    /// 光が見える範囲 [下, 上]
    seen: [P2; 2],
}

/// 像面まで伝える場（波長ごと）
pub(super) struct Waves {
    /// 像面までの距離 [mm]
    d: f64,
    waves: Vec<Wave>,
}

/// 場を作る面: 像面の前の自由空間の始め。その後で光を切る面（絞りと、光線をけるもの）があれば、その最後の面
fn start_surface(s: &System, cut: impl Fn(usize) -> Result<bool>) -> Result<usize> {
    let img = s.image();
    let straight = !s.surfaces[img].moves_before();
    let free = |j: usize| {
        straight
            && !s.surfaces[j].ignore
            && [1.0, -1.0]
                .iter()
                .any(|&dir| pop::distance_to(s, j, img, dir).is_ok())
    };
    let first = (1..img)
        .rev()
        .skip_while(|&j| !free(j))
        .take_while(|&j| free(j) || s.surfaces[j].ignore)
        .filter(|&j| free(j))
        .last()
        .ok_or_else(|| {
            Error::Invalid(
                "method diffraction needs free space straight in front of the image surface (the image surface must not be tilted or decentered; if the surface before it tilts or decenters the space after it, put a flat dummy surface after that surface); otherwise use method rays".into(),
            )
        })?;
    for j in (first + 1..img).rev() {
        if free(j) && (j == s.stop() || cut(j)?) {
            return Ok(j);
        }
    }
    Ok(first)
}

impl Waves {
    /// hits は光線の方法の像面の三角形、grid は瞳の光線の数（一辺）
    pub(super) fn new(
        s: &System,
        f: FieldSel,
        src: &LightSource,
        hits: &[Hit],
        grid: usize,
        notes: &mut Vec<String>,
    ) -> Result<Waves> {
        let img = s.image();
        if s.surfaces[img].c != 0.0 {
            return Err(Error::Invalid(
                "method diffraction needs a flat image surface; use method rays".into(),
            ));
        }
        let hxy = s
            .try_trace(f, &[0.0], &[0.0], Some(s.primary), None, false)?
            .hx_hy;
        let spec = s.object_spec(hxy.0, hxy.1)?;
        let ap = match &src.emission {
            Some(_) => Some(aperture_size(s, f)?),
            None => None,
        };
        let apod = lensbench_core::pupil::ApodMap::new(s, f)?;
        // 瞳の面積あたりのパワー（光量の通し計算と同じ重み）
        let weight = |x: f64, y: f64, w: usize| match (&src.emission, ap) {
            (Some(e), Some(ap)) => e.weight(ap, x.hypot(y), s.wavelengths[w]),
            _ => apod.amp(x, y).powi(2),
        };
        // 瞳の光線が面 last までに運ぶパワー（相対値）
        let (gx, gy) = lensbench_core::opd::pupil_grid(grid);
        let power_to = |w: usize, last: Option<usize>| -> Result<f64> {
            let t = ray_transmissions(s, &pupil_launch(spec, hxy, &gx, &gy), w, last)?;
            Ok((t.iter().enumerate())
                .filter_map(|(k, t)| Some(weight(gx[k], gy[k], w) * (*t)?[0]))
                .sum())
        };
        let w0 = hits.first().map_or(s.primary, |h| h.wave);
        let lost = |a: f64, b: f64| b < a * (1.0 - 1e-6);
        let j = start_surface(s, |j| {
            Ok(lost(power_to(w0, Some(j - 1))?, power_to(w0, Some(j))?))
        })?;
        let at_start = light_at(s, f, hits, j)?;
        if std::f64::consts::SQRT_2 * at_start.rms < 10.0 * blur(s, f, hits, j)? {
            notes.push(format!(
                "the light is narrow (close to a focus) at surface {}, where the field is made from the rays: the diffraction before that surface is not included, and the map is not reliable",
                j
            ));
        }
        let mut out = Vec::new();
        let mut d = 0.0;
        let mut cut: f64 = 0.0;
        let mut shift: f64 = 0.0;
        for w in 0..s.wavelengths.len() {
            let here = || hits.iter().filter(move |h| h.wave == w);
            let arrived: f64 = here().map(|h| h.w).sum();
            if arrived <= 0.0 {
                continue;
            }
            // 面 j と像面の間でけられる分は場では切らない
            let part = power_to(w, None)? / power_to(w, Some(j))?;
            cut = cut.max(1.0 - part);
            let power = |px: &[f64], py: &[f64]| -> Result<Vec<f64>> {
                let t = ray_transmissions(s, &pupil_launch(spec, hxy, px, py), w, Some(j))?;
                // 開口の縁の外の光線は透過率が無いので、少し内側の光線のもので（場は格子の上の開口で切る）
                let (ix, iy): (Vec<f64>, Vec<f64>) =
                    px.iter().zip(py).map(|(x, y)| (0.9 * x, 0.9 * y)).unzip();
                let inner = ray_transmissions(s, &pupil_launch(spec, hxy, &ix, &iy), w, Some(j))?;
                let known: Vec<f64> = t.iter().flatten().map(|t| t[0]).collect();
                let mean = known.iter().sum::<f64>() / known.len().max(1) as f64;
                Ok((0..px.len())
                    .map(|k| {
                        let t = t[k].or(inner[k]).map_or(mean, |t| t[0]);
                        weight(px[k], py[k], w) * t
                    })
                    .collect())
            };
            // 光線の幾何的な範囲
            let e = extent(here());
            let center: P2 = e.map(|v| 0.5 * (v[0] + v[1]));
            let geo = (0.5 * (e[0][1] - e[0][0])).max(0.5 * (e[1][1] - e[1][0]));
            let mut n = 256;
            let wave = loop {
                let o = RayBeamOpts {
                    // 振幅は光線の間を直線で結ぶので、細いガウスでも合うように光線の方法より細かく
                    rays: 2 * grid + 1,
                    n,
                    ..Default::default()
                };
                let mut b = pop::beam_from_rays_weighted(s, f, Some(w), j, &o, &power)?.beam;
                b.normalize(arrived / part);
                d = pop::distance_to(s, j, img, b.dir)?;
                let (ex, ey) = pop::extent(&b);
                let reach = ex.max(ey);
                // 平行光は曲率を 0 にすると、傾いていても近軸の近似なしで伝わる
                if b.k() * b.pilot.curv.abs() * reach * reach < 2e-3 {
                    b.pilot.curv = 0.0;
                }
                // 出力の場の細かさは場の全体の幅で、回折の広がりはパワーの幅で決まる
                let lam = b.wl / b.index;
                let unit = lam * d / (2.0 * b.w);
                let half = (geo + MARGIN * unit).max(REACH * unit);
                // 方法と標本化は、粗い出力の格子で確かめる
                let probe = propagate(&b, d, PopMethod::Auto, center, [half; 2], [8; 2])?;
                let angular = probe.method == PopMethod::Angular;
                let direct = probe.method == PopMethod::Direct;
                let fine = if angular {
                    n >= 512
                } else {
                    // Rayleigh-Sommerfeld の核は近軸でないので、像面の範囲の端から来る差だけを見る
                    let step = if direct {
                        b.k() * b.dx * half / d
                    } else {
                        probe.kernel_step
                    };
                    step <= KERNEL_STEP || n >= if direct { 512 } else { 1024 }
                };
                if !fine {
                    n *= 2;
                    continue;
                }
                let mut step = 0.5 * lam * d / (2.0 * reach);
                if angular {
                    step = step.max(b.dx * (1.0 + b.pilot.curv * d).abs());
                }
                let most = if direct { MOST_DIRECT } else { MOST };
                let half = half.min((geo + SEEN * unit).max(0.5 * step * most as f64));
                let need = (2.0 * half / step).ceil();
                if need > 1.25 * most as f64 {
                    return Err(Error::Invalid(format!(
                        "the light on the image surface (half width {:.3e} mm) is too wide for method diffraction: its fringes are about {:.3e} mm fine; use method rays, which is accurate there",
                        geo,
                        2.0 * step
                    )));
                }
                // 近軸の近似で伝えると、向きの sin が u の光は d·(tan − sin) だけずれる
                if !direct && b.pilot.curv != 0.0 {
                    let u = (b.pilot.ax.hypot(b.pilot.ay) + b.pilot.curv.abs() * reach).min(0.99);
                    let off = d * (u / (1.0 - u * u).sqrt() - u);
                    if off > unit.max(0.01 * geo) {
                        shift = shift.max(off);
                    }
                }
                break Wave {
                    w,
                    method: probe.method,
                    center,
                    half,
                    n: (need as usize).clamp(8, most),
                    seen: e.map(|v| [v[0] - SEEN * unit, v[1] + SEEN * unit]),
                    beam: b,
                };
            };
            out.push(wave);
        }
        if cut > 1e-3 {
            notes.push(format!(
                "{:.1} % of the light is clipped at the image surface; this clipping is not in the map",
                100.0 * cut
            ));
        }
        if shift > 0.0 {
            notes.push(format!(
                "the light is propagated to the image surface with the paraxial approximation, which misplaces its edge by up to {:.3e} mm; use method rays for the position and size of the light",
                shift
            ));
        }
        Ok(Waves { d, waves: out })
    }

    /// 光が見える範囲（全部の波長）
    pub(super) fn extent(&self) -> [P2; 2] {
        let mut e = [[f64::MAX, f64::MIN]; 2];
        for w in &self.waves {
            for q in 0..2 {
                e[q] = [e[q][0].min(w.seen[q][0]), e[q][1].max(w.seen[q][1])];
            }
        }
        e
    }

    /// 角スペクトル（開口の近く）の標本の 2 倍より細かい升への注意。標本は場を作る格子と同じ細かさまでで、その間は
    /// 直線で補間するので、もっと細かい縞はならされる
    pub(super) fn smoothing(&self, win: &Window) -> Option<String> {
        let step = (self.waves.iter())
            .filter(|v| v.method == PopMethod::Angular)
            .map(|v| 2.0 * v.half / v.n as f64)
            .fold(0.0, f64::max);
        let [x, y] = win.step();
        (x.min(y) < 2.0 * step).then(|| {
            format!(
                "the cells are finer than the calculation close to an aperture: fringes finer than about {:.3e} mm are smoothed out, and the values there can be off by tens of percent; use larger cells",
                2.0 * step
            )
        })
    }

    /// 窓 win の図と、spots なら像面の標本ごとの光も。rays は光線の方法の三角形
    pub(super) fn map(&self, win: Window, rays: &[Hit], spots: bool) -> Result<(Map, Vec<Hit>)> {
        let size = win.cells[0] * win.cells[1];
        let (mut irradiance, mut electrons) = (vec![0.0; size], vec![0.0; size]);
        let mut out: Vec<Hit> = Vec::new();
        for v in &self.waves {
            // 1 W あたりの電子数の毎秒（組ごとの偏光子を通る割合は、光線の平均）
            let mut sum = (0.0, 0.0, Vec::new());
            for h in rays.iter().filter(|h| h.wave == v.w) {
                sum.0 += h.w;
                sum.1 += h.e;
                sum.2.resize(h.cells.len(), 0.0);
                for (a, b) in sum.2.iter_mut().zip(&h.cells) {
                    *a += b;
                }
            }
            let per_w = sum.1 / sum.0;
            let cells: Vec<f64> = sum.2.iter().map(|c| c / sum.0).collect();
            let step = 2.0 * v.half / v.n as f64;
            let zoomed = self.zoom(v, &win, step)?;
            let from = out.len();
            if spots || zoomed.is_none() {
                let p = propagate(&v.beam, self.d, v.method, v.center, [v.half; 2], [v.n; 2])?;
                squares(&p.beam, |tri, w| {
                    out.push(Hit {
                        tri,
                        wave: v.w,
                        pupil: [0.0; 2],
                        w,
                        e: w * per_w,
                        cells: cells.iter().map(|c| w * c).collect(),
                    })
                });
            }
            let map = zoomed.unwrap_or_else(|| {
                let here = &out[from..];
                win.map(&win.shares(here), |k| here[k].w)
            });
            for (k, m) in map.into_iter().enumerate() {
                irradiance[k] += m;
                electrons[k] += m * per_w;
            }
        }
        let (x, y) = (win.axis(0), win.axis(1));
        let light = Light::weigh(
            (irradiance.iter().enumerate())
                .map(|(k, &e)| ([x[k % win.cells[0]], y[k / win.cells[0]]], e)),
        );
        let map = Map {
            irradiance,
            electrons,
            arrived: self.waves.iter().map(|v| v.beam.power()).sum(),
            light,
            win,
        };
        Ok((map, out))
    }

    /// 升が標本の間隔 step より細かいとき、窓の升にそろえて計算し直した図（粗ければ None）
    fn zoom(&self, v: &Wave, win: &Window, step: f64) -> Result<Option<Vec<f64>>> {
        let cell = win.step();
        if cell[0].max(cell[1]) >= 2.0 * step {
            return Ok(None);
        }
        // 計算の範囲に掛かる升
        let range: [[usize; 2]; 2] = std::array::from_fn(|q| {
            let lo = win.center[q] - 0.5 * win.size[q];
            let at = |x: f64| ((x - lo) / cell[q]).clamp(0.0, win.cells[q] as f64);
            [
                at(v.center[q] - v.half).floor() as usize,
                at(v.center[q] + v.half).ceil() as usize,
            ]
        });
        let mut out = vec![0.0; win.cells[0] * win.cells[1]];
        let count = range.map(|r| r[1] - r[0]);
        if count.contains(&0) {
            return Ok(Some(out));
        }
        // 升の中の標本の数（一辺）
        let fine: [usize; 2] = std::array::from_fn(|q| (cell[q] / step).ceil().max(1.0) as usize);
        let half: P2 = std::array::from_fn(|q| 0.5 * count[q] as f64 * cell[q]);
        let center = std::array::from_fn(|q| {
            win.center[q] - 0.5 * win.size[q] + range[q][0] as f64 * cell[q] + half[q]
        });
        let n: [usize; 2] = std::array::from_fn(|q| count[q] * fine[q]);
        // 積分は重いので間隔 step の標本だけ計算し、間は補間する
        let coarse = half.map(|h| (2.0 * h / step).ceil().max(1.0) as usize);
        let m = coarse.map(|c| c + 2 * TAPS);
        let b = if v.method == PopMethod::Direct && m[0] * m[1] < n[0] * n[1] {
            let wide = std::array::from_fn(|q| half[q] * m[q] as f64 / coarse[q] as f64);
            let mut b = propagate(&v.beam, self.d, v.method, center, wide, m)?.beam;
            // 入力の中心からの球面波の位相を除くと、残る位相の細かさは入力の幅だけで決まる
            let (k, d) = (b.k(), self.d);
            b.u = (0..b.u.len())
                .map(|q| {
                    let (i, j) = (q % m[0], q / m[0]);
                    let r = (b.x(i) - v.beam.x0).hypot(b.y(j) - v.beam.y0).hypot(d);
                    b.field(i, j) * C64::from_polar(1.0, k * (r - d))
                })
                .collect();
            resample(&b, half, n)
        } else {
            propagate(&v.beam, self.d, v.method, center, half, n)?
                .beam
                .u
        };
        let share = 1.0 / (fine[0] * fine[1]) as f64;
        for (k, u) in b.iter().enumerate() {
            let (i, j) = (k % n[0] / fine[0], k / n[0] / fine[1]);
            out[(range[1][0] + j) * win.cells[0] + range[0][0] + i] += u.norm_sqr() * share;
        }
        Ok(Some(out))
    }
}

fn propagate(
    b: &Beam,
    d: f64,
    method: PopMethod,
    center: P2,
    half: P2,
    n: [usize; 2],
) -> Result<Prop> {
    let out = OutGrid {
        n: Some((n[0], n[1])),
        half: Some((half[0], half[1])),
        center: Some((center[0], center[1])),
    };
    pop::propagate(b, d, method, out)
}

/// 場 b.u を、同じ中心の半幅 half・n 標本の格子へ補間する（カイザー窓の sinc。b の標本は場の帯域の 2 倍の細かさで、
/// half の外に [`TAPS`] 標本の余裕がある）
fn resample(b: &Beam, half: P2, n: [usize; 2]) -> Vec<C64> {
    // 標本化の細かさ 2 倍での窓の形
    let beta = PI * TAPS as f64 / 2.0;
    let weights = |q: usize| -> Vec<(usize, [f64; 2 * TAPS])> {
        let (size, step) = [(b.nx, b.dx), (b.ny, b.dy)][q];
        (0..n[q])
            .map(|i| {
                let x = ((2 * i + 1) as f64 / n[q] as f64 - 1.0) * half[q];
                // 標本の番号で測った位置
                let at = x / step + 0.5 * (size as f64 - 1.0);
                let from = at.floor() as usize + 1 - TAPS;
                let mut w: [f64; 2 * TAPS] = std::array::from_fn(|k| {
                    let t = at - (from + k) as f64;
                    let r = (1.0 - (t / TAPS as f64).powi(2)).max(0.0).sqrt();
                    let sinc = if t == 0.0 {
                        1.0
                    } else {
                        (PI * t).sin() / (PI * t)
                    };
                    sinc * bessel_i0(beta * r)
                });
                let sum: f64 = w.iter().sum();
                w.iter_mut().for_each(|w| *w /= sum);
                (from, w)
            })
            .collect()
    };
    let (wx, wy) = (weights(0), weights(1));
    let zero = C64::new(0.0, 0.0);
    // x の向き、次に y の向き
    let rows: Vec<C64> = (0..b.ny)
        .flat_map(|j| {
            wx.iter().map(move |(from, w)| {
                let u = &b.u[j * b.nx + from..];
                w.iter().zip(u).fold(zero, |s, (w, u)| s + *u * *w)
            })
        })
        .collect();
    (wy.iter())
        .flat_map(|(from, w)| {
            let rows = &rows;
            (0..n[0]).map(move |i| {
                (w.iter().enumerate()).fold(zero, |s, (k, w)| s + rows[(from + k) * n[0] + i] * *w)
            })
        })
        .collect()
}

/// 第 1 種の変形ベッセル関数 I0（級数）
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..40 {
        term *= (0.5 * x / k as f64).powi(2);
        sum += term;
    }
    sum
}

/// 標本ごとの正方形を三角形 2 つに分けて、三角形とパワーを渡す
fn squares(b: &Beam, mut each: impl FnMut([P2; 3], f64)) {
    let (hx, hy) = (0.5 * b.dx, 0.5 * b.dy);
    for (k, u) in b.u.iter().enumerate() {
        let w = 0.5 * u.norm_sqr() * b.dx * b.dy;
        if w > 0.0 {
            let (x, y) = (b.x(k % b.nx), b.y(k / b.nx));
            let (a, c) = ([x - hx, y - hy], [x + hx, y + hy]);
            each([a, [c[0], a[1]], c], w);
            each([a, c, [a[0], c[1]]], w);
        }
    }
}

/// 標本ごとの光 spots から、検出器の値
pub(super) fn detector_stats(cam: &Camera, spots: &[Hit], exposure: Exposure) -> Value {
    let cells = match cam.sensor.filter {
        Some(_) => cam.sensor.cells(),
        None => Vec::new(),
    };
    sensor_stats(&cam.sensor, spots, &cells, BINS, exposure)
}
