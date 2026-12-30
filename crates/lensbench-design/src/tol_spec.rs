//! モンテカルロ公差の設定の JSON の型。キーの意味は [`crate::tolerance`] の表。知らないキーは誤りで、
//! 誤りの文には欄の道（`tolerance.lenses.L1: …`）が付く。`docs/schema/tolerance.schema.json` はこの型から作る。

use crate::montecarlo::{Dist, GroupTol, LensTol};
use crate::term_spec::RefName;
use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::de::{Deserializer, Error as _};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 値をいったん JSON の値で受けてから形で分ける（untagged より誤りの文が分かりやすい）
macro_rules! via_value {
    ($t:ty, $f:expr) => {
        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let v = Value::deserialize(d)?;
                let f: fn(Value) -> lensbench_core::Result<$t> = $f;
                f(v).map_err(|e| D::Error::custom(String::from(e)))
            }
        }
    };
}

/// 中の欄の道つきで読む（「thickness: …」。外側の道は呼ぶ側が前に付ける）
fn from<T: serde::de::DeserializeOwned>(v: Value) -> lensbench_core::Result<T> {
    lensbench_project::lenient::from_json(&v, "").map_err(|e| {
        let m = e.message().unwrap_or_default();
        m.strip_prefix(": ")
            .or_else(|| m.strip_prefix('.'))
            .unwrap_or(m)
            .to_string()
            .into()
    })
}

/// 設定（すべて省略可。省いた項目は [`Default`] の値）
#[derive(Deserialize, JsonSchema, Debug, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct TolSpec {
    /// このファイルのスキーマ（読むときは無視する）
    #[serde(rename = "$schema")]
    pub schema: Option<String>,
    /// 試行の数。0 なら感度だけ
    pub trials: usize,
    /// 乱数の種
    pub seed: u64,
    /// 既定の分布: "uniform"・"normal"・"normal:σの数"・"end"
    pub dist: Dist,
    /// 偏心・傾き・くさびの x・y を組にして円の中で引く（省けば組にしない）
    pub radial: Option<RadialSpec>,
    /// 玉の既定の公差の組: "commercial"・"precision"・"high"・"none"。省けば "commercial"、`tols` を書けば "none"
    /// （カタログの玉の公差も足さない）
    #[schemars(extend("default" = "commercial"))]
    pub preset: Option<String>,
    /// くさびを入れる面（玉のもとの向きで）
    pub wedge_face: Face,
    /// カタログの玉はカタログの玉の公差を既定にする。省けば true（`tols` だけを書いたときは false）
    #[schemars(extend("default" = true))]
    pub catalog: Option<bool>,
    /// メーカーごとの公差 {"メーカー": 玉の公差と rules}（"*" はほか）
    pub catalog_tols: Option<IndexMap<String, Option<CatEntry>>>,
    /// 玉ごとの上書き {"名前": 玉の公差 か 組の名前 か null（公差なし）}。"*" は全部の玉（組への上書き）
    pub lenses: Option<IndexMap<String, Option<LensEntry>>>,
    /// 群・ブロックの公差 {"名前": {"decenter", "tilt", "shift"} か null}
    pub groups: Option<IndexMap<String, Option<GroupTol>>>,
    /// 個別の公差の並び
    pub tols: Option<Vec<TolItem>>,
    /// 補償子（1 つか並び）
    pub compensators: Option<Compensators>,
    /// 補償子の DLS の反復の上限
    #[schemars(extend("x-min" = 1))]
    pub comp_iters: usize,
    /// 補償のしかた: "optimize"（補償子を DLS で）・"paraxial"（像面の前の厚さを近軸の焦点に合わせて動かす。
    /// 補償子は使わない）・"none"（補償しない）
    pub comp_mode: CompModeName,
    /// 逆感度（範囲を締める）。{"limit": 評価関数の上限} か {"increment": 公称からの変化の上限}
    pub inverse: Option<InverseSpec>,
    /// 試行・感度の評価のしかた: "surrogate"（公称での 1 次の感度の代理モデル。抜き取りを全追跡で
    /// 確かめ、差が surrogate_tol を超えたら全追跡に戻す）・"full"（試行ごとに全部を追跡する）。逆感度・近軸の焦点の
    /// 補償・一括実行の結果ファイルでは全追跡
    pub method: MethodName,
    /// 代理モデルの確かめで許す差: 代理と全追跡の評価関数の差を、全追跡の公称からの増え方と、代理の試行の
    /// 評価関数の標準偏差の半分の大きい方で割ったもの
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub surrogate_tol: f64,
    /// 動き（プロジェクトの motions）に沿った評価: 位置を並べて、位置ごとの性能とカムの誤差を見る（プロジェクトファイルだけ）
    pub along: Option<AlongSpec>,
    /// 止まった光線（全反射・面に届かない）を、けられた光線と同じく除く（false は評価の誤りにする）
    pub stopped_as_vignetted: bool,
    /// 評価関数
    pub merit: MeritName,
    /// 既定の評価関数の瞳のリング数
    #[schemars(extend("x-min" = 1))]
    pub rings: usize,
    /// 既定の評価関数の RMS の基準: "centroid"（重心）・"chief"（主光線）
    pub reference: RefName,
    /// 足す評価関数の項（terms.schema.json の形）
    #[serde(deserialize_with = "crate::merit_term::opt_seq")]
    #[schemars(with = "serde_json::Value")]
    pub terms: Option<Vec<crate::merit_term::MeritTerm>>,
    /// 公差ごとの感度も求める
    pub sensitivity: bool,
    /// 出す百分位
    pub percentiles: Vec<f64>,
    /// 試行ごとのずれと値も返す
    pub samples: bool,
    /// スレッド数（省けばすべてのコア）
    pub threads: Option<usize>,
}

