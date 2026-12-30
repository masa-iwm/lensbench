//! 系をまたぐ POP（pop-beam）: 初期ビームを始めの面に置き、終わりの面まで面ごとに伝える

use lensbench_core::mem::{size, Load};
use std::path::{Path, PathBuf};

use lensbench_analysis::pop::{self, PopMethod, RayBeamOpts};
use lensbench_analysis::pop_sys::{self, EndPlane, PopSysOpts, StartBeam};
use lensbench_analysis::{pop_phase, zbf};
use lensbench_core::{Error, FieldSel, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use lensbench_analysis::defs::{fields, wave};
use lensbench_analysis::{Analysis, Cx, Meta, Saved};

use super::trace::{beam_sections, beam_summary, save_beam, PopHow};

/// 初期ビームの種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum BeamKind {
    /// Gaussian beam (waist radius, 1/e² intensity)
    #[default]
    Gauss,
    /// Uniform ellipse (radii given by waist; the Top Hat of OpticStudio)
    TopHat,
    /// Uniform rectangle (half widths given by waist)
    TopHatRect,
    /// Field built from real rays on the start surface (the simple POP)
    Rays,
    /// Field read from an OpticStudio beam file (ZBF, binary; beam_file), centered on the chief ray of the start surface
    File,
}

/// 終わりの面での場の平面
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum EndHow {
    /// Plane normal to the beam axis (the chief ray of the field, or the local z axis), as in OpticStudio
    #[default]
    Normal,
    /// Tangent plane of the end surface (its local x, y)
    Tangent,
}

/// 系をまたぐ POP の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct PopBeamParams {
    /// Surface the initial beam starts at (in the medium before it, normal to the chief ray of the field; the beam passes this surface first)
    pub start: lensbench_core::SurfSel,
    /// Surface to propagate to (the image if omitted)
    pub end: Option<lensbench_core::SurfSel>,
    /// Initial beam
    pub beam: BeamKind,
    /// Waist radius x[,y] (gauss), radius x[,y] (top-hat) or half width x[,y] (top-hat-rect)
    #[schemars(length(min = 1, max = 2), extend("x-unit" = "mm"))]
    pub waist: Vec<f64>,
    /// Distance from the start surface to the waist x[,y] (positive along the propagation; gauss only)
    #[schemars(length(min = 1, max = 2), extend("x-unit" = "mm"))]
    pub waist_z: Vec<f64>,
    /// Decenter x,y of the beam on the start surface
    #[schemars(length(min = 2, max = 2), extend("x-unit" = "mm"))]
    pub decenter: Vec<f64>,
    /// Field number (from 1) whose chief ray centers and tilts the beam (on the local z axis of the start surface if omitted; the field of the rays for beam rays, field 1 if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; the primary wavelength if omitted)
    pub wave: Option<usize>,
    /// Total power of the initial beam
    #[schemars(extend("x-unit" = "W"))]
    pub power: f64,
    /// Number of samples on a side of the grid
    #[schemars(extend("x-min" = 8))]
    pub n: usize,
    /// Half width of the initial grid (from the beam size if omitted)
    #[schemars(extend("x-unit" = "mm"))]
    pub half: Option<f64>,
    /// Free-space propagation method
    pub method: PopHow,
    /// Clip with the stop radius on a stop surface without an aperture (only explicit apertures by default, as in OpticStudio)
    pub stop_clip: bool,
    /// Plane of the result on the end surface
    pub end_plane: EndHow,
    /// Treat each surface as a thin phase plate (the field stays in place and only takes the ray phase; closer to OpticStudio). Off: the field moves to where the rays land, including the shift across the surface sag
    pub thin: bool,
    /// Fiber mode radius x[,y] (1/e² intensity) to compute the coupling into a single-mode fiber on the end plane (none if omitted)
    #[schemars(length(min = 1, max = 2), extend("x-unit" = "mm"))]
    pub fiber: Option<Vec<f64>>,
    /// Center x,y of the fiber mode on the end plane
    #[schemars(length(min = 2, max = 2), extend("x-unit" = "mm"))]
    pub fiber_decenter: Vec<f64>,
    /// Tilt of the fiber axis x,y (direction cosines)
    #[schemars(length(min = 2, max = 2))]
    pub fiber_tilt: Vec<f64>,
    /// Beam file (ZBF) for beam file
    #[schemars(extend("x-kind" = "path"))]
    pub beam_file: Option<PathBuf>,
    /// Number of rays on a side of the pupil grid (beam rays)
    #[schemars(extend("x-min" = 2))]
    pub rays: usize,
    /// Also include the irradiance and phase grids in the result (grid_irradiance [W/mm²] and grid_phase [rad, without the pilot beam, connected in 2D, null below 1e-3 of the peak]; index j·nx + i, j along +y)
    pub grid: bool,
    /// Fit the phase on the end plane (without the pilot beam) to Standard Zernike terms Z1–Z37 [waves], weighted by the irradiance
    pub zernike: bool,
    /// Circle x, y, radius of the Zernike fit on the end plane (implies zernike; centered on the irradiance centroid and covering the beam if omitted)
    #[schemars(length(min = 3, max = 3), extend("x-unit" = "mm"))]
    pub zernike_circle: Option<Vec<f64>>,
    /// Distance from the end plane to the center of the reference sphere of the Zernike fit, along the propagation (positive: a wave converging to a point after the plane; the pilot beam if omitted). Give the distance to the image point to compare with the ray wavefront
    #[schemars(extend("x-unit" = "mm"))]
    pub zernike_sphere: Option<f64>,
}

