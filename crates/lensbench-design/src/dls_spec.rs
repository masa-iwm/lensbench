//! 最適化（DLS）とズーム軌跡の設定の型（CLI の旗・serve の params・Python の引数の元）
//!
//! 既定値は [`OptimizeParams`]・[`ZoomParams`] の `Default` だけに書く。CLI の `default_value_t`、Python の引数の既定は
//! ここから取り（Python は試験で突き合わせる）、serve は JSON をこの型に読む。

use crate::var_link::{floor_gap, numbered, own_bounds, var_at, Place};
use lensbench_analysis::sweep::RmsRef;
use lensbench_core::param::{Kind, Param};
use lensbench_core::{Error, Result, SurfList, SurfSel, System};
use lensbench_optim::zoom::{TargetMethod, ZoomSpec};
use lensbench_optim::{DefaultMerit, DlsOpts, JacMode, ParaxQ, Problem, Quad, TermKind, Var};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::fmt;
use std::str::FromStr;

/// 変数: "7.t"、範囲つき "7.t=0.5:3"（片側は "7.t=0.5:"・"7.t=:3"）、または {"name", "lo", "hi", "configs"}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VarSpec {
    /// 名前（範囲は "=lo:hi" で書ける）
    Name(String),
    /// 名前と範囲・効く構成
    Full {
        name: String,
        /// 下限（null・省略で下限なし）
        #[serde(default)]
        lo: Option<f64>,
        /// 上限
        #[serde(default)]
        hi: Option<f64>,
        /// 効く構成の番号（1 始まり。省略ですべての構成）。最適化だけ
        #[serde(default)]
        configs: Option<Vec<usize>>,
    },
}

/// 変数を読んだもの
#[derive(Debug, Clone, PartialEq)]
pub struct VarDef {
    pub name: String,
    pub lo: f64,
    pub hi: f64,
    /// 効く構成（0 始まり。None ですべて）
    pub configs: Option<Vec<usize>>,
}

impl From<&str> for VarSpec {
    fn from(s: &str) -> Self {
        VarSpec::Name(s.to_string())
    }
}

impl VarSpec {
    /// 文字の書き方（"7.t"・"7.t=lo:hi"）の並びを読み、範囲の書き方を確かめる
    pub fn parse_all(v: &[String]) -> Result<Vec<VarSpec>> {
        let v: Vec<VarSpec> = v.iter().map(|x| VarSpec::from(x.as_str())).collect();
        v.iter().try_for_each(|x| x.resolve(1).map(drop))?;
        Ok(v)
    }

    /// 名前と範囲を読む（構成の番号は 1〜n_configs を確かめて 0 始まりに）
    pub fn resolve(&self, n_configs: usize) -> Result<VarDef> {
        match self {
            VarSpec::Name(v) => {
                let (name, range) = match v.split_once('=') {
                    Some((a, b)) => (a.trim(), Some(b)),
                    None => (v.trim(), None),
                };
                let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
                if let Some(r) = range {
                    let (a, b) = r.split_once(':').ok_or_else(|| {
                        Error::Invalid(format!("the range of variable {v} is min:max"))
                    })?;
                    let num = |t: &str, d: f64| -> Result<f64> {
                        let t = t.trim();
                        if t.is_empty() {
                            Ok(d)
                        } else {
                            t.parse().map_err(|_| {
                                Error::Invalid(format!("range {t} of variable {v} can't be read"))
                            })
                        }
                    };
                    lo = num(a, lo)?;
                    hi = num(b, hi)?;
                }
                Ok(VarDef {
                    name: name.to_string(),
                    lo,
                    hi,
                    configs: None,
                })
            }
            VarSpec::Full {
                name,
                lo,
                hi,
                configs,
            } => {
                let configs = configs
                    .as_ref()
                    .map(|c| {
                        c.iter()
                            .map(|&k| {
                                if k >= 1 && k <= n_configs {
                                    Ok(k - 1)
                                } else {
                                    Err(Error::Invalid(format!(
                                        "configs of variable {name}: {k} (1 to {n_configs})"
                                    )))
                                }
                            })
                            .collect::<Result<Vec<_>>>()
                    })
                    .transpose()?;
                Ok(VarDef {
                    name: name.clone(),
                    lo: lo.unwrap_or(f64::NEG_INFINITY),
                    hi: hi.unwrap_or(f64::INFINITY),
                    configs,
                })
            }
        }
    }
}

/// 範囲を書いていない変数（名前だけ、範囲の両側を省いたもの）に、プロジェクトの `ranges` の範囲を入れる
/// （[`lensbench_project::Project::var_range`]）。states は最適化する構成ごとの状態（光束）の名前（None は状態を
/// 当てないプロジェクト、空なら 1 つの None）。偏心・傾きの範囲は構成の状態を当てた今の値からの動きなので、変数が
/// 効く構成（変数の configs、省けば全部）で今の値が違えば 1 つの範囲で書けず、入れずに注意を返す（範囲を書いてもらう）。
/// .zmx・系ファイルの系では何もしない
pub fn fill_ranges(
    vars: &mut [VarSpec],
    p: Option<&lensbench_project::Project>,
    states: &[Option<String>],
) -> Vec<String> {
    let mut notes = Vec::new();
    let Some(p) = p else {
        return notes;
    };
    let none = [None];
    let states = if states.is_empty() { &none[..] } else { states };
    // 状態を当てたプロジェクトは状態ごとに 1 度だけ
    let mut applied: Vec<(Option<String>, Option<lensbench_project::Project>)> = Vec::new();
    for v in vars.iter_mut() {
        let (name, configs) = match v {
            VarSpec::Name(n) if !n.contains('=') => (n.trim().to_string(), None),
            VarSpec::Full {
                name,
                lo: None,
                hi: None,
                configs,
            } => (name.clone(), configs.clone()),
            _ => continue,
        };
        let on: Vec<&Option<String>> = match &configs {
            Some(ks) if ks.iter().all(|&k| (1..=states.len()).contains(&k)) => {
                ks.iter().map(|&k| &states[k - 1]).collect()
            }
            _ => states.iter().collect(),
        };
        let mut range: Option<(f64, f64)> = None;
        let mut differ = false;
        for st in on {
            let i = match applied.iter().position(|(n, _)| n == st) {
                Some(i) => i,
                None => {
                    let q = match st {
                        Some(n) => p.with_state(n).ok(),
                        None => Some(p.clone()),
                    };
                    applied.push((st.clone(), q));
                    applied.len() - 1
                }
            };
            let Some((lo, hi)) = applied[i].1.as_ref().and_then(|q| q.var_range(&name)) else {
                continue;
            };
            match range {
                Some(r) if r != (lo, hi) => differ = true,
                _ => range = Some((lo, hi)),
            }
        }
        if differ {
            notes.push(format!(
                "{name}: the states move it to different values, so its range in ranges isn't used (give the range with the variable)"
            ));
            continue;
        }
        if let Some((lo, hi)) = range {
            *v = VarSpec::Full {
                name,
                lo: lo.is_finite().then_some(lo),
                hi: hi.is_finite().then_some(hi),
                configs,
            };
        }
    }
    notes
}

