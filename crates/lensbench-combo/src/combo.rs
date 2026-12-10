//! 組合せ: 要素（カタログの玉・自作の玉・平板・鏡・絞り・ビームスプリッター・.zmx の玉）の並びと系の条件。
//!
//! 組合せは GUI の文書で、変えるたびにプロジェクトファイル（ブロック）にして読み直す（[`Combo::project`]）。
//! 要素のブロックの id（= 玉・群の名前）で、レイアウト図の玉と組合せの要素を結ぶ。画面（図・欄）は GUI のクレート

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

use crate::combo_tree::Loc;
pub use crate::combo_tree::{Branch, Gap};
use crate::i18n::{tr, trf};
use crate::sysset::{ApertureKind, FieldSolve};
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
pub mod end_face;
pub mod join;
#[doc(hidden)]
pub mod layout_json;
pub mod mech;
mod mirror;
#[doc(hidden)]
pub mod raw;
#[doc(hidden)]
pub mod state_elem;
mod state_faces;
pub use state_elem::F64Mut;
pub mod state_set;
pub mod state_sys;
pub mod states;
mod surf_list;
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
pub use states::{remap_rank, McComment, McPick, StateMap};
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
            ElemKind::Splitter | ElemKind::Aperture => 10.0,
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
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
    #[serde(rename = "extra", with = "raw::block_value")]
    pub(crate) block: lensbench_project::Block,
    /// 多重構成のピックアップ（この要素の行。[`McPick`]）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) mc_picks: Vec<McPick>,
    /// 多重構成の表で並べ替えた行の順位（この要素の行の名前 → 順位。組合せの行は [`Combo::mc_rank`]）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) mc_rank: BTreeMap<String, u32>,
    /// 分岐した BS の口 B（透過）・C（反射）・D（B から戻る光の反射）の先（3 つ。空は分岐なし。分岐した BS は並びの最後）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) ports: Vec<Branch>,
    /// 入っている群の名前（外から内。続く同じ名前の要素を群のブロックにし入れ子に。空は群なし、前の版の文字 1 つも読む）
    #[serde(deserialize_with = "crate::combo_groups::group_path")]
    pub(crate) group: Vec<String>,
    /// edits・ops を付けたときの面の並びの印（[`Pick::surf_sig`]）。面の数・順・元が変わったら上書きを外す
    #[serde(skip_serializing_if = "String::is_empty")]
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
            group: Vec::new(),
            edits_for: String::new(),
        }
    }
}

impl Pick {
    /// ブロックの id（開いたプロジェクトの id を残す。空なら種類から付ける、[`Combo::ids_all`]）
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

    /// ブロック（id 付き）
    pub fn block(&self, id: &str) -> Value {
        match self.kind {
            // 名前の無い空気（空気が続く 2 つ目）は、名前を付けずに書く
            ElemKind::Raw
                if self.id().is_empty()
                    && matches!(self.block, lensbench_project::Block::Air { .. }) =>
            {
                let mut b = self.raw_block(id);
                b.as_object_mut().map(|o| o.remove("id"));
                b
            }
            ElemKind::Raw => self.raw_block(id),
            // ブロックを持つ種類（raw::holds_block）
            ElemKind::Stop
            | ElemKind::Aperture
            | ElemKind::Mirror
            | ElemKind::Lens
            | ElemKind::Plate
            | ElemKind::Catalog
            | ElemKind::Zmx
            | ElemKind::Surfaces
            | ElemKind::Splitter => self.raw_block(id),
            // 絞り・群は要素の値（状態の値・群の欄と同じ所）
            ElemKind::ZmxRange => {
                let mut b = self.raw_block(id);
                let gs = self.zgroups_out();
                if gs.is_empty() {
                    if let Some(o) = b.as_object_mut() {
                        o.remove("groups");
                    }
                } else {
                    b["groups"] = serde_json::to_value(gs).unwrap_or_default();
                }
                b
            }
        }
    }
}

/// 状態ごとの偏心 [mm]・傾き [deg]（[`Combo::state_place`]）
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatePlace {
    pub decenter: [f64; 2],
    pub tilt: [f64; 3],
}

