//! 光量の通し計算（`power-budget`）: プロジェクトの光源（`sources`）のパワーを光束ごとに追い、ブロックの境界ごとの
//! パワーと、最後の検出器のブロックのセンサ（`camera` などの `sensor`）の照度・画素の電子数を出す

use lensbench_core::mem::Load;
use lensbench_core::system::{Launch, ObjSpec};
use lensbench_core::{Error, FieldSel, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use lensbench_analysis::defs::ray_transmissions;
use lensbench_analysis::{Analysis, BlockMap, Cx, Meta, Variant};

use super::power_link;
use super::sensor::{sensor_stats, Gather, Hit, PupilMesh};
use lensbench_project::light::{ApertureSize, Camera, DetectorLight, Emission, Exposure};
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

/// 物体側の開口の大きさ（視野 f、主波長）: 有限の物体は瞳の光線が占める立体角と同じ立体角の円錐、無限遠は入射瞳の径。
/// 立体角は、光線ごとの重み（[`PupilWeight::at`]）と同じ [`System::pupil_spread`] を瞳の上で足す。瞳の縁の光線だけから
/// 決めると、光線エイミングで縁に届く光が無い系で決まらない
pub(super) fn aperture_size(s: &System, f: FieldSel) -> Result<ApertureSize> {
    /// 求積の点の数: 半径の 2 乗の向き（ガウス）と、まわりの向き（等間隔）
    const RINGS: usize = 48;
    const DIRS: usize = 64;
    if s.infinite() {
        return Ok(ApertureSize::Pupil {
            diameter_mm: s.paraxial().epd,
        });
    }
    let (x, wu) = lensbench_core::opd::gauss_legendre(RINGS);
    let (mut px, mut py) = (Vec::new(), Vec::new());
    for x in &x {
        let r = (0.5 * (1.0 + x)).sqrt();
        for q in 0..DIRS {
            let t = std::f64::consts::TAU * (q as f64 + 0.5) / DIRS as f64;
            px.push(r * t.cos());
            py.push(r * t.sin());
        }
    }
    let (hx, hy) = s.field_sel_norm(f, s.primary)?;
    let area = s
        .pupil_spread(s.object_spec(hx, hy)?, &px, &py, s.primary)
        .area;
    // 立体角 Ω / 2π = 1 − cos α（u = r² の区間 [0, 1] の重みは wu / 2）
    let sum: f64 = (area.chunks(DIRS).zip(&wu))
        .map(|(ring, w)| w * ring.iter().sum::<f64>())
        .sum();
    let v = 0.25 * sum / DIRS as f64;
    if !(v > 0.0 && v.is_finite()) {
        return Err(Error::Invalid(
            "the object-side aperture angle can't be found (the pupil rays don't start)".into(),
        ));
    }
    let v = v.min(1.0);
    Ok(ApertureSize::Cone {
        sin: (v * (2.0 - v)).sqrt(),
    })
}

/// 瞳の光線が運ぶパワーの重み（相対値）: 光源の出方があればその分布、無ければ系のアポダイゼーションの強度 A²。
/// 光量の計算（光量の通し計算・照度の図・非順次の光源）はみなこれを使う
pub(super) struct PupilWeight<'a> {
    s: &'a System,
    spec: ObjSpec,
    emission: Option<(Emission, ApertureSize)>,
    apod: lensbench_core::pupil::ApodMap,
}

