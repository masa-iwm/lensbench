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
use crate::sysset::{Aiming, ApertureKind, FieldKind, FieldPt, FieldSolve, WavePt};
use lensbench_project::edit_ops::{BlockRef, Ref, StopOp, SurfaceOp};

pub use layout_json::pts;
pub use layout_json::{block_after, block_back_spans, block_spans, spans_in};
mod ap_shape;
mod bs;
pub mod custom_lens;
mod detector;
mod element;
pub mod join;
mod kind_data;
#[doc(hidden)]
pub mod layout_json;
pub mod mech;
mod mirror;
#[doc(hidden)]
pub mod raw;
#[doc(hidden)]
pub mod states;
mod sys_extra;
pub mod write_face;
mod zgroup;
mod zmx_info;
pub use ap_shape::{ApData, ApShape};
pub use bs::{Bs, BsForm, BsSplit};
pub use custom_lens::semi_json;
pub use custom_lens::CustomLens;
pub use detector::{install_detector_json, nest, DetectorJson, DetectorPick};
pub use kind_data::KindData;
pub use mech::MechPick;
pub use mirror::MirrorData;
pub use states::{remap_rank, McComment, McPick, StateMap};
pub use sys_extra::SysExtra;
pub use zgroup::{ZGroup, ZmxSrc};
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
    /// 面の後のガラス（空なら空気）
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
    /// 欄の無い SurfSpec の値（非球面の係数・面の形・膜・コメント・開口・面の傾き・複屈折など。[`SURF_MORE`]）。
    /// そのまま project の面に書く
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub more: serde_json::Map<String, Value>,
}

/// [`SurfRow::more`] に持つ SurfSpec の鍵
pub const SURF_MORE: &[&str] = &[
    "asph",
    "shape",
    "radius_x",
    "coat",
    "comment",
    "aperture",
    "ignore",
    "tilt",
    "birefringent",
    "row",
];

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
    /// ほかの欄で書けない面（Zernike・Grid Sag・GRIN など）の、システムファイル（版 2）の行。値はレンズデータの
    /// 表で変え、面の上書きになる
    pub fn special(&self) -> Option<&Value> {
        self.more.get("row")
    }

    /// project の SurfSpec の JSON
    pub fn json(&self) -> Value {
        // ほかの欄で書けない面（システムファイルの行で持つ面）はその行だけ
        if let (SurfKind::Standard, Some(r)) = (self.kind, self.special()) {
            return json!({ "row": r });
        }
        let mut v = self.json_fields();
        for (k, x) in &self.more {
            v[k] = x.clone();
        }
        v
    }

    /// 欄だけの SurfSpec の JSON
    fn json_fields(&self) -> Value {
        match self.kind {
            SurfKind::Standard => {
                let mut v = json!({ "radius": Pick::radius(self.radius), "t": self.t,
                    "semi": semi_json(self.semi, self.semi_auto) });
                if self.conic != 0.0 {
                    v["conic"] = json!(self.conic);
                }
                if !self.glass.trim().is_empty() {
                    v["glass"] = json!(self.glass.trim());
                }
                v
            }
            SurfKind::Jones => json!({ "jones": self.jones, "t": self.t, "semi": self.semi }),
            SurfKind::Polarizer => {
                let mut pol =
                    json!({ "axis_deg": self.axis_deg, "transmittance": self.transmittance });
                if self.extinction_ratio > 0.0 {
                    pol["extinction_ratio"] = json!(self.extinction_ratio);
                }
                json!({ "polarizer": pol, "t": self.t, "semi": self.semi })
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
                json!({ "waveplate": wp, "t": self.t, "semi": self.semi })
            }
            SurfKind::Coordbrk => {
                let mut v = json!({ "coordbrk": self.cb, "t": self.t });
                // 自動の半直径は書く（.zmx の座標ブレークは自動）
                if self.semi_auto {
                    v["semi"] = json!("auto");
                }
                if self.order != 0 {
                    v["order"] = json!(self.order);
                }
                // 座標ブレークに書ける欄の無い値（開口・無視・膜・コメント）
                for k in ["aperture", "ignore", "coat", "comment"] {
                    if let Some(x) = self.more.get(k) {
                        v[k] = x.clone();
                    }
                }
                v
            }
        }
    }
}

