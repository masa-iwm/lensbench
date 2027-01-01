//! センサの面の照度: 瞳を隙間なく分けた三角形を像面へ写し、三角形のパワーを、写った先で重なる面積の割合で箱
//! （画素の整数倍）に配る。光線を点として数えると、光がセンサより広いときに光線の間の隙間で照度が大きく出る

use lensbench_core::system::Trace;
use lensbench_project::light::{Exposure, Sensor};
use serde_json::{json, Value};

pub(super) type P2 = [f64; 2];
type Tri = [P2; 3];

/// 三角形の点・線とみなす幅 [mm]（これより細いと、面積の割合が丸めで決まらない）
const THIN_MM: f64 = 1e-9;

/// 瞳の単位円を中心へ寄せる写像 r → sinh(βr) / sinh(β)。光源の光が瞳の中心の近くにしか入らないとき、光線と三角形を光の
/// ある所に集める（β = 0 はそのまま）。光源の出方は主光線（瞳の中心）からの離れで決まるので、寄せる先は中心でよい
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Gather {
    beta: f64,
}

impl Gather {
    /// パワーの半分が入る瞳の半径 half を、格子の半径 0.5 に置く（half が 0.5 以上ならそのまま）
    pub(super) fn new(half: f64) -> Self {
        let beta = if half > 0.0 && half < 0.5 {
            2.0 * (0.5 / half).acosh()
        } else {
            0.0
        };
        Gather { beta }
    }

    /// 写した点と、写像の面積の比
    pub(super) fn at(&self, x: f64, y: f64) -> (P2, f64) {
        let b = self.beta;
        let r = x.hypot(y);
        if b == 0.0 {
            return ([x, y], 1.0);
        }
        // r → 0 の倍率は β / sinh(β)
        let k = if r > 0.0 {
            (b * r).sinh() / (r * b.sinh())
        } else {
            b / b.sinh()
        };
        ([k * x, k * y], k * b * (b * r).cosh() / b.sinh())
    }
}

/// 瞳の単位円の三角形の分割: 正方形の格子 n × n を面積の比を保って円に写し、gather で中心へ寄せて、
/// 升を 2 つに割る
pub(super) struct PupilMesh {
    /// 節点の瞳座標
    pub nx: Vec<f64>,
    pub ny: Vec<f64>,
    /// 三角形の節点の番号
    pub tris: Vec<[usize; 3]>,
    /// 三角形の重心の瞳座標と、瞳の上の面積
    pub cx: Vec<f64>,
    pub cy: Vec<f64>,
    pub area: Vec<f64>,
}

impl PupilMesh {
    pub(super) fn new(n: usize, gather: Gather) -> Self {
        let n = n.max(2);
        let at = |i: usize| 2.0 * i as f64 / n as f64 - 1.0;
        let (mut nx, mut ny) = (Vec::new(), Vec::new());
        for j in 0..=n {
            for i in 0..=n {
                let [x, y] = square_to_disc(at(i), at(j));
                let ([x, y], _) = gather.at(x, y);
                nx.push(x);
                ny.push(y);
            }
        }
        let mut tris = Vec::new();
        for j in 0..n {
            for i in 0..n {
                let a = j * (n + 1) + i;
                let (b, c, d) = (a + 1, a + n + 1, a + n + 2);
                tris.push([a, b, d]);
                tris.push([a, d, c]);
            }
        }
        let (mut cx, mut cy, mut area) = (Vec::new(), Vec::new(), Vec::new());
        for t in &tris {
            cx.push(t.iter().map(|&k| nx[k]).sum::<f64>() / 3.0);
            cy.push(t.iter().map(|&k| ny[k]).sum::<f64>() / 3.0);
            area.push(polygon_area(&t.map(|k| [nx[k], ny[k]])));
        }
        PupilMesh {
            nx,
            ny,
            tris,
            cx,
            cy,
            area,
        }
    }

