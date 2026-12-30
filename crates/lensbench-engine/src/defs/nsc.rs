//! 非順次の追跡（[`lensbench_nsc`]）: 系・プロジェクトの物の場面で、視野ごとの瞳のグリッドの光線を光源にして
//! 検出器（像面）の照度と経路ごとのパワーの表・エネルギーの収支を出す

use lensbench_core::mem::Load;
use std::path::PathBuf;

use lensbench_core::coating::{Coatings, C64};
use lensbench_core::math::{add, mv, V3};
use lensbench_core::system::Frame;
use lensbench_core::{Error, FieldSel, Result, System};
use lensbench_nsc::{
    spread, system_source, DetectorSpec, NscOpts, PathFilter, Split, StartRay, Tracer,
};
use lensbench_project::light::Emission;
use lensbench_project::scene::{common_global, Scene};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use lensbench_analysis::defs::{chosen_count, fields, wave};
use lensbench_analysis::{Analysis, Cx, Meta, Variant};

use super::power::PupilWeight;

/// 光源の偏光
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Polarization {
    /// 偏光なし（直交する 2 つの状態に半分ずつ）
    #[default]
    Unpolarized,
    /// 物体の座標系の x
    X,
    /// 物体の座標系の y
    Y,
}

/// 分け方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum SplitKind {
    /// 決まった分岐（R と T の両方を追う）
    #[default]
    Deterministic,
    /// モンテカルロ（R か T を確率で選ぶ）
    MonteCarlo,
}

/// 非順次の追跡の分け方（auto は決まった分岐で追い切れる見込みのときだけ決まった分岐）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum NscSplit {
    /// 光源の光線の一部を先に追って作業の量を見積もり、多すぎれば（枝が面数とともに急に増える系）モンテカルロ
    #[default]
    Auto,
    /// 決まった分岐（R と T の両方を追う）
    Deterministic,
    /// モンテカルロ（R か T を確率で選ぶ）
    MonteCarlo,
}

/// split auto で先に追う光源の光線の数
const PROBE_RAYS: usize = 8;
/// split auto で決まった分岐を選ぶ、追う枝の区間の数（交点を探す回数）の見込みの上限（4 コアで 10 秒ほど）。
/// 見込みは区間の数で決め、マシンの速さに依らない（同じ系・設定なら同じ分け方）
const AUTO_MAX_STEPS: f64 = AUTO_STEPS_PER_S * 10.0;
/// 交点を探す速さの目安（回/秒、クラウドの 4 コア。12/07 の実測で 3.8〜5.5 × 10⁶）
const AUTO_STEPS_PER_S: f64 = 4.0e6;
/// max_events を省いたときの、場面の面 1 つあたりの出来事の数
const EVENTS_PER_FACE: usize = 10;
/// 出来事の数の上限で止めたパワーがこの割合を超えたら誤り（結果に足りない光が多すぎる）
const TRUNCATED_ERROR: f64 = 0.01;

