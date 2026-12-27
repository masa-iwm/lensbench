//! ユーザーカタログと機構部品の形、カタログのファイル（gzip を含む）の読み

use super::*;
pub use lensbench_core::mech::SeatKind;
use lensbench_core::LockExt;
/// ユーザーカタログ（JSON）: 名前 → 保存した玉・ブロックの並び
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UserCatalog {
    /// カタログの書式の版（省略は 1）
    #[serde(default = "one")]
    pub version: usize,
    /// カタログブラウザに出すメーカー（空ならファイルのあるフォルダの名前）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub vendor: String,
    /// 品の並び（名前 → 品）
    #[serde(default)]
    pub items: BTreeMap<String, UserItem>,
    /// 品の url が無いときの製品ページ（`{part}` を型番に置き換える）。同じメーカーのほかのカタログ（ZMF・.zmx）の品にも当てる
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url_template: String,
    /// 品の名前で `/` の代わりに使っている字（`_` なら品 `LMR1_M` の注文の型番は `LMR1/M`）。部品表の型番を注文の型番に戻す。
    /// 空なら名前がそのまま型番
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub slash: String,
    /// 同じメーカーのほかのカタログの品へ足す仕様・リンク: 型番のパターン（`*`・`?`）→ 中身
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overlay: BTreeMap<String, catalog_spec::Overlay>,
    /// カタログの品が使う膜（名前 → フィルタの透過特性・表）。品の面の `coat` に名前を書く
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub coatings: BTreeMap<String, filter::CoatSpec>,
    /// 品の面の膜の名前（プリズム・BS の `coat`・`ar`・`faces`、鏡の面の `coating`）を引く膜ファイル（COATING.DAT の形）。
    /// このカタログのファイルのフォルダからの相対パス。品を置いたプロジェクトに膜ファイル（プロジェクトの `coating_file`、
    /// 取り込んだ .zmx の膜ファイル）が無ければ、展開した系の膜ファイルになる。あって品の膜がそこに無ければ注意
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub coating_file: String,
    /// カメラの品が使うセンサ（センサの型番 → 画素・画素数・フィルタ・量子効率と出どころ）。品の `camera.sensor_model`
    /// に名前を書く。同じセンサの機種違いは量子効率を写さずにここを引く
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sensors: BTreeMap<String, crate::device_item::SensorSpec>,
}

impl Default for UserCatalog {
    fn default() -> Self {
        UserCatalog {
            version: 1,
            vendor: String::new(),
            items: BTreeMap::new(),
            url_template: String::new(),
            slash: String::new(),
            overlay: BTreeMap::new(),
            coatings: BTreeMap::new(),
            coating_file: String::new(),
            sensors: BTreeMap::new(),
        }
    }
}

/// ユーザーカタログの項目。中身（光学の面・機構部品・未完）は [`ItemBody`] の 1 つで、意味のない欄の組み合わせは
/// 読むときに誤り。JSON は欄を平たく並べる（[`RawItem`]）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(try_from = "RawItem", into = "RawItem")]
pub struct UserItem {
    pub description: String,
    /// 項目の玉のガラスのカタログ（使うときに足す）
    pub glass_catalogs: Vec<String>,
    /// 中身
    pub body: ItemBody,
    /// 品の種類（一覧の分類。省略時はブロックから: 鏡・BS のブロック 1 つならそれ、ほかは玉）
    pub kind: Option<catalog_spec::ItemKind>,
    /// 製品ページ
    pub url: String,
    /// CAD データ（STEP・図面）の公式 URL
    pub cad: CadLinks,
    /// 仕様（名前 → 数・[下限, 上限]・文字列。名前の決まったものは `catalog_spec::SPEC_NAMES`）
    pub specs: BTreeMap<String, serde_json::Value>,
    pub tags: Vec<String>,
    /// 仕様の出典（資料・ページ）
    pub source: String,
    /// 仕様を確かめた日（YYYY-MM-DD）
    pub checked: String,
    /// 品の名前（一覧のページの見出しなど）
    pub title: String,
    /// データを作ったときのメモ（読めなかった欄など）
    pub notes: Vec<String>,
    /// 膜のモデルの無い、品の膜（[`RawItem::unmodeled_coating`]）
    pub unmodeled_coating: String,
}

/// 品の中身
#[derive(Debug, Clone)]
pub enum ItemBody {
    /// 光学の面（空なら面の無い光学の品）。枠付きの品（マウント済みのフィルタなど）は枠も
    Optic {
        blocks: Vec<Block>,
        frame: Option<Frame>,
    },
    /// 機構部品の寸法
    Mech(MechSpec),
    /// 未完の品（足りない値 `thickness`・`diameter`）。配置できず、品ページの仕様表か STEP で補ってから使う
    /// （[`catalog_fill`]）
    Incomplete { missing: Vec<String> },
    /// カメラ（ブロックとしては置かない）
    Camera(crate::device_item::CameraItem),
    /// 光源（ブロックとしては置かない）
    Light(crate::device_item::LightItem),
    /// ステージ（ブロックとしては置かない。プロジェクトの `ranges` が引く）
    Stage(crate::device_item::StageItem),
}

impl Default for ItemBody {
    fn default() -> Self {
        ItemBody::Optic {
            blocks: Vec::new(),
            frame: None,
        }
    }
}

/// 枠付きの品の枠
#[derive(Debug, Clone)]
pub struct Frame {
    /// 枠の寸法。z は枠の端から光の進む向きで、`holds.seat_z` にガラスの前面の位置を書く。プロジェクトに置くと、
    /// ガラスの最初の面に機構部品として付く（ケラレ・当たりの確認と描画）
    pub spec: MechSpec,
    /// 枠の向き: false なら光は枠の z の小さい端から入り、true なら大きい端から入る（STEP から測った枠は STEP の
    /// 座標の向きなので、図面の矢印などで決める）
    pub reversed: bool,
}

