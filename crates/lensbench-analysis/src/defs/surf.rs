//! 面の形の図（OpticStudio の Surface Sag・Curvature・Slope・Phase・Phase Slope とその Cross Section、Sag Table）
//!
//! 値は面の局所座標 (x, y) の点で、形 [`lensbench_core::shape::Shape::sag`] の矢高と勾配（曲率は勾配の中心差分）、
//! 位相は Binary 2・利用者定義の形の位相（[rad] を周期 = 2π rad にする）から求める。

use super::{figs_map, figure_fns};
use lensbench_core::bfs::{Bfs, BfsMethod};
use lensbench_core::{Error, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::registry::{Analysis, Cx, Meta};

/// 図・断面の最適球を当てはめる格子の 1 辺の点の数
const BFS_GRID: usize = 257;

/// 図にする量
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SurfQty {
    /// 矢高 z [レンズ単位]
    #[default]
    Sag,
    /// 曲率 [1/レンズ単位]
    Curvature,
    /// 傾き（無次元、dz/ds）
    Slope,
    /// 位相 [周期 = 2π rad]
    Phase,
    /// 位相の傾き [周期/レンズ単位]
    PhaseSlope,
}

/// 曲率・傾きの向き
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SurfDir {
    /// 半径の向き（頂点から点への向き）
    #[default]
    Tangential,
    /// 半径に垂直な向き
    Sagittal,
    X,
    Y,
    /// 長さ（傾きは勾配の長さ、曲率は x・y の法曲率のベクトルの長さ）
    Modulus,
}

/// 矢高から引くもの（矢高・曲率・傾き）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SurfRemove {
    #[default]
    None,
    /// 頂点の曲率の球（OpticStudio の Base Radius）
    BaseRoc,
    /// 最適球（`bfs` の求め方）
    Bfs,
}

/// 面の形の図・断面の共通の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct SurfShapeParams {
    /// Surface (number or comment)
    #[serde(deserialize_with = "super::coat::num_or_str")]
    pub surface: Option<String>,
    /// Quantity: sag, curvature, slope, phase or phase-slope
    pub data: SurfQty,
    /// Direction of the curvature or slope: tangential (radial), sagittal, x, y or modulus
    pub dir: SurfDir,
    /// Remove from the sag (sag, curvature, slope): none, base-roc (the sphere of the vertex curvature) or bfs
    pub remove: SurfRemove,
    /// Best-fit sphere: min-volume, min-rms (vertex on the surface) or min-rms-offset
    pub bfs: BfsMethod,
    /// Best-fit sphere on the other side (min-volume only)
    pub reverse: bool,
    /// Remove the Zernike piston from the phase
    pub remove_piston: bool,
    /// Remove the Zernike x tilt from the phase
    pub remove_tilt_x: bool,
    /// Remove the Zernike y tilt from the phase
    pub remove_tilt_y: bool,
    /// Remove the Zernike power (defocus) from the phase
    pub remove_power: bool,
    /// Points across the diameter (odd, up to 1025)
    #[schemars(extend("x-min" = 3))]
    pub sampling: usize,
}

impl Default for SurfShapeParams {
    fn default() -> Self {
        SurfShapeParams {
            surface: None,
            data: SurfQty::Sag,
            dir: SurfDir::Tangential,
            remove: SurfRemove::None,
            bfs: BfsMethod::MinVolume,
            reverse: false,
            remove_piston: false,
            remove_tilt_x: false,
            remove_tilt_y: false,
            remove_power: false,
            sampling: 65,
        }
    }
}

/// 面の形の図の設定
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct SurfaceMapParams {
    #[serde(flatten)]
    pub common: SurfShapeParams,
}

/// 断面の設定
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct SurfaceSectionParams {
    #[serde(flatten)]
    pub common: SurfShapeParams,
    /// Direction of the section from the local x axis (0: x-z plane, 90: y-z plane)
    #[schemars(extend("x-unit" = "deg"))]
    pub angle: f64,
}

/// 当てはめた最適球（または頂点の球）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SurfSphere {
    /// 曲率半径（平面は 0）
    pub radius: f64,
    /// 頂点の z のずれ
    pub offset: f64,
}