/// 非順次の追跡の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct NscParams {
    /// Field number of the source (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; the primary wavelength if omitted)
    pub wave: Option<usize>,
    /// Side of the pupil ray grid of the source for each field
    #[schemars(extend("x-min" = 1))]
    pub grid: usize,
    /// Total source power [W] (shared by the source rays in proportion to the emission of the light source, or to the pupil apodization of the system without an emission or with power given; if omitted, the part of the project's light source (sources) at this wavelength that enters the aperture, else 1 W)
    pub power: Option<f64>,
    /// Source polarization
    pub polarization: Polarization,
    /// Ray splitting at boundaries: deterministic (follow both the reflected and the transmitted rays), monte-carlo (choose one by the power ratio) or auto (deterministic unless a sample of the source rays shows that the branches would be too many, as in systems with many surfaces)
    pub split: NscSplit,
    /// Random seed (monte-carlo, and scatter directions)
    pub seed: u64,
    /// Branches weaker than this fraction of their source ray are dropped (deterministic) or go to Russian roulette (monte-carlo)
    pub threshold: f64,
    /// Maximum number of events of a ray (if omitted, 10 per face of the scene and at least 256: a ray that crosses many surfaces back and forth needs more events)
    #[schemars(extend("x-min" = 1))]
    pub max_events: Option<usize>,
    /// Half widths of the detector rectangle [mm] (x, y; one value for a square; if omitted, the sensor of the camera at the image surface, else the image semi-diameter)
    pub half: Option<Vec<f64>>,
    /// Pixels on a side of the detector
    #[schemars(extend("x-min" = 1))]
    pub pixels: usize,
    /// Count in the detector image only the paths with this number of reflections (one value, or the least and the most)
    pub reflections: Option<Vec<usize>>,
    /// Rows of the path table (largest power first)
    pub paths: usize,
    /// Scattered rays made at each scattering event (deterministic split; monte-carlo scatters one ray)
    #[schemars(extend("x-min" = 1))]
    pub scatter_rays: usize,
    /// Source rays traced again to draw their detected branches on the layout (0 for none)
    pub layout_rays: usize,
    /// Find the sequential system of each row of the path table: a system of the scene (beam, beam splitter path), a ghost (reflected at surfaces a and b) or a beam to add to the project (beam splitter path and turns at lens surfaces)
    pub sequential: bool,
    /// Folder to write the ghost systems of the rows to (ghost_a_b.zmx; with sequential)
    #[schemars(extend("x-kind" = "path", "x-write" = true))]
    pub out: Option<PathBuf>,
    /// Measured coating tables (LBCT) and models (LBCM) (more than one allowed)
    #[schemars(extend("x-kind" = "path"))]
    pub coatings: Vec<PathBuf>,
    /// Surface finishes file (JSON list of scatter and reflectance of surfaces, lens edges and mechanical parts by system surface number; added to those of the project)
    #[schemars(extend("x-kind" = "path"))]
    pub finishes: Option<PathBuf>,
}

impl Default for NscParams {
    fn default() -> Self {
        NscParams {
            field: None,
            wave: None,
            grid: 21,
            power: None,
            polarization: Polarization::Unpolarized,
            split: NscSplit::Auto,
            seed: 1,
            threshold: 1e-6,
            max_events: None,
            half: None,
            pixels: 64,
            reflections: None,
            paths: 20,
            scatter_rays: 1,
            layout_rays: 0,
            sequential: false,
            out: None,
            coatings: Vec::new(),
            finishes: None,
        }
    }
}

pub(super) struct Nsc;

/// 図に描く枝の数の上限
const MAX_LINES: usize = 5000;

/// 場面を作る系: プロジェクトは光束ごと（光束が無ければ BS の経路ごと）、ほかは読み込んだ系。名前・系・読み方
pub(super) type SceneSystem = (String, System, Variant);

fn scene_systems(cx: &Cx<'_>, notes: &mut Vec<String>) -> Result<Vec<SceneSystem>> {
    let one = || vec![("system".to_string(), cx.system.clone(), Variant::default())];
    let Some(src) = cx.source else {
        return Ok(one());
    };
    if !src.is_project() {
        return Ok(one());
    }
    let beams = src.beams()?;
    if !beams.is_empty() {
        return beams
            .into_iter()
            .map(|b| {
                let v = Variant {
                    beam: Some(b.clone()),
                    ..Default::default()
                };
                let s = src.load(&v, notes)?;
                Ok((format!("beam {b}"), s, v))
            })
            .collect();
    }
    let paths = src.paths()?;
    if paths.len() < 2 {
        return Ok(one());
    }
    paths
        .into_iter()
        .map(|q| {
            let v = Variant {
                path: Some(q.clone()),
                ..Default::default()
            };
            let s = src.load(&v, notes)?;
            Ok((format!("path {q}"), s, v))
        })
        .collect()
}

/// 仕上げのファイル（[`lensbench_core::scatter::Finish`] の JSON の並び）を読む
pub(super) fn read_finishes(
    path: &std::path::Path,
) -> Result<Vec<lensbench_core::scatter::Finish>> {
    let txt = lensbench_core::vfs::read_to_string(path).map_err(Error::io_at(path.display()))?;
    let v: Vec<lensbench_core::scatter::Finish> = serde_json::from_str(&txt)
        .map_err(|e| Error::Invalid(format!("{}: finishes: {e}", path.display())))?;
    for f in &v {
        f.check().map_err(|e| e.at(path.display()))?;
    }
    Ok(v)
}

/// 場面とその系・膜: 場面の系（[`scene_systems`]）に仕上げのファイルを最初の系へ足し、膜の表を読む
pub(super) struct Prepared {
    /// 見ている系を、場面の座標で（光源を置く）
    pub base: System,
    /// 場面の座標から見ている系の大域座標（レイアウト図の座標）への変換。同じなら None
    pub to_view: Option<Frame>,
    pub systems: Vec<SceneSystem>,
    pub scene: Scene,
    pub coat: Coatings,
    pub notes: Vec<String>,
}