impl TolSpec {
    /// 個別の公差 `tols` だけの設定か（`preset` を書いていない）。玉の既定の公差は、書いた人の知らない公差を足すことに
    /// なるので足さない
    fn only_listed(&self) -> bool {
        self.preset.is_none() && self.tols.as_ref().is_some_and(|t| !t.is_empty())
    }

    /// 玉の既定の公差の組の名前
    pub fn lens_set(&self) -> &str {
        match (&self.preset, self.only_listed()) {
            (Some(p), _) => p,
            (None, true) => "none",
            (None, false) => "commercial",
        }
    }

    /// カタログの玉にカタログの玉の公差を当てるか
    pub fn catalog_lenses(&self) -> bool {
        self.catalog
            .unwrap_or(!self.only_listed() || self.catalog_tols.is_some())
    }
}

impl Default for TolSpec {
    fn default() -> TolSpec {
        TolSpec {
            schema: None,
            trials: 100,
            seed: 1,
            dist: Dist::Normal { cut: 2.0 },
            radial: None,
            preset: None,
            wedge_face: Face::Back,
            catalog: None,
            catalog_tols: None,
            lenses: None,
            groups: None,
            tols: None,
            compensators: None,
            comp_iters: 10,
            comp_mode: CompModeName::Optimize,
            inverse: None,
            method: MethodName::Surrogate,
            surrogate_tol: 0.2,
            along: None,
            stopped_as_vignetted: false,
            merit: MeritName::Wavefront,
            rings: 3,
            reference: RefName::default(),
            terms: None,
            sensitivity: true,
            percentiles: vec![50.0, 80.0, 90.0, 95.0, 98.0],
            samples: false,
            threads: None,
        }
    }
}

/// 偏心・傾き・くさびの x・y の組の引き方（`{}` は円の中で一様）
#[derive(Deserialize, Serialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct RadialSpec {
    /// 円の中の分布: "uniform"（一様）・"normal"・"normal:σの数"（等方の 2 次元正規分布を円で切ったもの。σ = 公差 / σの数、
    /// 既定 2）
    pub dist: Dist,
}

impl Default for RadialSpec {
    fn default() -> RadialSpec {
        RadialSpec {
            dist: Dist::Uniform,
        }
    }
}

/// 動きに沿った評価。位置は動きの両端の間を等間隔に分け、ほかの公差はどの位置にも同じずれを与える
#[derive(Deserialize, Serialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct AlongSpec {
    /// 動きの名前（省けばズーム、無ければ最初の動き）
    pub motion: Option<String>,
    /// 位置の数（両端を含む。間隔は動きの目盛りで等しい）
    #[schemars(range(min = 2, max = 101))]
    pub points: usize,
    /// カムの誤差 ±mm（位置ごとに別に引く）。数なら動く群の移動と間隔の全部に、{"G2.shift": 0.02} なら書いた量だけに
    pub cam: Option<CamError>,
    /// configs を書かない補償子の合わせ方
    pub focus: AlongFocus,
}