/// ユーザーカタログの項目（JSON の形）。光学の面（blocks、枠付きなら frame も）・機構部品（mech）・未完（missing）の
/// どれか 1 つで、意味のない組み合わせは読むときに誤り（[`UserItem`] に直す）
#[derive(Debug, Clone, Serialize, Deserialize, Default, JsonSchema)]
#[schemars(rename = "UserItem")]
pub struct RawItem {
    /// 品の説明
    #[serde(default)]
    pub description: String,
    /// 項目の玉のガラスのカタログ（使うときに足す）
    #[serde(default)]
    pub glass_catalogs: Vec<String>,
    /// 光学の面（機構部品は空）
    #[serde(default)]
    pub blocks: Vec<Block>,
    /// 機構部品の寸法
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mech: Option<MechSpec>,
    /// 枠付きの品（マウント済みのフィルタなど）の枠。`blocks` はガラスだけで、枠は z を枠の端から光の進む
    /// 向きに書き、`holds.seat_z` にガラスの前面の位置を書く。プロジェクトに置くと、ガラスの最初の面に
    /// 機構部品として付く（ケラレ・当たりの確認と描画）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<MechSpec>,
    /// 枠の向き: false なら光は枠の z の小さい端から入り、true なら大きい端から入る（STEP から測った枠は STEP の
    /// 座標の向きなので、図面の矢印などで決める）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub frame_reversed: bool,
    /// 品の種類（一覧の分類。省略時はブロックから: 鏡・BS のブロック 1 つならそれ、ほかは玉）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<catalog_spec::ItemKind>,
    /// 製品ページ
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// CAD データ（STEP・図面）の公式 URL
    #[serde(default, skip_serializing_if = "CadLinks::is_empty")]
    pub cad: CadLinks,
    /// 仕様（名前 → 数・[下限, 上限]・文字列。名前の決まったものは `catalog_spec::SPEC_NAMES`）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(with = "BTreeMap<String, serde_json::Value>")]
    pub specs: BTreeMap<String, serde_json::Value>,
    /// タグ
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// 仕様の出典（資料・ページ）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// 仕様を確かめた日（YYYY-MM-DD）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub checked: String,
    /// 未完の品の足りない値（`thickness`・`diameter`）。blocks の無い品で空でなければ、配置できない「未完の品」
    /// として並べ、品ページの仕様表か STEP で補ってから使う（[`catalog_fill`]）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// カメラ（センサ・測った条件ごとの値・マウント）。種類 `camera` の品だけで、面・機構の寸法と一緒には持てない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<crate::device_item::CameraItem>,
    /// 光源（スペクトル・最大の出力・出方）。種類 `source` の品だけで、面・機構の寸法と一緒には持てない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<crate::device_item::LightItem>,
    /// ステージ（動き・ストローク・分解能）。種類 `stage` の品だけで、面・機構の寸法と一緒には持てない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<crate::device_item::StageItem>,
    /// 品の名前（一覧のページの見出しなど）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// データを作ったときのメモ（読めなかった欄など）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// 膜のモデル（膜ファイルの名前）の無い、品の膜（仕様の文字。誘電体の鏡・合う定義の無い帯域の AR など）。
    /// その面は膜なしで計算し、品を置くと展開の注意に出る（光量・偏光・ゴーストの結果がその面で実物と違う）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unmodeled_coating: String,
}

impl TryFrom<RawItem> for UserItem {
    type Error = String;
    /// 意味のない組み合わせ（面と機構の寸法の両方、面の無い枠、枠の無い `frame_reversed`、面か機構の寸法のある品の
    /// `missing`）は誤り。どれも無い品は面の無い光学の品
    fn try_from(r: RawItem) -> Result<Self, String> {
        let bad = |m: &str| Err(m.to_string());
        if r.frame_reversed && r.frame.is_none() {
            return bad("frame_reversed without a frame");
        }
        let device = match (r.camera, r.light, r.stage) {
            (Some(c), None, None) => Some((ItemBody::Camera(c), catalog_spec::ItemKind::Camera)),
            (None, Some(l), None) => Some((ItemBody::Light(l), catalog_spec::ItemKind::Source)),
            (None, None, Some(s)) => Some((ItemBody::Stage(s), catalog_spec::ItemKind::Stage)),
            (None, None, None) => None,
            _ => return bad("more than one of a camera, a light source and a stage"),
        };
        if let Some((_, k)) = &device {
            if !r.blocks.is_empty()
                || r.mech.is_some()
                || r.frame.is_some()
                || !r.missing.is_empty()
            {
                return bad(
                    "a camera, light source or stage with surfaces, mechanism dimensions, a frame or missing values",
                );
            }
            if r.kind.is_some_and(|x| x != *k) {
                return Err(format!(
                    "kind {} for a {}",
                    r.kind.map_or("", |x| x.as_str()),
                    k.as_str()
                ));
            }
        } else if let Some(
            k @ (catalog_spec::ItemKind::Camera
            | catalog_spec::ItemKind::Source
            | catalog_spec::ItemKind::Stage),
        ) = r.kind
        {
            let field = match k {
                catalog_spec::ItemKind::Camera => "camera",
                catalog_spec::ItemKind::Source => "light",
                _ => "stage",
            };
            return Err(format!("kind {} needs {}", k.as_str(), field));
        }
        let kind = device.as_ref().map(|(_, k)| *k).or(r.kind);
        let body = if let Some((b, _)) = device {
            b
        } else {
            match (r.mech, r.blocks.is_empty()) {
                (Some(_), false) => {
                    return bad("both surfaces (blocks) and mechanism dimensions (mech)")
                }
                (Some(_), true) if r.frame.is_some() => return bad("a frame on a mechanical part"),
                (Some(_), true) if !r.missing.is_empty() => {
                    return bad("missing values on a mechanical part")
                }
                (Some(m), true) => ItemBody::Mech(m),
                (None, false) if !r.missing.is_empty() => {
                    return bad("missing values on an item with surfaces")
                }
                (None, true) if r.frame.is_some() => {
                    return bad("a frame without surfaces (blocks)")
                }
                (None, true) if !r.missing.is_empty() => {
                    ItemBody::Incomplete { missing: r.missing }
                }
                (None, _) => ItemBody::Optic {
                    blocks: r.blocks,
                    frame: r.frame.map(|spec| Frame {
                        spec,
                        reversed: r.frame_reversed,
                    }),
                },
            }
        };
        Ok(UserItem {
            description: r.description,
            glass_catalogs: r.glass_catalogs,
            body,
            kind,
            url: r.url,
            cad: r.cad,
            specs: r.specs,
            tags: r.tags,
            source: r.source,
            checked: r.checked,
            title: r.title,
            notes: r.notes,
            unmodeled_coating: r.unmodeled_coating,
        })
    }
}

impl From<UserItem> for RawItem {
    fn from(u: UserItem) -> RawItem {
        let mut r = RawItem {
            description: u.description,
            glass_catalogs: u.glass_catalogs,
            kind: u.kind,
            url: u.url,
            cad: u.cad,
            specs: u.specs,
            tags: u.tags,
            source: u.source,
            checked: u.checked,
            title: u.title,
            notes: u.notes,
            unmodeled_coating: u.unmodeled_coating,
            ..Default::default()
        };
        match u.body {
            ItemBody::Optic { blocks, frame } => {
                r.blocks = blocks;
                if let Some(f) = frame {
                    (r.frame, r.frame_reversed) = (Some(f.spec), f.reversed);
                }
            }
            ItemBody::Mech(m) => r.mech = Some(m),
            ItemBody::Incomplete { missing } => r.missing = missing,
            ItemBody::Camera(c) => r.camera = Some(c),
            ItemBody::Light(l) => r.light = Some(l),
            ItemBody::Stage(st) => r.stage = Some(st),
        }
        r
    }
}