/// 面の形の図の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SurfaceMapOut {
    pub surface: usize,
    /// 面のコメント
    pub comment: String,
    pub data: SurfQty,
    pub dir: SurfDir,
    /// 値の単位（mm・1/mm・空（無次元）・periods・periods/mm）
    pub unit: String,
    /// 図の幅（クリア半径の 2 倍）[レンズ単位]
    pub width: f64,
    /// 列の x、行の y [レンズ単位]（中心が頂点）
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    /// 値（`values[iy][ix]`、iy は y の小さい方から）。クリア半径の外は null
    #[serde(deserialize_with = "crate::nan::vv")]
    pub values: Vec<Vec<f64>>,
    /// 値の最大 − 最小と RMS（√(Σv²/N)、クリア半径の中の点）
    pub pv: f64,
    pub rms: f64,
    /// 引いた球（remove が none 以外）
    pub sphere: Option<SurfSphere>,
    pub warnings: Vec<String>,
}

/// 断面の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SurfaceSectionOut {
    pub surface: usize,
    pub comment: String,
    pub data: SurfQty,
    pub dir: SurfDir,
    pub unit: String,
    pub angle: f64,
    /// 断面の上の位置（−クリア半径〜＋クリア半径）と、その点の x・y
    pub s: Vec<f64>,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub values: Vec<f64>,
    pub sphere: Option<SurfSphere>,
    pub warnings: Vec<String>,
}

/// 面を選ぶ（番号かコメント、省けば面 1）
fn pick(s: &System, sel: Option<&str>) -> Result<usize> {
    let k = match sel {
        Some(t) => s.find_surface(t)?,
        None => 1,
    };
    let d = s
        .surfaces
        .get(k)
        .ok_or_else(|| Error::Invalid(format!("no surface {k}")))?;
    if k == 0 || d.is_coord_break() {
        return Err(Error::Invalid(format!(
            "{} has no shape (object or coordinate break)",
            s.surf_label(k)
        )));
    }
    Ok(k)
}

/// 面の値の求め方（球を引いた矢高と、Zernike の項を引いた位相）
struct Eval<'a> {
    s: &'a System,
    k: usize,
    sphere: Option<Bfs>,
    /// 位相から引く a0 + a1 Z2 + a2 Z3 + a3 Z4 の係数（Zernike Standard、正規化半径はクリア半径）
    zern: [f64; 4],
    semi: f64,
}

