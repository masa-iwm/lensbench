//! 組合せ: 要素（カタログの玉・自作の玉・平板・鏡・絞り・ビームスプリッター・.zmx の玉）の並びと系の条件。
//!
//! 組合せは GUI の文書で、変えるたびにプロジェクトファイル（ブロック）にして読み直す。
//! 要素のブロックの id（= 玉・群の名前）で、レイアウト図の玉と組合せの要素を結ぶ。画面（図・欄）は GUI のクレート

use crate::elem::prelude::*;
pub use lensbench_project::Block;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

use crate::i18n::tr;
use lensbench_project::edit_ops::{BlockRef, Ref, SurfaceOp};

mod access;
/// 要素のブロックを読み書きする口（[`lensbench_project::Block`] のトレイト）をまとめて入れる
pub mod prelude {
    pub use super::access::ElemAccess;
    pub use super::aperture::ApertureEdit;
    pub use super::bs::BsEdit;
    pub use super::catalog_elem::CatalogEdit;
    pub use super::custom_lens::LensEdit;
    pub use super::element::RetypeEdit;
    pub use super::join::JoinEdit;
    pub use super::mirror::{catalog_mirror_fold, MirrorEdit};
    pub use super::prism::PrismEdit;
    pub use super::raw::RawEdit;
    pub use super::state_elem::StateEdit;
    pub use super::surf_list::SurfListEdit;
    pub use super::write_face::WriteFace;
    pub use super::zgroup::ZGroupEdit;
    pub use super::zmx_lens::ZmxEdit;
    pub use super::ElemEdit;
    pub use crate::block_read::BlockRead;
}
pub(crate) mod air;
pub use air::{Air, NEW_AIR};
mod ap_shape;
pub mod aperture;
mod bs;
mod catalog_elem;
pub use catalog_elem::catalog_vendor;
pub mod custom_lens;
mod detector;
mod element;
pub mod end_face;
mod finishes;
pub mod join;
pub mod mech;
mod mirror;
mod prism;
#[doc(hidden)]
pub mod raw;
#[doc(hidden)]
pub mod state_elem;
mod state_faces;
pub(crate) use state_faces::{drop_figure_ops, drop_kind_ops, owns_face, state_face};
pub use state_faces::{state_changes_shape, state_face_ops};
pub(crate) use write_face::glass_with;
pub use write_face::MODEL_NUMS;
pub mod state_set;
pub mod state_sys;
pub mod states;
pub(crate) mod surf_list;
pub mod write_face;
mod zgroup;
mod zmx_info;
mod zmx_lens;
pub use ap_shape::{ApData, ApShape};
pub use bs::{Bs, BsForm, BsSplit};
pub use custom_lens::CustomLens;
pub use detector::{new_detector, DetectorBlock};
pub use mech::{MechExt, MechPlacement};
pub use mirror::MirrorData;
pub use states::{McComment, McPick};
pub use zgroup::ZGroup;
pub use zmx_info::zmx_stop_info;

/// 要素の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ElemKind {
    /// レンズカタログの玉（vendor・part）
    #[default]
    Catalog,
    /// 自作の玉（既定は 2 面の単玉。面を足すと貼り合わせ・3 枚玉など）
    Lens,
    /// 平行平板
    Plate,
    /// 鏡（傾けると光軸が折れる）
    Mirror,
    /// 絞り
    Stop,
    /// ビームスプリッター（キューブ）
    Splitter,
    /// プリズム（直角プリズム・ダハ・コーナーキューブ・ナイフエッジ）: prism のブロックをそのまま持つ
    Prism,
    /// .zmx の k 番目の玉
    Zmx,
    /// 開口・遮蔽（空気中の面に開口を付ける）
    Aperture,
    /// 面の並び（Jones 行列の面・座標ブレーク・平面など。surfaces ブロック）
    Surfaces,
    /// .zmx の面の範囲をまるごと取り込む（zmx ブロック）
    ZmxRange,
    /// 組合せの欄で書けないブロックを、そのまま持つ（開いたプロジェクトのブロック。中身は extra）
    Raw,
}

/// 面の並びの面の種類
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfKind {
    #[default]
    Standard,
    /// Jones 行列の面（偏光子・波長板など）
    Jones,
    /// 座標ブレーク
    Coordbrk,
    /// 直線偏光子（理想）
    Polarizer,
    /// 波長板（理想、波長ごとに遅延が変わる）
    Waveplate,
}

