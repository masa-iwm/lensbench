//! 処方のまとめ: prescription（OpticStudio の Prescription Data）と surface-data（Surface Data）

use lensbench_core::freeform::sag_xy;
use lensbench_core::material::Material;
use lensbench_core::report::system_data;
use lensbench_core::seidel::{seidel_info, signed_indices};
use lensbench_core::system::FieldSel;
use lensbench_core::{Error, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::system::{cardinal_out, CardinalOut};
use crate::registry::{Analysis, Cx, Meta};

// ------------------------------------------------------------------------------ 共通の計算

/// 面 j の次の、無視しない面
fn next_surface(s: &System, j: usize) -> Option<usize> {
    (j + 1..=s.image()).find(|&k| !s.surfaces[k].ignore)
}

/// 面 j の前の、無視しない・座標ブレークでない面（物体面は数えない）
fn prev_surface(s: &System, j: usize) -> Option<usize> {
    (1..j)
        .rev()
        .find(|&k| !s.surfaces[k].ignore && !s.surfaces[k].is_coord_break())
}

/// 面 j の矢高（局所の (x, y)）。座標ブレークは 0
fn sag(s: &System, j: usize, x: f64, y: f64) -> f64 {
    let d = &s.surfaces[j];
    if d.is_coord_break() {
        return 0.0;
    }
    sag_xy(d, x, y).0
}

/// 面 j から次の面までの縁の厚さ（x・y の向き）: 厚さ + 次の面のクリア半径での矢高 − この面のクリア半径での矢高
/// （OpticStudio の Edge Thickness と同じ。それぞれの面の局所の座標で、間の傾き・偏心は見ない）
fn edge(s: &System, j: usize) -> [f64; 2] {
    let Some(k) = next_surface(s, j) else {
        return [0.0, 0.0];
    };
    let d = &s.surfaces[j];
    if j == 0 || !d.t.is_finite() {
        return [f64::NAN, f64::NAN];
    }
    let (rj, rk) = (d.semi, s.surfaces[k].semi);
    [
        d.t + sag(s, k, rk, 0.0) - sag(s, j, rj, 0.0),
        d.t + sag(s, k, 0.0, rk) - sag(s, j, 0.0, rj),
    ]
}

/// 要素（面 j から k までのガラス）の体積 [cm³]: 小さい方の面の縁を大きい方のクリア半径まで平らに延ばす（OpticStudio と同じ）。
/// y の向きの断面を回したもの（回転対称な面で正確、Simpson 則）
fn volume(s: &System, j: usize, k: usize) -> f64 {
    let t = s.surfaces[j].t;
    let (rj, rk) = (s.surfaces[j].semi, s.surfaces[k].semi);
    let r = rj.max(rk);
    let h = |x: f64| t + sag(s, k, 0.0, x.min(rk)) - sag(s, j, 0.0, x.min(rj));
    let f = |x: f64| 2.0 * std::f64::consts::PI * x * h(x);
    // 半径の小さい方で折れるので 2 つに分ける
    let simpson = |a: f64, b: f64| {
        let n = 400;
        let dx = (b - a) / n as f64;
        let mut acc = f(a) + f(b);
        for i in 1..n {
            acc += f(a + i as f64 * dx) * if i % 2 == 1 { 4.0 } else { 2.0 };
        }
        acc * dx / 3.0
    };
    let m = rj.min(rk);
    (simpson(0.0, m) + simpson(m, r)) / 1000.0
}

/// 回転行列 r = Rx(a)·Ry(b)·Rz(c) の角 [deg]（OpticStudio の大域の頂点の Tilt X・Y・Z）
fn tilts(r: &[[f64; 3]; 3]) -> [f64; 3] {
    let b = r[0][2].clamp(-1.0, 1.0).asin();
    let (a, c) = if b.cos().abs() > 1e-12 {
        ((-r[1][2]).atan2(r[2][2]), (-r[0][1]).atan2(r[0][0]))
    } else {
        (r[2][1].atan2(r[1][1]), 0.0)
    };
    [a.to_degrees(), b.to_degrees(), c.to_degrees()]
}

/// 視野の種類の名前（系ファイルの field.type と同じ）
fn field_type_name(s: &System) -> &'static str {
    use lensbench_core::system::FieldType::*;
    match s.field_type {
        Angle => "angle",
        ObjH => "object_height",
        ParH => "paraxial_image_height",
        RealH => "real_image_height",
        Solve(_) => "solve",
    }
}