pub(super) fn prepare(
    cx: &Cx<'_>,
    coatings: &[PathBuf],
    finishes: Option<&std::path::Path>,
) -> Result<Prepared> {
    let mut notes = Vec::new();
    let mut systems = scene_systems(cx, &mut notes)?;
    let mut base = cx.system.clone();
    let mut to_view = None;
    // プロジェクトでは、場面の系も光源を置く系も、大域座標の基準を最初の面にそろえる
    if cx.source.is_some_and(|x| x.is_project()) {
        for (_, s, _) in &mut systems {
            common_global(s)?;
        }
        if base.glrs != 1 {
            // 場面の座標の基準（最初の有効な面）の、見ている系の大域座標での位置と向き
            to_view = base.frames().surf.iter().skip(1).flatten().next().copied();
            common_global(&mut base)?;
        }
    }
    if let Some(f) = finishes {
        let add = read_finishes(f)?;
        let s = &mut systems[0].1;
        s.edit_raw(|rx| {
            rx.finishes.extend(add);
            Ok(())
        })?;
    }
    // 光源を置く系の波長で追う（光束・状態で波長が違っても、どの系の面の屈折率もこの波長の値）
    let mut sc = Scene::at_wavelengths(&base.wavelengths);
    for (label, s, _) in &systems {
        sc.add_system(label, s, None)?;
    }
    sc.finish()?;
    notes.extend(sc.notes.iter().cloned());
    let mut co = Coatings::for_system(&systems[0].1)?;
    for f in coatings {
        co.load_file(f)?;
    }
    Ok(Prepared {
        base,
        to_view,
        systems,
        scene: sc,
        coat: co,
        notes,
    })
}

/// 場面の系ごとの、像面に置いたカメラ（BS の口の先も）のセンサの半幅 (x, y) [mm]。無ければ None
pub(super) fn sensors(
    cx: &Cx<'_>,
    systems: &[SceneSystem],
    notes: &mut Vec<String>,
) -> Result<Vec<Option<[f64; 2]>>> {
    let Some(src) = cx.source else {
        return Ok(Vec::new());
    };
    (systems.iter())
        .map(|(_, _, v)| {
            let Some((Some(det), more)) = src.detector_block(v)? else {
                return Ok(None);
            };
            let Some((_, _, cam)) = super::power::detector_camera(&det)? else {
                return Ok(None);
            };
            notes.extend(more);
            Ok(Some(cam.sensor.size_mm().map(|v| 0.5 * v)))
        })
        .collect()
}

/// 出来事の数の上限: 省けば場面の面 1 つあたり [`EVENTS_PER_FACE`]・256 以上（多くの面を行き来する光線が
/// 端まで届くように）
pub(super) fn max_events(given: Option<usize>, sc: &Scene) -> usize {
    given.unwrap_or_else(|| (EVENTS_PER_FACE * sc.faces.len()).max(256))
}

/// 経路の出来事の列を「面の名前 種類」の ` > ` でつないだ文字列に
pub(super) fn events_text(
    labels: &[String],
    ev: &[(usize, lensbench_project::raypath::EventKind)],
) -> String {
    ev.iter()
        .map(|(f, k)| format!("{} {}", labels[*f], k.code()))
        .collect::<Vec<_>>()
        .join(" > ")
}

/// 散乱で分かれた枝 1 本の大きさ [バイト]（位置・向き・電場と、出来事の並びの容量）
pub(super) const SCATTER_BRANCH: u64 = 700;