macro_rules! str_enum {
    ($(#[$m:meta])* $name:ident ($label:literal) { $($(#[$vm:meta])* $v:ident = $s:literal $(| $alias:literal)*),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, JsonSchema)]
        #[serde(rename_all = "lowercase")]
        pub enum $name {
            $($(#[$vm])* $v),+
        }
        impl $name {
            /// 選べる名前
            pub const NAMES: &'static [&'static str] = &[$($s),+];
            pub fn as_str(self) -> &'static str {
                match self { $($name::$v => $s),+ }
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
        impl FromStr for $name {
            type Err = String;
            fn from_str(s: &str) -> std::result::Result<Self, String> {
                match s.to_ascii_lowercase().as_str() {
                    $($s $(| $alias)* => Ok($name::$v),)+
                    _ => Err(format!("{s} (one of {})", Self::NAMES.join(", "))),
                }
            }
        }
        /// 名前（大文字・別名も）を読み、誤りには欄の名前を付ける（serve の誤りでどの欄か分かるように）
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                s.parse()
                    .map_err(|e| serde::de::Error::custom(format!("{}: {e}", $label)))
            }
        }
    };
}

str_enum!(
    /// 既定の評価関数（全視野・全波長の RMS）
    Merit ("merit") {
        /// RMS スポット
        #[default]
        Spot = "spot",
        /// RMS 波面
        Wavefront = "wavefront",
        /// なし（足した項だけ）
        None = "none",
    }
);

str_enum!(
    /// 像の評価関数（ズーム軌跡。なしは選べない）
    ImageMerit ("merit") {
        #[default]
        Spot = "spot",
        Wavefront = "wavefront",
    }
);

str_enum!(
    /// RMS の基準
    Reference ("reference") {
        /// 重心
        #[default]
        Centroid = "centroid",
        /// 主光線
        Chief = "chief",
    }
);

str_enum!(
    /// ヤコビアンの求め方
    Jac ("jac") {
        /// 解析的な列が 16 以上の項は解析的、少ない項は中心差分
        #[default]
        Auto = "auto",
        /// すべて中心差分
        Fd = "fd",
        /// すべて前進差分
        Forward = "forward",
    }
);

str_enum!(
    /// ズーム軌跡の近軸量の目標の満たし方
    ZoomMethod ("method") {
        /// 罰金: 目標の項の重みを上げる
        Penalty = "penalty",
        /// 拡大ラグランジュ法: 項の目標をずらす
        #[default]
        Lagrange = "lagrange",
    }
);

impl From<ZoomMethod> for TargetMethod {
    fn from(m: ZoomMethod) -> TargetMethod {
        match m {
            ZoomMethod::Penalty => TargetMethod::Penalty,
            ZoomMethod::Lagrange => TargetMethod::Lagrange,
        }
    }
}

/// 選べる DLS の設定（[`DlsOpts`] の qr・gtol・active_set。optimize・zoom）
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DlsChoice {
    /// 一歩を QR で解く
    pub qr: bool,
    /// 勾配の判定（0 は判定しない）
    pub gtol: f64,
    /// 境界の有効制約法
    pub active_set: bool,
}

impl DlsChoice {
    /// 反復の上限 iters の DLS の設定（ほかは既定）
    pub fn opts(self, iters: usize) -> DlsOpts {
        DlsOpts {
            max_iter: iters,
            qr: self.qr,
            gtol: self.gtol,
            active_set: self.active_set,
            ..Default::default()
        }
    }
}

impl From<Reference> for RmsRef {
    fn from(r: Reference) -> RmsRef {
        match r {
            Reference::Centroid => RmsRef::Centroid,
            Reference::Chief => RmsRef::Chief,
        }
    }
}

impl From<Jac> for JacMode {
    fn from(j: Jac) -> JacMode {
        match j {
            Jac::Auto => JacMode::Auto,
            Jac::Fd => JacMode::FiniteDiff,
            Jac::Forward => JacMode::Forward,
        }
    }
}

impl From<ImageMerit> for DefaultMerit {
    fn from(m: ImageMerit) -> DefaultMerit {
        match m {
            ImageMerit::Spot => DefaultMerit::Spot,
            ImageMerit::Wavefront => DefaultMerit::Wavefront,
        }
    }
}

impl Merit {
    pub fn default_merit(self) -> Option<DefaultMerit> {
        match self {
            Merit::Spot => Some(DefaultMerit::Spot),
            Merit::Wavefront => Some(DefaultMerit::Wavefront),
            Merit::None => None,
        }
    }
}

/// 0 以上の数（gtol）。負の数と NaN は誤り（CLI の旗・serve の params で使い方の誤りにする）
pub fn non_negative(v: f64) -> std::result::Result<f64, String> {
    if v.is_nan() || v < 0.0 {
        Err(format!("must be 0 or more ({v})"))
    } else {
        Ok(v)
    }
}

/// CLI の旗の値（0 以上の数）。数でなければ数の読みの誤りのまま
pub fn parse_non_negative(
    s: &str,
) -> std::result::Result<f64, Box<dyn std::error::Error + Send + Sync>> {
    Ok(non_negative(s.trim().parse()?)?)
}

fn non_negative_de<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<f64, D::Error> {
    non_negative(f64::deserialize(d)?).map_err(serde::de::Error::custom)
}

/// null は none（なし）として読む
fn merit_or_null<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Merit, D::Error> {
    Ok(Option::<Merit>::deserialize(d)?.unwrap_or(Merit::None))
}

/// 並び（null は空、並びでない値 1 つは 1 つの並び。serve の以前の書き方も通す）
fn seq<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Vec<T>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany<T> {
        Many(Vec<T>),
        One(T),
    }
    Ok(match Option::<OneOrMany<T>>::deserialize(d)? {
        None => Vec::new(),
        Some(OneOrMany::Many(v)) => v,
        Some(OneOrMany::One(x)) => vec![x],
    })
}