impl SurfKind {
    pub fn label(self) -> &'static str {
        match self {
            SurfKind::Standard => tr("Surface"),
            SurfKind::Jones => tr("Jones matrix"),
            SurfKind::Coordbrk => tr("Coordinate break"),
            SurfKind::Polarizer => tr("Polarizer"),
            SurfKind::Waveplate => tr("Waveplate"),
        }
    }
}

/// 面 1 つ（自作の玉・面の並びの表の行。project の SurfSpec）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfRow {
    pub kind: SurfKind,
    /// 曲率半径 [mm]（0 は平面）
    pub radius: f64,
    pub conic: f64,
    /// 次の面までの厚さ [mm]
    pub t: f64,
    /// 面の後の媒質（ガラスの名前か屈折率の数。空なら空気）
    pub glass: String,
    pub semi: f64,
    /// 半径を光線から求める
    pub semi_auto: bool,
    /// Jones 行列 [Ar, Ai, Br, Bi, Cr, Ci, Dr, Di]
    pub jones: [f64; 8],
    /// 座標ブレーク [dx, dy, tx, ty, tz] と順序（0: 偏心してから傾き）
    pub cb: [f64; 5],
    pub order: u8,
    /// 偏光子・波長板の軸 [deg]（偏光子は透過軸、波長板は速い軸）
    pub axis_deg: f64,
    /// 偏光子の消光比（0 は無限）
    pub extinction_ratio: f64,
    /// 偏光子・波長板の強度透過率
    pub transmittance: f64,
    /// 波長板の遅延 [波長]・設計波長 [µm]・次数
    pub retardance: f64,
    pub wavelength_um: f64,
    pub wp_order: u32,
    /// 波長板の複屈折材と厚さ [mm]（空なら理想の遅延、厚さ 0 は遅延から決める）。2 つ目の材料があれば
    /// 速い軸を直交させた 2 材の組（アクロマティック）
    pub wp_material: String,
    pub wp_thickness: f64,
    pub wp_material2: String,
    pub wp_thickness2: f64,
    /// 欄の無い SurfSpec の値（非球面の係数・面の形・膜・コメント・開口・面の傾き・欄の無い働き・式の媒質など）。
    /// そのまま project の面に書く
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub more: serde_json::Map<String, Value>,
}

impl Default for SurfRow {
    fn default() -> Self {
        SurfRow {
            kind: SurfKind::Standard,
            radius: 0.0,
            conic: 0.0,
            t: 0.0,
            glass: String::new(),
            semi: 12.7,
            semi_auto: false,
            jones: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            cb: [0.0; 5],
            order: 0,
            axis_deg: 0.0,
            extinction_ratio: 0.0,
            transmittance: 1.0,
            retardance: 0.25,
            wavelength_um: 0.6328,
            wp_order: 0,
            wp_material: String::new(),
            wp_thickness: 0.0,
            wp_material2: String::new(),
            wp_thickness2: 0.0,
            more: serde_json::Map::new(),
        }
    }
}

impl SurfRow {
    /// 足した面（平面）。大きさはまだ決めていないので、クリア半径は光線から求める（固定の径にすると、ガラスにしたときに
    /// 浮動開口が付いて光を切る）
    pub fn added() -> SurfRow {
        SurfRow {
            semi: 0.0,
            semi_auto: true,
            ..Default::default()
        }
    }

    /// Zernike の項の面か（`more` の `shape`）
    pub fn is_zernike(&self) -> bool {
        let shape = self.more.get("shape").and_then(Value::as_str);
        matches!(shape, Some("zernike_standard" | "zernike_fringe"))
    }

    /// バイコーニック + XY 多項式の面か（`more` の `shape`）
    pub fn is_biconic(&self) -> bool {
        self.more.get("shape").and_then(Value::as_str) == Some("biconic_xy")
    }

    /// 種類を決める働き（回折格子・理想レンズなど）を `more` に持つ面か
    pub fn acts(&self) -> bool {
        self.more.contains_key("action")
    }

    /// 表の欄では値を変えられない面（Grid Sag などの形、反射・Jones などの働き、式の媒質）。値は
    /// レンズデータの表で変え、面の上書きになる
    pub fn special(&self) -> bool {
        let shape = self.more.get("shape").and_then(Value::as_str);
        let action = self.more.get("action").filter(|a| {
            write_face::act_of(&self.more).is_none()
                && a.get("fresnel").is_none()
                && a.get("birefringent_in").is_none()
                && *a != "birefringent_out"
        });
        let plain = matches!(shape, None | Some("odd_asphere" | "toroid"));
        !(plain || self.is_zernike() || self.is_biconic())
            || action.is_some()
            || self.more.contains_key("medium")
    }

