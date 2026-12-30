//! 像面の照度分布（`irradiance`）: 光源のパワー・スペクトル・出方と、コーティングの損失・ケラレを入れて、像面（カメラが
//! あればセンサ）の照度の図を出す。計算は光量の通し計算（[`super::power`]）と同じ光線と、瞳を分けた三角形
//! （[`super::sensor`]）で、幾何光学（回折は入らない）。`method` を `diffraction` にすると、像面の前の自由空間の始めに
//! 光線から作った場を像面まで伝える（[`super::irradiance_wave`]）

use lensbench_core::mem::Load;
use lensbench_core::{Error, FieldSel, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use lensbench_analysis::{Analysis, Cx, Meta, Saved, Variant};
use lensbench_export::table;
use lensbench_project::light::{Camera, Exposure};

use super::irradiance_wave::{detector_stats, Waves};
use super::power::{
    beam_source, detector_camera, pupil_launch, run_beam, BeamIn, PowerParams, Resolved, Want,
};
use super::sensor::{Hit, Window, P2};

/// 図の範囲
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Area {
    /// The whole sensor when a detector with a sensor sits at the image surface, otherwise the extent of the light
    #[default]
    Auto,
    /// The whole sensor
    Sensor,
    /// The extent of the light on the image surface
    Light,
}

/// 計算の方法
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Method {
    /// Geometrical optics (no diffraction)
    #[default]
    Rays,
    /// The field made from the rays is propagated to the image surface, with diffraction
    Diffraction,
}

/// 照度分布の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct IrradianceParams {
    /// Field number (from 1)
    #[schemars(extend("x-min" = 1))]
    pub field: usize,
    /// How to compute the map
    pub method: Method,
    /// Power of the light source (the project's light source if omitted; 1 W without one)
    #[schemars(extend("x-unit" = "W"))]
    pub power: Option<f64>,
    /// Area of the map
    pub area: Area,
    /// Half width of a square map instead of area
    #[schemars(extend("x-unit" = "mm"))]
    pub half: Option<f64>,
    /// Center x,y of the map on the image surface (the middle of the area if omitted)
    #[schemars(length(min = 2, max = 2), extend("x-unit" = "mm"))]
    pub center: Option<Vec<f64>>,
    /// Cells of the map along its longer side (a cell is never smaller than a pixel of the sensor)
    #[schemars(extend("x-min" = 2, "x-max" = 1024))]
    pub cells: usize,
    /// Side of the pupil ray grid
    #[schemars(extend("x-min" = 3))]
    pub grid: usize,
    /// Exposure time [s] (the camera's exposure_s or exposure_target_e if omitted)
    pub exposure: Option<f64>,
}

impl Default for IrradianceParams {
    fn default() -> Self {
        IrradianceParams {
            field: 1,
            method: Method::Rays,
            power: None,
            area: Area::Auto,
            half: None,
            center: None,
            cells: 128,
            grid: 64,
            exposure: None,
        }
    }
}

pub(super) struct Irradiance;

