//! カタログの品の種類・名前の決まった仕様・ほかのカタログへ足す中身（ユーザーカタログの形の一部）。
//!
//! ユーザーカタログ（[`crate::UserCatalog`]）の品は `kind`・`url`・`specs`・`tags`・出典を持てる。
//! カタログ全体の `url_template` と `overlay` は、同じメーカーのほかのカタログ（ZMF・.zmx の玉など）の品にも
//! 仕様とリンクを足す（元のファイルは書き換えない）。足し方・仕様での絞り込み・検索は lensbench-catalog。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// 品の種類（一覧での分類。ブロックの種類とは別: ウィンドウ・偏光子も今は玉・面の並びのブロックで書ける）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    /// 玉
    Lens,
    /// 鏡
    Mirror,
    /// ビームスプリッター
    Splitter,
    /// 偏光子
    Polarizer,
    /// 波長板
    Waveplate,
    /// ウィンドウ
    Window,
    /// フィルタ
    Filter,
    /// プリズム
    Prism,
    /// レンズチューブ（機構）
    Tube,
    /// ケージ板
    #[serde(rename = "cage_plate")]
    CagePlate,
    /// マウント（素子の保持）
    Mount,
    /// ケージのロッド
    Rod,
    /// カメラ（センサと測った値。品の欄 `camera`）
    Camera,
    /// 光源（スペクトルと出方。品の欄 `light`）
    Source,
    /// ステージ（直動・回転のストローク。品の欄 `stage`。プロジェクトの `ranges` が引く）
    Stage,
    /// 間隔環（チューブの中で玉の間に挟み、空気の間隔を決める。[`crate::MechPlacement::gap`]）
    Spacer,
    /// 止め輪（チューブ・マウントの中で玉を押さえる）
    #[serde(rename = "retaining_ring")]
    RetainingRing,
    /// アダプタなど
    Adapter,
    /// その他
    Other,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemKind::Lens => "lens",
            ItemKind::Mirror => "mirror",
            ItemKind::Splitter => "splitter",
            ItemKind::Polarizer => "polarizer",
            ItemKind::Waveplate => "waveplate",
            ItemKind::Window => "window",
            ItemKind::Filter => "filter",
            ItemKind::Prism => "prism",
            ItemKind::Tube => "tube",
            ItemKind::CagePlate => "cage_plate",
            ItemKind::Mount => "mount",
            ItemKind::Rod => "rod",
            ItemKind::Camera => "camera",
            ItemKind::Source => "source",
            ItemKind::Stage => "stage",
            ItemKind::Spacer => "spacer",
            ItemKind::RetainingRing => "retaining_ring",
            ItemKind::Adapter => "adapter",
            ItemKind::Other => "other",
        }
    }
    /// 機構部品か（光学の面を持たず、`mech` の寸法を持つ）
    pub fn is_mech(self) -> bool {
        matches!(
            self,
            ItemKind::Tube
                | ItemKind::CagePlate
                | ItemKind::Mount
                | ItemKind::Rod
                | ItemKind::Spacer
                | ItemKind::RetainingRing
                | ItemKind::Adapter
        )
    }
    pub const ALL: [ItemKind; 19] = [
        ItemKind::Lens,
        ItemKind::Mirror,
        ItemKind::Splitter,
        ItemKind::Polarizer,
        ItemKind::Waveplate,
        ItemKind::Window,
        ItemKind::Filter,
        ItemKind::Prism,
        ItemKind::Camera,
        ItemKind::Source,
        ItemKind::Stage,
        ItemKind::Tube,
        ItemKind::CagePlate,
        ItemKind::Mount,
        ItemKind::Rod,
        ItemKind::Spacer,
        ItemKind::RetainingRing,
        ItemKind::Adapter,
        ItemKind::Other,
    ];
    pub fn parse(s: &str) -> Option<ItemKind> {
        ItemKind::ALL
            .into_iter()
            .find(|k| k.as_str().eq_ignore_ascii_case(s.trim()))
    }
}

