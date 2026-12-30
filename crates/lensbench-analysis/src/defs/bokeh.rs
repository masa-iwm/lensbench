//! ボケの円を並べた図（bokeh）: 焦点の外れた点の像を、手前・奥 × 像高に並べる。形の数値は [`crate::bokeh`]

use super::color::{brightness, chosen, focal, listed, mix, positive, shown, ColorWave};
use super::figs::{ceil_125, micro, wave_keys};
use super::{counts, SPOT_POINT};
use super::{fields, figure_fns, keep_vignetted, skip_vignetted, spot_unit};
use crate::bokeh::disc;
use crate::color::{sunflower, Light};
use crate::energy::Spots;
use crate::figure::{sig, Axis as PlotAxis, Figure, FigureCx, Panel, Row, Text, View};
use crate::registry::{Analysis, Cx, Meta};
use crate::sweep;
use lensbench_core::mem::{size, Load};
use lensbench_core::par;
use lensbench_core::{Error, FieldSel, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// ボケの図の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct BokehParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength numbers (from 1; all weighted wavelengths if omitted)
    pub waves: Option<Vec<usize>>,
    /// Object distances of the out-of-focus points [lens units], from surface 1 like the thickness of surface 0. The lens and the image surface stay where they are
    pub distance: Option<Vec<f64>>,
    /// Also show a point at infinity
    pub infinity: bool,
    /// Image shifts [lens units] instead of object distances (+ away from the lens, which looks like a point behind the subject). If neither distances nor shifts are given, four shifts are chosen from the F-number and the image height
    pub shift: Option<Vec<f64>>,
    /// Half width of the pictures [lens units], the same for all (from the largest blur if omitted)
    pub half: Option<f64>,
    /// Pixels from the center to the edge of a picture (a picture has 2 × cells + 1 pixels on a side)
    #[schemars(extend("x-min" = 4))]
    pub cells: usize,
    /// Number of rays in the pupil per wavelength
    #[schemars(extend("x-min" = 1000))]
    pub rays: usize,
    /// Gamma of the figure: the shown brightness is the value to the power 1/gamma (2.2 shows the amount of light as it is on a usual display; larger brightens the faint parts)
    pub gamma: f64,
}

impl Default for BokehParams {
    fn default() -> Self {
        BokehParams {
            field: None,
            waves: None,
            distance: None,
            infinity: false,
            shift: None,
            half: None,
            cells: 40,
            rays: 20_000,
            gamma: 2.2,
        }
    }
}

/// 焦点の外し方 1 つ（object か shift のどちらか。無限遠の点は infinity が true）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BokehPlace {
    /// 物体の距離（面 1 から）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub infinity: bool,
    /// 像面のずらし
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shift: Option<f64>,
}

impl BokehPlace {
    fn title(&self, unit: &str) -> Text {
        match (self.distance, self.shift) {
            (Some(d), _) => Text::of("object at {} {}", vec![sig(d, 4).into(), unit.into()]),
            (_, Some(z)) => Text::of("image shift {} {}", vec![sig(z, 3).into(), unit.into()]),
            _ => Text::new("object at infinity"),
        }
    }
}

/// ボケの円 1 つ
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BokehDisc {
    /// places の番号（0 始まり）
    pub place: usize,
    /// R・G・B の画像（行優先、行 0 が +y、列 0 が −x。中心は主波長の主光線。直線の明るさで、いちばん明るい値が 1）
    pub image: Vec<Vec<f64>>,
    /// 画像の 1 に当たる明るさ（画素に入る光の割合）
    #[serde(deserialize_with = "crate::nan::f")]
    pub peak: f64,
    /// 画像に入った光の割合
    #[serde(deserialize_with = "crate::nan::f")]
    pub inside: f64,
    /// 重心からの RMS 半径（全部の波長を合わせた光）
    #[serde(deserialize_with = "crate::nan::f")]
    pub rms: f64,
    /// 縁の明るさ / 中心の明るさ（波長ごとの比を光の取り分で平均。求められなければ null）
    #[serde(deserialize_with = "crate::nan::f")]
    pub edge: f64,
    /// いちばん狭い差し渡し / いちばん広い差し渡し（波長ごとの比を光の取り分で平均）
    #[serde(deserialize_with = "crate::nan::f")]
    pub roundness: f64,
}

/// ボケの図の 1 視野
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BokehRow {
    /// Field number (from 1)
    pub field: usize,
    pub discs: Vec<BokehDisc>,
}

/// ボケの図の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BokehOut {
    pub unit: String,
    /// 焦点の外し方（手前から奥の順）
    pub places: Vec<BokehPlace>,
    /// 画素の大きさと、画像の一辺の画素の数
    pub pixel: f64,
    pub size: usize,
    pub gamma: f64,
    pub waves: Vec<ColorWave>,
    pub rows: Vec<BokehRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub(super) struct Bokeh;

/// 自動のずらしの端での、ボケの円の直径の像の高さに対する割合
const AUTO_SIZE: f64 = 0.04;
/// 自動の像面のずらしの数
const AUTO_PLACES: usize = 4;