impl Default for PopBeamParams {
    fn default() -> Self {
        PopBeamParams {
            start: 1.into(),
            end: None,
            beam: BeamKind::Gauss,
            waist: vec![1.0],
            waist_z: vec![0.0],
            decenter: vec![0.0, 0.0],
            field: None,
            wave: None,
            power: 1.0,
            n: 256,
            half: None,
            method: PopHow::Auto,
            stop_clip: false,
            end_plane: EndHow::Normal,
            thin: false,
            fiber: None,
            fiber_decenter: vec![0.0, 0.0],
            fiber_tilt: vec![0.0, 0.0],
            beam_file: None,
            rays: 65,
            grid: false,
            zernike: false,
            zernike_circle: None,
            zernike_sphere: None,
        }
    }
}

/// 系をまたぐ POP の結果
pub(super) struct PopBeamOut {
    v: Value,
    beam: pop::Beam,
}

impl Serialize for PopBeamOut {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.v.serialize(s)
    }
}

impl JsonSchema for PopBeamOut {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PopBeamOut".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "object", "description": "面ごとの記録と終わりの面の場の要約・断面の照度" })
    }
}

/// 1 つか 2 つの値を (x, y) に
fn pair(v: &[f64], what: &str) -> Result<(f64, f64)> {
    match v {
        [a] => Ok((*a, *a)),
        [a, b] => Ok((*a, *b)),
        _ => Err(Error::Invalid(format!("give 1 or 2 values for {what}"))),
    }
}

pub(super) struct PopBeam;