impl ElemKind {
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

/// 組合せの 1 つの要素（項目は種類ごとに使うものだけ。無い項目は既定）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub kind: ElemKind,
    pub vendor: String,
    pub part: String,
    pub reversed: bool,
    /// この要素の後の空気 [mm]（最後の要素では像面まで）
    pub air: f64,
    /// 半径 [mm]
    pub semi: f64,
    /// 偏心 x・y [mm]
    pub decenter: [f64; 2],
    /// 傾き x・y・z [deg]（鏡は x・y）
    pub tilt: [f64; 3],
    /// BS: 反射側へ進む
    pub arm_r: bool,
    /// .zmx の玉・取り込みのファイル、ユーザーカタログの項目の場所
    pub path: String,
    /// ロック: 中身（種類ごとの欄・面・反転）を変えない。位置・後の空気は変えられる
    pub locked: bool,
    /// ロックしたとき、位置（図のドラッグ・キー・偏心・傾き）と後の空気も変えない
    pub lock_place: bool,
    /// 鏡の膜・BS の分ける面の膜（膜ファイル・LBCM の名前。空なら理想の鏡・ratio の分岐）
    pub coat: String,
    /// カタログの BS の、組合せの欄に無い項目（thickness・semi など）。そのまま持つブロック（Raw）はブロックの JSON
    pub extra: Value,
    /// 面の表で変えた面の値（ブロックの surface_edits になる）
    pub edits: Vec<SurfEdit>,
    /// 種類だけが持つ欄（自作の玉・平板、鏡、BS、開口、.zmx。[`KindData`]、読み書きは [`Pick::custom`] など）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Box<KindData>>,
    /// 玉の前面を絞りにする（カタログの玉・自作の玉・平板・.zmx の玉）
    pub stop_front: bool,
    /// 自作の玉（3 面以上・貼り合わせ）と面の並びの面。自作の玉は空なら r1・r2・t・glass の 2 面
    pub surfs: Vec<SurfRow>,
    /// 面の絞り・ソルブ・ピックアップ（ブロックの surface_ops になる）。この要素の面（surface・dst）は要素の面の
    /// 番号（座標ブレークを除く、`BlockRef::Sys(Ref::Index(i))`）、ほかの要素の面（src・other）は {"block": id, "surface": i}
    pub ops: Vec<SurfaceOp>,
    /// ON/OFF（OFF の要素は系に入らない）。状態ごとの値は state_on
    pub on: bool,
    /// OFF のとき同じ長さの空気で残す（既定は詰める）
    pub off_air: bool,
    /// 状態ごとの ON/OFF（状態の名前 → 値。無ければ on）
    pub state_on: BTreeMap<String, bool>,
    /// 状態ごとの後の空気 [mm]（無ければ air）
    pub state_air: BTreeMap<String, f64>,
    /// 状態ごとの偏心・傾き（無ければ decenter・tilt。置き方を持つ要素と鏡）
    pub state_place: BTreeMap<String, StatePlace>,
    /// 状態ごとの面の値の上書き（状態の名前 → 上書き。同じ面・同じ値の基本の上書き edits より優先。多重構成の表の面の行）
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub state_edits: BTreeMap<String, Vec<SurfEdit>>,
    /// 状態ごとの絞りの面（状態の名前 → この要素の面の番号。どの状態も絞りは 1 つの要素だけ。多重構成の STPS）
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub state_stop: BTreeMap<String, usize>,
    /// 多重構成のピックアップ（この要素の行。[`McPick`]）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mc_picks: Vec<McPick>,
    /// 多重構成の表で並べ替えた行の順位（この要素の行の名前 → 順位。組合せの行は [`Combo::mc_rank`]）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mc_rank: BTreeMap<String, u32>,
    /// BS: 口 B・C・D の先の並びを持つ（並びの最後に置く）
    pub branched: bool,
    /// BS: 口 B（透過）・C（反射）・D（B から戻る光の反射）の先
    pub ports: [Branch; 3],
    /// 入っている群の名前（外から内。続く同じ名前の要素を群のブロックにし入れ子に。空は群なし、前の版の文字 1 つも読む）
    #[serde(deserialize_with = "crate::combo_groups::group_path")]
    pub group: Vec<String>,
    /// edits・ops を付けたときの面の並びの印（[`Pick::surf_sig`]）。面の数・順・元が変わったら上書きを外す
    #[serde(skip_serializing_if = "String::is_empty")]
    pub edits_for: String,
    /// ブロックの id・後の空気の id（開いたプロジェクトの id を残す。空なら種類から付ける、[`Combo::ids_all`]）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub air_id: String,
    /// 後の間隔を満たす媒質（液浸。空なら空気）。最後の要素の後なら像空間の媒質
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub air_medium: String,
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
            reversed: false,
            air: 5.0,
            semi: 12.7,
            decenter: [0.0; 2],
            tilt: [0.0; 3],
            arm_r: false,
            path: String::new(),
            locked: false,
            lock_place: false,
            coat: String::new(),
            extra: Value::Null,
            edits: Vec::new(),
            data: None,
            branched: false,
            ports: Default::default(),
            stop_front: false,
            surfs: Vec::new(),
            ops: Vec::new(),
            on: true,
            off_air: false,
            state_on: BTreeMap::new(),
            state_air: BTreeMap::new(),
            state_place: BTreeMap::new(),
            state_edits: BTreeMap::new(),
            state_stop: BTreeMap::new(),
            mc_picks: Vec::new(),
            mc_rank: BTreeMap::new(),
            group: Vec::new(),
            edits_for: String::new(),
            id: String::new(),
            air_id: String::new(),
            air_medium: String::new(),
        }
    }
}