impl JsonSchema for UserItem {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        RawItem::schema_name()
    }
    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        RawItem::json_schema(g)
    }
}

impl UserItem {
    /// 光学の面 blocks の品（枠なし）
    pub fn optic(description: &str, glass_catalogs: Vec<String>, blocks: Vec<Block>) -> UserItem {
        UserItem {
            description: description.to_string(),
            glass_catalogs,
            body: ItemBody::Optic {
                blocks,
                frame: None,
            },
            ..Default::default()
        }
    }
    /// 光学の面を書き換える（機構部品・未完の品は None）
    pub fn blocks_mut(&mut self) -> Option<&mut Vec<Block>> {
        match &mut self.body {
            ItemBody::Optic { blocks, .. } => Some(blocks),
            _ => None,
        }
    }
    /// 光学の面（機構部品・未完の品は空）
    pub fn blocks(&self) -> &[Block] {
        match &self.body {
            ItemBody::Optic { blocks, .. } => blocks,
            _ => &[],
        }
    }
    /// 機構部品の寸法
    pub fn mech(&self) -> Option<&MechSpec> {
        match &self.body {
            ItemBody::Mech(m) => Some(m),
            _ => None,
        }
    }
    /// 枠付きの品の枠
    pub fn frame(&self) -> Option<&Frame> {
        match &self.body {
            ItemBody::Optic { frame, .. } => frame.as_ref(),
            _ => None,
        }
    }
    /// 未完の品の足りない値（ほかの品は空）
    pub fn missing(&self) -> &[String] {
        match &self.body {
            ItemBody::Incomplete { missing } => missing,
            _ => &[],
        }
    }
    /// カメラの品
    pub fn camera(&self) -> Option<&crate::device_item::CameraItem> {
        match &self.body {
            ItemBody::Camera(c) => Some(c),
            _ => None,
        }
    }
    /// 光源の品
    pub fn light(&self) -> Option<&crate::device_item::LightItem> {
        match &self.body {
            ItemBody::Light(l) => Some(l),
            _ => None,
        }
    }
    /// ステージの品
    pub fn stage(&self) -> Option<&crate::device_item::StageItem> {
        match &self.body {
            ItemBody::Stage(st) => Some(st),
            _ => None,
        }
    }
    /// 未完の品（足りない値があり、面も機構の寸法も無い）か
    pub fn is_incomplete(&self) -> bool {
        matches!(self.body, ItemBody::Incomplete { .. })
    }
}

/// 機構部品の穴（部品の基準面からの z の範囲と内径）
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BoreSpec {
    /// 穴の始まりの z [mm]（省略は 0）
    #[serde(default)]
    pub z0: f64,
    /// 穴の終わりの z [mm]
    pub z1: f64,
    /// 内径・クリア開口 [mm]
    pub diameter: f64,
}

/// 機構部品の寸法。z は部品の基準面（チューブの入口の端など）から光の進む向き
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
pub struct MechSpec {
    /// 光の通る穴（チューブの内径、ケージ板・マウントのクリア開口）
    #[serde(default)]
    pub bores: Vec<BoreSpec>,
    /// 長さ [mm]（外形の z の範囲 0〜length。0 なら穴の範囲）。口の外へ出たセルの穴は、この範囲の外に書いてよい
    #[serde(default)]
    pub length: f64,
    /// 外径 [mm]（ケージ板は外形の一辺）
    #[serde(default)]
    pub outer_diameter: f64,
    /// ねじ（"SM1" など）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thread: String,
    /// ケージのロッドの間隔 [mm]
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub rod_spacing: f64,
    /// 保持する素子の径 [mm] と座の z [mm]（マウント・チューブ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds: Option<HoldSpec>,
    /// z 0 の端（光の入る側）のねじ。機構部品をつなぐ（[`MechPlacement::after`]）とき、合うかを確かめる
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub front_thread: Option<ThreadEnd>,
    /// z の大きい端のねじ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_thread: Option<ThreadEnd>,
    /// 外形の形: 丸（既定、`outer_diameter` は外径）か角（`outer_diameter` は正方形の一辺。ケージ板など）。
    /// 配置図・3D・書き出しはこの簡易外形で描く
    #[serde(default, skip_serializing_if = "MechOutline::is_round")]
    pub outline: MechOutline,
    /// 光軸を折る保持（45°・直角のマウント）。この寸法（`bores`・`length`・`outer_diameter`）は入る側で、z は入る光軸に
    /// 沿う。光軸は z = `fold.z` の点で折れ、出る側の筒は [`FoldSpec::exit`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fold: Option<FoldSpec>,
    /// 素子の表が外に出て、本体が素子の裏にあるマウント（45° のミラーマウントなど）の、素子への入射角 [deg]。光は本体を
    /// 通らず素子の表で反射する。寸法の z は素子の法線に沿い、本体の表の面（素子の穴の口）が 0、奥が正。y は入射面の中で
    /// 光の進む向き。`holds.seat_z` は素子の裏が当たる穴の底で、`seat_back` を真にする。素子の表を前の縁に裏から当てる部品は
    /// `seat_back` を偽にして、`seat_z` を縁の裏の面にし、縁を座の前の穴に書く。`fold` とは一緒に書けない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incidence: Option<f64>,
    /// 素子の表が外に出たマウント（`incidence`）の、本体の裏の 2 本の脚の穴。光を分ける素子を保持して光が本体の側を通る
    /// ときにケラレに入る（表で反射するだけの光路では使わない）。書かなければ、本体の側を通る光路で確かめていない注意を出す
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rear: Option<RearBores>,
}

/// 素子の表が外に出たマウントの、本体の裏の 2 本の脚の穴（[`MechSpec::rear`]）。脚の軸は素子の法線から入射角
/// （[`MechSpec::incidence`]）だけ、入射面の中で傾く
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RearBores {
    /// 部品の y の正の側へ傾く脚。基本の置き方で、素通りした光が通る
    pub forward: LegBores,
    /// 部品の y の負の側へ傾く脚。`reversed` の置き方で、素通りした光が通る
    pub back: LegBores,
}