/// 組合せ（要素の並びと、系の条件。系の設定は [`crate::sysset`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Combo {
    pub name: String,
    pub(crate) picks: Vec<Pick>,
    /// 前の絞り（絞りの要素が無いとき最初の要素の前に置く、id の無い絞りのブロック）。半径は開口が EPD なら使わず、
    /// 入射瞳径の半分（[`Combo::lead_semi`]）。開口の形・散乱・反射率もプロジェクトと同じ型で持つ
    pub(crate) lead_stop: lensbench_project::Block,
    /// 前の絞りから最初の要素までの空気（id の無い空気のブロック）
    pub(crate) stop_air: Air,
    /// 条件で定める視野の条件（面の欄は打った文字のまま持つ下書き。書き出すときに読む）
    pub field_solve: FieldSolve,
    /// 状態（プロジェクトの states。系の値は `system`、要素・空気・群の値は `set`、ピックアップは `picks` に
    /// プロジェクトの形のまま持つ。面の上書き・絞りも set の `surface_edits`・`stop`、[`Combo::edits_in`]）。系の値は基本と違う項目だけを持つ
    /// （[`Combo::state_snap`]）
    pub(crate) states: Vec<lensbench_project::State>,
    /// 今の状態（None は基本）
    pub state: Option<String>,
    /// 状態の系の値を使う（GUI の「この状態だけの値」）と選んだが、まだ基本と同じ値の状態（保存しない見え方）
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub(crate) sys_own: std::collections::BTreeSet<String>,
    /// 多重構成のピックアップ（要素の行でないもの。要素の行は [`Pick::mc_picks`]）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mc_picks: Vec<McPick>,
    /// 多重構成の表のコメント行（OpticStudio の MCOM。プロジェクトの `gui.view.mc_comments` に保存）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mc_comments: Vec<McComment>,
    /// 多重構成の表で並べ替えた組合せの行の順位（要素の行は [`Pick::mc_rank`]。`gui.view.mc_order` に保存）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mc_rank: BTreeMap<String, u32>,
    /// 群の役割・移動（名前は要素の group）
    pub groups: Vec<GroupDef>,
    /// 最後に置く検出器（拡張の検出器のブロック。プロジェクトの最後のブロックをそのまま持つ）
    pub detector: Option<DetectorBlock>,
    /// 最初の要素の前の空気（前の絞りが無いとき。開いたプロジェクトの先頭の id の無い空気のブロック、
    /// 往路を戻る鏡は復路でも通る）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) front_air: Option<Air>,
    /// 系の値（ブロック・状態・機構部品・GUI の欄を除いたプロジェクト。開口・波長・物体距離・エイミング・
    /// clip・硝材カタログ・膜・マクロ・像面・物体面・環境など）
    pub sys: lensbench_project::Project,
    /// 面の仕上げの一覧（[`lensbench_project::finish_json`] の形。プロジェクトでは面の行・玉の縁・機構部品などに
    /// 分けて書く。非順次の追跡の散乱・反射率）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finishes: Option<Value>,
}

/// 組合せの群（プロジェクトの group ブロック）の役割と移動
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GroupDef {
    pub name: String,
    /// zoom・focus・fixed（空は無し）
    pub role: String,
    /// 群の移動 [mm]（光の進む向きが正。前の間隔に足し、後の間隔から引く）
    pub shift: f64,
    /// 置き方（ON/OFF・偏心・傾き。群のブロックの `on`・`off`・`decenter`・`tilt`）
    #[serde(skip_serializing_if = "crate::combo::is_default_place")]
    pub place: lensbench_project::Place,
    /// 群の最後の要素の後の空気のうち、群の中にあるものの数（ほかは群の後）
    #[serde(skip_serializing_if = "crate::combo::is_zero_usize")]
    pub tail_air: usize,
    /// プロジェクトの群に id が無い（name は仮の名前で、書き出しでは id を書かない）
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub anon: bool,
}

pub(crate) fn is_default_place(p: &lensbench_project::Place) -> bool {
    *p == lensbench_project::Place::default()
}

pub(crate) fn is_zero_usize(n: &usize) -> bool {
    *n == 0
}

/// 前の絞りの半径の既定 [mm]。開口が EPD のときは使わないので、この値にそろえる（同じ系の組合せが等しく見える）
pub const STOP_SEMI: f64 = 2.5;

/// 新しい組合せの系の値（EPD 5 mm、F・d・C 線、視野 0・1・2 度、SCHOTT）
fn default_sys() -> lensbench_project::Project {
    serde_json::from_value(json!({
        "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}],
        "primary": 2,
        "aperture": {"type": "epd", "value": 5.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0], [0.0, 1.0], [0.0, 2.0]]},
        "blocks": []
    }))
    .expect("default system values")
}

/// 半径 semi の id の無い絞りのブロック
fn lead_stop_block(semi: f64) -> lensbench_project::Block {
    lensbench_project::Block::Stop {
        id: String::new(),
        semi,
        aperture: None,
        scatter: None,
        reflectance: None,
        place: Default::default(),
        faces: Default::default(),
    }
}