impl Eval<'_> {
    /// 引いた後の矢高と勾配
    fn sag(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let (z, zx, zy) = self.s.surfaces[self.k].shape().sag(x, y);
        match &self.sphere {
            None => (z, zx, zy),
            Some(b) => {
                let r = x.hypot(y);
                let g = if r > 0.0 { b.slope(r) / r } else { b.c };
                (z - b.sag(r), zx - g * x, zy - g * y)
            }
        }
    }

    /// 位相 [rad] と勾配（位相のない面は 0）
    fn phase_raw(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let d = &self.s.surfaces[self.k];
        if let Some(b) = d.bin2() {
            return b.phase(x, y);
        }
        if let Some(u) = d.user_shape() {
            if let Some(p) = u.phase(x, y) {
                return p;
            }
        }
        (0.0, 0.0, 0.0)
    }

    /// 引いた後の位相 [rad] と勾配
    fn phase(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let (p, px, py) = self.phase_raw(x, y);
        let (u, v) = (x / self.semi, y / self.semi);
        let [a0, a1, a2, a3] = self.zern;
        let s3 = 3f64.sqrt();
        let f = a0 + a1 * 2.0 * u + a2 * 2.0 * v + a3 * s3 * (2.0 * (u * u + v * v) - 1.0);
        let fx = (a1 * 2.0 + a3 * s3 * 4.0 * u) / self.semi;
        let fy = (a2 * 2.0 + a3 * s3 * 4.0 * v) / self.semi;
        (p - f, px - fx, py - fy)
    }

    /// 点 (x, y) の値。頂点での半径の向きは角度 at0 [rad]（図は x、断面は断面の向き。OpticStudio と同じ）
    fn value(&self, q: SurfQty, dir: SurfDir, x: f64, y: f64, at0: f64) -> f64 {
        let tau = std::f64::consts::TAU;
        let r = x.hypot(y);
        let (cr, sr) = if r > 0.0 {
            (x / r, y / r)
        } else {
            (at0.cos(), at0.sin())
        };
        let dir_vec = |dd: SurfDir| match dd {
            SurfDir::Tangential => (cr, sr),
            SurfDir::Sagittal => (-sr, cr),
            SurfDir::X => (1.0, 0.0),
            SurfDir::Y | SurfDir::Modulus => (0.0, 1.0),
        };
        let slope = |g: (f64, f64)| match dir {
            SurfDir::Modulus => g.0.hypot(g.1),
            d => {
                let t = dir_vec(d);
                g.0 * t.0 + g.1 * t.1
            }
        };
        match q {
            SurfQty::Sag => self.sag(x, y).0,
            SurfQty::Slope => {
                let (_, zx, zy) = self.sag(x, y);
                slope((zx, zy))
            }
            SurfQty::Phase => self.phase(x, y).0 / tau,
            SurfQty::PhaseSlope => {
                let (_, px, py) = self.phase(x, y);
                slope((px / tau, py / tau))
            }
            SurfQty::Curvature => {
                // 2 次の微分は勾配の中心差分
                let h = 1e-5 * self.semi.max(1e-6);
                let (_, gx, gy) = self.sag(x, y);
                let (_, ax, ay) = self.sag(x + h, y);
                let (_, bx, by) = self.sag(x - h, y);
                let (_, cx, cy) = self.sag(x, y + h);
                let (_, dx, dy) = self.sag(x, y - h);
                let zxx = (ax - bx) / (2.0 * h);
                let zyy = (cy - dy) / (2.0 * h);
                let zxy = ((ay - by) + (cx - dx)) / (4.0 * h);
                let w = (1.0 + gx * gx + gy * gy).sqrt();
                // 向き t（面の xy 平面の）の法曲率 II(t,t) / I(t,t)
                let kn = |t: (f64, f64)| {
                    let ii = (zxx * t.0 * t.0 + 2.0 * zxy * t.0 * t.1 + zyy * t.1 * t.1) / w;
                    let gt = gx * t.0 + gy * t.1;
                    ii / (t.0 * t.0 + t.1 * t.1 + gt * gt)
                };
                match dir {
                    // x と y の法曲率を成分とするベクトルの長さ（OpticStudio の Modulus と同じ）
                    SurfDir::Modulus => kn((1.0, 0.0)).hypot(kn((0.0, 1.0))),
                    d => kn(dir_vec(d)),
                }
            }
        }
    }
}

fn unit(q: SurfQty) -> String {
    // 系の長さは読み込みで mm にそろえてある（.zmx の UNIT CM・IN・M も mm に直す）
    let u = "mm";
    match q {
        SurfQty::Sag => u.to_string(),
        SurfQty::Curvature => format!("1/{u}"),
        SurfQty::Slope => String::new(),
        SurfQty::Phase => "periods".into(),
        SurfQty::PhaseSlope => format!("periods/{u}"),
    }
}