impl Pick {
    /// 面の上書き（edits・ops）の面番号を決める並びの印。種類・元（型番・ファイル・何番目の玉・構成・範囲）・
    /// 反転・面の並びの種類が変わると変わる
    pub fn surf_sig(&self) -> String {
        let kinds: Vec<SurfKind> = self.surfs.iter().map(|r| r.kind).collect();
        format!(
            "{:?}|{}|{}|{}|{}|{}|{:?}|{}|{:?}|{:?}",
            self.kind,
            self.vendor,
            self.part,
            self.path,
            self.zmx().lens,
            self.zmx().config,
            self.zmx().range,
            self.reversed,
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
            ElemKind::Catalog => self.path.is_empty(),
            ElemKind::Lens | ElemKind::Plate | ElemKind::Zmx | ElemKind::ZmxRange => true,
            _ => false,
        }
    }

    /// 絞りの要素か、前面を絞りにした玉か、.zmx の絞りを使う取り込み（範囲に絞りの面があるときだけ）
    pub fn is_stop(&self) -> bool {
        match self.kind {
            ElemKind::Stop => true,
            ElemKind::Raw => self.raw_is_stop(),
            ElemKind::ZmxRange => self.stop_front && self.range_has_stop(),
            _ => self.stop_front && self.can_stop_front(),
        }
    }