    /// 三角形ごとの像面での形 [mm]。trace は瞳座標の光線を像面まで追う。need の無い三角形は None。開口で切られる節点の
    /// 光線も位置は使う（三角形が通るかは重心の光線で決める）。節点の光線が止まる三角形は、重心のまわりの小さい三角形を
    /// 写して広げる（それも止まれば重心の点）
    pub(super) fn on_image(
        &self,
        trace: &dyn Fn(&[f64], &[f64]) -> Trace,
        need: &[bool],
    ) -> Vec<Option<Tri>> {
        let at = |t: &Trace, k: usize| t.traced(k).then(|| [t.rays[k].xyz[0], t.rays[k].xyz[1]]);
        let t = trace(&self.nx, &self.ny);
        let mut out: Vec<Option<Tri>> = (self.tris.iter().zip(need))
            .map(|(v, &need)| {
                let [a, b, c] = v.map(|k| if need { at(&t, k) } else { None });
                Some([a?, b?, c?])
            })
            .collect();
        for (k, o) in out.iter_mut().enumerate() {
            if !need[k] || o.is_some() {
                continue;
            }
            const S: f64 = 1e-3;
            let c = [self.cx[k], self.cy[k]];
            let near = |c: f64, v: &[f64]| {
                let [p, q, r] = self.tris[k].map(|i| c + S * (v[i] - c));
                [c, p, q, r]
            };
            let (px, py) = (near(c[0], &self.nx), near(c[1], &self.ny));
            let t = trace(&px, &py);
            *o = at(&t, 0).map(|m| {
                [1, 2, 3].map(|q| match at(&t, q) {
                    Some(p) => [m[0] + (p[0] - m[0]) / S, m[1] + (p[1] - m[1]) / S],
                    None => m,
                })
            });
        }
        out
    }
}

/// 正方形 [-1, 1]² から単位円へ、面積の比を保つ写像
fn square_to_disc(a: f64, b: f64) -> P2 {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};
    if a == 0.0 && b == 0.0 {
        return [0.0, 0.0];
    }
    let (r, t) = if a.abs() >= b.abs() {
        (a, FRAC_PI_4 * b / a)
    } else {
        (b, FRAC_PI_2 - FRAC_PI_4 * a / b)
    };
    [r * t.cos(), r * t.sin()]
}

/// 多角形の面積
fn polygon_area(p: &[P2]) -> f64 {
    let Some(&o) = p.first() else {
        return 0.0;
    };
    let mut a = 0.0;
    for w in p[1..].windows(2) {
        a += (w[0][0] - o[0]) * (w[1][1] - o[1]) - (w[1][0] - o[0]) * (w[0][1] - o[1]);
    }
    0.5 * a.abs()
}

/// 凸の多角形 p を長方形 r（[下, 上] を x・y の順）で切る
fn clip(p: &[P2], r: [P2; 2]) -> Vec<P2> {
    let mut v = p.to_vec();
    for (q, [lo, hi]) in r.into_iter().enumerate() {
        for (at, sign) in [(lo, 1.0), (hi, -1.0)] {
            // 残す側で 0 以上
            let d = |p: &P2| sign * (p[q] - at);
            let mut out = Vec::with_capacity(v.len() + 1);
            for (i, a) in v.iter().enumerate() {
                let b = &v[(i + 1) % v.len()];
                let (da, db) = (d(a), d(b));
                if da >= 0.0 {
                    out.push(*a);
                }
                if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
                    let t = da / (da - db);
                    let mut c = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                    c[q] = at;
                    out.push(c);
                }
            }
            v = out;
        }
    }
    v
}

/// 像面に落ちた三角形 1 つ
pub(super) struct Hit {
    pub tri: Tri,
    /// 波長の番号
    pub wave: usize,
    /// 三角形の重心の瞳座標
    pub pupil: P2,
    /// パワー [W]
    pub w: f64,
    /// 電子数の毎秒
    pub e: f64,
    /// 色と偏光子の組ごとの電子数の毎秒（`Sensor::cells` の順）
    pub cells: Vec<f64>,
}