/// JSON の設定を読む。誤りにはどの鍵の値かを付ける（serde の型の誤りは鍵の名前を言わないので、鍵ごとに読み直して探す）
pub fn read<T: serde::de::DeserializeOwned>(v: &Value) -> lensbench_core::Result<T> {
    let e = match serde_json::from_value(v.clone()) {
        Ok(t) => return Ok(t),
        Err(e) => e.to_string(),
    };
    let bad = v.as_object().and_then(|o| {
        o.iter()
            .find(|(k, x)| {
                let one = Value::Object([((*k).clone(), (*x).clone())].into_iter().collect());
                serde_json::from_value::<T>(one).is_err()
            })
            .map(|(k, _)| k.clone())
    });
    Err(match bad {
        // 項の並びの誤りは何番目の項かを言う（"term 2: …"）ので鍵の名前は付けない
        Some(k)
            if !e.starts_with(&format!("{k}:"))
                && !e.contains(&format!("`{k}`"))
                && !(k == "terms" && e.starts_with("term ")) =>
        {
            format!("{k}: {e}").into()
        }
        _ => e.into(),
    })
}

/// 最適化（DLS）の設定。CLI の `optimize`・serve の `optimize`・Python の `System.optimize`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct OptimizeParams {
    /// 変数（"7.t"・"7.t=0.5:3"・{"name", "lo", "hi", "configs"}）
    #[serde(deserialize_with = "seq")]
    pub vars: Vec<VarSpec>,
    /// 既定の評価関数: spot・wavefront・none（null も none）
    #[serde(deserialize_with = "merit_or_null")]
    pub merit: Merit,
    /// 足す項（評価関数の項の並び。読む段で型にする）
    #[serde(deserialize_with = "crate::merit_term::seq")]
    #[schemars(with = "Vec<serde_json::Value>")]
    pub terms: Vec<crate::merit_term::MeritTerm>,
    /// 基準
    pub reference: Reference,
    /// 瞳のガウス求積のリング数
    #[schemars(extend("x-min" = 1))]
    pub rings: usize,
    /// 反復の上限
    #[schemars(extend("x-min" = 1))]
    pub iters: usize,
    /// ヤコビアンの求め方
    pub jac: Jac,
    /// 構成（.zmx の構成の番号かプロジェクトの状態の名前）の並び。省けば読み込んだ系だけ（serve）
    #[serde(deserialize_with = "seq")]
    pub configs: Vec<Value>,
    /// 最適化した値を読み込んだ系に当てる（serve）
    pub apply: bool,
    /// 一歩を正規方程式でなく QR で解く
    pub qr: bool,
    /// 残差と変数の列の余弦の最大がこれより小さければ止める（0 は判定しない）
    #[schemars(extend("x-min" = 0))]
    #[serde(deserialize_with = "non_negative_de")]
    pub gtol: f64,
    /// 境界: 範囲を出る変数を境界に止めて残りを解き直す（成分ごとに切らずに）
    pub active_set: bool,
    /// 止まった光線（全反射・面に届かない）をけられた光線と同じく除いて評価する（既定は評価できない誤り）
    pub stopped_as_vignetted: bool,
    /// 大域の探索の始点の数（今の値の始点を含む。0・1 は局所の最適化だけ）
    pub starts: usize,
    /// 大域の探索の乱数の種
    pub seed: u64,
    /// 大域の探索で残す解の数
    #[schemars(extend("x-min" = 1))]
    pub keep: usize,
    /// 大域の探索で範囲の無い変数を振る幅（目安の大きさ max(|値|, 種類ごとの目安) に対する比）
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub spread: f64,
    /// Hammer（省けばしない）: 局所の最適化か大域の探索の後に、良い解の変数を大きく振っては詰めることを繰り返す
    /// （[`lensbench_optim::hammer`]）。seed・keep・spread はこの設定と共通
    pub hammer: Option<HammerParams>,
    /// ガラスの置き換え（省けばしない）。最適化（大域の探索・Hammer）の後に、面のガラスをカタログのガラスから選ぶ
    pub glass: Option<GlassParams>,
    /// どの面を非球面にするかの探索（省けばしない）。すべての最適化の後に、面ごとに偶数次非球面にして並べる
    /// （[`lensbench_optim::asphere`]。結果の系は変えない）
    pub best_asphere: Option<AsphereParams>,
}

/// どの面を非球面にするかの探索の設定（[`OptimizeParams::best_asphere`]、[`lensbench_optim::AsphereOpts`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AsphereParams {
    /// 候補の面（番号か名前。空なら、屈折するか反射する標準面・偶数次非球面のすべて）
    pub surfaces: SurfList,
    /// 偶数次の係数の数の最大（1〜7。r⁴ から）。段ごとに 1 つずつ足して試す
    #[schemars(extend("x-min" = 1, "x-max" = 7))]
    pub terms: usize,
    /// 円錐係数も変数にする（段 0 は円錐係数だけ）
    pub conic: bool,
}

impl Default for AsphereParams {
    fn default() -> Self {
        let d = lensbench_optim::AsphereOpts::default();
        AsphereParams {
            surfaces: SurfList(d.surfaces.into_iter().map(Into::into).collect()),
            terms: d.terms,
            conic: d.conic,
        }
    }
}

/// Hammer の設定（[`OptimizeParams::hammer`]、[`lensbench_optim::HammerOpts`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct HammerParams {
    /// 回りの上限（0 は上限なし。時間の上限か中断で止める）
    pub rounds: usize,
    /// 時間の上限 [s]（0 は上限なし。回りの終わりで見る）
    #[schemars(extend("x-min" = 0))]
    #[serde(deserialize_with = "non_negative_de")]
    pub seconds: f64,
    /// 1 回りの試しの数
    #[schemars(extend("x-min" = 1))]
    pub batch: usize,
    /// 悪くなる解を受け入れる温度の初め（評価関数の悪くなった比に対して。0 は良くなる解だけ）
    #[schemars(extend("x-min" = 0))]
    #[serde(deserialize_with = "non_negative_de")]
    pub temperature: f64,
    /// 最良の解が良くならない回りがこれだけ続いたら、最良の解へ戻って幅・温度を初めに戻す
    #[schemars(extend("x-min" = 1))]
    pub patience: usize,
}

impl Default for HammerParams {
    fn default() -> Self {
        let d = lensbench_optim::HammerOpts::default();
        HammerParams {
            rounds: d.rounds,
            seconds: d.seconds,
            batch: d.batch,
            temperature: d.temperature,
            patience: d.patience,
        }
    }
}