impl Default for AlongSpec {
    fn default() -> AlongSpec {
        AlongSpec {
            motion: None,
            points: 9,
            cam: None,
            focus: AlongFocus::Once,
        }
    }
}

/// 補償子の、位置をまたぐ合わせ方
#[derive(Deserialize, Serialize, JsonSchema, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum AlongFocus {
    /// 全部の位置で同じ 1 つの量（組み立てで 1 回合わせ、動かす間は合わせ直さない）
    Once,
    /// 位置ごとに合わせ直す
    Each,
}

/// カムの誤差 ±mm: 1 つの値か、動く量ごとの値
#[derive(JsonSchema, Serialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
#[schemars(untagged)]
pub enum CamError {
    /// 動く群の移動と間隔の全部
    All(f64),
    /// {"G2.shift": 0.02}
    Each(IndexMap<String, f64>),
}
via_value!(CamError, |v| match v {
    v @ Value::Number(_) => from(v).map(CamError::All),
    v @ Value::Object(_) => from(v).map(CamError::Each),
    x => Err(format!("a number or an object of the moved values ({x})").into()),
});

/// 補償のしかた
#[derive(Deserialize, Serialize, JsonSchema, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum CompModeName {
    /// 補償子を評価関数で DLS により合わせ直す（OpticStudio の Optimize All (DLS)）
    Optimize,
    /// 像面の前の厚さを近軸の焦点の動きだけ動かす（Paraxial Focus）
    Paraxial,
    /// 補償しない
    None,
}

/// 試行・感度の評価のしかた
#[derive(Deserialize, Serialize, JsonSchema, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum MethodName {
    /// 公称での 1 次の感度の代理モデル（抜き取りを全追跡で確かめる）
    Surrogate,
    /// 試行ごとに全部を追跡する
    Full,
}

/// 逆感度の設定（limit か increment のどちらか 1 つ）
#[derive(Deserialize, JsonSchema, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct InverseSpec {
    /// 評価関数の値の上限（Inverse Limit。公称より大きいこと）
    pub limit: Option<f64>,
    /// 公称からの評価関数の変化の上限（Inverse Increment。正）
    pub increment: Option<f64>,
    /// 締めない公差の名前（label）
    pub skip: Option<Vec<String>>,
    /// 解きの収まり（評価関数と上限の差 ≤ 上限 × rtol。1e-8）
    pub rtol: Option<f64>,
}

/// くさびを入れる面
#[derive(Deserialize, Serialize, JsonSchema, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Face {
    /// 玉の後ろの面
    Back,
    /// 前の面
    Front,
}

/// 既定の評価関数
#[derive(Deserialize, Serialize, JsonSchema, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum MeritName {
    /// RMS 波面収差（既定）
    Wavefront,
    /// RMS スポット半径
    Spot,
    /// terms だけ
    None,
}