impl Analysis for Irradiance {
    type Params = IrradianceParams;
    type Output = Value;
    fn figure(
        &self,
        o: &Value,
        fx: &lensbench_analysis::figure::FigureCx,
    ) -> Option<lensbench_analysis::figure::Figure> {
        super::figs::irradiance(o, fx)
    }
    fn figure_json(
        &self,
        v: &Value,
        fx: &lensbench_analysis::figure::FigureCx,
    ) -> Option<lensbench_analysis::figure::Figure> {
        super::figs::irradiance(v, fx)
    }
    fn has_figure(&self) -> bool {
        true
    }
    /// json 以外は、升ごとに 1 行の表（x・y・照度・画素の電子数）
    fn save(&self, v: &Value, path: &std::path::Path) -> Option<Result<Saved>> {
        let json = (path.extension()).is_some_and(|x| x.eq_ignore_ascii_case("json"));
        (!json).then(|| save_cells(v, path))
    }
    fn meta(&self) -> Meta {
        Meta {
            name: "irradiance",
            about: "Irradiance on the image surface or the sensor: a map from the light source's power [W/mm²]",
            help: "Irradiance map on the image surface [W/mm²] from the project's light source (its power, spectrum and emission, for example the Gaussian emission of a fiber), with coating losses, absorption and vignetting, computed with the same rays as power-budget: the pupil is split into triangles without gaps and the power of each is spread over the area where it lands. This is geometrical optics (method rays): diffraction is not included, and a warning is given when the light is about as narrow as its diffraction spread. With method diffraction the field made from the rays, with the same power distribution, is propagated through the free space before the image surface, so the map has the diffraction spread and the fringes of a focused or clipped beam (each wavelength is coherent, and the wavelengths are summed in power). With a camera (a detector block with a sensor) at the image surface the map covers the sensor by default, and the result also has the electrons per pixel and the same detector values as power-budget. The light source is the one of the loaded beam; without a light source (and for .zmx) 1 W is used. Works for ideal (paraxial) lenses. grid_irradiance has index j·nx + i, j along +y",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, a: &IrradianceParams) -> Vec<Load> {
        vec![Load::new("pupil grid", &[a.grid, a.grid], 2300)]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, a: &IrradianceParams) -> Result<Value> {
        let s = cx.system;
        check(s, a)?;
        let mut notes = Vec::new();
        let f = FieldSel::Index(a.field - 1);
        // 読み込んだ状態の名前が光束の名前なら、その光束の光源
        let beam = cx.source.and_then(|src| {
            src.state()
                .filter(|n| src.beams().is_ok_and(|b| b.contains(n)))
        });
        let found = beam_source(cx.source, beam.as_deref(), a.power, &mut notes)?;
        let (source, link, from) = match found {
            Some(x) => x,
            None => {
                notes.push("no light source: the values are for 1 W (give power, or add a light source to the project)".into());
                beam_source(None, None, Some(1.0), &mut notes)?
                    .ok_or_else(|| Error::Invalid("the project has no sources".into()))?
            }
        };
        if let Some(n) = source.spectrum.as_ref().and_then(|x| x.note()) {
            notes.push(format!("source {}: {n}", source.id));
        }
        let cam = camera(cx, &mut notes)?;
        let exposure = match (a.exposure, &cam) {
            (Some(t), _) => Exposure::Time(t),
            (None, Some((_, _, c))) => {
                let e = c.exposure().map_err(Error::Invalid)?;
                notes.extend(e.note(&c.sensor));
                e
            }
            (None, None) => Exposure::Rate,
        };
        let b = BeamIn {
            name: beam.as_deref(),
            system: std::borrow::Cow::Borrowed(s),
            map: None,
            source: &source,
        };
        let r = Resolved {
            source: source.clone(),
            link: link.clone(),
        };
        let pp = PowerParams {
            field: a.field,
            grid: a.grid,
            ..Default::default()
        };
        let want = Want {
            camera: (cam.as_ref()).map(|(id, kind, c)| (id.as_str(), kind.as_str(), c)),
            exposure,
            hits: true,
        };
        let o = run_beam(&b, &r, f, &pp, &want)?;
        let hits = &o.hits;
        if hits.is_empty() {
            return Err(Error::Invalid("no light reaches the image surface".into()));
        }
        let sensor = cam.as_ref().map(|(_, _, c)| &c.sensor);
        let mut detector = o.row["detector"].clone();
        let m = match a.method {
            Method::Rays => {
                let win = window(a, sensor, extent(hits))?;
                let shares = win.shares(hits);
                let light = Light::of(hits);
                notes.extend(diffraction_note(s, f, hits, &light)?);
                Map {
                    irradiance: win.map(&shares, |k| hits[k].w),
                    electrons: win.map(&shares, |k| hits[k].e),
                    arrived: hits.iter().map(|h| h.w).sum(),
                    light,
                    win,
                }
            }
            Method::Diffraction => {
                let waves = Waves::new(s, f, &source, hits, a.grid, &mut notes)?;
                let win = window(a, sensor, waves.extent())?;
                notes.extend(waves.smoothing(&win));
                let (map, spots) = waves.map(win, hits, cam.is_some())?;
                if let Some((_, _, c)) = &cam {
                    let (id, kind) = (detector["id"].take(), detector["kind"].take());
                    detector = detector_stats(c, &spots, exposure);
                    detector["id"] = id;
                    detector["kind"] = kind;
                }
                map
            }
        };
        let (win, light, map) = (&m.win, &m.light, &m.irradiance);
        let [dx, dy] = win.step();
        let inside: f64 = map.iter().sum::<f64>() * dx * dy;
        // 断面は光の重心を通る（重心が窓の外なら窓の端）
        let [nx, ny] = win.cells;
        let at: [usize; 2] = std::array::from_fn(|q| {
            let u = (light.center[q] - win.center[q]) / win.step()[q] + 0.5 * win.cells[q] as f64;
            // 升の境に乗った重心の丸めで、断面の升が替わらないようにする
            ((u + 1e-6).floor().max(0.0) as usize).min(win.cells[q] - 1)
        });
        let (x, y) = (win.axis(0), win.axis(1));
        let section_x = |m: &[f64]| m[at[1] * nx..(at[1] + 1) * nx].to_vec();
        let section_y = |m: &[f64]| -> Vec<f64> { (0..ny).map(|j| m[j * nx + at[0]]).collect() };
        let mut out = json!({
            "field": a.field,
            "source": { "id": source.id, "from": from, "power_w": o.row["source_power_w"], "from_beam": link,
                        "coupled": o.row["coupled"] },
            // どの経路・状態の、どの検出器の結果か
            "path": cx.source.and_then(|x| x.path()),
            "state": cx.source.and_then(|x| x.state()),
            "method": a.method,
            "center_mm": win.center, "size_mm": win.size, "cells": win.cells, "cell_mm": [dx, dy],
            "arrived_w": m.arrived, "in_map_w": inside,
            "peak_w_mm2": map.iter().copied().fold(0.0, f64::max),
            "light_center_mm": light.center, "light_rms_radius_mm": light.rms,
            "x": x, "y": y,
            "section_at_mm": [x[at[0]], y[at[1]]],
            "irradiance_x": section_x(map), "irradiance_y": section_y(map),
        });
        if let Some(sn) = sensor {
            let px = sn.pixel_mm();
            // 露光時間があれば露光の間の、無ければ 1 秒あたりの、画素 1 つの電子数
            let t = detector["exposure_s"].as_f64();
            let area = px[0] * px[1] * t.unwrap_or(1.0);
            let e: Vec<f64> = m.electrons.iter().map(|v| v * area).collect();
            out["cell_pixels"] = json!([dx / px[0], dy / px[1]]);
            out["electrons_unit"] = json!(if t.is_some() { "e⁻" } else { "e⁻/s" });
            out["electrons_x"] = json!(section_x(&e));
            out["electrons_y"] = json!(section_y(&e));
            out["grid_electrons"] = json!(e);
            out["detector"] = detector;
        }
        notes.extend(super::sensor::coupling_note(&o.row));
        notes.extend(super::sensor::saturation_note(&out["detector"]));
        out["grid_irradiance"] = json!(map);
        let mut seen = std::collections::HashSet::new();
        notes.retain(|n| seen.insert(n.clone()));
        out["warnings"] = json!(notes);
        Ok(out)
    }
}

/// 像面の照度の図 1 つ
pub(super) struct Map {
    pub win: Window,
    /// 升ごとの照度 [W/mm²]
    pub irradiance: Vec<f64>,
    /// 升ごとの電子数の毎秒の面密度 [1/(s·mm²)]
    pub electrons: Vec<f64>,
    /// 像面に届くパワー [W]
    pub arrived: f64,
    pub light: Light,
}

fn save_cells(v: &Value, path: &std::path::Path) -> Result<Saved> {
    let nums = |k: &str| -> Vec<f64> {
        (v[k].as_array().into_iter().flatten())
            .filter_map(Value::as_f64)
            .collect()
    };
    let (x, y) = (nums("x"), nums("y"));
    let at = |f: &dyn Fn(f64, f64) -> f64| -> Vec<f64> {
        y.iter()
            .flat_map(|&y| x.iter().map(move |&x| f(x, y)))
            .collect()
    };
    let mut t = table::Table::default();
    let mut add = |name: &str, c: Vec<f64>| t.cols.push((name.into(), table::Col::F64(c)));
    add("x", at(&|x, _| x));
    add("y", at(&|_, y| y));
    add("irradiance", nums("grid_irradiance"));
    if v["grid_electrons"].is_array() {
        add("electrons", nums("grid_electrons"));
        t.meta
            .insert("electrons_unit".into(), v["electrons_unit"].clone());
    }
    for k in ["source", "arrived_w", "detector"] {
        t.meta.insert(k.into(), v[k].clone());
    }
    t.save(path)?;
    let mut v = v.clone();
    v["written"] = json!(path.display().to_string());
    Ok(Saved::Written(v))
}

fn check(s: &System, a: &IrradianceParams) -> Result<()> {
    let bad = |m: String| Err(Error::Invalid(m));
    let nf = s.fields.len();
    if a.field == 0 || a.field > nf {
        return bad(format!("no field {} (1 to {nf})", a.field));
    }
    if a.grid < 3 {
        return bad(format!("grid {} (3 or more)", a.grid));
    }
    if !(2..=1024).contains(&a.cells) {
        return bad(format!("cells {} (2 to 1024)", a.cells));
    }
    for (what, v) in [("half", a.half), ("exposure", a.exposure)] {
        if let Some(v) = v.filter(|v| !(*v > 0.0 && v.is_finite())) {
            return bad(format!("{what} {v} (more than 0)"));
        }
    }
    match &a.center {
        Some(c) if c.len() != 2 || c.iter().any(|v| !v.is_finite()) => {
            bad("give 2 values for center".into())
        }
        _ => Ok(()),
    }
}

/// 像面に置いた検出器のセンサ (id, 種類, センサ)
fn camera(cx: &Cx<'_>, notes: &mut Vec<String>) -> Result<Option<(String, String, Camera)>> {
    let Some(src) = cx.source else {
        return Ok(None);
    };
    let Some((Some(det), more)) = src.detector_block(&Variant::default())? else {
        return Ok(None);
    };
    let cam = detector_camera(&det)?;
    if let Some((id, _, c)) = &cam {
        notes.extend(more);
        notes.extend(c.sensor.no_qe_note().map(|n| format!("detector {id}: {n}")));
    }
    Ok(cam)
}

/// 像面の光の重心と RMS 半径（パワーの重み）
pub(super) struct Light {
    pub center: P2,
    pub rms: f64,
}

impl Light {
    pub(super) fn of(hits: &[Hit]) -> Light {
        Self::weigh(hits.iter().flat_map(|h| h.tri.map(|p| (p, h.w / 3.0))))
    }