impl Analysis for Nsc {
    type Params = NscParams;
    type Output = Value;
    fn meta(&self) -> Meta {
        Meta {
            name: "nsc",
            about: "Non-sequential trace: detector irradiance and power by ray path (reflections, ghosts)",
            help: "Non-sequential ray trace in the scene of the objects of the system (lenses closed by their edges, mirrors, stops, mechanical parts and the image surface as a detector; for a project, the objects of all beams or beam splitter paths): the next surface is the nearest one, and the rays split into reflected and transmitted rays at each boundary (Fresnel with coatings, polarization, glass absorption). Surfaces, lens edges and mechanical parts can scatter (Lambert, Gauss, ABg) and opaque ones can reflect, by the finishes of the project or of the finishes file. The source is the pupil ray grid of each field, with the power of the rays from the emission of the project's light source (for example the Gaussian of a fiber), or from the pupil apodization of the system when there is no emission. Returns the detector irradiance [W/mm²], the table of ray paths (events in order) by detected power with the irradiance of each path, the energy budget and the detected branches of some source rays to draw on the layout",
        }
    }
    fn memory(&self, cx: &Cx<'_>, a: &NscParams) -> Vec<Load> {
        let nf = chosen_count(a.field, cx.system.fields.len());
        vec![
            // 円の中の光線 1 本が、偏光なしなら 2 本の光源の光線になる（追うのは組ごと）
            Load::new("source grid", &[a.grid, a.grid], nf * 350),
            Load::new("layout rays", &[a.layout_rays], 13_000),
            // 散乱の枝は、追い終わるまで全部を並べて持つ
            Load::new("scatter rays", &[a.scatter_rays], SCATTER_BRANCH),
        ]
    }
    fn run(&self, cx: &Cx<'_>, a: &NscParams) -> Result<Value> {
        let s0 = cx.system;
        let w = wave(s0, a.wave)?.unwrap_or(s0.primary);
        let fs = fields(s0, a.field)?;
        let half = match a.half.as_deref().unwrap_or_default() {
            [] => None,
            [h] => Some([*h, *h]),
            [x, y] => Some([*x, *y]),
            v => {
                let n = v.len();
                return Err(Error::Invalid(format!(
                    "half takes 1 or 2 values ({n} given)"
                )));
            }
        };
        let filter = match a.reflections.as_deref().unwrap_or_default() {
            [] => None,
            [n] => Some((*n, *n)),
            [lo, hi] => Some((*lo, *hi)),
            v => {
                let n = v.len();
                return Err(Error::Invalid(format!(
                    "reflections takes 1 or 2 values ({n} given)"
                )));
            }
        };
        let Prepared {
            base,
            to_view,
            systems,
            scene: sc,
            coat: co,
            mut notes,
        } = prepare(cx, &a.coatings, a.finishes.as_deref())?;
        let sensors = match half {
            Some(_) => Vec::new(),
            None => sensors(cx, &systems, &mut notes)?,
        };
        let mut opts = NscOpts {
            wave: Some(w),
            split: match a.split {
                NscSplit::Auto | NscSplit::Deterministic => Split::Deterministic,
                NscSplit::MonteCarlo => Split::MonteCarlo { seed: a.seed },
            },
            threshold: a.threshold,
            max_events: max_events(a.max_events, &sc),
            detector: DetectorSpec {
                sensors,
                half,
                pixels: [a.pixels, a.pixels],
            },
            filter: filter.map(|r| PathFilter {
                reflections: Some(r),
                via: Vec::new(),
            }),
            scatter_rays: a.scatter_rays,
            seed: a.seed,
        };
        let refs: Vec<&System> = systems.iter().map(|x| &x.1).collect();
        let pol = match a.polarization {
            Polarization::Unpolarized => None,
            Polarization::X => Some([C64::new(1.0, 0.0), C64::new(0.0, 0.0)]),
            Polarization::Y => Some([C64::new(0.0, 0.0), C64::new(1.0, 0.0)]),
        };
        let (power, light, emission) = match a.power {
            Some(p) => (p, Value::Null, None),
            None => source_power(cx, s0, &fs, w)?,
        };
        let pupil = (0..s0.fields.len())
            .map(|f| {
                (fs.contains(&f))
                    .then(|| PupilWeight::new(s0, FieldSel::Index(f), emission.as_ref()))
                    .transpose()
            })
            .collect::<Result<Vec<_>>>()?;
        let weight = |f: usize, x: &[f64], y: &[f64]| {
            (pupil[f].as_ref()).map_or_else(|| vec![0.0; x.len()], |p| p.at(x, y, w))
        };
        let src: Vec<StartRay> = system_source(&base, &fs, a.grid, w, power, pol, &weight)?;
        let mut tr = Tracer::new(&sc, &refs, &co, &opts)?;
        if a.split == NscSplit::Auto {
            // 決まった分岐の枝は、反射の多い経路が残るほど面数の何乗にも増える（膜の無い面の 4 % の反射が 4 回で
            // 閾値 1e-6 を超える）。光源の一部を先に追い、追い切れない見込みならモンテカルロに
            let pr = tr.probe(&src, &spread(src.len(), PROBE_RAYS))?;
            let steps = pr.steps_per_ray * src.len() as f64;
            if steps > AUTO_MAX_STEPS || pr.truncated > 1e-3 {
                notes.push(if pr.capped {
                    let max = lensbench_nsc::MAX_STEPS_PER_RAY;
                    format!(
                        "nsc: in a sample, the deterministic split reached the limit of {max} ray segments per source ray and can't follow every branch, so split auto used monte-carlo"
                    )
                } else {
                    let secs = format!("{:.0}", steps / AUTO_STEPS_PER_S);
                    let per = format!("{:.0}", pr.steps_per_ray);
                    format!(
                        "nsc: the deterministic split would follow about {per} ray segments per source ray (about {secs} s on 4 cores), so split auto used monte-carlo; set split to deterministic to follow every branch"
                    )
                });
                opts.split = Split::MonteCarlo { seed: a.seed };
                tr = Tracer::new(&sc, &refs, &co, &opts)?;
            }
        }
        let used = match opts.split {
            Split::Deterministic => SplitKind::Deterministic,
            Split::MonteCarlo { .. } => SplitKind::MonteCarlo,
        };
        let r = tr.run(&src)?;
        let b = &r.budget;
        if b.truncated > TRUNCATED_ERROR * b.source {
            let pct = format!("{:.2}", 100.0 * b.truncated / b.source);
            return Err(Error::Invalid(if used == SplitKind::MonteCarlo {
                format!(
                    "nsc: {pct} % of the source power stopped at the event limit (max_events) without reaching an end; use a larger max_events"
                )
            } else {
                format!(
                    "nsc: {pct} % of the source power stopped at the event limit (max_events) without reaching an end; use split monte-carlo, a larger threshold or a larger max_events"
                )
            }));
        }
        let labels = tr.labels();
        let detectors: Vec<Value> = r
            .detectors
            .iter()
            .map(|d| {
                let (x, y) = d.centers();
                let irr = d.irradiance();
                let peak = irr.iter().copied().fold(0.0, f64::max);
                json!({
                    "label": d.label, "half_mm": d.half, "nx": d.pixels[0], "ny": d.pixels[1],
                    "pixel_mm2": d.pixel_area(), "power_w": d.total(), "peak_w_mm2": peak,
                    "x": x, "y": y, "irradiance": irr, "hits": d.hits,
                })
            })
            .collect();
        // 行ごとの順次の系（プロジェクトは場面の系ごとの玉の面の書き方で、足す光束の折り返しを決める）
        let mut seqs: Vec<Option<Value>> = vec![None; r.paths.len().min(a.paths)];
        if a.sequential {
            let keys: Vec<Vec<Option<Value>>> = match cx.source {
                Some(s) if s.is_project() => systems
                    .iter()
                    .map(|(_, sy, v)| {
                        Ok(s.lens_faces(v)?
                            .filter(|k| k.len() == sy.surfaces.len())
                            .unwrap_or_default())
                    })
                    .collect::<Result<_>>()?,
                _ => Vec::new(),
            };
            for (q, p) in seqs.iter_mut().zip(&r.paths) {
                *q = Some(super::nsc_seq::sequential(
                    cx,
                    &sc,
                    &systems,
                    &keys,
                    &p.events,
                    a.out.as_deref(),
                    &mut notes,
                )?);
            }
        }
        let rows: Vec<Value> = r
            .paths
            .iter()
            .take(a.paths)
            .enumerate()
            .map(|(i, p)| {
                let area = r.detectors[p.detector].pixel_area();
                let px: Vec<Value> = p
                    .pixels
                    .iter()
                    .map(|&(q, w)| json!([q, w / area]))
                    .collect();
                json!({
                    "rank": i + 1, "detector": r.detectors[p.detector].label,
                    "reflections": p.reflections(), "power_w": p.power,
                    "fraction": p.power / b.source, "rays": p.rays, "events": events_text(labels, &p.events),
                    "pixels": px,
                    "sequential": seqs[i],
                })
            })
            .collect();
        // 図に描く枝: 経路の表の順位（表に無い経路は 0）
        let rank: std::collections::HashMap<
            &[(usize, lensbench_project::raypath::EventKind)],
            usize,
        > = r
            .paths
            .iter()
            .take(a.paths)
            .enumerate()
            .map(|(i, p)| (&p.events[..], i + 1))
            .collect();
        // 追い直すのは描ける本数まで（出力の上限と同じ）
        let ids = spread(src.len(), a.layout_rays.min(MAX_LINES));
        let view = |p: V3| match &to_view {
            Some(f) => add(f.o, mv(&f.r, p)),
            None => p,
        };
        let lines: Vec<Value> = tr
            .polylines(&src, &ids)?
            .into_iter()
            .take(MAX_LINES)
            .map(|l| {
                json!({
                    "path": rank.get(&l.events[..]).copied().unwrap_or(0),
                    "reflections": l.events.iter().filter(|e| e.1.reflects()).count(),
                    "power_w": l.power,
                    "pts": l.pts.iter().map(|&p| view(p)).collect::<Vec<_>>(),
                })
            })
            .collect();
        let mut seen = std::collections::HashSet::new();
        notes.retain(|n| seen.insert(n.clone()));
        notes.extend(co.notes.iter().cloned());
        if b.truncated > 1e-3 * b.source {
            let pct = format!("{:.2}", 100.0 * b.truncated / b.source);
            notes.push(format!(
                "nsc: {pct} % of the source power stopped at the event limit (max_events) without reaching an end; the result may miss light"
            ));
        }
        if r.budget.scatter_fallback > 0 {
            notes.push(format!(
                "scatter: {} scattered rays found no direction inside the unit circle after the redraw limit and went on in the specular direction",
                r.budget.scatter_fallback
            ));
        }
        if used == SplitKind::MonteCarlo {
            notes.push(
                "monte-carlo: the energy budget closes only on average (Russian roulette), so residual_w is not 0"
                    .to_string(),
            );
        }
        Ok(json!({
            "wavelength_um": r.wavelength,
            "split": used,
            "source_rays": r.launched,
            "light_source": light,
            "scene": { "systems": sc.systems, "objects": sc.objects.len(), "faces": sc.faces.len() },
            "budget": {
                "source_w": b.source, "detected_w": b.detected, "absorbed_w": b.absorbed,
                "escaped_w": b.escaped, "discarded_w": b.discarded, "truncated_w": b.truncated,
                "residual_w": b.residual(),
            },
            "detectors": detectors,
            "paths": rows,
            "path_count": r.paths.len(),
            "rays": lines,
            "warnings": notes,
        }))
    }
}