macro_rules! lens_fields {
    ($(#[$m:meta])* $name:ident { $($(#[$em:meta])* $ek:ident: $et:ty,)* }) => {
        $(#[$m])*
        #[derive(Deserialize, JsonSchema, Debug, Clone, Default)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            /// 曲率半径の比
            pub radius_rel: Option<f64>,
            /// 焦点距離の比
            pub focal_rel: Option<f64>,
            /// 中心厚 [mm]
            pub thickness: Option<f64>,
            /// くさび [deg]
            pub wedge: Option<f64>,
            /// くさびを入れる面（省略は設定の wedge_face。前・後ろは玉のもとの向き）
            pub wedge_face: Option<Face>,
            /// 屈折率のずれ
            pub dn: Option<f64>,
            /// 分散の相対変化
            pub disp: Option<f64>,
            /// 偏心 [mm]
            pub decenter: Option<f64>,
            /// 傾き [deg]
            pub tilt: Option<f64>,
            /// 後の空気の間隔 [mm]
            pub space: Option<f64>,
            $($(#[$em])* pub $ek: $et,)*
        }

        impl $name {
            /// 書いた項目だけ base を上書きする
            pub fn apply(&self, base: LensTol) -> LensTol {
                let o = |x: Option<f64>, d: f64| x.unwrap_or(d);
                LensTol {
                    radius_rel: o(self.radius_rel, base.radius_rel),
                    focal_rel: o(self.focal_rel, base.focal_rel),
                    thickness: o(self.thickness, base.thickness),
                    wedge: o(self.wedge, base.wedge),
                    dn: o(self.dn, base.dn),
                    disp: o(self.disp, base.disp),
                    decenter: o(self.decenter, base.decenter),
                    tilt: o(self.tilt, base.tilt),
                    space: o(self.space, base.space),
                    wedge_first: self.wedge_face.map_or(base.wedge_first, |f| f == Face::Front),
                }
            }
        }
    };
}

lens_fields!(
    /// 玉の公差（書いた項目だけ既定の組を上書き）
    LensFields {
        /// 元にする組の名前（省略は既定。カタログの玉ならカタログの玉の公差）
        preset: Option<String>,
    }
);

lens_fields!(
    /// メーカーの玉の公差と、外径・焦点距離の条件つきの上書き
    CatFields {
        /// 前から順に、条件が合うものを当てる
        rules: Option<Vec<Rule>>,
    }
);

lens_fields!(
    /// 条件つきの上書き（条件がすべて合うとき。外径・焦点距離が分からないと合わない）
    Rule {
        /// 外径 [mm] < 値
        dia_lt: Option<f64>,
        /// 外径 [mm] ≤ 値
        dia_le: Option<f64>,
        /// 外径 [mm] > 値
        dia_gt: Option<f64>,
        /// 外径 [mm] ≥ 値
        dia_ge: Option<f64>,
        /// |焦点距離| [mm] < 値
        efl_lt: Option<f64>,
        /// |焦点距離| [mm] ≤ 値
        efl_le: Option<f64>,
        /// |焦点距離| [mm] > 値
        efl_gt: Option<f64>,
        /// |焦点距離| [mm] ≥ 値
        efl_ge: Option<f64>,
        /// true は貼り合わせ（ガラス 2 枚以上）、false は単レンズ
        cemented: Option<bool>,
    }
);

impl Rule {
    /// 外径 dia・焦点距離 efl・ガラスの枚数の玉に合うか
    pub fn matches(&self, dia: f64, efl: f64, glasses: usize) -> bool {
        let e = efl.abs();
        let c = |x: Option<f64>, f: &dyn Fn(f64) -> bool| x.is_none_or(f);
        c(self.dia_lt, &|l| dia < l)
            && c(self.dia_le, &|l| dia <= l)
            && c(self.dia_gt, &|l| dia > l)
            && c(self.dia_ge, &|l| dia >= l)
            && c(self.efl_lt, &|l| e < l)
            && c(self.efl_le, &|l| e <= l)
            && c(self.efl_gt, &|l| e > l)
            && c(self.efl_ge, &|l| e >= l)
            && self.cemented.is_none_or(|k| k == (glasses >= 2))
    }

    /// 上書きの項目（条件を除いたもの）
    pub fn fields(&self) -> LensFields {
        LensFields {
            radius_rel: self.radius_rel,
            focal_rel: self.focal_rel,
            thickness: self.thickness,
            wedge: self.wedge,
            wedge_face: self.wedge_face,
            dn: self.dn,
            disp: self.disp,
            decenter: self.decenter,
            tilt: self.tilt,
            space: self.space,
            preset: None,
        }
    }
}

/// 玉の公差: 項目のオブジェクトか組の名前
#[derive(JsonSchema, Debug, Clone)]
#[schemars(untagged)]
pub enum LensEntry {
    /// 組の名前（"commercial"・"precision"・"high"・"none"）
    Preset(String),
    /// 玉の公差の項目
    Fields(LensFields),
}
via_value!(LensEntry, |v| match v {
    Value::String(s) => Ok(LensEntry::Preset(s)),
    v @ Value::Object(_) => from(v).map(LensEntry::Fields),
    x => Err(format!("an object, a set name or null ({x})").into()),
});

/// メーカーの公差: 項目のオブジェクト（rules つき）か組の名前
#[derive(JsonSchema, Debug, Clone)]
#[schemars(untagged)]
pub enum CatEntry {
    /// 組の名前（"commercial"・"precision"・"high"・"none"）
    Preset(String),
    /// 玉の公差の項目と rules
    Fields(CatFields),
}
via_value!(CatEntry, |v| match v {
    Value::String(s) => Ok(CatEntry::Preset(s)),
    v @ Value::Object(_) => from(v).map(CatEntry::Fields),
    x => Err(format!("an object, a set name or null ({x})").into()),
});

/// 組の名前の公差（くさびの面は base のまま）
pub fn preset(name: &str, base: LensTol) -> lensbench_core::Result<LensTol> {
    LensTol::preset(name).map(|t| LensTol {
        wedge_first: base.wedge_first,
        ..t
    })
}

impl LensEntry {
    pub fn apply(&self, base: LensTol) -> lensbench_core::Result<LensTol> {
        match self {
            LensEntry::Preset(p) => preset(p, base),
            LensEntry::Fields(f) => Ok(f.apply(match &f.preset {
                Some(p) => preset(p, base)?,
                None => base,
            })),
        }
    }
}

/// 個別の公差
#[derive(Deserialize, JsonSchema, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct TolItem {
    /// パラメータ（"3.t"・"wave" など。params とどちらか一方）
    pub param: Option<String>,
    /// パラメータの並び（同じずれを与える）
    pub params: Option<Vec<String>>,
    /// ±（lo・hi の代わり）
    pub pm: Option<f64>,
    /// ずれの下限（hi と組で書く。pm とどちらか一方）
    pub lo: Option<f64>,
    /// ずれの上限
    pub hi: Option<f64>,
    /// 比（false）
    pub relative: Option<bool>,
    /// 分布（省略は設定の dist）
    pub dist: Option<Dist>,
    /// 結果に出す名前（省略はパラメータの名前を + でつないだもの）
    pub label: Option<String>,
    /// パラメータごとにずれに掛ける数の並び
    pub scale: Option<Vec<f64>>,
    /// 効く構成の番号（1 から）の並び。省くと全構成に同じずれ
    pub configs: Option<Vec<usize>>,
    /// 面の不規則性（param が "3.irr" など、値は µm）の形にする Zernike の項。省けば球面収差と非点収差が半々で、値は PV
    pub zernike: Option<ZernTerms>,
}

/// 面の不規則性の形にする Zernike の項の範囲
#[derive(Deserialize, Serialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ZernTerms {
    /// 項の順。値の意味もこれで決まる
    pub order: ZernOrder,
    /// 最初の項（1 から）
    #[schemars(extend("x-min" = 1))]
    pub from: usize,
    /// 最後の項
    #[schemars(extend("x-min" = 1))]
    pub to: usize,
}

/// Zernike の項の順
#[derive(Deserialize, Serialize, JsonSchema, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ZernOrder {
    /// Standard（Noll の順、231 まで）。値は RMS で、試行では項の割合を乱数で決める（OpticStudio の TEZI）
    Standard,
    /// Fringe（37 まで）。どの項の係数も値/√(項の数)（OpticStudio の TEXI）
    Fringe,
}