impl<'a> PupilWeight<'a> {
    /// 系 s の視野 f に光源の出方 emission を置いたとき
    pub(super) fn new(
        s: &'a System,
        f: FieldSel,
        emission: Option<&Emission>,
    ) -> Result<PupilWeight<'a>> {
        let (hx, hy) = s.field_sel_norm(f, s.primary)?;
        Ok(PupilWeight {
            s,
            spec: s.object_spec(hx, hy)?,
            emission: match emission {
                Some(e) => Some((e.clone(), aperture_size(s, f)?)),
                None => None,
            },
            apod: lensbench_core::pupil::ApodMap::new(s, f)?,
        })
    }

    /// 光源のパワーのうち開口に入る割合（波長 l [µm]。出方が無ければ全部）
    pub(super) fn fraction(&self, l: f64) -> Result<f64> {
        match &self.emission {
            Some((e, ap)) => e.fraction(*ap, l),
            None => Ok(1.0),
        }
    }

    /// 正規化瞳 (px, py) の光線の、瞳の面積あたりの重み（波長の番号 w）。光源の出方は、光線が物体側で実際に占める立体角・面積を掛ける
    pub(super) fn at(&self, px: &[f64], py: &[f64], w: usize) -> Vec<f64> {
        let Some((e, _)) = &self.emission else {
            return (px.iter().zip(py))
                .map(|(&x, &y)| self.apod.amp(x, y).powi(2))
                .collect();
        };
        let l = self.s.wavelengths[w];
        let d = self.s.pupil_spread(self.spec, px, py, w);
        (d.off.iter().zip(&d.area))
            .map(|(&off, area)| e.intensity(off, l) * area)
            .collect()
    }

    /// 光源の光が瞳の中心の近くにしか入らないときに、光線を光のある所へ集める写像。パワーの半分が入る瞳の半径
    /// （波長の番号 waves のうち一番小さいもの）から決める。光源の出方の無い系は瞳の全体を使うのでそのまま
    pub(super) fn gather(&self, waves: impl Iterator<Item = usize>) -> Gather {
        if self.emission.is_none() {
            return Gather::new(1.0);
        }
        // 半径は 1e-4 から 1 まで対数で等間隔、向きは 8 つ
        const N: usize = 200;
        const DIRS: usize = 8;
        let radii: Vec<f64> = (0..=N)
            .map(|i| 1e-4f64.powf(1.0 - i as f64 / N as f64))
            .collect();
        let (mut px, mut py) = (Vec::new(), Vec::new());
        for r in &radii {
            for q in 0..DIRS {
                let t = std::f64::consts::TAU * q as f64 / DIRS as f64;
                px.push(r * t.cos());
                py.push(r * t.sin());
            }
        }
        let half = |w: usize| -> f64 {
            let wt = self.at(&px, &py, w);
            let ring: Vec<f64> = (wt.chunks(DIRS).zip(&radii))
                .map(|(c, r)| r * r * c.iter().filter(|x| x.is_finite()).sum::<f64>())
                .collect();
            let total: f64 = ring.iter().sum();
            let mut sum = 0.0;
            for (p, r) in ring.iter().zip(&radii) {
                sum += p;
                if sum >= 0.5 * total {
                    return *r;
                }
            }
            1.0
        };
        Gather::new(waves.map(half).fold(1.0, f64::min))
    }
}

/// 光束 1 本の計算に要るもの
pub(super) struct BeamIn<'a> {
    pub name: Option<&'a str>,
    pub system: std::borrow::Cow<'a, System>,
    pub map: Option<BlockMap>,
    pub source: &'a LightSource,
}

/// 光束 1 本の光源（光束をつなぐ光源は解いた後）と、つないだときの内訳
pub(super) struct Resolved {
    pub source: LightSource,
    pub link: Value,
}

/// 光束 1 本の結果と、センサの最大の画素の電子数の毎秒（干渉の山）
pub(super) struct BeamOut {
    pub row: Value,
    peak_e_s: Option<f64>,
    /// 像面に届くパワー [W]（システムの波長ごと）
    pub at_image: Vec<f64>,
    /// 像面に落ちた三角形（センサがあるときと、[`Want::hits`] のとき）
    pub hits: Vec<Hit>,
}

/// 光束の計算で要るもの
pub(super) struct Want<'a> {
    /// 像面のセンサ (id, 種類, センサ)
    pub camera: Option<(&'a str, &'a str, &'a Camera)>,
    pub exposure: Exposure,
    /// センサが無くても、像面に落ちた三角形を返す
    pub hits: bool,
}

/// 瞳座標の光線の始め方。ケラレ係数で瞳を縮めない（開口でけられる光線もパワーを持つ）
pub(super) fn pupil_launch<'a>(
    spec: ObjSpec,
    hxy: (f64, f64),
    px: &'a [f64],
    py: &'a [f64],
) -> Launch<'a> {
    Launch::Pupil {
        spec,
        signed: false,
        px,
        py,
        vig: Some([0.0; 5]),
        hxy: Some(hxy),
    }
}

