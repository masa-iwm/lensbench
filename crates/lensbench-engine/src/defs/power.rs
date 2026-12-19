//! 光量の通し計算（`power-budget`）: プロジェクトの光源（`sources`）のパワーを光束ごとに追い、ブロックの境界ごとの
//! パワーと、最後の検出器のブロックのセンサ（`camera` などの `sensor`）の照度・画素の電子数を出す

use lensbench_core::system::Launch;
use lensbench_core::{Error, FieldSel, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use lensbench_analysis::defs::ray_transmissions;
use lensbench_analysis::{Analysis, BlockMap, Cx, Meta, Variant};

use super::power_link;
use lensbench_project::light::{ApertureSize, Camera, DetectorLight, Exposure, Sensor};
use lensbench_project::{LightSource, Project};

/// 光量の通し計算の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct PowerParams {
    /// Field number (from 1)
    #[schemars(extend("x-min" = 1))]
    pub field: usize,
    /// Side of the pupil ray grid
    #[schemars(extend("x-min" = 3))]
    pub grid: usize,
    /// Bins across the spot on the sensor for the peak irradiance (a bin is never smaller than a pixel)
    #[schemars(extend("x-min" = 1))]
    pub bins: usize,
    /// Exposure time [s] (the camera's exposure_s or exposure_target_e if omitted)
    pub exposure: Option<f64>,
    /// Include the beams marked analyze: false
    pub all: bool,
}

impl Default for PowerParams {
    fn default() -> Self {
        PowerParams {
            field: 1,
            grid: 32,
            bins: 32,
            exposure: None,
            all: false,
        }
    }
}

pub(super) struct PowerBudget;

/// 行の境界: 名前と面（None は像面）
struct Boundary {
    at: String,
    back: bool,
    last: Option<usize>,
}

/// 系の面の並びから、面を足したいちばん内の id のあるブロックごとの区切り（続けて同じブロックの面の最後の面）
fn boundaries(s: &System, map: Option<&BlockMap>) -> Vec<Boundary> {
    let mut out = Vec::new();
    let image = s.image();
    if let Some(m) = map.filter(|m| m.owners.len() == s.surfaces.len()) {
        for j in 1..image {
            let Some((id, back)) = &m.owners[j] else {
                continue;
            };
            if m.owners[j + 1].as_ref() == Some(&(id.clone(), *back)) {
                continue;
            }
            out.push(Boundary {
                at: id.clone(),
                back: *back,
                last: Some(j),
            });
        }
    }
    out.push(Boundary {
        at: "image".into(),
        back: false,
        last: None,
    });
    out
}

/// 物体側の開口の大きさ（視野 f、主波長）: 有限の物体は主光線と瞳の縁の 4 本の光線の角の sin の平均、無限遠は入射瞳の径
pub(super) fn aperture_size(s: &System, f: FieldSel) -> Result<ApertureSize> {
    if s.infinite() {
        return Ok(ApertureSize::Pupil {
            diameter_mm: s.paraxial().epd,
        });
    }
    let (px, py) = ([0.0, 1.0, 0.0, -1.0, 0.0], [0.0, 0.0, 1.0, 0.0, -1.0]);
    let c = s.try_trace(f, &[0.0], &[0.0], Some(s.primary), None, false)?;
    let (hx, hy) = c.hx_hy;
    // ケラレ係数で瞳を縮めない（パワーの光線と同じ瞳）
    let l = Launch::Pupil {
        spec: s.object_spec(hx, hy)?,
        signed: false,
        px: &px,
        py: &py,
        vig: Some([0.0; 5]),
        hxy: Some((hx, hy)),
    };
    let t = s.trace_launch(&l, s.primary, None, false);
    let k0 = t.k0[0];
    let mut sum = 0.0;
    for k in &t.k0[1..] {
        // |k0 × k|（どちらも単位ベクトル）
        let c = [
            k0[1] * k[2] - k0[2] * k[1],
            k0[2] * k[0] - k0[0] * k[2],
            k0[0] * k[1] - k0[1] * k[0],
        ];
        sum += (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
    }
    let sin = sum / 4.0;
    if !(sin > 0.0 && sin.is_finite()) {
        return Err(Error::Invalid(
            "the object-side aperture angle can't be found (the marginal rays don't start)".into(),
        ));
    }
    Ok(ApertureSize::Cone { sin })
}

/// 光束 1 本の計算に要るもの
struct BeamIn<'a> {
    name: Option<&'a str>,
    system: std::borrow::Cow<'a, System>,
    map: Option<BlockMap>,
    source: &'a LightSource,
}