/// 脚の穴の並び（[`RearBores`]）。穴の軸は 1 本で、z はその軸に沿い、軸が本体の表の面（部品の z 0）と交わる点が 0、奥が正
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LegBores {
    /// 穴の軸が本体の表の面と交わる点の、部品の y [mm]（0 は素子の穴の中心）
    #[serde(default)]
    pub y: f64,
    /// 光の通る穴
    pub bores: Vec<BoreSpec>,
}

/// 光軸を折る機構部品（45° のミラーマウント・直角プリズムのマウントなど）の、折れる点と出る側の筒（[`MechSpec::fold`]）。
/// 系に置くと、保持する素子に入る光軸と出る光軸に沿う 2 つの部品（入る側と出る側、どちらも同軸の穴）になる
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoldSpec {
    /// 光軸の折れる点の z [mm]（入る側の寸法の座標）
    pub z: f64,
    /// 品の折る角 [deg]（入る光軸と出る光軸の間の角。45° のミラーマウントは 90）。系の光軸の折れる角と 0.5° より違えば注意
    pub angle: f64,
    /// 出る側の筒。z は折れる点から出る光軸に沿う
    pub exit: FoldExit,
    /// 素子が光を分ける（ダイクロイック・ビームスプリッタのキューブ）: 入る側の筒は折れる点の先へまっすぐ続き（素通りの
    /// 光の口）、系の光軸が素子で折れずに素通りしても置ける。素通りのとき、出る側の筒は保持する素子の斜めの面で
    /// 反射した向き。`reversed`（素通りの軸の向こうの口から入る）は素通りの光路だけで、横の口は反射の向きの反対の側
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub through: bool,
    /// 素子の表を受ける、表の前の縁の穴（素子の保持径より細い）。z は素子の法線に沿い、縁に当たる素子の表が 0、光の来る側が
    /// 負（z0・z1 とも 0 以下）。入る光と反射した光の両方を切る。光を分ける部品（`through`）には書けない
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lip: Vec<BoreSpec>,
}

/// 光軸を折る部品の出る側の筒（[`FoldSpec::exit`]）。外形の形は入る側と同じ
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoldExit {
    /// 光の通る穴（z は折れる点から出る光軸に沿う）
    #[serde(default)]
    pub bores: Vec<BoreSpec>,
    /// 長さ [mm]（外形の z の範囲 0〜length。0 なら穴の範囲）
    #[serde(default)]
    pub length: f64,
    /// 外径 [mm]（角の外形は一辺。0 は入る側と同じ）
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub outer_diameter: f64,
}

/// 機構部品の簡易外形の形
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MechOutline {
    /// 丸（円柱）
    #[default]
    Round,
    /// 角（正方形の柱、辺は部品の局所の x・y 軸に沿う）
    Square,
}

impl MechOutline {
    pub fn is_round(&self) -> bool {
        *self == MechOutline::Round
    }
}

/// 品の CAD データの公式 URL（メーカーの配布元）。STEP はカタログに入れず、要るときに 1 件だけ取る
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CadLinks {
    /// STEP（.step・.stp。zip に入ったものも可）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub step: String,
    /// 図面の PDF
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pdf: String,
}

impl CadLinks {
    pub fn is_empty(&self) -> bool {
        self.step.is_empty() && self.pdf.is_empty()
    }
}

/// 機構部品の端のねじ
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ThreadEnd {
    /// ねじの名前（"SM1" など）。つなぐ相手と同じ名前なら合う
    pub thread: String,
    /// オス（外側のねじ）なら true、メス（内側のねじ）なら false
    pub male: bool,
    /// ねじの長さ [mm]。オスのねじは相手のメスにこの長さだけねじ込む（部品が重なる）
    #[serde(default)]
    pub length: f64,
    /// 部品の端からねじの始まりまでの引っ込み [mm]（ケージ板のねじの穴の端が外形の端より奥にあるときなど）。
    /// つなぐとき、オスはこの分も奥へ入る
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub recess: f64,
}

/// 保持する素子
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HoldSpec {
    /// 保持する素子の径 [mm]（`max_diameter` があれば入る径の下限）
    pub diameter: f64,
    /// 素子を当てる座の z [mm]。ふつうは素子の前面の位置（`seat_back` なら後ろの面の位置）
    #[serde(default)]
    pub seat_z: f64,
    /// 座が素子の後ろの面を受ける（光の入る側の止め輪で、奥の固定の縁に押し当てる部品）。止め輪は素子の厚さに
    /// 合わせて動くので、素子の前面は `seat_z` から素子の厚さだけ前になる
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub seat_back: bool,
    /// 入る径の上限 [mm]。上下から挟むホルダー（バー型・ジョー型）のように径を選ばない部品は `diameter`〜これの
    /// 素子を挟む（素子の縁にだけ当たり、穴で切らない）。0 は径の決まった部品
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub max_diameter: f64,
    /// 座の決まり方。省略すると `fixed`（部品の形で決まった座）。`adjustable` は決まった座が無い部品（素子の両側を止め輪で
    /// 挟むなど、素子の位置を組むときに選ぶ）、`unverified` は座の位置をまだ確かめていない部品で、どちらも `seat_z` は部品の端
    /// などの仮の位置。座に合わせて置く（`seat`）と、部品と素子の z の位置がずれることがあるので、`mech-check` の `fit` が注意を出す
    #[serde(default, skip_serializing_if = "SeatKind::is_fixed")]
    pub seat_kind: SeatKind,
}

impl HoldSpec {
    /// 径を選ばず挟む部品か（[`HoldSpec::max_diameter`]）
    pub fn is_range(&self) -> bool {
        self.max_diameter > self.diameter
    }
    /// 厚さ `t` の素子の前面の z [mm]（[`HoldSpec::seat_back`] なら座から厚さだけ前）
    pub fn front_z(&self, t: f64) -> f64 {
        if self.seat_back {
            self.seat_z - t
        } else {
            self.seat_z
        }
    }
    /// 径 `d` の素子を挟めるか（挟む部品だけ。径の決まった部品は false）
    pub fn clamps(&self, d: f64) -> bool {
        self.is_range() && d >= self.diameter - 1e-6 && d <= self.max_diameter + 1e-6
    }
}

pub(crate) fn is_zero_f64(v: &f64) -> bool {
    *v == 0.0
}

