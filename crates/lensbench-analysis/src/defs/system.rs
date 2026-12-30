//! 系の表: 基点（cardinal）

use lensbench_core::report::{cardinal_section, differ, Cardinal};
use lensbench_core::system::Section;
use lensbench_core::{Error, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::wave;
use crate::registry::{Analysis, Cx, Meta};

// ------------------------------------------------------------------------------------ cardinal

/// 基点の設定
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CardinalParams {
    /// Wavelength number (from 1; the primary wavelength if omitted)
    pub wave: Option<usize>,
    /// First surface (number from 1, or name; 1 if omitted)
    pub first: Option<lensbench_core::SurfSel>,
    /// Last surface (number or name; the image surface if omitted). Image-space points are measured from its vertex
    pub last: Option<lensbench_core::SurfSel>,
}

/// 物体空間・像空間の 1 組
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
pub struct CardinalPair {
    /// 物体空間（最初の面の頂点から）
    #[serde(deserialize_with = "crate::nan::f")]
    pub object: f64,
    /// 像空間（最後の面の頂点から）
    #[serde(deserialize_with = "crate::nan::f")]
    pub image: f64,
}

/// 基点の結果（位置は面の局所 z [mm]、無焦点なら inf は null）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CardinalOut {
    pub unit: String,
    /// 波長の番号（1 始まり）
    pub wave: usize,
    /// 波長 [µm]
    pub wavelength: f64,
    pub first: usize,
    pub last: usize,
    /// 物体空間・像空間の屈折率（鏡が奇数枚なら像空間は負）
    pub index: CardinalPair,
    /// 空気換算の焦点距離（EFFL）
    #[serde(deserialize_with = "crate::nan::f")]
    pub efl: f64,
    /// 媒質の中の焦点距離（物体空間は負）
    pub focal_length: CardinalPair,
    pub focal: CardinalPair,
    pub principal: CardinalPair,
    pub anti_principal: CardinalPair,
    pub nodal: CardinalPair,
    pub anti_nodal: CardinalPair,
    /// 最初の面から前側焦点まで（フロントフォーカス）
    #[serde(deserialize_with = "crate::nan::f")]
    pub ffl: f64,
    /// 最後の屈折・反射の面から後側焦点まで（バックフォーカス）
    #[serde(deserialize_with = "crate::nan::f")]
    pub bfl: f64,
    /// 最後の面の頂点から、軸上の物点の近軸像まで（物体から追う。無限遠の物体なら後側焦点）
    #[serde(deserialize_with = "crate::nan::f")]
    pub paraxial_image: f64,
    /// XZ 面の値（円筒・トロイダル・バイコーニックなどで YZ 面と違うときだけ。上の値は YZ 面）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<CardinalX>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// XZ 面の基点（[`CardinalOut`] と同じ量）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CardinalX {
    /// 空気換算の焦点距離
    #[serde(deserialize_with = "crate::nan::f")]
    pub efl: f64,
    /// 媒質の中の焦点距離（物体空間は負）
    pub focal_length: CardinalPair,
    pub focal: CardinalPair,
    pub principal: CardinalPair,
    pub anti_principal: CardinalPair,
    pub nodal: CardinalPair,
    pub anti_nodal: CardinalPair,
    #[serde(deserialize_with = "crate::nan::f")]
    pub ffl: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub bfl: f64,
}

/// 断面で屈折力の違う面 j が z まわりに回っているときの注意（[`lensbench_core::System::turned_power`]）
pub(super) fn turned_warning(j: usize) -> String {
    format!("surface {j} is turned about the axis against the x and y sections of the beam, and its power differs between its x and y directions; the paraxial trace keeps the two sections apart, so the values are for the surface not turned")
}

pub(super) struct CardinalPoints;