// ---------------------------------------------------------------------------- prescription

/// 処方のまとめの設定（無し）
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct PrescriptionParams {}

/// 系の一般のデータ（主波長）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PrescGeneral {
    /// 面の数（像面の番号）
    pub surfaces: usize,
    pub stop: usize,
    /// 空気換算の焦点距離（EFFL）
    #[serde(deserialize_with = "crate::nan::f")]
    pub effl: f64,
    /// 像空間の媒質の中の焦点距離
    #[serde(deserialize_with = "crate::nan::f")]
    pub effl_image: f64,
    /// バックフォーカス（最後の屈折・反射の面から近軸の像点まで）
    #[serde(deserialize_with = "crate::nan::f")]
    pub bfl: f64,
    pub total_track: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub image_fno: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub paraxial_wfno: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub wfno: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub image_na: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub object_na: f64,
    pub stop_radius: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub paraxial_image_height: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub paraxial_mag: f64,
    pub epd: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub enpp: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub expd: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub expp: f64,
    /// 視野の種類（angle・object_height・paraxial_image_height・real_image_height・solve）
    pub field_type: String,
    /// 最大の視野の大きさ（視野の (x, y) の長さの最大）
    pub max_field: f64,
    /// 主波長 [µm]
    pub primary_wavelength: f64,
    /// 角倍率（近軸主光線の像空間の傾き / 物体空間の傾き）。物体空間の傾きが 0 のときは NaN（JSON では null）と注意
    #[serde(deserialize_with = "crate::nan::f")]
    pub angular_mag: f64,
    /// 温度 [°C]・気圧 [atm]
    pub temperature: f64,
    pub pressure: f64,
}

/// 視野 1 つ
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PrescField {
    pub x: f64,
    pub y: f64,
    pub weight: f64,
    pub vdx: f64,
    pub vdy: f64,
    pub vcx: f64,
    pub vcy: f64,
    pub van: f64,
}

/// 波長 1 つ
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PrescWave {
    /// [µm]
    pub wavelength: f64,
    pub weight: f64,
}

/// 面の大域の頂点と向き（大域座標は面 reference_surface の局所座標）と曲率中心
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PrescGlobal {
    pub surf: usize,
    /// 頂点の大域座標
    pub vertex: [f64; 3],
    /// R = Rx·Ry·Rz の角 [deg]
    pub tilt: [f64; 3],
    /// 回転行列を行の順に（R11 R12 R13 R21 … R33。列が面の局所の x・y・z 軸の大域の向き、大域 = R·局所 + 頂点）
    pub rotation: [f64; 9],
    /// 曲率中心の大域座標（平面・座標ブレークは null）
    pub center: Option<[f64; 3]>,
}

/// 面 1 つの行
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PrescSurface {
    pub surf: usize,
    /// 面の種類（.zmx の名前）
    #[serde(rename = "type")]
    pub kind: String,
    pub ignore: bool,
    pub stop: bool,
    /// 曲率半径（平面は無限大 → null）
    #[serde(deserialize_with = "crate::nan::f")]
    pub radius: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub thickness: f64,
    /// 面の後ろの媒質（空気は空、鏡は MIRROR）
    pub glass: String,
    pub clear_diameter: f64,
    pub chip_zone: f64,
    /// 玉の直径（OpticStudio の Mech Diam）
    pub mech_diameter: f64,
    pub conic: f64,
    pub comment: String,
    /// 次の面までの縁の厚さ（x・y の向き。像面は 0）
    #[serde(deserialize_with = "crate::nan::a2")]
    pub edge: [f64; 2],
    /// 面の後ろの媒質の屈折率（波長ごと、空気に対して。鏡・座標ブレークは前の媒質）
    #[serde(deserialize_with = "crate::nan::v")]
    pub index: Vec<f64>,
    /// 媒質の熱膨張係数 [10⁻⁶/°C]（カタログに値の無いガラスは null）
    #[serde(deserialize_with = "crate::nan::f")]
    pub tce: f64,
}

/// 要素（ガラス 1 つ）の体積と質量
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PrescElement {
    pub first: usize,
    pub last: usize,
    pub glass: String,
    /// [cm³]
    pub volume: f64,
    /// [g/cm³]（カタログに値の無いガラスは null）
    #[serde(deserialize_with = "crate::nan::f")]
    pub density: f64,
    /// [g]
    #[serde(deserialize_with = "crate::nan::f")]
    pub mass: f64,
}

