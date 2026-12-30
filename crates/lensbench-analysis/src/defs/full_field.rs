//! full-field-aberration: 視野の格子の上の Zernike の収差（OpticStudio の Full-Field Aberration）。

use super::basic::zern_opts;
use super::WAVE_POINT;
use super::{field_unit, wave};
use super::{figs_map, figure_fns};
use crate::analysis::{self, ZernKind};
use crate::registry::{Analysis, Cx, Meta};
use lensbench_core::mem::{size, Load};
use lensbench_core::system::{FieldNorm, FieldSel};
use lensbench_core::{Error, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 格子の形
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FieldShape {
    /// 楕円（半幅の楕円の外は求めない）
    #[default]
    Elliptical,
    Rectangular,
}

/// 描く収差
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FfAberration {
    /// 焦点ずれ Z4
    #[default]
    Defocus,
    /// 1 次の非点 Z5・Z6（大きさ √(Z5² + Z6²)、角度 atan2(−Z5, −Z6)/2）
    Astigmatism,
    /// 1 次のコマ Z7・Z8（大きさ √(Z7² + Z8²)、角度 atan2(−Z7, −Z8)）
    Coma,
    /// term で選ぶ項
    Term,
}

/// 値の出し方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FfDisplay {
    /// そのまま
    #[default]
    Absolute,
    /// 全部の点の平均を引く（非点・コマは項ごとに）
    Relative,
    /// 全部の点の平均（非点・コマは項ごと）
    Average,
}

/// Full-Field Aberration の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct FullFieldParams {
    /// Field number the grid is centered on (from 1)
    #[schemars(extend("x-min" = 1))]
    pub field: usize,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Grid shape: elliptical (points outside the ellipse of the half widths are not computed) or rectangular
    pub shape: FieldShape,
    /// Half width of the grid in x [field units]. The largest |x| of the fields if omitted
    pub half_x: Option<f64>,
    /// Half width of the grid in y [field units]. The largest |y| of the fields if omitted
    pub half_y: Option<f64>,
    /// Number of field points in x
    #[schemars(extend("x-min" = 1))]
    pub nx: usize,
    /// Number of field points in y
    #[schemars(extend("x-min" = 1))]
    pub ny: usize,
    /// Aberration: defocus (Z4), astigmatism (Z5, Z6), coma (Z7, Z8) or term
    pub aberration: FfAberration,
    /// Zernike Standard term for aberration term
    pub term: Option<usize>,
    /// absolute, relative (minus the average over the points) or average
    pub display: FfDisplay,
    /// Number of Zernike Standard terms of the fit
    #[schemars(extend("x-min" = 1))]
    pub terms: usize,
    /// Pupil grid side of the fit
    #[schemars(extend("x-min" = 4))]
    pub n: usize,
    /// Subaperture [Sx, Sy, Sr] of each fit (as zernike)
    pub subaperture: Option<[f64; 3]>,
    /// Reference the OPD to the image surface vertex (as zernike)
    pub vertex: bool,
    /// Surface to evaluate at (as zernike; the image if omitted)
    pub surface: Option<lensbench_core::SurfSel>,
}

impl Default for FullFieldParams {
    fn default() -> Self {
        FullFieldParams {
            field: 1,
            wave: None,
            shape: FieldShape::Elliptical,
            half_x: None,
            half_y: None,
            nx: 11,
            ny: 11,
            aberration: FfAberration::Defocus,
            term: None,
            display: FfDisplay::Absolute,
            terms: 37,
            n: 32,
            subaperture: None,
            vertex: false,
            surface: None,
        }
    }
}