/// センサの面の箱（画素の整数倍）ごとに、三角形のパワーを配る割合
struct Boxes {
    /// 箱 1 つの画素の数 [x, y]
    pixels: [f64; 2],
    /// (箱の番号, 三角形の番号, 割合) を箱の順に並べたもの
    shares: Vec<([i64; 2], usize, f64)>,
    size: P2,
    pixel: P2,
}

impl Boxes {
    fn new(sn: &Sensor, hits: &[Hit], bins: usize) -> Self {
        let (size, pixel) = (sn.size_mm(), sn.pixel_mm());
        let half = size.map(|v| 0.5 * v);
        let face = [[-half[0], half[0]], [-half[1], half[1]]];
        // センサの中の光の広がり
        let mut ext = [[f64::MAX, f64::MIN]; 2];
        for h in hits {
            for p in clip(&h.tri, face) {
                for q in 0..2 {
                    ext[q] = [ext[q][0].min(p[q]), ext[q][1].max(p[q])];
                }
            }
        }
        let bins = bins.max(1) as f64;
        // 画素の格子にそろえた箱: 一辺は画素の整数倍で、光の広がりを bins 個に分けた大きさ以上、センサ以下
        let pixels: [f64; 2] = std::array::from_fn(|q| {
            let n = ((ext[q][1] - ext[q][0]).max(0.0) / (bins * pixel[q])).ceil();
            n.clamp(1.0, f64::from(sn.pixels[q]).max(1.0))
        });
        let mut out = Boxes {
            pixels,
            shares: Vec::new(),
            size,
            pixel,
        };
        for (k, h) in hits.iter().enumerate() {
            out.add(k, &h.tri);
        }
        out.shares.sort_by_key(|s| (s.0, s.1));
        out
    }

    /// 点 p の入る箱の番号（センサの外は None。上の端は最後の箱）
    fn index(&self, p: P2) -> Option<[i64; 2]> {
        let mut out = [0; 2];
        for q in 0..2 {
            let u = p[q] + 0.5 * self.size[q];
            if !(u >= 0.0 && u <= self.size[q]) {
                return None;
            }
            let step = self.pixels[q] * self.pixel[q];
            let last = (self.size[q] / step - 1e-9).ceil() as i64 - 1;
            out[q] = ((u / step).floor() as i64).clamp(0, last.max(0));
        }
        Some(out)
    }

    /// 箱 i の範囲（センサの端で切る）
    fn range(&self, i: [i64; 2]) -> [P2; 2] {
        std::array::from_fn(|q| {
            let step = self.pixels[q] * self.pixel[q];
            let (h, lo) = (0.5 * self.size[q], i[q] as f64 * step);
            [lo - h, (lo + step).min(self.size[q]) - h]
        })
    }

    fn add(&mut self, k: usize, t: &Tri) {
        let lo: P2 = std::array::from_fn(|q| t.iter().map(|p| p[q]).fold(f64::MAX, f64::min));
        let hi: P2 = std::array::from_fn(|q| t.iter().map(|p| p[q]).fold(f64::MIN, f64::max));
        let half = self.size.map(|v| 0.5 * v);
        if (0..2).any(|q| hi[q] < -half[q] || lo[q] > half[q]) {
            return;
        }
        // 全部が 1 つの箱の中
        if let (Some(a), Some(b)) = (self.index(lo), self.index(hi)) {
            if a == b {
                self.shares.push((a, k, 1.0));
                return;
            }
        }
        let area = polygon_area(t);
        // いちばん長い辺
        let len = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]);
        let (a, b) = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
            .into_iter()
            .max_by(|x, y| len(x.0, x.1).total_cmp(&len(y.0, y.1)))
            .unwrap_or((t[0], t[1]));
        let l = len(a, b);
        if area <= 0.5 * l * THIN_MM {
            // 点か線につぶれた三角形: 辺の上の点に等しく分ける（点は中の 1 つ）
            let step = (0..2)
                .map(|q| self.pixels[q] * self.pixel[q])
                .fold(f64::MAX, f64::min);
            let n = if l < THIN_MM {
                1
            } else {
                (8.0 * l / step).ceil().clamp(1.0, 4096.0) as usize
            };
            for i in 0..n {
                let u = (i as f64 + 0.5) / n as f64;
                if let Some(at) = self.index([a[0] + u * (b[0] - a[0]), a[1] + u * (b[1] - a[1])]) {
                    self.shares.push((at, k, 1.0 / n as f64));
                }
            }
            return;
        }
        let inside = |p: P2| std::array::from_fn(|q| p[q].clamp(-half[q], half[q]));
        let (Some(i0), Some(i1)) = (self.index(inside(lo)), self.index(inside(hi))) else {
            return;
        };
        for i in i0[0]..=i1[0] {
            for j in i0[1]..=i1[1] {
                let f = polygon_area(&clip(t, self.range([i, j]))) / area;
                if f > 0.0 {
                    self.shares.push(([i, j], k, f));
                }
            }
        }
    }

    /// 三角形ごとの値 v を配った和と、面積あたりの最大
    fn sum_peak(&self, v: impl Fn(usize) -> f64) -> (f64, f64) {
        let (mut sum, mut peak) = (0.0, 0.0f64);
        for b in self.shares.chunk_by(|a, b| a.0 == b.0) {
            let p: f64 = b.iter().map(|&(_, k, f)| f * v(k)).sum();
            let [x, y] = self.range(b[0].0);
            sum += p;
            peak = peak.max(p / ((x[1] - x[0]) * (y[1] - y[0])));
        }
        (sum, peak)
    }
}