/// 視野・波長ごとの作動 F 値（タンジェンシャル・サジタル）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PrescFno {
    /// 視野・波長の番号（1 始まり）
    pub field: usize,
    pub wave: usize,
    #[serde(deserialize_with = "crate::nan::f")]
    pub tan: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub sag: f64,
}

/// 処方のまとめの結果（長さはレンズ単位 mm）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PrescriptionOut {
    pub unit: String,
    pub general: PrescGeneral,
    pub fields: Vec<PrescField>,
    pub wavelengths: Vec<PrescWave>,
    /// 主波長の番号（1 始まり）
    pub primary: usize,
    pub surfaces: Vec<PrescSurface>,
    /// 大域座標の基準の面
    pub reference_surface: usize,
    /// 面ごとの大域の頂点・向き・曲率中心（無視する面・無限遠の物体面は無し）
    pub global: Vec<PrescGlobal>,
    pub elements: Vec<PrescElement>,
    #[serde(deserialize_with = "crate::nan::f")]
    pub total_mass: f64,
    pub fno: Vec<PrescFno>,
    /// 波長ごとの基点（面 1 から像面まで）
    pub cardinal: Vec<CardinalOut>,
    pub warnings: Vec<String>,
}

pub(super) struct Prescription;

/// 媒質の熱膨張係数・比重（ガラスはカタログの値、空気・鏡・媒質なしは 0、モデルガラスと値の無いガラスは NaN）
fn props(s: &System, m: &Material) -> (f64, f64) {
    match m {
        Material::Glass(name) => match s.glasses.get(name).and_then(|g| g.props) {
            Some(p) => (p.tce, p.density),
            None => (f64::NAN, f64::NAN),
        },
        Material::Model { .. } | Material::Index(_) => (f64::NAN, f64::NAN),
        _ => (0.0, 0.0),
    }
}

/// 視野 f・波長 w の作動 F 値（タンジェンシャル・サジタル）: 主光線と瞳の縁の光線（±Py・±Px）の像空間の向きの角 θ±
/// から 1 / (n′ (sin θ₊ + sin θ₋))（OpticStudio 2026 R1.01 の F/# Data と 4 桁で一致。けられ係数を入れ、面の開口は見ない）
fn fno_at(s: &System, f: usize, w: usize) -> [f64; 2] {
    let Ok(r) = s.try_trace(
        FieldSel::Index(f),
        &[0.0, 0.0, 0.0, 1.0, -1.0],
        &[0.0, 1.0, -1.0, 0.0, 0.0],
        Some(w),
        None,
        false,
    ) else {
        return [f64::NAN, f64::NAN];
    };
    let k0 = r.rays[0].lmn;
    let n = s.image_index(w).abs();
    let sin = |i: usize| {
        let k = r.rays[i].lmn;
        let c = (k0[0] * k[0] + k0[1] * k[1] + k0[2] * k[2]).clamp(-1.0, 1.0);
        (1.0 - c * c).sqrt()
    };
    [1.0 / (n * (sin(1) + sin(2))), 1.0 / (n * (sin(3) + sin(4)))]
}

/// 近軸の像点から測ったバックフォーカス: 像面の手前の、パワーか屈折率の変わる最後の面から像空間の焦点まで（間の面の厚さを
/// 足す。OpticStudio の Back Focal Length と同じく、ダミーの面は飛ばす）
fn back_focus(s: &System, focal_from_image: f64) -> f64 {
    let img = s.image();
    let w = s.primary;
    let last = (1..img).rev().find(|&j| {
        let d = &s.surfaces[j];
        !d.ignore
            && !d.is_coord_break()
            && (d.is_mirror()
                || d.shape().paraxial_curv() != 0.0
                || s.index_before(j, w) != s.n(j)[w])
    });
    let Some(k) = last else {
        return f64::NAN;
    };
    let t: f64 = (k..img)
        .filter(|&j| !s.surfaces[j].ignore)
        .map(|j| s.surfaces[j].t)
        .sum();
    focal_from_image + t
}