/// 自動の像面のずらし: ボケの円の直径が像の高さの 4 % とその半分になる 4 つ（像がごく小さい系でも、エアリーディスクの
/// 10 倍より小さくしない）。像の高さが無い（軸上だけの）系は、直径がエアリーディスクの 100 倍と 50 倍
fn auto_shifts(s: &System, list: &[usize]) -> Result<[f64; AUTO_PLACES]> {
    let mut found = None::<(f64, f64)>;
    for &f in list {
        let one = super::color::fno(s, f).and_then(|n| {
            let c = s.try_trace(FieldSel::Index(f), &[0.0], &[0.0], None, None, false)?;
            Ok((n, c.rays[0].xyz[0].hypot(c.rays[0].xyz[1])))
        });
        if let (_, Ok((n, h))) = keep_vignetted(f, one)? {
            let h = if h.is_finite() { h } else { 0.0 };
            found = Some(found.map_or((n, h), |a| (a.0.min(n), a.1.max(h))));
        }
    }
    let Some((n, h)) = found else {
        lensbench_core::invalid!(code = lensbench_core::error::code::ALL_VIGNETTED; "no ray of the field reaches the image");
    };
    let airy = 2.44 * s.wave(s.primary).mm() * n;
    let size = match h > 0.0 {
        true => (AUTO_SIZE * h).max(10.0 * airy),
        false => 100.0 * airy,
    };
    let z = ceil_125(n * size);
    Ok([-z, -z / 2.0, z / 2.0, z])
}

fn places(s: &System, p: &BokehParams, list: &[usize]) -> Result<Vec<BokehPlace>> {
    let none = BokehPlace {
        distance: None,
        infinity: false,
        shift: None,
    };
    let by_distance = p.infinity || p.distance.is_some();
    if by_distance && p.shift.is_some() {
        return Err(Error::Invalid(
            "bokeh: give object distances or image shifts, not both".into(),
        ));
    }
    if by_distance {
        let mut d = p.distance.clone().unwrap_or_default();
        for &x in &d {
            positive("distance", Some(x))?;
        }
        d.sort_by(f64::total_cmp);
        let mut out: Vec<_> = (d.into_iter())
            .map(|x| BokehPlace {
                distance: Some(x),
                ..none.clone()
            })
            .collect();
        if p.infinity {
            out.push(BokehPlace {
                infinity: true,
                ..none
            });
        }
        if out.is_empty() {
            return Err(Error::Invalid("bokeh: no object distance is given".into()));
        }
        return Ok(out);
    }
    let mut z = match &p.shift {
        Some(z) => z.clone(),
        None => auto_shifts(s, list)?.to_vec(),
    };
    if z.is_empty() {
        return Err(Error::Invalid("bokeh: no image shift is given".into()));
    }
    z.sort_by(f64::total_cmp);
    Ok((z.into_iter())
        .map(|z| BokehPlace {
            shift: Some(z),
            ..none.clone()
        })
        .collect())
}

/// 視野 f の点を place に置いた系と、その中の視野
fn put(s: &System, f: usize, place: &BokehPlace) -> Result<(System, FieldSel)> {
    match (place.distance, place.shift) {
        (Some(d), _) => Ok((s.with_object_at(f, d)?, FieldSel::Index(0))),
        (_, Some(z)) => Ok((sweep::defocus(s, z)?, FieldSel::Index(f))),
        _ => Ok((s.with_object_at(f, f64::INFINITY)?, FieldSel::Index(0))),
    }
}