/// ガラスの置き換えの設定（[`OptimizeParams::glass`]、[`crate::glass_sub`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct GlassParams {
    /// 置き換える面（番号か名前）
    pub surfaces: SurfList,
    /// 候補のカタログ（"SCHOTT" など。省けば系の読み込んだガラス）
    #[serde(deserialize_with = "seq")]
    pub catalogs: Vec<String>,
    /// 面ごとに比べる候補の数（今の実効の nd・vd に近い順）
    #[schemars(extend("x-min" = 1))]
    pub candidates: usize,
    /// 面を一巡する回数の上限
    #[schemars(extend("x-min" = 1))]
    pub passes: usize,
    /// 候補の相対価格の上限（AGF の OD の 1 番目。値の無いガラスは除かない）
    pub max_cost: Option<f64>,
    /// 候補の耐候性 CR の等級の上限（AGF の OD の 2 番目。値の無いガラスは除かない）
    pub max_cr: Option<f64>,
    /// 耐汚染性 FR の等級の上限（OD の 3 番目）
    pub max_fr: Option<f64>,
    /// 耐酸性 SR の等級の上限（OD の 4 番目）
    pub max_sr: Option<f64>,
    /// 耐アルカリ性 AR の等級の上限（OD の 5 番目）
    pub max_ar: Option<f64>,
    /// 耐リン酸塩性 PR の等級の上限（OD の 6 番目）
    pub max_pr: Option<f64>,
    /// 使ってよいカタログの状態（"standard"・"preferred"・"obsolete"・"special"・"melt"。空ならすべて。状態の無いガラスは除かない）
    #[serde(deserialize_with = "seq")]
    pub status: Vec<String>,
    /// 候補から除くガラスの名前（大文字小文字は問わない。`名前@カタログ` ならそのカタログのものだけ）
    #[serde(deserialize_with = "seq")]
    pub exclude: Vec<String>,
    /// 上限を入れた性質に値の無いガラスを除く（OpticStudio の Exclude Glasses With Incomplete Data。相対価格・CR・SR・AR・PR の
    /// 0 も値なし、FR の 0 は等級）
    pub exclude_incomplete: bool,
    /// 近さ (Δnd / nd_step)² + (Δvd / vd_step)² の nd の刻み
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub nd_step: f64,
    /// 近さの vd の刻み
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub vd_step: f64,
    /// 近さに (ΔPgF / dpgf_step)² を足す（省けば ΔPgF は見ない）
    pub dpgf_step: Option<f64>,
}

impl GlassParams {
    /// 候補の絞り込み
    pub fn filter(&self) -> Result<crate::glass_sub::GlassFilter> {
        let status = if self.status.is_empty() {
            None
        } else {
            Some(
                self.status
                    .iter()
                    .map(|x| crate::glass_sub::GlassFilter::status_of(x))
                    .collect::<Result<Vec<u8>>>()?,
            )
        };
        Ok(crate::glass_sub::GlassFilter {
            max_cost: self.max_cost,
            max_resist: [
                self.max_cr,
                self.max_fr,
                self.max_sr,
                self.max_ar,
                self.max_pr,
            ],
            status,
            exclude: self.exclude.clone(),
            exclude_incomplete: self.exclude_incomplete,
        })
    }

    /// 系 s での候補の絞り込み: 絞り込みの欄（上限・状態・除く名前・値の無いガラスを除く）を何も書いていなければ、系の
    /// ガラス置換のテンプレート（.zmx の GSTD、使う設定のとき）。書いていればその欄だけ
    pub fn filter_for(&self, s: &lensbench_core::System) -> Result<crate::glass_sub::GlassFilter> {
        let f = self.filter()?;
        if f.is_empty() {
            if let Some(t) = crate::glass_sub::GlassFilter::from_template(&s.glass_template) {
                return Ok(t);
            }
        }
        Ok(f)
    }

    /// 近さの刻み
    pub fn closeness(&self) -> crate::glass_sub::Closeness {
        crate::glass_sub::Closeness {
            nd_step: self.nd_step,
            vd_step: self.vd_step,
            dpgf_step: self.dpgf_step,
        }
    }
}

impl Default for GlassParams {
    fn default() -> Self {
        GlassParams {
            surfaces: SurfList::default(),
            catalogs: Vec::new(),
            candidates: 8,
            passes: 2,
            max_cost: None,
            max_cr: None,
            max_fr: None,
            max_sr: None,
            max_ar: None,
            max_pr: None,
            status: Vec::new(),
            exclude: Vec::new(),
            exclude_incomplete: false,
            nd_step: 0.01,
            vd_step: 1.0,
            dpgf_step: None,
        }
    }
}

/// [`OptimizeParams::run`] の結果
#[derive(Debug, Clone)]
pub struct OptimizeRun {
    /// 最後の問題（ガラスの置き換えで dn・disp の変数を外したもの。構成は最適化した系）
    pub problem: Problem,
    /// 最良の局所の最適化の結果（x0・merit0 は今の値のもので元の問題の変数の並び）。x は最後の問題の変数の並び
    /// （元の問題の変数の並びの値は [`OptimizeRun::x`]）
    pub result: lensbench_optim::DlsResult,
    /// 元の問題の変数ごとの最後の値（ガラスの置き換えで外した dn・disp は 0）
    pub x: Vec<f64>,
    /// 大域の探索の結果（回したとき）
    pub global: Option<lensbench_optim::GlobalResult>,
    /// Hammer の結果（回したとき。x0・merit0 は今の値のもの）
    pub hammer: Option<lensbench_optim::HammerResult>,
    /// ガラスの置き換えの記録（回したとき）
    pub glass: Option<GlassRun>,
    /// どの面を非球面にするかの探索の結果（回したとき。変数の値 x は最後の問題の変数の並び）
    pub asphere: Option<lensbench_optim::AsphereResult>,
}

/// けられの確かめで、評価関数のリングの数を増やす倍率と、増やした後の最少の数
const DENSE: usize = 4;
const DENSE_MIN: usize = 12;

/// けられの確かめで、リングを増やした値とこの比より違えば知らせる
const DENSE_TOL: f64 = 0.1;

impl OptimizeRun {
    /// 結果を読むときの注意: 範囲の外にあった今の値、今の系より悪い結果、けられの境を捉えられていない評価関数。
    /// p は元の問題、names はその変数の名前（[`OptimizeParams::var_names`]）
    pub fn notes(&self, p: &Problem, names: &[String]) -> Vec<String> {
        let r = &self.result;
        let mut out = Vec::new();
        for ((v, n), &x) in p.vars.iter().zip(names).zip(&r.x0) {
            if x < v.lo || x > v.hi {
                let own = |x: f64| lensbench_core::text::fmt_num(v.own_value(x));
                out.push(format!(
                    "{}: the current value {} is outside its range, so the search started from the end of the range, {}",
                    n,
                    own(x),
                    own(x.clamp(v.lo, v.hi))
                ));
            }
        }
        if r.merit > r.merit0 {
            out.push("the result is worse than the current system".into());
        }
        out.extend(self.coarse());
        out
    }