    /// project の SurfSpec の JSON
    pub fn json(&self) -> Value {
        let mut v = self.json_fields();
        for (k, x) in &self.more {
            // 欄の働き（Jones・偏光子・波長板）・座標ブレークは欄の値で
            if self.kind != SurfKind::Standard && matches!(k.as_str(), "action" | "shape") {
                continue;
            }
            v[k] = x.clone();
        }
        v
    }

    /// 欄だけの SurfSpec の JSON（既定の値は書かない。半直径が無いのは自動）
    fn json_fields(&self) -> Value {
        let mut v = match self.kind {
            SurfKind::Standard => {
                let mut v = json!({});
                if self.radius != 0.0 {
                    v["radius"] = json!(self.radius);
                }
                if self.conic != 0.0 {
                    v["conic"] = json!(self.conic);
                }
                let g = self.glass.trim();
                if !g.is_empty() {
                    v["medium"] = lensbench_project::medium_json(g).unwrap_or_default();
                }
                v
            }
            SurfKind::Jones => json!({ "action": { "jones": { "matrix": self.jones } } }),
            SurfKind::Polarizer => {
                let mut pol = json!({ "axis_deg": self.axis_deg });
                if self.transmittance != 1.0 {
                    pol["transmittance"] = json!(self.transmittance);
                }
                if self.extinction_ratio > 0.0 {
                    pol["extinction_ratio"] = json!(self.extinction_ratio);
                }
                json!({ "action": { "polarizer": pol } })
            }
            SurfKind::Waveplate => {
                let mut wp = json!({
                    "retardance": self.retardance, "wavelength_um": self.wavelength_um,
                    "axis_deg": self.axis_deg, "order": self.wp_order,
                    "transmittance": self.transmittance,
                });
                let (m1, m2) = (self.wp_material.trim(), self.wp_material2.trim());
                if !m1.is_empty() && !m2.is_empty() {
                    wp["plates"] = json!([
                        { "material": m1, "thickness_mm": self.wp_thickness },
                        { "material": m2, "thickness_mm": self.wp_thickness2, "axis_deg": 90 },
                    ]);
                } else if !m1.is_empty() {
                    wp["material"] = json!(m1);
                    if self.wp_thickness > 0.0 {
                        wp["thickness_mm"] = json!(self.wp_thickness);
                    }
                }
                json!({ "action": { "waveplate": wp } })
            }
            SurfKind::Coordbrk => {
                let [dx, dy, tx, ty, tz] = self.cb;
                let mut cb = json!({ "decenter": [dx, dy], "tilt": [tx, ty, tz] });
                if self.order != 0 {
                    cb["order"] = json!(self.order);
                }
                json!({ "coordinate_break": cb })
            }
        };
        if self.t != 0.0 {
            v["t"] = json!(self.t);
        }
        if !self.semi_auto {
            v["semi"] = json!(self.semi);
        }
        v
    }
}

impl ElemKind {
    /// 新しい要素の後の空気の初めの値 [mm]（鏡・.zmx の範囲は 20、BS・開口は 10、絞りは 2、ほかは 5）
    pub fn new_air(self) -> f64 {
        match self {
            ElemKind::Mirror | ElemKind::ZmxRange => 20.0,
            ElemKind::Splitter | ElemKind::Prism | ElemKind::Aperture => 10.0,
            ElemKind::Stop => 2.0,
            _ => crate::elem::NEW_AIR,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ElemKind::Catalog => tr("Catalog element"),
            ElemKind::Lens => tr("Custom lens"),
            ElemKind::Plate => tr("Plate"),
            ElemKind::Mirror => tr("Mirror"),
            ElemKind::Stop => tr("Aperture stop"),
            ElemKind::Splitter => tr("Beam splitter"),
            ElemKind::Prism => tr("Prism"),
            ElemKind::Zmx => tr("Element from .zmx"),
            ElemKind::Aperture => tr("Aperture / obscuration"),
            ElemKind::Surfaces => tr("Surfaces"),
            ElemKind::ZmxRange => tr(".zmx import"),
            ElemKind::Raw => tr("Block (as written)"),
        }
    }
    /// ON/OFF を持つ（絞りは無い。そのまま持つブロックは中身の on）
    pub fn has_on(self) -> bool {
        !matches!(self, ElemKind::Stop | ElemKind::Raw)
    }
    /// OFF の残し方（詰める・空気）を選べる（鏡は長さが無い）
    pub fn has_off_mode(self) -> bool {
        !matches!(self, ElemKind::Stop | ElemKind::Mirror)
    }
    /// ブロックの id の頭
    pub fn prefix(self) -> &'static str {
        match self {
            ElemKind::Catalog => "",
            ElemKind::Lens => "L",
            ElemKind::Plate => "P",
            ElemKind::Mirror => "M",
            ElemKind::Stop => "STO",
            ElemKind::Splitter => "BS",
            ElemKind::Prism => "PR",
            ElemKind::Zmx => "Z",
            ElemKind::Aperture => "AP",
            ElemKind::Surfaces => "S",
            ElemKind::ZmxRange => "ZX",
            ElemKind::Raw => "B",
        }
    }
}