pub(super) fn run_beam(
    b: &BeamIn<'_>,
    r: &Resolved,
    f: FieldSel,
    a: &PowerParams,
    want: &Want<'_>,
) -> Result<BeamOut> {
    let (camera, exposure) = (want.camera, want.exposure);
    let s = &b.system;
    let src = &r.source;
    let src_w = src.power()?;
    s.field_sel_norm(f, s.primary)?;
    let spec = src.spectral_weights(&s.wavelengths, &s.weights)?;
    let pupil = PupilWeight::new(s, f, src.emission.as_ref())?;
    let c = s.try_trace(f, &[0.0], &[0.0], Some(s.primary), None, false)?;
    let (hx, hy) = c.hx_hy;
    let gather = pupil.gather((0..spec.len()).filter(|&w| spec[w] != 0.0));
    let (mut px, mut py) = lensbench_core::opd::pupil_grid(a.grid);
    // 写した光線 1 本が受け持つ瞳の面積の比
    let share: Vec<f64> = (px.iter_mut().zip(&mut py))
        .map(|(x, y)| {
            let (p, a) = gather.at(*x, *y);
            [*x, *y] = p;
            a
        })
        .collect();
    let spec_obj = s.object_spec(hx, hy)?;
    let launch = pupil_launch(spec_obj, (hx, hy), &px, &py);
    let bounds = boundaries(s, b.map.as_ref());
    let n = px.len();
    // 行ごとの [パワー, x, y]、けられた分
    let mut rows = vec![[0.0f64; 3]; bounds.len()];
    let mut vign = vec![0.0f64; bounds.len()];
    let mut coupled = 0.0;
    let mut waves = Vec::new();
    // センサの照度のための瞳の分割と、像面に落ちた三角形
    let mesh = (camera.is_some() || want.hits).then(|| PupilMesh::new(a.grid, gather));
    let mut hits: Vec<Hit> = Vec::new();
    // 色と偏光子の格子のあるセンサの組（Sensor::cells）
    let cells = match camera {
        Some((_, _, cam)) if cam.sensor.filter.is_some() => cam.sensor.cells(),
        _ => Vec::new(),
    };
    let mut at_image = vec![0.0; spec.len()];
    for (w, &sw) in spec.iter().enumerate() {
        let l = s.wavelengths[w];
        waves.push(json!({ "um": l, "weight": sw }));
        if sw == 0.0 {
            continue;
        }
        let p_in = src_w * sw * pupil.fraction(l)?;
        coupled += p_in;
        // 瞳の光線の重み（和を p_in に）
        let mut wt = pupil.at(&px, &py, w);
        for (x, a) in wt.iter_mut().zip(&share) {
            *x *= a;
        }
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
        }
        at_image[w] = prev.iter().sum();
        if let Some(m) = &mesh {
            let sensor = camera.map(|(_, _, cam)| &cam.sensor);
            let epj = match sensor {
                Some(x) => x.electrons_per_joule(l)?,
                None => 0.0,
            };
            // 組ごとの 1 J あたりの電子の数: 偏光子のある組は透過軸に沿った直線偏光での値（偏光子は場に掛ける）
            let cell_epj: Vec<(f64, Option<(f64, f64)>)> = match sensor {
                Some(x) => (cells.iter())
                    .map(|c| cell_electrons(x, c, l))
                    .collect::<Result<_>>()?,
                None => Vec::new(),
            };
            let t = ray_transmissions(s, &pupil_launch(spec_obj, (hx, hy), &m.cx, &m.cy), w, None)?;
            // 三角形が運ぶパワー（全体を p_in に）と、像面に届く分
            let wt: Vec<f64> = (m.area.iter().zip(pupil.at(&m.cx, &m.cy, w)))
                .map(|(a, x)| a * x)
                .collect();
            let sum: f64 = wt.iter().sum();
            let p: Vec<f64> = (wt.iter().zip(&t))
                .map(|(w, t)| t.map_or(0.0, |t| p_in * w / sum * t[0]))
                .collect();
            // 上の表の像面のパワーにそろえる（瞳の分け方の違いで、開口で切られる分などが少し違う）
            let total: f64 = p.iter().sum();
            let k = if total > 0.0 {
                at_image[w] / total
            } else {
                0.0
            };
            let need: Vec<bool> = p.iter().map(|&p| p * k > 0.0).collect();
            let trace = |x: &[f64], y: &[f64]| {
                s.trace_launch(&pupil_launch(spec_obj, (hx, hy), x, y), w, None, false)
            };
            for (q, tri) in m.on_image(&trace, &need).into_iter().enumerate() {
                let (Some(tri), Some(t)) = (tri, t[q]) else {
                    continue;
                };
                let p = p[q] * k;
                let of_cell = cell_epj.iter().map(|(e, pol)| match pol {
                    Some((a, er)) => p * analyzer_fraction(t, *a, *er) * e,
                    None => p * e,
                });
                hits.push(Hit {
                    tri,
                    wave: w,
                    pupil: [m.cx[q], m.cy[q]],
                    w: p,
                    e: p * epj,
                    cells: of_cell.collect(),
                });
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
        let d = sensor_stats(&cam.sensor, &hits, &cells, a.bins, exposure);
        peak_e_s = d["peak_pixel_e_per_s"].as_f64();
        row["detector"] = json!({ "id": id, "kind": kind });
        if let (Some(o), Some(dd)) = (row["detector"].as_object_mut(), d.as_object()) {
            o.extend(dd.clone());
        }
    }
    Ok(BeamOut {
        row,
        peak_e_s,
        at_image,
        hits,
    })
}

/// 波長 l [µm] の、画素の組 c の 1 J あたりの電子の数。偏光子のある組は透過軸に沿った直線偏光での値と、偏光子の
/// (向き [rad], 消光比)（偏光子は場に掛ける）
fn cell_electrons(
    sensor: &lensbench_project::light::Sensor,
    c: &lensbench_project::light::PixelCell,
    l: f64,
) -> Result<(f64, Option<(f64, f64)>)> {
    let k = lensbench_project::light::photons_per_joule(l);
    let polarizer = sensor.filter.as_ref().and_then(|f| f.polarizer.as_ref());
    Ok(match (c.angle_deg, polarizer) {
        (Some(a), Some(p)) => (
            sensor.cell_qe_axis_at(c, l)? * k,
            Some((a.to_radians(), p.extinction_at(l, c.channel)?)),
        ),
        _ => (sensor.cell_qe_at(c, l)? * k, None),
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

/// 検出器 1 つに落ちる光束: (id, 種類, [(光束の名前, 最も明るい画素の電子数の毎秒)])
type OnDetector = (String, String, Vec<(String, f64)>);

/// 検出器のブロックの JSON から、センサ（項目 `sensor` と `exposure_s`・`exposure_target_e`）: (id, 種類, センサ)。sensor の無い種類は None
pub(super) fn detector_camera(d: &Value) -> Result<Option<(String, String, Camera)>> {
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
            help: "Power budget of a project file: for each beam (or the loaded system when the project has no beams), the power of its light source (sources; the beam's source, or the only source), the part that enters the system aperture (from the source's emission and the object-side aperture), and the power after each block with an id (the innermost block, each pass of a round trip separately) and at the image surface, with the x and y components (local axes of that surface), the vignetted part and the part lost to coatings, absorption and splitting. When a detector block with a sensor (camera) sits at the image surface, also the power on the sensor area (pixel size times pixel count, centred on the image surface vertex), the peak irradiance and the mean over the whole sensor area, the electrons per second of the brightest pixel (integrated over the spectrum with the quantum efficiency), the exposure time to saturation, and with an exposure time (or the camera's exposure target, the electrons of the brightest pixel per exposure, which gives the exposure time) the electrons of that pixel. The detector can also be the last block of a BS port. A sensor with a color or polarizer pixel grid (filter) also gives cells: for each cell of pixels of the same color and polarizer angle, the electrons per second of its pixel at the brightest spot (the polarizer passes the field of the ray along its axis and 1/extinction across it), the exposure time to saturation and the electrons at the exposure time. Beams that fall on the same detector also give the interference peak bound (sum of the square roots)². Beams marked analyze: false are left out unless all",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, a: &PowerParams) -> Vec<Load> {
        vec![Load::new("pupil grid", &[a.grid, a.grid], 1200)]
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
                &Want {
                    camera: (cam.as_ref()).map(|(id, kind, c)| (id.as_str(), kind.as_str(), c)),
                    exposure,
                    hits: false,
                },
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
            notes.extend(super::sensor::coupling_note(&o.row));
            notes.extend(super::sensor::saturation_note(&o.row["detector"]));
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
    let want = Want {
        camera: None,
        exposure: Exposure::Rate,
        hits: false,
    };
    let o = run_beam(&b, &r, field, &a, &want)?;
    Ok(Some(DetectorLight {
        source: source.id.clone(),
        from: from.into(),
        waves_um: s.wavelengths.clone(),
        power_w: o.at_image,
    }))
}