/// 像面の窓の中の照度の地図の升目
#[derive(Debug, Clone, Copy)]
pub(super) struct Window {
    /// 窓の中心と大きさ [mm]
    pub center: P2,
    pub size: P2,
    /// 升の数 [x, y]
    pub cells: [usize; 2],
}

impl Window {
    /// 升 1 つの大きさ [mm]
    pub(super) fn step(&self) -> P2 {
        std::array::from_fn(|q| self.size[q] / self.cells[q] as f64)
    }

    /// 升の中心の座標（向き q）
    pub(super) fn axis(&self, q: usize) -> Vec<f64> {
        let (n, d) = (self.cells[q], self.step()[q]);
        (0..n)
            .map(|i| self.center[q] + (i as f64 + 0.5 - 0.5 * n as f64) * d)
            .collect()
    }

    /// 三角形ごとの値を升に配る割合。[`Window::map`] に渡す
    pub(super) fn shares(&self, hits: &[Hit]) -> Shares {
        let mut b = Boxes {
            pixels: [1.0; 2],
            shares: Vec::new(),
            size: self.size,
            pixel: self.step(),
        };
        for (k, h) in hits.iter().enumerate() {
            b.add(
                k,
                &h.tri
                    .map(|p| [p[0] - self.center[0], p[1] - self.center[1]]),
            );
        }
        b.shares.sort_by_key(|s| (s.0, s.1));
        Shares(b.shares)
    }

    /// 三角形ごとの値 v の、升ごとの面積あたりの値（升 j·nx + i、j は +y の向き）
    pub(super) fn map(&self, s: &Shares, v: impl Fn(usize) -> f64) -> Vec<f64> {
        let [nx, ny] = self.cells;
        let step = self.step();
        let mut out = vec![0.0; nx * ny];
        for &([i, j], k, f) in &s.0 {
            out[(j as usize).min(ny - 1) * nx + (i as usize).min(nx - 1)] += f * v(k);
        }
        for p in &mut out {
            *p /= step[0] * step[1];
        }
        out
    }
}

/// 三角形を升に配る割合（[`Window::shares`]）
pub(super) struct Shares(Vec<([i64; 2], usize, f64)>);

/// 1 画素の電子数の毎秒 rate から、飽和までの時間と、露光時間・その間の電子数
fn exposure_of(out: &mut Value, sn: &Sensor, rate: f64, exposure: Exposure) {
    if sn.full_well > 0.0 && rate > 0.0 {
        out["saturation_s"] = json!(sn.full_well / rate);
    }
    // 露光時間か、最も明るい画素の目標の電子数から要る露光時間
    let t = match exposure {
        Exposure::Time(t) => Some((t, "time")),
        Exposure::Target(e) if rate > 0.0 => Some((e / rate, "target")),
        _ => None,
    };
    if let Some((t, from)) = t {
        let e = rate * t;
        out["exposure_s"] = json!(t);
        out["exposure_from"] = json!(from);
        out["peak_pixel_e"] = json!(e);
        out["saturated"] = json!(sn.full_well > 0.0 && e >= sn.full_well);
    }
}