    /// けられがあり、既定の並べ方の瞳の光線（[`Quad::Lensbench`]）のリングを増やすと評価関数の値が変わるなら、その注意
    /// （少ないリングでは、けられの境がリングの間に落ちて捉えられない）
    fn coarse(&self) -> Option<String> {
        if self.result.stop == lensbench_optim::Stop::Cancelled {
            return None;
        }
        let mut q = self.problem.clone();
        let mut from = None;
        for t in &mut q.terms {
            if let TermKind::Spot {
                rings,
                quad: Quad::Lensbench,
                ..
            }
            | TermKind::Wavefront {
                rings,
                quad: Quad::Lensbench,
                ..
            } = &mut t.kind
            {
                if *rings < DENSE_MIN {
                    from = Some(from.map_or(*rings, |n: usize| n.min(*rings)));
                    *rings = (DENSE * *rings).max(DENSE_MIN);
                }
            }
        }
        let from = from?;
        let x = &self.result.x;
        let cut = q.ray_counts(x).ok()?;
        if !cut.iter().flatten().any(|c| c.vignetted > 0) {
            return None;
        }
        let (now, dense) = (self.result.merit, q.merit(x).ok()?);
        let d = dense / now - 1.0;
        let change = format!("{:+.0}", 100.0 * d);
        (d.is_finite() && d.abs() > DENSE_TOL).then(|| {
            format!(
                "vignetting: {} pupil rings are too few to follow the edge of the clipped beam (with more rings the merit changes by {} %; increase the rings)",
                from,
                change
            )
        })
    }
}

/// ガラスの置き換えの記録
#[derive(Debug, Clone)]
pub struct GlassRun {
    pub changes: Vec<crate::glass_sub::GlassChange>,
    /// 評価した候補の数
    pub tried: usize,
    /// 面ごとの最後の材料の名前（置き換える面の順。最初の構成の材料）
    pub materials: Vec<(usize, String)>,
    /// 最後の材料が構成で違う面の、構成ごとの材料の名前（問題の構成の順）
    pub config_materials: Vec<(usize, Vec<String>)>,
    /// 置き換えた面の、変数でない屈折率のずれ・分散の変化（"5.dn" など）と置き換える前の値。置き換えで 0 にした
    pub reset: Vec<(String, f64)>,
    /// 置き換える前の評価関数の値
    pub merit_before: f64,
}

impl Default for OptimizeParams {
    fn default() -> Self {
        OptimizeParams {
            vars: Vec::new(),
            merit: Merit::Spot,
            terms: Vec::new(),
            reference: Reference::Centroid,
            rings: 3,
            iters: 50,
            jac: Jac::Auto,
            configs: Vec::new(),
            apply: false,
            qr: false,
            gtol: 0.0,
            active_set: false,
            stopped_as_vignetted: false,
            starts: 0,
            seed: 1,
            keep: 5,
            spread: 0.5,
            hammer: None,
            glass: None,
            best_asphere: None,
        }
    }
}

impl OptimizeParams {
    /// 大域の探索の設定（starts が 2 以上のとき）
    pub fn global_opts(&self) -> Option<lensbench_optim::GlobalOpts> {
        (self.starts >= 2).then(|| lensbench_optim::GlobalOpts {
            starts: self.starts,
            keep: self.keep,
            seed: self.seed,
            spread: self.spread,
            local: self.dls_opts(),
        })
    }

    /// Hammer の設定（[`OptimizeParams::hammer`] があるとき）。rounds も seconds も 0（中断まで回す）でもそのまま通す:
    /// この型を JSON から読むのは中断できる serve・GUI だけ。止める手段の無い CLI の optimize（`--hammer-*`）と
    /// Python の optimize（`hammer`）は、それぞれ設定を作る所で断る
    pub fn hammer_opts(&self) -> Option<lensbench_optim::HammerOpts> {
        self.hammer.as_ref().map(|h| lensbench_optim::HammerOpts {
            rounds: h.rounds,
            seconds: h.seconds,
            batch: h.batch,
            keep: self.keep,
            seed: self.seed,
            spread: self.spread,
            temperature: h.temperature,
            patience: h.patience,
            local: self.dls_opts(),
        })
    }

    /// 最適化を回す: 局所の最適化か大域の探索（[`OptimizeParams::starts`]）、Hammer（[`OptimizeParams::hammer`]、その解から）、
    /// 続けてガラスの置き換え（[`OptimizeParams::glass`]）、どの面を非球面にするかの探索（[`OptimizeParams::best_asphere`]）。
    /// 進み具合は、局所の最適化なら反復ごと、大域の探索なら始点ごと、Hammer なら試しごとに知らせる（ガラスの置き換えは知らせない）
    pub fn run(&self, p: &Problem) -> Result<OptimizeRun> {
        self.run_in(p, &[])
    }