/// 光源のパワーを省いたとき: プロジェクトの光源（`sources`。光束を選ばない系の光源 [`Project::beam_source`]）の、
/// 波長 w のスペクトルの重みの分のうち開口に入るパワー（出方と最初の視野の物体側の開口から、`power-budget` と同じ）。
/// 光源の無いプロジェクト・.zmx は 1 W。光源から決めたら、その内訳（結果の `light_source`）と出方も返す
fn source_power(
    cx: &Cx<'_>,
    s: &System,
    fields: &[usize],
    w: usize,
) -> Result<(f64, Value, Option<Emission>)> {
    let mut notes = Vec::new();
    let Some(text) = cx
        .source
        .map(|x| x.project_devices(&mut notes))
        .transpose()?
        .flatten()
    else {
        return Ok((1.0, Value::Null, None));
    };
    let p = lensbench_project::Project::from_json(&text)?;
    if p.sources.is_empty() {
        return Ok((1.0, Value::Null, None));
    }
    let field = FieldSel::Index(fields.first().copied().unwrap_or(0));
    let (src, link) = match cx.source {
        Some(file) => super::power_link::resolve(file, &p, p.beam_source(None)?, &mut notes)?,
        None => (p.beam_source(None)?.clone(), Value::Null),
    };
    let src_w = src.power()?;
    let sw = src.spectral_weights(&s.wavelengths, &s.weights)?[w];
    let frac = match &src.emission {
        Some(e) => e.fraction(super::power::aperture_size(s, field)?, s.wavelengths[w])?,
        None => 1.0,
    };
    let pw = src_w * sw * frac;
    let mut info = json!({
        "id": src.id, "power_w": src_w, "from_beam": link, "spectral_weight": sw, "coupled": frac,
        "traced_w": pw,
    });
    // 公称の波長だけの光源は 1 本の波長として数えた
    if let Some(n) = src.spectrum.as_ref().and_then(|x| x.note()) {
        info["notes"] = json!([n]);
    }
    Ok((pw, info, src.emission))
}