/// 名前の決まった仕様: (名前, 単位, 説明)。値は数・[下限, 上限]・文字列。ほかの名前も自由に使える
pub const SPEC_NAMES: &[(&str, &str, &str)] = &[
    (
        "wavelength_nm",
        "nm",
        "設計波長域 [下限, 上限]（1 つの波長なら数）",
    ),
    ("diameter", "mm", "外径（四角い品は一辺か [幅, 高さ]）"),
    ("clear_aperture", "mm", "有効径"),
    ("thickness", "mm", "厚さ・キューブの一辺"),
    ("efl", "mm", "焦点距離"),
    ("material", "", "ガラス・基板"),
    ("coating", "", "膜（AR・反射膜の名前）"),
    ("reflectance", "%", "反射率（帯域の平均など）"),
    ("transmittance", "%", "透過率"),
    ("split_ratio", "", "分岐比 R:T（例 \"50:50\"）"),
    ("extinction_ratio", "", "消光比（例 1000 は 1000:1）"),
    ("retardance", "波長", "遅延（例 0.25 は λ/4）"),
    ("order", "", "波長板の次数（zero・multi・achromatic など）"),
    ("wedge", "arcmin", "くさび角"),
    (
        "deviation",
        "arcsec",
        "戻りの向きのずれ（レトロリフレクター・直角プリズムの角度の誤差）",
    ),
    (
        "flatness",
        "λ",
        "面精度（λ@633nm の分母でなく λ の値、例 0.1 は λ/10）",
    ),
    ("surface_quality", "", "スクラッチ・ディグ（例 \"40-20\"）"),
    ("damage_threshold", "", "損傷しきい値（条件つきの文字列）"),
    ("aoi_deg", "deg", "入射角"),
    ("mount", "", "取付け（ねじ・マウントの規格）"),
    ("thread", "", "機構のねじ（例 \"SM1\"）"),
    ("length", "mm", "機構の長さ（チューブ・ロッド）"),
    ("inner_diameter", "mm", "機構の内径・保持径"),
    ("rod_spacing", "mm", "ケージのロッドの間隔"),
    ("price", "", "価格（通貨つきの文字列）"),
    // カメラ（品の欄 camera から作る。specs に書けばそちらが先）
    ("pixel_um", "µm", "画素の大きさ（長方形なら [x, y]）"),
    ("pixels_x", "", "横の画素の数"),
    ("pixels_y", "", "縦の画素の数"),
    ("megapixels", "", "画素の数（百万）"),
    ("sensor_model", "", "センサの型番"),
    (
        "filter",
        "",
        "画素の上のフィルタ（mono・bayer・xtrans・polarizer・bayer_polarizer）",
    ),
    ("sensor_diag_mm", "mm", "センサの面の対角"),
    ("qe_peak", "", "量子効率の最大（0〜1）"),
    (
        "qe_from",
        "",
        "量子効率の出どころ（vendor_table・same_sensor・digitized・single_point・estimated。none は QE の資料が無い品）",
    ),
    ("full_well", "e-", "飽和の電子数（既定のモード）"),
    ("read_noise", "e-", "読み出し雑音（既定のモード）"),
    ("bits", "", "AD 変換のビット数（モードの最大）"),
    ("shutter", "", "シャッター（global・rolling）"),
    // 光源（品の欄 light から作る。wavelength_nm は中心）
    ("fwhm_nm", "nm", "スペクトルの半値全幅"),
    ("power_mw", "mW", "最大の出力"),
    (
        "class",
        "",
        "光源の種類（sld・led・laser・fiber_laser・lamp・other）",
    ),
    ("fiber", "", "出力のファイバー"),
    (
        "spectrum_from",
        "",
        "スペクトルの出どころ（vendor_table・digitized・gaussian_approx。nominal は公称の波長だけ）",
    ),
    // ステージ（品の欄 stage から作る。直動は mm、回転は度）
    ("motion", "", "ステージの動き（linear・rotary）"),
    (
        "travel",
        "",
        "ステージのストローク（端から端。直動は mm、回転は度）",
    ),
    ("resolution", "", "ステージの分解能（直動は mm、回転は度）"),
    // 寸法の出どころ（省けば品ページの値）。assumed の値を持つ品を置くと展開の注意を出す（[`assumed_specs`]）
    (
        "thickness_source",
        "",
        "厚さの出どころ（page・step・family・assumed）",
    ),
    (
        "diameter_source",
        "",
        "外径の出どころ（page・step・family・assumed）",
    ),
    (
        "clear_aperture_source",
        "",
        "有効径の出どころ（page・step・family・assumed）",
    ),
];

/// 仕様のうち、出どころが見積り（`<名前>_source` が `assumed`）の値の名前と値（名前の順）。
/// メーカーのどの資料にも値が無く、規則から見積もった値
pub fn assumed_specs<'a>(
    specs: impl IntoIterator<Item = (&'a String, &'a Value)> + Clone,
) -> Vec<(&'a str, &'a Value)> {
    let mut v: Vec<(&str, &Value)> = specs
        .clone()
        .into_iter()
        .filter(|(_, src)| src.as_str() == Some("assumed"))
        .filter_map(|(k, _)| {
            let name = k.strip_suffix("_source")?;
            specs
                .clone()
                .into_iter()
                .find(|(n, _)| n.as_str() == name)
                .map(|(n, x)| (n.as_str(), x))
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(b.0));
    v
}

/// 名前の決まった仕様の単位（無い名前は空）
pub fn spec_unit(name: &str) -> &'static str {
    SPEC_NAMES
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, u, _)| *u)
        .unwrap_or("")
}

/// ほかのカタログの品へ足す仕様・リンク（`overlay` の値）
#[derive(Debug, Clone, Serialize, Deserialize, Default, JsonSchema)]
pub struct Overlay {
    /// 品の説明が空のときに使う
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// 品の種類
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ItemKind>,
    /// 製品ページ
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// 仕様（名前 → 数・[下限, 上限]・文字列）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(with = "BTreeMap<String, serde_json::Value>")]
    pub specs: BTreeMap<String, Value>,
    /// タグ
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}