impl Default for Combo {
    fn default() -> Self {
        Combo {
            name: tr("Catalog lens combination").into(),
            picks: Vec::new(),
            lead_stop: lead_stop_block(STOP_SEMI),
            stop_air: Air::new(2.0),
            field_solve: FieldSolve::default(),
            states: Vec::new(),
            state: None,
            sys_own: Default::default(),
            mc_picks: Vec::new(),
            mc_comments: Vec::new(),
            mc_rank: BTreeMap::new(),
            groups: Vec::new(),
            detector: None,
            front_air: None,
            sys: default_sys(),
            finishes: None,
        }
    }
}

impl Combo {
    /// 要素の数（分岐の先も）・状態の数・面の上書きの数（消す操作の後に「Ctrl+Z で戻す」を出す）
    pub fn census(&self) -> [usize; 3] {
        fn walk(ps: &[Pick], n: &mut [usize; 3]) {
            for p in ps {
                n[0] += 1;
                n[2] += p.edits().len() + p.ops().len();
                for b in &p.ports {
                    walk(&b.picks, n);
                }
            }
        }
        let mut n = [0, self.states.len(), 0];
        walk(&self.picks, &mut n);
        n
    }

    /// 面の並びが変わった要素（分岐の先も）の面の上書き（状態の面の上書き・絞りも）を外す。外した数
    pub fn drop_stale_edits(&mut self) -> usize {
        let mut n = 0;
        for l in self.all() {
            let id = self.elem_key(&l).unwrap_or_default().to_string();
            let states = self.edits_count_in_states(&l);
            let Some(k) = self.get_mut(&l).and_then(|p| p.drop_stale_edits(states)) else {
                continue;
            };
            n += k;
            for s in &mut self.states {
                if let Some(m) = s.set.get_mut(&id) {
                    m.remove("surface_edits");
                    m.remove("stop");
                    if m.is_empty() {
                        s.set.remove(&id);
                    }
                }
            }
        }
        n
    }

    /// 要素（分岐の先も）の .zmx・ユーザーカタログのファイルのパスを f で変える（設定の相対パス）
    pub fn map_paths(&mut self, f: &impl Fn(&str) -> String) {
        fn walk(ps: &mut [Pick], f: &impl Fn(&str) -> String) {
            for p in ps {
                if !p.source_file().is_empty() {
                    p.set_source_file(f(p.source_file()));
                }
                for b in p.ports.iter_mut() {
                    walk(&mut b.picks, f);
                }
            }
        }
        walk(&mut self.picks, f);
        // 機構部品のカタログ
        for m in &mut self.sys.mechanics {
            if let Some(lensbench_project::PartSource::User(u)) = &mut m.source {
                if !u.path.is_empty() {
                    u.path = f(&u.path);
                }
            }
        }
    }

    /// 前の絞りの半径 [mm]（開口が EPD なら入射瞳径の半分）
    pub fn lead_semi(&self) -> f64 {
        match self.sys.aperture.kind {
            ApertureKind::Epd => self.sys.aperture.value / 2.0,
            _ => self.stop_semi(),
        }
    }

    /// 前の絞りのブロックの半径 [mm]（開口が EPD なら使わない。[`Combo::lead_semi`]）
    pub fn stop_semi(&self) -> f64 {
        match &self.lead_stop {
            lensbench_project::Block::Stop { semi, .. } => *semi,
            _ => 0.0,
        }
    }

    pub fn set_stop_semi(&mut self, r: f64) {
        if let lensbench_project::Block::Stop { semi, .. } = &mut self.lead_stop {
            *semi = r;
        }
    }

    /// 前の絞りから最初の要素まで [mm]
    pub fn stop_gap(&self) -> f64 {
        self.stop_air.t
    }

    pub fn stop_gap_mut(&mut self) -> &mut f64 {
        &mut self.stop_air.t
    }

    /// 最初の要素の前の空気 [mm]（前の絞りが無いとき。無ければ None）
    pub fn front_air(&self) -> Option<f64> {
        self.front_air.as_ref().map(|a| a.t)
    }

    /// 最初の要素の前の空気を t に（None で消す。あれば id・媒質は保つ）
    pub fn set_front_air(&mut self, t: Option<f64>) {
        match t {
            Some(t) => self.front_air.get_or_insert_with(Air::default).t = t,
            None => self.front_air = None,
        }
    }

    /// 前の絞りの径 [mm]（開口が EPD なら入射瞳径）
    pub fn lead_dia(&self) -> f64 {
        2.0 * self.lead_semi()
    }