/// 光束 1 本の光源（光束をつなぐ光源は解いた後）と、つないだときの内訳
struct Resolved {
    source: LightSource,
    link: Value,
}

/// 光束 1 本の結果と、センサの最大の画素の電子数の毎秒（干渉の山）
struct BeamOut {
    row: Value,
    peak_e_s: Option<f64>,
    /// 像面に届くパワー [W]（システムの波長ごと）
    at_image: Vec<f64>,
}

fn run_beam(
    b: &BeamIn<'_>,
    r: &Resolved,
    f: FieldSel,
    a: &PowerParams,
    camera: Option<(&str, &str, &Camera)>,
    exposure: Exposure,
) -> Result<BeamOut> {
    let s = &b.system;
    let src = &r.source;
    let src_w = src.power()?;
    s.field_sel_norm(f, s.primary)?;
    let spec = src.spectral_weights(&s.wavelengths, &s.weights)?;
    let ap = match &src.emission {
        Some(_) => Some(aperture_size(s, f)?),
        None => None,
    };
    let c = s.try_trace(f, &[0.0], &[0.0], Some(s.primary), None, false)?;
    let (hx, hy) = c.hx_hy;
    let (px, py) = lensbench_core::opd::pupil_grid(a.grid);
    let launch = Launch::Pupil {
        spec: s.object_spec(hx, hy)?,
        signed: false,
        px: &px,
        py: &py,
        // ケラレ係数で瞳を縮めない（開口でけられる光線もパワーを持つ）
        vig: Some([0.0; 5]),
        hxy: Some((hx, hy)),
    };
    let apod = lensbench_core::pupil::ApodMap::new(s, f)?;
    let bounds = boundaries(s, b.map.as_ref());
    let n = px.len();
    // 行ごとの [パワー, x, y]、けられた分
    let mut rows = vec![[0.0f64; 3]; bounds.len()];
    let mut vign = vec![0.0f64; bounds.len()];
    let mut coupled = 0.0;
    let mut waves = Vec::new();
    // 像面の光線: (x, y, 波長ごとのパワー [W] の和, 電子数の毎秒)
    let mut hits: Vec<(f64, f64, f64, f64)> = Vec::new();
    // 色と偏光子の格子のあるセンサの組（Sensor::cells）と、組ごとの光線の電子数の毎秒（hits と同じ順）
    let cells = match camera {
        Some((_, _, cam)) if cam.sensor.filter.is_some() => cam.sensor.cells(),
        _ => Vec::new(),
    };
    let mut cell_e: Vec<Vec<f64>> = vec![Vec::new(); cells.len()];
    let mut at_image = vec![0.0; spec.len()];
    for (w, &sw) in spec.iter().enumerate() {
        let l = s.wavelengths[w];
        waves.push(json!({ "um": l, "weight": sw }));
        if sw == 0.0 {
            continue;
        }
        let frac = match (&src.emission, ap) {
            (Some(e), Some(ap)) => e.fraction(ap, l)?,
            _ => 1.0,
        };
        let p_in = src_w * sw * frac;
        coupled += p_in;
        // 瞳の光線の重み（和を p_in に）
        let mut wt: Vec<f64> = (0..n)
            .map(|k| match (&src.emission, ap) {
                (Some(e), Some(ap)) => e.weight(ap, px[k].hypot(py[k]), l),
                _ => apod.amp(px[k], py[k]).powi(2),
            })
            .collect();
        let sum: f64 = wt.iter().sum();
        if !(sum > 0.0 && sum.is_finite()) {
            return Err(Error::Invalid(
                "the source puts no power on the pupil rays".into(),
            ));
        }
        for x in &mut wt {
            *x *= p_in / sum;
        }
        // 前の境界でのパワー（光線ごと。最初は瞳に入ったパワー）
        let mut prev: Vec<f64> = wt.clone();
        // 像面（最後の境界）の光線ごとの透過率と x・y の成分の相関（組の偏光子を通る強度）
        let mut at_last = Vec::new();
        for (i, bd) in bounds.iter().enumerate() {
            let t = ray_transmissions(s, &launch, w, bd.last)?;
            for k in 0..n {
                match t[k] {
                    Some(tk) if tk[0].is_finite() => {
                        for q in 0..3 {
                            rows[i][q] += wt[k] * tk[q];
                        }
                        prev[k] = wt[k] * tk[0];
                    }
                    _ => {
                        vign[i] += prev[k];
                        prev[k] = 0.0;
                    }
                }
            }
            at_last = t;
        }
        at_image[w] = prev.iter().sum();
        if let Some((_, _, cam)) = camera {
            let epj = cam.sensor.electrons_per_joule(l)?;
            let t = s.trace_launch(&launch, w, None, false);
            // 像面の位置は追跡の結果から、パワーは上の最後の行（像面）の光線ごとの値
            // 組ごとの 1 J あたりの電子の数: 偏光子のある組は透過軸に沿った直線偏光での値（偏光子は場に掛ける）
            let cell_epj: Vec<(f64, Option<(f64, f64)>)> = cells
                .iter()
                .map(|c| -> Result<_> {
                    let k = lensbench_project::light::photons_per_joule(l);
                    Ok(
                        match (
                            c.angle_deg,
                            cam.sensor
                                .filter
                                .as_ref()
                                .and_then(|f| f.polarizer.as_ref()),
                        ) {
                            (Some(a), Some(p)) => (
                                cam.sensor.cell_qe_axis_at(c, l)? * k,
                                Some((a.to_radians(), p.extinction_at(l, c.channel)?)),
                            ),
                            _ => (cam.sensor.cell_qe_at(c, l)? * k, None),
                        },
                    )
                })
                .collect::<Result<_>>()?;
            for (k, r) in t.rays.iter().enumerate() {
                let pk = prev[k];
                if pk > 0.0 && t.ok(k) {
                    hits.push((r.xyz[0], r.xyz[1], pk, pk * epj));
                    let tk = at_last.get(k).copied().flatten();
                    for (j, (e, pol)) in cell_epj.iter().enumerate() {
                        let f = match (pol, tk) {
                            (Some((a, er)), Some(tk)) if tk[0] > 0.0 => {
                                analyzer_fraction(tk, *a, *er)
                            }
                            _ => 1.0,
                        };
                        cell_e[j].push(pk * f * e);
                    }
                }
            }
        }
    }
    let mut table = vec![json!({
        "at": "source", "power_w": src_w, "transmission": 1.0,
    })];
    table.push(json!({
        "at": "aperture", "power_w": coupled, "transmission": coupled / src_w,
        "lost_w": src_w - coupled,
    }));
    let mut before = coupled;
    for (i, bd) in bounds.iter().enumerate() {
        let [p, x, y] = rows[i];
        table.push(json!({
            "at": bd.at, "back": bd.back, "surface": bd.last.unwrap_or(s.image()),
            "power_w": p, "power_x_w": x, "power_y_w": y,
            "transmission": p / src_w,
            "vignetted_w": vign[i], "attenuated_w": before - p - vign[i],
        }));
        before = p;
    }
    let mut row = json!({
        "name": b.name, "source": src.id, "source_power_w": src_w, "from_beam": r.link,
        "coupled": coupled / src_w, "wavelengths": waves, "rows": table,
    });
    let mut peak_e_s = None;
    if let Some((id, kind, cam)) = camera {
        let d = sensor_stats(&cam.sensor, &hits, a.bins, exposure);
        peak_e_s = d["peak_pixel_e_per_s"].as_f64();
        row["detector"] = json!({ "id": id, "kind": kind });
        if let (Some(o), Some(dd)) = (row["detector"].as_object_mut(), d.as_object()) {
            o.extend(dd.clone());
        }
        if !cells.is_empty() {
            // 組ごと: 同じ露光時間で、組の画素が光の最も明るい所にあるとみた電子の数
            let t = match d["exposure_s"].as_f64() {
                Some(t) => Exposure::Time(t),
                None => Exposure::Rate,
            };
            let mut rows = Vec::new();
            for (c, e) in cells.iter().zip(&cell_e) {
                let h: Vec<(f64, f64, f64, f64)> = hits
                    .iter()
                    .zip(e)
                    .map(|(r, e)| (r.0, r.1, r.2, *e))
                    .collect();
                let s = sensor_stats(&cam.sensor, &h, a.bins, t);
                let mut cr = json!({
                    "cell": c.name(),
                    "channel": c.channel.map(|x| x.name()),
                    "angle_deg": c.angle_deg,
                    "pixels_per_period": c.at.len(),
                    "electrons_per_s": s["electrons_per_s"],
                    "peak_pixel_e_per_s": s["peak_pixel_e_per_s"],
                });
                for k in ["saturation_s", "peak_pixel_e", "saturated"] {
                    if let Some(v) = s.get(k) {
                        cr[k] = v.clone();
                    }
                }
                rows.push(cr);
            }
            row["detector"]["cells"] = json!(rows);
        }
    }
    Ok(BeamOut {
        row,
        peak_e_s,
        at_image,
    })
}