/// 補償子: "9.t"・"G1.shift=-1:1" か {"param", "lo", "hi", "configs"}
#[derive(JsonSchema, Debug, Clone)]
#[schemars(untagged)]
pub enum VarSpec {
    /// "9.t" か、範囲つきの "G1.shift=-1:1"
    Text(String),
    /// オブジェクト
    Obj(VarObj),
}
via_value!(VarSpec, |v| match v {
    Value::String(s) => Ok(VarSpec::Text(s)),
    v @ Value::Object(_) => from(v).map(VarSpec::Obj),
    x => Err(format!("a compensator must be a string or an object ({x})").into()),
});

/// 補償子のオブジェクト
#[derive(Deserialize, JsonSchema, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct VarObj {
    /// パラメータの名前（"9.t" など）
    pub param: String,
    /// 動かす範囲の下限（省略は制限なし）
    pub lo: Option<f64>,
    /// 動かす範囲の上限（省略は制限なし）
    pub hi: Option<f64>,
    /// 効く構成の番号（1 から）の並び。省くと全構成で同じ値
    pub configs: Option<Vec<usize>>,
}

/// 補償子の 1 つか並び
#[derive(JsonSchema, Debug, Clone)]
#[schemars(untagged)]
pub enum Compensators {
    /// 1 つ
    One(VarSpec),
    /// 並び
    Many(Vec<VarSpec>),
}
via_value!(Compensators, |v| match v {
    Value::Array(a) => a
        .into_iter()
        .map(from)
        .collect::<Result<_, _>>()
        .map(Compensators::Many),
    v => from(v).map(Compensators::One),
});

impl Compensators {
    pub fn list(&self) -> Vec<&VarSpec> {
        match self {
            Compensators::One(v) => vec![v],
            Compensators::Many(a) => a.iter().collect(),
        }
    }
}