impl Analysis for Bokeh {
    type Params = BokehParams;
    type Output = BokehOut;
    figure_fns!(BokehOut, bokeh);
    fn meta(&self) -> Meta {
        Meta {
            name: "bokeh",
            about: "Bokeh: the images of out-of-focus points, in front of and behind the subject, over the field",
            help: "Bokeh: the images of white points in front of and behind the subject. The focus stays as it is in the document, and the points are put at the given object distances on the chief ray of each field (or the image surface is shifted). The discs show the vignetting (a lemon shape toward the corner), a bright rim or a bright center (spherical aberration) and colored edges (axial color). The light is the density of rays; diffraction is not included. edge is the light per area near the rim divided by that at the center, and roundness is the narrowest width divided by the widest. The iris position is used as it is set",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &BokehParams) -> Vec<Load> {
        let (nf, nw) = counts(cx, p.field, None);
        let places = match (&p.distance, &p.shift) {
            (None, None) if !p.infinity => AUTO_PLACES,
            (d, z) => {
                let listed = |v: &Option<Vec<f64>>| v.as_ref().map_or(0, Vec::len);
                listed(d) + listed(z) + usize::from(p.infinity)
            }
        } as u64;
        vec![
            // 色 3 つの画像（1 色が計算の途中の表を含めて値 3 つほど）
            Load::new("cells", &[p.cells, p.cells], 9 * nf * places * size::CELL),
            // 光線は像の上の位置と重みだけ持つ
            Load::new("rays", &[p.rays], nf * nw * places * SPOT_POINT),
        ]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &BokehParams) -> Result<BokehOut> {
        let s = cx.system;
        focal(s, "bokeh")?;
        positive("half", p.half)?;
        positive("gamma", Some(p.gamma))?;
        let (colors, mut warnings) = chosen(s, &p.waves)?;
        let list = fields(s, p.field)?;
        let places = places(s, p, &list)?;
        let (px, py) = sunflower(p.rays);
        let jobs: Vec<(usize, usize)> = (list.iter())
            .flat_map(|&f| (0..places.len()).map(move |i| (f, i)))
            .collect();
        let done = par::map(&jobs, |&(f, i)| -> Result<Vec<Spots>> {
            par::check_cancel()?;
            let (t, at) = put(s, f, &places[i])?;
            (colors.iter())
                .map(|c| Spots::pupil(&t, at, c.wave, &px, &py))
                .collect()
        });
        let mut done = done.into_iter();
        let mut lit = Vec::new();
        for &f in &list {
            let got: Vec<_> = done.by_ref().take(places.len()).collect();
            let row = got.into_iter().collect::<Result<Vec<_>>>();
            lit.push(keep_vignetted(f, row.map(|v| (f, v)))?);
        }
        let lit = skip_vignetted(lit, &mut warnings)?;
        let half = p.half.unwrap_or_else(|| {
            let far = (lit.iter().flat_map(|x| x.1.iter().flatten()))
                .flat_map(|sp| {
                    (sp.pts.iter())
                        .map(|p| (p[0] - sp.chief.0).abs().max((p[1] - sp.chief.1).abs()))
                })
                .fold(0.0, f64::max);
            if far > 0.0 {
                1.05 * far
            } else {
                1.0
            }
        });
        let pixel = half / (p.cells as f64 + 0.5);
        let rows = par::map(&lit, |(f, by_place)| BokehRow {
            field: f + 1,
            discs: (by_place.iter().enumerate())
                .map(|(place, spots)| one(place, spots, &colors, pixel, p.cells))
                .collect(),
        });
        Ok(BokehOut {
            unit: spot_unit(s),
            places,
            pixel,
            size: 2 * p.cells + 1,
            gamma: p.gamma,
            waves: listed(s, &colors),
            rows,
            warnings,
        })
    }
}

/// 波長ごとの光線の点 spots のボケの円
fn one(
    place: usize,
    spots: &[Spots],
    colors: &[crate::color::WaveColor],
    pixel: f64,
    cells: usize,
) -> BokehDisc {
    let mut all = Vec::new();
    let (mut edge, mut roundness) = (0.0, 0.0);
    let mut light = Vec::new();
    for (c, sp) in colors.iter().zip(spots) {
        let d = disc(&sp.pts);
        edge += c.share * d.map_or(f64::NAN, |d| d.edge);
        roundness += c.share * d.map_or(f64::NAN, |d| d.roundness);
        all.extend(
            sp.pts
                .iter()
                .map(|p| [p[0], p[1], c.share * p[2] / sp.total]),
        );
        light.push(Light::rays(sp, pixel, cells));
    }
    let inside = (colors.iter().zip(&light))
        .map(|(c, l)| c.share * l.iter().sum::<f64>())
        .sum();
    let (image, peak) = mix(colors, &light);
    BokehDisc {
        place,
        image,
        peak,
        inside,
        rms: crate::bokeh::rms_radius(&all),
        edge,
        roundness,
    }
}

/// ボケの図: 横に焦点の外し方（手前から奥）、縦に視野。全部同じ縮尺で、明るさは 1 枚ごとにいちばん明るい所が白
fn bokeh(v: &BokehOut, fx: &FigureCx) -> Option<Figure> {
    let (k, unit) = micro(&v.unit);
    let half = 0.5 * v.size as f64 * v.pixel * k;
    let axis = |n: &str| {
        PlotAxis::new(Text::raw(format!("{n} [{unit}]")))
            .unit(unit.clone())
            .range(-half, half)
    };
    let mut panels = Vec::new();
    for r in &v.rows {
        for d in &r.discs {
            let ext = [-half, half, -half, half];
            let im = shown(v.size, v.size, &d.image, ext, v.gamma)?;
            let mut p = Panel::image(axis("x"), axis("y"), im);
            p.equal = true;
            let place = v.places.get(d.place)?;
            p.title = Some(Text::of(
                "{} · {}",
                vec![fx.field_name(r.field).into(), place.title(&v.unit).into()],
            ));
            p.readings = vec![
                Row::new(
                    Text::new("RMS radius"),
                    Text::raw(format!("{} {unit}", sig(d.rms * k, 3))),
                ),
                Row::new(Text::new("Edge / center"), Text::raw(sig(d.edge, 3))),
                Row::new(Text::new("Roundness"), Text::raw(sig(d.roundness, 3))),
            ];
            panels.push(p);
        }
    }
    let view = View {
        columns: v.places.len(),
        panels,
        key: wave_keys(fx, &v.waves.iter().map(|w| w.wave).collect::<Vec<_>>()),
        ..Default::default()
    };
    Some(
        Figure::new(Text::new("Bokeh"), fx, vec![view])
            .warnings(&v.warnings)
            .note(brightness(v.gamma)),
    )
}