/// 設定を確かめて求め方を作る
fn prepare<'a>(
    s: &'a System,
    p: &SurfShapeParams,
    warn: &mut Vec<String>,
) -> Result<(Eval<'a>, Option<SurfSphere>)> {
    let k = pick(s, p.surface.as_deref())?;
    let d = &s.surfaces[k];
    let semi = d.semi;
    if !(semi > 0.0) {
        return Err(Error::Invalid(format!(
            "{} has no clear semi-diameter",
            s.surf_label(k)
        )));
    }
    if !(3..=1025).contains(&p.sampling) || p.sampling.is_multiple_of(2) {
        return Err(Error::Invalid(format!(
            "sampling {} must be odd, from 3 to 1025",
            p.sampling
        )));
    }
    let phase = matches!(p.data, SurfQty::Phase | SurfQty::PhaseSlope);
    if phase && p.remove != SurfRemove::None {
        return Err(Error::Invalid(
            "remove is for the sag, curvature and slope (the phase uses remove_piston etc.)".into(),
        ));
    }
    let terms = p.remove_piston || p.remove_tilt_x || p.remove_tilt_y || p.remove_power;
    if !phase && terms {
        return Err(Error::Invalid(
            "remove_piston, remove_tilt_x, remove_tilt_y and remove_power are for the phase".into(),
        ));
    }
    if p.reverse && !(p.remove == SurfRemove::Bfs && p.bfs == BfsMethod::MinVolume) {
        return Err(Error::Invalid(
            "reverse is for the min-volume best-fit sphere".into(),
        ));
    }
    let mut ev = Eval {
        s,
        k,
        sphere: None,
        zern: [0.0; 4],
        semi,
    };
    if phase && d.bin2().is_none() && !d.user_shape().is_some_and(|u| u.has_phase()) {
        warn.push(format!("{} has no phase (the phase is 0)", s.surf_label(k)));
    }
    let sph = match p.remove {
        SurfRemove::None => None,
        SurfRemove::BaseRoc => Some(Bfs {
            c: d.shape().paraxial_curv(),
            d: 0.0,
        }),
        SurfRemove::Bfs => {
            // クリア半径の中の正規の格子の点（面積の等しい重み）で当てはめる（図の点の数に依らない）
            let n = BFS_GRID;
            let sh = d.shape();
            let (mut r, mut z) = (Vec::new(), Vec::new());
            for iy in 0..n {
                for ix in 0..n {
                    let x = -semi + 2.0 * semi * ix as f64 / (n - 1) as f64;
                    let y = -semi + 2.0 * semi * iy as f64 / (n - 1) as f64;
                    let rr = x.hypot(y);
                    if rr <= semi * (1.0 + 1e-12) {
                        r.push(rr.min(semi));
                        z.push(sh.sag(x, y).0);
                    }
                }
            }
            if z.iter().any(|v| !v.is_finite()) {
                return Err(Error::Invalid(format!(
                    "the sag of {} is not finite up to the clear semi-diameter",
                    s.surf_label(k)
                )));
            }
            let w = vec![1.0; r.len()];
            let below = d.mat.is_medium() && !d.mat.is_air();
            Some(lensbench_core::bfs::fit_points(
                &r,
                &z,
                &w,
                below != p.reverse,
                p.bfs,
                sh.paraxial_curv(),
            ))
        }
    };
    let sphere = sph.as_ref().map(|b| SurfSphere {
        radius: if b.c == 0.0 { 0.0 } else { 1.0 / b.c },
        offset: b.d,
    });
    ev.sphere = sph;
    if terms {
        ev.zern = zern_fit(&ev, p);
    }
    Ok((ev, sphere))
}

/// 位相に Zernike の Z1〜Z4 を最小二乗で当てはめ、引く項だけの係数を返す（クリア半径の中の 129 × 129 点）
fn zern_fit(ev: &Eval<'_>, p: &SurfShapeParams) -> [f64; 4] {
    let n = 129;
    let mut a = [[0.0f64; 4]; 4];
    let mut b = [0.0f64; 4];
    let s3 = 3f64.sqrt();
    for iy in 0..n {
        for ix in 0..n {
            let u = -1.0 + 2.0 * ix as f64 / (n - 1) as f64;
            let v = -1.0 + 2.0 * iy as f64 / (n - 1) as f64;
            if u * u + v * v > 1.0 {
                continue;
            }
            let f = ev.phase_raw(u * ev.semi, v * ev.semi).0;
            let z = [1.0, 2.0 * u, 2.0 * v, s3 * (2.0 * (u * u + v * v) - 1.0)];
            for i in 0..4 {
                b[i] += z[i] * f;
                for j in 0..4 {
                    a[i][j] += z[i] * z[j];
                }
            }
        }
    }
    let flat: Vec<f64> = a.iter().flatten().copied().collect();
    let c = lensbench_core::linalg::Lu::new(flat, 4).map_or(vec![0.0; 4], |lu| lu.solve(&b));
    let on = [
        p.remove_piston,
        p.remove_tilt_x,
        p.remove_tilt_y,
        p.remove_power,
    ];
    std::array::from_fn(|i| if on[i] { c[i] } else { 0.0 })
}

pub(super) struct SurfaceMap;

