//! 自作の玉・平板の要素（[`ElemKind::Lens`]・[`ElemKind::Plate`]）: 玉のブロック（`type: lens`、`source.surfaces`）を
//! そのまま持つ（文書モデル 3 段目）。面の表（[`Pick::lens_rows`]）と 2 面の単玉の欄（[`CustomLens`]）はブロックの
//! 面から読み、書くとブロックの面へ戻す（欄の無い面の項目は残す）

use lensbench_project::{Block, LensSource};
use serde_json::{json, Value};

use super::{ElemKind, Pick, SurfKind, SurfRow};

/// 2 面の単玉・平板の欄（[`Pick::custom`]。ブロックの面から読む）
#[derive(Debug, Clone, PartialEq)]
pub struct CustomLens {
    /// 前・後の面の曲率半径 [mm]（0 は平面。平板は 0）
    pub r1: f64,
    pub r2: f64,
    /// 中心厚 [mm]
    pub t: f64,
    pub glass: String,
    /// 半直径 [mm]（両面で同じ）
    pub semi: f64,
    /// 半径を光線から求める
    pub semi_auto: bool,
}

impl Default for CustomLens {
    /// 新しい自作の玉の値
    fn default() -> Self {
        CustomLens {
            r1: 50.0,
            r2: -50.0,
            t: 4.0,
            glass: "N-BK7".into(),
            semi: 12.7,
            semi_auto: false,
        }
    }
}

/// 半径の JSON（自動なら "auto"）
pub fn semi_json(semi: f64, auto: bool) -> Value {
    if auto {
        json!("auto")
    } else {
        json!(semi)
    }
}

impl Pick {
    fn lens_surfaces(&self) -> Vec<Value> {
        match &self.block {
            Block::Lens {
                source: LensSource::Surfaces { surfaces },
                ..
            } => surfaces
                .iter()
                .map(|q| serde_json::to_value(q).unwrap_or_default())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// 自作の玉・平板の面の表（ブロックの面。最後の面の後は要素の後の空気）
    pub fn lens_rows(&self) -> Vec<SurfRow> {
        self.lens_surfaces()
            .iter()
            .map(crate::combo_from::row)
            .collect()
    }

    /// 面の表をブロックの面に書く（玉の中の面は欄の面か座標ブレーク。最後の面の後の厚さ・ガラスは書かない）
    pub fn set_lens_rows(&mut self, rows: &[SurfRow]) {
        let n = rows.len();
        let v: Vec<Value> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let kind = match r.kind {
                    SurfKind::Coordbrk => SurfKind::Coordbrk,
                    _ => SurfKind::Standard,
                };
                let mut v = SurfRow { kind, ..r.clone() }.json();
                if i + 1 == n {
                    v.as_object_mut()
                        .map(|o| (o.remove("glass"), o.remove("t")));
                }
                v
            })
            .collect();
        let Ok(ss) = serde_json::from_value::<Vec<lensbench_project::SurfSpec>>(Value::Array(v))
        else {
            return;
        };
        let src = LensSource::Surfaces { surfaces: ss };
        match &mut self.block {
            Block::Lens { source, .. } => *source = src,
            b => {
                *b = Block::Lens {
                    id: String::new(),
                    source: src,
                    reversed: false,
                    stop: false,
                    place: Default::default(),
                    faces: Default::default(),
                }
            }
        }
    }

    /// 2 面の単玉・平板の欄で書ける玉か（同じ半径の 2 面、コーニック・欄の無い項目なし、前の面にガラス）
    pub fn lens_simple(&self) -> bool {
        let r = self.lens_rows();
        r.len() == 2
            && r.iter()
                .all(|x| x.kind == SurfKind::Standard && x.conic == 0.0 && x.more.is_empty())
            && r[0].semi == r[1].semi
            && r[0].semi_auto == r[1].semi_auto
            && !r[0].glass.trim().is_empty()
    }

    /// 2 面の単玉・平板の欄（面の表の最初の 2 面から）
    pub fn custom(&self) -> CustomLens {
        let r = self.lens_rows();
        let at = |i: usize| r.get(i).cloned().unwrap_or_default();
        let (a, b) = (at(0), at(1));
        CustomLens {
            r1: a.radius,
            r2: b.radius,
            t: a.t,
            glass: a.glass,
            semi: a.semi,
            semi_auto: a.semi_auto,
        }
    }

    /// 2 面の単玉・平板の欄を書く（平板は半径を書かない。面のほかの項目は残す）
    pub fn set_custom(&mut self, c: &CustomLens) {
        let mut rows = self.lens_rows();
        rows.resize_with(2, SurfRow::default);
        let flat = self.kind == ElemKind::Plate;
        rows[0].radius = if flat { 0.0 } else { c.r1 };
        rows[1].radius = if flat { 0.0 } else { c.r2 };
        rows[0].t = c.t;
        rows[0].glass = c.glass.clone();
        for r in &mut rows {
            (r.semi, r.semi_auto) = (c.semi, c.semi_auto);
        }
        self.set_lens_rows(&rows);
    }

    /// 自作の玉・平板の半直径（最初の面）
    pub fn lens_semi(&self) -> f64 {
        self.lens_rows().first().map_or(0.0, |r| r.semi)
    }
}

/// 新しい自作の玉・平板（平板は厚さ 3 mm の平行平板）
pub(super) fn new_lens(p: &mut Pick) {
    let c = match p.kind {
        ElemKind::Plate => CustomLens {
            r1: 0.0,
            r2: 0.0,
            t: 3.0,
            ..CustomLens::default()
        },
        _ => CustomLens::default(),
    };
    p.block = Block::Lens {
        id: String::new(),
        source: LensSource::Surfaces {
            surfaces: Vec::new(),
        },
        reversed: false,
        stop: false,
        place: Default::default(),
        faces: Default::default(),
    };
    p.set_custom(&c);
}

/// 玉のブロックの面が平板か（2 面とも平面で、同じ半径、前の面にガラス、ほかの項目なし）
pub(crate) fn is_plate(ss: &[Value]) -> bool {
    let rows: Vec<SurfRow> = ss.iter().map(crate::combo_from::row).collect();
    rows.len() == 2
        && rows.iter().all(|r| {
            r.kind == SurfKind::Standard && r.radius == 0.0 && r.conic == 0.0 && r.more.is_empty()
        })
        && rows[0].semi == rows[1].semi
        && rows[0].semi_auto == rows[1].semi_auto
        && !rows[0].glass.trim().is_empty()
}