impl Analysis for Prescription {
    type Params = PrescriptionParams;
    type Output = PrescriptionOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "prescription",
            about: "Prescription data: system data, surfaces, edge thicknesses, indices, global coordinates, element volumes, F-numbers and cardinal points",
            help: "Prescription data (OpticStudio's Prescription Data): the general data of the system (focal lengths, F-numbers, NA, pupils, total track and the like at the primary wavelength), the fields and wavelengths, the surface table (type, radius, thickness, glass, clear and mechanical diameters, conic), the edge thickness to the next surface (thickness + sag of the next surface at its clear semi-diameter − sag of this surface at its clear semi-diameter, along x and y), the index of each medium at each wavelength and its thermal expansion, the global vertex, rotation matrix and tilts and the center of curvature of each surface (relative to the global reference surface), the volume, density and mass of each glass element (the edge of the smaller face is squared up to the larger clear semi-diameter), the working F-number of each field and wavelength (tangential and sagittal) and the cardinal points of each wavelength. Densities and thermal expansions come from the glass catalogs (none for the built-in catalog or model glasses)",
        }
    }
    fn run(&self, cx: &Cx<'_>, _p: &PrescriptionParams) -> Result<PrescriptionOut> {
        let s = cx.system;
        let img = s.image();
        let nw = s.wavelengths.len();
        let mut warnings = Vec::new();
        let sd = system_data(s);
        let car: Vec<CardinalOut> = (0..nw)
            .map(|w| cardinal_out(s, w, 1, img))
            .collect::<Result<_>>()?;
        let cp = &car[s.primary];
        let info = seidel_info(s, s.primary);
        let p = s.paraxial();
        // 物体空間の主光線の傾きが 0（物体側テレセントリックなど）では角倍率が決まらない。∞・NaN を黙って出さず注意する
        let angular_mag = if info.chief_slope[0] != 0.0 {
            info.chief_slope[1] / info.chief_slope[0]
        } else {
            warnings.push("no angular magnification: the paraxial chief ray is parallel to the axis in object space".into());
            f64::NAN
        };
        let general = PrescGeneral {
            surfaces: img,
            stop: s.stop(),
            effl: sd.effl,
            effl_image: cp.focal_length.image,
            bfl: back_focus(s, cp.focal.image),
            total_track: sd.totr,
            image_fno: sd.isfn,
            paraxial_wfno: sd.pwfn,
            wfno: sd.wfno,
            image_na: sd.isna,
            object_na: sd.obsn,
            stop_radius: p.stop_radius,
            paraxial_image_height: sd.pimh,
            paraxial_mag: sd.pmag,
            epd: sd.epdi,
            enpp: sd.enpp,
            expd: sd.expd,
            expp: sd.expp,
            field_type: field_type_name(s).into(),
            max_field: s.fields.iter().map(|f| f.x.hypot(f.y)).fold(0.0, f64::max),
            primary_wavelength: s.wavelengths[s.primary],
            angular_mag,
            temperature: s.temperature,
            pressure: s.pressure,
        };
        let frames = s.frames();
        let mut surfaces = Vec::with_capacity(img + 1);
        let mut global = Vec::with_capacity(img + 1);
        let mut glass_warned = std::collections::BTreeSet::new();
        for (j, d) in s.surfaces.iter().enumerate() {
            let (tce, _) = props(s, &d.mat);
            if tce.is_nan() {
                glass_warned.insert(d.mat.name());
            }
            let c = d.shape().paraxial_curv();
            if let Some(f) = frames.surf[j].as_ref() {
                global.push(PrescGlobal {
                    surf: j,
                    vertex: f.o,
                    tilt: tilts(&f.r),
                    rotation: [
                        f.r[0][0], f.r[0][1], f.r[0][2], f.r[1][0], f.r[1][1], f.r[1][2],
                        f.r[2][0], f.r[2][1], f.r[2][2],
                    ],
                    center: (c != 0.0 && !d.is_coord_break()).then(|| {
                        [
                            f.o[0] + f.r[0][2] / c,
                            f.o[1] + f.r[1][2] / c,
                            f.o[2] + f.r[2][2] / c,
                        ]
                    }),
                });
            }
            let typ = lensbench_core::edit::surf_type_name(d.typ()).to_string();
            surfaces.push(PrescSurface {
                surf: j,
                kind: typ,
                ignore: d.ignore,
                stop: j == s.stop(),
                radius: if c == 0.0 { f64::INFINITY } else { 1.0 / c },
                thickness: if j == img { f64::NAN } else { d.t },
                glass: d.mat.name(),
                clear_diameter: 2.0 * d.semi,
                chip_zone: d.chip_zone,
                mech_diameter: if j == 0 || j == img {
                    2.0 * d.semi
                } else {
                    2.0 * s.lens_radius(j)
                },
                conic: d.k,
                comment: d.comment.clone(),
                edge: if j == 0 { [f64::NAN; 2] } else { edge(s, j) },
                index: s.n(j).iter().map(|n| n.abs()).collect(),
                tce,
            });
        }
        let mut elements = Vec::new();
        for j in 1..img {
            let d = &s.surfaces[j];
            if d.ignore || d.mat.is_air() || !d.mat.is_medium() {
                continue;
            }
            let Some(k) = next_surface(s, j) else {
                continue;
            };
            let (_, density) = props(s, &d.mat);
            let v = volume(s, j, k);
            elements.push(PrescElement {
                first: j,
                last: k,
                glass: d.mat.name(),
                volume: v,
                density,
                mass: v * density,
            });
        }
        if !glass_warned.is_empty() {
            let names: Vec<String> = glass_warned.into_iter().collect();
            warnings.push(format!(
                "no thermal expansion or density for {} (pass the maker glass catalogs)",
                names.join(", ")
            ));
        }
        let total_mass = elements.iter().map(|e| e.mass).sum();
        let mut fno = Vec::new();
        for f in 0..s.fields.len() {
            for w in 0..nw {
                let [tan, sag] = fno_at(s, f, w);
                fno.push(PrescFno {
                    field: f + 1,
                    wave: w + 1,
                    tan,
                    sag,
                });
            }
        }
        Ok(PrescriptionOut {
            unit: "mm".into(),
            general,
            fields: s
                .fields
                .iter()
                .map(|f| PrescField {
                    x: f.x,
                    y: f.y,
                    weight: f.w,
                    vdx: f.vdx,
                    vdy: f.vdy,
                    vcx: f.vcx,
                    vcy: f.vcy,
                    van: f.van,
                })
                .collect(),
            wavelengths: s
                .wavelengths
                .iter()
                .zip(&s.weights)
                .map(|(&wavelength, &weight)| PrescWave { wavelength, weight })
                .collect(),
            primary: s.primary + 1,
            surfaces,
            reference_surface: s.glrs,
            global,
            elements,
            total_mass,
            fno,
            cardinal: car,
            warnings,
        })
    }
}