impl Analysis for SurfaceMap {
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        &[
            crate::compare::AxisKey {
                key: "x",
                rerun: crate::compare::Rerun::No,
            },
            crate::compare::AxisKey {
                key: "y",
                rerun: crate::compare::Rerun::No,
            },
        ]
    }
    type Params = SurfaceMapParams;
    type Output = SurfaceMapOut;
    figure_fns!(SurfaceMapOut, figs_map::surface_map);
    fn meta(&self) -> Meta {
        Meta {
            name: "surface-map",
            about: "Surface map: sag, curvature, slope, phase or phase slope of a surface on a grid across its clear aperture",
            help: "Sag, curvature, slope, phase or phase slope of one surface on an n × n grid across the clear diameter (OpticStudio's Surface Sag, Surface Curvature, Surface Slope, Surface Phase and Phase Slope). Points outside the clear semi-diameter are null. Curvature is the normal curvature of the surface in the direction (tangential: radial from the vertex; sagittal: perpendicular to it), modulus the length of the vector of the x and y curvatures; slope is dz/ds in the direction, modulus the length of the gradient. remove subtracts the sphere of the vertex curvature (base-roc) or a best-fit sphere (bfs) from the sag before the curvature and slope are taken. The phase is in periods (2π rad); remove_piston etc. subtract Zernike terms fitted over the clear aperture",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &SurfaceMapParams) -> Result<SurfaceMapOut> {
        let s = cx.system;
        let c = &p.common;
        let mut warnings = Vec::new();
        let (ev, sphere) = prepare(s, c, &mut warnings)?;
        let n = c.sampling;
        let semi = ev.semi;
        let ax: Vec<f64> = (0..n)
            .map(|i| -semi + 2.0 * semi * i as f64 / (n - 1) as f64)
            .collect();
        let mut values = vec![vec![f64::NAN; n]; n];
        let (mut lo, mut hi, mut ss, mut cnt) = (f64::INFINITY, f64::NEG_INFINITY, 0.0, 0usize);
        for (iy, row) in values.iter_mut().enumerate() {
            for (ix, v) in row.iter_mut().enumerate() {
                let (x, y) = (ax[ix], ax[iy]);
                if x.hypot(y) > semi * (1.0 + 1e-12) {
                    continue;
                }
                let w = ev.value(c.data, c.dir, x, y, 0.0);
                *v = w;
                if w.is_finite() {
                    lo = lo.min(w);
                    hi = hi.max(w);
                    ss += w * w;
                    cnt += 1;
                }
            }
        }
        let (pv, rms) = if cnt > 0 {
            (hi - lo, (ss / cnt as f64).sqrt())
        } else {
            (f64::NAN, f64::NAN)
        };
        Ok(SurfaceMapOut {
            surface: ev.k,
            comment: s.surfaces[ev.k].comment.clone(),
            data: c.data,
            dir: c.dir,
            unit: unit(c.data),
            width: 2.0 * semi,
            x: ax.clone(),
            y: ax,
            values,
            pv,
            rms,
            sphere,
            warnings,
        })
    }
}

pub(super) struct SurfaceSection;

impl Analysis for SurfaceSection {
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        &[
            crate::compare::AxisKey {
                key: "s",
                rerun: crate::compare::Rerun::No,
            },
            crate::compare::AxisKey {
                key: "x",
                rerun: crate::compare::Rerun::No,
            },
        ]
    }
    type Params = SurfaceSectionParams;
    type Output = SurfaceSectionOut;
    figure_fns!(SurfaceSectionOut, figs_map::surface_section);
    fn meta(&self) -> Meta {
        Meta {
            name: "surface-section",
            about: "Surface cross section: sag, curvature, slope, phase or phase slope of a surface along a line through the vertex",
            help: "The quantities of surface-map along a line through the vertex at angle (from the local x axis) across the clear diameter (OpticStudio's Surface Sag, Curvature, Slope, Phase and Phase Slope Cross Section)",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &SurfaceSectionParams) -> Result<SurfaceSectionOut> {
        let s = cx.system;
        let c = &p.common;
        if !p.angle.is_finite() {
            return Err(Error::Invalid("angle must be finite".into()));
        }
        let mut warnings = Vec::new();
        let (ev, sphere) = prepare(s, c, &mut warnings)?;
        let n = c.sampling;
        let semi = ev.semi;
        let (sa, ca) = p.angle.to_radians().sin_cos();
        let t: Vec<f64> = (0..n)
            .map(|i| -semi + 2.0 * semi * i as f64 / (n - 1) as f64)
            .collect();
        let x: Vec<f64> = t.iter().map(|v| v * ca).collect();
        let y: Vec<f64> = t.iter().map(|v| v * sa).collect();
        let at0 = p.angle.to_radians();
        let values = (0..n)
            .map(|i| ev.value(c.data, c.dir, x[i], y[i], at0))
            .collect();
        Ok(SurfaceSectionOut {
            surface: ev.k,
            comment: s.surfaces[ev.k].comment.clone(),
            data: c.data,
            dir: c.dir,
            unit: unit(c.data),
            angle: p.angle,
            s: t,
            x,
            y,
            values,
            sphere,
            warnings,
        })
    }
}