/// 透過率と x・y の成分の相関 t（[`ray_transmissions`]）の光が、向き a [rad]・消光比 er の直線偏光子を通る割合（透過軸に
/// 沿った成分と、直交する成分の 1/er）
fn analyzer_fraction(t: [f64; 4], a: f64, er: f64) -> f64 {
    let (c, s) = (a.cos(), a.sin());
    let along = t[1] * c * c + t[2] * s * s + 2.0 * t[3] * c * s;
    let across = t[1] * s * s + t[2] * c * c - 2.0 * t[3] * c * s;
    (along + across / er) / t[0]
}

/// センサの面に落ちた光線 hits（x, y [mm], パワー [W], 電子数の毎秒）から、面に入るパワー・照度・画素の電子数
fn sensor_stats(
    sn: &Sensor,
    hits: &[(f64, f64, f64, f64)],
    bins: usize,
    exposure: Exposure,
) -> Value {
    let [w, h] = sn.size_mm();
    let [pxm, pym] = sn.pixel_mm();
    let inside: Vec<&(f64, f64, f64, f64)> = hits
        .iter()
        .filter(|r| r.0.abs() <= 0.5 * w && r.1.abs() <= 0.5 * h)
        .collect();
    let arrived: f64 = hits.iter().map(|r| r.2).sum();
    let on: f64 = inside.iter().map(|r| r.2).sum();
    let rate: f64 = inside.iter().map(|r| r.3).sum();
    let mut out = json!({
        "sensor_mm": [w, h], "pixel_mm": [pxm, pym],
        "arrived_w": arrived, "on_sensor_w": on, "electrons_per_s": rate,
    });
    if inside.is_empty() {
        out["peak_w_mm2"] = Value::Null;
        out["peak_pixel_e_per_s"] = Value::Null;
        return out;
    }
    // 画素の格子にそろえた箱（一辺は画素の整数倍で、光の広がりを bins 個に分けた大きさ以上）
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for r in &inside {
        x0 = x0.min(r.0);
        x1 = x1.max(r.0);
        y0 = y0.min(r.1);
        y1 = y1.max(r.1);
    }
    let bins = bins.max(1) as f64;
    let mx = ((x1 - x0) / (bins * pxm)).ceil().max(1.0);
    let my = ((y1 - y0) / (bins * pym)).ceil().max(1.0);
    let (bx, by) = (mx * pxm, my * pym);
    let mut boxes: std::collections::BTreeMap<(i64, i64), (f64, f64)> = Default::default();
    for r in &inside {
        let key = (
            ((r.0 + 0.5 * w) / bx).floor() as i64,
            ((r.1 + 0.5 * h) / by).floor() as i64,
        );
        let e = boxes.entry(key).or_insert((0.0, 0.0));
        e.0 += r.2;
        e.1 += r.3;
    }
    let area = bx * by;
    let peak_p = boxes.values().map(|v| v.0).fold(0.0, f64::max);
    let peak_e = boxes.values().map(|v| v.1).fold(0.0, f64::max);
    // 箱が画素より大きければ、箱の中は一様とみて 1 画素の分にする
    let per_pixel = 1.0 / (mx * my);
    let peak_pixel_e = peak_e * per_pixel;
    out["bin_pixels"] = json!([mx, my]);
    out["peak_w_mm2"] = json!(peak_p / area);
    out["mean_w_mm2"] = json!(on / (area * boxes.len() as f64));
    out["peak_pixel_w"] = json!(peak_p * per_pixel);
    out["peak_pixel_e_per_s"] = json!(peak_pixel_e);
    if sn.full_well > 0.0 && peak_pixel_e > 0.0 {
        out["saturation_s"] = json!(sn.full_well / peak_pixel_e);
    }
    // 露光時間か、最も明るい画素の目標の電子数から要る露光時間
    let t = match exposure {
        Exposure::Time(t) => Some((t, "time")),
        Exposure::Target(e) if peak_pixel_e > 0.0 => Some((e / peak_pixel_e, "target")),
        _ => None,
    };
    if let Some((t, from)) = t {
        let e = peak_pixel_e * t;
        out["exposure_s"] = json!(t);
        out["exposure_from"] = json!(from);
        out["peak_pixel_e"] = json!(e);
        out["saturated"] = json!(sn.full_well > 0.0 && e >= sn.full_well);
    }
    out
}