    /// [`OptimizeParams::run`]。ガラスの置き換えの候補のカタログを、フォルダ glass_dirs（の後に既定のフォルダ）から探す
    pub fn run_in(&self, p: &Problem, glass_dirs: &[std::path::PathBuf]) -> Result<OptimizeRun> {
        let o = self.dls_opts();
        let (mut result, global, hammer) = match (self.global_opts(), self.hammer_opts()) {
            (Some(g), h) => {
                let r = lensbench_optim::global_search(p, &g)?;
                let mut best = r.best.clone();
                // 大域の探索の最良の解から Hammer（止めたら回さない）
                let mut hr = None;
                if let (Some(h), false) = (h, best.stop == lensbench_optim::Stop::Cancelled) {
                    let q = p.with_configs(p.systems(&best.x)?);
                    // Hammer の試し 0 は大域の探索の最良の解から詰め直すので、その最良はこれ以下
                    let mut x = lensbench_optim::hammer(&q, &h)?;
                    x.best.x0 = best.x0.clone();
                    x.best.merit0 = best.merit0;
                    best = x.best.clone();
                    hr = Some(x);
                }
                (best, Some(r), hr)
            }
            (None, Some(h)) => {
                let x = lensbench_optim::hammer(p, &h)?;
                (x.best.clone(), None, Some(x))
            }
            (None, None) => (lensbench_optim::dls(p, &o)?, None, None),
        };
        let mut problem = p.clone();
        let mut glass = None;
        let cancelled = result.stop == lensbench_optim::Stop::Cancelled;
        if let (Some(gp), false) = (&self.glass, cancelled) {
            let faces = same_surfaces(&gp.surfaces, &p.configs)?;
            let pool = crate::glass_sub::candidate_pool(&p.configs[0], &gp.catalogs, glass_dirs)?;
            let go = crate::glass_sub::GlassSubOpts {
                surfaces: faces.clone(),
                glasses: pool,
                candidates: gp.candidates,
                passes: gp.passes,
                local: o,
                filter: gp.filter_for(&p.configs[0])?,
                closeness: gp.closeness(),
            };
            let merit_before = result.merit;
            let g = match lensbench_core::par::with_progress(None, || {
                crate::glass_sub::substitute(p, &result.x, &go)
            }) {
                Ok(g) => g,
                // 止めたら置き換える前の結果を返す
                Err(Error::Cancelled) => {
                    result.stop = lensbench_optim::Stop::Cancelled;
                    let x = result.x.clone();
                    return Ok(OptimizeRun {
                        problem,
                        result,
                        x,
                        global,
                        hammer,
                        glass: None,
                        asphere: None,
                    });
                }
                Err(e) => return Err(e),
            };
            let mut r = g.result;
            r.x0 = result.x0.clone();
            r.merit0 = result.merit0;
            let materials = faces
                .iter()
                .map(|&j| (j, g.problem.configs[0].surfaces[j].mat.name()))
                .collect();
            let config_materials = faces
                .iter()
                .filter_map(|&j| {
                    let v: Vec<String> = g
                        .problem
                        .configs
                        .iter()
                        .map(|c| c.surfaces[j].mat.name())
                        .collect();
                    v.iter().any(|m| *m != v[0]).then_some((j, v))
                })
                .collect();
            // 置き換えた面の固定の dn・disp（変数のものは結果の値で当たる）
            let mut reset = Vec::new();
            let s0 = &p.configs[0];
            for j in faces
                .iter()
                .filter(|j| g.changes.iter().any(|c| c.surface == **j))
            {
                for (k, v) in [("dn", s0.surfaces[*j].dn), ("disp", s0.surfaces[*j].disp)] {
                    let var = p.vars.iter().any(|x| {
                        !x.param.kind.is_unit()
                            && x.param.index() == *j
                            && x.param.kind == if k == "dn" { Kind::Dn } else { Kind::Disp }
                    });
                    if v != 0.0 && !var {
                        reset.push((format!("{j}.{k}"), v));
                    }
                }
            }
            glass = Some(GlassRun {
                changes: g.changes,
                tried: g.tried,
                materials,
                config_materials,
                reset,
                merit_before,
            });
            if !glass.as_ref().is_some_and(|x| x.changes.is_empty()) {
                result = r;
                problem = g.problem;
            }
        }
        let x = p
            .vars
            .iter()
            .map(|v| {
                problem
                    .vars
                    .iter()
                    .position(|u| u == v)
                    .map_or(0.0, |i| result.x[i])
            })
            .collect();
        // どの面を非球面にするか（止めたなら回さない。止めたらそこまでの結果を返す）
        let mut asphere = None;
        if let (Some(ap), false) = (
            &self.best_asphere,
            result.stop == lensbench_optim::Stop::Cancelled,
        ) {
            let ao = lensbench_optim::AsphereOpts {
                surfaces: same_surfaces(&ap.surfaces, &problem.configs)?,
                terms: ap.terms,
                conic: ap.conic,
                local: o,
            };
            match lensbench_core::par::with_progress(None, || {
                lensbench_optim::best_asphere(&problem, &result.x, &ao)
            }) {
                Ok(a) => asphere = Some(a),
                Err(Error::Cancelled) => result.stop = lensbench_optim::Stop::Cancelled,
                Err(e) => return Err(e),
            }
        }
        Ok(OptimizeRun {
            problem,
            result,
            x,
            global,
            hammer,
            glass,
            asphere,
        })
    }

    /// [`Self::problem_with`] で作った問題 p の変数の表示名（変数の順）。ブロックの面の変数（`L:0.c`）は指定の名前、
    /// ほかは効く最初の構成の系のパラメータの名前
    pub fn var_names(&self, p: &Problem) -> Vec<String> {
        p.vars
            .iter()
            .enumerate()
            .map(|(q, v)| {
                let face = self
                    .vars
                    .get(q)
                    .and_then(|s| s.resolve(p.configs.len()).ok())
                    .filter(|d| lensbench_project::face_var(&d.name).is_some());
                match face {
                    Some(d) => d.name.trim().to_string(),
                    None => {
                        let c = v
                            .configs
                            .as_ref()
                            .and_then(|c| c.first().copied())
                            .unwrap_or(0);
                        p.configs[c.min(p.configs.len() - 1)].param_name(v.param)
                    }
                }
            })
            .collect()
    }

    /// 変数の値 x の、名前（[`Self::var_names`]）の指す物だけの値: 光の進む向きで書いた面の形・厚さで、同じ面の厚さに
    /// 入っているほかの間隔・群の移動の分を除く。構成によらず、プロジェクトのその項目に書ける
    pub fn own_values(&self, p: &Problem, x: &[f64]) -> Vec<f64> {
        let by_number = |q: usize| {
            let d = self
                .vars
                .get(q)
                .and_then(|s| s.resolve(p.configs.len()).ok());
            d.is_some_and(|d| numbered(&d.name))
        };
        (p.vars.iter().zip(x).enumerate())
            .map(|(q, (v, &x))| {
                if !by_number(q) {
                    return v.own_value(x);
                }
                let c = v.configs.as_ref().and_then(|c| c.first().copied());
                let s = &p.configs[c.unwrap_or(0).min(p.configs.len() - 1)];
                let rest = s.param_rest(&s.param_name(v.param)).unwrap_or(0.0);
                s.light_sign(v.param) * x - rest
            })
            .collect()
    }

    /// 問題を作る（変数・既定の評価関数・terms の項・ヤコビアン）。返す数は既定の評価関数の項の数
    /// （terms の項はその後ろ）。呼び手は返した後に項を足してから [`Problem::check`] する
    pub fn problem(&self, systems: Vec<System>) -> Result<(Problem, usize)> {
        self.problem_with(systems, &[])
    }

    /// [`Self::problem`] で、構成ごとのプロジェクトのブロックの面の範囲（[`lensbench_project::block_spans`]、構成の順。
    /// プロジェクトでない構成は空）を渡したもの。変数の名前 `ブロック:面.種類`（例 `L:0.c`）は、構成ごとにそのブロックの
    /// 面が通るすべての面（光束ごとに番号が違う面・往復の 2 面）に同じ値を当てる
    pub fn problem_with(
        &self,
        systems: Vec<System>,
        spans: &[Vec<lensbench_project::BlockSpans>],
    ) -> Result<(Problem, usize)> {
        let mut p = Problem::new(systems);
        for v in &self.vars {
            let d = v.resolve(p.configs.len())?;
            if let Some(face) = lensbench_project::face_var(&d.name) {
                let v = face_variable(&mut p.configs, spans, &d, face)?;
                p.vars.push(floor_gap(&p.configs, v, &d.name)?);
                continue;
            }
            let v = named_variable(&mut p.configs, &d)?;
            p.vars.push(floor_gap(&p.configs, v, &d.name)?);
        }
        if let Some(k) = self.merit.default_merit() {
            p.add_default(k, self.rings, self.reference.into());
        }
        let n_default = p.terms.len();
        for (i, t) in self.terms.iter().enumerate() {
            if t.is_comment() {
                continue;
            }
            let t = crate::merit::term_of(t, &p.configs)
                .map_err(|e| Error::Invalid(format!("term {}: {e}", i + 1)))?;
            p.terms.push(t);
        }
        p.jac = self.jac.into();
        p.stopped_as_vignetted = self.stopped_as_vignetted;
        Ok((p, n_default))
    }