/// 飽和した検出器 det（照度の計算の `detector`）の注意
pub(super) fn saturation_note(det: &Value) -> Option<String> {
    let (e, t, full) = (
        det["peak_pixel_e"].as_f64()?,
        det["exposure_s"].as_f64()?,
        det["saturation_s"].as_f64()?,
    );
    (det["saturated"] == true).then(|| {
        format!(
            "detector {id}: the brightest pixel saturates; it would collect {e} e⁻, {x:.1} times its full well (the electrons shown are not cut at the full well)",
            id = det["id"].as_str().filter(|x| !x.is_empty()).unwrap_or("camera"),
            // 桁はカードの文と同じ
            e = lensbench_core::text::fmt_sig(e, 4),
            x = t / full,
        )
    })
}

/// 光束の開口が光源の光を切っているときの注意（row は光量の通し計算の 1 つの光束）。1 % までは出さない
pub(super) fn coupling_note(row: &Value) -> Option<String> {
    let c = row["coupled"].as_f64().filter(|c| *c < 0.99)?;
    Some(format!(
        "source {id}: {p:.1} % of its power is outside the aperture of the system and is not counted (set the aperture from the light source with a larger factor to take it in)",
        id = row["source"].as_str().unwrap_or_default(),
        p = (1.0 - c) * 100.0,
    ))
}

/// センサの面に落ちた光 hits から、面に入るパワー・照度・画素の電子数と、色と偏光子の組 cells ごとの電子数
pub(super) fn sensor_stats(
    sn: &Sensor,
    hits: &[Hit],
    cells: &[lensbench_project::light::PixelCell],
    bins: usize,
    exposure: Exposure,
) -> Value {
    let b = Boxes::new(sn, hits, bins);
    let [w, h] = b.size;
    let pixel = b.pixel[0] * b.pixel[1];
    let arrived: f64 = hits.iter().map(|r| r.w).sum();
    let (on, peak) = b.sum_peak(|k| hits[k].w);
    let (rate, peak_e) = b.sum_peak(|k| hits[k].e);
    let mut out = json!({
        "sensor_mm": [w, h], "pixel_mm": b.pixel,
        "arrived_w": arrived, "on_sensor_w": on, "electrons_per_s": rate,
        // センサの面全体の平均
        "mean_w_mm2": on / (w * h),
        "bin_pixels": b.pixels,
        "peak_w_mm2": peak, "peak_pixel_w": peak * pixel,
        "peak_pixel_e_per_s": peak_e * pixel,
    });
    exposure_of(&mut out, sn, peak_e * pixel, exposure);
    if !cells.is_empty() {
        // 組ごと: 同じ露光時間で、組の画素が光の最も明るい所にあるとみた電子の数
        let t = match out["exposure_s"].as_f64() {
            Some(t) => Exposure::Time(t),
            None => Exposure::Rate,
        };
        let rows: Vec<Value> = (cells.iter().enumerate())
            .map(|(j, c)| {
                let (rate, peak) = b.sum_peak(|k| hits[k].cells[j]);
                let mut r = json!({
                    "cell": c.name(),
                    "channel": c.channel.map(|x| x.name()),
                    "angle_deg": c.angle_deg,
                    "pixels_per_period": c.at.len(),
                    "electrons_per_s": rate,
                    "peak_pixel_e_per_s": peak * pixel,
                });
                exposure_of(&mut r, sn, peak * pixel, t);
                if let Some(o) = r.as_object_mut() {
                    // 露光時間は検出器の行にある
                    o.remove("exposure_s");
                    o.remove("exposure_from");
                }
                r
            })
            .collect();
        out["cells"] = json!(rows);
    }
    out
}