/// 検出器 1 つに落ちる光束: (id, 種類, [(光束の名前, 最も明るい画素の電子数の毎秒)])
type OnDetector = (String, String, Vec<(String, f64)>);

/// 検出器のブロックの JSON から、センサ（項目 `sensor` と `exposure_s`・`exposure_target_e`）: (id, 種類, センサ)。sensor の無い種類は None
fn detector_camera(d: &Value) -> Result<Option<(String, String, Camera)>> {
    let Some(m) = d.as_object() else {
        return Ok(None);
    };
    if !m.contains_key("sensor") {
        return Ok(None);
    }
    let kind = m
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let id = m
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    // camera 以外の種類も、項目 sensor と exposure_s だけを読む
    let mut c = serde_json::Map::new();
    for k in ["sensor", "exposure_s", "exposure_target_e"] {
        if let Some(v) = m.get(k) {
            c.insert(k.into(), v.clone());
        }
    }
    let cam = Camera::from_params(&c).map_err(|e| format!("detector {kind} {id}: {e}"))?;
    Ok(Some((id, kind, cam)))
}

impl Analysis for PowerBudget {
    type Params = PowerParams;
    type Output = Value;
    fn meta(&self) -> Meta {
        Meta {
            name: "power-budget",
            about: "Power budget: the power of the project's light sources through each beam, block by block, to the sensor",
            help: "Power budget of a project file: for each beam (or the loaded system when the project has no beams), the power of its light source (sources; the beam's source, or the only source), the part that enters the system aperture (from the source's emission and the object-side aperture), and the power after each block with an id (the innermost block, each pass of a round trip separately) and at the image surface, with the x and y components (local axes of that surface), the vignetted part and the part lost to coatings, absorption and splitting. When a detector block with a sensor (camera) sits at the image surface, also the power on the sensor area (pixel size times pixel count, centred on the image surface vertex), the peak and mean irradiance, the electrons per second of the brightest pixel (integrated over the spectrum with the quantum efficiency), the exposure time to saturation, and with an exposure time (or the camera's exposure target, the electrons of the brightest pixel per exposure, which gives the exposure time) the electrons of that pixel. The detector can also be the last block of a BS port. A sensor with a color or polarizer pixel grid (filter) also gives cells: for each cell of pixels of the same color and polarizer angle, the electrons per second of its pixel at the brightest spot (the polarizer passes the field of the ray along its axis and 1/extinction across it), the exposure time to saturation and the electrons at the exposure time. Beams that fall on the same detector also give the interference peak bound (sum of the square roots)². Beams marked analyze: false are left out unless all",
        }
    }
    fn run(&self, cx: &Cx<'_>, a: &PowerParams) -> Result<Value> {
        let src = cx.source()?;
        let mut notes = Vec::new();
        let Some(text) = src.project_devices(&mut notes)? else {
            return Err(Error::Invalid(
                "the power budget is only for project files (.json)".into(),
            ));
        };
        if a.grid < 3 {
            return Err(Error::Invalid(format!("grid {} (3 or more)", a.grid)));
        }
        if let Some(t) = a.exposure {
            if !(t > 0.0 && t.is_finite()) {
                return Err(Error::Invalid(format!("exposure {t} (more than 0)")));
            }
        }
        let p = Project::from_json(&text)?;
        let mut ins = Vec::new();
        if p.beams.is_empty() {
            ins.push(BeamIn {
                name: None,
                system: std::borrow::Cow::Borrowed(cx.system),
                map: src.block_map(&Variant::default())?,
                source: p.beam_source(None)?,
            });
        } else {
            for b in p.beams.iter().filter(|b| a.all || b.analyze) {
                let v = Variant {
                    beam: Some(b.name.clone()),
                    ..Default::default()
                };
                ins.push(BeamIn {
                    name: Some(&b.name),
                    system: std::borrow::Cow::Owned(src.load(&v, &mut notes)?),
                    map: src.block_map(&v)?,
                    source: p
                        .beam_source(Some(&b.name))
                        .map_err(|e| format!("beam {}: {e}", b.name))?,
                });
            }
            if ins.is_empty() {
                return Err(Error::Invalid(
                    "every beam is analyze: false (give all to include them)".into(),
                ));
            }
        }
        let mut beams = Vec::new();
        // 検出器の id ごとの (id, 種類, [(光束, 最大の画素の電子数の毎秒)])
        let mut on_detector: Vec<OnDetector> = Vec::new();
        for b in &ins {
            let nf = b.system.fields.len();
            if a.field == 0 || a.field > nf {
                return Err(Error::Invalid(format!("no field {} (1 to {nf})", a.field)));
            }
            let f = FieldSel::Index(a.field - 1);
            let det = b.map.as_ref().and_then(|m| m.detector.as_ref());
            let cam = det.map(detector_camera).transpose()?.flatten();
            if let Some((id, _, c)) = &cam {
                notes.extend(c.sensor.no_qe_note().map(|n| format!("detector {id}: {n}")));
            }
            // 引数の露光時間が検出器の露光（時間か目標）に勝つ
            let exposure = match (a.exposure, &cam) {
                (Some(t), _) => Exposure::Time(t),
                (None, Some((_, _, c))) => {
                    if let Some(n) = c.exposure().ok().and_then(|e| e.note(&c.sensor)) {
                        notes.push(n);
                    }
                    c.exposure().map_err(Error::Invalid)?
                }
                (None, None) => Exposure::Rate,
            };
            let (source, link) =
                power_link::resolve(src, &p, b.source, &mut notes).map_err(|e| match b.name {
                    Some(n) => Error::Invalid(format!("beam {n}: {e}")),
                    None => e,
                })?;
            if let Some(n) = source.spectrum.as_ref().and_then(|x| x.note()) {
                notes.push(format!("source {}: {n}", source.id));
            }
            let o = run_beam(
                b,
                &Resolved { source, link },
                f,
                a,
                cam.as_ref()
                    .map(|(id, kind, c)| (id.as_str(), kind.as_str(), c)),
                exposure,
            )
            .map_err(|e| match b.name {
                Some(n) => Error::Invalid(format!("beam {n}: {e}")),
                None => e,
            })?;
            if let (Some(e), Some((id, kind, _))) = (o.peak_e_s, &cam) {
                let name = b.name.unwrap_or("").to_string();
                match on_detector.iter_mut().find(|d| d.0 == *id) {
                    Some(d) => d.2.push((name, e)),
                    None => on_detector.push((id.clone(), kind.clone(), vec![(name, e)])),
                }
            }
            beams.push(o.row);
        }
        let detectors: Vec<Value> = on_detector
            .iter()
            .filter(|d| d.2.len() >= 2)
            .map(|(id, kind, v)| {
                let names: Vec<&str> = v.iter().map(|x| x.0.as_str()).collect();
                let sum: f64 = v.iter().map(|x| x.1).sum();
                let coh: f64 = v.iter().map(|x| x.1.sqrt()).sum::<f64>().powi(2);
                json!({
                    "id": id, "kind": kind, "beams": names,
                    "peak_pixel_e_per_s_sum": sum,
                    "peak_pixel_e_per_s_interference": coh,
                })
            })
            .collect();
        let mut out = json!({ "field": a.field, "beams": beams, "detectors": detectors });
        let mut seen = std::collections::HashSet::new();
        notes.retain(|n| seen.insert(n.clone()));
        out["notes"] = json!(notes);
        Ok(out)
    }
}