impl MechSpec {
    /// 光の進む向きを逆にした寸法（z を長さから引く）。素子の前面を受ける座は、逆にすると後ろの面を受ける座になる
    /// （[`HoldSpec::seat_back`] を入れ替える。置くときに素子の厚みと面の形で前面を決める）
    pub fn flipped(&self) -> MechSpec {
        let len = if self.length > 0.0 {
            self.length
        } else {
            self.bores.iter().map(|b| b.z1).fold(0.0, f64::max)
        };
        let mut bores: Vec<BoreSpec> = self
            .bores
            .iter()
            .map(|b| BoreSpec {
                z0: len - b.z1,
                z1: len - b.z0,
                diameter: b.diameter,
            })
            .collect();
        bores.sort_by(|a, b| a.z0.total_cmp(&b.z0));
        MechSpec {
            bores,
            holds: self.holds.map(|h| HoldSpec {
                seat_z: len - h.seat_z,
                seat_back: !h.seat_back,
                ..h
            }),
            front_thread: self.back_thread.clone(),
            back_thread: self.front_thread.clone(),
            ..self.clone()
        }
    }

    pub fn validate(&self) -> lensbench_core::Result<()> {
        for (k, b) in self.bores.iter().enumerate() {
            if !(b.diameter > 0.0 && b.diameter.is_finite()) {
                return Err(
                    format!("mechanism bore {}: inner diameter {}", k + 1, b.diameter).into(),
                );
            }
            if !(b.z0.is_finite() && b.z1.is_finite() && b.z1 >= b.z0) {
                return Err(
                    format!("mechanism bore {}: z range {} to {}", k + 1, b.z0, b.z1).into(),
                );
            }
        }
        if !(self.length >= 0.0 && self.outer_diameter >= 0.0) {
            return Err("negative mechanism length or outer diameter".into());
        }
        if let Some(a) = self.incidence {
            if !(a > 0.0 && a < 90.0) {
                return Err(
                    format!("mechanism incidence: angle {a} (between 0 and 90 deg)").into(),
                );
            }
            if self.fold.is_some() {
                return Err("a mechanism can't have both fold and incidence".into());
            }
            // 座が表の側なら、座で終わる、素子より細い縁が要る
            let lip = |h: &HoldSpec| {
                let front = |b: &&BoreSpec| {
                    b.z0 < h.seat_z && (b.z1 - h.seat_z).abs() < 1e-6 && b.diameter < h.diameter
                };
                self.bores.iter().any(|b| front(&b))
            };
            if !self.holds.is_some_and(|h| h.seat_back || lip(&h)) {
                return Err("mechanism incidence: needs holds with seat_back (the bottom of the element bore), or a bore narrower than the element that ends at the seat".into());
            }
        }
        if let Some(r) = &self.rear {
            if self.incidence.is_none() {
                return Err("mechanism rear: only for a mount with incidence".into());
            }
            for leg in [&r.forward, &r.back] {
                let ok = |b: &BoreSpec| {
                    b.diameter > 0.0
                        && b.diameter.is_finite()
                        && b.z0.is_finite()
                        && b.z1.is_finite()
                        && b.z1 >= b.z0
                };
                if !leg.y.is_finite() || leg.bores.is_empty() || !leg.bores.iter().all(ok) {
                    return Err("mechanism rear: each leg needs a finite y and bores with a positive diameter and z1 not smaller than z0".into());
                }
            }
        }
        if let Some(f) = &self.fold {
            if !(f.angle > 0.0 && f.angle <= 180.0) {
                return Err(format!("mechanism fold: angle {} (0 to 180 deg)", f.angle).into());
            }
            if !f.z.is_finite() {
                return Err("mechanism fold: z is not a number".into());
            }
            if !(f.exit.length >= 0.0 && f.exit.outer_diameter >= 0.0) {
                return Err("negative mechanism fold exit length or outer diameter".into());
            }
            if f.exit.bores.is_empty() {
                return Err("mechanism fold: the exit has no bores".into());
            }
            let ok = |b: &BoreSpec| {
                b.diameter > 0.0
                    && b.diameter.is_finite()
                    && b.z0.is_finite()
                    && b.z1 >= b.z0
                    && b.z1 <= 0.0
            };
            if !f.lip.iter().all(ok) {
                return Err("mechanism fold: each lip bore needs a positive diameter and z0 <= z1 <= 0 (in front of the element)".into());
            }
            if f.through && !f.lip.is_empty() {
                return Err("mechanism fold: a part with through can't have a lip".into());
            }
            for (k, b) in f.exit.bores.iter().enumerate() {
                if !(b.diameter > 0.0 && b.diameter.is_finite())
                    || !(b.z0.is_finite() && b.z1.is_finite() && b.z1 >= b.z0)
                {
                    return Err(format!(
                        "mechanism fold exit bore {}: inner diameter {} z {} to {}",
                        k + 1,
                        b.diameter,
                        b.z0,
                        b.z1
                    )
                    .into());
                }
            }
        }
        if let Some(h) = &self.holds {
            if h.max_diameter != 0.0
                && !(h.max_diameter >= h.diameter && h.max_diameter.is_finite())
            {
                return Err(format!(
                    "mechanism holds: max_diameter {} is smaller than diameter {}",
                    h.max_diameter, h.diameter
                )
                .into());
            }
        }
        Ok(())
    }

    /// 光軸を折る部品の入る口と出る口を入れ替えた寸法（光が出る側の口から入る。`reversed` で置いたとき）。光を分ける部品
    /// （[`FoldSpec::through`]）は素通りの軸の向こうの口から入る。折らない部品はそのまま
    pub fn fold_swapped(&self) -> MechSpec {
        let Some(f) = &self.fold else {
            return self.clone();
        };
        if f.through {
            // 光を分ける部品は、素通りの軸の向こうの口から入る（出る側の筒の向きは系の光軸と素子の面で決まる）
            let len = if self.length > 0.0 {
                self.length
            } else {
                self.bores.iter().map(|b| b.z1).fold(0.0, f64::max)
            };
            let mut m = self.flipped();
            m.holds = self.holds;
            m.fold = Some(FoldSpec {
                z: len - f.z,
                ..f.clone()
            });
            return m;
        }
        let end = |bores: &[BoreSpec], length: f64| {
            if length > 0.0 {
                length
            } else {
                bores.iter().map(|b| b.z1).fold(0.0, f64::max)
            }
        };
        let le = end(&f.exit.bores, f.exit.length);
        let li = end(&self.bores, self.length);
        let flip = |bores: &[BoreSpec], at: f64| {
            let mut v: Vec<BoreSpec> = bores
                .iter()
                .map(|b| BoreSpec {
                    z0: at - b.z1,
                    z1: at - b.z0,
                    diameter: b.diameter,
                })
                .collect();
            v.sort_by(|a, b| a.z0.total_cmp(&b.z0));
            v
        };
        let clip = |bores: &[BoreSpec], at: f64| -> Vec<BoreSpec> {
            bores
                .iter()
                .filter(|b| b.z0 < at)
                .map(|b| BoreSpec {
                    z1: b.z1.min(at),
                    ..*b
                })
                .collect()
        };
        let exit_od = if f.exit.outer_diameter > 0.0 {
            f.exit.outer_diameter
        } else {
            self.outer_diameter
        };
        MechSpec {
            bores: flip(&f.exit.bores, le),
            length: le + (li - f.z).max(0.0),
            outer_diameter: exit_od,
            front_thread: None,
            back_thread: None,
            fold: Some(FoldSpec {
                z: le,
                angle: f.angle,
                exit: FoldExit {
                    // 入る側の穴のうち折れる点より先（キューブの向こうの口）は、入れ替えると出る光軸の後ろ（負の z）に
                    // なるので、折れる点までで切る
                    bores: flip(&clip(&self.bores, f.z), f.z),
                    length: f.z,
                    outer_diameter: self.outer_diameter,
                },
                through: false,
                // 縁は素子の法線のまわりなので、口を入れ替えても同じ
                lip: f.lip.clone(),
            }),
            ..self.clone()
        }
    }