impl Analysis for CardinalPoints {
    type Params = CardinalParams;
    type Output = CardinalOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "cardinal",
            about: "Cardinal points: focal, principal, anti-principal, nodal and anti-nodal planes, and focal lengths",
            help: "Cardinal points (OpticStudio's Cardinal Points) of the paraxial system from surface first to surface last (Y-Z plane): the focal lengths in the media (negative in object space) and in air (EFFL), and the focal, principal, anti-principal, nodal and anti-nodal planes. Object-space points are measured from the vertex of surface first and image-space points from the vertex of surface last, each along its local z in lens units (with an odd number of mirrors the image-space index and focal length are negative, as in OpticStudio). Infinite for an afocal system. paraxial_image is the paraxial image of the axial object point, traced from the object to surface last whatever first is (the rear focal point only when the object is at infinity). When a surface has different powers in its x and y directions (cylinder, toroid, biconic), the values are those of the Y-Z plane and x holds the same values for the X-Z plane",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &CardinalParams) -> Result<CardinalOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?.unwrap_or(s.primary);
        let at = |x: &Option<lensbench_core::SurfSel>, d: usize| {
            x.as_ref().map_or(Ok(d), |x| x.index(s))
        };
        cardinal_out(s, w, at(&p.first, 1)?, at(&p.last, s.image())?)
    }
}

/// 波長 w（0 始まり）の、面 first から last までの基点（last が像面なら像面の頂点から測る）
pub(super) fn cardinal_out(
    s: &lensbench_core::System,
    w: usize,
    first: usize,
    last: usize,
) -> Result<CardinalOut> {
    let img = s.image();
    if first < 1 || last > img || first > last {
        return Err(Error::Invalid(format!(
            "surfaces {first} to {last} (from 1 to the image surface {img}, first ≤ last)"
        )));
    }
    // 最後の面が像面なら、その手前の無視しない面までの系で、像面の頂点から測る（cardinal と同じ）
    let span = |sec: Section| -> Result<Cardinal> {
        Ok(if last == img {
            let lp = (first..img).rev().find(|&j| !s.surfaces[j].ignore);
            let Some(lp) = lp else {
                return Err(Error::Invalid(format!(
                    "no surface between {first} and the image surface"
                )));
            };
            let mut c = cardinal_section(s, sec, first, lp, w);
            let t = s.surfaces[lp].t;
            for v in [
                &mut c.focal_image,
                &mut c.principal_image,
                &mut c.anti_principal_image,
                &mut c.nodal_image,
                &mut c.anti_nodal_image,
            ] {
                *v -= t;
            }
            c
        } else {
            cardinal_section(s, sec, first, last, w)
        })
    };
    let (c, cx) = (span(Section::Y)?, span(Section::X)?);
    let pair = |object: f64, image: f64| CardinalPair { object, image };
    let paraxial_image = lensbench_core::report::image_of_object(s, w, last);
    Ok(CardinalOut {
        unit: "mm".into(),
        wave: w + 1,
        wavelength: s.wavelengths[w],
        first,
        last,
        index: pair(c.n_object, c.n_image),
        efl: c.efl,
        focal_length: pair(c.f_object, c.f_image),
        focal: pair(c.focal_object, c.focal_image),
        principal: pair(c.principal_object, c.principal_image),
        anti_principal: pair(c.anti_principal_object, c.anti_principal_image),
        nodal: pair(c.nodal_object, c.nodal_image),
        anti_nodal: pair(c.anti_nodal_object, c.anti_nodal_image),
        ffl: c.ffl,
        bfl: c.bfl,
        paraxial_image,
        x: (differ(1.0 / cx.efl, 1.0 / c.efl) || differ(cx.bfl, c.bfl) || differ(cx.ffl, c.ffl))
            .then(|| CardinalX {
                efl: cx.efl,
                focal_length: pair(cx.f_object, cx.f_image),
                focal: pair(cx.focal_object, cx.focal_image),
                principal: pair(cx.principal_object, cx.principal_image),
                anti_principal: pair(cx.anti_principal_object, cx.anti_principal_image),
                nodal: pair(cx.nodal_object, cx.nodal_image),
                anti_nodal: pair(cx.anti_nodal_object, cx.anti_nodal_image),
                ffl: cx.ffl,
                bfl: cx.bfl,
            }),
        warnings: s.turned_power().map(turned_warning).into_iter().collect(),
    })
}