// ---------------------------------------------------------------------------- surface-data

/// 面のデータの設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct SurfaceDataParams {
    /// Surface number (from 1 to the image surface)
    pub surf: usize,
}

impl Default for SurfaceDataParams {
    fn default() -> Self {
        SurfaceDataParams { surf: 1 }
    }
}

/// 面 1 つのパワー
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SurfPower {
    pub surf: usize,
    pub power: f64,
}

/// 要素（2 面）のパワー・焦点距離・F 値
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ElemPower {
    pub first: usize,
    pub last: usize,
    pub power: f64,
    /// 1 / パワー
    #[serde(deserialize_with = "crate::nan::f")]
    pub efl: f64,
    /// 焦点距離 / 玉の直径
    #[serde(deserialize_with = "crate::nan::f")]
    pub fno: f64,
}

/// パワーの組（面ごとと、あれば要素）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Powers {
    pub surfaces: Vec<SurfPower>,
    pub element: Option<ElemPower>,
}

/// 面のデータの結果（主波長、長さはレンズ単位 mm、パワーは 1/mm）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SurfaceDataOut {
    pub unit: String,
    pub surf: usize,
    #[serde(deserialize_with = "crate::nan::f")]
    pub thickness: f64,
    /// クリア径
    pub diameter: f64,
    /// 次の面までの縁の厚さ（x・y）
    #[serde(deserialize_with = "crate::nan::a2")]
    pub edge: [f64; 2],
    pub glass: String,
    /// 波長 [µm] と面の後ろの媒質の屈折率
    pub wavelengths: Vec<f64>,
    pub index: Vec<f64>,
    /// 置かれたままのパワー（前後の媒質の屈折率で。鏡の後ろの屈折率は負）
    pub situated: Powers,
    /// 要素を空気中に置いたパワー（要素の無い面は無し）
    pub in_air: Option<Powers>,
    /// 要素の形状係数 (R2 + R1)/(R2 − R1)
    pub shape_factor: Option<f64>,
}

pub(super) struct SurfaceData;