    /// 光軸を折る部品の、素子の表の前の縁（[`FoldSpec::lip`]）を同軸の部品の寸法にしたもの（z は素子の法線の奥の向き）。縁が
    /// 書いていなければ None
    pub fn fold_lip(&self) -> Option<MechSpec> {
        let f = self.fold.as_ref().filter(|f| !f.lip.is_empty())?;
        // 縁の輪の外径: 保持径に、斜めの光が縁の厚さを進む間の横のずれを足す（輪の外から素子の縁に入る光も切る）
        let depth = f.lip.iter().map(|b| -b.z0).fold(0.0, f64::max);
        let shift = depth * (90.0 - f.angle / 2.0).to_radians().tan();
        let hole = f.lip.iter().map(|b| b.diameter).fold(0.0, f64::max);
        let hold = self.holds.map_or(hole, |h| h.diameter.max(hole));
        Some(MechSpec {
            bores: f.lip.clone(),
            outer_diameter: hold + 2.0 * shift,
            ..MechSpec::default()
        })
    }

    /// 光軸を折る部品の出る側の筒を、同軸の部品の寸法にしたもの（素子は持たない）。折らない部品は None
    pub fn fold_exit(&self) -> Option<MechSpec> {
        let f = self.fold.as_ref()?;
        Some(MechSpec {
            bores: f.exit.bores.clone(),
            length: f.exit.length,
            outer_diameter: if f.exit.outer_diameter > 0.0 {
                f.exit.outer_diameter
            } else {
                self.outer_diameter
            },
            outline: self.outline,
            ..MechSpec::default()
        })
    }

    /// 素子の表が外に出たマウントの裏の 2 本の脚（[`RearBores`]）: 名前、傾く向き（部品の y の正なら 1、負なら −1）、軸の y
    /// （[`LegBores::y`]）、同軸の部品の寸法にしたもの（外形は本体と同じ形・幅）。穴が書いていなければ空
    pub fn rear_legs(&self) -> Vec<(&'static str, f64, f64, MechSpec)> {
        let Some(r) = &self.rear else {
            return Vec::new();
        };
        [("forward", 1.0, &r.forward), ("back", -1.0, &r.back)]
            .into_iter()
            .map(|(name, side, leg)| {
                let spec = MechSpec {
                    bores: leg.bores.clone(),
                    outer_diameter: self.outer_diameter,
                    outline: self.outline,
                    ..MechSpec::default()
                };
                (name, side, leg.y, spec)
            })
            .collect()
    }

    /// 長さの外（z が負か `length` より奥）へ続く穴の所。口の外へ出たセルの太さは寸法に無いので、部品どうしの重なりに数えない
    fn beyond(&self) -> Vec<lensbench_core::mech::Bore> {
        let len = self.length;
        self.bores
            .iter()
            .filter(|_| len > 0.0)
            .flat_map(|b| [(b.z0, b.z1.min(0.0)), (b.z0.max(len), b.z1)])
            .filter(|(z0, z1)| z1 > z0)
            .map(|(z0, z1)| lensbench_core::mech::Bore {
                z0,
                z1,
                radius: 0.0,
            })
            .collect()
    }

    /// 系に置いた部品（[`lensbench_core::mech::MechPart`]）
    pub fn part(
        &self,
        name: &str,
        surface: usize,
        offset: [f64; 3],
        tilt: [f64; 3],
    ) -> lensbench_core::mech::MechPart {
        lensbench_core::mech::MechPart {
            name: name.to_string(),
            surface,
            offset,
            tilt,
            bores: self
                .bores
                .iter()
                .map(|b| lensbench_core::mech::Bore {
                    z0: b.z0,
                    z1: b.z1,
                    radius: b.diameter / 2.0,
                })
                .collect(),
            length: self.length,
            outer_radius: self.outer_diameter / 2.0,
            // 挟む部品は素子の径に合わせて挟むので、保持径が太すぎる確認はしない
            hold_radius: self
                .holds
                .filter(|h| !h.is_range())
                .map_or(0.0, |h| h.diameter / 2.0),
            rod_spacing: self.rod_spacing,
            square: self.outline == MechOutline::Square,
            step: String::new(),
            step_flip: false,
            fold_through: self.fold.as_ref().is_some_and(|f| f.through),
            holds: Vec::new(),
            spacers: Vec::new(),
            fold_with: String::new(),
            open_front: self.incidence.is_some(),
            seat_kind: SeatKind::Fixed,
            necks: self.beyond(),
        }
    }
}