    /// 前の絞りの径を d [mm] に（開口が EPD なら入射瞳径）
    pub fn set_lead_dia(&mut self, d: f64) {
        match self.sys.aperture.kind {
            ApertureKind::Epd => self.sys.aperture.value = d,
            _ => self.set_stop_semi(d / 2.0),
        }
    }

    /// 開口の種類を k に（値のある種類に替えたら初めの値。EPD から替えたら前の絞りの径は入射瞳径のまま）
    pub fn set_aperture_kind(&mut self, k: ApertureKind) {
        if k == self.sys.aperture.kind {
            return;
        }
        let dia = 2.0 * self.lead_semi();
        self.sys.aperture.kind = k;
        self.sys.aperture.value = match k {
            ApertureKind::Epd => dia,
            ApertureKind::Float => 0.0,
            k => crate::sysset::ApertureField::initial(k),
        };
        self.set_stop_semi(if k == ApertureKind::Epd {
            STOP_SEMI
        } else {
            dia / 2.0
        });
    }

    /// 前に絞りを置くか（絞りの要素が分岐の先にも無いとき）
    pub fn lead_stop(&self) -> bool {
        // 絞りの要素も、絞りにした面（[`Combo::stop_face`]）も無い。経路を作るたびに呼ぶので木を 1 回だけ回す
        let mut any = false;
        self.each_pick(&mut |p| {
            any |= p.is_stop() || p.stop().is_some();
        });
        !any
    }

    /// 絞りにした要素の面（要素の場所、要素の面の番号）
    pub fn stop_face(&self) -> Option<(Loc, usize)> {
        self.all().into_iter().find_map(|l| {
            let i = self.get(&l)?.stop()?;
            Some((l.clone(), i))
        })
    }

    /// 絞りを場所 loc の要素の面 i に（None なら要素の面の絞りをやめ、絞りの要素か前の絞りに戻す）
    pub fn set_stop_face(&mut self, at: Option<(Loc, usize)>) {
        for l in self.all() {
            if let Some(p) = self.get_mut(&l) {
                p.set_stop(None);
            }
        }
        if let Some((l, i)) = at {
            if let Some(p) = self.get_mut(&l) {
                p.set_stop(Some(i));
            }
        }
    }

    /// 今の経路に沿った要素のブロックの id（= 玉・群の名前、[`Combo::ids_all`]）
    pub fn ids(&self) -> Vec<String> {
        let mut all: BTreeMap<Loc, String> = self.ids_all().into_iter().collect();
        self.chain()
            .iter()
            .map(|s| all.remove(&s.loc).unwrap_or_default())
            .collect()
    }

