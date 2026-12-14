//! 組合せ: 要素（カタログの玉・自作の玉・平板・鏡・絞り・ビームスプリッター・.zmx の玉）の並びと系の条件。
//!
//! 組合せは GUI の文書で、変えるたびにプロジェクトファイル（ブロック）にして読み直す。
//! 要素のブロックの id（= 玉・群の名前）で、レイアウト図の玉と組合せの要素を結ぶ。画面（図・欄）は GUI のクレート

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub use crate::combo_tree::{Branch, Gap};
use crate::i18n::tr;
use lensbench_project::edit_ops::{BlockRef, Ref, SurfaceOp};

pub use layout_json::pts;
pub use layout_json::{block_after, block_back_spans, block_spans, spans_in};
mod access;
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
pub mod elems;
pub use elems::{Elems, GroupNode, Node};
pub mod end_face;
mod finishes;
pub mod join;
#[doc(hidden)]
pub mod layout_json;
pub mod mech;
mod mirror;
mod prism;
#[doc(hidden)]
pub mod raw;
#[doc(hidden)]
pub mod state_elem;
mod state_faces;
pub use state_faces::state_face_ops;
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
pub use detector::{nest, new_detector, DetectorBlock};
pub use mech::{MechExt, MechPlacement};
pub use mirror::MirrorData;
pub use states::{remap_index_picks, remap_index_rank, remap_rank, McComment, McPick, StateMap};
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
    /// 空気中の面の並び（Jones 行列の面・座標ブレーク・平面など。surfaces ブロック）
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
    /// 表の欄では値を変えられない面（Zernike・Grid Sag などの形、反射・理想レンズなどの働き、式の媒質）。値は
    /// レンズデータの表で変え、面の上書きになる
    pub fn special(&self) -> bool {
        let shape = self.more.get("shape").and_then(Value::as_str);
        let action = self.more.get("action").filter(|a| {
            a.get("fresnel").is_none()
                && a.get("birefringent_in").is_none()
                && *a != "birefringent_out"
        });
        !matches!(shape, None | Some("odd_asphere" | "toroid"))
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
            _ => crate::combo::NEW_AIR,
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

/// 組合せの 1 つの要素（項目は種類ごとに使うものだけ。無い項目は既定）。知らない項目（前の版の作業の状態の `air`
/// など）があれば読まない（既定の値で黙って読むと、戻した文書の値が変わる）
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub(crate) kind: ElemKind,
    pub(crate) vendor: String,
    pub(crate) part: String,
    /// この要素の後の空気のブロックの並び（最後の要素では像面まで。無ければ空気なし）
    pub(crate) after: Vec<Air>,
    /// ロック: 中身（種類ごとの欄・面・反転）を変えない。位置・後の空気は変えられる
    pub(crate) locked: bool,
    /// ロックしたとき、位置（図のドラッグ・キー・偏心・傾き）と後の空気も変えない
    pub(crate) lock_place: bool,
    /// 要素のブロック（id もブロックの `id`、[`Pick::id`]）。保存（RON の作業の状態など）はブロックの JSON で、
    /// 名前は前の版と同じ extra（読めない前の作業の状態は、要素を既定にせず状態ごと読まない）
    pub(crate) block: lensbench_project::Block,
    /// 多重構成のピックアップ（この要素の行。[`McPick`]）
    pub(crate) mc_picks: Vec<McPick>,
    /// 多重構成の表で並べ替えた行の順位（この要素の行の名前 → 順位。）
    pub(crate) mc_rank: BTreeMap<String, u32>,
    /// 分岐した BS の口 B（透過）・C（反射）・D（B から戻る光の反射）の先（3 つ。空は分岐なし。分岐した BS は並びの最後）
    pub(crate) ports: Vec<Branch>,
    /// edits・ops を付けたときの面の並びの印（[`Pick::surf_sig`]）。面の数・順・元が変わったら上書きを外す
    pub(crate) edits_for: String,
}

/// 要素の面の値の上書き（面は要素の面のうち座標ブレークを除いた番号）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfEdit {
    pub surface: usize,
    pub field: String,
    pub value: Value,
}