    pub(super) fn weigh(points: impl Iterator<Item = (P2, f64)>) -> Light {
        let (mut w, mut c, mut r2) = (0.0, [0.0; 2], 0.0);
        for (p, v) in points {
            // 重みつきの平均と分散を 1 点ずつ更新する（中心から離れた小さい光でも桁落ちしない）
            w += v;
            if w > 0.0 {
                let d = [p[0] - c[0], p[1] - c[1]];
                for q in 0..2 {
                    c[q] += d[q] * v / w;
                    r2 += v * d[q] * (p[q] - c[q]);
                }
            }
        }
        Light {
            center: c,
            rms: (r2 / w).max(0.0).sqrt(),
        }
    }
}

/// 三角形の範囲 [下, 上]（x・y の順）
pub(super) fn extent<'a>(hits: impl IntoIterator<Item = &'a Hit>) -> [P2; 2] {
    let mut e = [[f64::MAX, f64::MIN]; 2];
    for p in hits.into_iter().flat_map(|h| h.tri) {
        for q in 0..2 {
            e[q] = [e[q][0].min(p[q]), e[q][1].max(p[q])];
        }
    }
    e
}

/// 図の窓。e は光の範囲
fn window(
    a: &IrradianceParams,
    sensor: Option<&lensbench_project::light::Sensor>,
    e: [P2; 2],
) -> Result<Window> {
    let of_sensor = match (a.area, sensor) {
        (Area::Sensor, None) => {
            return Err(Error::Invalid(
                "area sensor needs a detector with a sensor (a camera) at the image surface".into(),
            ))
        }
        (Area::Light, _) => None,
        (_, s) => s,
    };
    let (mut center, mut size) = match of_sensor {
        Some(s) => ([0.0; 2], s.size_mm()),
        None => {
            // 光の外側に 1 割の余白。点に集まる光は 1 µm か画素 8 つの幅で見る
            let min = sensor.map_or(1e-3, |s| 8.0 * s.pixel_mm()[0].max(s.pixel_mm()[1]));
            let side = (1.1 * (e[0][1] - e[0][0]).max(e[1][1] - e[1][0])).max(min);
            (e.map(|v| 0.5 * (v[0] + v[1])), [side; 2])
        }
    };
    if let Some(h) = a.half {
        size = [2.0 * h; 2];
    }
    if let Some(c) = &a.center {
        center = [c[0], c[1]];
    }
    let long = size[0].max(size[1]);
    let cells = std::array::from_fn(|q| {
        let n = (a.cells as f64 * size[q] / long).round();
        // 升は画素より小さくしない
        let most = sensor.map_or(f64::MAX, |s| (size[q] / s.pixel_mm()[q] + 1e-9).floor());
        n.min(most).max(1.0) as usize
    });
    Ok(Window {
        center,
        size,
        cells,
    })
}