    /// DLS の設定
    pub fn dls_opts(&self) -> DlsOpts {
        self.dls().opts(self.iters)
    }

    /// 選んだ DLS の設定
    pub fn dls(&self) -> DlsChoice {
        DlsChoice {
            qr: self.qr,
            gtol: self.gtol,
            active_set: self.active_set,
        }
    }
}

/// 面の並び v の番号。1 つの番号をどの構成にも使うので、名前で書いた面の番号が構成で違えば誤り
fn same_surfaces(v: &SurfList, configs: &[System]) -> Result<Vec<usize>> {
    let first = configs
        .first()
        .ok_or_else(|| Error::Invalid("no configurations".into()))?;
    v.0.iter()
        .map(|x| {
            let j = x.index(first)?;
            for c in &configs[1..] {
                // 名前の面は、光の向きも同じでないと 1 つの係数を当てられない
                let named = !matches!(x, SurfSel::Index(_));
                if x.index(c)? != j || (named && c.light_dir(j) != first.light_dir(j)) {
                    return Err(Error::Invalid(format!(
                        "surface {x} has different numbers in the configurations"
                    )));
                }
            }
            Ok(j)
        })
        .collect()
}

/// 名前 d の変数。名前（空気の id・玉・復路の面など）が指す番号・光の向き・間隔の中身が構成で違えば、構成ごとの所を
/// その分を合わせてつなぐ（[`var_at`]）。効く構成を書いていなければ、その名前の無い構成（要素を外した状態など）には効かない
fn named_variable(configs: &mut [System], d: &VarDef) -> Result<Var> {
    let used = (d.configs.clone()).unwrap_or_else(|| (0..configs.len()).collect());
    let mut at = Vec::new();
    // 要素を外して空気で残した構成では、その空気の長さ
    let mut off = Vec::new();
    let mut missing = None;
    for c in used {
        match Place::named(c, &configs[c], &d.name) {
            Ok(q) => at.push(q),
            Err(_) if Place::kept(c, &configs[c], &d.name).is_some() => {
                off.extend(Place::kept(c, &configs[c], &d.name));
            }
            Err(e) if d.configs.is_none() && !numbered(&d.name) => missing = Some(e),
            Err(e) => return Err(e),
        }
    }
    if at.is_empty() {
        return Err(missing.unwrap_or_else(|| Error::Invalid("no configurations".into())));
    }
    at.append(&mut off);
    let mut var = own_bounds(var_at(configs, &at)?, d.lo, d.hi);
    // 全部の構成に効く変数は、効く構成を書かない
    if d.configs.is_none() && var.configs.as_ref().map(Vec::len) == Some(configs.len()) {
        var.configs = None;
    }
    Ok(var)
}

/// ブロックの面の変数 `ブロック:面.種類`（[`OptimizeParams::problem_with`]）: 効く構成のうち、そのブロックの面が通る
/// すべての面に、光の向きの符号を合わせて同じ値を当てる。種類は面の形（c・r・k・非球面・Zernike の係数）と、ブロックの中の厚さ t（最後の面の後の
/// 厚さは後の空気のブロックの `id.t`）
fn face_variable(
    configs: &mut [System],
    spans: &[Vec<lensbench_project::BlockSpans>],
    d: &VarDef,
    face: lensbench_project::value_at::FaceAt,
) -> Result<Var> {
    let name = &d.name;
    // 状態のピックアップの面の欄の名前（radius・conic）も読む
    let kind = match face.field.as_str() {
        "radius" => "r",
        "conic" => "k",
        f => f,
    };
    let (block, k) = (face.block.as_str(), face.surface);
    let cs: Vec<usize> = d
        .configs
        .clone()
        .unwrap_or_else(|| (0..configs.len()).collect());
    let mut at: Vec<Place> = Vec::new();
    let mut off: Vec<Place> = Vec::new();
    // BS を空気に替えた構成があるか（その空気は BS の中の厚さとつながっていない）
    let mut bs_air = false;
    for c in cs {
        let s = &configs[c];
        let sp = spans.get(c).map(Vec::as_slice).unwrap_or(&[]);
        let js = lensbench_project::face_surfaces(s, sp, block, k)
            .map_err(|e| Error::Invalid(format!("variable {name}: {e}")))?;
        // 外して空気で残した構成では、その空気の長さ
        if js.is_empty() {
            off.extend(Place::kept(c, s, name));
            bs_air |= matches!(Kind::parse(kind), Ok(Kind::Thick))
                && s.air_splitters.iter().any(|b| b == block);
        }
        // ブロックの最後の面の後の厚さは後のブロック（空気）のもの
        let last = !js.is_empty() && lensbench_project::face_surfaces(s, sp, block, k + 1).is_err();
        for j in js {
            // 往復の 2 回目からの面は最初の面のピックアップ（展開がつなぐ）なので、最初の面に当てれば従う
            let q = s.param(&format!("{j}.{kind}"))?;
            let pk = if q.kind == Kind::Radius {
                Kind::Curv
            } else {
                q.kind
            };
            if s.pickups.iter().any(|x| x.dst == j && x.what == pk) {
                continue;
            }
            if q.kind == Kind::Thick && last {
                return Err(Error::Invalid(format!(
                    "variable {name}: the thickness after the last surface of block {block} belongs to the next block (vary the air block, id.t)"
                )));
            }
            if !matches!(
                q.kind,
                Kind::Curv
                    | Kind::Radius
                    | Kind::Conic
                    | Kind::Asph(_)
                    | Kind::Zern(_)
                    | Kind::Thick
            ) {
                return Err(Error::Invalid(format!(
                    "variable {name}: a block face variable takes a surface shape (c, r, k, aspheric or Zernike terms) or the thickness inside the block (t)"
                )));
            }
            let to = Place::of(c, s, q);
            // 裏から通る面の形は、表から通るときと符号が逆（厚さは往路の 1 回だけなので、ここには来ない）
            let back = (sp.iter().filter(|b| b.id == block))
                .any(|b| b.back.iter().any(|r| r[0] <= j && j <= r[1]));
            let shape = !matches!(q.kind, Kind::Conic | Kind::Thick);
            at.push(if back && shape { to.flipped() } else { to });
        }
        // 厚さは面の形と違い、復路では別の間隔になる。往路の 1 回だけ通るブロックに限る
        if at
            .iter()
            .filter(|x| x.config == c && x.param.kind == Kind::Thick)
            .count()
            > 1
        {
            return Err(Error::Invalid(format!(
                "variable {name}: block {block} is passed more than once, so its thickness can't be a variable"
            )));
        }
    }
    if at.is_empty() {
        return Err(Error::Invalid(format!(
            "variable {name}: block {block} is in none of the configurations"
        )));
    }
    if bs_air {
        return Err(Error::Invalid(format!(
            "variable {name}: the thickness inside BS {block} can't be varied together with a state that replaces the BS with air (that air keeps its length)"
        )));
    }
    at.append(&mut off);
    Ok(own_bounds(var_at(configs, &at)?, d.lo, d.hi))
}