/// Sag Table の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct SagTableParams {
    /// Surface (number or comment)
    #[serde(deserialize_with = "super::coat::num_or_str")]
    pub surface: Option<String>,
    /// Step in y (0: a thirtieth of max_y)
    #[schemars(extend("x-unit" = "mm"))]
    pub step: f64,
    /// Largest y (0: the clear semi-diameter); the sphere is fitted up to it
    #[schemars(extend("x-unit" = "mm"))]
    pub max_y: f64,
    /// Best-fit sphere: min-volume, min-rms or min-rms-offset
    pub bfs: BfsMethod,
    /// The material is on the other side (min-volume puts the sphere on the side of the medium after the surface)
    pub reverse: bool,
}

impl Default for SagTableParams {
    fn default() -> Self {
        SagTableParams {
            surface: None,
            step: 0.0,
            max_y: 0.0,
            bfs: BfsMethod::MinVolume,
            reverse: false,
        }
    }
}

/// Sag Table の結果（y の向きの断面）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SagTableOut {
    pub surface: usize,
    pub comment: String,
    pub unit: String,
    pub semi_diameter: f64,
    pub bfs: BfsMethod,
    /// 球を置いた側: true は面の z の小さい側（面の後ろがガラス、+z が空気からガラスへ）
    pub air_to_glass: bool,
    /// 最適球の曲率半径（平面は 0）と頂点のずれ
    pub bfs_radius: f64,
    pub bfs_offset: f64,
    /// 削る深さの最大・RMS、傾きの差の最大・RMS、削る体積（面積の重み）
    pub max_depth: f64,
    pub rms_depth: f64,
    pub max_slope_dev: f64,
    pub rms_slope_dev: f64,
    pub volume: f64,
    /// 行: y、矢高、球の矢高（頂点を通る球。頂点のずれは含まない）、差（矢高 − 球）、削る深さ、傾き、球の傾き、傾きの差の絶対値
    pub y: Vec<f64>,
    pub sag: Vec<f64>,
    pub bfs_sag: Vec<f64>,
    pub deviation: Vec<f64>,
    pub remove: Vec<f64>,
    pub slope: Vec<f64>,
    pub bfs_slope: Vec<f64>,
    pub slope_delta: Vec<f64>,
    pub warnings: Vec<String>,
}

pub(super) struct SagTable;