/// 要素の面の値の上書き（面は要素の面のうち座標ブレークを除いた番号）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfEdit {
    pub surface: usize,
    pub field: String,
    pub value: Value,
}

/// 要素のブロックの種類ごとの既定・名前・書き出し（要素のブロック [`lensbench_project::Block`] に）
pub trait ElemEdit {
    /// 前面を絞りにできる要素（玉のブロックになるもの。ユーザーカタログの項目は群なので除く）
    fn can_stop_front(&self) -> bool;
    /// 絞りの要素か、前面を絞りにした玉か、.zmx の絞りを使う取り込み（範囲に絞りの面があるときだけ）
    fn is_stop(&self) -> bool;
    /// .zmx の取り込みの範囲に .zmx の絞りの面があるか（ファイルが読めなければ、あるとみなす）
    fn range_has_stop(&self) -> bool;
    fn new(kind: ElemKind) -> Self;
    /// 一覧・図に出す名前
    fn label(&self) -> String;
    fn radius(r: f64) -> Value;
    /// ブロック（id 付き）の JSON
    fn block(&self, id: &str) -> Value;
    /// 書き出すブロック（id 付き。.zmx の範囲の群は書ける群だけ）
    fn out_block(&self, id: &str) -> lensbench_project::Block;
}

impl ElemEdit for Block {
    fn can_stop_front(&self) -> bool {
        match self.kind() {
            ElemKind::Catalog => !self.is_user_item(),
            ElemKind::Lens | ElemKind::Plate | ElemKind::Zmx | ElemKind::ZmxRange => true,
            _ => false,
        }
    }

    fn is_stop(&self) -> bool {
        match self.kind() {
            ElemKind::Stop => true,
            ElemKind::Raw => self.raw_is_stop(),
            ElemKind::ZmxRange => self.stop_front() && self.range_has_stop(),
            // 前面でない面の絞り（欄で書けない形）も絞り
            _ if self.stop().is_some_and(|s| s != 0) => true,
            _ => self.stop_front() && self.can_stop_front(),
        }
    }

    fn range_has_stop(&self) -> bool {
        let Some((stop, image)) = zmx_stop_info(self.source_file()) else {
            return true;
        };
        let range = self.range();
        let a = if range[0] == 0 { 1 } else { range[0] };
        let z = if range[1] == 0 {
            image.saturating_sub(1)
        } else {
            range[1]
        };
        a <= stop && stop <= z
    }

    fn new(kind: ElemKind) -> Self {
        // 既定（カタログの玉）は空の玉のブロック
        let mut p = raw::empty_catalog();
        match kind {
            ElemKind::Catalog | ElemKind::Raw => {}
            ElemKind::Lens | ElemKind::Plate => {
                custom_lens::new_lens(&mut p, kind == ElemKind::Plate)
            }
            ElemKind::Mirror => {
                mirror::new_mirror(&mut p);
            }
            ElemKind::Zmx => {
                p.set_block(
                    raw::read_block(
                        &json!({ "type": "lens", "source": {"file": { "path": "", "lens": 1 }} }),
                    )
                    .expect("zmx lens block"),
                );
            }
            ElemKind::Surfaces => {
                p.set_surf_rows(&[SurfRow::added()]);
            }
            ElemKind::ZmxRange => {
                p.set_block(
                    raw::read_block(
                        &json!({ "type": "import", "source": { "file": { "path": "" } } }),
                    )
                    .expect("import block"),
                );
                // .zmx の絞りをそのまま使う（範囲に絞りが無ければ外す。ブロックの stop の既定）
            }
            ElemKind::Stop => {
                p.set_block(
                    raw::read_block(&json!({ "type": "stop", "semi": 2.5 })).expect("stop block"),
                );
            }
            ElemKind::Splitter => {
                p.set_block(
                    raw::read_block(&json!({ "type": "splitter" })).expect("splitter block"),
                );
                p.set_bs(&Bs {
                    glass: "N-BK7".into(),
                    ..Bs::DEFAULT
                });
            }
            ElemKind::Aperture => {
                aperture::new_aperture(&mut p);
            }
            ElemKind::Prism => {
                p.set_block(
                    raw::read_block(
                        &json!({ "type": "prism", "kind": "right_angle", "size": 10, "glass": "N-BK7" }),
                    )
                    .expect("prism block"),
                );
            }
        }
        p
    }