    /// プロジェクトファイル（JSON）にする
    pub fn project(&self) -> Value {
        let mut blocks = Vec::new();
        let typed = |b: lensbench_project::Block| serde_json::to_value(b).unwrap_or_default();
        if self.lead_stop() {
            let mut stop = self.lead_stop.clone();
            if let lensbench_project::Block::Stop { semi, .. } = &mut stop {
                *semi = self.lead_semi();
            }
            blocks.push(typed(stop));
            blocks.push(typed(self.stop_air.block()));
        } else if let Some(a) = &self.front_air {
            blocks.push(typed(a.block()));
        }
        let grouped = self.blocks(&mut blocks);
        // 状態
        let mut states: Vec<(String, serde_json::Map<String, Value>)> = self
            .states
            .iter()
            .map(|s| (s.name.clone(), serde_json::Map::new()))
            .collect();
        for (loc, id) in self.ids_all() {
            let Some(p) = self.get(&loc) else { continue };
            let faces = (self.has_state_stop() || self.has_state_faces(&loc))
                && crate::combo_tree::block_has_faces(&p.block(&id));
            let own = p.id() == id;
            for (n, set) in states.iter_mut() {
                if let Some(m) = self.state_block(n, &id).filter(|_| own) {
                    let e = state_elem::elem_out(p, &id, m);
                    if !e.is_empty() {
                        set.insert(id.clone(), Value::Object(e));
                    }
                }
                for a in p.after.iter().filter(|a| !a.id.is_empty()) {
                    if let Some(t) = self.state_item(n, &a.id, "t") {
                        set.insert(a.id.clone(), json!({ "t": t }));
                    }
                }
                if faces {
                    self.state_faces(p, n, &id, set);
                }
                for a in p
                    .ports
                    .iter()
                    .filter(|_| p.is_branched())
                    .flat_map(|b| &b.lead)
                    .filter(|a| !a.id.is_empty())
                {
                    if let Some(t) = self.state_item(n, &a.id, "t") {
                        set.insert(a.id.clone(), json!({ "t": t }));
                    }
                }
            }
        }
        for g in self
            .all()
            .iter()
            .filter_map(|l| self.get(l))
            .flat_map(Pick::zgroups)
        {
            for (n, set) in states.iter_mut() {
                if let Some(m) = self.state_block(n, g.key()).filter(|_| !g.key().is_empty()) {
                    set.insert(g.key().to_string(), Value::Object(m.clone()));
                }
            }
        }
        // 群の移動・ON/OFF・偏心・傾き。群のブロックにした名前だけ（要素から外した群・要素の名前と同じ名前・
        // id の無い群は書かない）
        for d in self
            .groups
            .iter()
            .filter(|d| grouped.contains(&d.name) && !d.anon)
        {
            for (n, set) in states.iter_mut() {
                if let Some(m) = self.state_block(n, &d.name) {
                    set.insert(d.name.clone(), Value::Object(m.clone()));
                }
            }
        }
        // 検出器は最後のブロック（前の空気が検出器までの距離）
        if let Some(d) = &self.detector {
            blocks.push(
                serde_json::to_value(lensbench_project::Block::Detector(d.clone()))
                    .unwrap_or_default(),
            );
        }
        // 形式の印と版は Project::to_json と同じ（読む側が確かめる）
        let mut v = json!({
            "format": lensbench_project::PROJECT_FORMAT,
            "format_version": lensbench_project::PROJECT_FORMAT_VERSION,
            "name": self.name,
        });
        self.put_settings(&mut v);
        v["blocks"] = Value::Array(blocks);
        let path: String = self
            .path()
            .chars()
            .map(|c| c.to_ascii_uppercase())
            .filter(|c| matches!(c, 'T' | 'R'))
            .collect();
        if !path.is_empty() {
            v["path"] = json!(path);
        }
        if !self.sys.mechanics.is_empty() {
            let ms: Vec<MechPlacement> = self.sys.mechanics.iter().map(MechExt::out).collect();
            v["mechanics"] = serde_json::to_value(ms).unwrap_or_default();
        }
        if !self.sys.coatings.is_empty() {
            v["coatings"] = serde_json::to_value(&self.sys.coatings).unwrap_or_default();
        }
        if let Some(f) = &self.sys.coating_file {
            v["coating_file"] = json!(f);
        }
        if !self.sys.macros.is_empty() {
            v["macros"] = serde_json::to_value(&self.sys.macros).unwrap_or_default();
        }
        if !states.is_empty() {
            v["states"] = Value::Array(
                states
                    .into_iter()
                    .map(|(name, set)| {
                        let pr = self.state_project(&name);
                        let mut st = json!({ "name": name, "set": set });
                        if !pr.is_empty() {
                            st["system"] = json!(pr);
                        }
                        let pk = self.state_picks(&name);
                        if !pk.is_empty() {
                            st["picks"] = serde_json::to_value(pk).unwrap_or_default();
                        }
                        st
                    })
                    .collect(),
            );
        }
        // 仕上げの一覧は面の行・玉の縁・機構部品などに分けて書く（書けないもの＝消えたブロックのものは捨てる）
        if let Some(Value::Array(l)) = v.as_object_mut().and_then(|o| o.remove("finishes")) {
            lensbench_project::finish_json::spread(&mut v, l);
        }
        v
    }

    /// 今の状態（名前が states にあるときだけ）
    pub fn active_state(&self) -> Option<&str> {
        self.state.as_deref().filter(|n| self.has_state(n))
    }

    /// 要素と系の玉の対応に使う id（今の状態で OFF の要素は空。[`LayoutData::spans_for`]）
    pub fn span_ids(&self) -> Vec<String> {
        let st = self.active_state();
        self.ids()
            .into_iter()
            .zip(self.chain())
            .map(|(id, s)| {
                if self.on_in(&s.loc, st) {
                    id
                } else {
                    String::new()
                }
            })
            .collect()
    }

    /// 経路に沿った要素 k を光軸に沿って d [mm] 動かす（前の間隔を d 増やし、後の間隔を d 減らす）
    pub fn shift(&mut self, k: usize, d: f64) {
        let Some(s) = self.chain().get(k).cloned() else {
            return;
        };
        if let Some(g) = &s.before {
            if let Some(mut v) = self.gap(g) {
                *v = if *g == Gap::Stop {
                    (*v + d).max(0.0)
                } else {
                    *v + d
                };
            }
        }
        if let Some(mut v) = s.after.as_ref().and_then(|g| self.gap(g)) {
            *v -= d;
        }
    }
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
            | ElemKind::Surfaces
            | ElemKind::ZmxRange
    )
}