/// 光束 beam の光源。power を与えればそのパワー [W] を出方・スペクトルを書かない光源 1 つとして（`nsc` の `power` と
/// 同じ。返す種類は "power"）、無ければプロジェクトの光源（光束をつなぐ光源は、つなぐ元の光束を追って全パワーと
/// スペクトルの表にしたもの。種類は "sources"）。光源も power も無ければ None。2 つ目の値は光束をつなぐ光源の
/// 追った内訳（無ければ null）
pub fn beam_source(
    file: Option<&dyn lensbench_analysis::Source>,
    beam: Option<&str>,
    power: Option<f64>,
    notes: &mut Vec<String>,
) -> Result<Option<(LightSource, Value, &'static str)>> {
    // パワーを与えたときはプロジェクトの光源を使わない（カタログの光源も引かない）
    let project = match (power, file) {
        (None, Some(f)) => match f.project_devices(notes)? {
            Some(t) => Some(Project::from_json(&t)?),
            None => None,
        },
        _ => None,
    };
    Ok(match (power, &project, file) {
        (Some(p), _, _) => {
            if !(p > 0.0 && p.is_finite()) {
                return Err(Error::Invalid(format!("power {p} (more than 0)")));
            }
            let given = LightSource {
                id: "power".into(),
                catalog: None,
                power_w: Some(p),
                from_beam: None,
                spectrum: None,
                emission: None,
            };
            Some((given, Value::Null, "power"))
        }
        (None, Some(p), Some(f)) if !p.sources.is_empty() => {
            let src = p.beam_source(beam)?;
            let (r, link) = power_link::resolve(f, p, src, notes)?;
            Some((r, link, "sources"))
        }
        _ => None,
    })
}

/// 系 s（光束 beam、視野 field）の像面（検出器の最初の面）に届く光。光源は [`beam_source`] で決め、
/// `power-budget` と同じ計算で像面まで追う。光源も power も無ければ None
pub fn detector_light(
    file: Option<&dyn lensbench_analysis::Source>,
    s: &System,
    beam: Option<&str>,
    field: FieldSel,
    power: Option<f64>,
    notes: &mut Vec<String>,
) -> Result<Option<DetectorLight>> {
    let Some((source, link, from)) = beam_source(file, beam, power, notes)? else {
        return Ok(None);
    };
    let a = PowerParams::default();
    let b = BeamIn {
        name: beam,
        system: std::borrow::Cow::Borrowed(s),
        map: None,
        source: &source,
    };
    let r = Resolved {
        source: source.clone(),
        link,
    };
    let o = run_beam(&b, &r, field, &a, None, Exposure::Rate)?;
    Ok(Some(DetectorLight {
        source: source.id.clone(),
        from: from.into(),
        waves_um: s.wavelengths.clone(),
        power_w: o.at_image,
    }))
}