    fn label(&self) -> String {
        match self.kind() {
            ElemKind::Catalog => format!("{} {}", self.part_vendor(), self.part_no())
                .trim()
                .to_string(),
            ElemKind::Zmx => {
                let f = std::path::Path::new(self.source_file())
                    .file_name()
                    .map(|x| x.to_string_lossy().into_owned())
                    .unwrap_or_default();
                format!("{f} #{}", self.zmx_lens_no())
            }
            // カタログの鏡・BS は型番
            ElemKind::Mirror | ElemKind::Splitter if !self.part_no().is_empty() => {
                format!("{} {}", self.part_vendor(), self.part_no())
                    .trim()
                    .to_string()
            }
            ElemKind::Aperture => self.ap().shape.label().to_string(),
            // カタログのプリズムは型番
            ElemKind::Prism => match self.prism_source().map(|s| s.name()) {
                Some(("", p)) => p.to_string(),
                Some((v, p)) => format!("{v} {p}"),
                None => ElemKind::Prism.label().to_string(),
            },
            ElemKind::Raw => self.raw_label(),
            ElemKind::ZmxRange => {
                let f = std::path::Path::new(self.source_file())
                    .file_name()
                    .map(|x| x.to_string_lossy().into_owned())
                    .unwrap_or_default();
                match self.range() {
                    [0, 0] => f,
                    [a, b] => format!(
                        "{f} {}〜{}",
                        if a == 0 { "1".into() } else { a.to_string() },
                        if b == 0 { "".into() } else { b.to_string() }
                    ),
                }
            }
            k => k.label().to_string(),
        }
    }

    fn radius(r: f64) -> Value {
        if r == 0.0 {
            Value::Null
        } else {
            json!(r)
        }
    }

    fn block(&self, id: &str) -> Value {
        serde_json::to_value(self.out_block(id)).unwrap_or_default()
    }

    fn out_block(&self, id: &str) -> lensbench_project::Block {
        let mut b = self.clone();
        // 名前の無い空気（空気が続く 2 つ目）は、名前を付けずに書く
        let unnamed_air = self.kind() == ElemKind::Raw
            && self.id().is_empty()
            && matches!(b, lensbench_project::Block::Air { .. });
        if !unnamed_air {
            *b.id_mut() = id.to_string();
        }
        fields_out(&b)
    }
}

/// 欄の形で書き出すブロック（.zmx の範囲の群は書ける群だけ）。欄で書けるかを比べるときの形
pub(crate) fn fields_out(b: &Block) -> Block {
    let mut out = b.clone();
    if let (ElemKind::ZmxRange, Block::Import { groups, .. }) = (b.kind(), &mut out) {
        *groups = b.zgroups_out();
    }
    out
}

/// 状態ごとの偏心 [mm]・傾き [deg]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatePlace {
    pub decenter: [f64; 2],
    pub tilt: [f64; 3],
}

/// 前の絞りの半径の既定 [mm]。開口が EPD のときは使わないので、この値にそろえる（同じ系の組合せが等しく見える）
pub const STOP_SEMI: f64 = 2.5;

/// 新しい組合せの系の値（EPD 5 mm、F・d・C 線、視野 0・1・2 度、SCHOTT）
pub(crate) fn default_sys() -> lensbench_project::Project {
    serde_json::from_value(json!({
        "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}],
        "primary": 2,
        "aperture": {"type": "epd", "value": 5.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0], [0.0, 1.0], [0.0, 2.0]]},
        "blocks": []
    }))
    .expect("default system values")
}

/// 置き方（偏心・傾き）の欄を持つ種類
pub fn place_fields(kind: ElemKind) -> bool {
    matches!(
        kind,
        ElemKind::Catalog
            | ElemKind::Zmx
            | ElemKind::Lens
            | ElemKind::Plate
            | ElemKind::Splitter
            | ElemKind::Prism
            | ElemKind::Surfaces
            | ElemKind::ZmxRange
    )
}