/// Full-Field Aberration の結果。地図は `value[iy][ix]`（視野 y[iy]・x[ix]）、格子の形・視野の正規化の外と
/// 当てはめられない点は null
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FullFieldOut {
    pub unit: String,
    /// 視野の単位（deg か長さ）
    pub field_unit: String,
    pub aberration: FfAberration,
    pub display: FfDisplay,
    /// 使った Zernike Standard の項（1 始まり）
    pub terms: Vec<usize>,
    /// 視野の x の値（列）
    pub x: Vec<f64>,
    /// 視野の y の値（行、小さい順）
    pub y: Vec<f64>,
    /// 係数か、非点・コマの大きさ [波]
    #[serde(deserialize_with = "crate::nan::vv")]
    pub value: Vec<Vec<f64>>,
    /// 非点・コマの向き [deg]（ほかは空）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[serde(deserialize_with = "crate::nan::vv")]
    pub angle: Vec<Vec<f64>>,
    /// 全部の点の平均（非点・コマは項ごとの平均の大きさ）[波]
    #[serde(deserialize_with = "crate::nan::f")]
    pub average: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub(super) struct FullField;

/// −w〜w を n 点（1 点なら 0）
fn steps(c: f64, w: f64, n: usize) -> Vec<f64> {
    if n == 1 {
        return vec![c];
    }
    (0..n)
        .map(|i| c - w + 2.0 * w * i as f64 / (n - 1) as f64)
        .collect()
}

impl Analysis for FullField {
    type Params = FullFieldParams;
    type Output = FullFieldOut;
    figure_fns!(FullFieldOut, figs_map::full_field);
    fn meta(&self) -> Meta {
        Meta {
            name: "full-field-aberration",
            about: "Zernike aberration over a grid of fields [waves]",
            help: "Full-field aberration (OpticStudio's Full-Field Aberration): the Zernike Standard fit of the wavefront (as zernike) at an nx × ny grid of fields centered on field, and the defocus (Z4), the astigmatism (Z5, Z6) or coma (Z7, Z8) magnitude and angle, or one term. Points outside the grid shape or the field normalization are null",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, p: &FullFieldParams) -> Vec<Load> {
        vec![
            Load::new("pupil grid", &[p.n, p.n], WAVE_POINT),
            Load::new(
                "field grid",
                &[p.nx, p.ny],
                (p.terms as u64).max(8) * size::CELL,
            ),
        ]
    }
    fn field_sizes(&self) -> &'static [&'static str] {
        &["half_x", "half_y"]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &FullFieldParams) -> Result<FullFieldOut> {
        let (t, o) = zern_opts(cx.system, p.subaperture, p.vertex, p.surface.as_ref())?;
        // 視野の格子は評価する系の単位で（像で決めた視野は、途中の面では角度などに直してある）
        let given = [("half_x", p.half_x), ("half_y", p.half_y)];
        let sizes: Vec<&str> = (given.iter().filter(|h| h.1.is_some()))
            .map(|h| h.0)
            .collect();
        crate::image_at::check_sizes(cx.system, &t, &sizes)?;
        let s: &lensbench_core::System = &t;
        let w = wave(s, p.wave)?;
        let terms: Vec<usize> = match p.aberration {
            FfAberration::Defocus => vec![4],
            FfAberration::Astigmatism => vec![5, 6],
            FfAberration::Coma => vec![7, 8],
            FfAberration::Term => match p.term {
                Some(t) if t >= 1 && t <= p.terms => vec![t],
                t => {
                    return Err(Error::Invalid(format!(
                        "aberration term needs term 1 to terms ({}; got {t:?})",
                        p.terms
                    )))
                }
            },
        };
        if terms.iter().any(|&t| t > p.terms) {
            return Err(Error::Invalid(format!(
                "terms {} must include term {}",
                p.terms,
                terms[terms.len() - 1]
            )));
        }
        if p.field == 0 || p.field > s.fields.len() {
            return Err(Error::Invalid(format!(
                "field {} (1 to {})",
                p.field,
                s.fields.len()
            )));
        }
        let c = &s.fields[p.field - 1];
        let max = |f: fn(&lensbench_core::system::Field) -> f64| {
            s.fields.iter().map(f).fold(0.0, f64::max)
        };
        let hx = p.half_x.unwrap_or_else(|| max(|f| f.x.abs()));
        let hy = p.half_y.unwrap_or_else(|| max(|f| f.y.abs()));
        for h in [hx, hy] {
            if !(h >= 0.0) || !h.is_finite() {
                return Err(Error::Invalid(format!(
                    "the half width must be 0 or more ({h})"
                )));
            }
        }
        let xs = steps(c.x, hx, p.nx.max(1));
        let mut ys = steps(c.y, hy, p.ny.max(1));
        ys.sort_by(f64::total_cmp);
        let (fnx, fny) = s.field_norm_values();
        let pts: Vec<(usize, usize)> = (0..ys.len())
            .flat_map(|iy| (0..xs.len()).map(move |ix| (ix, iy)))
            .collect();
        let inside = |ix: usize, iy: usize| {
            let (dx, dy) = (xs[ix] - c.x, ys[iy] - c.y);
            let shape = match p.shape {
                FieldShape::Rectangular => true,
                FieldShape::Elliptical => {
                    let e = |d: f64, h: f64| if h > 0.0 { (d / h).powi(2) } else { 0.0 };
                    e(dx, hx) + e(dy, hy) <= 1.0 + 1e-9
                }
            };
            let (a, b) = (xs[ix] / fnx, ys[iy] / fny);
            let norm = match s.field_norm {
                FieldNorm::Radial => a * a + b * b <= 1.0 + 1e-9,
                FieldNorm::Rect => a.abs() <= 1.0 + 1e-9 && b.abs() <= 1.0 + 1e-9,
            };
            shape && norm
        };
        let fit = |&(ix, iy): &(usize, usize)| -> Option<Result<Vec<f64>>> {
            if !inside(ix, iy) {
                return None;
            }
            let f = FieldSel::Norm(xs[ix] / fnx, ys[iy] / fny);
            Some(
                analysis::zernike_with(s, f, w, ZernKind::Standard, p.terms, p.n, false, 0.0, &o)
                    .map(|z| terms.iter().map(|&t| z.coef[t - 1]).collect()),
            )
        };
        let res: Vec<Option<Result<Vec<f64>>>> = lensbench_core::par::map(&pts, fit);
        let mut warnings = Vec::new();
        let comps: Vec<Option<Vec<f64>>> = res
            .into_iter()
            .zip(&pts)
            .map(|(r, &(ix, iy))| match r {
                Some(Ok(v)) => Some(v),
                Some(Err(e)) => {
                    warnings.push(format!(
                        "field ({}, {}): {e}",
                        xs[ix],
                        ys[iy],
                        e = e.warning_text()
                    ));
                    None
                }
                None => None,
            })
            .collect();
        let ok: Vec<&Vec<f64>> = comps.iter().flatten().collect();
        if ok.is_empty() {
            return Err(Error::Invalid(format!(
                "no field point could be fitted ({why})",
                why = warnings
                    .first()
                    .map_or("no point inside the grid", |w| w.as_str())
            )));
        }
        let mean: Vec<f64> = (0..terms.len())
            .map(|k| ok.iter().map(|v| v[k]).sum::<f64>() / ok.len() as f64)
            .collect();
        let shown = |v: &[f64]| -> Vec<f64> {
            match p.display {
                FfDisplay::Absolute => v.to_vec(),
                FfDisplay::Relative => v.iter().zip(&mean).map(|(a, m)| a - m).collect(),
                FfDisplay::Average => mean.clone(),
            }
        };
        let vector = terms.len() == 2;
        let mag = |v: &[f64]| if vector { v[0].hypot(v[1]) } else { v[0] };
        let ang = |v: &[f64]| {
            let a = (-v[0]).atan2(-v[1]).to_degrees();
            if p.aberration == FfAberration::Astigmatism {
                a / 2.0
            } else {
                a
            }
        };
        let (nx, ny) = (xs.len(), ys.len());
        let mut value = vec![vec![f64::NAN; nx]; ny];
        let mut angle = if vector {
            vec![vec![f64::NAN; nx]; ny]
        } else {
            Vec::new()
        };
        for (v, &(ix, iy)) in comps.iter().zip(&pts) {
            if let Some(v) = v {
                let d = shown(v);
                value[iy][ix] = mag(&d);
                if vector {
                    angle[iy][ix] = ang(&d);
                }
            }
        }
        Ok(FullFieldOut {
            unit: "waves".into(),
            field_unit: field_unit(s),
            aberration: p.aberration,
            display: p.display,
            terms,
            x: xs,
            y: ys,
            value,
            angle,
            average: mag(&mean),
            warnings,
        })
    }
}