/// 面 j の光の回折の広がりの半径 [mm]（系の主波長）。
///
/// 絞りの光の半径 a から、絞りの中心を出た傾き u の光線が面 j で高さ B·u に来る系の、回折の広がりは 0.61·λ·|B|/a
/// （焦点ならエアリーディスクの半径。平行光なら絞りから面までの距離で決まる）。半径は RMS 半径の √2 倍（一様な円の半径、
/// ガウスの 1/e² 半径）
pub(super) fn blur(s: &System, f: FieldSel, hits: &[Hit], j: usize) -> Result<f64> {
    let (w, stop) = (s.primary, s.stop());
    let (y, _) = s.ptrace_from(stop, 0.0, 1.0, w, None);
    let n = s.index_before(stop, w);
    let a = std::f64::consts::SQRT_2 * light_at(s, f, hits, stop)?.rms;
    Ok(0.61 * s.wavelengths[w] * 1e-3 / n * y[j].abs() / a)
}

/// 面 j の光の重心と RMS 半径（像面の三角形 hits の重心の光線から）
pub(super) fn light_at(s: &System, f: FieldSel, hits: &[Hit], j: usize) -> Result<Light> {
    let w = s.primary;
    let hxy = s.try_trace(f, &[0.0], &[0.0], Some(w), None, false)?.hx_hy;
    let (px, py): (Vec<f64>, Vec<f64>) = hits.iter().map(|h| (h.pupil[0], h.pupil[1])).unzip();
    let spec = s.object_spec(hxy.0, hxy.1)?;
    let t = s.trace_launch(&pupil_launch(spec, hxy, &px, &py), w, Some(j), false);
    Ok(Light::weigh(
        (hits.iter().enumerate())
            .filter(|(k, _)| t.traced(*k))
            .map(|(k, h)| ([t.rays[k].xyz[0], t.rays[k].xyz[1]], h.w)),
    ))
}

/// 光の広がりが回折の広がりに近いとき、光線の照度の図が当てにならないことの注意
fn diffraction_note(
    s: &System,
    f: FieldSel,
    hits: &[Hit],
    light: &Light,
) -> Result<Option<String>> {
    let blur = blur(s, f, hits, s.image())?;
    let radius = std::f64::consts::SQRT_2 * light.rms;
    if !(blur.is_finite() && radius < 4.0 * blur) {
        return Ok(None);
    }
    Ok(Some(format!(
        "the light on the image surface (radius {:.3e} mm) is not much wider than its diffraction spread (about {:.3e} mm): the peak and the shape are geometrical and not reliable here; use method diffraction",
        radius, blur
    )))
}