/// 状態ごとの近軸量の目標: 数の並び（null は目標なし）、または CLI の書き方 "50,-,80"
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Targets {
    List(Vec<Option<f64>>),
    Text(String),
}

impl Targets {
    pub fn values(&self) -> Result<Vec<Option<f64>>> {
        match self {
            Targets::List(v) => Ok(v.clone()),
            Targets::Text(t) => t
                .split(',')
                .map(|x| {
                    let x = x.trim();
                    if x == "-" || x.is_empty() {
                        Ok(None)
                    } else {
                        x.parse()
                            .map(Some)
                            .map_err(|_| Error::Invalid(format!("target {x} can't be read")))
                    }
                })
                .collect(),
        }
    }
}

/// ズーム軌跡の設定。CLI の `zoom`・serve の `zoom`・Python の `zoom`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ZoomParams {
    /// 状態ごとに解くパラメータ（"G2.shift"・"7.t"、範囲は "G2.shift=-5:20" か {"name", "lo", "hi"}）
    #[serde(deserialize_with = "seq")]
    pub vars: Vec<VarSpec>,
    /// 状態ごとの焦点距離の目標（状態の数だけ。null・"-" は目標なし）
    pub efl: Option<Targets>,
    /// 状態ごとの近軸倍率の目標（有限物体）
    pub pmag: Option<Targets>,
    /// 隣り合う状態の間にとる点の数
    pub steps: usize,
    /// 像の評価関数
    pub merit: ImageMerit,
    /// 基準
    pub reference: Reference,
    /// 瞳のガウス求積のリング数
    #[schemars(extend("x-min" = 1))]
    pub rings: usize,
    /// 1 点の反復の上限
    pub iters: usize,
    /// 目標との差の許し（目標に対する比）
    pub tol: f64,
    /// 状態（プロジェクトの状態の名前か .zmx の構成の番号）の並び。省けばすべて（serve）
    #[serde(deserialize_with = "seq")]
    pub configs: Vec<Value>,
    /// 目標の満たし方
    pub method: ZoomMethod,
    /// 一歩を正規方程式でなく QR で解く
    pub qr: bool,
    /// 残差と変数の列の余弦の最大がこれより小さければ止める（0 は判定しない）
    #[schemars(extend("x-min" = 0))]
    #[serde(deserialize_with = "non_negative_de")]
    pub gtol: f64,
    /// 境界: 範囲を出る変数を境界に止めて残りを解き直す（成分ごとに切らずに）
    pub active_set: bool,
    /// 止まった光線（全反射・面に届かない）をけられた光線と同じく除いて評価する（既定は評価できない誤り）
    pub stopped_as_vignetted: bool,
}

impl Default for ZoomParams {
    fn default() -> Self {
        ZoomParams {
            vars: Vec::new(),
            efl: None,
            pmag: None,
            steps: 0,
            merit: ImageMerit::Spot,
            reference: Reference::Centroid,
            rings: 3,
            iters: 50,
            tol: 1e-8,
            configs: Vec::new(),
            method: ZoomMethod::Lagrange,
            qr: false,
            gtol: 0.0,
            active_set: false,
            stopped_as_vignetted: false,
        }
    }
}

impl ZoomParams {
    /// 状態の系 cs（names は誤りの文に出す名前）で解く形にする
    pub fn spec(&self, cs: &[System], names: &[String]) -> Result<ZoomSpec> {
        let n = cs.len();
        if n == 0 {
            return Err(Error::Invalid("no states".into()));
        }
        if self.vars.is_empty() {
            return Err(Error::Invalid(
                "no vars (the list of parameters to solve)".into(),
            ));
        }
        let (q, t) = match (&self.efl, &self.pmag) {
            (Some(_), Some(_)) => return Err(Error::Invalid("only one of efl and pmag".into())),
            (Some(t), None) => (ParaxQ::Efl, Some(t)),
            (None, Some(t)) => (ParaxQ::Pmag, Some(t)),
            (None, None) => (ParaxQ::Efl, None),
        };
        let targets = match t {
            None => vec![None; n],
            Some(t) => t.values()?,
        };
        if targets.len() != n {
            return Err(Error::Invalid(format!(
                "{} targets ({n} states: {})",
                targets.len(),
                names.join(", ")
            )));
        }
        let mut moving: Vec<Param> = Vec::new();
        let mut bounds = vec![Vec::new(); n];
        for v in &self.vars {
            let d = v.resolve(1)?;
            let p = cs[0].param(&d.name)?;
            // 変数は全部の状態で同じ番号で動かすので、面の並びが状態で違って指す先が変わるものは断る
            let at = |s: &System| {
                let face = s.surface_names.iter().find(|f| f.surface == p.index());
                (s.param_name(p), face.map(|f| f.name.clone()))
            };
            let first = at(&cs[0]);
            for (c, name) in cs.iter().zip(names).skip(1) {
                if c.param(&d.name).ok() != Some(p) || at(c) != first {
                    return Err(Error::Invalid(format!(
                        "{} is a different place in states {} and {name} (their surfaces differ); solve them separately",
                        d.name, names[0]
                    )));
                }
            }
            moving.push(p);
            // 光の向きと、分け合っているほかの間隔は状態で違うことがあるので、範囲は状態ごとに直す
            for (k, b) in bounds.iter_mut().enumerate() {
                let place = Place::named(k, &cs[k], &d.name)?;
                let v = floor_gap(&cs[k..=k], place.alone(d.lo, d.hi), &d.name)?;
                b.push((v.lo, v.hi));
            }
        }
        let mut sp = ZoomSpec::new(moving, targets);
        sp.bounds = bounds;
        sp.q = q;
        sp.steps = self.steps;
        sp.rings = self.rings;
        sp.target_tol = self.tol;
        sp.merit = self.merit.into();
        sp.reference = self.reference.into();
        sp.method = self.method.into();
        sp.stopped_as_vignetted = self.stopped_as_vignetted;
        sp.opts = DlsChoice {
            qr: self.qr,
            gtol: self.gtol,
            active_set: self.active_set,
        }
        .opts(self.iters);
        Ok(sp)
    }
}