/// 系に置く機構部品（[`Project::mechanics`]）。部品はカタログの品（`source`: 登録されたカタログの品をメーカーと型番で
/// `catalog`、プロジェクトのフォルダからのユーザーカタログの品を `user`）か、その場で書いた寸法（`mech`）のどちらか
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MechPlacement {
    /// 名前（省略で品の名前か mech1, mech2, …）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// 壁の散乱（非順次の追跡だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scatter: Option<lensbench_core::scatter::Scatter>,
    /// 壁の反射率（0〜1、省略で 0 = 黒。非順次の追跡だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflectance: Option<f64>,
    /// カタログの品（mech とどちらか一方）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<crate::PartSource>,
    /// その場で書いた寸法（source とどちらか一方）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mech: Option<MechSpec>,
    /// 置く基準の面: ブロック id の面（座標ブレークを除いた 0 始まりの番号、省略で 0）。省略で系の最初の面
    /// （物体面の次）。`seat`・`after` では使わない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<MechOn>,
    /// 大域の座標に置く（[`crate::At`]。`o` は部品の原点（z 0 の端の中心）、`tilt` は部品の軸の傾き）。`on`・`seat`・
    /// `after`・`gap`・`offset`・`tilt` とは一緒に書けない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<crate::At>,
    /// 基準の面の局所座標でのずれ [dx, dy, dz] [mm]
    #[serde(default)]
    pub offset: [f64; 3],
    /// 傾き [tx, ty, tz] [deg]（ずらした後、x → y → z の順。ブロックの置き方の `tilt` と同じ）
    #[serde(default)]
    pub tilt: [f64; 3],
    /// 保持する素子のブロック id。はみ出し・保持径を確かめる
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holds: Vec<String>,
    /// 部品の座（寸法の `holds.seat_z`）を、保持する最初の素子の前面に合わせて置く（`at` の代わり。`offset` は
    /// そこからのずれ）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub seat: bool,
    /// 前に書いた機構部品（名前）の z の大きい端につなぐ（`at`・`seat` の代わり。同じ名前が複数あれば最後のもの）。
    /// 前の部品と同じ面・傾きに置き、`offset` は前の部品の座標でのずれ、`tilt` は使えない。両方の部品の向き合う端に
    /// ねじ（`front_thread`・`back_thread`）があれば、同じねじでオスとメスか確かめ、オスのねじの長さ（とメスの引っ込み）だけ重ねる
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// 部品を裏返して置く（寸法の z の大きい端から光が入る。穴・座・両端のねじも入れ替わる）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reversed: bool,
    /// 間隔環: この部品が厚さを決める空気のブロックの id。前後の面の、環の内径の半分の高さでのコバ厚が環の長さになるように
    /// 空気の厚さを解き（コバ厚のソルブ）、部品は前の面の当たる所に置く（`on`・`seat`・`after` の代わり。`offset` はそこからのずれ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<String>,
}

/// 機構を置く基準の面（[`MechPlacement::on`]）: ブロック id の面
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MechOn {
    /// ブロックの id
    pub block: String,
    /// ブロックの面の番号（座標ブレークを除いた 0 始まり、省略は 0）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub surface: usize,
}

impl UserCatalog {
    /// 品 name の注文の型番（[`UserCatalog::slash`]）
    pub fn part_number(&self, name: &str) -> String {
        if self.slash.is_empty() {
            name.to_string()
        } else {
            name.replace(&self.slash, "/")
        }
    }

    /// JSON から読む。品の欄の組み合わせも確かめる（[`UserItem`]）。組み合わせの誤りは `items.<名前>: <理由>`
    pub fn from_json(txt: &str) -> lensbench_core::Result<UserCatalog> {
        let cat: UserCatalog = serde_json::from_str(txt).map_err(|e| {
            // どの品の誤りかを探す（serde_json の誤りには道が付かない）
            let v: serde_json::Value = serde_json::from_str(txt).unwrap_or_default();
            let named = v["items"].as_object().and_then(|m| {
                m.iter().find_map(|(k, x)| {
                    let r = serde_json::from_value::<RawItem>(x.clone());
                    let e = match r {
                        Ok(r) => UserItem::try_from(r).err()?,
                        Err(e) => e.to_string(),
                    };
                    Some(format!("items.{k}: {e}"))
                })
            });
            let e = named.unwrap_or_else(|| e.to_string());
            let hint = crate::OLD_FORMAT_HINT;
            lensbench_core::Error::Invalid(format!("user catalog: {e} ({hint})"))
        })?;
        cat.check_devices()
            .map_err(|e| lensbench_core::Error::Invalid(format!("user catalog: {e}")))?;
        Ok(cat)
    }
    /// センサ・カメラ・光源の値の誤り（`sensors.<名前>: <理由>`・`items.<名前>: <理由>`）
    pub fn check_devices(&self) -> Result<(), String> {
        for (k, s) in &self.sensors {
            s.check().map_err(|e| format!("sensors.{k}: {e}"))?;
        }
        for (k, it) in &self.items {
            match &it.body {
                ItemBody::Camera(c) => c.check(&self.sensors),
                ItemBody::Light(l) => l.check(),
                ItemBody::Stage(st) => st.check(),
                _ => Ok(()),
            }
            .map_err(|e| format!("items.{k}: {e}"))?;
        }
        Ok(())
    }
    /// カメラの品 item から、プロジェクトのセンサの形（モード mode、省略で既定。カラーは色 channel）と注意
    pub fn camera_sensor(
        &self,
        item: &str,
        mode: Option<&str>,
        channel: Option<crate::light::Channel>,
    ) -> lensbench_core::Result<(crate::light::Sensor, Vec<String>)> {
        let it = self
            .items
            .get(item)
            .ok_or_else(|| format!("{item}: no such item in the catalog"))?;
        let c = it.camera().ok_or_else(|| format!("{item}: not a camera"))?;
        Ok(c.sensor(&self.sensors, mode, channel)
            .map_err(|e| format!("{item}: {e}"))?)
    }
    /// ユーザーカタログの JSON（先頭に `$schema` を付ける）
    pub fn to_json(&self) -> String {
        let txt = serde_json::to_string_pretty(self).expect("JSON of plain data");
        crate::schema::stamp_text(&txt, "user-catalog")
    }
    /// ファイルから読む。`.gz` は展開して読み、`x.json` が無くて `x.json.gz` があればそれを読む（[`read_text`]）
    pub fn load(path: &Path) -> lensbench_core::Result<UserCatalog> {
        let t = read_text(path)?;
        Ok(UserCatalog::from_json(&t).map_err(|e| format!("{}: {e}", path.display()))?)
    }
    /// [`Self::load`] と同じだが、読んだものをファイルの更新時刻・大きさと共に覚えておき、変わっていなければ
    /// 読み直さない（展開で品ごとに同じカタログを読むと、品の数の 2 乗の時間がかかるため）。読むだけの所で使う
    pub fn load_shared(path: &Path) -> lensbench_core::Result<std::sync::Arc<UserCatalog>> {
        use std::sync::{Arc, Mutex, OnceLock};
        type Cache = HashMap<PathBuf, (lensbench_core::vfs::PathStamp, Arc<UserCatalog>)>;
        static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
        // `x.json` が無く `x.json.gz` だけあるとき（[`read_text`] が読む方）は、その更新時刻で覚える。
        // どちらも無ければ下の読み込みでエラーにする
        let mut gz = path.as_os_str().to_owned();
        gz.push(".gz");
        let gz = PathBuf::from(gz);
        let candidate = if lensbench_core::vfs::is_file(path) {
            Some(path)
        } else if lensbench_core::vfs::is_file(&gz) {
            Some(gz.as_path())
        } else {
            None
        };
        let cache = CACHE.get_or_init(Default::default);
        if let Some(file) = candidate {
            let key =
                lensbench_core::vfs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
            if let Some((st, c)) = cache.lock_ok().get(&key) {
                if st.matches() {
                    // 読まずに使い回しても、読んだファイルとして記録する（読み直しの判定）
                    lensbench_core::vfs::record_stamps(std::slice::from_ref(st));
                    return Ok(c.clone());
                }
            }
        }
        let (t, stamp) = read_text_limit_stamped(path, GZ_LIMIT)?;
        let c =
            Arc::new(UserCatalog::from_json(&t).map_err(|e| format!("{}: {e}", path.display()))?);
        if stamp.is_valid() {
            let key = lensbench_core::vfs::canonicalize(stamp.path())
                .unwrap_or_else(|_| stamp.path().to_path_buf());
            cache.lock_ok().insert(key, (stamp, c.clone()));
        }
        Ok(c)
    }
    /// ないファイル（`.gz` を足した名前も無い）なら空のカタログ。`.json.gz` だけあれば、それを読む
    /// （足して保存すると `.json` に書き、一覧では `.json` が勝つので、品は欠けない）
    pub fn load_or_new(path: &Path) -> lensbench_core::Result<UserCatalog> {
        let mut gz = path.as_os_str().to_owned();
        gz.push(".gz");
        if lensbench_core::vfs::exists(path) || lensbench_core::vfs::is_file(Path::new(&gz)) {
            UserCatalog::load(path)
        } else {
            Ok(UserCatalog::default())
        }
    }
    /// ファイルの今の中身を読み直して f で変え、すぐ書き戻す（読んでから時間のかかる処理の後に足すときに使う。
    /// 前に読んだ写しを書き戻すと、その間にほかの所（GUI・CLI）が足した品を消してしまう）。同じプロセスの中では
    /// 1 つずつ行う。変えた後のカタログを返す
    pub fn update(
        path: &Path,
        f: impl FnOnce(&mut UserCatalog) -> lensbench_core::Result<()>,
    ) -> lensbench_core::Result<UserCatalog> {
        use lensbench_core::LockExt;
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock_ok();
        let mut c = UserCatalog::load_or_new(path)?;
        f(&mut c)?;
        c.save(path)?;
        Ok(c)
    }