impl Default for Pick {
    fn default() -> Self {
        Pick {
            kind: ElemKind::Catalog,
            vendor: String::new(),
            part: String::new(),
            after: vec![Air::new(NEW_AIR)],
            locked: false,
            lock_place: false,
            // 既定の種類（カタログの玉）の空のブロック
            block: raw::empty_catalog(),
            ports: Vec::new(),
            mc_picks: Vec::new(),
            mc_rank: BTreeMap::new(),
            edits_for: String::new(),
        }
    }
}

impl Pick {
    /// ブロックの id（開いたプロジェクトの id を残す。空なら種類から付ける）
    pub fn id(&self) -> &str {
        self.block.id()
    }

    pub fn id_mut(&mut self) -> &mut String {
        self.block.id_mut()
    }

    /// 面の上書き（edits・ops）の面番号を決める並びの印。種類・元（型番・ファイル・何番目の玉・構成・範囲）・
    /// 反転・面の並びの種類が変わると変わる
    pub fn surf_sig(&self) -> String {
        let rows = match self.kind {
            ElemKind::Lens | ElemKind::Plate => self.lens_rows(),
            _ => self.surf_rows(),
        };
        let kinds: Vec<SurfKind> = rows.iter().map(|r| r.kind).collect();
        format!(
            "{:?}|{}|{}|{}|{}|{}|{:?}|{}|{:?}|{:?}",
            self.kind,
            self.part_vendor(),
            self.part_no(),
            self.source_file(),
            self.zmx_lens_no(),
            self.zmx_config(),
            self.range(),
            self.reversed(),
            self.bs().form,
            kinds
        )
    }

    /// 位置もロックしている（図・キーで動かせず、偏心・傾き・後の空気も変えられない）
    pub fn fixed(&self) -> bool {
        self.locked && self.lock_place
    }

    /// 前面を絞りにできる要素（玉のブロックになるもの。ユーザーカタログの項目は群なので除く）
    pub fn can_stop_front(&self) -> bool {
        match self.kind {
            ElemKind::Catalog => !self.is_user_item(),
            ElemKind::Lens | ElemKind::Plate | ElemKind::Zmx | ElemKind::ZmxRange => true,
            _ => false,
        }
    }

    /// 絞りの要素か、前面を絞りにした玉か、.zmx の絞りを使う取り込み（範囲に絞りの面があるときだけ）
    pub fn is_stop(&self) -> bool {
        match self.kind {
            ElemKind::Stop => true,
            ElemKind::Raw => self.raw_is_stop(),
            ElemKind::ZmxRange => self.stop_front() && self.range_has_stop(),
            _ => self.stop_front() && self.can_stop_front(),
        }
    }

    /// .zmx の取り込みの範囲に .zmx の絞りの面があるか（ファイルが読めなければ、あるとみなす）
    pub fn range_has_stop(&self) -> bool {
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

    pub fn new(kind: ElemKind) -> Pick {
        let mut p = Pick {
            kind,
            after: vec![Air::new(kind.new_air())],
            ..Pick::default()
        };
        match kind {
            ElemKind::Catalog => {}
            ElemKind::Lens | ElemKind::Plate => custom_lens::new_lens(&mut p),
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
                p.set_surf_rows(&[SurfRow::default()]);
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
            _ => {}
        }
        p
    }

    /// 一覧・図に出す名前
    pub fn label(&self) -> String {
        match self.kind {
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

    pub fn radius(r: f64) -> Value {
        if r == 0.0 {
            Value::Null
        } else {
            json!(r)
        }
    }

    /// ブロック（id 付き）の JSON
    pub fn block(&self, id: &str) -> Value {
        serde_json::to_value(self.out_block(id)).unwrap_or_default()
    }

    /// 書き出すブロック（id 付き。.zmx の範囲の群は書ける群だけ）
    pub fn out_block(&self, id: &str) -> lensbench_project::Block {
        let mut b = self.block.clone();
        // 名前の無い空気（空気が続く 2 つ目）は、名前を付けずに書く
        let unnamed_air = self.kind == ElemKind::Raw
            && self.id().is_empty()
            && matches!(b, lensbench_project::Block::Air { .. });
        if !unnamed_air {
            *b.id_mut() = id.to_string();
        }
        if let (ElemKind::ZmxRange, lensbench_project::Block::Import { groups, .. }) =
            (self.kind, &mut b)
        {
            *groups = self.zgroups_out();
        }
        b
    }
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