impl Analysis for PopBeam {
    type Params = PopBeamParams;
    type Output = PopBeamOut;
    fn figure(
        &self,
        o: &PopBeamOut,
        fx: &lensbench_analysis::figure::FigureCx,
    ) -> Option<lensbench_analysis::figure::Figure> {
        super::figs::pop(&o.v, fx)
    }
    fn figure_json(
        &self,
        v: &Value,
        fx: &lensbench_analysis::figure::FigureCx,
    ) -> Option<lensbench_analysis::figure::Figure> {
        super::figs::pop(v, fx)
    }
    fn has_figure(&self) -> bool {
        true
    }
    fn figure_params(&self, p: &mut serde_json::Map<String, Value>) {
        p.entry("grid").or_insert(Value::Bool(true));
        p.entry("zernike").or_insert(Value::Bool(true));
    }
    fn meta(&self) -> Meta {
        Meta {
            name: "pop-beam",
            about: "POP through the system: a beam propagated surface by surface",
            help: "Physical optics propagation through the system: place an initial beam (gauss, top-hat, a field from rays, or a beam file) on the start surface and propagate it through the start surface to the end surface, with free-space diffraction between surfaces and a ray-traced phase at each surface (apertures, mirrors and coordinate breaks included); the irradiance on the end surface and a record per surface. --save writes the grid (csv, npz), everything (json) or the field as an OpticStudio beam file (zbf)",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, p: &PopBeamParams) -> Vec<Load> {
        let map = if p.grid { size::CELL } else { 0 };
        vec![
            Load::new("pupil grid", &[p.rays, p.rays], 350),
            Load::new("grid", &[p.n, p.n], 530 + map),
        ]
    }
    fn run(&self, cx: &Cx<'_>, p: &PopBeamParams) -> Result<PopBeamOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?.unwrap_or(s.primary);
        let field = match p.field {
            Some(f) => Some(FieldSel::Index(fields(s, Some(f))?[0])),
            None => None,
        };
        let mut file_warn = None;
        let sb = match p.beam {
            BeamKind::Gauss => StartBeam::Gauss {
                waist: pair(&p.waist, "waist")?,
                waist_z: pair(&p.waist_z, "waist_z")?,
                decenter: pair(&p.decenter, "decenter")?,
            },
            BeamKind::TopHat => StartBeam::TopHat {
                half: pair(&p.waist, "waist")?,
                decenter: pair(&p.decenter, "decenter")?,
            },
            BeamKind::TopHatRect => StartBeam::TopHatRect {
                half: pair(&p.waist, "waist")?,
                decenter: pair(&p.decenter, "decenter")?,
            },
            BeamKind::Rays => StartBeam::Rays(RayBeamOpts {
                rays: p.rays,
                ..Default::default()
            }),
            BeamKind::File => {
                let Some(path) = &p.beam_file else {
                    return Err(Error::Invalid("beam file needs beam_file".into()));
                };
                let mut b = zbf::read_zbf(path, 1.0)?.beam;
                let (dx, dy) = pair(&p.decenter, "decenter")?;
                b.x0 += dx;
                b.y0 += dy;
                let wl = s.wavelengths[w] * 1e-3;
                if ((b.wl - wl) / wl).abs() > 1e-6 {
                    file_warn = Some(format!(
                        "the beam file is for {:.6} µm; it is propagated at the system wavelength {:.6} µm",
                        b.wl * 1e3,
                        s.wavelengths[w]
                    ));
                }
                StartBeam::Beam(b)
            }
        };
        let o = PopSysOpts {
            start: p.start.index(s)?,
            end: match &p.end {
                Some(x) => x.index(s)?,
                None => s.image(),
            },
            field: if p.beam == BeamKind::Rays {
                field.or(Some(FieldSel::Index(0)))
            } else {
                field
            },
            wave: w,
            n: p.n,
            half: p.half.map(|h| (h, h)),
            power: p.power,
            method: match p.method {
                PopHow::Auto => PopMethod::Auto,
                PopHow::Fresnel => PopMethod::Fresnel,
                PopHow::Angular => PopMethod::Angular,
                PopHow::Direct => PopMethod::Direct,
            },
            stop_clip: p.stop_clip,
            thin: p.thin,
            end_plane: match p.end_plane {
                EndHow::Tangent => EndPlane::Tangent,
                EndHow::Normal => EndPlane::Normal,
            },
        };
        let mut r = pop_sys::pop_system(s, &sb, &o)?;
        r.warnings.extend(file_warn);
        let pb = &r.beam;
        let steps: Vec<Value> = r
            .steps
            .iter()
            .map(|st| {
                json!({
                    "surface": st.surface, "distance": st.distance,
                    "method": st.method.map(|m| format!("{m:?}").to_lowercase()),
                    "kernel_step": st.kernel_step, "fresnel_error": st.fresnel_error,
                    "power": st.power, "lost": st.lost, "rms_width": st.rms_width, "peak": st.peak,
                    "phase_step": st.phase_step, "dx": st.dx, "dy": st.dy,
                })
            })
            .collect();
        let ig = pb.irradiance_grid();
        let colm = |i: usize| -> Vec<f64> { ig.rows().map(|r| r[i]).collect() };
        let last = r.steps.last();
        let mut v = json!({
            "unit": "mm, W/mm²",
            "start": o.start, "end": o.end, "surface": o.end,
            "wavelength_um": s.wavelengths[w], "beam": p.beam,
            "distance": last.map_or(0.0, |st| st.distance),
            "method": last.and_then(|st| st.method).map(|m| format!("{m:?}").to_lowercase()),
            "input": beam_summary(&r.start_beam),
            "output": beam_summary(pb),
            "steps": steps,
            "x": ig.x(),
            "irradiance_x": ig.row(pb.ny / 2),
            "y": ig.y(),
            "irradiance_y": colm(pb.nx / 2),
            "warnings": r.warnings,
        });
        beam_sections(&mut v, pb);
        if let Some(fw) = &p.fiber {
            let (wx, wy) = pair(fw, "fiber")?;
            if !(wx > 0.0 && wy > 0.0) {
                return Err(Error::Invalid(format!("fiber mode radius {wx} {wy}")));
            }
            let m = lensbench_analysis::pop_stats::FiberMode {
                waist: (wx, wy),
                center: pair(&p.fiber_decenter, "fiber_decenter")?,
                tilt: pair(&p.fiber_tilt, "fiber_tilt")?,
            };
            let f = pb.fiber_overlap(&m);
            let sys = f.receiver * pb.power() / p.power;
            if f.phase_step > std::f64::consts::FRAC_PI_2 {
                if let Some(a) = v["warnings"].as_array_mut() {
                    a.push(json!(format!(
                        "fiber coupling: the phase changes by {:.2} rad between samples; increase n or move the end plane near the focus",
                        f.phase_step
                    )));
                }
            }
            v["fiber"] = json!({
                "receiver": f.receiver, "system": sys, "transmission": pb.power() / p.power,
                "phase_step": f.phase_step,
            });
        }
        let circle = match p.zernike_circle.as_deref() {
            None => None,
            Some(&[x, y, r]) => Some((x, y, r)),
            Some(_) => {
                return Err(Error::Invalid(
                    "give x, y, radius for zernike_circle".into(),
                ))
            }
        };
        if p.grid || p.zernike || circle.is_some() || p.zernike_sphere.is_some() {
            let pm = pop_phase::phase_map(pb);
            if p.grid {
                v["grid_irradiance"] = json!(ig.data());
                v["grid_phase"] = json!(pm.phase);
            }
            if p.zernike || circle.is_some() || p.zernike_sphere.is_some() {
                // 引数の誤りは誤りにし、標本が足りずに当てはめられないときは（GUI の図はいつも zernike を付けるので）
                // 照度・位相の結果は返して warnings に書く
                if let Some((_, _, r)) = circle {
                    if !(r > 0.0 && r.is_finite()) {
                        return Err(Error::Invalid(format!(
                            "Zernike circle: radius must be positive, got {r}"
                        )));
                    }
                }
                if let Some(d) = p.zernike_sphere {
                    if !(d.is_finite() && d != 0.0) {
                        return Err(Error::Invalid(format!(
                            "reference sphere distance must be finite and nonzero, got {d}"
                        )));
                    }
                }
                match pop_phase::beam_zernike(pb, &pm, circle, 37, p.zernike_sphere) {
                    Ok(z) => {
                        if z.excluded_power > 1e-3 {
                            if let Some(a) = v["warnings"].as_array_mut() {
                                a.push(json!(format!(
                                    "Zernike fit: {} samples ({:.2} % of the irradiance in the circle) are left out where the phase cannot be connected reliably (fringe zeros, a step over π/2 between samples, or apart from the peak); increase n if they are not at zeros",
                                    z.excluded,
                                    100.0 * z.excluded_power
                                )));
                            }
                        }
                        v["zernike"] = json!({
                            "kind": "standard", "unit": "waves",
                            "center": [z.center.0, z.center.1], "radius": z.radius,
                            "sphere": z.sphere.is_finite().then_some(z.sphere),
                            "coef": z.coef, "rms": z.rms, "rms_residual": z.rms_residual,
                            "points": z.points, "excluded": z.excluded,
                        });
                    }
                    Err(e) => {
                        if let Some(a) = v["warnings"].as_array_mut() {
                            a.push(json!(e.to_string()));
                        }
                    }
                }
            }
        }
        Ok(PopBeamOut { v, beam: r.beam })
    }
    fn save(&self, out: &PopBeamOut, path: &Path) -> Option<Result<Saved>> {
        if path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("zbf"))
        {
            // 結果の平面は伝搬の向きを +z とする（鏡の後も）。効率はファイバ結合を計算していれば書く
            let f = |k: &str| out.v["fiber"][k].as_f64().unwrap_or(0.0);
            return Some(
                zbf::write_zbf(&out.beam, path, 1.0, f("receiver"), f("system")).map(|_| {
                    let mut v = out.v.clone();
                    v["written"] = json!(path.display().to_string());
                    Saved::Written(v)
                }),
            );
        }
        Some(save_beam(&out.v, &out.beam, path))
    }
}