    /// 保存する。名前が `.gz` で終われば gzip で圧縮して書く（一時ファイルに書いて名前を替える。途中で落ちても
    /// 前の中身が残る）
    pub fn save(&self, path: &Path) -> lensbench_core::Result<()> {
        use std::io::Write;
        let err = |e: std::io::Error| format!("{}: {e}", path.display());
        let text = self.to_json() + "\n";
        let gz = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gz"));
        if gz {
            let mut w = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
            w.write_all(text.as_bytes()).map_err(err)?;
            Ok(lensbench_core::vfs::write_atomic(path, w.finish().map_err(err)?).map_err(err)?)
        } else {
            Ok(lensbench_core::vfs::write_atomic(path, text).map_err(err)?)
        }
    }
}

/// テキストのファイルを読む。拡張子 `.gz`（またはファイルの頭が gzip の印）なら展開する。`path` が無くて
/// `path` に `.gz` を足したファイルがあればそれを読む（リリースのカタログは .json.gz で配る）
pub fn read_text(path: &Path) -> lensbench_core::Result<String> {
    read_text_limit(path, GZ_LIMIT)
}

/// gzip にする（[`read_text`] が読む）。作り直せる控え用に、小ささより速さをとる
#[doc(hidden)]
pub fn gzip(b: &[u8]) -> std::io::Result<Vec<u8>> {
    use std::io::Write;
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(b)?;
    z.finish()
}

/// gzip を展開した大きさの上限 [byte]（展開爆弾で落ちないように。カタログは大きくても数十 MB）
pub const GZ_LIMIT: u64 = 256 << 20;

#[doc(hidden)]
pub fn read_text_limit(path: &Path, limit: u64) -> lensbench_core::Result<String> {
    read_text_limit_stamped(path, limit).map(|(s, _)| s)
}

fn read_text_limit_stamped(
    path: &Path,
    limit: u64,
) -> lensbench_core::Result<(String, lensbench_core::vfs::PathStamp)> {
    use std::io::Read;
    let p = if !lensbench_core::vfs::exists(path) {
        let mut g = path.as_os_str().to_owned();
        g.push(".gz");
        let g = PathBuf::from(g);
        if lensbench_core::vfs::is_file(&g) {
            g
        } else {
            path.to_path_buf()
        }
    } else {
        path.to_path_buf()
    };
    let err = |e: std::io::Error| format!("{}: {e}", p.display());
    let (b, st) = lensbench_core::vfs::read_stamped(&p).map_err(err)?;
    let b = if b.starts_with(&[0x1f, 0x8b]) {
        // 終わりの 4 byte が展開した大きさ（1 つの塊のとき）。伸ばしながら写し直さないよう先に取る（壊れていても取り過ぎない）
        let size = b
            .last_chunk()
            .map_or(0, |n| u32::from_le_bytes(*n) as usize);
        let mut out = Vec::with_capacity(size.min(limit as usize).min(b.len() * 32));
        flate2::read::MultiGzDecoder::new(&b[..])
            .take(limit + 1)
            .read_to_end(&mut out)
            .map_err(err)?;
        if out.len() as u64 > limit {
            return Err(format!("{}: over {limit} bytes when inflated", p.display()).into());
        }
        out
    } else {
        b
    };
    let s = String::from_utf8(b).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok((s, st))
}

/// カタログのファイルか（`.json`・`.json.gz`）
pub fn is_catalog_file(p: &Path) -> bool {
    let n = p
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    n.ends_with(".json") || n.ends_with(".json.gz")
}

/// レンズカタログの品の .zmx の文（読んだもの raw）を系にする。展開・一覧の要約・差し替え探索で同じ設定にするための 1 か所
/// （読み直しは展開の [`SourceCache`] が省く）:
/// 構成 1、径はファイルの値で固定（カタログの玉の径は決まっている）。glasses を渡せば .zmx の GCAT のカタログの代わりに使う
pub fn catalog_system(
    raw: &zmx::Raw,
    glass_dirs: &[PathBuf],
    glasses: Option<HashMap<String, Glass>>,
) -> lensbench_core::Result<System> {
    zmx::build(
        raw,
        &zmx::LoadOptions {
            cfg: 1,
            fixed_semi: true,
            glasses,
            ..Default::default()
        },
        &glass::catalog_dirs(glass_dirs),
        None,
    )
}