impl Analysis for SagTable {
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        &[crate::compare::AxisKey {
            key: "y",
            rerun: crate::compare::Rerun::No,
        }]
    }
    type Params = SagTableParams;
    type Output = SagTableOut;
    figure_fns!(SagTableOut, figs_map::sag_table);
    fn meta(&self) -> Meta {
        Meta {
            name: "sag-table",
            about: "Sag table: sag, best-fit sphere, depth to remove and slopes of a surface along y",
            help: "Manufacturing data of one surface along y from the vertex to the clear semi-diameter (OpticStudio's Sag Table): sag, the best-fit sphere sag, their difference, the depth of material to remove from the sphere, the slopes of the surface and the sphere and their difference, and the summary (sphere radius and vertex offset, maximum and RMS depth and slope deviation, volume to remove). The sphere is fitted along y; with min-volume it lies on the air side (the side the material is removed from)",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &SagTableParams) -> Result<SagTableOut> {
        let s = cx.system;
        let k = pick(s, p.surface.as_deref())?;
        let d = &s.surfaces[k];
        let semi = d.semi;
        if !(semi > 0.0) {
            return Err(Error::Invalid(format!(
                "{} has no clear semi-diameter",
                s.surf_label(k)
            )));
        }
        if !(p.step >= 0.0 && p.max_y >= 0.0) {
            return Err(Error::Invalid(
                "step and max_y must be 0 or positive".into(),
            ));
        }
        let ymax = if p.max_y > 0.0 { p.max_y } else { semi };
        let step = if p.step > 0.0 { p.step } else { ymax / 30.0 };
        let sh = d.shape();
        // 当てはめは細かい点で、表は step の刻みで
        let fit_n = 4001;
        let rf: Vec<f64> = (0..fit_n)
            .map(|i| ymax * i as f64 / (fit_n - 1) as f64)
            .collect();
        let zf: Vec<f64> = rf.iter().map(|&y| sh.sag(0.0, y).0).collect();
        if zf.iter().any(|v| !v.is_finite()) {
            return Err(Error::Invalid(format!(
                "the sag of {} is not finite up to the clear semi-diameter",
                s.surf_label(k)
            )));
        }
        let below = d.mat.is_medium() && !d.mat.is_air();
        // 最小体積は面積の重み、RMS の 2 つは y に等しい重み（OpticStudio の Sag Table と同じ。断面の表なので）
        let b = match p.bfs {
            BfsMethod::MinVolume => {
                lensbench_core::bfs::fit(&rf, &zf, below != p.reverse, p.bfs, sh.paraxial_curv())
            }
            m => lensbench_core::bfs::fit_points(
                &rf,
                &zf,
                &vec![1.0; fit_n],
                below != p.reverse,
                m,
                sh.paraxial_curv(),
            ),
        };
        // 0, step, 2 step, … と、刻みで割り切れなければ最後に max_y
        let mut y: Vec<f64> = Vec::new();
        let mut i = 0usize;
        loop {
            let v = step * i as f64;
            if v > ymax * (1.0 + 1e-12) {
                break;
            }
            y.push(v.min(ymax));
            i += 1;
        }
        if y.last().is_some_and(|&v| v < ymax * (1.0 - 1e-12)) {
            y.push(ymax);
        }
        let prof: Vec<(f64, f64)> = y
            .iter()
            .map(|&v| {
                let (z, _, zy) = sh.sag(0.0, v);
                (z, zy)
            })
            .collect();
        let sag: Vec<f64> = prof.iter().map(|p| p.0).collect();
        let slope: Vec<f64> = prof.iter().map(|p| p.1).collect();
        let bfs_sag: Vec<f64> = y.iter().map(|&v| b.sag(v)).collect();
        let bfs_slope: Vec<f64> = y.iter().map(|&v| b.slope(v)).collect();
        let deviation: Vec<f64> = (0..y.len()).map(|i| sag[i] - bfs_sag[i]).collect();
        let remove: Vec<f64> = deviation.iter().map(|v| (v - b.d).abs()).collect();
        let slope_delta: Vec<f64> = (0..y.len())
            .map(|i| (slope[i] - bfs_slope[i]).abs())
            .collect();
        // 要約は当てはめの細かい点で（面積の重み）
        let depf: Vec<f64> = (0..fit_n)
            .map(|i| (zf[i] - b.sag(rf[i]) - b.d).abs())
            .collect();
        let slf: Vec<f64> = (0..fit_n)
            .map(|i| (sh.sag(0.0, rf[i]).2 - b.slope(rf[i])).abs())
            .collect();
        let rms = |v: &[f64]| -> f64 {
            let num: f64 = rf.iter().zip(v).map(|(y, x)| y * x * x).sum();
            let den: f64 = rf.iter().sum();
            (num / den).sqrt()
        };
        let h = ymax / (fit_n - 1) as f64;
        let volume = (0..fit_n)
            .map(|i| {
                let w = if i == 0 || i == fit_n - 1 { 0.5 } else { 1.0 };
                w * 2.0 * std::f64::consts::PI * rf[i] * depf[i]
            })
            .sum::<f64>()
            * h;
        Ok(SagTableOut {
            surface: k,
            comment: d.comment.clone(),
            unit: "mm".into(),
            semi_diameter: semi,
            bfs: p.bfs,
            air_to_glass: below != p.reverse,
            bfs_radius: if b.c == 0.0 { 0.0 } else { 1.0 / b.c },
            bfs_offset: b.d,
            max_depth: depf.iter().copied().fold(0.0, f64::max),
            rms_depth: rms(&depf),
            max_slope_dev: slf.iter().copied().fold(0.0, f64::max),
            rms_slope_dev: rms(&slf),
            volume,
            y,
            sag,
            bfs_sag,
            deviation,
            remove,
            slope,
            bfs_slope,
            slope_delta,
            warnings: Vec::new(),
        })
    }
}