impl Analysis for SurfaceData {
    type Params = SurfaceDataParams;
    type Output = SurfaceDataOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "surface-data",
            about: "Surface data: thickness, diameter, edge thickness, index, and surface and element powers of one surface",
            help: "Surface data (OpticStudio's Surface Data) of surface surf at the primary wavelength: thickness, clear diameter, edge thickness to the next surface (x and y), the index of the medium after it at each wavelength, the power of the surface (n′ − n)·c as situated (the index after a mirror is negative), and when the surface is a face of a glass element (the glass after it, or the glass before it) the powers of both faces and of the element, its focal length and F-number (focal length / mechanical diameter), the same with the element in air, and the shape factor (R2 + R1)/(R2 − R1)",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &SurfaceDataParams) -> Result<SurfaceDataOut> {
        let s = cx.system;
        let img = s.image();
        let j = p.surf;
        if j < 1 || j > img {
            return Err(Error::Invalid(format!(
                "surface {j} (from 1 to the image surface {img})"
            )));
        }
        let w = s.primary;
        let d = &s.surfaces[j];
        let nn = signed_indices(s, w);
        let curv = |i: usize| s.surfaces[i].shape().paraxial_curv();
        let power = |i: usize| (nn[i][1] - nn[i][0]) * curv(i);
        let glass_after = |i: usize| {
            let m = &s.surfaces[i].mat;
            !s.surfaces[i].ignore && !m.is_air() && m.is_medium()
        };
        // 要素: 後ろがガラスなら (j, 次)、前がガラスなら (前, j)
        let pair = if j < img && glass_after(j) {
            next_surface(s, j).filter(|&k| k < img).map(|k| (j, k))
        } else {
            prev_surface(s, j)
                .filter(|&i| glass_after(i))
                .map(|i| (i, j))
        };
        let elem = |a: usize, b: usize, n1: f64, n: f64, n2: f64| {
            let (p1, p2) = ((n - n1) * curv(a), (n2 - n) * curv(b));
            let t = s.surfaces[a].t;
            let ph = p1 + p2 - t / n * p1 * p2;
            let efl = 1.0 / ph;
            let dia = 2.0 * s.lens_radius(a);
            Powers {
                surfaces: vec![
                    SurfPower { surf: a, power: p1 },
                    SurfPower { surf: b, power: p2 },
                ],
                element: Some(ElemPower {
                    first: a,
                    last: b,
                    power: ph,
                    efl,
                    fno: efl / dia,
                }),
            }
        };
        let (situated, in_air, shape_factor) = match pair {
            Some((a, b)) => {
                let n = nn[a][1];
                let sg = n.signum();
                let sit = elem(a, b, nn[a][0], n, nn[b][1]);
                let air = elem(a, b, sg, n, sg);
                let (c1, c2) = (curv(a), curv(b));
                let sf = (c1 - c2 != 0.0).then(|| (c1 + c2) / (c1 - c2));
                (sit, Some(air), sf)
            }
            None => (
                Powers {
                    surfaces: vec![SurfPower {
                        surf: j,
                        power: power(j),
                    }],
                    element: None,
                },
                None,
                None,
            ),
        };
        Ok(SurfaceDataOut {
            unit: "mm".into(),
            surf: j,
            thickness: if j == img { f64::NAN } else { d.t },
            diameter: 2.0 * d.semi,
            edge: edge(s, j),
            glass: d.mat.name(),
            wavelengths: s.wavelengths.clone(),
            index: s.n(j).iter().map(|n| n.abs()).collect(),
            situated,
            in_air,
            shape_factor,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilts_of_rotations() {
        // Rx(10°)·Ry(20°)·Rz(30°)
        let (a, b, c) = (10f64.to_radians(), 20f64.to_radians(), 30f64.to_radians());
        let rx = [
            [1.0, 0.0, 0.0],
            [0.0, a.cos(), -a.sin()],
            [0.0, a.sin(), a.cos()],
        ];
        let ry = [
            [b.cos(), 0.0, b.sin()],
            [0.0, 1.0, 0.0],
            [-b.sin(), 0.0, b.cos()],
        ];
        let rz = [
            [c.cos(), -c.sin(), 0.0],
            [c.sin(), c.cos(), 0.0],
            [0.0, 0.0, 1.0],
        ];
        let mm = |p: [[f64; 3]; 3], q: [[f64; 3]; 3]| {
            let mut r = [[0.0; 3]; 3];
            for i in 0..3 {
                for j in 0..3 {
                    r[i][j] = (0..3).map(|k| p[i][k] * q[k][j]).sum();
                }
            }
            r
        };
        let t = tilts(&mm(mm(rx, ry), rz));
        for (got, want) in t.iter().zip([10.0, 20.0, 30.0]) {
            assert!((got - want).abs() < 1e-9, "{t:?}");
        }
    }
}