    /// .zmx の取り込みの範囲に .zmx の絞りの面があるか（ファイルが読めなければ、あるとみなす）
    pub fn range_has_stop(&self) -> bool {
        let Some((stop, image)) = zmx_stop_info(&self.path) else {
            return true;
        };
        let range = self.zmx().range;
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
            ..Pick::default()
        };
        match kind {
            ElemKind::Lens => p.data = Some(Box::new(KindData::Custom(CustomLens::default()))),
            ElemKind::Plate => {
                // 平板の面は平ら（ブロックにも半径を書かない。開き直しても同じ欄になるように）
                *p.custom_mut() = CustomLens {
                    r1: 0.0,
                    r2: 0.0,
                    t: 3.0,
                    ..CustomLens::default()
                };
            }
            ElemKind::Mirror => {
                p.mirror_mut();
                p.tilt = [45.0, 0.0, 0.0];
                p.semi = 12.7;
                p.air = 20.0;
            }
            ElemKind::Zmx => {
                p.zmx_mut();
            }
            ElemKind::Surfaces => {
                p.surfs = vec![SurfRow::default()];
            }
            ElemKind::ZmxRange => {
                // .zmx の絞りをそのまま使う（範囲に絞りが無ければ外す）
                p.stop_front = true;
                p.air = 20.0;
                p.zmx_mut();
            }
            ElemKind::Stop => {
                p.semi = 2.5;
                p.air = 2.0;
            }
            ElemKind::Splitter => {
                p.air = 10.0;
                p.bs_mut().glass = "N-BK7".into();
            }
            ElemKind::Aperture => {
                p.semi = 5.0;
                p.air = 10.0;
                p.ap_mut();
            }
            _ => {}
        }
        p
    }

    /// 一覧・図に出す名前
    pub fn label(&self) -> String {
        match self.kind {
            ElemKind::Catalog => format!("{} {}", self.vendor, self.part),
            ElemKind::Zmx => {
                let f = std::path::Path::new(&self.path)
                    .file_name()
                    .map(|x| x.to_string_lossy().into_owned())
                    .unwrap_or_default();
                format!("{f} #{}", self.zmx().lens)
            }
            // カタログの鏡・BS は型番
            ElemKind::Mirror | ElemKind::Splitter if !self.part.is_empty() => {
                format!("{} {}", self.vendor, self.part)
            }
            ElemKind::Aperture => self.ap().shape.label().to_string(),
            ElemKind::Raw => self.raw_label(),
            ElemKind::ZmxRange => {
                let f = std::path::Path::new(&self.path)
                    .file_name()
                    .map(|x| x.to_string_lossy().into_owned())
                    .unwrap_or_default();
                match self.zmx().range {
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

    /// 開口・遮蔽の面の開口（project の SurfAperture）
    fn aperture(&self) -> Value {
        let [dx, dy] = self.decenter;
        match self.ap().shape {
            ApShape::Circle => json!({
                "type": "circular", "min": self.ap().min.max(0.0), "max": self.semi, "dx": dx, "dy": dy,
            }),
            ApShape::Rect => json!({
                "type": "rect", "hx": self.ap().half[0], "hy": self.ap().half[1], "dx": dx, "dy": dy,
            }),
            ApShape::Ellipse => json!({
                "type": "ellipse", "hx": self.ap().half[0], "hy": self.ap().half[1], "dx": dx, "dy": dy,
            }),
            ApShape::Obscuration => json!({
                "type": "obscuration", "min": self.ap().min.max(0.0), "max": self.semi, "dx": dx, "dy": dy,
            }),
            ApShape::Spider => json!({
                "type": "spider", "width": self.ap().spider_width.max(0.0), "arms": self.ap().spider_arms.max(1),
                "dx": dx, "dy": dy,
            }),
        }
    }

    /// 開口・遮蔽の、図の縦の広がり（光軸から）。外の縁
    pub fn ap_extent(&self) -> f64 {
        let h = match self.ap().shape {
            ApShape::Rect | ApShape::Ellipse => self.ap().half[0].hypot(self.ap().half[1]),
            // スパイダーの腕は無限に伸びるので、図では半径（semi）まで
            ApShape::Circle | ApShape::Obscuration | ApShape::Spider => self.semi,
        };
        h + self.decenter[0].hypot(self.decenter[1])
    }

    fn place(&self, b: &mut Value) {
        if self.decenter != [0.0; 2] {
            b["decenter"] = json!(self.decenter);
        }
        if self.tilt != [0.0; 3] {
            b["tilt"] = json!(self.tilt);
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
        let mut b = match self.kind {
            ElemKind::Raw => return self.raw_block(id),
            // lensbench 形式のカタログの玉（ユーザーカタログの項目）
            ElemKind::Catalog if !self.path.is_empty() => json!({
                "type": "user", "id": id, "catalog": self.path, "item": self.part,
            }),
            ElemKind::Catalog => json!({
                "type": "lens", "id": id,
                "source": { "vendor": self.vendor, "part": self.part },
            }),
            ElemKind::Zmx => {
                let mut b = json!({
                    "type": "lens", "id": id,
                    "source": { "zmx": self.path, "lens": self.zmx().lens.max(1) },
                });
                if self.zmx().config > 1 {
                    b["source"]["config"] = json!(self.zmx().config);
                }
                b
            }
            ElemKind::Lens if self.surfs.len() >= 2 => {
                let n = self.surfs.len();
                let rows: Vec<Value> = self
                    .surfs
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        // 玉の中の面は欄の面か座標ブレーク（Jones などは玉の中に書かない）
                        let kind = match r.kind {
                            SurfKind::Coordbrk => SurfKind::Coordbrk,
                            _ => SurfKind::Standard,
                        };
                        let mut v = SurfRow { kind, ..r.clone() }.json();
                        // 最後の面の後は空気（間隔は要素の後の空気）
                        if i + 1 == n {
                            v.as_object_mut()
                                .map(|o| (o.remove("glass"), o.remove("t")));
                        }
                        v
                    })
                    .collect();
                json!({ "type": "lens", "id": id, "source": { "surfaces": rows } })
            }
            ElemKind::Surfaces => json!({
                "type": "surfaces", "id": id,
                "surfaces": self.surfs.iter().map(SurfRow::json).collect::<Vec<_>>(),
            }),
            ElemKind::ZmxRange => {
                let mut b = json!({ "type": "zmx", "id": id, "path": self.path });
                if self.zmx().range[0] > 0 {
                    b["from"] = json!(self.zmx().range[0]);
                }
                if self.zmx().range[1] > 0 {
                    b["to"] = json!(self.zmx().range[1]);
                }
                if self.zmx().config > 1 {
                    b["config"] = json!(self.zmx().config);
                }
                if !self.is_stop() {
                    b["stop"] = json!(false);
                }
                let gs: Vec<Value> = self.zmx().zgroups.iter().filter_map(ZGroup::json).collect();
                if !gs.is_empty() {
                    b["groups"] = Value::Array(gs);
                }
                b
            }
            ElemKind::Lens | ElemKind::Plate => {
                let c = self.custom();
                let (r1, r2) = if self.kind == ElemKind::Plate {
                    (0.0, 0.0)
                } else {
                    (c.r1, c.r2)
                };
                json!({
                    "type": "lens", "id": id,
                    "source": { "surfaces": [
                        { "radius": Self::radius(r1), "t": c.t, "glass": c.glass,
                          "semi": semi_json(self.semi, c.semi_auto) },
                        { "radius": Self::radius(r2), "semi": semi_json(self.semi, c.semi_auto) },
                    ] },
                })
            }
            ElemKind::Mirror => match self.mirror_row() {
                Some(r) => json!({
                    "type": "mirror", "id": id, "tilt": [self.tilt[0], self.tilt[1]], "row": r,
                }),
                None => json!({
                    "type": "mirror", "id": id, "radius": Self::radius(self.mirror().radius),
                    "conic": self.mirror().conic, "tilt": [self.tilt[0], self.tilt[1]], "semi": self.semi,
                }),
            },
            ElemKind::Stop => json!({ "type": "stop", "id": id, "semi": self.semi }),
            ElemKind::Aperture => json!({
                "type": "surfaces", "id": id,
                "surfaces": [{ "t": 0.0, "semi": self.ap_extent(), "aperture": self.aperture() }],
            }),
            ElemKind::Splitter => self.splitter_block(id),
        };
        if self.kind == ElemKind::Mirror {
            if !self.coat.trim().is_empty() && self.mirror_row().is_none() {
                b["coat"] = json!(self.coat.trim());
            }
            if self.mirror().back {
                b["back"] = json!(true);
            }
        }
        // カタログの BS の、欄の無い項目（組合せの欄のある項目は欄の値のまま）
        if self.kind == ElemKind::Splitter {
            if let (Some(m), Some(o)) = (self.extra.as_object(), b.as_object_mut()) {
                for (k, v) in m {
                    if !o.contains_key(k) {
                        o.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        // 玉の反転・前面の絞り（ユーザーカタログの項目は群として入るので無い）
        let lens = matches!(
            self.kind,
            ElemKind::Catalog | ElemKind::Zmx | ElemKind::Lens | ElemKind::Plate
        );
        if lens && !(self.kind == ElemKind::Catalog && !self.path.is_empty()) {
            if self.reversed {
                b["reversed"] = json!(true);
            }
            if self.stop_front {
                b["stop"] = json!(true);
            }
        }
        // 置き方（鏡は傾きを本体に、絞り・開口は置き方を持たない）
        if lens
            || matches!(
                self.kind,
                ElemKind::Splitter | ElemKind::Surfaces | ElemKind::ZmxRange
            )
        {
            self.place(&mut b);
        }
        // ON/OFF
        if self.kind.has_on() {
            if !self.on {
                b["on"] = json!(false);
            }
            if self.off_air && self.kind.has_off_mode() {
                b["off"] = json!("air");
            }
        }
        b
    }

    /// 自作の玉の面の表（2 面の単玉なら r1・r2・t・glass から作る）
    pub fn lens_rows(&self) -> Vec<SurfRow> {
        if self.surfs.len() >= 2 {
            return self.surfs.clone();
        }
        vec![
            SurfRow {
                radius: self.custom().r1,
                t: self.custom().t,
                glass: self.custom().glass.clone(),
                semi: self.semi,
                semi_auto: self.custom().semi_auto,
                ..Default::default()
            },
            SurfRow {
                radius: self.custom().r2,
                semi: self.semi,
                semi_auto: self.custom().semi_auto,
                ..Default::default()
            },
        ]
    }

    /// 状態ごとに偏心・傾きを変えられる要素か（置き方を持つ要素と鏡）
    pub fn has_state_place(&self) -> bool {
        place_fields(self.kind) || self.kind == ElemKind::Mirror
    }

    /// 状態 st での偏心・傾き
    pub fn place_in(&self, st: Option<&str>) -> StatePlace {
        st.and_then(|n| self.state_place.get(n).copied())
            .filter(|_| self.has_state_place())
            .unwrap_or(StatePlace {
                decenter: self.decenter,
                tilt: self.tilt,
            })
    }

    /// 状態 st で変える偏心・傾き（状態なら状態の値を作る）
    pub fn place_mut(&mut self, st: Option<&str>) -> (&mut [f64; 2], &mut [f64; 3]) {
        match st {
            Some(n) if self.has_state_place() => {
                let base = StatePlace {
                    decenter: self.decenter,
                    tilt: self.tilt,
                };
                let e = self.state_place.entry(n.to_string()).or_insert(base);
                (&mut e.decenter, &mut e.tilt)
            }
            _ => (&mut self.decenter, &mut self.tilt),
        }
    }

    /// .zmx の取り込みの、状態 st でのマルチコンフィグの番号
    pub fn config_in(&self, st: Option<&str>) -> usize {
        st.and_then(|n| self.zmx().state_config.get(n).copied())
            .unwrap_or(self.zmx().config)
    }

    /// 状態 st で変える後の空気（状態なら状態の値を作る）
    pub fn air_mut(&mut self, st: Option<&str>) -> &mut f64 {
        match st {
            Some(n) => self.state_air.entry(n.to_string()).or_insert(self.air),
            None => &mut self.air,
        }
    }
}

/// 状態ごとの偏心 [mm]・傾き [deg]（[`Pick::state_place`]）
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
    pub picks: Vec<Pick>,
    /// 置く機構部品
    pub mechanics: Vec<MechPick>,
    /// 開口の種類
    pub aperture: ApertureKind,
    /// 開口の値（F 値・NA など。EPD・Float では使わない）
    pub ap_value: f64,
    /// 絞りの径 [mm]。開口が EPD なら入射瞳径。絞りの要素が無ければ、絞りは最初の要素の前
    pub epd: f64,
    /// 絞りから最初の要素まで [mm]
    pub stop_gap: f64,
    /// 視野の種類
    pub field_kind: FieldKind,
    /// 条件で定める視野の条件
    pub field_solve: FieldSolve,
    /// 視野（x, y と重み）
    pub fields: Vec<FieldPt>,
    /// 波長 [µm] と重み
    pub waves: Vec<WavePt>,
    /// 主波長（1 始まり）
    pub primary: usize,
    /// 物体面から最初の要素（前の絞り）まで [mm]。None なら無限遠
    pub object_distance: Option<f64>,
    /// 物体側テレセントリック（物体が有限のときだけ）
    pub telecentric: bool,
    pub aiming: Aiming,
    /// アフォーカル像空間の角度の単位（ur・mr・rr・as・am・dg）。None ならアフォーカルにしない
    pub afocal: Option<String>,
    /// 浮動開口（半直径を固定した面）の外の光線をけるか（プロジェクトの floating_clip）。既定（ける）は書かない
    #[serde(skip_serializing_if = "Clone::clone")]
    pub floating_clip: bool,
    /// 機構部品の穴の外に出た光線を解析でもけるか（プロジェクトの mech_clip）。既定（ける）は書かない
    #[serde(skip_serializing_if = "Clone::clone")]
    pub mech_clip: bool,
    /// BS を通る順の透過 T・反射 R の並び（プロジェクトの path。足りない文字は BS の既定の口）
    pub path: String,
    /// 硝材カタログ（AGF の名前、前ほど優先。プロジェクトの glass_catalogs）
    pub glass_catalogs: Vec<String>,
    /// 状態の名前（プロジェクトの states。要素ごとの値は Pick の state_on・state_air）
    pub states: Vec<String>,
    /// 今の状態（None は基本）
    pub state: Option<String>,
    /// 状態ごとの系の値（開口・視野・波長・物体距離など）。状態で変えた値だけを持ち、ほかは基本の値に従う
    pub state_sys: BTreeMap<String, crate::sysset::SysDiff>,
    /// 状態ごとの BS の経路（無ければ path）
    pub state_path: BTreeMap<String, String>,
    /// 状態ごとの、欄の無い系の値（温度・気圧、GLRS、像面など。プロジェクトの状態の project の項目をそのまま）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub state_more: BTreeMap<String, serde_json::Map<String, Value>>,
    /// 多重構成のピックアップ（要素の行でないもの。要素の行は [`Pick::mc_picks`]）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mc_picks: Vec<McPick>,
    /// 多重構成の表のコメント行（OpticStudio の MCOM。プロジェクトの `gui.view.mc_comments` に保存）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mc_comments: Vec<McComment>,
    /// 多重構成の表で並べ替えた組合せの行の順位（要素の行は [`Pick::mc_rank`]。`gui.view.mc_order` に保存）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mc_rank: BTreeMap<String, u32>,
    /// 膜（フィルタ）の定義（プロジェクトの coatings）
    pub coatings: BTreeMap<String, lensbench_project::filter::CoatSpec>,
    /// 膜ファイル（プロジェクトの `coating_file`。.zmx を分けたときはその膜ファイル）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coating_file: Option<String>,
    /// ZPL のマクロ（プロジェクトの `macros`。.zmx を分けたときはそのソルブのマクロ。名前と文の JSON のまま持つ）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<Value>,
    /// 群の役割・移動（名前は要素の group）
    pub groups: Vec<GroupDef>,
    /// 最後に置く検出器（拡張の検出器のブロック、[`crate::ext::Detector`]）
    pub detector: Option<DetectorPick>,
    /// 最初の要素の前の空気（前の絞りが無いとき。開いたプロジェクトの先頭の空気、往路を戻る鏡は復路でも通る）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lead_air: Option<f64>,
    /// 欄に出さない系の値（視野の正規化・GLRS・温度と気圧）
    #[serde(skip_serializing_if = "SysExtra::is_empty")]
    pub extra: SysExtra,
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
    /// 状態ごとの移動
    pub state_shift: BTreeMap<String, f64>,
}

impl Default for Combo {
    fn default() -> Self {
        Combo {
            name: tr("Catalog lens combination").into(),
            picks: Vec::new(),
            mechanics: Vec::new(),
            aperture: ApertureKind::Epd,
            ap_value: 0.0,
            epd: 5.0,
            stop_gap: 2.0,
            field_kind: FieldKind::Angle,
            field_solve: FieldSolve::default(),
            fields: [0.0, 1.0, 2.0].map(FieldPt::y).to_vec(),
            waves: [0.4861327, 0.5875618, 0.6562725].map(WavePt::um).to_vec(),
            primary: 2,
            object_distance: None,
            telecentric: false,
            aiming: Aiming::Off,
            afocal: None,
            floating_clip: true,
            mech_clip: true,
            path: String::new(),
            glass_catalogs: vec!["SCHOTT".into()],
            states: Vec::new(),
            state: None,
            state_sys: BTreeMap::new(),
            state_path: BTreeMap::new(),
            state_more: BTreeMap::new(),
            mc_picks: Vec::new(),
            mc_comments: Vec::new(),
            mc_rank: BTreeMap::new(),
            coatings: BTreeMap::new(),
            coating_file: None,
            macros: Vec::new(),
            groups: Vec::new(),
            detector: None,
            lead_air: None,
            extra: SysExtra::default(),
        }
    }
}

impl Combo {
    /// 要素の数（分岐の先も）・状態の数・面の上書きの数（消す操作の後に「Ctrl+Z で戻す」を出す）
    pub fn census(&self) -> [usize; 3] {
        fn walk(ps: &[Pick], n: &mut [usize; 3]) {
            for p in ps {
                n[0] += 1;
                n[2] += p.edits.len() + p.ops.len();
                for b in &p.ports {
                    walk(&b.picks, n);
                }
            }
        }
        let mut n = [0, self.states.len(), 0];
        walk(&self.picks, &mut n);
        n
    }

    /// 面の並びが変わった要素（分岐の先も）の面の上書きを外す。外した数
    pub fn drop_stale_edits(&mut self) -> usize {
        fn walk(ps: &mut [Pick]) -> usize {
            let mut n = 0;
            for p in ps {
                n += p.drop_stale_edits();
                for b in p.ports.iter_mut() {
                    n += walk(&mut b.picks);
                }
            }
            n
        }
        walk(&mut self.picks)
    }

    /// 要素（分岐の先も）の .zmx のファイルのパスを f で変える（設定の相対パス）
    pub fn map_paths(&mut self, f: &impl Fn(&str) -> String) {
        fn walk(ps: &mut [Pick], f: &impl Fn(&str) -> String) {
            for p in ps {
                if !p.path.is_empty() {
                    p.path = f(&p.path);
                }
                for b in p.ports.iter_mut() {
                    walk(&mut b.picks, f);
                }
            }
        }
        walk(&mut self.picks, f);
        // 機構部品のカタログ
        for m in &mut self.mechanics {
            if !m.catalog.is_empty() {
                m.catalog = f(&m.catalog);
            }
        }
    }

    /// 前に絞りを置くか（絞りの要素が分岐の先にも無いとき）
    pub fn lead_stop(&self) -> bool {
        // 絞りの要素も、絞りにした面（[`Combo::stop_face`]）も無い。経路を作るたびに呼ぶので木を 1 回だけ回す
        let mut any = false;
        self.each_pick(&mut |p| {
            any |= p.is_stop() || p.ops.iter().any(|o| o.stop_index().is_some());
        });
        !any
    }

    /// 絞りにした要素の面（要素の場所、要素の面の番号）
    pub fn stop_face(&self) -> Option<(Loc, usize)> {
        self.all().into_iter().find_map(|l| {
            let i = self.get(&l)?.ops.iter().find_map(SurfaceOp::stop_index)?;
            Some((l.clone(), i))
        })
    }

    /// 絞りを場所 loc の要素の面 i に（None なら要素の面の絞りをやめる）
    pub fn set_stop_face(&mut self, at: Option<(Loc, usize)>) {
        for l in self.all() {
            if let Some(p) = self.get_mut(&l) {
                p.ops.retain(|o| !matches!(o, SurfaceOp::SetStop(_)));
                // 玉の前面の絞りも面の絞りに置き換える
                if at.is_some() {
                    p.stop_front = false;
                }
            }
        }
        if let Some((l, i)) = at {
            if let Some(p) = self.get_mut(&l) {
                p.ops.push(SurfaceOp::SetStop(StopOp {
                    surface: BlockRef::Sys(Ref::Index(i)),
                }));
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
        if self.lead_stop() {
            blocks.push(json!({ "type": "stop", "semi": self.epd / 2.0 }));
            blocks.push(json!({ "type": "air", "t": self.stop_gap }));
        } else if let Some(t) = self.lead_air {
            blocks.push(json!({ "type": "air", "t": t }));
        }
        let grouped = self.blocks(&mut blocks);
        // 状態
        let mut states: Vec<(String, serde_json::Map<String, Value>)> = self
            .states
            .iter()
            .map(|n| (n.clone(), serde_json::Map::new()))
            .collect();
        for (loc, id) in self.ids_all() {
            let Some(p) = self.get(&loc) else { continue };
            let faces = (self.has_state_stop() || !p.state_edits.is_empty())
                && crate::combo_tree::block_has_faces(&p.block(&id));
            for (n, set) in states.iter_mut() {
                if let Some(&on) = p.state_on.get(n).filter(|_| p.kind.has_on()) {
                    set.insert(id.clone(), json!({ "on": on }));
                }
                if let Some(&k) = p
                    .zmx()
                    .state_config
                    .get(n)
                    .filter(|_| p.kind == ElemKind::ZmxRange)
                {
                    let e = set.entry(id.clone()).or_insert_with(|| json!({}));
                    e["config"] = json!(k);
                }
                if let (Some(&t), Some(a)) = (p.state_air.get(n), p.air_name(&id)) {
                    set.insert(a, json!({ "t": t }));
                }
                if faces {
                    self.state_faces(p, n, &id, set);
                }
                if let Some(pl) = p.state_place.get(n).filter(|_| p.has_state_place()) {
                    let e = set.entry(id.clone()).or_insert_with(|| json!({}));
                    if p.kind == ElemKind::Mirror {
                        e["tilt"] = json!([pl.tilt[0], pl.tilt[1]]);
                    } else {
                        e["decenter"] = json!(pl.decenter);
                        e["tilt"] = json!(pl.tilt);
                    }
                }
            }
        }
        for g in self
            .all()
            .iter()
            .filter_map(|l| self.get(l))
            .flat_map(|p| &p.zmx().zgroups)
        {
            for (n, set) in states.iter_mut() {
                if let Some(m) = g.state_set(n) {
                    set.insert(g.key().to_string(), Value::Object(m));
                }
            }
        }
        // 群の移動。群のブロックにした名前だけ（要素から外した群・要素の名前と同じ名前は書かない）
        for d in self.groups.iter().filter(|d| grouped.contains(&d.name)) {
            for (n, set) in states.iter_mut() {
                if let Some(&x) = d.state_shift.get(n) {
                    set.insert(d.name.clone(), json!({ "shift": x }));
                }
            }
        }
        // 検出器は最後のブロック（前の空気が検出器までの距離）
        if let Some(d) = &self.detector {
            if let Ok(b) = d.block() {
                blocks.push(b);
            }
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
            .path
            .chars()
            .map(|c| c.to_ascii_uppercase())
            .filter(|c| matches!(c, 'T' | 'R'))
            .collect();
        if !path.is_empty() {
            v["path"] = json!(path);
        }
        if !self.mechanics.is_empty() {
            v["mechanics"] = Value::Array(self.mechanics.iter().map(MechPick::json).collect());
        }
        if !self.coatings.is_empty() {
            v["coatings"] = serde_json::to_value(&self.coatings).unwrap_or_default();
        }
        if let Some(f) = &self.coating_file {
            v["coating_file"] = json!(f);
        }
        if !self.macros.is_empty() {
            v["macros"] = Value::Array(self.macros.clone());
        }
        if !states.is_empty() {
            v["states"] = Value::Array(
                states
                    .into_iter()
                    .map(|(name, set)| {
                        let pr = self.state_project(&name);
                        if pr.is_empty() {
                            json!({ "name": name, "set": set })
                        } else {
                            json!({ "name": name, "set": set, "project": pr })
                        }
                    })
                    .collect(),
            );
        }
        v
    }

    /// 今の状態（名前が states にあるときだけ）
    pub fn active_state(&self) -> Option<&str> {
        self.state
            .as_deref()
            .filter(|n| self.states.iter().any(|s| s == n))
    }

    /// 要素と系の玉の対応に使う id（今の状態で OFF の要素は空。[`LayoutData::spans_for`]）
    pub fn span_ids(&self) -> Vec<String> {
        let st = self.active_state();
        self.ids()
            .into_iter()
            .zip(self.chain_view().picks)
            .map(|(id, p)| if p.on_in(st) { id } else { String::new() })
            .collect()
    }

    /// 経路に沿った要素 k を光軸に沿って d [mm] 動かす（前の間隔を d 増やし、後の間隔を d 減らす）
    pub fn shift(&mut self, k: usize, d: f64) {
        let Some(s) = self.chain().get(k).cloned() else {
            return;
        };
        if let Some(g) = &s.before {
            if let Some(v) = self.gap(g) {
                *v = if *g == Gap::Stop {
                    (*v + d).max(0.0)
                } else {
                    *v + d
                };
            }
        }
        if let Some(v) = s.after.as_ref().and_then(|g| self.gap(g)) {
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
