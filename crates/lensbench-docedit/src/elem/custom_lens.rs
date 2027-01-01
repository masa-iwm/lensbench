//! 自作の玉・平板の要素（[`ElemKind::Lens`]・[`ElemKind::Plate`]）: 玉のブロック（`type: lens`、`source.surfaces`）を
//! そのまま持つ（文書モデル 3 段目）。面の表（[`Block::lens_rows`]）と 2 面の単玉の欄（[`CustomLens`]）はブロックの
//! 面から読み、書くとブロックの面へ戻す（欄の無い面の項目は残す）
use crate::block_read::BlockRead;
use crate::elem::prelude::*;

use lensbench_project::{Block, LensSource};
use serde_json::{json, Value};

use super::{ElemKind, SurfKind, SurfRow};

/// 2 面の単玉・平板の欄（[`Block::custom`]。ブロックの面から読む）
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

/// 自作の玉・平板の欄（要素のブロック [`lensbench_project::Block`] に）
pub trait LensEdit {
    /// 面の表をブロックの面に書く（玉の中の面は欄の面か座標ブレーク。最後の面の後の厚さ・ガラスは書かない）
    fn set_lens_rows(&mut self, rows: &[SurfRow]);
    /// 2 面の単玉・平板の欄で書ける玉か（同じ半径の 2 面、コーニック・欄の無い項目なし、前の面にガラス）
    fn lens_simple(&self) -> bool;
    /// 2 面の単玉・平板の欄（面の表の最初の 2 面から）
    fn custom(&self) -> CustomLens;
    /// 2 面の単玉・平板の欄を書く（平板は半径を書かない。面のほかの項目は残す）
    fn set_custom(&mut self, c: &CustomLens);
}

impl LensEdit for Block {
    fn set_lens_rows(&mut self, rows: &[SurfRow]) {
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
                        .map(|o| (o.remove("medium"), o.remove("t")));
                }
                v
            })
            .collect();
        let Ok(ss) = serde_json::from_value::<Vec<lensbench_project::SurfSpec>>(Value::Array(v))
        else {
            return;
        };
        let src = LensSource::Surfaces { surfaces: ss };
        match self {
            Block::Lens { source, .. } => *source = src,
            b => {
                *b = Block::Lens {
                    id: String::new(),
                    source: src,
                    reversed: false,
                    edge: None,
                    at: None,
                    place: Default::default(),
                    faces: Default::default(),
                }
            }
        }
    }

    fn lens_simple(&self) -> bool {
        let r = self.lens_rows();
        r.len() == 2
            && r.iter()
                .all(|x| x.kind == SurfKind::Standard && x.conic == 0.0 && only_rim(x))
            && r[0].semi == r[1].semi
            && r[0].semi_auto == r[1].semi_auto
            && !r[0].glass.trim().is_empty()
    }

    fn custom(&self) -> CustomLens {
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

    fn set_custom(&mut self, c: &CustomLens) {
        let mut rows = self.lens_rows();
        rows.resize_with(2, SurfRow::default);
        let flat = self.kind() == ElemKind::Plate;
        rows[0].radius = if flat { 0.0 } else { c.r1 };
        rows[1].radius = if flat { 0.0 } else { c.r2 };
        rows[0].t = c.t;
        rows[0].glass = c.glass.clone();
        for r in &mut rows {
            (r.semi, r.semi_auto) = (c.semi, c.semi_auto);
        }
        self.set_lens_rows(&rows);
    }
}

/// 欄の無い項目が、半直径に合わせて動く開口（floating）だけか。半直径を書いた玉は .zmx を通るとこれが付く
fn only_rim(r: &SurfRow) -> bool {
    r.more
        .iter()
        .all(|(k, v)| k == "aperture" && *v == json!({ "type": "floating" }))
}

/// 新しい自作の玉・平板（平板は厚さ 3 mm の平行平板）
pub(super) fn new_lens(p: &mut Block, plate: bool) {
    let c = match plate {
        true => CustomLens {
            r1: 0.0,
            r2: 0.0,
            t: 3.0,
            ..CustomLens::default()
        },
        false => CustomLens::default(),
    };
    p.set_block(Block::Lens {
        id: String::new(),
        source: LensSource::Surfaces {
            surfaces: Vec::new(),
        },
        reversed: false,
        edge: None,
        at: None,
        place: Default::default(),
        faces: Default::default(),
    });
    p.set_custom(&c);
}

/// 玉のブロックの面が平板か（2 面とも平面で、同じ半径、前の面にガラス、ほかの項目は [`only_rim`] だけ）
pub(crate) fn is_plate(ss: &[lensbench_project::SurfSpec]) -> bool {
    // 面の JSON にするのは平らな 2 面だけ（毎画面の種類の判定で、玉ごとに JSON にしない）
    if ss.len() != 2 || ss.iter().any(|s| s.curv() != Ok(0.0)) || ss[0].medium.is_none() {
        return false;
    }
    let rows: Vec<SurfRow> = ss
        .iter()
        .map(|s| crate::doc_from::row(&serde_json::to_value(s).unwrap_or_default()))
        .collect();
    rows.len() == 2
        && rows.iter().all(|r| {
            r.kind == SurfKind::Standard && r.radius == 0.0 && r.conic == 0.0 && only_rim(r)
        })
        && rows[0].semi == rows[1].semi
        && rows[0].semi_auto == rows[1].semi_auto
        && !rows[0].glass.trim().is_empty()
}
